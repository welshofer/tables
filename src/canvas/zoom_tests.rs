use super::*;
use crate::engine::sheet::DEFAULT_COL_WIDTH;
use rune::{MagnifyEvent, Mods};

fn half_size() -> Window {
    let mut w = Window::open();
    w.inland();
    let (x, y) = w.at("canvas");
    w.rt.magnify_event(MagnifyEvent::new(-0.5).at(x, y));
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().zoom, 0.5);
    w
}

#[test]
fn pinch_keeps_the_cell_under_the_pointer_and_the_controls_at_full_size() {
    let mut w = Window::open();
    w.inland();
    let button = w.at("zoom-out");
    let (x, y) = w.at("table-0-B2");
    let next = w.at("table-0-C2").0;
    for (delta, zoom) in [(-0.5, 0.5), (3.0, 2.0), (9.0, MAX_ZOOM)] {
        w.rt.magnify_event(MagnifyEvent::new(delta).at(x, y));
        w.rt.frame(FRAME);
        assert_eq!(w.rt.state.project().zoom, zoom);
        assert_eq!(w.at("zoom-out"), button);
        assert_eq!(w.at("table-0-B2"), (x, y));
        assert_eq!(w.at("table-0-C2").0 - x, (next - x) * zoom);
    }
    w.rt.click("table-0-B2");
    assert_eq!(w.rt.state.project().active, (0, B2));
}

#[test]
fn scrolling_with_option_zooms_about_the_pointer_and_without_it_pans() {
    let mut w = Window::open();
    w.inland();
    let (x, y) = w.at("table-0-B2");
    let camera = |w: &Window| {
        let p = w.rt.state.project();
        (p.zoom, p.pan.get())
    };
    let scroll = |w: &mut Window, by: f32, mods: Mods| {
        w.rt.pointer_move(x, y);
        let ev = WheelEvent::new(0.0, by).precise(true).mods(mods);
        w.rt.wheel_event(ev.at(x, y));
        w.rt.frame(FRAME);
    };
    let start = camera(&w);
    for (by, zooms_in) in [(60.0, true), (-60.0, false), (-90.0, false), (80.0, true)] {
        let before = camera(&w).0;
        scroll(&mut w, by, Mods::ALT);
        assert_eq!(camera(&w).0 > before, zooms_in);
        let (a, b) = w.at("table-0-B2");
        assert!((a - x).abs() < 0.01 && (b - y).abs() < 0.01, "{a} {b}");
    }
    let back = camera(&w);
    assert_eq!(back.0, 1.0);
    assert!((0..2).all(|axis| (back.1[axis] - start.1[axis]).abs() < 0.01));
    for mods in [Mods::NONE, Mods::CMD, Mods::ALT | Mods::CMD] {
        scroll(&mut w, -10.0, mods);
    }
    let (a, b) = w.at("table-0-B2");
    assert!((a - x).abs() < 0.01 && (b - (y - 30.0)).abs() < 0.01);
    assert_eq!(camera(&w).0, 1.0);
}

#[test]
fn what_is_dragged_stays_with_the_pointer_when_someone_scrolls_with_option() {
    let mut w = Window::open();
    w.inland();
    w.rt.click("add-chart");
    w.rt.click("table-0-B2");
    w.rt.frame(FRAME);
    let drag = |w: &mut Window, (x, y): (f32, f32)| {
        w.rt.frame(1.0);
        w.rt.pointer_move(x, y);
        w.rt.pointer_down(x, y);
        let (x, y) = (x + 30.0, y + 40.0);
        w.rt.pointer_move(x, y);
        w.rt.frame(FRAME);
        let ev = WheelEvent::new(0.0, 60.0).precise(true).mods(Mods::ALT);
        w.rt.wheel_event(ev.at(x, y));
        w.rt.frame(FRAME);
        w.rt.pointer_up(x, y);
        w.rt.frame(FRAME);
        w.rt.state.project().zoom
    };
    for key in [
        "table-1-title",
        "chart-0-title",
        "chart-0-resize-se",
        "table-0-resize",
        "table-0-resize-col-1",
        "table-0-fill",
    ] {
        let at = w.at(key);
        assert_eq!(drag(&mut w, at), 1.0, "{key}");
        w.shortcut('z');
        w.rt.click("table-0-B2");
    }
    // The canvas itself, too. Afterwards it zooms again.
    let (x, y) = w.at("table-0-B2");
    assert_eq!(drag(&mut w, (800.0, 560.0)), 1.0);
    assert_eq!(w.at("table-0-B2"), (x + 30.0, y + 40.0));
    let ev = WheelEvent::new(0.0, 60.0).precise(true).mods(Mods::ALT);
    w.rt.wheel_event(ev.at(x, y));
    w.rt.frame(FRAME);
    assert!(w.rt.state.project().zoom > 1.0);
}

