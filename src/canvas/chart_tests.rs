use super::*;

#[test]
fn every_chart_edge_and_corner_anchors_the_opposite_side() {
    for (grip, offset, growth) in [
        ("n", [0., 16.], [0., -16.]),
        ("s", [0., 0.], [0., 16.]),
        ("w", [24., 0.], [-24., 0.]),
        ("e", [0., 0.], [24., 0.]),
        ("nw", [24., 16.], [-24., -16.]),
        ("ne", [0., 16.], [24., -16.]),
        ("sw", [24., 0.], [-24., 16.]),
        ("se", [0., 0.], [24., 16.]),
    ] {
        let mut w = Window::open();
        w.rt.click("add-chart");
        w.rt.frame(FRAME);
        let p = w.rt.state.project();
        let [x, y] = p.charts[0].position.get();
        let [width, height] = p.charts[0].size;
        let range = p.charts[0].range;
        let pan = p.pan.get();
        let (u, v) = w.at(&format!("chart-0-resize-{grip}"));
        w.drag((u, v), (u + 24., v + 16.));
        let p = w.rt.state.project();
        let chart = &p.charts[0];
        assert_eq!(
            chart.position.get(),
            [x + offset[0], y + offset[1]],
            "{grip}"
        );
        assert_eq!(
            chart.size,
            [width + growth[0], height + growth[1]],
            "{grip}"
        );
        assert_eq!(p.pan.get(), pan);
        assert_eq!(chart.range, range);
        assert_eq!(p.chart, Some(0));
        let (left, top) = w.at("chart-0-resize-nw");
        let (right, bottom) = w.at("chart-0-resize-se");
        assert_eq!([right - left, bottom - top], chart.size);
    }
}

#[test]
fn resize_reflows_live_and_escape_restores_geometry_after_clamping() {
    let mut w = Window::open();
    w.rt.click("table-0-title");
    w.rt.click("add-chart");
    w.rt.click("chart-type-line");
    w.inland();
    let nw = w.at("chart-0-resize-nw");
    let se = w.at("chart-0-resize-se");
    let point = w.at("chart-0-point-B2");
    let category = w.at("chart-0-category-1");
    let legend = w.at("chart-0-legend-1");
    w.rt.pointer_move(nw.0, nw.1);
    w.rt.pointer_down(nw.0, nw.1);
    w.rt.frame(FRAME);
    w.rt.pointer_move(nw.0 + 220.0, nw.1 + 160.0);
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().charts[0].size, charts::MIN_SIZE);
    assert_eq!(w.at("chart-0-resize-se"), se);
    assert_ne!(w.at("chart-0-point-B2"), point);
    assert_ne!(w.at("chart-0-category-1"), category);
    assert_ne!(w.at("chart-0-legend-1"), legend);
    w.rt.pointer_move(nw.0 - 50.0, nw.1 - 80.0);
    w.rt.frame(FRAME);
    assert_eq!(w.at("chart-0-resize-nw"), (nw.0 - 50.0, nw.1 - 80.0));
    assert_eq!(w.at("chart-0-resize-se"), se);
    w.keys("\x1b");
    w.rt.pointer_up(nw.0 - 50.0, nw.1 - 80.0);
    w.rt.frame(FRAME);
    assert_eq!(w.at("chart-0-resize-nw"), nw);
    assert_eq!(w.at("chart-0-resize-se"), se);
    assert_eq!(w.at("chart-0-point-B2"), point);
    assert_eq!(w.rt.state.project().chart, Some(0));
    assert!(w.rt.state.drag_origins.is_empty());
}

#[test]
fn dragging_an_unselected_chart_border_resizes_only_that_axis() {
    let mut w = Window::open();
    w.rt.click("add-chart");
    w.keys("\x1b");
    w.inland();
    assert!(w.rt.state.project().chart.is_none());
    let (x, y) = w.at("chart-0-resize-w");
    let right = w.at("chart-0-resize-e");
    w.drag((x + 2., y - 55.), (x - 58., y - 20.));
    assert_eq!(w.at("chart-0-resize-w"), (x - 60., y));
    assert_eq!(w.at("chart-0-resize-e"), right);
    assert_eq!(w.rt.state.project().chart, Some(0));
}

