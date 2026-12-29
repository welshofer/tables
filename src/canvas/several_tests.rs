//! Several rows or columns that aren’t next to each other, chosen with Command-click.

use super::*;
use crate::engine::Splice;

impl Window {
    fn click_with(&mut self, mods: Mods, key: &str) {
        self.hold_mods(mods);
        self.rt.click(key);
        self.hold_mods(Mods::NONE);
        self.rt.frame(FRAME);
    }

    /// Clicks the heading of a column or row of the first table, and others with Command.
    fn pick_headings(&mut self, headings: &[&str]) {
        for (n, heading) in headings.iter().enumerate() {
            let mods = if n == 0 { Mods::NONE } else { Mods::CMD };
            self.click_with(mods, &format!("table-0-{heading}"));
        }
    }

    fn chosen(&self) -> String {
        self.rt.state.project().address()
    }

    fn drag_with(&mut self, mods: Mods, from: &str, to: &str) {
        let (from, to) = (self.at(from), self.at(to));
        self.hold_mods(mods);
        self.drag(from, to);
        self.hold_mods(Mods::NONE);
    }

    fn widths(&self) -> Vec<f32> {
        let t = &self.rt.state.project().tables[0];
        (0..t.cols).map(|col| t.sheet.width(col)).collect()
    }

    fn row_of(&self, row: u32) -> Vec<String> {
        let t = &self.rt.state.project().tables[0];
        let cells = (0..t.cols).map(|col| t.sheet.input(Pos::new(col, row)).to_owned());
        cells.collect()
    }

    /// Clicks a divider twice at the same place, also if it moves away.
    fn double_click(&mut self, key: &str) {
        let at = self.at(key);
        self.drag(at, at);
        self.drag(at, at);
    }
}

#[test]
fn command_click_adds_headings_and_takes_them_away_again() {
    let mut w = Window::open();
    w.pick_headings(&["col-1", "col-3"]);
    assert_eq!(w.chosen(), "B1:B6, D1:D6");
    assert_eq!(w.rt.state.project().active, (0, Pos::new(3, 0)));
    // Next to each other they are one selection like any other.
    w.click_with(Mods::CMD, "table-0-col-2");
    assert_eq!(w.chosen(), "B1:D6");
    assert!(!w.rt.state.project().several());
    w.click_with(Mods::CMD, "table-0-col-2");
    assert_eq!(w.chosen(), "B1:B6, D1:D6");
    w.click_with(Mods::CMD, "table-0-col-1");
    assert_eq!(w.chosen(), "D1:D6");
    // Something stays selected.
    w.click_with(Mods::CMD, "table-0-col-3");
    assert_eq!(w.chosen(), "D1:D6");
    // It is either columns or rows.
    w.click_with(Mods::CMD, "table-0-row-2");
    assert_eq!(w.chosen(), "A3:D3");
    w.click_with(Mods::CMD, "table-0-row-4");
    assert_eq!(w.chosen(), "A3:D3, A5:D5");
    w.rt.click("table-0-B2");
    w.click_with(Mods::CMD, "table-0-col-3");
    assert_eq!(w.chosen(), "D1:D6");
    // From all, it leaves the others.
    w.rt.click("table-0-corner");
    w.click_with(Mods::CMD, "table-0-col-1");
    assert_eq!(w.chosen(), "A1:A6, C1:D6");
    w.rt.click("table-0-col-0");
    assert_eq!(w.chosen(), "A1:A6");
}

