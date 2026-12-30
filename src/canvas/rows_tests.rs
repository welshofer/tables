use super::*;
use crate::engine::Value;

#[test]
fn fc1_mac_shortcuts_move_rows_and_columns_instead_of_jumping() {
    for (key, heading, from, to) in [
        (Key::Left, "col-2", Pos::new(2, 2), Pos::new(1, 2)),
        (Key::Right, "col-2", Pos::new(2, 2), Pos::new(3, 2)),
        (Key::Up, "row-2", Pos::new(1, 2), Pos::new(1, 1)),
        (Key::Down, "row-2", Pos::new(1, 2), Pos::new(1, 3)),
    ] {
        for logo in [false, true] {
            let mut w = Window::open();
            let before = w.rt.state.project().tables[0].sheet.input(from).to_owned();
            let other = w.rt.state.project().results.value(0, to);
            w.rt.click(&format!("table-0-{heading}"));
            let mut ev = KeyEvent::from(key.clone());
            ev.mods = Mods {
                logo,
                ..Mods::CMD | Mods::CTRL
            };
            w.rt.key(ev);
            w.rt.frame(FRAME);
            let p = w.rt.state.project();
            assert_eq!(p.tables[0].sheet.input(to), before, "{key:?}, logo={logo}");
            assert_eq!(p.results.value(0, from), other);
            assert!(p.range().contains(to));
            w.shortcut('z');
            assert_eq!(w.rt.state.project().tables[0].sheet.input(from), before);
            w.act("redo");
            assert_eq!(w.rt.state.project().tables[0].sheet.input(to), before);
        }
    }
    for extra in [Mods::SHIFT, Mods::ALT] {
        let mut w = Window::open();
        w.rt.click("table-0-row-2");
        let before = w.rt.state.project().tables[0].sheet.cells().clone();
        let mut ev = KeyEvent::from(Key::Down);
        ev.mods = Mods {
            logo: true,
            ..Mods::CMD | Mods::CTRL | extra
        };
        w.rt.key(ev);
        w.rt.frame(FRAME);
        assert_eq!(w.rt.state.project().tables[0].sheet.cells(), &before);
    }
}

impl Window {
    fn size_field(&mut self, key: &str, input: &str) {
        self.reveal_control(key);
        self.rt.click(key);
        self.shortcut('a');
        self.keys(input);
    }
}

#[test]
fn pivot_layout_inspector_width_stays_manual_after_returning_to_the_old_width() {
    let mut w = Window::open();
    let i = w.with_table("Names", &[["Kind", "Amount"], ["A", "10"], ["B", "20"]]);
    w.act("add-pivot");
    let initial = w.rt.state.project().tables[i + 1].sheet.width(0);
    w.go(i + 1, 0, 1);
    w.size_field("column-width", &format!("{}\n", initial + 50.0));
    w.size_field("column-width", &format!("{initial}\n"));
    w.go(i, 0, 1);
    w.keys("A source label much longer than the original column width\n");
    assert_eq!(w.rt.state.project().tables[i + 1].sheet.width(0), initial);
}

#[test]
fn tb3_finishing_a_narrower_width_preserves_the_clicked_cell() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.rt.click("inspector-toggle");
    w.size_field("column-width", "40");
    w.rt.click("table-0-B3");
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().range(), Rect::cell(Pos::new(1, 2)));
    w.press(Key::Backspace);
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(2, 2)),
        "$1650"
    );
    w.size_field("column-width", "900");
    w.rt.click("table-0-B4");
    w.rt.frame(FRAME);
    assert!(w.rt.state.notice.unwrap().contains("Enter a width"));
}

#[test]
fn tb3_distribute_uses_visible_axes_and_restores_every_size() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let t = &mut s.project_mut().tables[0];
        t.sheet.set_width(1, 90.0);
        t.sheet.set_width(2, 300.0);
        t.sheet.set_width(3, 110.0);
        t.heights = [(1, 50.0), (2, 90.0), (3, 70.0), (5, 57.0)].into();
        t.hidden_cols.insert(2);
        t.hidden_rows.insert(2);
        t.footer = true;
    });
    w.rt.frame(FRAME);
    w.drag(w.at("table-0-B2"), w.at("table-0-D4"));
    w.act("even-cols");
    w.act("even-rows");
    let t = &w.rt.state.project().tables[0];
    assert_eq!(
        [t.sheet.width(1), t.sheet.width(2), t.sheet.width(3)],
        [100.0, 300.0, 100.0]
    );
    assert_eq!([t.height(1), t.height(3), t.height(5)], [60.0, 60.0, 57.0]);
    assert_eq!(t.heights[&2], 90.0);
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[0].height(1), 50.0);
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[0].sheet.width(3), 110.0);
    assert_eq!(w.rt.state.project().results.display(1, B2), "$12,000.00");
}

