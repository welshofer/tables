use super::*;

impl Window {
    pub(super) fn run(&mut self, id: &str) {
        self.rt.update(|s, tx| s.act(id, tx));
        self.rt.frame(FRAME);
    }

    fn context(&mut self, id: &str) {
        self.rt.update(|s, tx| s.command(id, tx));
        self.rt.frame(FRAME);
        self.rt.frame(FRAME);
    }

    fn revenue(&self) -> &Table {
        &self.rt.state.project().tables[0]
    }

    /// What was typed in these cells of a table.
    pub(super) fn reads(&self, table: usize, cells: &str) -> String {
        let sheet = &self.rt.state.project().tables[table].sheet;
        let inputs = cells.split(' ').map(|at| sheet.input(pos(at)));
        inputs.collect::<Vec<_>>().join("|")
    }
}

/// `B12` as a position.
pub(super) fn pos(at: &str) -> Pos {
    let col = u32::from(at.as_bytes()[0] - b'A');
    Pos::new(col, at[1..].parse::<u32>().unwrap() - 1)
}

#[test]
fn hidden_rows_and_columns_leave_no_gap_and_come_back_where_they_were() {
    let workspace = persistence_tests::Workspace::new();
    let mut w = workspace.open();
    let [d, profit] = ["table-0-D2", "table-1-D2"].map(|key| w.at(key));
    w.menu("table-0-col-1", "hide-cols");
    w.menu("table-0-row-2", "hide-rows");
    let width = w.revenue().sheet.width(1);
    // What follows moves up, keeps its name, and the formulas still read what is hidden.
    assert!(w.rt.find("table-0-B2").is_none() && w.rt.find("table-0-A3").is_none());
    assert_eq!(w.at("table-0-D2").0, d.0 - width);
    assert_eq!(w.at("table-1-D2"), profit);
    let results = &w.rt.state.project().results;
    assert_eq!(results.display(0, pos("B6")), "$12,000.00");
    // Keys step over them, both ways and with Tab.
    w.rt.click("table-0-A2");
    w.press(Key::Right);
    assert_eq!(w.rt.state.project().active.1, pos("C2"));
    w.press(Key::Down);
    assert_eq!(w.rt.state.project().active.1, pos("C4"));
    w.press(Key::Tab);
    w.press(Key::Tab);
    assert_eq!(w.rt.state.project().active.1, pos("A5"));
    w.press(Key::Up);
    w.press(Key::Up);
    assert_eq!(w.rt.state.project().active.1, pos("A2"));
    // A click lands on the column that is drawn there.
    w.drag(w.at("table-0-A4"), w.at("table-0-C5"));
    let range = w.rt.state.project().range();
    assert_eq!(range, Rect::new(pos("A4"), pos("C5")));

    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let mut w = workspace.open();
    assert!(!w.revenue().visible(pos("B2")) && !w.revenue().visible(pos("A3")));
    w.rt.click("table-0-A2");
    w.run("show-cols");
    assert_eq!(w.at("table-0-D2").0, d.0);
    w.shortcut('z');
    assert!(w.rt.find("table-0-B2").is_none());
    w.run("show-cols");
    w.run("show-rows");
    assert!(w.rt.find("table-0-A3").is_some() && w.rt.find("table-0-B2").is_some());
}

#[test]
fn nothing_done_to_a_selection_reaches_what_is_hidden() {
    let mut w = Window::open();
    let clipboard = rune::clipboard::memory();
    w.rt.use_clipboard(&clipboard);
    w.menu("table-0-col-1", "hide-cols");
    w.menu("table-0-row-2", "hide-rows");
    w.drag(w.at("table-0-A2"), w.at("table-0-C4"));
    let p = w.rt.state.project();
    assert_eq!(p.summary().sum, 1900.0 + 1100.0);
    w.run("bold");
    w.context("copy");
    let bold = ["A2", "C4", "B2", "A3"].map(|at| w.revenue().sheet.style(pos(at)).bold);
    assert_eq!(bold, [true, true, false, false]);
    // Two columns and two rows were copied, and that's how they arrive.
    let beside = w.reads(1, "C5 C6");
    w.rt.click("table-1-A5");
    w.context("paste");
    assert_eq!(w.reads(1, "A5 B5 A6 B6"), "Online|$1900|Wholesale|$1100");
    assert_eq!(w.reads(1, "C5 C6"), beside);
    // And they are pasted around what is hidden.
    w.rt.click("table-0-A4");
    w.context("paste");
    assert_eq!(w.reads(0, "A4 C4 B4 B5"), "Online|$1900|$2400|$1600");
    w.drag(w.at("table-0-A2"), w.at("table-0-C4"));
    w.press(Key::Backspace);
    assert_eq!(w.reads(0, "A2 C4 B2 A3"), "||$4800|Retail");
    w.shortcut('z');

    // Filling stops before it, and Find doesn't look there.
    w.rt.click("table-0-A2");
    w.drag(w.at("table-0-fill"), w.at("table-0-A5"));
    assert_eq!(w.reads(0, "A3 A4"), "Retail|Online");
    w.shortcut('f');
    w.keys("Retail\n");
    assert_ne!(w.rt.state.project().active.1, pos("A3"));
    // The first Escape ends the earlier copy; the next closes Find.
    w.press(Key::Escape);
    w.press(Key::Escape);
    // A chart and an exported file have what can be seen.
    let text = w.rt.state.project().table_text(0, ',');
    assert!(text.starts_with("Channel,Costs,Profit\n") && !text.contains("Retail"));

    // What was cut and then hidden stays, and so does a hidden footer below pasted rows.
    w.run("show-rows");
    w.rt.click("table-0-C2");
    w.context("cut");
    w.menu("table-0-col-2", "hide-cols");
    w.rt.click("table-0-A5");
    w.context("paste");
    assert_eq!(w.reads(0, "C2 A5"), "$1900|Wholesale");
    w.run("footer");
    w.menu("table-0-row-5", "hide-rows");
    w.drag(w.at("table-0-A1"), w.at("table-0-A2"));
    w.context("copy");
    w.rt.click("table-0-A5");
    w.context("paste");
    assert_eq!(w.reads(0, "A5 A6 A7"), "Channel|Online|Total");
    assert_eq!(w.revenue().hidden_rows, [6].into());
}

