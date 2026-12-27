use super::*;

const A1: Pos = Pos::new(0, 0);

impl Window {
    /// A blank third table with these cells down its first column.
    fn column(&mut self, inputs: &[&str]) {
        self.rt.click("add-table");
        for (row, input) in (1..).zip(inputs) {
            self.enter(&format!("A{row}"), input);
        }
    }

    fn enter(&mut self, at: &str, input: &str) {
        self.rt.click(&format!("table-2-{at}"));
        self.keys(&format!("{input}\n"));
        // A second click on the same cell would edit it.
        self.rt.click("table-2-D2");
    }

    fn select(&mut self, from: &str, to: &str) {
        let [from, to] = [from, to].map(|at| self.at(&format!("table-2-{at}")));
        self.drag(from, to);
    }

    fn pull(&mut self, to: &str) {
        self.drag(self.at("table-2-fill"), self.at(&format!("table-2-{to}")));
    }

    fn shown(&self, range: &str) -> Vec<String> {
        let range = names::references(&format!("={range}"))[0].reference.rect();
        let p = self.rt.state.project();
        range.iter().map(|at| p.results.display(2, at)).collect()
    }
}

#[test]
fn pulling_the_dot_continues_a_series_and_one_undo_takes_it_back() {
    let mut w = Window::open();
    w.column(&["1", "3"]);
    w.select("A1", "A2");
    w.pull("A5");
    assert_eq!(w.shown("A1:A6"), ["1", "3", "5", "7", "9", ""]);
    assert_eq!(w.rt.state.project().range().to_string(), "A1:A5");
    w.rt.update(|s, tx| s.act("undo", tx));
    assert_eq!(w.shown("A1:A3"), ["1", "3", ""]);
    // Sideways it repeats, as there is nothing to continue across.
    w.select("A1", "A2");
    w.pull("C2");
    assert_eq!(w.shown("A1:C2"), ["1", "1", "1", "3", "3", "3"]);
}

#[test]
fn formulas_follow_their_cells_also_into_other_tables() {
    let mut w = Window::open();
    w.column(&["=Revenue::B2", "=A1*$A$1"]);
    w.rt.click("table-2-A1");
    w.pull("C1");
    assert_eq!(w.shown("A1:C1"), ["$4,800.00", "$1,900.00", "$2,900.00"]);
    w.rt.click("table-2-A2");
    w.pull("A3");
    let sheet = &w.rt.state.project().tables[2].sheet;
    assert_eq!(sheet.input(Pos::new(0, 2)), "=A2*$A$1");
}

#[test]
fn the_dot_stays_usable_in_the_last_cell_and_away_while_it_would_mislead() {
    let mut w = Window::open();
    w.column(&["Week 9"]);
    w.rt.click("table-2-A1");
    w.pull("D1");
    assert_eq!(
        w.shown("A1:D1"),
        ["Week 9", "Week 10", "Week 11", "Week 12"]
    );
    // Up from the last cell, beside the grip that resizes the table.
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[2].sheet.enter(Pos::new(3, 5), "Week 12");
        p.recalculate();
    });
    w.rt.click("table-2-D6");
    w.pull("D4");
    assert_eq!(w.shown("D4:D6"), ["Week 10", "Week 11", "Week 12"]);
    let p = w.rt.state.project();
    assert_eq!((p.tables[2].cols, p.tables[2].rows), (4, 6));

    let (x, y) = w.at("table-2-fill");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x, y - 120.0);
    w.rt.frame(FRAME);
    assert!(w.rt.state.filling().is_some());
    w.press(Key::Escape);
    w.rt.pointer_up(x, y - 120.0);
    w.rt.frame(FRAME);
    assert!(w.rt.state.filling().is_none());
    assert_eq!(w.shown("D2:D4"), ["", "", "Week 10"]);

    w.keys("5");
    assert!(w.rt.find("table-2-fill").is_none());
    w.press(Key::Escape);
    w.rt.update(|s, tx| s.command("filter:3:5", tx));
    w.rt.frame(FRAME);
    assert!(w.rt.state.project().tables[2].filter.is_some());
    assert!(w.rt.find("table-2-fill").is_none());
    assert!(!w.rt.state.available("fill-right"));
}