#[test]
fn command_drag_chooses_a_range_and_shift_moves_only_the_last_end() {
    let mut w = Window::open();
    w.rt.click("table-0-row-0");
    w.drag_with(Mods::CMD, "table-0-row-2", "table-0-row-3");
    assert_eq!(w.chosen(), "A1:D1, A3:D4");
    w.click_with(Mods::SHIFT, "table-0-row-5");
    assert_eq!(w.chosen(), "A1:D1, A3:D6");
    w.click_with(Mods::SHIFT, "table-0-row-1");
    assert_eq!(w.chosen(), "A1:D3");
    w.pick_headings(&["row-0", "row-2", "row-4"]);
    w.drag_with(Mods::CMD, "table-0-row-2", "table-0-row-3");
    assert_eq!(w.chosen(), "A1:D1, A5:D5", "a drag from a selected one");
    let (from, to) = (w.at("table-0-row-2"), w.at("table-0-row-3"));
    w.hold_mods(Mods::CMD);
    w.rt.pointer_down(from.0, from.1);
    w.rt.pointer_move(to.0, to.1);
    w.rt.frame(FRAME);
    assert_eq!(w.chosen(), "A1:D1, A3:D5");
    w.press(Key::Escape);
    w.rt.pointer_up(to.0, to.1);
    w.hold_mods(Mods::NONE);
    assert_eq!(w.chosen(), "A1:D1, A5:D5", "Escape takes it back");
    w.press(Key::Down);
    assert_eq!(w.chosen(), "A6");
}

#[test]
fn what_is_done_to_several_reaches_each_and_undo_selects_them_again() {
    let mut w = Window::open();
    w.pick_headings(&["col-1", "col-3"]);
    w.shortcut('i');
    let italic = |w: &Window| {
        let t = &w.rt.state.project().tables[0];
        [0, 1, 2, 3].map(|col| t.sheet.style(Pos::new(col, 2)).italic)
    };
    assert_eq!(italic(&w), [false, true, false, true]);
    w.rt.click("table-1-B2");
    w.shortcut('z');
    assert_eq!(italic(&w), [false; 4]);
    assert_eq!(w.chosen(), "B1:B6, D1:D6");

    w.act("border:outline");
    let t = &w.rt.state.project().tables[0];
    let sides = |col| {
        let borders = t.sheet.style(Pos::new(col, 2)).borders;
        [borders[1].is_some(), borders[3].is_some()]
    };
    assert_eq!([1, 2, 3].map(sides), [[true; 2], [false; 2], [true; 2]]);
    w.shortcut('z');

    w.press(Key::Backspace);
    assert_eq!(w.row_of(1), ["Online", "", "$1900", ""]);
    w.shortcut('z');

    w.act("hide-cols");
    let t = &w.rt.state.project().tables[0];
    assert_eq!(t.visible_cols().collect::<Vec<_>>(), [0, 2]);
    assert_eq!(w.rt.state.project().active, (0, Pos::new(2, 0)));
    w.shortcut('z');

    w.rt.update(|s, _| s.project_mut().tables[0].rules.clear());
    w.act("highlight");
    w.rt.update(|s, tx| s.add_choices(tx));
    let t = &w.rt.state.project().tables[0];
    let menus = [0, 1, 2, 3].map(|col| {
        let style = t.sheet.style(Pos::new(col, 1));
        matches!(style.format, Format::Menu(_))
    });
    assert_eq!(menus, [false, true, false, true]);
}

#[test]
fn several_add_up_together_and_get_a_total_each() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0]
            .sheet
            .clear(Rect::new(Pos::new(0, 5), Pos::new(3, 5)));
        p.recalculate();
    });
    w.pick_headings(&["col-1", "col-2"]);
    let both = w.rt.state.project().summary();
    w.pick_headings(&["col-1", "col-3"]);
    let p = w.rt.state.project();
    let sum = p.summary();
    assert_eq!((sum.sum, sum.numbers), (12000.0 + 6800.0, 8));
    assert_eq!((sum.min, sum.max), (1050.0, 4800.0));
    assert_eq!(both.sum, 12000.0 + 5200.0);
    w.act("total-sum");
    assert_eq!(
        w.row_of(5),
        ["", "=SUM(B2:B5)", "", "=SUM(D2:D5)"],
        "{:?}",
        w.rt.state.notice
    );
    w.pick_headings(&["row-1", "row-3"]);
    w.act("total-sum");
    let why = w.rt.state.notice.unwrap_or_default();
    assert!(why.contains("next to each other"), "{why}");
}

