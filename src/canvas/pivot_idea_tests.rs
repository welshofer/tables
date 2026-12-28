use super::persistence_tests::Workspace;
use super::*;
use crate::engine::Value;
use serde_json::json;

fn orders(w: &mut Window) -> usize {
    let i = w.with_table(
        "Orders",
        &[
            ["Region", "Date", "Sales", "Costs"],
            ["North", "3/1/2026", "10", "2"],
            ["South", "3/2/2026", "20", "3"],
            ["North", "4/1/2026", "30", "4"],
        ],
    );
    w.act("add-pivot");
    i + 1
}

#[test]
fn pivot_idea_month_uses_calendar_dates_not_clock_values() {
    let mut w = Window::open();
    let i = w.with_table(
        "Timed",
        &[
            ["Time", "Date", "Sales"],
            ["09:00", "3/1/2026", "10"],
            ["09:00", "4/1/2026", "20"],
        ],
    );
    w.act("add-pivot");
    w.rt.click("pivot-idea-2");
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    assert_eq!(p.results.display(i + 1, Pos::new(0, 1)), "March 2026");
    assert_eq!(p.results.value(i + 1, B2), Value::Num(10.0));
    assert_eq!(p.results.display(i + 1, Pos::new(0, 2)), "April 2026");
    let mut w = Window::open();
    let i = w.with_table(
        "Clocks",
        &[["Time", "Sales"], ["09:00", "10"], ["10:00", "20"]],
    );
    w.act("add-pivot");
    w.rt.click("pivot-idea-2");
    w.rt.frame(FRAME);
    assert_eq!(
        w.rt.state.project().results.value(i + 1, B2),
        Value::Num(1.0)
    );
}

#[test]
fn pivot_idea_offers_a_summary_when_group_rows_would_not_fit() {
    let mut w = Window::open();
    let i = w.with_table("Many", &[["Kind", "Sales"]]);
    let rows: Vec<_> = (0..1999).map(|n| json!([format!("Kind {n}"), 1])).collect();
    w.agent(
        "write_cells",
        json!({"table":"Many","start":"A2","rows":rows}),
    )
    .unwrap();
    w.act("add-pivot");
    assert!(w.rt.state.project().tables[i + 1].failed);
    w.rt.click("pivot-idea-0");
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    assert!(!p.tables[i + 1].failed);
    assert_eq!(p.results.value(i + 1, B2), Value::Num(1999.0));
}

#[test]
fn pivot_idea_month_applies_with_one_click_undo_and_reopens() {
    let file = Workspace::new();
    let mut w = file.open();
    let i = orders(&mut w);
    for n in 0..4 {
        assert!(w.rt.find(&format!("pivot-idea-{n}")).is_some());
    }
    assert!(w.rt.find("pivot-idea-4").is_none());
    w.rt.click("pivot-idea-2");
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    assert_eq!(p.results.display(i, Pos::new(0, 1)), "March 2026");
    assert_eq!(p.results.value(i, B2), Value::Num(30.0));
    assert_eq!(p.tables[i].pivot.as_ref().unwrap().values.len(), 1);
    w.shortcut('z');
    assert_eq!(
        w.rt.state.project().tables[i].pivot.as_ref().unwrap().rows[0].col,
        0
    );
    w.rt.click("pivot-idea-2");
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    assert_eq!(
        w.rt.state.project().results.display(i, Pos::new(0, 1)),
        "March 2026"
    );
}

#[test]
fn pivot_idea_empty_pivot_keeps_layout_and_uses_accessibility() {
    let mut w = Window::open();
    let i = orders(&mut w);
    w.choose_group("pivot-rows-0", "remove");
    w.choose_group("pivot-values-0", "remove");
    w.choose_group("pivot-values-0", "remove");
    w.rt.click("pivot-grand-cols");
    w.rt.frame(FRAME);
    assert!(w.rt.state.project().tables[i].failed);
    assert!(w.rt.accessibility_action("pivot-idea-0", rune::a11y::Action::Click, None));
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    assert!(!p.tables[i].failed);
    assert!(!p.tables[i].pivot.as_ref().unwrap().layout.grand_totals[1]);
    assert_eq!(p.results.value(i, B2), Value::Num(40.0));
}

#[test]
fn pivot_idea_noop_keeps_redo_and_custom_pivots_have_no_ideas() {
    let mut w = Window::open();
    let i = orders(&mut w);
    w.agent(
        "write_cells",
        json!({"table":"Orders","start":"C2","rows":[["15"]]}),
    )
    .unwrap();
    w.shortcut('z');
    w.go(i, 0, 1);
    w.rt.click("pivot-idea-3");
    w.rt.frame(FRAME);
    w.act("redo");
    assert_eq!(w.rt.state.project().results.value(i, B2), Value::Num(45.0));
    w.go(i, 0, 1);
    w.choose_group("pivot-values-0", "Maximum");
    assert!(w.rt.find("pivot-idea-0").is_none());
}