#[test]
fn the_dot_follows_a_frozen_column_and_hides_under_it() {
    let mut w = Window::open();
    w.column(&["1"]);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[2];
        t.freeze_col = true;
        t.sheet.enter(Pos::new(0, 5), "6");
        // As far as the frozen column goes: to the right edge, beside the resize grip.
        let far = t.x(t.cols) - t.sheet.width(0);
        let [x, _] = t.position.get();
        let [_, y] = p.pan.get();
        p.pan.set([-x - far, y]);
        p.recalculate();
    });
    w.rt.frame(FRAME);
    w.rt.click("table-2-A6");
    w.pull("A4");
    assert_eq!(w.shown("A1:A6"), ["1", "", "", "6", "6", "6"]);
    let p = w.rt.state.project();
    assert_eq!((p.tables[2].cols, p.tables[2].rows), (4, 6));

    // B is behind the frozen column by now.
    w.rt.update(|s, _| {
        s.project_mut().active.1 = Pos::new(1, 1);
        s.project_mut().far = None;
    });
    w.rt.frame(FRAME);
    assert!(w.rt.find("table-2-fill").is_none());
}

#[test]
fn frozen_cells_are_filled_only_where_the_pointer_is_over_them() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.rt.update(|s, _| {
        let t = &mut s.project_mut().tables[2];
        t.position.set([0.0; 2]);
        (t.rows, t.freeze_row, t.freeze_col) = (12, true, true);
        let inputs = [["Name", "Count"], ["a", "7"], ["", ""], ["c", ""]];
        for (row, inputs) in (0..).zip(inputs) {
            for (col, input) in (0..).zip(inputs) {
                t.sheet.enter(Pos::new(col, row), input);
            }
        }
        t.sheet.enter(Pos::new(1, 8), "x");
    });
    // The dot of a cell, with this much of B2 left beside the frozen column and under the row.
    let show = |w: &mut Window, active: Pos, left: [f32; 2]| {
        w.rt.update(|s, _| {
            let p = s.project_mut();
            let [width, height] = [p.tables[2].width(1), p.tables[2].height(1)];
            p.pan.set([left[0] - width, left[1] - height - view::TITLE]);
            (p.active, p.far) = ((2, active), None);
            p.recalculate();
        });
        // Later than a double-click.
        w.rt.frame(1.0);
        w.at("table-2-fill")
    };
    let pull = |w: &mut Window, (x, y): (f32, f32), dx: f32, dy: f32| {
        w.drag((x, y), (x + dx, y + dy));
        w.shown("B1:C3").join(",")
    };
    // A click fills nothing, also when it moves a little.
    for (dx, dy) in [(0.0, 0.0), (0.0, 3.5), (0.0, -3.5), (3.5, 0.0), (-3.5, 0.0)] {
        let dot = show(&mut w, B2, [6.0; 2]);
        assert_eq!(pull(&mut w, dot, dx, dy), "Count,,7,,,", "{dx} {dy}");
    }
    // A pull along a row or a column stays in it.
    let dot = show(&mut w, B2, [6.0; 2]);
    assert_eq!(pull(&mut w, dot, -4.0, 10.0), "Count,,7,,,");
    let dot = show(&mut w, Pos::new(0, 3), [6.0; 2]);
    assert_eq!(pull(&mut w, dot, 0.0, 10.0), "Count,,7,,,");
    assert_eq!(w.shown("A4:B4"), ["c", ""]);
    let dot = show(&mut w, B2, [6.0; 2]);
    assert_eq!(pull(&mut w, dot, 60.0, -4.0), "Count,,7,7,,");
    let dot = show(&mut w, B2, [6.0; 2]);
    assert_eq!(pull(&mut w, dot, -4.0, 30.0), "Count,,7,7,7,");
    // One from below goes to the first row that shows, and only then to the header.
    for i in 0..20 {
        let under = -8.0 - i as f32 / 7.0;
        let dot = show(&mut w, Pos::new(1, 8), [6.0, under]);
        assert_eq!(pull(&mut w, dot, 0.0, -217.0), "Count,,7,7,x,", "{under}");
    }
    let dot = show(&mut w, B2, [6.0; 2]);
    assert_eq!(pull(&mut w, dot, 0.0, -20.0), "7,,7,7,x,");
    assert_eq!(w.shown("A1:A2"), ["Name", "a"]);
    // While they are hidden, only the one that would be there is under the pointer.
    w.rt.update(|s, _| {
        let t = &mut s.project_mut().tables[2];
        t.hidden_rows.insert(0);
        t.hidden_cols.insert(0);
        t.sheet.enter(Pos::new(1, 8), "y");
        t.sheet.enter(Pos::new(3, 1), "z");
    });
    let dot = show(&mut w, Pos::new(1, 8), [6.0, -102.0]);
    pull(&mut w, dot, 0.0, -150.0);
    assert_eq!(w.shown("B2:B9").join(","), "7,x,x,y,y,y,y,y");
    let dot = show(&mut w, Pos::new(3, 1), [-102.0, 6.0]);
    pull(&mut w, dot, -150.0, 0.0);
    assert_eq!(w.shown("B2:D2").join(","), "7,z,z");
}