#[test]
fn several_are_added_and_deleted_in_one_step() {
    let mut w = Window::open();
    w.pick_headings(&["row-1", "row-2", "row-4"]);
    let title = |w: &Window, id| w.rt.state.menu_title(id).unwrap();
    assert_eq!(title(&w, "delete-rows"), "Delete 3 Rows");
    assert_eq!(title(&w, "row-above"), "Add 3 Rows Above");
    w.menu("table-0-row-4", "delete-rows");
    let names = |w: &Window| {
        let t = &w.rt.state.project().tables[0];
        let name = |row| t.sheet.input(Pos::new(0, row)).to_owned();
        (0..t.rows).map(name).collect::<Vec<_>>()
    };
    assert_eq!(names(&w), ["Channel", "Wholesale", "Total"]);
    assert_eq!(w.row_of(2)[1], "=SUM(B2:B2)");
    w.shortcut('z');
    assert_eq!(names(&w).len(), 6);
    assert_eq!(w.chosen(), "A2:D3, A5:D5");

    w.act("row-below");
    let expected = [
        "Channel",
        "Online",
        "Retail",
        "",
        "",
        "Wholesale",
        "Events",
        "",
        "Total",
    ];
    assert_eq!(names(&w), expected);
    assert_eq!(w.chosen(), "A2:D3, A7:D7");
    w.shortcut('z');

    w.pick_headings(&["col-1", "col-3"]);
    w.act("col-left");
    assert_eq!(w.row_of(1), ["Online", "", "$4800", "$1900", "", "=C2-D2"]);
    assert_eq!(w.chosen(), "B1:B6, E1:E6");
    w.shortcut('z');
    assert_eq!(w.row_of(1), ["Online", "$4800", "$1900", "=B2-C2"]);
    // All of them can’t go.
    w.rt.click("table-0-corner");
    assert!(!w.rt.state.available("delete-cols"));
}

#[test]
fn a_refused_part_leaves_all_of_them_as_they_were() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[0];
        t.sheet.clear(Rect::new(Pos::new(0, 0), Pos::new(1, 1)));
        t.merge(Rect::new(Pos::new(0, 1), Pos::new(0, 2)));
        t.sheet.header = true;
        p.recalculate();
    });
    w.pick_headings(&["row-0", "row-3"]);
    let before = w.rt.state.project().tables[0].clone();
    w.act("delete-rows");
    assert!(w.rt.state.notice.is_some());
    let p = w.rt.state.project();
    assert!(p.tables[0].same(&before));
    assert_eq!(w.chosen(), "A1:D1, A4:D4");
}

#[test]
fn several_are_copied_side_by_side_and_pasted_into_each() {
    let mut w = Window::open();
    w.pick_headings(&["col-0", "col-2"]);
    w.shortcut('c');
    let copied = w.rt.state.copied_ranges(0);
    assert_eq!(copied, w.rt.state.project().ranges());
    assert!(w.rt.find("table-0-copied-0-0-1").is_some());
    w.rt.click("add-table");
    w.rt.click("table-2-B2");
    w.shortcut('v');
    let p = w.rt.state.project();
    let shown = |col, row| p.results.display(2, Pos::new(col, row));
    assert_eq!([shown(1, 1), shown(2, 1)], ["Channel", "Costs"]);
    assert_eq!([shown(1, 2), shown(2, 2)], ["Online", "$1,900.00"]);
    assert_eq!(w.chosen(), "B2:C7");

    // One column, and one cell, go into each selected column.
    w.rt.click("table-0-col-2");
    w.shortcut('c');
    w.pick_headings(&["col-1", "col-3"]);
    w.shortcut('v');
    assert_eq!(w.row_of(1), ["Online", "$1900", "$1900", "$1900"]);
    assert_eq!(w.chosen(), "B1:B6, D1:D6");
    w.shortcut('z');
    assert_eq!(w.row_of(1), ["Online", "$4800", "$1900", "=B2-C2"]);
    w.rt.click("table-0-A2");
    w.shortcut('c');
    w.pick_headings(&["row-3", "row-5"]);
    w.shortcut('v');
    assert_eq!(w.row_of(3), ["Online"; 4]);
    assert_eq!(w.row_of(5), ["Online"; 4]);
    assert_eq!(w.row_of(4)[0], "Events");
    w.shortcut('z');

    // Two columns don’t fit into one.
    w.rt.click("table-0-col-1");
    w.click_with(Mods::SHIFT, "table-0-col-2");
    w.shortcut('c');
    w.pick_headings(&["col-0", "col-3"]);
    w.shortcut('v');
    assert_eq!(w.row_of(1), ["Online", "$4800", "$1900", "=B2-C2"]);
    let why = w.rt.state.notice.unwrap_or_default();
    assert!(why.starts_with("Select one place"), "{why}");
}

