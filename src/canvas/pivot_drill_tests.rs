use super::persistence_tests::Workspace;
use super::*;
use crate::engine::{Value, value::ErrorKind};
use serde_json::json;

fn snapshot(w: &Window, col: u32) -> Value {
    let p = w.rt.state.project();
    p.results.value(p.tables.len() - 1, Pos::new(col, 1))
}

fn double(w: &mut Window, i: usize, at: Pos) {
    w.rt.update(|s, tx| {
        for clicks in [1, 2] {
            for phase in [rune::Phase::Down, rune::Phase::Up] {
                let press = commands::Press {
                    phase,
                    at: None,
                    clicks,
                    shift: false,
                    cmd: false,
                    cancelled: false,
                };
                s.pointer(i, commands::Target::Cell(at), press, tx);
            }
        }
    });
    w.rt.frame(FRAME);
}

#[test]
fn fb4_source_rows_are_captioned_as_a_copy_from_that_moment() {
    let file = Workspace::new();
    let mut w = file.open();
    let i = w.with_table("Orders", &[["Item", "Amount"], ["A", "10"], ["B", "20"]]);
    w.act("add-pivot");
    double(&mut w, i + 1, B2);
    let copy = w.rt.state.project().tables.len() - 1;
    assert!(w.table(copy).show_caption);
    assert!(
        w.table(copy)
            .caption
            .contains("when this table was created")
    );
    w.go(i, 1, 1);
    w.keys("99\n");
    assert_eq!(
        w.rt.state.project().results.value(copy, B2),
        Value::Num(10.0)
    );
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let w = file.open();
    assert!(w.table(copy).show_caption);
    assert!(
        w.table(copy)
            .caption
            .contains("when this table was created")
    );
}

#[test]
fn pivot_drill_keeps_plain_text_identifiers_and_constant_errors() {
    let file = Workspace::new();
    let mut w = file.open();
    let i = w.with_table(
        "Text",
        &[
            ["Kind", "Identifier", "Amount", "Error", "=B1"],
            ["A", "x", "$10", "=1/0", "=B2"],
            ["B", "y", "$20", "=1/0", "=-B3"],
        ],
    );
    w.go(i, 1, 0);
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(1, 2)));
    w.act("text");
    for (row, word) in [(0, "00100"), (1, "00123"), (2, "=1+1")] {
        w.go(i, 1, row);
        w.keys(&format!("{word}\n"));
    }
    w.rt.update(|s, _| {
        s.project_mut().tables[i].rules.push(rules::Rule {
            area: [2, 2, 1, 2],
            test: rules::Test::More,
            values: vec!["5".into()],
            fill: Some(Tint::Red),
            color: None,
            bold: true,
        })
    });
    w.go(i, 0, 1);
    w.act("add-pivot");
    w.choose_group("pivot-rows-0", "remove");
    w.choose_group("pivot-add-rows", "0");
    w.go(i + 1, 1, 3);
    w.menu(&format!("table-{}-B4", i + 1), "pivot-source-rows");
    let p = w.rt.state.project();
    let t = p.tables.last().unwrap();
    assert_eq!(t.sheet.input(Pos::new(1, 0)), "00100");
    assert_eq!(t.sheet.input(Pos::new(1, 1)), "00123");
    assert_eq!(t.sheet.input(Pos::new(1, 2)), "=1+1");
    assert_eq!(snapshot(&w, 4), Value::text("00123"));
    assert_eq!(t.sheet.input(Pos::new(4, 0)), "00100");
    assert_eq!(
        p.results.value(p.tables.len() - 1, Pos::new(4, 2)),
        Value::Err(ErrorKind::Value)
    );
    assert_eq!(t.sheet.style(Pos::new(2, 1)).fill, Some(Tint::Red));
    let error = Value::Err(ErrorKind::Div0);
    assert_eq!(snapshot(&w, 3), error);
    let name = t.name.clone();
    w.agent(
        "write_cells",
        json!({"table":name,"start":"F2","rows":[["=ISERROR(D2)","=SUM(D2:D3)"]]}),
    )
    .unwrap();
    assert_eq!(snapshot(&w, 5), Value::Bool(true));
    assert_eq!(snapshot(&w, 6), error);
    w.agent(
        "write_cells",
        json!({"table":name,"start":"A4","rows":[["C"]]}),
    )
    .unwrap();
    assert!(
        w.rt.state
            .project()
            .tables
            .last()
            .unwrap()
            .sheet
            .input(Pos::new(3, 3))
            .is_empty()
    );
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    let p = w.rt.state.project();
    assert_eq!(
        p.tables.last().unwrap().sheet.input(Pos::new(1, 1)),
        "00123"
    );
    assert_eq!(snapshot(&w, 4), Value::text("00123"));
    assert_eq!(snapshot(&w, 5), Value::Bool(true));
    assert_eq!(snapshot(&w, 6), error);
}