#[test]
fn tb3_point_fields_blur_fit_undo_and_reopen() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.drag(w.at("table-0-B2"), w.at("table-0-C3"));
    w.rt.click("inspector-toggle");
    w.size_field("column-width", "180");
    w.rt.click("table-0-A4");
    assert_eq!(w.rt.state.project().tables[0].sheet.width(1), 180.0);
    assert_eq!(w.rt.state.project().tables[0].sheet.width(2), 180.0);
    w.drag(w.at("table-0-B2"), w.at("table-0-C3"));
    w.size_field("row-height", "60");
    w.rt.click("table-0-A4");
    assert_eq!(w.rt.state.project().tables[0].height(2), 60.0);
    w.drag(w.at("table-0-B2"), w.at("table-0-C3"));
    w.reveal_control("height-fit");
    w.rt.click("height-fit");
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().tables[0].height(2), view::CELL_H);
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[0].height(2), 60.0);
    w.reveal_control("width-fit");
    w.rt.click("width-fit");
    w.rt.frame(FRAME);
    assert_eq!(
        w.rt.state.project().tables[0].sheet.width(1),
        crate::engine::sheet::column_width(w.rt.state.project().fitted_width(0, 1))
    );
    w.shortcut('z');
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let w = file.open();
    assert_eq!(w.rt.state.project().tables[0].sheet.width(1), 180.0);
    assert_eq!(w.rt.state.project().tables[0].height(2), 60.0);
}

#[test]
fn tb3_undo_edits_a_size_draft_without_undoing_cell_values() {
    for menu in [false, true] {
        let mut w = Window::open();
        w.rt.click("table-0-B2");
        w.keys("42\n");
        w.rt.click("table-0-B2");
        w.rt.click("inspector-toggle");
        w.size_field("column-width", "bad");
        if menu {
            w.act("undo")
        } else {
            w.shortcut('z')
        };
        assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "42");
        assert!(w.rt.state.sizing.is_some());
        assert_eq!(w.rt.state.size_inputs[0].text, "104");
        w.press(Key::Escape);
        w.shortcut('z');
        assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
    }
}

#[test]
fn tb3_fit_keeps_pending_cell_text_before_measuring_it() {
    let mut w = Window::open();
    w.rt.click("table-0-A5");
    let description = "A very long product description that needs a wider column";
    w.keys(description);
    w.rt.click("inspector-toggle");
    w.reveal_control("width-fit");
    w.rt.click("width-fit");
    w.rt.frame(FRAME);
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(0, 4)),
        description
    );
    assert!(w.rt.state.project().tables[0].sheet.width(0) > 104.0);
    w.shortcut('z');
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(0, 4)),
        description
    );
    w.shortcut('z');
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(0, 4)),
        "Events"
    );
}

#[test]
fn tb3_pivot_cell_sizes_are_available_and_saved() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-B2");
    w.act("add-pivot");
    w.rt.click("table-2-A1");
    if !w.rt.state.inspector {
        w.act("inspector");
    }
    w.size_field("column-width", "180\n");
    assert_eq!(w.rt.state.project().tables[2].sheet.width(0), 180.0);
    assert_eq!(w.rt.state.project().tables[0].sheet.width(0), 104.0);
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    assert_eq!(
        file.open().rt.state.project().tables[2].sheet.width(0),
        180.0
    );
}

#[test]
fn tb3_point_fields_cancel_unchanged_invalid_and_stale_drafts() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.rt.click("inspector-toggle");
    w.size_field("column-width", "145\n");
    assert_eq!(w.rt.state.project().tables[0].sheet.width(1), 145.0);
    for input in ["NaN\n", "900\n", "20\n", "240\x1b"] {
        w.size_field("column-width", input);
        assert_eq!(w.rt.state.project().tables[0].sheet.width(1), 145.0);
        assert!(w.rt.state.sizing.is_none());
    }
    w.size_field("row-height", "");
    w.rt.update(|_, tx| tx.blur());
    w.rt.frame(FRAME);
    assert!(w.rt.state.project().tables[0].heights.is_empty());
    w.size_field("row-height", "34.0\n");
    assert!(w.rt.state.project().tables[0].heights.is_empty());
    w.size_field("column-width", "190");
    w.rt.update(|s, tx| {
        s.project_mut().tables.swap(0, 1);
        s.end_size(true, tx);
    });
    assert_eq!(w.rt.state.project().tables[0].sheet.width(1), 104.0);
    assert!(w.rt.state.notice.unwrap().contains("selection changed"));
    assert!(w.rt.state.sizing.is_none());
}

#[test]
fn tb3_title_selection_keyboard_fit_and_drag_guard_use_the_selected_table() {
    use rune::a11y::Action;
    let mut w = Window::open();
    w.rt.click("table-0-title");
    w.rt.click("inspector-toggle");
    w.size_field("column-width", "210\n");
    assert!(
        w.rt.state.project().tables[0]
            .visible_cols()
            .all(|c| w.rt.state.project().tables[0].sheet.width(c) == 210.0)
    );
    assert_eq!(w.rt.state.project().tables[1].sheet.width(1), 104.0);
    w.reveal_control("width-fit");
    w.rt.update(|_, tx| tx.focus("width-fit", true));
    w.press(Key::Enter);
    let width = w.rt.state.project().tables[0].sheet.width(0);
    assert_ne!(width, 210.0);
    let (x, y) = w.at("table-0-title");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x + 40.0, y + 40.0);
    w.rt.frame(FRAME);
    assert!(w.rt.accessibility_action("width-fit", Action::Click, None));
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().tables[0].sheet.width(0), width);
    w.rt.pointer_up(x + 40.0, y + 40.0);
    w.rt.frame(FRAME);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].cols = 1;
        p.tables[0].rows = 1;
        p.tables[0].sheet = Sheet::default();
        p.active = (0, Pos::new(0, 0));
        p.selected.clear();
        p.recalculate();
    });
    assert!(!w.rt.state.available("even-cols") && !w.rt.state.available("even-rows"));
}