#[test]
fn fill_down_and_right_copy_the_first_cells_and_a_double_click_follows_the_next_column() {
    let mut w = Window::open();
    w.column(&["Week 1", "b", "c", "d"]);
    w.select("A1", "A3");
    w.rt.update(|s, tx| s.act("fill-down", tx));
    assert_eq!(w.shown("A1:A4"), ["Week 1", "Week 1", "Week 1", "d"]);
    // A single cell takes the one before it.
    w.rt.click("table-2-B1");
    w.rt.update(|s, tx| s.act("fill-right", tx));
    assert_eq!(w.shown("A1:B2"), ["Week 1", "Week 1", "Week 1", ""]);
    w.rt.click("table-2-A1");
    assert!(!w.rt.state.available("fill-down") && !w.rt.state.available("fill-right"));

    w.enter("B1", "=ROW()");
    w.rt.click("table-2-B1");
    let at = w.at("table-2-fill");
    w.drag(at, at);
    w.drag(at, at);
    assert_eq!(w.shown("B1:B6"), ["1", "2", "3", "4", "", ""]);
    assert_eq!(w.rt.state.project().active, (2, Pos::new(1, 0)));
    assert_eq!(w.rt.state.project().tables[2].sheet.input(A1), "Week 1");
}

#[test]
fn a_click_on_the_dot_fills_nothing_and_a_second_one_only_if_it_stays() {
    let mut w = Window::open();
    w.column(&["Week 1", "b", "c", "d"]);
    w.enter("B1", "Row");
    w.enter("B2", "=ROW()");
    // In a low row, the dot is close to the cell above as well.
    w.rt.update(|s, tx| {
        s.project_mut().tables[2].heights.insert(1, 20.0);
        s.zoom_at(0.5, [0.0; 2], tx);
    });
    w.rt.frame(1.0);
    w.rt.click("table-2-B2");
    let mut press = |clicks: u32, far: f32, end: f32| {
        w.rt.frame(1.0);
        let (x, y) = w.at("table-2-fill");
        w.rt.pointer_move(x, y);
        for _ in 1..clicks {
            w.rt.pointer_down(x, y);
            w.rt.pointer_up(x, y);
        }
        w.rt.pointer_down(x, y);
        for by in [far, end] {
            w.rt.pointer_move(x, y + by);
            w.rt.frame(FRAME);
        }
        w.rt.pointer_up(x, y + end);
        w.rt.frame(FRAME);
        w.shown("B1:B5").join(",")
    };
    assert_eq!(press(1, 3.5, 3.5), "Row,2,,,");
    assert_eq!(press(1, -3.5, -3.5), "Row,2,,,");
    assert_eq!(press(2, 100.0, 0.0), "Row,2,,,");
    assert_eq!(press(2, -3.5, -3.5), "Row,2,3,4,");
}

