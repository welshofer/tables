use super::*;
use crate::engine::Value;

const A1: Pos = Pos::new(0, 0);
const B1: Pos = Pos::new(1, 0);

fn border_update(w: &mut Window, change: impl FnOnce(&mut Project)) {
    w.rt.update(|s, _| {
        change(s.project_mut());
        s.project_mut().recalculate();
    });
    w.rt.frame(FRAME);
}

fn border_window(mut w: Window) -> Window {
    w.rt.set_viewport((2300.0, 1500.0), 2.0);
    w.rt.click("add-table");
    border_update(&mut w, |p| {
        p.tables[0].position.set([560.0, 0.0]);
        p.tables[1].position.set([5000.0, 0.0]);
        p.tables[2].position.set([0.0; 2]);
        (p.tables[2].rows, p.tables[2].sheet) = (8, Sheet::default());
        p.tables[2].sheet.enter(Pos::new(1, 5), "11");
        p.pan.set([18.0; 2]);
    });
    w
}

fn border_start(w: &Window, zoom: f32) -> (f32, f32) {
    let [x, y, wide, _] = w.rt.presented("table-2-move-cells-left").unwrap().0;
    (x + wide / 2.0, y + 6.0 * zoom)
}

fn border_number(w: &Window, table: usize, at: Pos, number: f64) {
    let p = w.rt.state.project();
    assert_eq!(p.results.value(table, at), Value::Num(number));
}

fn border_data(w: Window, text: &str, reference: &str, zoom: f32) -> Window {
    let mut w = border_window(w);
    let first = if text.contains('\t') { "A2" } else { "B1" };
    w.rt.click(&format!("table-2-{first}"));
    w.rt.update(|s, tx| s.paste(text, tx));
    border_update(&mut w, |p| {
        let t = &mut p.tables[2];
        t.name = "Lookup".into();
        t.sheet.enter(Pos::new(3, 5), &format!("=SUM({reference})"));
        let formula = format!("=SUM({}{reference})", names::qualifier(&t.name));
        p.tables[1].sheet.enter(B2, &formula);
        p.zoom = zoom;
    });
    w
}

#[test]
fn selection_border_dragging_follows_exact_and_whole_ranges_and_saves() {
    for (reference, text, hidden, copy, zoom) in [
        ("B1:B4", "1\n2\n3\n4", true, false, 1.0),
        ("A2:D2", "1\t2\t3\t4", true, false, 1.0),
        ("B:B", "1\n2\n3\n4\n5\n6\n7\n8", false, false, 0.5),
        ("2:2", "1\t2\t3\t4", false, false, 2.0),
        ("2:2", "1\t2\t3\t4", false, true, 2.0),
    ] {
        let file = persistence_tests::Workspace::new();
        let mut w = border_data(file.open(), text, reference, zoom);
        let from = w.rt.state.project().range();
        border_update(&mut w, |p| {
            let t = &mut p.tables[2];
            t.sheet.restyle(from, |s| s.italic = true);
            t.sheet.set_note(from.min, Some("Follow me.".into()));
            if !hidden {
                return;
            }
            let cols = reference == "A2:D2";
            match cols {
                true => p.tables[0].hidden_cols.insert(2),
                false => p.tables[0].hidden_rows.insert(2),
            };
            let hidden = if cols { Pos::new(2, 1) } else { Pos::new(1, 2) };
            p.tables[0].sheet.enter(hidden, "999");
            p.charts.push(charts::Chart::new(2, from, [1800.0, 800.0]));
            p.charts[0].series = Some(from.min.col);
        });
        let before = w.rt.state.project().tables[..].to_vec();
        let value = if reference == "B:B" { 36.0 } else { 10.0 };
        border_number(&w, 1, B2, value);
        let (x, y) = border_start(&w, zoom);
        let to = w.at("table-0-B2");
        w.rt.pointer_down(x, y);
        w.rt.pointer_move(to.0, to.1);
        w.rt.frame(FRAME);
        let held = if copy { Mods::ALT } else { Mods::NONE };
        w.rt.physical_input(rune::PhysicalInput::Modifiers(held));
        w.rt.pointer_up(to.0, to.1);
        w.rt.frame(FRAME);
        w.rt.physical_input(rune::PhysicalInput::Modifiers(Mods::NONE));
        let p = w.rt.state.project();
        border_number(&w, 1, B2, value);
        border_number(&w, 2, Pos::new(3, 5), value);
        assert_eq!(p.tables[0].sheet.cell(B2), before[2].sheet.cell(from.min));
        if hidden {
            assert!(p.tables[1].sheet.input(B2).contains(','));
            assert_eq!(p.charts[0].table, 0);
        }
        let expected = if copy { "1" } else { "" };
        assert_eq!(w.input(2, from.min.col, from.min.row), expected);
        w.shortcut('z');
        let p = w.rt.state.project();
        assert!(p.tables.iter().zip(&before).all(|(a, b)| a.same(b)));
        w.run("redo");
        w.rt.frame(1.0);
        drop(w);
        border_number(&file.open(), 1, B2, value);
    }
}