#[test]
fn tb3_a_filtered_table_without_rows_still_has_a_column_width() {
    let mut w = Window::open();
    w.rt.click("table-0-title");
    w.act("header");
    w.rt.click("table-0-B2");
    w.menu("table-0-col-0", "filter:0:blank");
    w.rt.click("inspector-toggle");
    w.size_field("column-width", "200\n");
    assert_eq!(w.rt.state.project().tables[0].sheet.width(0), 200.0);
    assert!(w.rt.find("row-height").is_none());
}

const LONG: &str = "Rent for the flat in Lisbon, paid by both of us on the first of each month";

fn range_move_window(mut w: Window, cols: bool, member: &str) -> Window {
    w.rt.set_viewport((2300.0, 1050.0), 2.0);
    w.rt.click("add-table");
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[2];
        (t.header_col, t.footer) = (false, false);
        (t.cols, t.rows, t.sheet) = if cols {
            (8, 4, Sheet::default())
        } else {
            (4, 8, Sheet::default())
        };
        t.position.set([0.0, 350.0]);
        for (n, input) in (1..).zip(["1", member, "2", "3", "", "", "7"]) {
            t.sheet
                .enter(if cols { Pos::new(n, 1) } else { Pos::new(1, n) }, input);
        }
        let area = if cols { "B2:E2" } else { "B2:B5" };
        t.sheet.enter(
            if cols { Pos::new(0, 0) } else { Pos::new(3, 0) },
            &format!("=SUM({area})"),
        );
        let formula = format!("=SUM({}{area})", names::qualifier(&t.name));
        let whole = if cols { "2:2" } else { "B:B" };
        let whole = format!("=SUM({}{whole})", names::qualifier(&t.name));
        p.tables[1].sheet.enter(B2, &formula);
        p.tables[1].sheet.enter(Pos::new(2, 1), &whole);
        p.recalculate();
    });
    w.rt.frame(FRAME);
    w
}

#[test]
fn safe_range_reorders_keep_local_and_qualified_totals_and_one_undo() {
    for cols in [false, true] {
        let file = persistence_tests::Workspace::new();
        let mut w = range_move_window(file.open(), cols, "0");
        let heading = |n| format!("table-2-{}-{n}", if cols { "col" } else { "row" });
        let local = if cols { Pos::new(0, 0) } else { Pos::new(3, 0) };
        let before = w.rt.state.project().tables.clone();
        assert_eq!(
            w.rt.state.project().results.value(2, local),
            Value::Num(6.0)
        );
        w.rt.click(&heading(2));
        let (x, y) = w.at(&heading(7));
        w.drag(
            w.at(&heading(2)),
            if cols { (x + 6.0, y) } else { (x, y + 6.0) },
        );
        let p = w.rt.state.project();
        assert_eq!(p.results.value(2, local), Value::Num(6.0));
        assert_eq!(p.results.value(1, B2), Value::Num(6.0));
        assert_eq!(p.results.value(1, Pos::new(2, 1)), Value::Num(13.0));
        assert_eq!(
            p.tables[2]
                .sheet
                .input(if cols { Pos::new(7, 1) } else { Pos::new(1, 7) }),
            "0",
            "cols={cols}, range={:?}, notice={:?}, footer={}",
            p.range(),
            w.rt.state.notice,
            p.tables[2].footer
        );
        w.shortcut('z');
        assert!(
            w.rt.state
                .project()
                .tables
                .iter()
                .zip(&before)
                .all(|(a, b)| a.same(b))
        );
        w.run("redo");
        w.rt.frame(1.0);
        drop(w);
        assert_eq!(
            file.open().rt.state.project().results.value(1, B2),
            Value::Num(6.0)
        );
    }
}

#[test]
fn a_move_that_changes_results_goes_through_and_says_where() {
    for (cols, conditional) in [(false, false), (true, false), (false, true)] {
        let mut w = range_move_window(Window::open(), cols, "10");
        if conditional {
            w.rt.update(|s, _| {
                let p = s.project_mut();
                let input = format!("=SUMIF({}B:B,\">0\")", names::qualifier(&p.tables[2].name));
                p.tables[1].sheet.enter(B2, &input);
                p.tables[2].sheet.enter(Pos::new(3, 0), "");
                p.recalculate();
            });
            w.rt.frame(FRAME);
        }
        let heading = |n| format!("table-2-{}-{n}", if cols { "col" } else { "row" });
        w.rt.click(&heading(2));
        let before = w.rt.state.project().tables.clone();
        let results = |w: &Window| {
            let p = w.rt.state.project();
            [B2, Pos::new(2, 1)].map(|at| p.results.display(1, at))
        };
        let shown = results(&w);
        let (x, y) = w.at(&heading(7));
        w.drag(
            w.at(&heading(2)),
            if cols { (x + 6.0, y) } else { (x, y + 6.0) },
        );
        let p = w.rt.state.project();
        let moved = if cols { Pos::new(7, 1) } else { Pos::new(1, 7) };
        assert_eq!(p.tables[2].sheet.input(moved), "10");
        assert!(w.rt.state.notice.is_none());
        let said = w.rt.state.said.as_ref().map(|said| said.message.as_str());
        if conditional {
            assert_eq!((said, results(&w)), (None, shown));
        } else {
            let first = if cols { "A1" } else { "D1" };
            let wanted = format!(
                "This move changed 2 results, the first one in {first}. Undo takes it back."
            );
            assert_eq!(said, Some(&*wanted));
            assert_ne!(results(&w)[0], shown[0]);
            assert_eq!(results(&w)[1], shown[1]);
        }
        w.shortcut('z');
        let tables = w.rt.state.project().tables.iter();
        assert!(tables.zip(&before).all(|(a, b)| a.same(b)));
    }
}