#[test]
fn chart_type_switches_in_place_and_preserves_the_full_source() {
    let mut w = Window::open();
    w.rt.click("table-0-title");
    w.rt.click("add-chart");
    w.inland();
    let (x, y) = w.at("chart-0-resize-nw");
    w.drag((x, y), (x - 80.0, y - 30.0));
    let position = w.rt.state.project().charts[0].position.get();
    let sales = w.at("chart-0-bar-B2");
    let title = w.at("chart-0-title");
    assert!(sales.0 < w.at("chart-0-bar-B3").0);

    w.rt.click("chart-type-bar");
    w.rt.frame(FRAME);
    let online = w.at("chart-0-bar-B2");
    let retail = w.at("chart-0-bar-B3");
    assert!(online.0 > retail.0 && online.1 < retail.1);
    w.rt.click("chart-type-line");
    w.rt.frame(FRAME);
    let online = w.at("chart-0-point-B2");
    let retail = w.at("chart-0-point-B3");
    assert!(online.0 < retail.0 && online.1 < retail.1);
    assert_eq!(online.0, w.at("chart-0-point-D2").0);

    w.rt.click("chart-type-pie");
    w.rt.frame(FRAME);
    assert!(w.rt.find("chart-0-slice-B2").is_some());
    assert!(w.rt.find("chart-0-total").is_none());
    w.rt.click("chart-series-2");
    w.rt.frame(FRAME);
    assert!(w.rt.find("chart-0-slice-C2").is_some());
    assert!(w.rt.find("chart-0-slice-B2").is_none());
    w.rt.click("chart-type-donut");
    w.rt.frame(FRAME);
    assert!(w.rt.find("chart-0-total").is_some());
    assert!(w.rt.find("chart-0-slice-C2").is_some());
    w.rt.click("chart-edit");
    w.rt.frame(FRAME);
    {
        let t = crate::theme::theme(false, false);
        let highlight = charts::highlights(&w.rt.state, 0, &t);
        let costs = highlight(Pos::new(2, 1));
        assert!(costs.is_some());
        assert_eq!(costs, highlight(Pos::new(0, 1)));
        assert_ne!(costs, highlight(Pos::new(2, 2)));
        assert!(highlight(B2).is_none());
    }
    w.rt.click("chart-cancel");
    w.rt.frame(FRAME);
    w.rt.click("chart-type-column");
    w.rt.frame(FRAME);
    // Edit Data can pan to reveal the source. Compare within the chart.
    let after = w.at("chart-0-bar-B2");
    let origin = w.at("chart-0-title");
    assert_eq!(
        (sales.0 - title.0, sales.1 - title.1),
        (after.0 - origin.0, after.1 - origin.1)
    );
    assert!(w.rt.find("chart-0-bar-D2").is_some());
    let p = w.rt.state.project();
    assert_eq!(p.charts.len(), 1);
    assert_eq!(p.charts[0].position.get(), position);
    assert_eq!(
        p.charts[0].size,
        [charts::SIZE[0] + 80., charts::SIZE[1] + 30.]
    );
    assert_eq!(p.charts[0].range.to_string(), "A1:D5");
    assert_eq!(p.tables[0].sheet.input(Pos::new(3, 1)), "=B2-C2");
}

#[test]
fn layout_and_new_objects_respect_a_resized_chart() {
    let mut w = Window::open();
    w.rt.click("add-chart");
    w.rt.frame(FRAME);
    let (x, y) = w.at("chart-0-resize-nw");
    w.drag((x, y), (x - 260.0, y - 80.0));
    let p = w.rt.state.project_mut();
    let [width, height] = p.charts[0].size;
    // Center the proposed object in the extra area gained by resizing.
    for table in &p.tables {
        table.position.set([0., -1000.]);
    }
    p.charts[0].position.set([0., 0.]);
    p.pan_to([-300., 0.]);
    let [x, y] = p.place_object([100., 100.], [800., 440.]);
    assert!(x >= width || y >= height || x + 100. <= 0. || y + 100. <= 0.);
    p.charts.push(p.charts[0].clone());
    p.arrange([3300., 900.]);
    let [a, b] = p.charts[0].position.get();
    let [c, d] = p.charts[1].position.get();
    assert_eq!(b, d);
    assert!(c >= a + width);
}

