use super::*;

impl Window {
    fn count(&self) -> bool {
        self.rt.find("find-count").is_some()
    }

    fn at_cell(&self) -> (usize, String) {
        let (table, at) = self.rt.state.project().active;
        (table, at.to_string())
    }

    pub(super) fn input(&self, table: usize, col: u32, row: u32) -> &str {
        self.rt.state.project().tables[table]
            .sheet
            .input(Pos::new(col, row))
    }
}

#[test]
fn find_goes_through_every_table_in_order_and_round_again() {
    let mut w = Window::open();
    w.rt.click("table-0-D2");
    w.shortcut('f');
    // Costs is a heading in the first table and a row in the second.
    w.keys("costs\n");
    assert_eq!(w.at_cell(), (1, "A3".into()));
    assert!(w.count());
    w.keys("\n");
    assert_eq!(w.at_cell(), (0, "C1".into()));
    w.rt.click("find-prev");
    w.rt.frame(FRAME);
    assert_eq!(w.at_cell(), (1, "A3".into()));
    // It also finds what a format shows, and skips rows a filter hides.
    w.press(Key::Escape);
    w.rt.update(|s, tx| {
        s.project_mut().active = (0, Pos::new(0, 1));
        s.command("filter:0:1", tx);
    });
    w.shortcut('f');
    w.keys("$1,650.00\n");
    assert_eq!(w.at_cell(), (0, "A2".into()));
    w.press(Key::Escape);
    w.rt.update(|s, tx| s.command("filter-clear", tx));
    w.shortcut('g');
    assert_eq!(w.at_cell(), (0, "C3".into()));
}

#[test]
fn replacing_changes_typed_text_only_and_all_of_it_is_one_undo() {
    let mut w = Window::open();
    w.rt.click("table-0-A1");
    w.rt.update(|s, tx| s.act("find-replace", tx));
    w.rt.frame(FRAME);
    w.keys("sales\n");
    assert_eq!(w.at_cell(), (0, "B1".into()));
    w.rt.click("find-replacement");
    w.keys("Income");
    w.rt.click("replace-one");
    w.rt.frame(FRAME);
    assert_eq!(
        (w.input(0, 1, 0), w.at_cell()),
        ("Income", (1, "A4".into()))
    );
    w.rt.click("replace-all");
    w.rt.frame(FRAME);
    assert_eq!(
        (w.input(1, 0, 3), w.input(1, 0, 4)),
        ("Avg. Income", "Peak Income")
    );
    assert!(!w.rt.state.find.visible);
    let said = |w: &Window| w.rt.state.said.as_ref().unwrap().message.clone();
    assert_eq!(said(&w), "Replaced text in 2 cells.");
    w.rt.update(|s, tx| s.act("undo", tx));
    assert_eq!(
        (w.input(1, 0, 3), w.input(1, 0, 4)),
        ("Avg. sales", "Peak sales")
    );
    assert_eq!(w.input(0, 1, 0), "Income");

    // A formula keeps its text, and a number keeps its format.
    w.rt.update(|s, tx| s.act("find-replace", tx));
    w.rt.frame(FRAME);
    w.keys("00");
    w.rt.click("find-replacement");
    w.keys("50");
    w.rt.click("replace-all");
    w.rt.frame(FRAME);
    assert_eq!(w.input(0, 1, 1), "$4850");
    let p = w.rt.state.project();
    assert_eq!(p.results.display(0, Pos::new(1, 1)), "$4,850.00");
    assert_eq!(w.input(1, 1, 1), TOTAL);
    assert!(said(&w).contains("where a formula, format or pivot table makes the text"));

    w.rt.update(|s, tx| s.act("find-replace", tx));
    w.rt.frame(FRAME);
    w.keys("nowhere");
    w.rt.click("replace-all");
    w.rt.frame(FRAME);
    assert!(w.rt.state.find.visible && w.count());
    assert_eq!(w.input(0, 1, 1), "$4850");
}

#[test]
fn replacing_goes_on_from_a_row_that_a_filter_then_hides() {
    let mut w = Window::open();
    w.rt.update(|s, tx| {
        let p = s.project_mut();
        for (row, input) in ["Status", "Tea", "Tea", "Tea", "Milk"]
            .into_iter()
            .enumerate()
        {
            p.tables[0].sheet.enter(Pos::new(0, row as u32), input);
        }
        p.recalculate();
        p.active = (0, Pos::new(0, 1));
        s.command("filter:0:1", tx);
        s.project_mut().active = (0, Pos::new(0, 2));
        s.act("find-replace", tx);
    });
    w.rt.frame(FRAME);
    w.keys("tea\n");
    assert_eq!(w.at_cell(), (0, "A3".into()));
    w.rt.click("find-replacement");
    w.keys("Coffee");
    w.rt.click("replace-one");
    w.rt.frame(FRAME);
    assert_eq!(
        (w.input(0, 0, 2), w.at_cell()),
        ("Coffee", (0, "A4".into()))
    );
}
