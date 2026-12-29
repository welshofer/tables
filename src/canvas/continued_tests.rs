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

fn matching_columns(w: &mut Window) {
    w.rt.update(|s, _| {
        let t = &mut s.project_mut().tables[0];
        t.footer = true;
        t.sheet.restyle(Rect::new(B2, Pos::new(3, 4)), |style| {
            style.format = Format::Currency;
            style.fill = Some(Tint::Purple);
            style.bold = true;
        });
        for col in 1..4 {
            t.sheet.set_width(col, 140.0);
        }
        t.sheet.set_note(Pos::new(3, 1), Some("Keep this note."));
        t.rules = vec![
            Rule {
                area: [1, 3, 1, 4],
                test: Test::More,
                values: vec!["0".into()],
                fill: Some(Tint::Blue),
                color: None,
                bold: false,
            },
            Rule {
                area: [3, 3, 1, 4],
                test: Test::Less,
                values: vec!["0".into()],
                fill: Some(Tint::Red),
                color: None,
                bold: false,
            },
        ];
        s.project_mut().recalculate();
    });
    w.rt.frame(FRAME);
    w.run("gather");
}

#[test]
fn polish_columns_agents_and_wider_rows_inherit_the_shared_look() {
    for tool in ["write_cells", "add_rows"] {
        let mut w = Window::open();
        matching_columns(&mut w);
        let args = if tool == "write_cells" {
            json!({"table": "Revenue", "start": "E2", "rows": [[4, 5]]})
        } else {
            json!({"table": "Revenue", "rows": [["New", 1, 2, 3, 4, 5]]})
        };
        w.agent(tool, args).unwrap();
        let p = w.rt.state.project();
        let t = &p.tables[0];
        assert_eq!(t.cols, 6);
        let row = if tool == "write_cells" { 1 } else { 5 };
        assert_eq!(p.results.display(0, Pos::new(4, row)), "$4.00");
        for col in [4, 5] {
            assert_eq!(t.sheet.style(Pos::new(col, 1)), t.sheet.style(B2));
            assert_eq!(t.sheet.width(col), 140.0);
            assert_eq!(t.sheet.note(Pos::new(col, 1)), None);
        }
        assert_eq!(t.rules[0].area[1], 5);
        assert_eq!(t.rules[1].area[1], 3);
        assert_eq!(t.sheet.note(Pos::new(3, 1)), Some("Keep this note."));
        w.shortcut('z');
        let t = &w.rt.state.project().tables[0];
        assert_eq!((t.cols, t.rows), (4, 6));
        assert_eq!(t.rules[0].area, [1, 3, 1, 4]);
    }
}

#[test]
fn polish_columns_paste_keeps_notes_and_saves_new_widths() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    matching_columns(&mut w);
    w.go(0, 3, 1);
    w.rt.update(|s, tx| s.paste("9\t10\t11", tx));
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    assert_eq!(p.results.display(0, Pos::new(4, 1)), "$10.00");
    let t = &p.tables[0];
    assert_eq!(t.cols, 6);
    assert_eq!(t.sheet.note(Pos::new(3, 1)), Some("Keep this note."));
    assert_eq!(t.sheet.note(Pos::new(4, 1)), None);
    assert_eq!(t.rules[0].area, [1, 5, 1, 4]);
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    let t = &w.rt.state.project().tables[0];
    assert_eq!(t.cols, 6);
    assert_eq!(t.sheet.style(Pos::new(4, 1)), t.sheet.style(B2));
    assert_eq!(t.sheet.width(5), 140.0);
    assert_eq!(t.sheet.note(Pos::new(3, 1)), Some("Keep this note."));
    assert_eq!(t.rules[0].area, [1, 5, 1, 4]);
}

#[test]
fn polish_columns_menus_and_handles_keep_widths_rules_and_notes() {
    for menu in [false, true] {
        let mut w = Window::open();
        matching_columns(&mut w);
        w.go(0, 2, 1);
        let new = if menu {
            w.act("col-right");
            3
        } else {
            w.rt.click("table-0-add-column");
            4
        };
        w.rt.frame(FRAME);
        let t = &w.rt.state.project().tables[0];
        assert_eq!(t.cols, 5);
        assert_eq!(t.sheet.width(new), 140.0);
        assert_eq!(t.sheet.style(Pos::new(new, 1)), t.sheet.style(B2));
        assert_eq!(t.rules[0].area, [1, 4, 1, 4]);
        assert_eq!(t.rules[1].area[1], if menu { 4 } else { 3 });
        assert_eq!(t.sheet.note(Pos::new(new, 1)), None);
        assert_eq!(
            t.sheet.note(Pos::new(if menu { 4 } else { 3 }, 1)),
            Some("Keep this note.")
        );
        w.shortcut('z');
        let t = &w.rt.state.project().tables[0];
        assert_eq!(t.cols, 4);
        assert_eq!(t.sheet.note(Pos::new(3, 1)), Some("Keep this note."));
    }
}

