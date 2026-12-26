use super::*;
use crate::engine::sheet::DEFAULT_COL_WIDTH;
use rune::MagnifyEvent;

fn half_size() -> Window {
    let mut w = Window::open();
    let (x, y) = w.at("canvas");
    w.rt.magnify_event(MagnifyEvent::new(-0.5).at(x, y));
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().zoom, 0.5);
    w
}

#[test]
fn pinch_keeps_the_cell_under_the_pointer_and_the_controls_at_full_size() {
    let mut w = Window::open();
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
fn buttons_and_shortcuts_zoom_about_the_center_without_rearranging() {
    let mut w = Window::open();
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
        .push(charts::Chart::new(0, p.range(), [-600.0, -1000.0]));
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
    assert!(w.rt.find("table-21-A1").is_none());
    w.rt.click("table-21");
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().zoom, 1.0);
    assert_eq!(w.rt.state.project().active, (21, Pos::new(0, 0)));
    w.rt.click("table-21-B2");
    assert_eq!(w.rt.state.project().active, (21, B2));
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
    w.drag((x, y), (x - 16.0, y - 10.0));
    assert_eq!(w.at("chart-0-title"), (x - 16.0, y - 10.0));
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
