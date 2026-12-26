use super::*;

#[test]
fn new_canvases_can_be_named_and_renamed_from_the_sidebar() {
    let mut w = Window::open();
    w.rt.click("new-canvas");
    w.keys("Forecast\n");
    assert_eq!(w.rt.state.current, 1);
    assert_eq!(w.rt.state.project().name, "Forecast");
    assert_eq!(w.rt.state.project().tables.len(), 1);
    assert!(w.rt.state.project().tables[0].sheet.cells().is_empty());

    w.rt.click("rename-canvas");
    let duplicate = w.rt.state.projects[0].name.to_uppercase();
    w.keys(&format!("{duplicate}\n"));
    assert_eq!(w.rt.state.project().name, "Forecast");
    w.keys("Q2 budget\n");
    assert_eq!(w.rt.state.project().name, "Q2 budget");
    w.rt.click("rename-canvas");
    w.keys("Discard me\x1b");
    assert_eq!(w.rt.state.project().name, "Q2 budget");
    // A table selected by its title is the one the sidebar marks.
    let marked = |w: &Window| [0, 1].map(|i| w.rt.state.projects[0].marks_table(i));
    w.rt.click("project-0");
    w.rt.click("table-0-B2");
    assert_eq!(marked(&w), [true, false]);
    w.rt.click("table-1-title");
    assert_eq!(marked(&w), [false, true]);
    // A double-click renames too.
    w.rt.click("project-1");
    w.rt.click("project-1");
    w.keys("Q3 budget\n");
    assert_eq!(w.rt.state.project().name, "Q3 budget");
}

#[test]
fn search_finds_canvas_and_table_names_without_typing_into_cells() {
    let mut w = Window::open();
    w.rt.click("new-canvas");
    w.keys("Forecast\n");
    w.rt.click("table-0-B2");
    w.keys("42");
    w.rt.click("canvas-search");
    w.keys("FoRe");
    assert!(w.rt.find("project-0").is_none());
    assert!(w.rt.find("project-1").is_some());
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "42");

    w.rt.click("clear-search");
    assert!(w.rt.find("project-0").is_some());
    w.rt.click("canvas-search");
    w.keys("reVeNue");
    assert!(w.rt.find("project-1").is_none());
    w.keys("\n");
    assert_eq!(w.rt.state.current, 0);
    assert_eq!(w.rt.state.project().tables[1].sheet.input(B2), TOTAL);
}

#[test]
fn switching_commits_drafts_and_keeps_table_references_local_to_each_canvas() {
    let mut w = Window::open();
    let (x, y) = w.at("table-0-title");
    w.drag((x, y), (x + 14.0, y + 38.0));
    let moved = w.at("table-0-title");

    w.rt.click("new-canvas");
    w.keys("Forecast\n");
    w.rt.click("table-0-rename");
    w.keys("Revenue\n");
    w.rt.click("table-0-B2");
    w.keys("15\n");
    w.rt.click("add-table");
    w.keys("=Revenue::B2*2");
    w.rt.click("project-0");
    assert_eq!(w.at("table-0-title"), moved);
    assert_eq!(w.rt.state.project().selected, [0]);
    assert_eq!(w.rt.state.project().results.display(1, B2), "$12,000.00");

    w.rt.click("table-0-rename");
    w.keys("Net sales\n");
    w.rt.click("table-0-B2");
    w.keys("5000");
    w.rt.click("project-1");
    let forecast = w.rt.state.project();
    let a1 = Pos::new(0, 0);
    assert_eq!(forecast.active, (1, a1));
    assert_eq!(forecast.tables[0].name, "Revenue");
    assert_eq!(forecast.tables[1].sheet.input(a1), "=Revenue::B2*2");
    assert_eq!(forecast.results.display(1, a1), "30");

    w.rt.click("project-0");
    let original = w.rt.state.project();
    assert_eq!(original.active, (0, B2));
    assert_eq!(
        original.tables[1].sheet.input(B2),
        "=SUM('Net sales'::B2:B5)"
    );
    assert_eq!(original.results.display(1, B2), "$12,200.00");
}