#[test]
fn selection_border_dragging_refuses_implicit_or_partial_ranges() {
    for (formula, value, first, last) in [
        ("SUMIF(A2:A3,\">0\",B2)", 30.0, "B2", "B3"),
        ("ROWS(B2:B3)", 2.0, "B2", "B3"),
        ("LOOKUP(10,A2:B2,A3)", 20.0, "A4", "A4"),
        ("SUMIF(Revenue::A:A,B2,Revenue::C:C)", 1900.0, "B6", "B6"),
    ] {
        let mut w = border_window(Window::open());
        w.rt.click("table-2-A2");
        w.rt.update(|s, tx| s.paste("1\t10\n2\t20\n20", tx));
        if first == "B6" {
            w.enter("B2", "Online");
        }
        w.enter("C2", &format!("={formula}"));
        w.select(first, last);
        border_update(&mut w, |p| {
            p.tables[0].hidden_rows.insert(2);
        });
        w.drag(border_start(&w, 1.0), w.at("table-0-B2"));
        border_number(&w, 2, Pos::new(2, 1), value);
        assert_eq!(w.input(2, 1, 2), "20");
        let landed = if first == "B6" { 11.0 } else { 4800.0 };
        border_number(&w, 0, B2, landed);
    }
}

#[test]
fn selection_border_dragging_drops_only_on_visible_cells() {
    let mut w = border_window(Window::open());
    w.rt.update(|s, _| {
        s.inspector = true;
        let p = s.project_mut();
        p.tables[0].show_caption = true;
        p.tables[1].position.set([960.0, 50.0]);
        p.order.swap(0, 1);
    });
    w.rt.frame(FRAME);
    w.rt.click("table-2-B6");
    let [left, top, width, height] = w.rt.presented("canvas").unwrap().0;
    for where_to in 0..10 {
        if where_to == 1 {
            border_update(&mut w, |p| {
                (p.tables[0].freeze_col, p.tables[0].freeze_row) = (true, true);
                p.pan.set([-40.0, -120.0]);
            });
        }
        if where_to >= 8 {
            border_update(&mut w, |p| {
                p.tables[0].show_caption = false;
                let position = [[520.0, 170.0], [960.0, 50.0]][where_to - 8];
                p.tables[1].position.set(position);
            });
        }
        let before = w.rt.state.project().tables[..].to_vec();
        let to = match where_to {
            0 | 1 => w.at("table-0-col-1"),
            2 => (left - 20.0, top + 100.0),
            3 => (left + width + 100.0, top + 100.0),
            5 => w.at("table-0-caption"),
            6 | 7 => {
                let [x, y, _, _] = w.rt.presented("table-0-resize").unwrap().0;
                let offset = [(8.0, 8.0), (16.0, 12.0)][where_to - 6];
                (x + offset.0, y + offset.1)
            }
            8 => w.at("table-0-add-row"),
            9 => w.at("table-0-add-column"),
            _ => (left + 100.0, top + height + 20.0),
        };
        w.drag(border_start(&w, 1.0), to);
        let p = w.rt.state.project();
        assert!(p.tables.iter().zip(&before).all(|(a, b)| a.same(b)));
    }
}

