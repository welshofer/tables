use super::rules::{Rule, Test};
use super::*;

impl Window {
    fn rules(&self) -> &[Rule] {
        &self.rt.state.project().tables[0].rules
    }

    /// The fill a cell of the first table gets.
    fn fill(&self, at: Pos) -> Option<Tint> {
        let p = self.rt.state.project();
        let mut style = p.tables[0].sheet.style(at);
        let (value, shown) = (p.results.value(0, at), p.results.display(0, at));
        p.tables[0].highlight(at, &value, &shown, &mut style);
        style.fill
    }
}

#[test]
fn a_rule_made_in_the_inspector_colors_cells_and_follows_its_rows() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.drag(w.at("table-0-B2"), w.at("table-0-B5"));
    w.rt.update(|s, tx| s.act("highlight", tx));
    w.rt.frame(FRAME);
    w.keys("lots\n");
    assert!(w.rt.state.notice.is_some() && w.rules().is_empty());
    w.shortcut('a');
    w.keys("$3,000\n");
    assert_eq!(w.rules().len(), 1);
    let sales = |row| Pos::new(1, row);
    assert_eq!(w.fill(sales(1)), Some(Tint::Red));
    assert_eq!(w.fill(sales(3)), None);
    // It looks at the value, whatever is typed later, and only at its own cells.
    w.rt.click("table-0-B4");
    w.keys("9000\n");
    assert_eq!(
        (w.fill(sales(3)), w.fill(sales(5))),
        (Some(Tint::Red), None)
    );

    w.rt.update(|s, tx| {
        let p = s.project_mut();
        (p.active, p.far) = ((0, Pos::new(0, 1)), None);
        s.command("row-above", tx);
    });
    assert_eq!(
        (w.fill(sales(1)), w.fill(sales(2))),
        (None, Some(Tint::Red))
    );
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    assert_eq!(w.fill(sales(2)), Some(Tint::Red));
    w.rt.update(|s, tx| {
        let p = s.project_mut();
        (p.active, p.far) = ((0, Pos::new(0, 2)), Some(Pos::new(0, 5)));
        s.command("delete-rows", tx);
    });
    assert!(w.rules().is_empty());
    w.rt.frame(FRAME);
    w.rt.update(|s, tx| s.act("undo", tx));
    assert_eq!(w.rules().len(), 1);
}

#[test]
fn the_first_rule_that_fits_wins_and_a_click_takes_one_away() {
    let mut w = Window::open();
    let rule = |test, value: &str, fill| Rule {
        area: [0, 3, 1, 5],
        test,
        values: vec![value.into()],
        fill: Some(fill),
        color: None,
        bold: true,
    };
    w.rt.update(|s, _| {
        s.project_mut().tables[0].rules = vec![
            rule(Test::Starts, "ret", Tint::Green),
            rule(Test::Contains, "e", Tint::Blue),
        ];
        (s.inspector, s.organizing) = (true, true);
    });
    w.rt.frame(FRAME);
    let channel = |row| Pos::new(0, row);
    assert_eq!(w.fill(channel(1)), Some(Tint::Blue));
    assert_eq!(w.fill(channel(2)), Some(Tint::Green));
    // Outside the rules' cells the inspector doesn't list them.
    w.rt.click("table-0-A1");
    assert!(w.rt.find("rule-0").is_none());
    w.rt.click("table-0-A3");
    let list = w.rt.find("rule-0").is_some() && w.rt.find("rule-1").is_some();
    assert!(list);
    // The field that gets the focus is brought into view, and the list with it.
    w.rt.update(|s, tx| s.act("highlight", tx));
    w.rt.frame(1.0);
    w.rt.click("rule-remove-0");
    assert_eq!(w.fill(channel(2)), Some(Tint::Blue));
}