#[test]
fn move_commands_clear_a_series_that_leaves_its_range_and_save_valid_content() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    let range = Rect::new(B2, Pos::new(3, 3));
    w.rt.click("table-0-A2");
    w.keys("1\n2\n=A5\n=SUM(A2:A3)\n");
    w.rt.click("table-0-row-3");
    w.run("move-rows-up");
    // A row that reads a sum comes in between the rows of that sum.
    let total = |w: &Window| w.rt.state.project().results.display(0, Pos::new(0, 4));
    let said = w.rt.state.said.as_ref().map(|said| said.message.as_str());
    let wanted = "This move changed the result in A5. Undo takes it back.";
    assert_eq!((said, &*total(&w)), (Some(wanted), "#CIRC!"));
    w.shortcut('z');
    assert_eq!(total(&w), "3");
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[1].sheet.enter(B2, "=Revenue::C2");
        p.charts.push(charts::Chart::new(0, range, [0.0, 600.0]));
        p.charts[0].series = Some(2);
        p.recalculate();
    });
    w.menu("table-0-col-2", "move-cols-left");
    w.run("move-cols-left");
    let p = w.rt.state.project();
    assert_eq!(p.charts[0].range.to_string(), "C2:D4");
    assert_eq!(p.charts[0].series, None);
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    assert_eq!(w.rt.state.project().charts[0].series, None);
    assert_eq!(w.rt.state.project().results.display(1, B2), "$1,900.00");
    w.rt.click("table-0-title");
    w.run("add-pivot");
    w.rt.update(|s, _| {
        s.project_mut().tables[0].rows = 7;
        s.project_mut().recalculate();
    });
    let before = w.rt.state.project().tables[2].sheet.clone();
    w.rt.click("table-0-row-5");
    w.run("move-rows-down");
    assert!(w.rt.state.project().tables[2].sheet.same(&before));
    w.rt.click("table-0-A2");
    w.keys("1\n1\n");
    w.rt.click("table-0-B2");
    w.keys("20\n10\n100\n");
    for (formula, value) in [
        ("SUMIF(A2:A3,1,B2)", 30.0),
        ("MINIFS(B2:B3,A2:A3,1)", 10.0),
        ("MAXIFS(B2:B3,A2:A3,1)", 20.0),
    ] {
        w.rt.click("table-0-C4");
        w.keys(&format!("={formula}\n"));
        w.rt.click("table-0-row-1");
        w.run("move-rows-down");
        let p = w.rt.state.project();
        assert_eq!(p.results.value(0, Pos::new(2, 3)), Value::Num(value));
        let input = p.tables[0].sheet.input(Pos::new(2, 3));
        assert_eq!(input, format!("={formula}"));
    }
}

#[test]
fn move_commands_invalidate_waiting_cuts_on_undo_and_redo_but_not_untouched_cuts() {
    for (redo, linked) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut w = Window::open();
        if linked {
            google_tests::linked(w.rt.state.project_mut());
        }
        w.rt.click("table-0-A2");
        w.rt.update(|s, tx| s.paste("Same\t\t\t\nSame\t\t\t", tx));
        w.rt.click("table-1-A1");
        w.keys("=RAND()\n");
        let before = w.rt.state.project().results.value(1, Pos::new(0, 0));
        w.rt.click("table-0-row-1");
        w.run("move-rows-down");
        let after = w.rt.state.project().results.value(1, Pos::new(0, 0));
        if redo {
            w.shortcut('z');
        }
        w.rt.click(if redo { "table-0-A2" } else { "table-0-A3" });
        w.shortcut('x');
        w.run(if redo { "redo" } else { "undo" });
        let p = w.rt.state.project();
        assert_eq!(p.active.1.row, if redo { 2 } else { 1 });
        let want = if redo { after } else { before };
        assert_eq!(p.results.value(1, Pos::new(0, 0)), want);
        w.rt.click("table-1-A2");
        w.shortcut('v');
        assert!(w.rt.state.notice.unwrap().contains("cut cells changed"));
        let p = w.rt.state.project();
        assert_eq!(p.tables[0].sheet.input(Pos::new(0, 2)), "Same");
        w.rt.click("table-0-A5");
        w.shortcut('x');
        w.rt.click("table-0-row-1");
        w.run("move-rows-down");
        w.rt.click("table-1-A2");
        w.shortcut('v');
        let p = w.rt.state.project();
        assert_eq!(p.tables[1].sheet.input(Pos::new(0, 1)), "Events");
    }
}

#[test]
fn move_commands_anchor_on_visible_cells_and_keep_the_moved_selection_in_view() {
    for cols in [false, true] {
        let mut w = Window::open();
        w.rt.set_viewport((315.0 + sidebar::WIDTH + inspector::WIDTH, 440.0), 2.0);
        w.rt.update(|s, _| {
            s.inspector = true;
            let p = s.project_mut();
            (p.tables[0].cols, p.tables[0].rows) = (20, 80);
            p.tables[0].hidden_cols.insert(0);
            p.tables[0].hidden_rows.insert(0);
            p.tables[1].position.set([5000.0, 0.0]);
        });
        w.rt.frame(FRAME);
        let heading = |n| format!("table-0-{}-{n}", if cols { "col" } else { "row" });
        w.drag(w.at(&heading(1)), w.at(&heading(3)));
        let was = w.rt.state.project().reshaped;
        let mut key = KeyEvent::from(if cols { Key::Right } else { Key::Down });
        key.mods = Mods::CTRL | Mods::CMD;
        for _ in 0..10 {
            w.rt.key(key.clone());
            w.rt.frame(FRAME);
            let p = w.rt.state.project();
            assert!(p.active_visible() && p.far.is_some());
            let end = p.range().max;
            let end = if cols {
                Pos::new(end.col, p.active.1.row)
            } else {
                Pos::new(p.active.1.col, end.row)
            };
            let shown = |pos| w.rt.presented(&format!("table-0-{pos}")).unwrap().0;
            let (a, b) = (shown(p.active.1), shown(end));
            let room = w.rt.presented("canvas").unwrap().0;
            let axis = usize::from(!cols);
            assert!(a[axis] >= room[axis] && b[axis] + b[axis + 2] <= room[axis] + room[axis + 2]);
        }
        let changes = w.rt.state.project().reshaped - was;
        assert_eq!(changes, if cols { 10 } else { 0 });
    }
}