#[test]
fn selection_border_dragging_returns_from_two_points_outside_without_overwriting() {
    let mut w = border_window(Window::open());
    w.rt.click("table-2-B2");
    w.rt.update(|s, tx| s.paste("1\t2\n3\t4", tx));
    w.rt.frame(FRAME);
    let before = w.rt.state.project().tables[2].clone();
    let (x, y) = border_start(&w, 1.0);
    let from = (x - 2.0, y);
    w.rt.pointer_down(from.0, from.1);
    w.rt.pointer_move(from.0 + 150.0, from.1 + 60.0);
    w.rt.frame(FRAME);
    assert!(w.rt.find("table-2-fill").is_none());
    w.rt.pointer_move(from.0, from.1);
    w.rt.pointer_up(from.0, from.1);
    w.rt.frame(FRAME);
    assert!(w.rt.state.project().tables[2].same(&before));
}

#[test]
fn selection_border_dragging_follows_after_formula_continuation() {
    let mut w = border_window(Window::open());
    border_update(&mut w, |p| {
        p.tables[2].sheet.enter(Pos::new(0, 1), "5");
        for row in [0, 1] {
            p.tables[2].sheet.enter(Pos::new(3, row), "=$A$2");
        }
    });
    w.rt.click("table-2-A2");
    w.drag(border_start(&w, 1.0), w.at("table-2-B3"));
    let p = w.rt.state.project();
    assert_eq!(p.tables[2].sheet.input(Pos::new(3, 2)), "=$B$3");
    border_number(&w, 2, Pos::new(3, 2), 5.0);
    w.shortcut('z');
    assert_eq!(w.input(2, 0, 1), "5");
}

#[test]
fn selection_border_dragging_preserves_refused_cuts_and_moves_hidden_chart_data() {
    let mut w = border_window(Window::open());
    w.rt.click("table-2-B1");
    w.rt.update(|s, tx| s.paste("1\n2\n3\n4", tx));
    w.rt.click("table-0-A2");
    w.shortcut('x');
    border_update(&mut w, |p| p.tables[0].footer = true);
    w.drag(w.at("table-2-B1"), w.at("table-2-B4"));
    for target in ["table-0-B4", "table-0-B6"] {
        w.drag(border_start(&w, 1.0), w.at(target));
        assert!(w.rt.state.notice.is_some());
    }
    w.rt.click("table-2-D7");
    w.shortcut('v');
    assert_eq!(w.input(2, 3, 6), "Online");
    w.drag(w.at("table-2-B1"), w.at("table-2-B3"));
    border_update(&mut w, |p| {
        p.tables[0].footer = false;
        p.tables[2].hidden_rows.insert(1);
        p.tables[2].freeze_row = true;
        let range = Rect::new(B1, Pos::new(1, 2));
        p.charts.push(charts::Chart::new(2, range, [1800.0, 800.0]));
        p.pan.set([18.0, -120.0]);
    });
    assert!(w.rt.find("table-2-move-cells-left").is_some());
    w.drag(border_start(&w, 1.0), w.at("table-0-B3"));
    let p = w.rt.state.project();
    assert_eq!(p.charts[0].table, 0);
    assert_eq!(p.charts[0].range, Rect::new(Pos::new(1, 2), Pos::new(1, 3)));
    assert_eq!(p.tables[2].sheet.input(B2), "2");
    for (row, value) in [(2, 1.0), (3, 3.0)] {
        border_number(&w, 0, Pos::new(1, row), value);
    }
}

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