#[test]
fn buttons_and_shortcuts_zoom_about_the_center_without_rearranging() {
    let mut w = Window::open();
    w.inland();
    let (cx, cy) = w.at("canvas");
    let (x, y) = w.at("table-0-B2");
    for _ in 0..3 {
        w.rt.click("zoom-out");
        w.rt.frame(FRAME);
    }
    let (a, b) = w.at("table-0-B2");
    assert!((a - (cx + x) / 2.0).abs() < 0.01);
    assert!((b - (cy + y) / 2.0).abs() < 0.01);
    w.rt.click("zoom-in");
    assert_eq!(w.rt.state.project().zoom, 0.75);
    w.rt.click("zoom-actual");
    assert_eq!(w.rt.state.project().zoom, 1.0);
    for (key, zoom) in [('-', 0.9), ('+', 1.0), ('=', 1.1), ('0', 1.0)] {
        w.rt.key(Key::Command(key).into());
        w.rt.frame(FRAME);
        assert_eq!(w.rt.state.project().zoom, zoom);
    }
    let (a, b) = w.at("table-0-B2");
    assert!((a - x).abs() < 0.01 && (b - y).abs() < 0.01);
}

#[test]
fn fit_reveals_all_22_tables_and_a_chart_then_opens_the_clicked_table() {
    let mut w = Window::open();
    let p = w.rt.state.project_mut();
    for i in 2..22 {
        p.tables
            .push(Table::new(&format!("Tab {i}"), Sheet::default()));
        p.order.push(i);
    }
    for (i, t) in p.tables.iter_mut().enumerate() {
        t.rows = 40;
        t.position.set([0.0, i as f32 * 1500.0]);
    }
    p.charts
        .push(charts::Chart::new(0, p.range(), [600.0, 1000.0]));
    p.recalculate();
    let before = google::Snapshot::capture(p);
    w.rt.click("zoom-fit");
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    assert!(p.zoom < layout::GRID_ZOOM);
    assert_eq!(google::Snapshot::capture(p), before);
    let (cx, cy) = w.at("canvas");
    let [vw, vh] = w.rt.state.viewport;
    let (x, y) = w.at("chart-0");
    assert!(x > cx - vw / 2.0 && y > cy - vh / 2.0);
    for (i, t) in p.tables.iter().enumerate() {
        assert_eq!(t.position.get(), [0.0, i as f32 * 1500.0]);
        let (x, y) = w.at(&format!("table-{i}"));
        assert!((x - cx).abs() < vw / 2.0 && (y - cy).abs() < vh / 2.0);
    }
    // Each has its name beside it, up to the chart where that is next to it.
    let all = w.rt.elements();
    let rect =
        |part: &dyn Fn(&rune::ElementInfo) -> bool| all.iter().find(|e| part(e)).unwrap().rect;
    let chart = rect(&|e| e.key.as_deref() == Some("chart-0"));
    for (i, t) in p.tables.iter().enumerate() {
        let card = format!("table-{i}");
        let table = all
            .iter()
            .position(|e| e.key.as_ref() == Some(&card))
            .unwrap();
        let name = rect(&|e| e.parent == Some(table) && e.text.as_ref() == Some(&t.name));
        assert!(name[0] >= all[table].rect[0] + all[table].rect[2] && name[2] > 40.0);
        let above = name[1] + name[3] <= chart[1] || name[1] >= chart[1] + chart[3];
        assert!(above || name[0] + name[2] <= chart[0]);
        assert!(name[0] + name[2] <= cx + vw / 2.0);
    }
    assert!(w.rt.find("table-21-A1").is_none());
    w.rt.click("table-21");
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().zoom, 1.0);
    assert_eq!(w.rt.state.project().active, (21, Pos::new(0, 0)));
    w.rt.click("table-21-B2");
    assert_eq!(w.rt.state.project().active, (21, B2));
}

