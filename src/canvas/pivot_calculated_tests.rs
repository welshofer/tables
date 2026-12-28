use super::persistence_tests::Workspace;
use super::*;
use crate::engine::{Value, value::ErrorKind};
use serde_json::json;

fn add(w: &mut Window, text: &str) {
    w.choose_group("pivot-add-values", "calculated");
    w.keys(&format!("{text}\n"));
}

#[test]
fn pivot_calculated_binding_only_duplicate_drags_keep_the_original_measure() {
    let mut w = Window::open();
    let i = sales(&mut w);
    w.go(i - 1, 0, 2);
    w.keys("North\n");
    w.go(i, 0, 1);
    w.choose_group("pivot-values-1", "remove");
    add(&mut w, "Commission = Sales * 0.1");
    w.choose_group("pivot-values-1", "up");
    w.choose_group("pivot-add-values", "1");
    let from = w.at("pivot-values-2");
    let (x, y) = w.at("pivot-values-1");
    w.drag(from, (x, y - 8.0));
    w.choose_group("pivot-values-1", "Average");
    assert_eq!(amount(&w, i, 1, 1), Value::Num(30.0));
}

fn amount(w: &Window, table: usize, col: u32, row: u32) -> Value {
    w.rt.state
        .project()
        .results
        .value(table, Pos::new(col, row))
}

fn sales(w: &mut Window) -> usize {
    let i = w.with_table(
        "Sales",
        &[
            ["Region", "Sales", "Costs"],
            ["North", "100", "60"],
            ["South", "200", "100"],
        ],
    );
    w.act("add-pivot");
    i + 1
}

#[test]
fn pivot_calculated_headerless_source_moves_keep_bound_operands() {
    let mut w = Window::open();
    let i = w.with_table("Orders", &[["North", "100", "60"], ["South", "200", "100"]]);
    w.go(i, 0, 0);
    w.act("header");
    w.act("add-pivot");
    add(&mut w, "Profit = \"Column B\" - \"Column C\"");
    assert_eq!(amount(&w, i + 1, 3, 1), Value::Num(40.0));
    w.menu(&format!("table-{i}-col-2"), "move-cols-left");
    assert_eq!(amount(&w, i + 1, 3, 1), Value::Num(40.0));
}

#[test]
fn pivot_calculated_drag_commits_the_remapped_operand_bindings() {
    let mut w = Window::open();
    let i = sales(&mut w);
    add(&mut w, "Profit = Sales - Costs");
    let from = w.at("pivot-values-0");
    let (x, y) = w.at("pivot-values-1");
    w.drag(from, (x, y + 8.0));
    assert_eq!(amount(&w, i, 3, 1), Value::Num(40.0));
}

#[test]
fn pivot_calculated_headerless_edit_uses_current_operand_names() {
    let mut w = Window::open();
    let i = w.with_table("Orders", &[["North", "100", "60"], ["South", "200", "100"]]);
    w.go(i, 0, 0);
    w.act("header");
    w.act("add-pivot");
    add(&mut w, "Tax = \"Column B\" * 0.1");
    w.menu(&format!("table-{i}-col-2"), "move-cols-left");
    w.go(i + 1, 3, 1);
    w.choose_group("pivot-values-2", "calculation");
    w.keys("\n");
    assert_eq!(amount(&w, i + 1, 3, 1), Value::Num(10.0));
    w.choose_group("pivot-values-2", "calculation");
    w.keys("Tax = (\"Column C\" - \"Column B\") * 0.1\n");
    assert_eq!(amount(&w, i + 1, 3, 1), Value::Num(4.0));
}

#[test]
fn pivot_calculated_differences_do_not_read_synthetic_source_cells() {
    let mut w = Window::open();
    w.with_table("Before", &[["X", "Y"], ["1", "2"]]);
    let i = sales(&mut w);
    add(&mut w, "Profit = Sales - Costs");
    w.choose_group("pivot-values-2", "Difference from Previous");
    assert_eq!(amount(&w, i, 3, 2), Value::Num(60.0));
}

#[test]
fn pivot_calculated_new_dependencies_follow_remaining_creation_order() {
    let mut w = Window::open();
    let i = sales(&mut w);
    add(&mut w, "Tax = Sales * 0.1");
    add(&mut w, "Profit = Sales - Costs");
    w.choose_group("pivot-values-2", "remove");
    add(&mut w, "Margin = Profit / Sales");
    assert_eq!(amount(&w, i, 4, 1), Value::Num(0.4));
}

#[test]
fn pivot_calculated_validation_visits_names_after_division_errors() {
    let mut w = Window::open();
    let i = sales(&mut w);
    add(&mut w, "Profit = Sales - Costs");
    add(&mut w, "Ratio = Sales / Costs");
    w.choose_group("pivot-values-3", "calculation");
    w.keys("Ratio = Costs / Profit - Target\n");
    assert_eq!(amount(&w, i, 4, 1), Value::Num(100.0 / 60.0));
}