#[test]
fn chart_slices_follow_visible_positive_values_and_series_tracks_insertions() {
    let mut w = Window::open();
    let p = w.rt.state.project_mut();
    p.tables[0].sheet.enter(B2, "-12");
    p.tables[0].sheet.enter(Pos::new(1, 2), "0");
    p.recalculate();
    w.rt.click("table-0-title");
    w.rt.click("add-chart");
    w.rt.frame(FRAME);
    w.rt.click("chart-type-pie");
    w.rt.frame(FRAME);
    assert!(w.rt.find("chart-0-positive-only").is_some());
    assert!(w.rt.find("chart-0-slice-B2").is_none());
    assert!(w.rt.find("chart-0-slice-B3").is_none());
    assert!(w.rt.find("chart-0-slice-B4").is_some());
    assert!(w.rt.find("chart-0-slice-B5").is_some());
    w.rt.click("chart-series-2");
    w.rt.frame(FRAME);
    w.menu("table-0-col-0", "filter:0:2");
    assert!(w.rt.find("chart-0-slice-C2").is_none());
    assert!(w.rt.find("chart-0-slice-C3").is_some());
    w.rt.click("table-0-clear-filter");
    w.rt.frame(FRAME);
    assert!(w.rt.find("chart-0-slice-C2").is_some());
    w.menu("table-0-col-1", "col-left");
    assert_eq!(w.rt.state.project().charts[0].series, Some(3));
    assert!(w.rt.find("chart-0-slice-D2").is_some());
    w.menu("table-0-col-3", "delete-cols");
    assert_eq!(w.rt.state.project().charts[0].series, None);
}

#[test]
fn chart_follows_data_and_moves_independently() {
    let mut w = Window::open();
    w.drag(w.at("table-0-A1"), w.at("table-0-C4"));
    w.rt.click("add-chart");
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    assert_eq!(p.chart, Some(0));
    assert_eq!(p.charts[0].range.to_string(), "A1:C4");
    let table_at = p.tables[0].position.get();
    let (x, y) = w.at("chart-0-title");
    w.drag((x, y), (x + 33.0, y - 20.0));
    assert_eq!(w.at("chart-0-title"), (x + 33.0, y - 20.0));
    assert_eq!(w.rt.state.project().tables[0].position.get(), table_at);
    let (_, y) = w.at("chart-0-bar-B3");
    w.rt.click("table-0-B3");
    w.keys("250\n");
    assert_eq!(w.rt.state.project().chart, None);
    assert!(w.at("chart-0-bar-B3").1 > y);
}

#[test]
fn chart_data_previews_and_applies_ranges_without_changing_cells() {
    let mut w = Window::open();
    w.drag(w.at("table-0-B2"), w.at("table-0-B4"));
    w.rt.click("add-chart");
    w.rt.frame(FRAME);
    w.rt.click("chart-edit");
    w.rt.frame(FRAME);
    let t = crate::theme::theme(false, false);
    assert!(charts::highlights(&w.rt.state, 0, &t)(B2).is_some());
    assert!(charts::highlights(&w.rt.state, 1, &t)(B2).is_none());
    w.drag(w.at("table-1-A1"), w.at("table-1-B3"));
    assert!(charts::highlights(&w.rt.state, 1, &t)(B2).is_some());
    assert!(charts::highlights(&w.rt.state, 0, &t)(B2).is_none());
    w.keys("\x1b");
    assert_eq!(w.rt.state.project().charts[0].range.to_string(), "B2:B4");
    assert_eq!(w.rt.state.chart_data, None);
    w.rt.click("chart-edit");
    w.rt.frame(FRAME);
    w.drag(w.at("table-1-A1"), w.at("table-1-B3"));
    w.rt.click("chart-apply");
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    assert_eq!(p.charts[0].table, 1);
    assert_eq!(p.charts[0].range.to_string(), "A1:B3");
    assert_eq!(p.tables[1].sheet.input(B2), TOTAL);
    w.rt.click("chart-delete");
    assert!(w.rt.state.project().charts.is_empty());
}