#[test]
fn move_commands_recheck_a_filtered_cell_after_committing_its_edit() {
    let mut w = Window::open();
    {
        let p = w.rt.state.project_mut();
        let t = &mut p.tables[0];
        (t.cols, t.rows, t.sheet) = (4, 1, Sheet::default());
        for (c, value) in (0..).zip(["1", "2", "4", "=SUM(A1:B1)"]) {
            t.sheet.enter(Pos::new(c, 0), value);
        }
        p.active = (0, Pos::new(2, 0));
        p.recalculate();
        p.filter_command("filter:3:0");
    }
    w.rt.invalidate();
    w.rt.click("table-0-C1");
    w.keys("5");
    w.run("move-cols-left");
    assert!(w.rt.state.notice.is_some() && w.rt.state.editing.is_some());
    assert_eq!(w.rt.state.input.text, "5");
    let sheet = &w.rt.state.project().tables[0].sheet;
    assert_eq!(sheet.input(Pos::new(3, 0)), "=SUM(A1:B1)");
}

#[test]
fn moving_headings_checks_a_one_cell_body_before_starting() {
    for cols in [false, true] {
        let mut w = Window::open();
        w.rt.update(|s, _| {
            let p = s.project_mut();
            let t = &mut p.tables[0];
            (t.cols, t.rows) = if cols { (1, 2) } else { (2, 1) };
            t.sheet = Sheet::default();
            (t.sheet.header, t.header_col, t.footer) = (true, true, true);
            t.sheet.enter(Pos::new(0, 0), "Keep");
            p.recalculate();
        });
        w.rt.frame(FRAME);
        let key = format!("table-0-{}-0", if cols { "col" } else { "row" });
        w.rt.click(&key);
        let before = w.rt.state.project().tables[0].clone();
        let (x, y) = w.at(&key);
        w.rt.pointer_down(x, y);
        w.rt.frame(FRAME);
        assert!(w.rt.state.moving.is_none());
        w.rt.pointer_move(x + 90.0, y + 80.0);
        w.rt.pointer_up(x + 90.0, y + 80.0);
        w.rt.frame(FRAME);
        assert!(w.rt.state.project().tables[0].same(&before));
    }
}

#[test]
fn moving_headings_uses_the_frozen_heading_for_both_line_and_drop() {
    for cols in [false, true] {
        for zoom in [0.5, 2.0] {
            let file = persistence_tests::Workspace::new();
            let mut w = file.open();
            let n = if cols { 4 } else { 6 };
            let source = if cols { Pos::new(n, 1) } else { Pos::new(1, n) };
            w.rt.update(|s, _| {
                let p = s.project_mut();
                let t = &mut p.tables[0];
                (t.cols, t.rows, t.sheet) = (20, 80, Sheet::default());
                (t.header_col, t.footer, t.freeze_row, t.freeze_col) = (false, false, true, true);
                t.sheet.enter(source, "99");
                t.sheet.set_note(source, Some("Keep this.".into()));
                t.sheet.restyle(Rect::cell(source), |s| s.italic = true);
                t.sheet.set_width(n, 145.0);
                t.heights.insert(n, 52.0);
                p.tables[1].sheet.enter(B2, &format!("=Revenue::{source}"));
                p.tables[1].position.set([5000.0, 0.0]);
                p.charts
                    .push(charts::Chart::new(0, Rect::cell(source), [5000.0, 500.0]));
                p.zoom = zoom;
                p.pan.set([-208.0, -136.0]);
                p.recalculate();
            });
            w.rt.frame(FRAME);
            let key = |n| format!("table-0-{}-{n}", if cols { "col" } else { "row" });
            w.rt.click(&key(n));
            let before = w.rt.state.project().tables[0].clone();
            let (x, y) = w.at(&key(n));
            let target = w.at(&key(0));
            let frozen = w.rt.presented(&key(0)).unwrap().0;
            w.rt.pointer_down(x, y);
            w.rt.pointer_move(target.0, target.1);
            w.rt.frame(FRAME);
            let axis = usize::from(!cols);
            let line = w.rt.presented("table-0-move-line").unwrap().0;
            assert!((line[axis] + 1.5 * zoom - frozen[axis]).abs() < 0.1);
            assert!(w.rt.state.project().tables[0].same(&before));
            w.rt.pointer_up(target.0, target.1);
            w.rt.frame(FRAME);
            let at = if cols { Pos::new(0, 1) } else { Pos::new(1, 0) };
            let p = w.rt.state.project();
            assert_eq!(p.tables[0].sheet.cell(at), before.sheet.cell(source));
            assert_eq!(p.results.value(1, B2), Value::Num(99.0));
            assert_eq!(p.charts[0].range, Rect::cell(at));
            if cols {
                assert_eq!(p.tables[0].sheet.width(0), 145.0);
            } else {
                assert_eq!(p.tables[0].height(0), 52.0);
            }
            w.shortcut('z');
            assert!(w.rt.state.project().tables[0].same(&before));
            w.run("redo");
            w.rt.frame(1.0);
            drop(w);
            assert_eq!(
                file.open().rt.state.project().results.value(1, B2),
                Value::Num(99.0)
            );
        }
    }
}

