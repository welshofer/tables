use super::persistence_tests::Workspace;
use super::*;
use serde_json::json;

#[test]
fn pivot_chart_names_include_parents_and_follow_new_groups() {
    let mut w = Window::open();
    let i = w.with_table(
        "Orders",
        &[
            ["Region", "Month", "Sales", "Costs"],
            ["North", "March", "10", "1"],
            ["North", "April", "20", "2"],
            ["South", "March", "30", "3"],
        ],
    );
    w.act("add-pivot");
    w.choose_group("pivot-rows-0", "remove");
    w.choose_group("pivot-add-rows", "0");
    w.go(i + 1, 0, 0);
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(1, 2)));
    w.tool("add-chart");
    w.go(i + 1, 0, 1);
    w.choose_group("pivot-add-rows", "1");
    assert_eq!(
        charts::categories(w.rt.state.project(), 0),
        ["North · April", "North · March", "South · March"]
    );
    w.go(i, 1, 2);
    w.keys("May\n");
    assert_eq!(
        charts::categories(w.rt.state.project(), 0),
        ["North · March", "North · May", "South · March"]
    );
    w.shortcut('z');
    assert_eq!(
        charts::categories(w.rt.state.project(), 0),
        ["North · April", "North · March", "South · March"]
    );
}

#[test]
fn pivot_chart_default_summary_has_data_and_totals_are_not_series() {
    let mut w = Window::open();
    let i = w.with_table(
        "Sales",
        &[
            ["Region", "Year", "Sales"],
            ["North", "2025", "10"],
            ["South", "2026", "20"],
        ],
    );
    w.act("add-pivot");
    w.choose_group("pivot-rows-0", "remove");
    w.tool("add-chart");
    assert_eq!(charts::categories(w.rt.state.project(), 0), ["Grand Total"]);
    w.go(i + 1, 0, 1);
    w.choose_group("pivot-add-rows", "0");
    w.choose_group("pivot-add-cols", "1");
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.far = Some(Pos::new(p.tables[i + 1].cols - 1, p.tables[i + 1].rows - 1));
        p.active.1 = Pos::new(0, 0);
    });
    w.tool("add-chart");
    w.rt.click("chart-type-pie");
    w.rt.frame(FRAME);
    let total = w.rt.state.project().tables[i + 1].groups()[0][1];
    assert!(w.rt.find(&format!("chart-series-{total}")).is_none());
    assert_eq!(
        charts::categories(w.rt.state.project(), 1),
        ["North", "South"]
    );
    w.rt.click("chart-type-scatter");
    w.rt.frame(FRAME);
    assert!(w.rt.find("chart-1-point-C2").is_some());
    assert!(
        w.rt.find(&format!(
            "chart-1-point-{}2",
            crate::engine::col_name(total)
        ))
        .is_none()
    );
    assert!(w.rt.find("chart-1-point-C4").is_none());
}

#[test]
fn pivot_chart_pie_keeps_its_value_after_fields_move_undo_and_reopening() {
    let file = Workspace::new();
    let mut w = file.open();
    let i = w.with_table(
        "Accounts",
        &[
            ["Region", "Sales", "Costs"],
            ["North", "10", "4"],
            ["South", "20", "7"],
        ],
    );
    w.act("add-pivot");
    w.tool("add-chart");
    w.rt.click("chart-type-pie");
    w.rt.click("chart-series-2");
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().charts[0].series, Some(2));
    w.menu(&format!("table-{i}-col-2"), "move-cols-left");
    assert_eq!(w.rt.state.project().charts[0].series, Some(2));
    w.shortcut('z');
    assert_eq!(w.rt.state.project().charts[0].series, Some(2));
    w.go(i + 1, 0, 1);
    w.choose_group("pivot-values-1", "up");
    assert_eq!(w.rt.state.project().charts[0].series, Some(1));
    w.shortcut('z');
    assert_eq!(w.rt.state.project().charts[0].series, Some(2));
    w.choose_group("pivot-values-0", "remove");
    assert_eq!(w.rt.state.project().charts[0].series, Some(1));
    w.agent(
        "write_cells",
        json!({"table":"Accounts","start":"A4","rows":[["West","5","2"]]}),
    )
    .unwrap();
    assert_eq!(
        charts::categories(w.rt.state.project(), 0),
        ["North", "South", "West"]
    );
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    assert_eq!(w.rt.state.project().charts[0].series, Some(1));
    assert_eq!(
        charts::categories(w.rt.state.project(), 0),
        ["North", "South", "West"]
    );
}