#[test]
fn autofill_continues_into_the_empty_cells_that_are_selected() {
    let mut w = Window::open();
    w.column(&["Month", "Jan", "Feb"]);
    w.enter("B2", "INV-009");
    w.select("A2", "B5");
    w.choose("autofill-down");
    assert_eq!(w.shown("A1:A6"), ["Month", "Jan", "Feb", "Mar", "Apr", ""]);
    // Each column has its own series, and an empty cell in it is part of that.
    assert_eq!(w.shown("B2:B5"), ["INV-009", "", "INV-009", ""]);
    assert_eq!(w.rt.state.project().range().to_string(), "A2:B5");
    w.shortcut('z');
    assert_eq!(w.shown("A2:B4"), ["Jan", "INV-009", "Feb", "", "", ""]);

    // The heading of a column that is selected as a whole doesn't count, nor does its total.
    w.rt.update(|s, tx| s.act("footer", tx));
    w.enter("A6", "Total");
    w.rt.click("table-2-col-0");
    w.choose("autofill-down");
    let all = ["Month", "Jan", "Feb", "Mar", "Apr", "Total"];
    assert_eq!(w.shown("A1:A6"), all);

    // Up, right and left.
    w.enter("C5", "10");
    w.enter("C4", "20");
    w.select("C2", "C5");
    w.choose("autofill-up");
    assert_eq!(w.shown("C1:C5"), ["", "40", "30", "20", "10"]);
    w.enter("B1", "Q4 2026");
    w.select("B1", "D1");
    w.choose("autofill-right");
    assert_eq!(w.shown("B1:D1"), ["Q4 2026", "Q1 2027", "Q2 2027"]);
    w.enter("D3", "Wed");
    w.rt.click("table-2-D3");
    assert!(!w.rt.state.available("autofill-left"), "C3 is taken");
    w.rt.click("table-2-C3");
    w.press(Key::Delete);
    w.select("B3", "D3");
    w.choose("autofill-left");
    assert_eq!(w.shown("B3:D3"), ["Mon", "Tue", "Wed"]);
}

#[test]
fn autofill_finds_out_how_far_to_go_by_itself() {
    let mut w = Window::open();
    w.column(&["Day", "a", "b", "c"]);
    // As far as the column beside it, like a double click on the dot.
    w.enter("B2", "Mon");
    w.rt.click("table-2-B2");
    w.choose("autofill-down");
    assert_eq!(w.shown("B1:B6"), ["", "Mon", "Tue", "Wed", "", ""]);
    assert_eq!(w.rt.state.project().range().to_string(), "B2:B4");
    // Without one beside it, until something is in the way or the table ends.
    w.enter("D4", "1");
    w.enter("D5", "3");
    w.select("D4", "D5");
    w.choose("autofill-up");
    assert_eq!(w.shown("D1:D6"), ["", "-3", "-1", "1", "3", ""]);
    w.choose("autofill-down");
    assert_eq!(w.shown("D5:D6"), ["3", "5"]);
    w.enter("A5", "Week 1");
    w.rt.click("table-2-A5");
    w.choose("autofill-right");
    assert_eq!(w.shown("A5:D5"), ["Week 1", "Week 2", "Week 3", "3"]);
    // There is nothing to go on from, or nowhere to go.
    w.rt.click("table-2-C2");
    for id in ["down", "right", "up", "left"] {
        assert!(!w.rt.state.available(&format!("autofill-{id}")), "{id}");
    }
    w.rt.click("table-2-D6");
    assert!(!w.rt.state.available("autofill-down"));
    // What is there already stays, also if the column beside it goes on.
    w.rt.click("table-2-A2");
    assert!(!w.rt.state.available("autofill-down"));
    // A locked table stays as it is.
    w.rt.click("table-2-B5");
    assert!(w.rt.state.available("autofill-down"));
    w.rt.update(|s, _| s.project_mut().tables[2].locked = true);
    assert!(!w.rt.state.available("autofill-down"));
}
