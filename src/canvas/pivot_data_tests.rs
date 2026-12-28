use super::persistence_tests::Workspace;
use super::*;
use crate::engine::{Value, value::ErrorKind};
use serde_json::json;

fn result(w: &Window, row: u32) -> Value {
    let p = w.rt.state.project();
    p.results.value(p.tables.len() - 1, Pos::new(1, row))
}

#[test]
fn pivot_data_reads_groups_totals_dynamic_items_and_saved_formulas() {
    let file = Workspace::new();
    let mut w = file.open();
    let i = w.with_table(
        "Orders",
        &[
            ["Region", "Month", "Sales"],
            ["North", "March", "$10"],
            ["North", "April", "$20"],
            ["South", "March", "$30"],
        ],
    );
    w.act("add-pivot");
    w.choose_group("pivot-add-cols", "1");
    w.choose_group("pivot-add-values", "2");
    w.choose_group("pivot-values-1", "% of Grand Total");
    let j = w.with_table("Read", &[
        ["Group", "Result"],
        ["North", "=GETPIVOTDATA(\"Sales (Sum)\",'Orders Pivot'::A1,\"Region\",A2)"],
        ["March", "=GETPIVOTDATA(\"Sales (Sum)\",'Orders Pivot'::B2,\"Month\",A3)"],
        ["All", "=GETPIVOTDATA(\"Sales (Sum)\",'Orders Pivot'::A1)"],
        ["Leaf", "=GETPIVOTDATA(\"Sales (Sum)\",'Orders Pivot'::A1,\"Month\",\"March\",\"Region\",\"North\")"],
        ["Share", "=GETPIVOTDATA(\"Sum of Sales, % of Grand Total\",'Orders Pivot'::A1,\"Region\",\"North\",\"Month\",\"April\")"],
    ]);
    for (row, amount) in [(1, 30.0), (2, 40.0), (3, 60.0), (4, 10.0)] {
        assert_eq!(result(&w, row), Value::Num(amount));
    }
    assert_eq!(w.rt.state.project().results.display(j, B2), "$30.00");
    let (bytes, notice) = xlsx::workbook(w.rt.state.project()).unwrap();
    let parts = super::files_tests::excel_parts(&bytes);
    let xml = &parts[&format!("xl/worksheets/sheet{}.xml", j + 1)];
    assert!(!xml.contains("<f>") && xml.contains("<v>30</v>"));
    assert!(notice.contains("Some formulas"));
    w.go(i, 2, 1);
    w.keys("15\n");
    assert_eq!(result(&w, 1), Value::Num(35.0));
    w.go(i, 0, 2);
    w.keys("South\n");
    assert_eq!(result(&w, 5), Value::Err(ErrorKind::NA));
    w.shortcut('z');
    w.go(j, 0, 1);
    w.keys("South\n");
    assert_eq!(result(&w, 1), Value::Num(30.0));
    w.shortcut('z');
    assert_eq!(result(&w, 1), Value::Num(35.0));
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(result(&file.open(), 1), Value::Num(35.0));
}

#[test]
fn pivot_data_parent_averages_change_even_when_displayed_cells_do_not() {
    let mut w = Window::open();
    let i = w.with_table(
        "Orders",
        &[
            ["Region", "Month", "Sales"],
            ["North", "March", "10"],
            ["North", "April", "20"],
            ["South", "March", "30"],
        ],
    );
    w.act("add-pivot");
    w.choose_group("pivot-add-rows", "1");
    w.choose_group("pivot-values-0", "Average");
    w.with_table(
        "Read",
        &[
            ["Group", "Result"],
            [
                "North",
                "=GETPIVOTDATA(\"Sales\",'Orders Pivot'::A1,\"Region\",\"North\")",
            ],
        ],
    );
    assert_eq!(result(&w, 1), Value::Num(15.0));
    let before = w.rt.state.project().tables[i + 1].sheet.cells().clone();
    w.agent("write_cells", json!({"table":"Orders","start":"A5","rows":[["North","March","10"],["South","March","30"]]})).unwrap();
    assert_eq!(w.rt.state.project().tables[i + 1].sheet.cells(), &before);
    assert_eq!(result(&w, 1), Value::Num(40.0 / 3.0));
    w.agent("write_cells", json!({"table":"Orders","start":"A2","rows":[["North","March","0.1"],["North","April","0.2"],["South","March","0"],["","",""],["","",""]]})).unwrap();
    assert_eq!(result(&w, 1), Value::Num(0.15));
}