#[test]
fn pivot_calculated_duplicate_measures_do_not_rebind_existing_values() {
    let mut w = Window::open();
    let i = sales(&mut w);
    add(&mut w, "Profit = Sales - Costs");
    w.choose_group("pivot-add-values", "1");
    w.choose_group("pivot-values-3", "% of Grand Total");
    assert_eq!(amount(&w, i, 3, 1), Value::Num(40.0));
}

#[test]
fn pivot_calculated_uses_group_aggregates_chains_undo_and_reopens() {
    let file = Workspace::new();
    let mut w = file.open();
    let i = w.with_table(
        "Orders",
        &[
            ["Region", "Sales", "Costs"],
            ["North", "100", "60"],
            ["North", "50", "30"],
            ["South", "200", "100"],
        ],
    );
    w.act("add-pivot");
    add(&mut w, "Profit = Sales - Costs");
    add(&mut w, "Margin = Profit / Sales");
    assert_eq!(amount(&w, i + 1, 3, 1), Value::Num(60.0));
    assert_eq!(amount(&w, i + 1, 4, 1), Value::Num(0.4));
    assert_eq!(amount(&w, i + 1, 4, 3), Value::Num(160.0 / 350.0));
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[i + 1].cols, 4);
    w.choose_group("pivot-values-2", "calculation");
    w.keys("\n");
    w.act("redo");
    assert_eq!(w.rt.state.project().tables[i + 1].cols, 5);
    w.go(i, 2, 1);
    w.keys("80\n");
    assert_eq!(amount(&w, i + 1, 3, 1), Value::Num(40.0));
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    assert_eq!(amount(&w, i + 1, 4, 1), Value::Num(40.0 / 150.0));
}

#[test]
fn pivot_calculated_named_parent_reads_and_agent_totals_recompute_ratios() {
    let mut w = Window::open();
    let i = w.with_table(
        "Orders",
        &[
            ["Region", "Product", "Sales", "Costs"],
            ["North", "Coffee", "100", "60"],
            ["North", "Tea", "50", "10"],
            ["South", "Coffee", "200", "100"],
        ],
    );
    w.act("add-pivot");
    w.choose_group("pivot-add-rows", "1");
    add(&mut w, "Profit = Sales - Costs");
    add(&mut w, "Margin = Profit / Sales");
    let j = w.with_table("Read", &[["Value"], [""]]);
    w.go(j, 0, 1);
    w.keys("=GETPIVOTDATA(\"Margin\",'Orders Pivot'::A1,\"Region\",\"North\")\n");
    assert_eq!(amount(&w, j, 0, 1), Value::Num(80.0 / 150.0));
    let args = json!({
                "table":"Orders", "rows":["Region"], "plain":true,
                "values":[{"column":"Sales","how":"sum"},{"column":"Costs","how":"sum"}],
                "calculated":["Profit = Sales - Costs","Margin = Profit / Sales"],
    });
    let reply = w.agent("summarize_table", args).unwrap();
    assert_eq!(reply["rows"][1][3].as_f64(), Some(80.0));
    assert_eq!(reply["rows"][3][4], json!(180.0 / 350.0));
    w.go(i, 2, 1);
    w.keys("0\n");
    assert_eq!(amount(&w, j, 0, 1), Value::Num(-20.0 / 50.0));
}

#[test]
fn pivot_calculated_refuses_unknown_names_and_cycles_and_keeps_typed_errors() {
    let mut w = Window::open();
    let i = w.with_table(
        "Orders",
        &[["Region", "Sales", "Costs"], ["North", "0", "10"]],
    );
    w.act("add-pivot");
    add(&mut w, "Profit = Missing - Costs");
    assert_eq!(w.rt.state.project().tables[i + 1].cols, 3);
    w.keys("\x1b");
    add(&mut w, "Profit = Sales - Costs");
    add(&mut w, "Margin = Margin / Sales");
    assert_eq!(w.rt.state.project().tables[i + 1].cols, 4);
    w.keys("\x1b");
    add(&mut w, "Margin = Profit / Sales");
    assert_eq!(amount(&w, i + 1, 4, 1), Value::Err(ErrorKind::Div0));
    w.choose_group("pivot-values-2", "calculation");
    w.keys("Profit = Sales + Costs\n");
    assert_eq!(amount(&w, i + 1, 3, 1), Value::Num(10.0));
    w.choose_group("pivot-values-0", "remove");
    w.choose_group("pivot-add-values", "1");
    w.choose_group("pivot-values-1", "calculation");
    w.keys("Profit = Sales + \"Costs\"\n");
    assert_eq!(amount(&w, i + 1, 2, 1), Value::Num(10.0));
}
