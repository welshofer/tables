use super::*;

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
    w.drag((x, y), (x + 12.0, y - 20.0));
    assert_eq!(w.at("chart-0-title"), (x + 12.0, y - 20.0));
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
    let t = crate::theme::theme(false);
    assert!(charts::highlight(&w.rt.state, 0, B2, &t).is_some());
    assert!(charts::highlight(&w.rt.state, 1, B2, &t).is_none());
    w.drag(w.at("table-1-A1"), w.at("table-1-B3"));
    assert!(charts::highlight(&w.rt.state, 1, B2, &t).is_some());
    assert!(charts::highlight(&w.rt.state, 0, B2, &t).is_none());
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