#[test]
fn chart_splices_track_the_same_cells_and_can_be_relinked() {
    let mut w = Window::open();
    w.drag(w.at("table-0-B2"), w.at("table-0-B4"));
    w.rt.click("add-chart");
    w.rt.frame(FRAME);
    w.rt.click("table-0-B2");
    w.rt.state.structure("row-above");
    assert_eq!(w.rt.state.project().charts[0].range.to_string(), "B3:B5");
    w.rt.state.structure("delete-cols");
    w.rt.frame(FRAME);
    assert!(w.rt.state.project().charts[0].unlinked);
    w.rt.click("chart-0");
    w.rt.frame(FRAME);
    w.rt.click("chart-edit");
    w.rt.frame(FRAME);
    w.drag(w.at("table-0-A1"), w.at("table-0-B4"));
    w.keys("\n");
    let chart = &w.rt.state.project().charts[0];
    assert!(!chart.unlinked);
    assert_eq!(chart.range.to_string(), "A1:B4");
}

#[test]
fn automatic_chart_uses_only_visible_body_rows_and_updates_formula_values() {
    let mut w = Window::open();
    w.rt.click("table-0-title");
    w.rt.click("add-chart");
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().charts[0].range.to_string(), "A1:D5");
    assert!(w.rt.find("chart-0-bar-B6").is_none());
    let (_, before) = w.at("chart-0-bar-D3");
    w.rt.click("table-0-C3");
    w.keys("4000\n");
    let (_, after) = w.at("chart-0-bar-D3");
    assert!(after > before);
    assert!(after > w.at("chart-0-bar-B3").1);

    w.menu("table-0-col-0", "filter:0:2");
    assert!(w.rt.find("chart-0-bar-D2").is_none());
    assert!(w.rt.find("chart-0-bar-D3").is_some());
    w.rt.click("table-0-clear-filter");
    w.rt.frame(FRAME);
    assert!(w.rt.find("chart-0-bar-D2").is_some());
}

#[test]
fn escape_cancels_chart_movement_and_delete_leaves_the_source_intact() {
    let mut w = Window::open();
    w.rt.click("add-chart");
    w.rt.frame(FRAME);
    let (x, y) = w.at("chart-0-bar-B2");
    w.rt.pointer_move(x, y);
    w.rt.pointer_down(x, y);
    w.rt.frame(FRAME);
    w.rt.pointer_move(x - 30.0, y - 45.0);
    w.rt.frame(FRAME);
    assert_ne!(w.at("chart-0-bar-B2"), (x, y));
    w.keys("\x1b");
    w.rt.pointer_up(x - 30.0, y - 45.0);
    w.rt.frame(FRAME);
    assert_eq!(w.at("chart-0-bar-B2"), (x, y));
    w.rt.key(Key::Right.into());
    w.rt.frame(FRAME);
    assert_eq!(w.at("chart-0-bar-B2"), (x + 1.0, y));
    w.rt.key(Key::Delete.into());
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    assert!(p.charts.is_empty());
    assert_eq!(p.tables[1].sheet.input(B2), TOTAL);
}

#[test]
fn escape_while_resizing_a_chart_puts_it_back_exactly_and_keeps_what_can_be_redone() {
    let mut w = Window::open();
    w.rt.click("add-chart");
    // At 75%, a point on screen isn't a whole one on the canvas.
    w.rt.click("zoom-out");
    w.rt.click("zoom-out");
    w.rt.frame(FRAME);
    let place = |w: &Window| {
        let chart = &w.rt.state.project().charts[0];
        (chart.position.get(), chart.size)
    };
    let moved = [31.0, 22.0].map(|by| {
        let (x, y) = w.at("chart-0-title");
        w.drag((x, y), (x + by, y + by));
        place(&w)
    });
    w.shortcut('z');
    assert_eq!(place(&w), moved[0]);
    // A click that moves a little is no change either.
    let (x, y) = w.at("chart-0-resize-nw");
    w.drag((x, y), (x + 2.0, y + 1.0));
    assert_eq!(place(&w), moved[0]);
    w.rt.frame(1.0);
    w.rt.pointer_move(x, y);
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x - 20.0, y - 10.0);
    w.rt.frame(FRAME);
    assert_ne!(place(&w), moved[0]);
    w.press(Key::Escape);
    w.rt.pointer_up(x - 20.0, y - 10.0);
    w.rt.frame(FRAME);
    assert_eq!(place(&w), moved[0]);
    w.rt.update(|s, tx| s.act("redo", tx));
    assert_eq!(place(&w), moved[1]);
}