#[test]
fn names_in_the_overview_are_whole_when_it_opens_and_while_panning() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    let name = |w: &Window| {
        let all = w.rt.elements();
        let card = all.iter().position(|e| e.key.as_deref() == Some("table-1"));
        let name = all
            .iter()
            .find(|e| e.parent == card && e.text.as_deref() == Some("Summary"));
        name.map(|e| e.rect)
    };
    let (x, y) = w.at("canvas");
    w.rt.magnify_event(MagnifyEvent::new(-0.9).at(x, y));
    w.rt.frame(FRAME);
    let whole = name(&w);
    assert_eq!(whole.unwrap()[2], 160.0);
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    assert_eq!(name(&w), whole);

    // At the right edge of the window there is less room, until it comes further in.
    w.rt.update(|s, _| _ = s.project().tables[1].position.set([10_200.0, 0.0]));
    w.rt.frame(FRAME);
    assert_ne!(name(&w).map(|rect| rect[2]), Some(160.0));
    w.rt.frame(1.0);
    w.rt.pointer_move(x, y);
    w.rt.wheel_event(WheelEvent::new(-300.0, 0.0).precise(true).at(x, y));
    w.rt.frame(FRAME);
    assert_eq!(name(&w).map(|rect| rect[2]), Some(160.0));
    assert!(w.rt.live_only_warnings().is_empty());
}

#[test]
fn a_name_goes_beside_its_table_only_where_nothing_else_is() {
    let mut w = Window::open();
    w.rt.click("add-chart");
    let far = [0.0, 3000.0];
    for (places, beside) in [
        ([[0.0, 0.0], [3000.0, 0.0], far], 2),
        // A copy covers most of the first one.
        ([[0.0, 0.0], [24.0, 24.0], far], 1),
        // Both end at the same place.
        ([[0.0, 0.0], [0.0, 100.0], far], 0),
        // One begins where the other ends.
        ([[0.0, 0.0], [450.0, 0.0], far], 1),
        // The chart covers the end of the first one.
        ([[0.0, 0.0], [3000.0, 0.0], [400.0, 50.0]], 1),
    ] {
        for zoom in [0.07, 0.075, 0.08, 0.089, 0.1, 0.11] {
            w.rt.update(|s, _| {
                let p = s.project_mut();
                let tables = p.tables.iter().map(|t| &t.position);
                let all = tables.chain(p.charts.iter().map(|c| &c.position));
                all.zip(places)
                    .for_each(|(position, at)| _ = position.set(at));
                p.zoom = zoom;
                p.pan_to([0.0; 2]);
            });
            w.rt.frame(FRAME);
            let all = w.rt.elements();
            let at = |key: &str| {
                all.iter()
                    .position(|e| e.key.as_deref() == Some(key))
                    .unwrap()
            };
            let cards = ["table-0", "table-1", "chart-0"].map(at);
            let mut outside: Vec<_> = cards.map(|i| all[i].rect).into();
            for e in all.iter().filter(|e| e.text.is_some()) {
                let card = e.parent.filter(|i| cards[..2].contains(i));
                if card.is_some_and(|i| e.rect[0] >= all[i].rect[0] + all[i].rect[2]) {
                    outside.push(e.rect);
                }
            }
            assert_eq!(outside.len() - 3, beside, "{places:?} at {zoom}");
            for (i, a) in outside.iter().enumerate().skip(3) {
                let clear = |b: &[f32; 4]| {
                    (0..2).any(|axis| {
                        a[axis] + a[axis + 2] <= b[axis] || b[axis] + b[axis + 2] <= a[axis]
                    })
                };
                assert!(outside[..i].iter().all(clear), "{places:?} at {zoom}");
            }
        }
    }
}