#[test]
fn pivot_drill_copies_known_records_values_formats_undo_and_reopening() {
    let file = Workspace::new();
    let mut w = file.open();
    let i = w.with_table(
        "Orders",
        &[
            ["Region", "Date", "Sales", "Computed"],
            ["North", "3/1/2026", "$10", "=C2*2"],
            ["North", "3/2/2026", "$20", "=C3*2"],
            ["South", "3/1/2026", "$30", "=C4*2"],
            ["Total", "", "=SUM(C2:C4)", "=SUM(D2:D4)"],
        ],
    );
    w.act("add-pivot");
    w.choose_group("pivot-add-cols", "1");
    w.choose_group("pivot-cols-0", "Month");
    let before = w.rt.state.project().tables.len();
    double(&mut w, i + 1, Pos::new(1, 1));
    let p = w.rt.state.project();
    let t = p.tables.last().unwrap();
    assert_eq!(t.name, "Orders: North, March 2026");
    assert_eq!((t.cols, t.rows), (4, 3));
    assert!(t.pivot.is_none() && t.sheet.header);
    assert_eq!(p.results.display(before, Pos::new(2, 1)), "$10.00");
    assert_eq!(t.sheet.input(Pos::new(3, 1)), "20");
    assert_eq!(t.sheet.input(Pos::new(3, 2)), "40");
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables.len(), before);
    w.go(i + 1, 3, 3);
    w.menu(&format!("table-{}-D4", i + 1), "pivot-source-rows");
    let t = w.rt.state.project().tables.last().unwrap();
    assert_eq!(t.rows, 4);
    assert!(t.name.contains("Grand Total"));
    let saved = t.sheet.cells().clone();
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(
        file.open()
            .rt
            .state
            .project()
            .tables
            .last()
            .unwrap()
            .sheet
            .cells(),
        &saved
    );
}

#[test]
fn pivot_drill_follows_filters_and_limits() {
    let mut w = Window::open();
    let i = w.with_table(
        "Amounts",
        &[
            ["Kind", "Shop", "Amount"],
            ["A", "Old", "1"],
            ["B", "New", "10"],
            ["C", "New", "5"],
            ["D", "New", "4"],
            ["E", "New", "3"],
            ["F", "New", "2"],
            ["G", "New", "1"],
            ["", "New", ""],
        ],
    );
    w.act("add-pivot");
    w.choose_group("pivot-rows-0", "remove");
    w.choose_group("pivot-add-rows", "0");
    w.choose_group("pivot-rows-0", "sort:0:true");
    w.choose_group("pivot-rows-0", "top:0:false:5");
    w.choose_group("pivot-add-filter", "1");
    w.choose_group("pivot-filter-0", "is:1");
    w.menu(&format!("table-{}-B6", i + 1), "pivot-source-rows");
    let t = w.rt.state.project().tables.last().unwrap();
    assert_eq!(t.rows, 2);
    assert_eq!(t.sheet.input(Pos::new(0, 1)), "F");
    w.shortcut('z');
    w.menu(&format!("table-{}-B7", i + 1), "pivot-source-rows");
    assert_eq!(w.rt.state.project().tables.last().unwrap().rows, 6);
    w.shortcut('z');
    w.choose_group("pivot-rows-0", "all");
    w.menu(&format!("table-{}-B8", i + 1), "pivot-source-rows");
    assert_eq!(w.rt.state.project().tables.last().unwrap().rows, 7);
}

#[test]
fn pivot_drill_accepts_data_edits_cancels_drags_and_respects_table_limits() {
    let mut w = Window::open();
    let i = w.with_table("Live", &[["Kind", "Amount"], ["A", "1"], ["B", "2"]]);
    w.act("add-pivot");
    let before = w.rt.state.project().tables.len();
    w.rt.update(|s, tx| {
        for phase in [rune::Phase::Down, rune::Phase::Move, rune::Phase::Up] {
            s.pointer(
                i + 1,
                commands::Target::Cell(B2),
                commands::Press {
                    phase,
                    at: None,
                    clicks: 2,
                    shift: false,
                    cmd: false,
                    cancelled: false,
                },
                tx,
            );
        }
    });
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().tables.len(), before);
    w.go(i + 1, 1, 1);
    w.rt.update(|s, tx| {
        s.context_menu(
            i + 1,
            commands::Target::Cell(B2),
            format!("table-{}-B2", i + 1),
            tx,
        )
    });
    w.rt.frame(FRAME);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[i].sheet.enter(B2, "7");
        p.recalculate();
    });
    w.rt.frame(FRAME);
    w.pick("pivot-source-rows");
    assert_eq!(
        w.rt.state.project().tables.last().unwrap().sheet.input(B2),
        "7"
    );
    let rows = vec![["a", "1"]; 2000];
    let i = w.with_table("Large", &rows);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[i].sheet.header = false;
        p.recalculate();
    });
    w.act("add-pivot");
    let before = w.rt.state.project().tables.len();
    double(&mut w, i + 1, B2);
    assert_eq!(w.rt.state.project().tables.len(), before);
    assert!(w.rt.state.notice.unwrap().contains("too many"));
}

#[test]
fn pivot_drill_checks_stale_targets_and_keeps_formula_clicks() {
    let mut w = Window::open();
    let i = w.with_table("Groups", &[["Kind", "Amount"], ["A", "1"], ["B", "2"]]);
    w.act("add-pivot");
    let before = w.rt.state.project().tables.len();
    w.rt.pointer_down(
        w.at(&format!("table-{}-B2", i + 1)).0,
        w.at(&format!("table-{}-B2", i + 1)).1,
    );
    w.rt.pointer_up(
        w.at(&format!("table-{}-B2", i + 1)).0,
        w.at(&format!("table-{}-B2", i + 1)).1,
    );
    w.rt.frame(FRAME);
    w.rt.update(|s, tx| {
        s.context_menu(
            i + 1,
            commands::Target::Cell(B2),
            format!("table-{}-B2", i + 1),
            tx,
        )
    });
    w.rt.frame(FRAME);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[i].sheet.enter(Pos::new(0, 1), "Z");
        p.recalculate();
    });
    w.rt.frame(FRAME);
    w.pick("pivot-source-rows");
    assert_eq!(w.rt.state.project().tables.len(), before);
    assert!(w.rt.state.notice.unwrap().contains("changed"));
    w.go(0, 0, 1);
    w.keys("=");
    double(&mut w, i + 1, B2);
    assert_eq!(w.rt.state.project().tables.len(), before);
    assert!(w.rt.state.input.text.contains("'Groups Pivot'::B2"));
}
