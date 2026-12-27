use super::*;
use crate::engine::Value;

const LONG: &str = "Rent for the flat in Lisbon, paid by both of us on the first of each month";

#[test]
fn move_commands_clear_a_series_that_leaves_its_range_and_save_valid_content() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    let range = Rect::new(B2, Pos::new(3, 3));
    w.rt.click("table-0-A2");
    w.keys("1\n2\n=A5\n=SUM(A2:A3)\n");
    w.rt.click("table-0-row-3");
    w.run("move-rows-up");
    assert_eq!(w.rt.state.project().results.display(0, Pos::new(0, 4)), "3");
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
        ("MINIFS(B2,A2:A3,1)", 10.0),
        ("MAXIFS(B2,A2:A3,1)", 20.0),
    ] {
        w.rt.click("table-0-C4");
        w.keys(&format!("={formula}\n"));
        w.rt.click("table-0-row-1");
        w.run("move-rows-down");
        let p = w.rt.state.project();
        assert_eq!(p.results.value(0, Pos::new(2, 3)), Value::Num(value));
    }
}

#[test]
fn move_commands_invalidate_waiting_cuts_on_undo_and_redo_but_not_untouched_cuts() {
    let link = |w: &mut Window, on: bool| {
        let p = w.rt.state.project_mut();
        p.google = on.then(|| google_tests::linked(p));
        if !on {
            p.tables.iter_mut().for_each(|t| t.sheet_id = None);
        }
    };
    for redo in [false, true] {
        let mut w = Window::open();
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
        link(&mut w, true);
        w.run(if redo { "redo" } else { "undo" });
        link(&mut w, false);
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