#[test]
fn moving_headings_scrolls_the_line_keeps_its_source_and_cancels() {
    for cols in [false, true] {
        for travel in [false, true] {
            let mut w = Window::open();
            w.rt.update(|s, _| {
                let p = s.project_mut();
                let t = &mut p.tables[0];
                (t.cols, t.rows, t.sheet) = (20, 80, Sheet::default());
                (t.header_col, t.footer) = (false, false);
                t.sheet.enter(B2, "37");
                p.tables[1].sheet = Sheet::default();
                p.tables[1].sheet.enter(B2, "=Revenue::B2");
                p.tables[1].position.set([5000.0, 0.0]);
                p.pan.set([0.0; 2]);
                p.recalculate();
            });
            w.rt.frame(FRAME);
            let key = format!("table-0-{}-1", if cols { "col" } else { "row" });
            w.rt.click(&key);
            let before = w.rt.state.project().tables[0].clone();
            let (x, y) = w.at(&key);
            let target = match (cols, travel) {
                (_, false) => (x, y),
                (true, true) => (x + 150.0, y),
                _ => (x, y + 68.0),
            };
            w.rt.pointer_down(x, y);
            w.rt.pointer_move(target.0, target.1);
            w.rt.frame(FRAME);
            w.shortcut('z');
            w.press(Key::Backspace);
            let range = w.rt.state.project().range();
            w.rt.accessibility_action("table-0-A1", rune::a11y::Action::Click, None);
            w.rt.frame(FRAME);
            assert_eq!(w.rt.state.project().range(), range);
            assert!(w.rt.state.project().tables[0].same(&before));
            w.rt.update(|s, tx| s.zoom(Zoom::Fit, tx));
            assert_eq!(w.rt.state.project().zoom, 1.0);
            let scroll = if cols { (-1000.0, 0.0) } else { (0.0, -500.0) };
            w.rt.wheel_event(
                WheelEvent::new(scroll.0, scroll.1)
                    .precise(true)
                    .at(target.0, target.1),
            );
            w.rt.frame(FRAME);
            assert!(w.rt.state.moving.is_some());
            assert!(
                w.rt.elements()
                    .iter()
                    .any(|e| e.key.as_deref() == Some(&key))
            );
            let landing = format!(
                "table-0-{}-{}",
                if cols { "col" } else { "row" },
                match (cols, travel) {
                    (true, true) => 13,
                    (true, false) => 11,
                    (false, true) => 18,
                    _ => 16,
                }
            );
            let axis = usize::from(!cols);
            let line = w.rt.presented("table-0-move-line").unwrap().0;
            let edge = w.rt.presented(&landing).unwrap().0;
            assert!((line[axis] + 1.5 - edge[axis]).abs() < 0.1);
            w.rt.pointer_move(target.0 + 0.1, target.1 + 0.1);
            w.rt.pointer_up(target.0, target.1);
            w.rt.frame(FRAME);
            let at = if cols {
                Pos::new(if travel { 12 } else { 10 }, 1)
            } else {
                Pos::new(1, if travel { 17 } else { 15 })
            };
            assert_eq!(w.rt.state.project().results.value(0, at), Value::Num(37.0));
            assert_eq!(w.rt.state.project().results.value(1, B2), Value::Num(37.0));
            w.shortcut('z');
            assert!(w.rt.state.project().tables[0].same(&before));
            w.rt.update(|s, _| {
                s.project().pan.set([0.0; 2]);
            });
            w.rt.frame(FRAME);
            let (x, y) = w.at(&key);
            w.rt.pointer_down(x, y);
            w.rt.pointer_move(x + 150.0, y + 68.0);
            w.rt.frame(FRAME);
            w.press(Key::Escape);
            w.rt.pointer_up(x + 150.0, y + 68.0);
            w.rt.frame(FRAME);
            assert!(w.rt.state.moving.is_none());
            assert!(w.rt.state.project().tables[0].same(&before));
        }
    }
}