#[test]
fn a_new_table_takes_only_the_selected_columns() {
    let mut w = Window::open();
    w.pick_headings(&["col-0", "col-3"]);
    w.act("table-from-selection");
    let p = w.rt.state.project();
    let t = p.tables.last().unwrap();
    assert_eq!((t.cols, t.rows), (2, 6));
    let i = p.tables.len() - 1;
    let shown = |col| p.results.display(i, Pos::new(col, 1));
    assert_eq!([shown(0), shown(1)], ["Online", "$2,900.00"]);
    // What isn’t there is still read where it is, and what is there, there.
    assert_eq!(t.sheet.input(Pos::new(1, 1)), "=Revenue::B2-Revenue::C2");
    assert_eq!(t.sheet.input(Pos::new(1, 5)), "=Revenue::B6-Revenue::C6");
    w.pick_headings(&["col-1", "col-3"]);
    w.act("table-from-selection");
    let t = w.rt.state.project().tables.last().unwrap();
    assert_eq!(t.sheet.input(Pos::new(0, 5)), "=SUM(A2:A5)");
    assert_eq!(t.sheet.input(Pos::new(1, 1)), "=A2-Revenue::C2");
}

#[test]
fn copied_formulas_read_the_same_cells_side_by_side_or_become_their_values() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[0];
        t.sheet.enter(Pos::new(3, 1), "=C2*2");
        t.sheet.enter(Pos::new(3, 2), "=C$3*2");
        t.sheet.enter(Pos::new(3, 3), "=SUM(C2:C4)");
        t.sheet.enter(Pos::new(3, 4), "=B5-C5");
        p.recalculate();
    });
    w.pick_headings(&["col-0", "col-2", "col-3"]);
    w.shortcut('c');
    w.rt.click("add-table");
    w.rt.click("table-2-C1");
    w.shortcut('v');
    let p = w.rt.state.project();
    let input = |row| p.tables[2].sheet.input(Pos::new(4, row)).to_owned();
    assert_eq!([input(1), input(3)], ["=D2*2", "=SUM(D2:D4)"]);
    // These read something that didn’t come along, or always the same place.
    assert_eq!([input(2), input(4)], ["3300", "1050"]);
    let shown = |row| p.results.display(2, Pos::new(4, row));
    assert_eq!(
        [1, 2, 3, 4].map(shown),
        ["$3,800.00", "$3,300.00", "$4,650.00", "$1,050.00"]
    );
    // Cut cells keep their formulas until they are somewhere else.
    w.pick_headings(&["col-0", "col-3"]);
    w.shortcut('x');
    assert_eq!(w.row_of(4)[3], "=B5-C5");
    w.pick_headings(&["row-0", "row-3"]);
    w.shortcut('v');
    assert!(
        w.rt.state
            .notice
            .is_some_and(|why| why.contains("one place"))
    );
}

