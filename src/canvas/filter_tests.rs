use super::*;

#[test]
fn copied_totals_and_csv_ignore_hidden_rows_without_poisoning_the_range_cache() {
    let mut w = Window::open();
    let clipboard = rune::clipboard::memory();
    w.rt.use_clipboard(&clipboard);
    w.rt.click("table-0-A4");
    w.keys("Online\n");
    w.drag(w.at("table-0-B2"), w.at("table-0-B4"));
    assert_eq!(w.rt.state.project().summary().sum, 10400.0);
    w.menu("table-0-col-0", "filter:0:1");
    w.drag(w.at("table-0-B2"), w.at("table-0-B4"));
    w.rt.click("copy-stat-sum");
    w.rt.frame(FRAME);
    assert_eq!(clipboard.text().unwrap().as_str(), "$7,200.00");
    w.menu("table-0-B2", "copy-selection-csv");
    assert_eq!(
        clipboard.text().unwrap().as_str(),
        "\"$4,800.00\"\n\"$2,400.00\""
    );
    w.rt.click("table-0-clear-filter");
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().summary().sum, 10400.0);
}

#[test]
fn filtering_keeps_row_addresses_navigation_and_cross_table_totals() {
    let mut w = Window::open();
    let first = w.at("table-0-B2");
    w.menu("table-0-col-0", "filter:0:2");
    assert!(w.rt.find("table-0-B2").is_none());
    assert_eq!(w.at("table-0-B3"), first);
    w.rt.click("table-0-B1");
    w.rt.key(Key::Down.into());
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().active, (0, Pos::new(1, 2)));
    w.keys("3300\n");
    let p = w.rt.state.project();
    assert_eq!(p.tables[0].sheet.input(B2), "$4800");
    assert_eq!(p.results.display(1, B2), "$12,100.00");
    w.rt.click("table-0-clear-filter");
    w.rt.frame(FRAME);
    assert_eq!(w.at("table-0-B2"), first);
}

#[test]
fn filtering_by_formula_result_tracks_recalculation_and_column_edits() {
    let mut w = Window::open();
    w.menu("table-0-row-2", "filter:3:2");
    assert!(w.rt.find("table-0-B2").is_none());
    w.rt.click("table-0-B3");
    w.keys("3400\n");
    let p = w.rt.state.project();
    assert_eq!(p.tables[0].visible_rows().collect::<Vec<_>>(), [0]);
    assert_eq!(p.active.1.row, 0);
    w.menu("table-0-col-3", "col-left");
    let t = &w.rt.state.project().tables[0];
    assert_eq!(t.filter.as_ref().unwrap().col, 4);
    assert_eq!(t.visible_rows().count(), 1);
    w.menu("table-0-col-4", "delete-cols");
    let t = &w.rt.state.project().tables[0];
    assert!(t.filter.is_none());
    assert_eq!(t.visible_rows().count(), 6);
    assert_eq!(t.sheet.input(Pos::new(1, 2)), "3400");
}

#[test]
fn frozen_headers_stay_selectable_while_the_rest_of_the_grid_pans() {
    let mut w = Window::open();
    let (x, y) = w.at("table-0-resize");
    w.drag((x, y), (x + 900.0, y + 600.0));
    w.menu("table-0-row-0", "freeze-row");
    w.menu("table-0-col-0", "freeze-col");
    let pan = |w: &mut Window, dx: f32, dy: f32| {
        let mut ev = WheelEvent::new(dx, dy).precise(true);
        (ev.x, ev.y) = w.at("table-0-E9");
        w.rt.pointer_move(ev.x, ev.y);
        w.rt.wheel_event(ev);
        w.rt.frame(FRAME);
    };
    let p = w.rt.state.project();
    let [x, y] = p.tables[0].position.get();
    let [dx, dy] = p.pan.get();
    pan(&mut w, -x - dx - 80.0, -y - dy - view::TITLE - 80.0);
    let pin = w.at("table-0-A1");
    let (x, y) = w.at("table-0-E9");
    pan(&mut w, -24.0, -20.0);
    assert_eq!(w.at("table-0-A1"), pin);
    assert_eq!(w.at("table-0-E9"), (x - 24.0, y - 20.0));
    w.rt.click("table-0-A1");
    assert_eq!(w.rt.state.project().active, (0, Pos::new(0, 0)));
    w.menu("table-0-row-0", "freeze-row");
    assert!(!w.rt.state.project().tables[0].freeze_row);
}

#[test]
fn sort_and_format_touch_only_visible_rows() {
    let mut w = Window::open();
    w.rt.click("table-0-A4");
    w.keys("Online\n");
    w.menu("table-0-col-0", "filter:0:1");
    w.menu("table-0-col-1", "sort-up");
    w.drag(w.at("table-0-B2"), w.at("table-0-B4"));
    w.rt.click("italic");
    w.menu("table-0-col-0", "filter-clear");
    let sheet = &w.rt.state.project().tables[0].sheet;
    for (row, input, italic) in [(1, "$2400", true), (2, "$3200", false), (3, "$4800", true)] {
        let p = Pos::new(1, row);
        assert_eq!(sheet.input(p), input);
        assert_eq!(sheet.style(p).italic, italic);
    }
}

#[test]
fn no_matches_without_a_header_keeps_the_menu_but_blocks_hidden_edits() {
    let mut w = Window::open();
    w.rt.click("table-0-title");
    w.rt.click("inspector-toggle");
    w.rt.click("table-header");
    w.rt.click("inspector-toggle");
    let before = w.rt.state.project().tables[0].sheet.clone();
    w.menu("table-0-col-0", "filter:0:blank");
    assert!(w.rt.find("table-0-A1").is_none());
    w.keys("42\n");
    w.menu("table-0-col-0", "filter-clear");
    assert!(w.rt.find("table-0-A1").is_some());
    assert_eq!(w.rt.state.project().tables[0].sheet, before);

    w.menu("table-0-col-0", "filter:0:2");
    w.rt.click("table-0-col-1");
    let p = w.rt.state.project();
    assert_eq!(p.active.1, Pos::new(1, 2));
    assert_eq!(p.structure_range().to_string(), "B1:B6");
    w.menu("table-0-col-1", "copy");
    w.menu("table-1-A4", "paste");
    w.rt.frame(FRAME);
    let summary = &w.rt.state.project().tables[1].sheet;
    assert_eq!(summary.input(Pos::new(0, 3)), "$3200");
    assert_eq!(summary.input(Pos::new(0, 4)), "Peak sales");
}