#[test]
fn moving_headings_blocks_direct_voiceover_controls_and_rechecks_the_selection() {
    use crate::engine::Format;
    for (format, input, key) in [
        (Format::Checkbox, "FALSE", "table-0-B3-control"),
        (Format::Rating, "0", "table-0-B3-control-4"),
    ] {
        let mut w = Window::open();
        w.rt.update(|s, _| {
            let p = s.project_mut();
            p.tables[0].sheet.enter(Pos::new(1, 2), input);
            p.tables[0]
                .sheet
                .restyle(Rect::cell(Pos::new(1, 2)), |s| s.format = format);
            p.recalculate();
        });
        w.rt.frame(FRAME);
        w.rt.click("table-0-row-1");
        let before = w.rt.state.project().tables[0].clone();
        let range = w.rt.state.project().range();
        let (x, y) = w.at("table-0-row-1");
        w.rt.pointer_down(x, y);
        w.rt.pointer_move(x, y + 68.0);
        w.rt.frame(FRAME);
        w.rt.accessibility_action(key, rune::a11y::Action::Click, None);
        w.rt.frame(FRAME);
        assert_eq!(w.rt.state.project().range(), range);
        assert!(w.rt.state.project().tables[0].same(&before));
        w.rt.pointer_up(x, y + 68.0);
        w.rt.frame(FRAME);
        assert_eq!(
            w.rt.state.project().tables[0].sheet.input(Pos::new(0, 2)),
            "Online"
        );
        w.shortcut('z');
        assert!(w.rt.state.project().tables[0].same(&before));
        w.rt.pointer_down(x, y);
        w.rt.pointer_move(x, y + 68.0);
        w.rt.frame(FRAME);
        w.rt.update(|s, _| {
            let p = s.project_mut();
            (p.active.1, p.far) = (Pos::new(0, 4), Some(Pos::new(3, 4)));
        });
        w.rt.pointer_up(x, y + 68.0);
        w.rt.frame(FRAME);
        assert!(w.rt.state.project().tables[0].same(&before));
    }
}

#[test]
fn moving_headings_without_a_drag_selects_only_the_clicked_heading() {
    let mut w = Window::open();
    for all in [true, false] {
        w.rt.click("table-0-B2");
        if all {
            w.shortcut('a');
        } else {
            w.drag(w.at("table-0-row-1"), w.at("table-0-row-3"));
        }
        w.rt.click("table-0-row-2");
        assert_eq!(w.rt.state.project().range().to_string(), "A3:D3");
        w.press(Key::Backspace);
        let p = w.rt.state.project();
        assert_eq!(p.tables[0].sheet.input(B2), "$4800");
        assert_eq!(p.tables[0].sheet.input(Pos::new(1, 2)), "");
        assert_eq!(p.results.value(1, B2), Value::Num(8800.0));
        w.shortcut('z');
    }
}

impl Window {
    fn rows(&self) -> Vec<f32> {
        let t = &self.rt.state.project().tables[0];
        (0..t.rows).map(|r| t.height(r)).collect()
    }

    fn rect(&self, key: &str) -> [f32; 4] {
        self.rt.presented(&format!("table-0-{key}")).unwrap().0
    }
}

#[test]
fn a_row_follows_its_wrapped_text_until_someone_gives_it_a_height() {
    let mut w = Window::open();
    w.rt.click("table-0-A3");
    w.keys(&format!("{LONG}\n"));
    assert_eq!(w.rows(), [34.0; 6]);
    w.rt.click("table-0-A3");
    w.rt.update(|s, tx| s.act("wrap", tx));
    w.rt.frame(FRAME);
    let fitted = w.rows()[2];
    assert!(fitted > 100.0, "{fitted}");
    // Everything below moves down, and clicks land where cells are drawn.
    assert_eq!(w.rect("A4")[1], w.rect("A3")[1] + fitted);
    w.rt.click("table-0-B5");
    assert_eq!(w.rt.state.project().active, (0, Pos::new(1, 4)));
    w.drag(w.at("table-0-B2"), w.at("table-0-B4"));
    assert_eq!(w.rt.state.project().range().to_string(), "B2:B4");
    // A wider column needs fewer lines.
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].sheet.set_width(0, 300.0);
        p.recalculate();
    });
    assert!(w.rows()[2] < fitted);

    let (x, y) = w.at("table-0-resize-row-2");
    w.drag((x, y), (x, y + 30.0));
    let made = w.rows()[2];
    w.rt.update(|s, tx| {
        let p = s.project_mut();
        (p.active, p.far) = ((0, Pos::new(0, 1)), None);
        s.command("row-above", tx);
    });
    assert_eq!(w.rows()[3], made);
    w.rt.update(|s, tx| s.act("undo", tx));
    w.rt.frame(FRAME);
    let grip = w.at("table-0-resize-row-2");
    w.drag(grip, grip);
    w.drag(grip, grip);
    assert!(w.rt.state.project().tables[0].heights.is_empty());
}

#[test]
fn larger_text_makes_room_for_itself_and_lines_under_and_through_it_are_saved() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-A3");
    w.shortcut('u');
    let mut strike = rune::KeyEvent::from(Key::Command('x'));
    (strike.mods.cmd, strike.mods.shift) = (true, true);
    w.rt.key(strike);
    w.rt.update(|s, tx| s.act("size:28", tx));
    w.rt.frame(FRAME);
    let style = |w: &Window| w.rt.state.project().tables[0].sheet.style(Pos::new(0, 2));
    let now = style(&w);
    assert!(now.underline && now.strike && now.points() == 28);
    let high = w.rows()[2];
    assert!(high > 50.0 && w.rows()[1] == 34.0, "{high}");
    w.rt.update(|s, tx| s.act("size:13", tx));
    w.rt.frame(FRAME);
    assert_eq!((w.rows()[2], style(&w).size), (34.0, None));
    w.rt.update(|s, tx| s.act("bigger", tx));
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    let saved = w.rt.state.project().tables[0].sheet.style(Pos::new(0, 2));
    assert_eq!((saved.size, saved.strike), (Some(14), true));
    w.rt.update(|s, tx| s.act("clear-style", tx));
    assert_eq!(style(&w), Style::default());
}