#[test]
fn pivot_data_reports_missing_groups_and_preserves_errors_and_counts() {
    let mut w = Window::open();
    let i = w.with_table(
        "Errors",
        &[
            ["Kind", "Amount"],
            ["A", "=1/0"],
            ["B", "5"],
            ["B", "7"],
            ["", "4"],
        ],
    );
    w.act("add-pivot");
    w.with_table(
        "Read",
        &[
            ["Case", "Result"],
            [
                "Error",
                "=GETPIVOTDATA(\"Amount\",'Errors Pivot'::A1,\"Kind\",\"A\")",
            ],
            [
                "Missing",
                "=GETPIVOTDATA(\"Amount\",'Errors Pivot'::A1,\"Kind\",\"Z\")",
            ],
            ["Measure", "=GETPIVOTDATA(\"Missing\",'Errors Pivot'::A1)"],
            ["Anchor", "=GETPIVOTDATA(\"Amount\",Errors::A1)"],
            [
                "Pairs",
                "=GETPIVOTDATA(\"Amount\",'Errors Pivot'::A1,\"Kind\")",
            ],
            [
                "Omitted",
                "=GETPIVOTDATA(\"Amount\",'Errors Pivot'::A1,\"Kind\",)",
            ],
        ],
    );
    for (row, error) in [
        (1, ErrorKind::Div0),
        (2, ErrorKind::NA),
        (3, ErrorKind::NA),
        (4, ErrorKind::Ref),
        (5, ErrorKind::Value),
        (6, ErrorKind::Value),
    ] {
        assert_eq!(result(&w, row), Value::Err(error));
    }
    w.go(i + 1, 0, 1);
    w.choose_group("pivot-values-0", "Count");
    assert_eq!(result(&w, 1), Value::Num(1.0));
    w.go(i, 1, 1);
    w.keys("=GETPIVOTDATA(\"Amount\",'Errors Pivot'::A1)\n");
    assert!(w.rt.state.project().tables[i + 1].failed);
    w.shortcut('z');
    assert!(!w.rt.state.project().tables[i + 1].failed);
}

#[test]
fn pivot_data_does_not_combine_number_and_text_identifiers() {
    let mut w = Window::open();
    w.with_table("SKUs", &[["SKU", "Sales"], ["7", "10"], ["'007", "20"]]);
    w.act("add-pivot");
    w.with_table(
        "Identifiers",
        &[
            ["Case", "Result"],
            [
                "Text",
                "=GETPIVOTDATA(\"Sales\",'SKUs Pivot'::A1,\"SKU\",\"007\")",
            ],
            [
                "Number",
                "=GETPIVOTDATA(\"Sales\",'SKUs Pivot'::A1,\"SKU\",7)",
            ],
        ],
    );
    assert_eq!(result(&w, 1), Value::Err(ErrorKind::NA));
    assert_eq!(result(&w, 2), Value::Num(10.0));
}

#[test]
fn pivot_data_function_search_and_plain_clicked_references_remain_available() {
    let mut w = Window::open();
    let i = w.with_table("Amounts", &[["Kind", "Amount"], ["A", "10"], ["B", "20"]]);
    w.act("add-pivot");
    w.go(0, 0, 1);
    w.rt.click("functions");
    w.keys("GETPIVOTDATA");
    assert!(w.rt.find("function-GETPIVOTDATA").is_some());
    w.rt.click("function-GETPIVOTDATA");
    assert_eq!(w.rt.state.input.text, "=GETPIVOTDATA()");
    w.keys("\x1b");
    w.go(0, 0, 1);
    w.keys("=");
    w.rt.update(|s, _| s.reveal_cell(i + 1, B2));
    w.rt.frame(FRAME);
    w.rt.click(&format!("table-{}-B2", i + 1));
    assert!(w.rt.state.input.text.contains("'Amounts Pivot'::B2"));
}

#[test]
fn pivot_data_follows_dates_filters_limits_and_displayed_shares() {
    let mut w = Window::open();
    let i = w.with_table(
        "Sales",
        &[
            ["Region", "Date", "Shop", "Sales"],
            ["A", "3/1/2026", "Old", "1"],
            ["B", "3/1/2026", "New", "2"],
            ["C", "3/1/2026", "New", "3"],
            ["D", "3/1/2026", "New", "4"],
            ["E", "3/1/2026", "New", "5"],
            ["F", "3/1/2026", "New", "6"],
            ["G", "3/1/2026", "New", "7"],
        ],
    );
    w.act("add-pivot");
    w.choose_group("pivot-rows-0", "remove");
    w.choose_group("pivot-add-rows", "0");
    w.choose_group("pivot-add-cols", "1");
    w.choose_group("pivot-cols-0", "Month");
    w.choose_group("pivot-add-filter", "2");
    w.choose_group("pivot-filter-0", "is:1");
    w.choose_group("pivot-rows-0", "top:0:false:5");
    w.choose_group("pivot-add-values", "3");
    w.choose_group("pivot-values-1", "% of Grand Total");
    w.with_table("Read", &[
        ["Case", "Result"],
        ["Retained", "=GETPIVOTDATA(\"Sales (Sum)\",'Sales Pivot'::A1,\"Date\",\"March 2026\",\"Region\",\"C\")"],
        ["Total", "=GETPIVOTDATA(\"Sales (Sum)\",'Sales Pivot'::A1)"],
        ["Share", "=GETPIVOTDATA(\"Sum of Sales, % of Grand Total\",'Sales Pivot'::A1,\"Region\",\"C\",\"Date\",\"March 2026\")"],
    ]);
    assert_eq!(result(&w, 1), Value::Num(3.0));
    assert_eq!(result(&w, 2), Value::Num(25.0));
    assert_eq!(result(&w, 3), Value::Num(3.0 / 25.0));
    w.go(i, 3, 2);
    w.keys("20\n");
    assert_eq!(result(&w, 1), Value::Err(ErrorKind::NA));
}