#[test]
fn a_double_click_only_starts_typing_where_the_second_press_stays() {
    for (add, key) in [("add-chart", "chart-0-title"), ("add-text", "chart-0")] {
        let mut w = Window::open();
        w.rt.click(add);
        w.rt.frame(FRAME);
        w.press(Key::Escape);
        let place = |w: &Window| w.rt.state.project().charts[0].position.get();
        let typing = |w: &Window| w.rt.state.renaming.is_some() || w.rt.state.wording.is_some();
        let first = place(&w);
        let twice = |w: &mut Window, by: f32, escape: bool| {
            let (x, y) = w.at(key);
            w.rt.frame(1.0);
            w.rt.pointer_move(x, y);
            w.rt.pointer_down(x, y);
            w.rt.pointer_up(x, y);
            w.rt.pointer_down(x, y);
            w.rt.pointer_move(x + by, y + by);
            w.rt.frame(FRAME);
            assert_eq!(place(w), first.map(|v| v + by));
            if escape {
                w.press(Key::Escape);
            }
            w.rt.pointer_up(x + by, y + by);
            w.rt.frame(FRAME);
        };
        for by in [40.0, 0.0] {
            twice(&mut w, by, true);
            assert_eq!((place(&w), typing(&w)), (first, false), "{add}");
        }
        twice(&mut w, 40.0, false);
        assert_eq!(
            (place(&w), typing(&w)),
            (first.map(|v| v + 40.0), false),
            "{add}"
        );
        w.shortcut('z');
        assert_eq!(place(&w), first);
        twice(&mut w, 0.0, false);
        assert_eq!((place(&w), typing(&w)), (first, true), "{add}");
    }
}

#[test]
fn stacked_series_stand_on_each_other_and_hang_below_zero() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let sheet = &mut s.project_mut().tables[0].sheet;
        sheet.enter(Pos::new(2, 2), "-$1000");
        sheet.enter(Pos::new(2, 3), "");
        s.project_mut().recalculate();
    });
    w.rt.click("table-0-title");
    w.rt.click("add-chart");
    w.rt.frame(FRAME);
    let bars =
        |w: &Window, row: u32| ["B", "C", "D"].map(|col| w.at(&format!("chart-0-bar-{col}{row}")));
    let [b, c, d] = bars(&w, 2);
    assert!(b.0 < c.0 && c.0 < d.0);
    w.rt.click("chart-stacked");
    w.rt.click("chart-values");
    w.rt.frame(FRAME);
    let [b, c, d] = bars(&w, 2);
    assert!((b.0 - c.0).abs() < 0.1 && (c.0 - d.0).abs() < 0.1);
    assert!(b.1 > c.1 && c.1 > d.1);
    let [b, c, d] = bars(&w, 3);
    assert!(c.1 > b.1 && b.1 > d.1);
    assert!(w.rt.find("chart-0-bar-C4").is_none() && w.rt.find("chart-0-value-B2").is_some());
    // An area goes on over a missing value, a line and a column don't.
    w.rt.click("chart-type-area");
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    let source = Rect::new(Pos::new(1, 1), Pos::new(2, 3));
    let spans = |kind, stacked| charts::spans(p, 0, source, kind, stacked).remove(1);
    use charts::ChartKind::{Area, Column};
    let of = |ends: [(f64, f64); 3]| ends.map(Some).to_vec();
    let area = of([(4800.0, 6700.0), (3200.0, 2200.0), (2400.0, 2400.0)]);
    assert_eq!(spans(Area, true), area);
    let columns = vec![Some((4800.0, 6700.0)), Some((0.0, -1000.0)), None];
    assert_eq!(spans(Column, true), columns);
    let alone = vec![Some((0.0, 1900.0)), Some((0.0, -1000.0)), None];
    assert_eq!(spans(Area, false), alone);
    w.rt.click("chart-legend");
    w.rt.frame(FRAME);
    assert!(w.rt.find("chart-0-legend-1").is_none());
}