#[test]
fn heights_are_saved_and_escape_puts_one_back() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.frame(FRAME);
    let (x, y) = w.at("table-0-resize-row-1");
    w.drag((x, y), (x, y + 26.0));
    w.drag((x, y + 26.0), (x, y - 500.0));
    assert_eq!(w.rows()[1], 20.0);
    let (x, y) = w.at("table-0-resize-row-1");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x, y + 60.0);
    w.rt.frame(FRAME);
    assert_eq!(w.rows()[1], 80.0);
    w.press(Key::Escape);
    w.rt.pointer_up(x, y + 60.0);
    assert_eq!(w.rows()[1], 20.0);
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    assert_eq!(w.rows(), [34.0, 20.0, 34.0, 34.0, 34.0, 34.0]);
    w.rt.click("table-0-B2");
    w.rt.update(|s, tx| s.act("fit-rows", tx));
    assert_eq!(w.rows(), [34.0; 6]);
}

#[test]
fn a_height_follows_its_row_when_sorting_and_nonsense_in_a_file_is_put_right() {
    let mut s = Canvas::new();
    let p = s.project_mut();
    p.tables[0].heights = [(1, 100.0), (2, 50.0)].into();
    (p.active, p.far) = ((0, Pos::new(1, 1)), Some(Pos::new(1, 5)));
    let sales = |s: &Canvas, row| s.project().results.value(0, Pos::new(1, row));
    let (online, retail) = (sales(&s, 1), sales(&s, 2));
    s.command("sort-up", &mut Tx::default());
    let heights = |s: &Canvas| s.project().tables[0].heights.clone();
    let at = |s: &Canvas, value: &crate::engine::Value| {
        (0..6).find(|&row| sales(s, row) == *value).unwrap()
    };
    let moved = [(at(&s, &online), 100.0), (at(&s, &retail), 50.0)];
    assert_ne!(at(&s, &online), 1);
    assert_eq!(heights(&s), moved.into());

    let odd = [(0, -34.0), (1, 5_000.0), (2, 40.0), (9, 40.0)].into();
    assert_eq!(
        rows::sound(odd, 6),
        [(0, 20.0), (1, 1_000.0), (2, 40.0)].into()
    );

    // Also where only some columns hold anything.
    let t = &mut s.project_mut().tables[1];
    t.sheet = Sheet::default();
    t.sheet.enter(Pos::new(0, 1), "2");
    t.sheet.enter(Pos::new(0, 2), "1");
    t.heights = [(1, 100.0)].into();
    let p = s.project_mut();
    (p.active, p.far) = ((1, Pos::new(0, 1)), None);
    p.recalculate();
    s.command("sort-up", &mut Tx::default());
    let t = &s.project().tables[1];
    assert_eq!((t.sheet.input(Pos::new(0, 2)), t.height(2)), ("2", 100.0));

    // One low row ends where it is drawn.
    let t = &mut s.project_mut().tables[1];
    let bottom = t.size()[1] - t.y(t.rows);
    (t.rows, t.heights) = (1, [(0, 20.0)].into());
    assert_eq!(t.size()[1], bottom + 20.0);
}

#[test]
fn the_editor_grows_with_its_text_and_option_return_adds_a_line() {
    let mut w = Window::open();
    let editor = |w: &Window| w.rt.presented(Place::Cell.key()).unwrap().0;
    let option_return = |w: &mut Window| {
        let mut ev = rune::KeyEvent::from(Key::Enter);
        ev.mods.alt = true;
        w.rt.key(ev);
        w.rt.frame(FRAME);
    };
    w.rt.click("table-0-A3");
    w.keys("Rent");
    let [x, y, own, high] = editor(&w);
    let [left, top, wide, _] = w.rect("A3");
    assert!((x - left).abs() < 1.0 && (y - top).abs() < 1.0 && (own - wide).abs() < 1.0);
    // It stays over its cell while the table is dragged.
    let from = w.at("table-0-title");
    w.rt.pointer_down(from.0, from.1);
    w.rt.pointer_move(from.0 + 31.0, from.1 - 37.0);
    let ([x, y, ..], [left, top, ..]) = (editor(&w), w.rect("A3"));
    assert!(
        (x - left).abs() < 1.0 && (y - top).abs() < 1.0,
        "{x} {left} {y} {top}"
    );
    w.rt.pointer_up(from.0 + 31.0, from.1 - 37.0);
    w.rt.frame(FRAME);
    // Longer text gets room to the right, and then more lines.
    w.keys(" for the flat in Lisbon");
    let grown = editor(&w);
    assert!(grown[2] > own + 50.0 && grown[3] == high, "{grown:?}");
    w.keys(&format!(" and {LONG} and {LONG}"));
    assert!(editor(&w)[3] > high + 15.0);
    w.press(Key::Escape);

    w.keys("One");
    option_return(&mut w);
    w.keys("Two\n");
    let at = Pos::new(0, 2);
    let input = |w: &Window| w.rt.state.project().tables[0].sheet.input(at).to_owned();
    assert_eq!(input(&w), "One\nTwo");
    assert_eq!(w.rows()[2], 51.0);
    // It survives the formula bar, which has one line.
    w.rt.click("table-0-A3");
    w.rt.click("formula");
    w.press(Key::End);
    w.keys("!");
    option_return(&mut w);
    w.keys("Three\n");
    assert_eq!(input(&w).lines().count(), 3, "{:?}", input(&w));

    // A formula stays as small as its cell, so that others can be clicked.
    w.rt.click("table-0-A4");
    w.keys("=SUM(B2:B3)+SUM(B2:B3)+SUM(B2:B3)");
    assert_eq!(editor(&w)[2], own);
    option_return(&mut w);
    assert_eq!(w.rt.state.editing, None);
}
