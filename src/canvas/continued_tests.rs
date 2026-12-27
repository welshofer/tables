use super::rules::{Rule, Test};
use super::*;
use serde_json::json;

const SALES: [[&str; 4]; 5] = [
    ["Item", "Price", "Count", "Total"],
    ["Tea", "$4", "3", "=B2*C2"],
    ["Coffee", "$6", "2", "=B3*C3"],
    ["", "", "", ""],
    ["", "", "", ""],
];

impl Window {
    /// What was entered in a row.
    fn row(&self, i: usize, row: u32) -> Vec<String> {
        let t = &self.rt.state.project().tables[i];
        let cols = 0..t.cols;
        cols.map(|col| t.sheet.input(Pos::new(col, row)).into())
            .collect()
    }

    fn enter_at(&mut self, i: usize, col: u32, row: u32, text: &str) {
        self.go(i, col, row);
        self.keys(text);
        self.keys("\n");
    }

    fn shows(&self, i: usize, col: u32, row: u32) -> String {
        let p = self.rt.state.project();
        p.results.display(i, Pos::new(col, row))
    }
}

#[test]
fn a_new_row_gets_the_formulas_above_it_with_its_first_entry() {
    let mut w = Window::open();
    let i = w.with_table("Sales", &SALES);
    let mean = w.with_table("Mean", &[["Mean"], ["=AVERAGE(Sales::D2:D5)"]]);
    w.enter_at(i, 0, 3, "Milk");
    assert_eq!(w.row(i, 3), ["Milk", "", "", "=B4*C4"]);
    assert_eq!(w.row(i, 4), [""; 4], "the next one waits for its own");
    w.shortcut('z');
    assert_eq!(w.row(i, 3), [""; 4], "both are one step");
    w.shortcut('Z');
    w.enter_at(i, 1, 3, "2");
    w.enter_at(i, 2, 3, "9");
    assert_eq!([w.shows(i, 1, 3), w.shows(i, 3, 3)], ["$2.00", "$18.00"]);

    // Rows without anything in them don't count in an average, however they got there.
    assert_eq!(w.shows(mean, 0, 1), "$14.00");
    w.enter_at(i, 0, 4, "Soup");
    w.press(Key::Escape);
    assert_eq!(w.rt.state.project().tables[i].rows, 6);
    w.enter_at(i, 1, 4, "$5");
    w.enter_at(i, 2, 4, "2");
    for id in ["row-above", "row-below"] {
        w.go(i, 0, 2);
        w.act(id);
    }
    assert_eq!(w.rt.state.project().tables[i].rows, 8);
    assert_eq!(w.shows(mean, 0, 1), "$13.00");
    let dollars = |w: &Window, row| w.rt.state.project().tables[i].sheet.style(Pos::new(1, row));
    assert!([2, 3, 7].map(|row| dollars(&w, row)) == [dollars(&w, 1); 3]);
    w.enter_at(i, 2, 2, "1");
    assert_eq!(w.row(i, 2), ["", "", "1", "=B3*C3"]);
}

#[test]
fn rows_that_differ_and_totals_do_not_go_on() {
    let mut w = Window::open();
    let sales = w.with_table("Sales", &SALES);
    let sums = [
        ["What", "Sum"],
        ["Income", "$900"],
        ["Costs", "$400"],
        ["Left", "=B2-B3"],
        ["", ""],
    ];
    let one = |formula| [["Item", "About"], ["2", formula], ["", ""]];
    let sums = w.with_table("Sums", &sums);
    let all = w.with_table("All", &one("=SUM(Sales::D2:D3)"));
    let own = w.with_table("Own", &one("=LEN(A2)*A$1"));
    let part = w.with_table("Part", &one("=SUM(A1:A2)*A2"));
    let there = w.with_table("There", &one("=SUM(Sales::C2:C3)*A2"));
    for (i, row, last) in [
        (sums, 4, ""),
        (all, 2, ""),
        (own, 2, "=LEN(A3)*A$1"),
        (part, 2, ""),
        (there, 2, ""),
    ] {
        w.enter_at(i, 0, row, "Milk");
        assert_eq!(w.row(i, row), ["Milk", last]);
    }
    // Above a footer they do, and its total takes them in.
    w.go(sales, 0, 4);
    w.act("footer");
    w.enter_at(sales, 3, 4, "=SUM(D2:D4)");
    w.go(sales, 0, 3);
    w.act("row-below");
    w.enter_at(sales, 0, 3, "Milk");
    w.enter_at(sales, 0, 4, "Soup");
    assert_eq!(w.row(sales, 3), ["Milk", "", "", "=B4*C4"]);
    assert_eq!(w.row(sales, 4), ["Soup", "", "", "=B5*C5"]);
    assert_eq!(w.row(sales, 5), ["", "", "", "=SUM(D2:D5)"]);
}