#[test]
fn hidden_rows_and_columns_follow_when_others_are_added_or_deleted() {
    let mut w = Window::open();
    w.menu("table-0-col-2", "hide-cols");
    w.menu("table-0-row-3", "hide-rows");
    w.rt.click("table-0-A1");
    w.run("col-right");
    w.run("row-below");
    assert_eq!(w.revenue().hidden_cols, [3].into());
    assert_eq!(w.revenue().hidden_rows, [4].into());
    // A range with something hidden in it isn't deleted unseen.
    w.drag(w.at("table-0-col-2"), w.at("table-0-col-4"));
    w.run("delete-cols");
    assert!(w.rt.state.notice.unwrap().contains("hidden"));
    assert_eq!(w.revenue().cols, 5);
    w.rt.click("table-0-col-1");
    w.run("delete-cols");
    assert_eq!(w.revenue().hidden_cols, [2].into());
    // Something can always be seen.
    w.rt.click("table-0-corner");
    w.rt.frame(FRAME);
    assert!(!w.rt.state.available("hide-cols") && !w.rt.state.available("hide-rows"));
    w.menu("table-1-col-0", "hide-cols");
    w.menu("table-1-row-0", "hide-rows");
    let seen = |w: &Window| w.rt.state.project().active_visible();
    assert!(seen(&w));
    // Not even with a filter that no row passes, and without one the selection stays in sight.
    w.menu("table-1-col-1", "filter:1:blank");
    assert!(seen(&w) && w.rt.find("table-1-B1").is_some());
    w.menu("table-1-col-1", "filter-clear");
    w.menu("table-1-row-0", "hide-rows");
    w.menu("table-1-col-1", "filter:1:2");
    w.rt.click("table-1-col-1");
    w.run("filter-clear");
    assert!(seen(&w));
}

#[test]
fn dragging_and_resizing_end_at_a_cell_that_can_be_seen() {
    let mut w = Window::open();
    w.rt.click("table-0-A1");
    w.run("freeze-col");
    w.menu("table-0-col-0", "hide-cols");
    // A frozen first column that is hidden covers nothing of the others.
    let table = w.revenue();
    let ([left, _], width) = (table.position.get(), table.sheet.width(1));
    let pan = [-(left + width + 10.0), 0.0];
    let target = commands::Target::Cell(D5);
    let end = target.endpoints(table, pan, Some([30.0 - width, 5.0])).1;
    assert_eq!(end.col, 2);
    // Made smaller with the selection outside, it selects one inside. Escape and dragging back
    // bring back everything, hidden or not.
    w.rt.click("add-table");
    w.rt.frame(FRAME);
    w.rt.frame(1.0);
    for (at, command) in [
        ("table-2-col-3", "hide-cols"),
        ("table-2-col-1", "hide-cols"),
        ("table-2-row-4", "hide-rows"),
    ] {
        w.menu(at, command);
    }
    w.rt.click("table-2-C1");
    let rows = w.rt.state.project().tables[2].rows;
    let (x, y) = w.at("table-2-resize");
    let smaller = |w: &mut Window, then: &str| {
        let [left, up] = [x - 0.9 * width, y - 60.0];
        w.rt.pointer_down(x, y);
        w.rt.pointer_move(left, up);
        w.rt.frame(FRAME);
        let [x, y] = if then == "back" { [x, y] } else { [left, up] };
        w.rt.pointer_move(x, y);
        w.rt.frame(FRAME);
        if then == "escape" {
            w.press(Key::Escape);
        }
        w.rt.pointer_up(x, y);
        w.rt.frame(FRAME);
        let p = w.rt.state.project();
        let t = &p.tables[2];
        let hidden = (t.hidden_cols.clone(), t.hidden_rows.clone());
        (t.cols, t.rows, hidden, p.active_visible())
    };
    let whole = (4, rows, ([1, 3].into(), [4].into()), true);
    assert_eq!(smaller(&mut w, "back"), whole);
    assert_eq!(smaller(&mut w, "escape"), whole);
    let (cols, fewer, hidden, visible) = smaller(&mut w, "");
    assert_eq!((cols, hidden.0, visible), (2, [1].into(), true));
    assert!(fewer < rows);
}

