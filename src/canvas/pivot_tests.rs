use super::*;
use serde_json::{Value as Json, json};

const ORDERS: [[&str; 4]; 8] = [
    ["Date", "Category", "Shop", "Amount"],
    ["3/1/2026", "Food", "Market", "$12.50"],
    ["3/1/2026", "Travel", "Rail", "$80"],
    ["3/2/2026", "food", "Bakery", "$4"],
    ["3/2/2026", "", "Market", "$1"],
    ["", "", "", ""],
    ["3/4/2026", "Travel", "Taxi", "$20"],
    ["Total", "", "", "=SUM(D2:D7)"],
];

impl Window {
    /// Adds a table in a free place and says which one it is.
    fn with_table<const N: usize>(&mut self, name: &str, rows: &[[&str; N]]) -> usize {
        self.rt.update(|s, _| {
            let viewport = s.world_viewport();
            let p = s.project_mut();
            let mut sheet = Sheet::default();
            for (r, row) in rows.iter().enumerate() {
                for (c, input) in row.iter().enumerate() {
                    sheet.enter(Pos::new(c as u32, r as u32), input);
                }
            }
            let mut table = Table::new(name, sheet);
            (table.cols, table.rows) = (N as u32, rows.len() as u32);
            table.position.set(p.place_object(table.size(), viewport));
            p.put_tables(vec![table]).unwrap();
            p.recalculate();
            p.selected.clear();
        });
        self.rt.frame(FRAME);
        self.rt.state.project().tables.len() - 1
    }

    /// The rows of a summary, each with its cells in one line.
    fn summary(&mut self, args: Json) -> Vec<String> {
        let all = self.agent("summarize_table", args).unwrap();
        let text = |cell: &Json| cell.as_str().map_or(cell.to_string(), str::to_owned);
        let rows = all["rows"].as_array().unwrap().iter();
        let row = |row: &Json| row.as_array().unwrap().iter().map(text).collect::<Vec<_>>();
        rows.map(|cells| row(cells).join(" | ")).collect()
    }
}

#[test]
fn rows_are_summed_up_for_each_group() {
    let mut w = Window::open();
    w.with_table("Orders", &ORDERS);
    let sum = json!([{"column": "Amount", "how": "sum"}]);
    // Food and food are the same. The total at the end isn't an order.
    let by = [
        "Category | Amount (Sum)",
        "Food | $16.50",
        "Travel | $100.00",
        "(blank) | $1.00",
        "Grand Total | $117.50",
    ];
    let args = json!({"table": "Orders", "rows": ["Category"], "values": sum});
    assert_eq!(w.summary(args), by);
    let across = [
        "Category | Mar 1, 2026 | Mar 2, 2026 | Mar 4, 2026 | Grand Total",
        "Food | $12.50 | $4.00 |  | $16.50",
        "Travel | $80.00 |  | $20.00 | $100.00",
        "(blank) |  | $1.00 |  | $1.00",
        "Grand Total | $92.50 | $5.00 | $20.00 | $117.50",
    ];
    let args = json!({"table": "Orders", "rows": ["b"], "columns": ["Date"], "values": sum});
    assert_eq!(w.summary(args), across);
    let dates = json!({"table": "Orders", "rows": ["Date"], "values": sum, "plain": true});
    assert_eq!(w.summary(dates)[2], "2026-03-02 | 5");
}

#[test]
fn groups_can_be_within_each_other_and_summed_up_in_every_way() {
    let mut w = Window::open();
    w.with_table("Orders", &ORDERS);
    let all = ["sum", "count", "average", "min", "max"];
    let all = all.map(|how| json!({"column": "Amount", "how": how}));
    let args = json!({"table": "Orders", "rows": ["Category", "Shop"], "values": all});
    let rows = w.summary(args);
    assert!(rows[0].ends_with("Amount (Average) | Amount (Minimum) | Amount (Maximum)"));
    // A group is only named once, and the way it was first written.
    for (row, start) in [
        (1, "Food | Bakery | $4.00"),
        (2, " | Market | $12.50"),
        (3, "Travel | Rail | $80.00"),
        (4, " | Taxi | $20.00"),
        (6, "Grand Total |  | $117.50 | 5 | $23.50 | $1.00 | $80.00"),
    ] {
        assert!(rows[row].starts_with(start), "{}", rows[row]);
    }
    // Several values across, and only groups.
    let two = json!([{"column": "D", "how": "sum"}, {"column": "Shop", "how": "count"}]);
    let args = json!({"table": "Orders", "columns": ["Category"], "values": two});
    let rows = w.summary(args);
    assert!(rows[0].starts_with(" | Food · Amount (Sum) | Food · Shop (Count) | Travel · "));
    assert!(rows[1].ends_with(" | $100.00 | 2 | $1.00 | 1 | $117.50 | 5"));
    let args = json!({"table": "Orders", "rows": ["Category"]});
    assert_eq!(w.summary(args), ["Category", "Food", "Travel"]);
}