#[test]
fn pasted_rows_and_those_of_an_agent_go_on_except_where_something_was_left_empty() {
    let mut w = Window::open();
    let i = w.with_table("Sales", &SALES);
    w.go(i, 0, 3);
    w.rt.update(|s, tx| s.paste("Milk\t$2\t\nSoup\t$5\t1\t\nRice\t$1\t1", tx));
    assert_eq!(w.row(i, 3), ["Milk", "$2", "", "=B4*C4"]);
    assert_eq!(w.row(i, 4), ["Soup", "$5", "1", ""]);
    assert_eq!(w.row(i, 5), ["Rice", "$1", "1", "=B6*C6"]);
    w.rt.frame(FRAME);
    w.act("undo");
    assert_eq!(w.rt.state.project().tables[i].rows, 5);
    w.go(i, 0, 3);
    w.rt.update(|s, tx| s.paste("Milk\t$2\t1\t", tx));
    w.rt.frame(FRAME);
    assert_eq!(w.row(i, 3), ["Milk", "$2", "1", ""]);
    w.act("undo");

    // A single row is enough to go on from, also for several at once.
    let one = w.with_table("One", &[SALES[0], SALES[1]]);
    w.go(one, 0, 1);
    w.act("row-below");
    w.go(one, 0, 2);
    w.rt.update(|s, tx| s.paste("Milk\t2\t3\nRice\t1\t2", tx));
    assert_eq!([w.shows(one, 3, 2), w.shows(one, 3, 3)], ["$6.00", "$2.00"]);

    let rows = json!([["Milk", 2, 3], ["Soup", 5, 1, ""], ["Rice", 1, 2, null]]);
    let said = w.agent("add_rows", json!({"table": "Sales", "rows": rows}));
    let said = said.unwrap();
    assert_eq!(said["results"], json!({"D4": "$6.00", "D6": "$2.00"}));
    assert_eq!(w.row(i, 4), ["Soup", "5", "1", ""]);
    assert_eq!(w.shows(i, 1, 5), "$1.00");
}

#[test]
fn rules_and_checkboxes_go_on_with_new_rows() {
    let mut w = Window::open();
    let i = w.with_table("Sales", &SALES);
    let rule = |area| Rule {
        area,
        test: Test::Contains,
        values: vec!["$".into()],
        fill: Some(Tint::Blue),
        color: None,
        bold: false,
    };
    w.rt.update(|s, _| {
        let t = &mut s.project_mut().tables[i];
        t.rules = vec![rule([0, 3, 1, 4]), rule([0, 3, 4, 4])];
        let boxes = Rect::new(Pos::new(2, 1), Pos::new(2, 2));
        t.sheet
            .restyle(boxes, |style| style.format = Format::Checkbox);
    });
    w.go(i, 0, 4);
    w.act("row-below");
    let areas = |w: &Window| {
        let rules = &w.rt.state.project().tables[i].rules;
        rules.iter().map(|rule| rule.area).collect::<Vec<_>>()
    };
    assert_eq!(areas(&w), [[0, 3, 1, 5], [0, 3, 4, 4]]);
    // An empty cell isn't a checkbox yet, but the first entry in its row makes it one.
    w.enter_at(i, 0, 3, "Milk");
    let box_at = Pos::new(2, 3);
    let t = &w.rt.state.project().tables[i];
    assert_eq!(t.sheet.style(box_at).format, Format::Checkbox);
    w.go(i, 2, 3);
    w.keys(" ");
    assert_eq!(w.row(i, 3), ["Milk", "", "TRUE", "=B4*C4"]);
}