#[test]
fn a_pull_goes_its_longer_way_and_no_farther_than_the_pointer() {
    let mut w = Window::open();
    w.column(&["a", "b", "c", "d", "e", "f"]);
    w.enter("C5", "x");
    // A low row, so that the one above is close.
    w.rt.update(|s, _| {
        s.project_mut().tables[2].heights.insert(4, 20.0);
    });
    let mut pull = |dx: f32, dy: f32| {
        w.rt.frame(1.0);
        w.rt.click("table-2-C5");
        w.rt.frame(FRAME);
        let (x, y) = w.at("table-2-fill");
        w.drag((x, y), (x + dx, y + dy));
        let p = w.rt.state.project();
        let range = p.range().to_string();
        if range != "C5" {
            w.rt.update(|s, tx| s.act("undo", tx));
        }
        range
    };
    // Along the row, also with a drift up or down that ends in another one.
    assert_eq!(pull(60.0, -12.0), "C5:D5");
    assert_eq!(pull(60.0, -25.0), "C5:D5");
    assert_eq!(pull(60.0, 30.0), "C5:D5");
    assert_eq!(pull(30.0, 40.0), "C5:C6");
    // Up and to the left, a cell counts when the pointer is over it.
    assert_eq!(pull(0.0, -17.0), "C5");
    assert_eq!(pull(0.0, -25.0), "C4:C5");
    assert_eq!(pull(0.0, -50.0), "C4:C5");
    assert_eq!(pull(-100.0, 0.0), "C5");
    assert_eq!(pull(-110.0, -25.0), "B5:C5");
    // Down and to the right, halfway into the next one is enough.
    assert_eq!(pull(0.0, 14.0), "C5");
    assert_eq!(pull(0.0, 20.0), "C5:C6");
    assert_eq!(pull(14.0, 0.0), "C5");
    assert_eq!(pull(20.0, 0.0), "C5:D5");
}

#[test]
fn a_pull_goes_on_while_the_canvas_is_scrolled() {
    let mut w = Window::open();
    w.rt.click("add-table");
    // How far the pointer goes down in all, how far the canvas is scrolled then, and the outline.
    let mut pull = |row: u32, frozen: bool, steps: &[(f32, f32, &str)]| {
        w.rt.update(|s, _| {
            let p = s.project_mut();
            let t = &mut p.tables[2];
            t.position.set([0.0; 2]);
            (t.rows, t.freeze_row, t.sheet) = (20, frozen, Sheet::default());
            t.sheet.enter(Pos::new(1, row), "x");
            p.pan.set([0.0; 2]);
            (p.active, p.far) = ((2, Pos::new(1, row)), None);
            p.recalculate();
        });
        w.rt.frame(1.0);
        let (x, y) = w.at("table-2-fill");
        w.rt.pointer_move(x, y);
        w.rt.pointer_down(x, y);
        w.rt.frame(FRAME);
        for &(moved, scrolled, outline) in steps {
            w.rt.pointer_move(x, y + moved);
            w.rt.frame(FRAME);
            let ev = rune::WheelEvent::new(0.0, scrolled).precise(true);
            w.rt.wheel_event(ev.at(x, y + moved));
            w.rt.frame(FRAME);
            assert_eq!(w.rt.state.filling().unwrap().to_string(), outline);
            // It is the same when the pointer goes on from there.
            w.rt.pointer_move(x, y + moved + 0.1);
            w.rt.frame(FRAME);
            assert_eq!(w.rt.state.filling().unwrap().to_string(), outline);
        }
        w.rt.pointer_up(x, y + steps[steps.len() - 1].0);
        w.rt.frame(FRAME);
        w.shown("B1:B14").concat()
    };
    let steps = [
        (0.0, -3.0, "B5"),
        (0.0, -100.0, "B5:B8"),
        (40.0, 0.0, "B5:B9"),
        // The canvas stops in its corner, long before this much.
        (40.0, 900.0, "B5:B6"),
        (-60.0, 0.0, "B3:B5"),
        (40.0, -240.0, "B5:B13"),
    ];
    assert_eq!(pull(4, false, &steps), "xxxxxxxxx");
    // Also when a frozen row covers the dot meanwhile.
    assert_eq!(pull(4, true, &steps), "xxxxxxxxx");
    // The dot of a frozen cell stays while the others go by.
    let steps = [(40.0, 0.0, "B1:B2"), (40.0, -100.0, "B1:B5")];
    assert_eq!(pull(0, true, &steps), "xxxxx");
}