#[test]
fn pivot_chart_pie_tracks_column_groups_and_renamed_measures() {
    let mut w = Window::open();
    let i = w.with_table(
        "Quarters",
        &[
            ["Region", "Quarter", "Sales", "Costs"],
            ["North", "Q1", "10", "4"],
            ["North", "Q2", "20", "7"],
            ["South", "Q1", "5", "2"],
            ["South", "Q2", "15", "3"],
        ],
    );
    w.act("add-pivot");
    w.choose_group("pivot-rows-0", "remove");
    w.choose_group("pivot-add-rows", "0");
    w.choose_group("pivot-add-cols", "1");
    w.tool("add-chart");
    w.rt.click("chart-type-pie");
    w.rt.click("chart-series-4");
    w.go(i + 1, 0, 1);
    w.choose_group("pivot-values-0", "remove");
    assert_eq!(w.rt.state.project().charts[0].series, Some(2));
    w.go(i, 3, 0);
    w.keys("Expenses\n");
    assert_eq!(w.rt.state.project().charts[0].series, Some(2));
    w.go(i + 1, 0, 1);
    w.choose_group("pivot-rows-0", "remove");
    assert_eq!(charts::categories(w.rt.state.project(), 0), ["Grand Total"]);
    assert_eq!(w.rt.state.project().charts[0].series, Some(2));
    w.shortcut('z');
    assert_eq!(
        charts::categories(w.rt.state.project(), 0),
        ["North", "South"]
    );
}

#[test]
fn pivot_chart_partial_quarter_ranges_follow_removed_measures() {
    let mut w = Window::open();
    let i = w.with_table(
        "Quarters",
        &[
            ["Region", "Quarter", "Sales", "Costs"],
            ["North", "Q1", "10", "4"],
            ["North", "Q2", "20", "7"],
            ["North", "Q3", "30", "8"],
            ["South", "Q1", "5", "2"],
            ["South", "Q2", "15", "3"],
            ["South", "Q3", "25", "6"],
        ],
    );
    w.act("add-pivot");
    w.choose_group("pivot-add-cols", "1");
    w.go(i + 1, 3, 0);
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(4, 2)));
    w.tool("add-chart");
    w.rt.click("chart-type-pie");
    w.rt.click("chart-series-4");
    w.go(i + 1, 0, 1);
    w.choose_group("pivot-values-0", "remove");
    let c = &w.rt.state.project().charts[0];
    assert_eq!(
        (c.range.min.col, c.range.max.col, c.series),
        (2, 2, Some(2))
    );
    w.shortcut('z');
    let c = &w.rt.state.project().charts[0];
    assert_eq!(
        (c.range.min.col, c.range.max.col, c.series),
        (3, 4, Some(4))
    );
}

#[test]
fn pivot_chart_column_field_order_keeps_the_same_combination() {
    let mut w = Window::open();
    let i = w.with_table(
        "Channels",
        &[
            ["Region", "Quarter", "Channel", "Sales"],
            ["North", "Q1", "Retail", "10"],
            ["North", "Q2", "Retail", "20"],
            ["North", "Q1", "Wholesale", "30"],
            ["North", "Q2", "Wholesale", "40"],
        ],
    );
    w.act("add-pivot");
    w.choose_group("pivot-add-cols", "1");
    w.choose_group("pivot-add-cols", "2");
    w.tool("add-chart");
    w.rt.click("chart-type-pie");
    w.rt.click("chart-series-3");
    w.go(i + 1, 3, 0);
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(4, 1)));
    w.tool("add-chart");
    w.rt.click("chart-stacked");
    w.go(i + 1, 0, 1);
    w.choose_group("pivot-cols-1", "up");
    let p = w.rt.state.project();
    assert_eq!(p.charts[0].series, Some(2));
    assert_eq!(p.tables[i + 1].sheet.input(Pos::new(2, 0)), "Retail · Q2");
    assert!(p.charts[1].unlinked);
}