#[test]
fn fitting_filling_and_charts_only_look_at_what_can_be_seen() {
    let mut s = Canvas::new();
    let p = s.project_mut();
    let sheet = &mut p.tables[0].sheet;
    sheet.enter(pos("A3"), "A text that is much longer than all the others");
    for at in ["C2", "C3", "C4", "C5"] {
        sheet.enter(pos(at), if at == "C2" { "1" } else { "" });
    }
    p.tables[0].heights = [(1, 60.0), (2, 70.0)].into();
    p.tables[0].hidden_rows = [2].into();
    p.tables[0].hidden_cols = [1, 3].into();
    p.recalculate();
    (p.active, p.far) = ((0, pos("A2")), Some(pos("A4")));
    s.fit_selected_rows();
    s.fit_columns();
    let t = &s.project().tables[0];
    assert_eq!(
        (t.heights.clone(), t.sheet.width(0) < 150.0),
        ([(2, 70.0)].into(), true)
    );
    // Beside C2 stands column A, whose next row can't be seen.
    let from = Rect::cell(pos("C2"));
    assert_eq!(t.alongside(from), from);
    let from = Rect::cell(pos("C4"));
    assert_eq!(t.alongside(from), Rect::new(pos("C4"), pos("C6")));
}

#[test]
fn a_mark_shows_what_is_hidden_beside_it_again() {
    let mut w = Window::open();
    let marks = |w: &Window| {
        let all = w.rt.elements();
        let keys = all.iter().filter_map(|e| e.key.clone());
        let mut keys: Vec<_> = keys.filter(|key| key.contains("-hidden-")).collect();
        keys.sort();
        keys.join(" ")
    };
    w.drag(w.at("table-0-col-1"), w.at("table-0-col-2"));
    w.run("hide-cols");
    w.menu("table-0-row-5", "hide-rows");
    w.menu("table-0-row-2", "hide-rows");
    let all = "table-0-hidden-column-1 table-0-hidden-row-2 table-0-hidden-row-5";
    assert_eq!(marks(&w), all);
    let e = w.rt.elements();
    let e = e
        .iter()
        .find(|e| e.key.as_deref() == Some("table-0-hidden-column-1"));
    assert_eq!(
        e.unwrap().accessible_name.as_deref(),
        Some("Show columns B to C")
    );
    // A table with frozen parts has each of them once.
    for frozen in ["freeze-row", "freeze-col"] {
        w.run(frozen);
        assert_eq!(marks(&w), all);
    }
    // What is being typed stays.
    w.rt.click("table-0-A2");
    w.keys("Web");
    w.rt.click("table-0-hidden-column-1");
    w.rt.click("table-0-hidden-row-5");
    w.rt.frame(FRAME);
    let t = w.revenue();
    assert_eq!(
        (t.hidden_cols.len(), t.hidden_rows.clone()),
        (0, [2].into())
    );
    assert_eq!(t.sheet.input(pos("A2")), "Web");
    assert_eq!(marks(&w), "table-0-hidden-row-2");
    w.shortcut('z');
    assert!(w.revenue().hidden_rows.contains(&5));
    // In the lowest row and the narrowest column, the middle of a heading still selects, and all
    // that is seen of two marks belongs to the right one.
    w.rt.update(|s, _| {
        let t = &mut s.project_mut().tables[0];
        t.heights.insert(3, 20.0);
        t.hidden_rows = [2, 4, 5].into();
        t.sheet.set_width(1, 0.0);
        t.hidden_cols = [0, 2, 3].into();
    });
    w.rt.frame(FRAME);
    w.rt.click("table-0-row-3");
    w.rt.click("table-0-col-1");
    for (key, left) in [("row-2", 5), ("row-4", 3), ("column-0", 2), ("column-2", 0)] {
        let (all, key) = (w.rt.elements(), format!("table-0-hidden-{key}"));
        let mark = all.iter().position(|e| e.key.as_ref() == Some(&key));
        let seen = all.iter().find(|e| e.parent == mark).unwrap().rect;
        let (x, y) = (seen[0] + seen[2] - 0.5, seen[1] + seen[3] - 0.5);
        w.rt.pointer_down(x, y);
        w.rt.pointer_up(x, y);
        w.rt.frame(FRAME);
        let t = w.revenue();
        assert_eq!(t.hidden_rows.len() + t.hidden_cols.len(), left, "{key}");
    }
    assert_eq!(w.revenue().sheet.width(1), 32.0);
    // A long table only has those that can be seen.
    w.rt.update(|s, _| {
        let t = &mut s.project_mut().tables[1];
        (t.rows, t.hidden_rows) = (5000, (0..2500).map(|n| 2 * n + 1).collect());
    });
    w.rt.frame(FRAME);
    assert!((9..60).contains(&marks(&w).split(' ').count()));
}