#[test]
fn a_scrolled_pull_reaches_frozen_cells_only_under_the_pointer() {
    let mut w = Window::open();
    w.rt.click("add-table");
    // Each starts far from the frozen cells and goes to just beside them. Then its start is
    // scrolled away under them.
    for (start, moved, scrolled, before, after) in [
        (
            Pos::new(1, 4),
            [0.0, -170.0],
            [0.0, -400.0],
            "B1:B5",
            "B5:B12",
        ),
        (
            Pos::new(4, 1),
            [-408.0, 0.0],
            [-700.0, 0.0],
            "B2:E2",
            "E2:H2",
        ),
    ] {
        w.rt.update(|s, _| {
            let p = s.project_mut();
            let t = &mut p.tables[2];
            t.position.set([0.0; 2]);
            (t.rows, t.cols, t.freeze_row, t.freeze_col) = (30, 20, true, true);
            p.pan.set([0.0; 2]);
            (p.active, p.far) = ((2, start), None);
            p.recalculate();
        });
        w.rt.frame(1.0);
        let (x, y) = w.at("table-2-fill");
        let (to_x, to_y) = (x + moved[0], y + moved[1]);
        w.rt.pointer_move(x, y);
        w.rt.pointer_down(x, y);
        w.rt.pointer_move(to_x, to_y);
        w.rt.frame(FRAME);
        assert_eq!(w.rt.state.filling().unwrap().to_string(), before);
        let ev = rune::WheelEvent::new(scrolled[0], scrolled[1]).precise(true);
        w.rt.wheel_event(ev.at(to_x, to_y));
        w.rt.frame(FRAME);
        assert_eq!(w.rt.state.filling().unwrap().to_string(), after);
        w.press(Key::Escape);
        w.rt.pointer_up(to_x, to_y);
        w.rt.frame(FRAME);
    }
}

#[test]
fn times_go_on_by_the_hour_and_dates_are_edited_as_dates() {
    let mut w = Window::open();
    w.column(&["9:30 AM", "1/5/2026", "x"]);
    w.rt.click("table-2-A1");
    w.pull("C1");
    assert_eq!(w.shown("A1:C1"), ["9:30 AM", "10:30 AM", "11:30 AM"]);

    // Seconds aren't lost on the way, and text from before times could be typed goes on as well.
    w.enter("B2", "1/5/2026 19:08:10");
    w.rt.update(|s, _| {
        let sheet = &mut s.project_mut().tables[2].sheet;
        sheet.enter(Pos::new(2, 1), "22:30");
        let auto = |style: &mut Style| style.format = Format::Auto;
        sheet.restyle(Rect::cell(Pos::new(2, 1)), auto);
        s.project_mut().recalculate();
    });
    w.rt.click("table-2-B2");
    w.pull("B3");
    w.rt.click("table-2-C2");
    w.pull("C4");
    assert_eq!(w.shown("C2:C4"), ["22:30", "23:30", "00:30"]);
    let input = |w: &Window, at| w.rt.state.project().tables[2].sheet.input(at).to_owned();
    assert_eq!(input(&w, Pos::new(1, 2)), "Jan 6, 2026 7:08:10 PM");

    // As a date comes from Google Sheets: a number with the style of a date.
    let at = Pos::new(0, 1);
    w.rt.update(|s, _| {
        let sheet = &mut s.project_mut().tables[2].sheet;
        sheet.enter(at, "46027");
        sheet.restyle(Rect::cell(at), |style| {
            style.format = Format::Custom(crate::engine::pattern::Pattern::new("D/M/YYYY"));
        });
        s.project_mut().recalculate();
    });
    w.rt.click("table-2-A2");
    assert_eq!(w.rt.state.raw(), "Jan 5, 2026");
    w.press(Key::Enter);
    assert_eq!(w.rt.state.input.text, "Jan 5, 2026");
    // Looking doesn't change anything.
    w.press(Key::Enter);
    assert_eq!(
        (input(&w, at), w.shown("A2:A2")),
        ("46027".into(), vec!["5/1/2026".into()])
    );
    w.rt.click("table-2-D2");
    w.enter("A2", "2/1/2026");
    assert_eq!(w.shown("A2:A2"), ["1/2/2026"]);
    w.rt.click("table-2-A2");
    w.pull("A3");
    assert_eq!(w.shown("A2:A3"), ["1/2/2026", "2/2/2026"]);
    // A time in that cell is shown as one.
    w.enter("A2", "14:05");
    assert_eq!(w.shown("A2:A2"), ["14:05"]);
}