#[test]
fn pivot_chart_duplicate_measure_edits_keep_the_chosen_occurrence() {
    let mut w = Window::open();
    let i = w.with_table(
        "Amounts",
        &[
            ["Kind", "Sales", "Costs"],
            ["A", "10", "2"],
            ["A", "20", "3"],
        ],
    );
    w.act("add-pivot");
    w.choose_group("pivot-add-values", "2");
    w.choose_group("pivot-values-2", "Average");
    w.tool("add-chart");
    w.rt.click("chart-type-pie");
    w.rt.click("chart-series-3");
    w.go(i + 1, 0, 1);
    w.choose_group("pivot-values-2", "Maximum");
    assert_eq!(w.rt.state.project().charts[0].series, Some(3));
    w.shortcut('z');
    assert_eq!(w.rt.state.project().charts[0].series, Some(3));
    w.choose_group("pivot-values-2", "Sum");
    w.go(i + 1, 2, 0);
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(3, 1)));
    w.tool("add-chart");
    w.go(i + 1, 0, 1);
    w.choose_group("pivot-values-2", "Average");
    let c = &w.rt.state.project().charts[1];
    assert_eq!((c.range.min.col, c.range.max.col), (2, 3));
    w.choose_group("pivot-values-2", "Sum");
    w.choose_group("pivot-values-1", "Average");
    let c = &w.rt.state.project().charts[1];
    assert_eq!((c.range.min.col, c.range.max.col), (2, 3));
    w.choose_group("pivot-values-1", "Sum");
    w.choose_group("pivot-add-values", "2");
    w.choose_group("pivot-values-3", "Average");
    w.choose_group("pivot-values-1", "remove");
    assert_eq!(w.rt.state.project().charts[0].series, Some(2));
    w.go(i + 1, 2, 0);
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(2, 1)));
    w.tool("add-chart");
    w.go(i + 1, 0, 1);
    w.choose_group("pivot-values-1", "remove");
    assert!(w.rt.state.project().charts[2].unlinked);
}

#[test]
fn pivot_chart_missing_groups_do_not_turn_into_totals() {
    let mut w = Window::open();
    let i = w.with_table(
        "Sales",
        &[
            ["Region", "Quarter", "Sales"],
            ["North", "Q1", "10"],
            ["North", "Q2", "20"],
        ],
    );
    w.act("add-pivot");
    w.choose_group("pivot-add-cols", "1");
    w.go(i + 1, 2, 0);
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(3, 1)));
    w.tool("add-chart");
    w.go(i, 1, 2);
    w.keys("Q3\n");
    assert!(w.rt.state.project().charts[0].unlinked);
    w.shortcut('z');
    assert!(!w.rt.state.project().charts[0].unlinked);
}

#[test]
fn pivot_chart_whole_values_follow_removed_row_labels() {
    let mut w = Window::open();
    let i = w.with_table(
        "Sales",
        &[
            ["Region", "Month", "Costs", "Sales"],
            ["North", "March", "2", "10"],
            ["North", "April", "3", "20"],
        ],
    );
    w.act("add-pivot");
    w.choose_group("pivot-add-rows", "1");
    w.go(i + 1, 2, 0);
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(3, 2)));
    w.tool("add-chart");
    w.rt.click("chart-type-pie");
    w.rt.click("chart-series-2");
    w.go(i + 1, 0, 1);
    w.choose_group("pivot-rows-1", "remove");
    assert_eq!(w.rt.state.project().charts[0].series, Some(1));
}