#[test]
fn dividers_resize_all_selected_columns_or_only_their_own() {
    let mut w = Window::open();
    let set = |w: &mut Window| {
        w.rt.update(|s, _| {
            let p = s.project_mut();
            for col in 0..4 {
                p.tables[0].sheet.set_width(col, 180.0);
            }
            // The other table would cover a part of a wider one.
            p.tables[1].position.set([0.0, 500.0]);
        });
        w.rt.frame(FRAME);
    };
    set(&mut w);
    w.pick_headings(&["col-1", "col-3"]);
    w.double_click("table-0-resize-col-3");
    let fitted = w.widths();
    assert_eq!([fitted[0], fitted[2]], [180.0; 2]);
    assert!(fitted[1] < 120.0 && fitted[3] < 120.0, "{fitted:?}");
    let p = w.rt.state.project();
    let needs = |col| crate::engine::sheet::column_width(p.fitted_width(0, col));
    assert_eq!([fitted[1], fitted[3]], [needs(1), needs(3)]);
    assert_eq!(w.chosen(), "B1:B6, D1:D6");
    w.shortcut('z');
    assert_eq!(w.widths(), [180.0; 4], "one step to undo");

    // A divider of another column is about that one.
    w.double_click("table-0-resize-col-0");
    let widths = w.widths();
    assert!(widths[0] < 180.0);
    assert_eq!(widths[1..], [180.0; 3]);

    // Pulled, all get the same width once it is let go.
    set(&mut w);
    let (x, y) = w.at("table-0-resize-col-1");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x + 40.0, y);
    w.rt.frame(FRAME);
    assert_eq!(w.widths(), [180.0, 220.0, 180.0, 180.0]);
    w.rt.pointer_up(x + 40.0, y);
    w.rt.frame(FRAME);
    assert_eq!(w.widths(), [180.0, 220.0, 180.0, 220.0]);
    let (x, y) = w.at("table-0-resize-col-1");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x + 40.0, y);
    w.press(Key::Escape);
    w.rt.pointer_up(x + 40.0, y);
    assert_eq!(w.widths(), [180.0, 220.0, 180.0, 220.0]);

    // Cells that are selected aren’t columns.
    set(&mut w);
    w.drag(w.at("table-0-B2"), w.at("table-0-D3"));
    w.double_click("table-0-resize-col-1");
    assert_eq!([w.widths()[2], w.widths()[3]], [180.0; 2]);
}

#[test]
fn dividers_resize_all_selected_rows() {
    let mut w = Window::open();
    let heights = |w: &Window| w.rt.state.project().tables[0].heights.clone();
    w.pick_headings(&["row-1", "row-2", "row-4"]);
    let (x, y) = w.at("table-0-resize-row-1");
    w.drag((x, y), (x, y + 26.0));
    assert_eq!(heights(&w), [(1, 60.0), (2, 60.0), (4, 60.0)].into());
    w.double_click("table-0-resize-row-4");
    assert!(heights(&w).is_empty());
    w.shortcut('z');
    assert_eq!(heights(&w).len(), 3);
    w.double_click("table-0-resize-row-3");
    assert_eq!(heights(&w).len(), 3);
}

#[test]
fn only_neighbors_move_and_the_reason_is_said() {
    let mut w = Window::open();
    w.pick_headings(&["col-1", "col-3"]);
    w.drag_with(Mods::NONE, "table-0-col-1", "table-0-col-2");
    let why = w.rt.state.notice.unwrap_or_default();
    assert!(why.contains("next to each other"), "{why}");
    assert_eq!(w.chosen(), "B1:B6, D1:D6");
    assert_eq!(w.row_of(1), ["Online", "$4800", "$1900", "=B2-C2"]);
    // A click without a drag selects that one.
    w.rt.click("table-0-col-1");
    assert_eq!(w.chosen(), "B1:B6");
    // Chosen one by one, they still move together.
    w.click_with(Mods::CMD, "table-0-col-2");
    let to = w.at("table-0-col-3");
    let from = w.at("table-0-col-1");
    w.drag(from, (to.0 + 40.0, to.1));
    assert_eq!(w.row_of(0), ["Channel", "Profit", "Sales", "Costs"]);
    assert_eq!(w.chosen(), "C1:D6");
}

