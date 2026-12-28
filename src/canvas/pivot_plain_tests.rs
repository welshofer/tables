use super::persistence_tests::Workspace;
use super::*;
use crate::engine::{Value, value::ErrorKind};
use serde_json::json;

#[test]
fn pivot_plain_conversion_freezes_values_keeps_charts_undo_and_reopening() {
    let file = Workspace::new();
    let mut w = file.open();
    let i = w.with_table(
        "Orders",
        &[["Store", "Sales"], ["101", "$10"], ["102", "$20"]],
    );
    w.act("add-pivot");
    let j = i + 1;
    let cells = w.rt.state.project().tables[j].sheet.cells().clone();
    w.tool("add-chart");
    w.rt.click("chart-type-pie");
    w.rt.frame(FRAME);
    assert_eq!(
        charts::shown_series(w.rt.state.project(), &w.rt.state.project().charts[0]),
        Some(1)
    );
    let range = w.rt.state.project().charts[0].range;
    w.go(j, 1, 1);
    w.act("plain-table");
    let p = w.rt.state.project();
    assert!(p.tables[j].pivot.is_none() && p.tables[j].grouped.is_none());
    assert_eq!(p.tables[j].sheet.cells(), &cells);
    assert_eq!(p.charts[0].range, range);
    assert_eq!(charts::shown_series(p, &p.charts[0]), Some(1));
    assert_eq!(charts::categories(p, 0), ["101", "102"]);
    w.rt.click("chart-0");
    w.rt.frame(FRAME);
    assert!(w.rt.find("chart-series-0").is_none());
    assert!(w.rt.find("chart-series-1").is_some());
    w.go(j, 0, 1);
    w.act("header-col");
    w.menu(&format!("table-{j}-col-0"), "move-cols-right");
    let p = w.rt.state.project();
    assert_eq!(charts::shown_series(p, &p.charts[0]), Some(0));
    assert_eq!(charts::categories(p, 0), ["101", "102"]);
    w.shortcut('z');
    w.shortcut('z');
    w.go(i, 1, 1);
    w.keys("15\n");
    assert_eq!(w.rt.state.project().results.display(j, B2), "$10.00");
    w.shortcut('z');
    w.shortcut('z');
    assert!(w.rt.state.project().tables[j].pivot.is_some());
    w.go(i, 1, 1);
    w.keys("25\n");
    assert_eq!(w.rt.state.project().results.display(j, B2), "$25.00");
    w.go(j, 1, 1);
    w.act("plain-table");
    w.keys("99\n");
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    assert!(w.rt.state.project().tables[j].pivot.is_none());
    assert_eq!(w.rt.state.project().results.display(j, B2), "$99.00");
    let p = w.rt.state.project();
    assert_eq!(charts::shown_series(p, &p.charts[0]), Some(1));
    assert_eq!(charts::categories(p, 0), ["101", "102"]);
}

#[test]
fn pivot_plain_single_summary_is_data_not_a_footer() {
    let mut w = Window::open();
    let i = w.with_table("Amounts", &[["Kind", "Amount"], ["A", "10"], ["B", "20"]]);
    w.act("add-pivot");
    w.choose_group("pivot-rows-0", "remove");
    w.tool("add-chart");
    w.go(i + 1, 0, 1);
    w.act("plain-table");
    assert!(!w.rt.state.project().tables[i + 1].footer);
    assert_eq!(charts::categories(w.rt.state.project(), 0), ["Grand Total"]);
    let read = w
        .agent(
            "summarize_table",
            json!({"table":"Amounts Pivot","values":[{"column":"Amount (Sum)","how":"sum"}]}),
        )
        .unwrap();
    assert_eq!(read["rows"][1][1], "30");
}

#[test]
fn pivot_plain_sorted_rows_keep_their_original_parent_groups() {
    let mut w = Window::open();
    let i = w.with_table(
        "Sales",
        &[
            ["Region", "Product", "Sales"],
            ["North", "Coffee", "10"],
            ["North", "Tea", "30"],
            ["South", "Coffee", "20"],
        ],
    );
    w.act("add-pivot");
    w.choose_group("pivot-add-rows", "1");
    w.tool("add-chart");
    w.go(i + 1, 2, 1);
    w.act("plain-table");
    w.act("sort-up");
    assert_eq!(
        charts::categories(w.rt.state.project(), 0),
        ["North · Coffee", "South · Coffee", "North · Tea"]
    );
    w.go(i + 1, 0, 3);
    w.act("delete");
    assert_eq!(charts::categories(w.rt.state.project(), 0)[2], "Tea");
    w.go(i + 1, 1, 3);
    w.act("delete");
    assert_eq!(charts::categories(w.rt.state.project(), 0)[2], "4");
}

#[test]
fn pivot_plain_title_paste_values_keeps_identifiers_and_the_copied_amount() {
    let mut w = Window::open();
    let i = w.with_table("Codes", &[["Kind", "Amount"], ["'007", "10"], ["A", "20"]]);
    w.act("add-pivot");
    let j = i + 1;
    w.shortcut('c');
    w.keys("\x1b");
    w.shortcut('v');
    assert_eq!(w.rt.state.project().tables.len(), j + 2);
    w.shortcut('z');
    w.go(i, 1, 1);
    w.keys("15\n");
    let k = w.with_table("Pasted", &[["Kind", "Amount"], ["", ""]]);
    w.go(k, 0, 0);
    w.act("paste-values");
    let p = w.rt.state.project();
    assert!(p.tables[k].pivot.is_none());
    assert_eq!(p.results.value(k, Pos::new(0, 1)), Value::text("007"));
    assert_eq!(p.results.value(k, B2), Value::Num(10.0));
    assert_eq!(p.results.value(j, B2), Value::Num(15.0));
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[k].rows, 2);
}

#[test]
fn pivot_plain_cell_paste_values_preserves_typed_errors() {
    let mut w = Window::open();
    let i = w.with_table(
        "Errors",
        &[["Kind", "Amount"], ["A", "=1/0"], ["B", "10"], ["C", "20"]],
    );
    w.act("add-pivot");
    w.go(i + 1, 1, 1);
    w.shortcut('c');
    w.go(0, 1, 1);
    w.act("paste-values");
    assert_eq!(
        w.rt.state.project().results.value(0, B2),
        Value::Err(ErrorKind::Div0)
    );
    w.rt.click(&format!("table-{}-title", i + 1));
    w.shortcut('c');
    w.keys("\x1b");
    let k = w.with_table("Report", &[["Kind", "Amount"], ["", ""]]);
    w.go(k, 0, 0);
    w.act("paste-values");
    assert_eq!(
        w.rt.state.project().results.value(k, B2),
        Value::Err(ErrorKind::Div0)
    );
}
