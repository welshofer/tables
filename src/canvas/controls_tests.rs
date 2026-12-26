use super::*;
use crate::engine::Format;
use crate::engine::pattern::Pattern;

impl Window {
    fn holds(&self, range: &str) -> Vec<String> {
        let range = names::references(&format!("={range}"))[0].reference.rect();
        let t = &self.rt.state.project().tables[2];
        range
            .iter()
            .map(|at| t.sheet.input(at).to_owned())
            .collect()
    }

    fn act_on(&mut self, from: &str, to: &str, id: &str) {
        let [from, to] = [from, to].map(|at| self.at(&format!("table-2-{at}")));
        self.drag(from, to);
        self.rt.update(|s, tx| s.act(id, tx));
        self.rt.frame(FRAME);
    }
}

#[test]
fn a_checkbox_is_clicked_or_worked_with_space() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.act_on("A1", "A3", "checkbox");
    assert_eq!(w.holds("A1:A3"), ["FALSE"; 3]);
    w.rt.click("table-2-A2-control");
    assert_eq!(w.holds("A1:A3"), ["FALSE", "TRUE", "FALSE"]);
    assert_eq!(w.rt.state.project().active, (2, Pos::new(0, 1)));
    // Space sets all selected ones like the first.
    w.rt.update(|s, _| {
        let p = s.project_mut();
        (p.active.1, p.far) = (Pos::new(0, 0), Some(Pos::new(0, 2)));
    });
    w.keys(" ");
    assert_eq!(w.holds("A1:A3"), ["TRUE"; 3]);
    w.rt.update(|s, tx| s.act("undo", tx));
    assert_eq!(w.holds("A1:A3"), ["FALSE", "TRUE", "FALSE"]);
    // They count like any true value, and a calculated one can't be clicked.
    w.rt.click("table-2-A3");
    w.keys("=COUNTIF(A1:A2,TRUE)=1\n");
    w.rt.click("table-2-A3-control");
    assert_eq!(w.holds("A3:A3"), ["=COUNTIF(A1:A2,TRUE)=1"]);
    assert!(w.rt.state.notice.is_some());
    // Typing still works where there is no control.
    w.rt.click("table-2-B1");
    w.keys(" x\n");
    assert_eq!(w.holds("B1:B1"), [" x"]);
}

#[test]
fn a_drag_from_a_control_selects_cells_and_changes_nothing() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.act_on("A1", "A3", "checkbox");
    w.act_on("B2", "B2", "rating");
    for (from, to, range) in [("A1", "A3", "A1:A3"), ("B2", "C3", "B2:C3")] {
        w.rt.click("table-2-D1");
        let control = match from {
            "A1" => "table-2-A1-control",
            _ => "table-2-B2-control-1",
        };
        let (start, end) = (w.at(control), w.at(&format!("table-2-{to}")));
        w.drag(start, end);
        assert_eq!(w.rt.state.project().range().to_string(), range);
    }
    assert_eq!(w.holds("A1:A3"), ["FALSE"; 3]);
    assert_eq!(w.holds("B2:B2"), [""]);
}

#[test]
fn a_choice_that_reads_as_a_date_or_number_stays_the_text_it_was() {
    let mut w = Window::open();
    w.rt.click("add-table");
    for (at, input) in [("A2", "2026-12-26"), ("A3", "50%"), ("A4", "5")] {
        w.rt.click(&format!("table-2-{at}"));
        w.keys(&format!("{input}\n"));
    }
    w.act_on("A2", "A5", "choices");
    let menu = Format::Menu(Pattern::new("Dec 26, 2026\n50%\n5"));
    let style = |w: &Window, row| {
        let t = &w.rt.state.project().tables[2];
        t.sheet.style(Pos::new(0, row)).format
    };
    let shown = |w: &Window, row| w.rt.state.project().results.display(2, Pos::new(0, row));
    assert_eq!((style(&w, 1), shown(&w, 1)), (menu, "Dec 26, 2026".into()));
    w.rt.click("table-2-A5-control");
    w.pick("Dec 26, 2026");
    assert_eq!((style(&w, 4), shown(&w, 4)), (menu, "Dec 26, 2026".into()));
    w.rt.click("table-2-A5");
    w.keys("1/2/2026\n");
    assert_eq!((style(&w, 4), shown(&w, 4)), (menu, "Jan 2, 2026".into()));
    assert_eq!(w.holds("A4:A4"), ["5"]);
}

