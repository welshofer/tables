use super::*;

const A2: Pos = Pos::new(0, 1);
const A5: Pos = Pos::new(0, 4);

/// The sample's first table with a plain number in its last row, marked as a footer.
fn closed() -> Canvas {
    let mut s = Canvas::new();
    s.initial_layout = false;
    s.project_mut().active = (0, A2);
    s.act("footer", &mut Tx::default());
    let p = s.project_mut();
    for (row, input) in ["Key", "3", "1", "2", "", "6"].into_iter().enumerate() {
        p.tables[0].sheet.enter(Pos::new(0, row as u32), input);
    }
    p.recalculate();
    s
}

fn column(s: &Canvas) -> Vec<&str> {
    let t = &s.project().tables[0];
    (0..t.rows).map(|r| t.sheet.input(Pos::new(0, r))).collect()
}

#[test]
fn a_footer_stays_last_when_rows_are_sorted_filtered_or_added() {
    let mut s = closed();
    let tx = &mut Tx::default();
    s.command("sort-up:0", tx);
    assert_eq!(column(&s), ["Key", "1", "2", "3", "", "6"]);
    s.command("filter:0:1", tx);
    let t = &s.project().tables[0];
    assert_eq!(t.visible_rows().collect::<Vec<_>>(), [0, 1, 5]);
    s.command("filter-clear", tx);

    // From the footer itself, a new row goes above it.
    s.project_mut().active.1 = Pos::new(0, 5);
    s.command("row-below", tx);
    assert_eq!(column(&s), ["Key", "1", "2", "3", "", "", "6"]);
    // Typing in the row before it adds none.
    s.project_mut().active.1 = Pos::new(0, 5);
    s.begin(crate::edit::Place::Cell, Some("9"), tx);
    s.enter(false, tx);
    assert_eq!(column(&s), ["Key", "1", "2", "3", "", "9", "6"]);
}

#[test]
fn a_footer_is_not_overwritten_and_not_replaced_by_the_row_above() {
    let mut s = closed();
    let tx = &mut Tx::default();
    s.project_mut().active.1 = Pos::new(0, 3);
    s.paste("7\n8\n9\n10", tx);
    assert_eq!(column(&s), ["Key", "3", "1", "7", "8", "9", "10", "6"]);
    let p = s.project_mut();
    p.active.1 = Pos::new(0, 1);
    p.far = Some(Pos::new(0, 7));
    assert_eq!(p.summary().sum, 38.0);
    // B follows A down to the last row before it.
    p.far = None;
    let b2 = Rect::cell(Pos::new(1, 1));
    assert_eq!(p.tables[0].alongside(b2).max, Pos::new(1, 6));

    // Cells on their way from elsewhere stay where they are.
    p.tables[1].sheet.enter(A2, "=Revenue::A8");
    p.recalculate();
    (p.active, p.far) = ((1, A2), Some(Pos::new(0, 2)));
    s.copy(true, tx);
    let shown = |row| s.project().results.display(1, Pos::new(0, row));
    let text = [shown(1), shown(2)].join("\n");
    s.project_mut().active = (0, Pos::new(0, 6));
    s.project_mut().far = None;
    s.paste(&text, tx);
    assert!(s.notice.is_some());
    assert_eq!(column(&s), ["Key", "3", "1", "7", "8", "9", "10", "6"]);
    assert_eq!(s.project().tables[1].sheet.input(A2), "=Revenue::A8");

    s.project_mut().active.1 = Pos::new(0, 7);
    s.act("header-col", tx);
    s.command("delete-rows", tx);
    let t = &s.project().tables[0];
    assert_eq!((t.footer, t.header_col, t.rows), (false, true, 7));
    s.project_mut().active.1 = A2;
    s.command("delete-cols", tx);
    assert!(!s.project().tables[0].header_col);
}

#[test]
fn pulling_the_grip_adds_rows_above_the_footer_and_formulas_follow_it() {
    let mut w = Window::open();
    let total = |s: &Canvas| s.project().tables[0].sheet.input(Pos::new(1, 7)).to_owned();
    let own = |s: &Canvas| s.project().tables[0].sheet.input(Pos::new(2, 7)).to_owned();
    w.rt.update(|s, tx| {
        s.project_mut().active = (0, A2);
        s.act("footer", tx);
        let p = s.project_mut();
        p.tables[1].sheet.enter(A2, "=Revenue::B6");
        let other = "=SUM(Revenue::C2:C5,Summary::C2:C5)";
        p.tables[0].sheet.enter(Pos::new(2, 5), other);
        p.recalculate();
    });
    w.rt.frame(FRAME);
    let (x, y) = w.at("table-0-resize");
    w.drag((x, y), (x, y + 68.0));
    let p = w.rt.state.project();
    assert_eq!(
        (p.tables[0].rows, total(&w.rt.state)),
        (8, "=SUM(B2:B7)".into())
    );
    assert_eq!(p.tables[1].sheet.input(A2), "=Revenue::B8");
    assert_eq!(own(&w.rt.state), "=SUM(Revenue::C2:C7,Summary::C2:C5)");
    assert_eq!(p.tables[0].sheet.input(A5), "Events");
    w.rt.update(|s, tx| s.act("undo", tx));
    assert_eq!(w.rt.state.project().tables[0].rows, 6);
}

#[test]
fn headers_and_footers_are_saved_and_undone_and_charts_leave_totals_out() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.update(|s, tx| {
        s.project_mut().active = (0, A2);
        s.act("footer", tx);
        s.act("header-col", tx);
    });
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    let set = |s: &Canvas| {
        (
            s.project().tables[0].header_col,
            s.project().tables[0].footer,
        )
    };
    assert_eq!(set(&w.rt.state), (true, true));
    let all = Rect::new(Pos::new(0, 0), Pos::new(1, 5));
    let shown = |s: &Canvas| charts::plotted(s.project(), 0, all);
    assert_eq!(shown(&w.rt.state), [1, 2, 3, 4]);
    let mut copy = w.rt.state.project().tables[0].clone();
    assert!(copy.same(&w.rt.state.project().tables[0]));
    copy.footer = false;
    assert!(!copy.same(&w.rt.state.project().tables[0]));
    for id in ["header-col", "undo"] {
        w.rt.frame(FRAME);
        w.rt.update(|s, tx| s.act(id, tx));
    }
    assert_eq!(set(&w.rt.state), (true, true));
}

#[test]
fn an_empty_footer_moves_up_with_the_grip_but_never_onto_a_filled_row() {
    let mut s = closed();
    let p = s.project_mut();
    for (row, input) in ["", "", "9"].into_iter().enumerate() {
        let at = |col| Pos::new(col, 3 + row as u32);
        (0..p.tables[0].cols).for_each(|col| p.tables[0].sheet.enter(at(col), ""));
        p.tables[0].sheet.enter(at(0), input);
    }
    p.tables[1]
        .sheet
        .clear(Rect::new(Pos::new(0, 0), Pos::new(9, 9)));
    p.recalculate();
    assert_eq!(p.minimum_size(0).1, 6);
    p.tables[0].sheet.enter(Pos::new(0, 5), "");
    assert_eq!(p.minimum_size(0).1, 4);
    p.tables[0].footer = false;
    assert_eq!(p.minimum_size(0).1, 3);
}