#[test]
fn values_stay_on_the_card_and_never_cover_each_other() {
    let mut w = Window::open();
    let fill = |w: &mut Window, rows: &[[&str; 3]]| {
        w.rt.update(|s, _| {
            let sheet = &mut s.project_mut().tables[0].sheet;
            for (r, row) in (1..).zip(rows) {
                for (c, input) in (1..).zip(row) {
                    sheet.enter(Pos::new(c, r), input);
                }
            }
            s.project_mut().recalculate();
        });
        w.rt.frame(FRAME);
    };
    let blank = ["", "", ""];
    fill(
        &mut w,
        &[["$1234567", "", ""], ["$600000", "", ""], blank, blank],
    );
    w.rt.click("table-0-title");
    w.rt.click("add-chart");
    w.rt.frame(FRAME);
    w.rt.click("chart-values");
    w.rt.click("chart-type-bar");
    w.rt.frame(FRAME);
    // The longest bar has no room behind it, so its value goes inside.
    let (value, _) = w.at("chart-0-value-B2");
    let (right, _) = w.at("chart-0-resize-se");
    let (bar, _) = w.at("chart-0-bar-B2");
    assert!(value + 20.0 < right && value > bar);
    // In columns it stands on top, even of a very small one. A negative one has it below.
    fill(&mut w, &[["1", "", ""], ["1000", "", ""], ["-900", "", ""]]);
    w.rt.click("chart-type-column");
    w.rt.frame(FRAME);
    let above = ["B2", "B3", "B4"]
        .map(|at| w.at(&format!("chart-0-bar-{at}")).1 - w.at(&format!("chart-0-value-{at}")).1);
    assert!(
        above[0] > 5.0 && above[1] > 5.0 && above[2] < -5.0,
        "{above:?}"
    );

    // Two lines close to each other: one value above, the other below.
    fill(&mut w, &[["100", "101", ""], ["100", "101", ""], blank]);
    w.rt.click("chart-type-line");
    w.rt.frame(FRAME);
    let [b, c] = ["B2", "C2"].map(|at| w.at(&format!("chart-0-value-{at}")).1);
    assert!(b - c >= 13.0, "the lower value belongs below: {b} {c}");

    // Even three of the largest numbers stand on each other as equals.
    fill(&mut w, &[["1.7976931348623157e308"; 3], ["1e308"; 3]]);
    w.rt.click("chart-type-column");
    w.rt.click("chart-stacked");
    w.rt.frame(FRAME);
    let bars = ["B2", "C2", "D2"].map(|at| w.at(&format!("chart-0-bar-{at}")).1);
    assert!(((bars[0] - bars[1]) - (bars[1] - bars[2])).abs() < 0.1 && bars[0] > bars[1]);
}

#[test]
fn a_chart_can_have_a_title_of_its_own_and_goes_back_to_its_tables_name() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-title");
    w.rt.click("add-chart");
    w.rt.frame(FRAME);
    let title = |w: &Window| w.rt.state.project().chart_title(0).to_owned();
    assert_eq!(title(&w), "Revenue");
    let (x, y) = w.at("chart-0-title");
    for _ in 0..2 {
        w.rt.pointer_down(x, y);
        w.rt.pointer_up(x, y);
    }
    w.rt.frame(FRAME);
    w.keys("Sales by channel\n");
    assert_eq!(title(&w), "Sales by channel");
    w.shortcut('z');
    assert_eq!(title(&w), "Revenue");
    w.rt.click("chart-title-edit");
    w.keys("Channels\n");
    w.rt.click("chart-stacked");
    w.rt.click("chart-legend");
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let mut w = file.open();
    let chart = &w.rt.state.project().charts[0];
    assert_eq!(
        (chart.stacked, chart.legend, chart.values),
        (true, false, false)
    );
    assert_eq!(title(&w), "Channels");
    // Without a title it follows the table again.
    w.rt.click("chart-title-edit");
    w.shortcut('a');
    w.press(Key::Backspace);
    w.press(Key::Enter);
    assert_eq!(w.rt.state.project().charts[0].title, None);
    assert_eq!(title(&w), "Revenue");
}