#[test]
fn making_a_menu_keeps_every_value_and_leaves_hidden_rows_alone() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.rt.update(|s, tx| {
        let p = s.project_mut();
        let t = &mut p.tables[2];
        for (row, input) in [(1, "1.23456"), (2, "007"), (3, "$9"), (4, "x")] {
            t.sheet
                .restyle(Rect::cell(Pos::new(0, row)), |style| match row {
                    1 => style.decimals = Some(2),
                    2 => style.format = Format::Text,
                    _ => {}
                });
            t.sheet.enter(Pos::new(0, row), input);
            if row != 3 {
                t.sheet.enter(Pos::new(1, row), "shown");
            }
        }
        p.recalculate();
        (p.active, p.far) = ((2, Pos::new(1, 1)), None);
        s.command("filter:1:filled", tx);
        let p = s.project_mut();
        assert!(!p.tables[2].row_visible(3));
        (p.active, p.far) = ((2, Pos::new(0, 1)), Some(Pos::new(0, 4)));
        s.act("choices", tx);
    });
    assert_eq!(w.holds("A2:A5"), ["1.23456", "'007", "$9", "x"]);
    // Text that looks like a formula isn't one afterwards either.
    w.rt.update(|s, tx| {
        let p = s.project_mut();
        let (at, sheet) = (Pos::new(2, 1), &mut p.tables[2].sheet);
        sheet.restyle(Rect::cell(at), |style| style.format = Format::Text);
        sheet.enter(at, "=1+1");
        p.recalculate();
        (p.active, p.far) = ((2, at), None);
        s.act("choices", tx);
        assert_eq!(s.project().results.display(2, at), "=1+1");
    });
    let t = &w.rt.state.project().tables[2];
    let format = |row| t.sheet.style(Pos::new(0, row)).format;
    assert_eq!(format(1), Format::Menu(Pattern::new("1.23\n007\nx")));
    assert_eq!(format(3), Format::Currency);
}

#[test]
fn stars_set_a_number_and_the_last_one_clears_it() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.act_on("B2", "B2", "rating");
    w.rt.click("table-2-B2-control-4");
    assert_eq!(w.holds("B2:B2"), ["4"]);
    w.rt.click("table-2-B2-control-2");
    w.rt.frame(FRAME);
    w.rt.click("table-2-B2-control-2");
    assert_eq!(w.holds("B2:B2"), ["0"]);
    // Text shows as text.
    w.rt.click("table-2-B2");
    w.keys("none\n");
    assert!(w.rt.find("table-2-B2-control-1").is_none());
}

#[test]
fn a_menu_offers_what_its_cells_held_and_more_can_be_added() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("add-table");
    for (at, input) in [("A2", "Open"), ("A3", "Done"), ("A4", "Open")] {
        w.rt.click(&format!("table-2-{at}"));
        w.keys(&format!("{input}\n"));
        w.rt.click("table-2-D1");
    }
    w.act_on("A2", "A5", "choices");
    let format = |w: &Window, row| {
        let t = &w.rt.state.project().tables[2];
        t.sheet.style(Pos::new(0, row)).format
    };
    assert_eq!(format(&w, 4), Format::Menu(Pattern::new("Open\nDone")));
    w.rt.click("table-2-A5-control");
    w.pick("Done");
    assert_eq!(w.holds("A2:A5"), ["Open", "Done", "Open", "Done"]);

    w.rt.update(|s, tx| s.act("inspector", tx));
    w.rt.frame(FRAME);
    w.rt.click("choice-new");
    w.keys("Waiting\nDone\n");
    assert_eq!(
        format(&w, 4),
        Format::Menu(Pattern::new("Open\nDone\nWaiting"))
    );
    w.rt.click("choice-remove-0");
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    assert_eq!(format(&w, 4), Format::Menu(Pattern::new("Done\nWaiting")));
    assert_eq!(w.holds("A2:A5"), ["Open", "Done", "Open", "Done"]);
}