#[test]
fn an_error_counts_where_it_is_and_text_does_not() {
    let mut w = Window::open();
    let rows = [
        ["Who", "Points"],
        ["Ann", "1"],
        ["Bo", "=1/0"],
        ["Cy", "late"],
        ["Ann", "2"],
    ];
    w.with_table("Points", &rows);
    let all = ["sum", "count"].map(|how| json!({"column": "Points", "how": how}));
    let args = json!({"table": "Points", "rows": ["Who"], "values": all, "plain": true});
    let expected = [
        "Ann | 3 | 2",
        "Bo | #DIV/0! | 1",
        "Cy | null | 1",
        "Grand Total | #DIV/0! | 4",
    ];
    assert_eq!(w.summary(args)[1..], expected);
}

#[test]
fn a_summary_that_cannot_be_says_why() {
    let mut w = Window::open();
    let long: Vec<_> = (0..150).map(|n| [format!("Name {n}")]).collect();
    let long: Vec<_> = long.iter().map(|[name]| [name.as_str()]).collect();
    w.with_table("Long", &long);
    w.with_table("Twice", &[["Name", "name"], ["1", "2"]]);
    for (table, field, says) in [
        ("Long", "A", "151 columns, and there is room for 100"),
        ("Revenue", "Region", "It has Channel, Sales, Costs, Profit."),
        ("Twice", "name", "Use a letter"),
    ] {
        let args = json!({"table": table, "columns": [field]});
        let error = w.agent("summarize_table", args).unwrap_err();
        assert!(error.contains(says), "{error}");
    }
    let nothing = w.agent("summarize_table", json!({"table": "Revenue"}));
    assert!(nothing.unwrap_err().contains("Choose what"));
}

#[test]
fn only_a_row_of_nothing_but_totals_is_left_out() {
    let mut w = Window::open();
    w.with_table("Rates", &[["100"]]);
    let mut sum = |rows: &[[&str; 3]]| {
        let i = w.with_table("Costs", rows);
        let table = w.rt.state.project().tables[i].id;
        let values = json!([{"column": "B", "how": "sum"}]);
        let args = json!({"table": table, "values": values, "plain": true});
        let all = w.agent("summarize_table", args).unwrap();
        (all["rows"][1][1].clone(), all["left_out_total_row"].clone())
    };
    let head = ["Kind", "Amount", "Estimate"];
    let (food, more) = (["Food", "10", "5"], ["Food", "20", "7"]);
    // An amount that was typed makes it a row like the others, whatever else is in it.
    for (last, total) in [
        (["Food", "30", "=AVERAGE(C2:C3)"], json!(60)),
        (["Food", "=B3+5", "=SUM(B$2:B4)"], json!(55)),
        (["Food", "=SUM(B3:B3)", ""], json!(50)),
        (["Food", "=5*5", "=SUM(C2:C3)"], json!(55)),
        (["Food", "=C4+Rates::A1", "=SUM(C2:C3)"], json!(142)),
        (["Food", "=IF(A4=\"Food\",25,0)", "=SUM(C2:C3)"], json!(55)),
        (["", "=A4+25", "=SUM(C2:C3)"], json!(55)),
        (["Food", "=B4+1", "=SUM(C2:C3)"], json!("#CIRC!")),
        (["Food", "=B4+", "=SUM(C2:C3)"], json!("#ERROR!")),
        (["Food", "=SUM(C4:D4)", "=SUM(C2:C3)"], json!("#REF!")),
    ] {
        let found = sum(&[head, food, more, last]);
        assert_eq!(found, (total, json!(null)), "{last:?}");
    }
    // An error in the data is one in everything that goes back to its total.
    for (food, shown) in [(food, json!(30)), (["Food", "=1/0", "5"], json!("#DIV/0!"))] {
        for total in ["=SUM(B2:B3)", "=AVERAGE(Costs::B2:B3)*2"] {
            let last = ["", total, "=SUM(A4:B4)/2"];
            let found = sum(&[head, food, more, last]);
            assert_eq!(found, (shown.clone(), json!(4)), "{total}");
        }
    }
    let one = ["", "=SUM(B2:B2)", ""];
    assert_eq!(sum(&[head, food, one]).1, json!(3));
    // Words that only look like a formula.
    let i = w.with_table("Codes", &[["Code"], ["a"], ["=SUM(A2:A2)"]]);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let cell = Rect::cell(Pos::new(0, 2));
        p.tables[i].sheet.restyle(cell, |s| s.format = Format::Text);
        p.recalculate();
    });
    let codes = w.summary(json!({"table": "Codes", "rows": ["Code"]}));
    assert_eq!(codes, ["Code", "=SUM(A2:A2)", "a"]);
}

#[test]
fn groups_do_not_depend_on_the_order_of_the_rows() {
    let mut w = Window::open();
    let mut groups = |rows: &[[&str; 1]]| {
        let i = w.with_table("Mixed", rows);
        let id = w.rt.state.project().tables[i].id;
        w.summary(json!({"table": id, "rows": ["A"], "plain": true}))
    };
    let [a, b, c] = ["1000000000000000", "1000000000000001", "1000000000000002"];
    for rows in [[["No"], [b], [a], [c]], [["No"], [a], [c], [b]]] {
        assert_eq!(groups(&rows), ["No", a, b, c]);
    }
    let mixed = ["No", "TRUE", "b", "=0.1+0.2", "A", "0.3", "10", "-2"];
    let found = groups(&mixed.map(|text| [text]));
    assert_eq!((found.len(), &found[1]), (7, &"-2".to_string()));
    assert_eq!(found[3..], ["10", "A", "b", "true"]);
}
