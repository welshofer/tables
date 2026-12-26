use super::*;

impl Window {
    fn arrow(&mut self, key: Key, cmd: bool, shift: bool) {
        let mut ev: rune::KeyEvent = key.into();
        (ev.mods.cmd, ev.mods.shift) = (cmd, shift);
        self.rt.key(ev);
        self.rt.frame(FRAME);
    }

    fn active(&self) -> String {
        self.rt.state.project().range().to_string()
    }

    fn blank(cols: u32, rows: u32) -> Self {
        let mut w = Self::open();
        w.rt.click("new-canvas");
        w.keys("Entry\n");
        let t = &mut w.rt.state.project_mut().tables[0];
        (t.cols, t.rows) = (cols, rows);
        w.rt.state.project_mut().recalculate();
        w.rt.invalidate();
        w.rt.frame(FRAME);
        w
    }
}

#[test]
fn the_keyboard_never_moves_the_active_cell_out_of_sight() {
    for frozen in [false, true] {
        let mut w = Window::blank(30, 60);
        let t = &mut w.rt.state.project_mut().tables[0];
        (t.freeze_row, t.freeze_col) = (frozen, frozen);
        w.rt.click("table-0-B2");
        let [vw, vh] = w.rt.state.viewport;
        let left = sidebar::WIDTH;
        let top = view::BAR + 38.0;
        let visible = |w: &mut Window, key: Key, times: usize, shift: bool| {
            for _ in 0..times {
                w.arrow(key.clone(), false, shift);
                let p = w.rt.state.project();
                let at = p.far.unwrap_or(p.active.1);
                let (x, y) = w.at(&format!("table-0-{at}"));
                assert!((left..left + vw).contains(&x), "{at} at {x}");
                // A frozen first column must not cover what the keyboard moved to.
                if frozen && at.col > 0 {
                    assert!(x - 52.0 >= left + view::GUTTER + 103.0, "{at} at {x}");
                }
                assert!((top..top + vh).contains(&y), "{at} at {y}");
            }
        };
        visible(&mut w, Key::Down, 40, false);
        visible(&mut w, Key::Right, 25, false);
        visible(&mut w, Key::Up, 30, true);
        visible(&mut w, Key::Left, 24, true);
    }
    // A cell already in view leaves the canvas where it is.
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    let pan = w.rt.state.project().pan.get();
    w.arrow(Key::Down, false, false);
    assert_eq!(w.rt.state.project().pan.get(), pan);
}

#[test]
fn a_list_typed_from_the_last_row_keeps_every_entry() {
    let mut w = Window::blank(2, 2);
    w.rt.click("table-0-A2");
    w.keys("one\ntwo\nthree\n");
    let t = &w.rt.state.project().tables[0];
    assert_eq!(t.rows, 5);
    let input = |r| t.sheet.input(Pos::new(0, r));
    assert_eq!([input(1), input(2), input(3)], ["one", "two", "three"]);
    // An empty last row is room enough.
    w.keys("\n\n\n\n");
    assert_eq!(w.rt.state.project().tables[0].rows, 5);
    // The row an entry added goes with it.
    w.shortcut('z');
    let t = &w.rt.state.project().tables[0];
    assert_eq!((t.rows, t.sheet.input(Pos::new(0, 3))), (4, ""));

    // Totals close a table, until something else is typed over them.
    let mut w = Window::blank(1, 3);
    w.rt.click("table-0-A3");
    w.keys("=SUM(A1:A2)\n");
    assert_eq!(w.rt.state.project().tables[0].rows, 3);
    w.keys("42\n");
    w.keys("43\n");
    let t = &w.rt.state.project().tables[0];
    let input = |r| t.sheet.input(Pos::new(0, r));
    assert_eq!([input(2), input(3)], ["42", "43"]);
}

#[test]
fn tab_fills_rows_and_return_goes_back_to_where_they_began() {
    let mut w = Window::blank(3, 2);
    w.rt.click("table-0-B1");
    w.keys("b");
    w.press(Key::Tab);
    w.keys("c\n");
    assert_eq!(w.active(), "B2");
    w.press(Key::Tab);
    w.press(Key::Tab);
    assert_eq!(w.active(), "C2", "nothing was typed, so no row is added");
    w.keys("x");
    w.press(Key::Tab);
    assert_eq!(w.active(), "A3");
    assert_eq!(w.rt.state.project().tables[0].rows, 3);
    w.arrow(Key::Tab, false, true);
    assert_eq!(w.active(), "C2");
    // Moving any other way starts afresh, even back to the same cell.
    w.arrow(Key::Up, false, false);
    w.keys("d\n");
    assert_eq!(w.active(), "C2");
    w.rt.click("table-0-A1");
    w.press(Key::Tab);
    w.arrow(Key::Down, false, false);
    w.arrow(Key::Up, false, false);
    w.keys("e\n");
    assert_eq!(w.active(), "B2");
    // Nor does a run carry over to the same place on another canvas.
    w.rt.click("table-0-C1");
    w.rt.click("project-0");
    w.rt.click("table-0-B1");
    w.press(Key::Tab);
    w.rt.click("project-1");
    w.keys("f\n");
    assert_eq!(w.active(), "C2");
}

#[test]
fn command_arrows_jump_over_data_and_gaps_and_command_a_widens() {
    let mut w = Window::blank(3, 12);
    for (row, text) in [(1, "1"), (2, "2"), (3, "3"), (8, "9")] {
        w.rt.state.project_mut().tables[0]
            .sheet
            .enter(Pos::new(1, row), text);
    }
    w.rt.click("table-0-B2");
    let mut went = Vec::new();
    for _ in 0..3 {
        w.arrow(Key::Down, true, false);
        went.push(w.active());
    }
    assert_eq!(went, ["B4", "B9", "B12"]);
    w.arrow(Key::Up, true, true);
    assert_eq!(w.active(), "B9:B12");
    w.shortcut('a');
    assert_eq!(w.active(), "A1:C12");
    assert!(w.rt.state.project().selected.is_empty());
    w.shortcut('a');
    assert_eq!(w.rt.state.project().selected, [0]);
}