#[test]
fn sorting_by_one_of_several_columns_takes_whole_rows_along() {
    let mut w = Window::open();
    w.pick_headings(&["col-0", "col-2"]);
    w.menu("table-0-col-2", "sort-up");
    let names = |w: &Window| {
        let t = &w.rt.state.project().tables[0];
        [1, 2, 3, 4].map(|row| t.sheet.input(Pos::new(0, row)).to_owned())
    };
    assert_eq!(names(&w), ["Events", "Wholesale", "Retail", "Online"]);
    assert_eq!(w.row_of(1), ["Events", "$1600", "$550", "=B2-C2"]);
}

#[test]
fn others_are_forgotten_once_the_table_has_another_size() {
    let mut w = Window::open();
    w.pick_headings(&["col-1", "col-3"]);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        // As when someone else adds one between them.
        p.active.0 = 0;
        p.splice(Splice {
            cols: true,
            at: 2,
            count: 1,
        });
        p.tables[0].cols += 1;
        p.recalculate();
    });
    assert_eq!(w.chosen(), "D1:D6");
    assert!(!w.rt.state.project().several());
}

#[test]
fn voiceover_adds_headings_and_hears_which_are_selected() {
    let mut w = Window::open();
    w.rt.click("table-0-col-0");
    w.rt.update(|s, tx| s.choose_heading(0, commands::Target::Column(2), tx));
    w.rt.update(|s, tx| s.choose_heading(0, commands::Target::Column(3), tx));
    let p = w.rt.state.project();
    assert_eq!(p.parts_name().as_deref(), Some("Columns A, C to D"));
    w.rt.update(|s, tx| s.choose_heading(0, commands::Target::Column(0), tx));
    assert_eq!(w.chosen(), "C1:D6");
}

#[test]
fn a_chart_of_separate_columns_leaves_out_the_ones_between_them() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.pick_headings(&["col-0", "col-3"]);
    w.act("add-chart-bar");
    let look = |w: &Window| {
        let p = w.rt.state.project();
        let c = &p.charts[0];
        (
            c.address(c.table, c.range),
            charts::numeric_series(p, c),
            charts::categories(p, 0)[..2].to_vec(),
        )
    };
    let names = ["Online", "Retail"].map(String::from).to_vec();
    assert_eq!(
        look(&w),
        ("A1:A6, D1:D6".into(), vec![3], names.clone()),
        "{:?}",
        w.rt.state.notice
    );
    assert!(w.rt.state.project().charts[0].kind == charts::ChartKind::Bar);
    // They stay left out while others move, come and go.
    w.rt.click("table-0-col-3");
    w.act("move-cols-left");
    assert_eq!(look(&w).0, "A1:A6, C1:C6");
    w.shortcut('z');
    w.rt.click("table-0-col-1");
    w.act("col-left");
    let p = w.rt.state.project();
    assert_eq!(p.charts[0].left_out, [2, 3].into());
    w.shortcut('z');
    w.rt.frame(1.0);
    w.wait_save();
    drop(w);
    let mut w = file.open();
    assert_eq!(look(&w).1, [3]);
    // Other data takes all of its columns.
    w.rt.click("chart-0");
    w.rt.update(|s, tx| {
        s.edit_chart(tx);
        s.chart_data = Some((0, Rect::new(Pos::new(0, 0), Pos::new(2, 5))));
        s.apply_chart(tx);
    });
    assert_eq!(look(&w), ("A1:C6".into(), vec![1, 2], names));

    // Rows can’t be apart, and a refused chart changes none that is there.
    w.pick_headings(&["row-0", "row-2"]);
    w.act("add-chart-pie");
    let p = w.rt.state.project();
    assert_eq!(p.charts.len(), 1);
    assert!(p.charts[0].kind == charts::ChartKind::Bar);
    assert!(w.rt.state.notice.is_some());
}