#[test]
fn polish_columns_use_visible_neighbors_and_do_not_guess() {
    for hidden in [false, true] {
        let mut w = Window::open();
        matching_columns(&mut w);
        w.rt.update(|s, _| {
            let t = &mut s.project_mut().tables[0];
            t.sheet.restyle(Rect::cell(Pos::new(3, 1)), |style| {
                style.format = Format::Percent
            });
            t.sheet.set_width(3, 220.0);
            if hidden {
                t.hidden_cols.insert(3);
            }
        });
        w.agent(
            "write_cells",
            json!({"table": "Revenue", "start": "E2", "rows": [[7]]}),
        )
        .unwrap();
        let p = w.rt.state.project();
        let t = &p.tables[0];
        if hidden {
            assert_eq!(t.sheet.style(Pos::new(4, 1)), t.sheet.style(B2));
            assert_eq!(t.sheet.width(4), 140.0);
            assert_eq!(p.results.display(0, Pos::new(4, 1)), "$7.00");
        } else {
            assert_eq!(t.sheet.style(Pos::new(4, 1)), Style::default());
            assert_eq!(t.sheet.width(4), t.sheet.width(0));
            assert_eq!(p.results.display(0, Pos::new(4, 1)), "7");
        }
        assert_eq!(t.sheet.note(Pos::new(3, 1)), Some("Keep this note."));
        assert_eq!(t.sheet.note(Pos::new(4, 1)), None);
    }
}

fn typed_columns(format: Format) {
    let tools = if format == Format::Date {
        ["add_rows", "write_cells"]
    } else {
        ["write_cells", "add_rows"]
    };
    for tool in tools {
        let mut w = Window::open();
        let i = w.with_table("Typed", &[["Start", "End"], ["2026-03-01", "2026-03-02"]]);
        w.rt.update(|s, _| {
            s.project_mut().tables[i]
                .sheet
                .restyle(Rect::new(Pos::new(0, 1), Pos::new(1, 1)), |style| {
                    style.format = format
                });
        });
        let args = if tool == "write_cells" {
            json!({"table": "Typed", "start": "C3", "rows": [[7, true, "=1+1", "=DATE(2026,3,1)"]]})
        } else {
            json!({"table": "Typed", "rows": [["2026-04-01", "2026-04-02", 7, true, "=1+1", "=DATE(2026,3,1)"]]})
        };
        w.agent(tool, args).unwrap();
        let read = w
            .agent(
                "read_table",
                json!({"table": "Typed", "range": "C3:F3", "plain": true}),
            )
            .unwrap();
        assert_eq!(
            read["rows"],
            json!([[7, true, 2, "2026-03-01"]]),
            "{format:?}, {tool}"
        );
        assert_eq!(
            w.rt.state.project().tables[i]
                .sheet
                .style(Pos::new(2, 2))
                .format,
            Format::Auto
        );
    }
}

#[test]
fn polish_columns_typed_dates_keep_numbers_and_booleans() {
    typed_columns(Format::Date);
}

#[test]
fn polish_columns_typed_text_keeps_numbers_and_booleans() {
    typed_columns(Format::Text);
}

#[test]
fn polish_columns_leading_insertion_extends_spanning_rules_only() {
    let mut w = Window::open();
    let i = w.with_table("Months", &[["March", "April"], ["4", "5"], ["6", "7"]]);
    w.rt.update(|s, _| {
        let t = &mut s.project_mut().tables[i];
        t.sheet
            .restyle(Rect::new(Pos::new(0, 1), Pos::new(1, 2)), |style| {
                style.format = Format::Currency
            });
        t.sheet.set_note(Pos::new(0, 1), Some("March"));
        t.rules = vec![
            Rule {
                area: [0, 1, 1, 2],
                test: Test::More,
                values: vec!["0".into()],
                fill: Some(Tint::Blue),
                color: None,
                bold: false,
            },
            Rule {
                area: [0, 0, 1, 2],
                test: Test::Less,
                values: vec!["0".into()],
                fill: Some(Tint::Red),
                color: None,
                bold: false,
            },
        ];
    });
    w.go(i, 0, 1);
    w.act("col-left");
    let t = &w.rt.state.project().tables[i];
    assert_eq!(t.rules[0].area, [0, 2, 1, 2]);
    assert_eq!(t.rules[1].area, [1, 1, 1, 2]);
    assert_eq!(t.sheet.note(Pos::new(0, 1)), None);
    assert_eq!(t.sheet.note(Pos::new(1, 1)), Some("March"));
    w.enter_at(i, 0, 1, "8");
    let p = w.rt.state.project();
    let t = &p.tables[i];
    let at = Pos::new(0, 1);
    let mut style = t.sheet.style(at);
    t.highlighter(&p.results, i)(
        at,
        &p.results.value(i, at),
        &p.results.display(i, at),
        &mut style,
    );
    assert_eq!(style.fill, Some(Tint::Blue));
    w.shortcut('z');
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[i].rules[0].area, [0, 1, 1, 2]);
}