#[test]
fn zoomed_out_grid_shows_distant_cells_and_keeps_frozen_headers() {
    let mut w = half_size();
    let p = w.rt.state.project_mut();
    let t = &mut p.tables[0];
    t.rows = 500;
    t.cols = 50;
    t.freeze_row = true;
    t.freeze_col = true;
    p.recalculate();
    w.rt.click("reset");
    w.rt.frame(FRAME);
    let (x, y) = w.at("table-0-S30");
    assert!(w.rt.find("table-0-S60").is_none());
    let wheel = WheelEvent::new(-DEFAULT_COL_WIDTH * 5.0, -view::CELL_H * 15.0)
        .precise(true)
        .at(x, y);
    w.rt.pointer_move(x, y);
    w.rt.wheel_event(wheel);
    w.rt.frame(FRAME);
    assert_eq!(w.at("table-0-AC60"), (x, y));
    assert_eq!(w.at("table-0-A60").1, y);
    assert_eq!(w.at("table-0-AC1").0, x);
    w.rt.click("table-0-AC60");
    assert_eq!(w.rt.state.project().active, (0, Pos::new(28, 59)));
}

#[test]
fn zooming_into_overview_preserves_an_uncommitted_edit() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("12");
    let (x, y) = w.at("canvas");
    w.rt.magnify_event(MagnifyEvent::new(-0.9).at(x, y));
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.editing, Some(Place::Bar));
    w.keys("34\n");
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "1234");
}

#[test]
fn pan_and_table_drag_follow_the_pointer_at_half_size() {
    let mut w = half_size();
    let (a, b) = w.at("table-0-B2");
    let (c, d) = w.at("table-1-B2");
    w.drag((240.0, 520.0), (260.0, 552.0));
    assert_eq!(w.at("table-0-B2"), (a + 20.0, b + 32.0));

    let wheel = WheelEvent::new(-12.0, -16.0).precise(true).at(a, b);
    w.rt.pointer_move(a, b);
    w.rt.wheel_event(wheel);
    w.rt.frame(FRAME);
    assert_eq!(w.at("table-0-B2"), (a + 8.0, b + 16.0));

    let (x, y) = w.at("table-0-title");
    w.drag((x, y), (x - 24.0, y + 40.0));
    assert_eq!(w.at("table-0-B2"), (a - 16.0, b + 56.0));
    assert_eq!(w.at("table-1-B2"), (c + 8.0, d + 16.0));
    w.drag(w.at("table-0-B2"), w.at("table-0-D5"));
    assert_eq!(w.rt.state.project().range(), Rect::new(B2, D5));
    w.rt.click("table-0-B2");
    w.keys("5000\n");
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "5000");
    assert_eq!(w.rt.state.project().results.display(1, B2), "$12,200.00");
}

#[test]
fn column_and_table_resize_use_logical_dimensions_at_half_size() {
    let mut w = half_size();
    let (x, y) = w.at("table-1-resize-col-0");
    let before = w.at("table-1-B2");
    w.drag((x, y), (x + 30.0, y));
    assert_eq!(w.at("table-1-B2"), (before.0 + 30.0, before.1));
    let (x, y) = w.at("table-1-resize");
    let end = (x + DEFAULT_COL_WIDTH / 2.0, y + view::CELL_H / 2.0);
    w.drag((x, y), end);
    assert_eq!(w.at("table-1-resize"), end);
    let t = &w.rt.state.project().tables[1];
    assert_eq!(t.sheet.width(0), DEFAULT_COL_WIDTH + 60.0);
    assert_eq!((t.cols, t.rows), (5, 7));
}

#[test]
fn chart_move_and_resize_follow_the_pointer_at_half_size() {
    let mut w = half_size();
    w.rt.click("add-chart");
    w.rt.frame(FRAME);
    let (x, y) = w.at("chart-0-title");
    w.drag((x, y), (x - 24.0, y - 24.0));
    assert_eq!(w.at("chart-0-title"), (x - 24.0, y - 24.0));
    let nw = w.at("chart-0-resize-nw");
    let (x, y) = w.at("chart-0-resize-se");
    let end = (x + 24.0, y + 16.0);
    w.drag((x, y), end);
    assert_eq!(w.at("chart-0-resize-nw"), nw);
    assert_eq!(w.at("chart-0-resize-se"), end);
    let [width, height] = charts::SIZE;
    assert_eq!(
        w.rt.state.project().charts[0].size,
        [width + 48.0, height + 32.0]
    );
}
