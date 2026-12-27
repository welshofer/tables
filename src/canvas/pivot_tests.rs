use super::persistence_tests::Workspace;
use super::pivot::Pivot;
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

    /// Selects a cell wherever it is.
    fn go(&mut self, i: usize, col: u32, row: u32) {
        self.rt.update(|s, _| {
            let p = s.project_mut();
            p.selected.clear();
            (p.active, p.far, p.chart) = ((i, Pos::new(col, row)), None, None);
            s.reveal_cell(i, Pos::new(col, row));
        });
        self.rt.frame(FRAME);
    }

    /// What the last table shows, row by row.
    fn pivoted(&self) -> Vec<Vec<String>> {
        let p = self.rt.state.project();
        let i = p.tables.len() - 1;
        let row = |row| {
            let cols = 0..p.tables[i].cols;
            cols.map(|col| p.results.display(i, Pos::new(col, row)))
                .collect()
        };
        (0..p.tables[i].rows).map(row).collect()
    }

    /// Changes what the last table shows as a pivot table.
    fn pivot(&mut self, change: impl Fn(&mut Pivot)) {
        self.rt.update(|s, _| {
            let p = s.project_mut();
            change(p.tables.last_mut().unwrap().pivot.as_mut().unwrap());
            p.recalculate();
        });
        self.rt.frame(FRAME);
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

#[test]
fn a_pivot_table_sums_up_groups_and_follows_its_source() {
    let mut w = Window::open();
    let orders = w.with_table("Orders", &ORDERS);
    w.act("add-pivot");
    // Categories repeat and say more than days. Food and food are the same.
    let first = [
        ["Category", "Amount (Sum)"],
        ["Food", "$16.50"],
        ["Travel", "$100.00"],
        ["(blank)", "$1.00"],
        ["Grand Total", "$117.50"],
    ];
    assert_eq!(w.pivoted(), first);
    let p = w.rt.state.project();
    let (i, t) = (p.tables.len() - 1, p.tables.last().unwrap());
    assert_eq!(
        (t.name.as_str(), p.pivot_source(i)),
        ("Orders Pivot", Some(orders))
    );
    assert!(t.sheet.header && t.header_col && t.footer);
    assert_eq!(p.selected, [i]);

    // Everything that reads either of them is right at once, and one step takes it all back.
    let reader = w.with_table("Reader", &[["='Orders Pivot'::B5*2"]]);
    let twice = |w: &Window| w.rt.state.project().results.display(reader, Pos::new(0, 0));
    assert_eq!(twice(&w), "$235.00");
    w.go(orders, 1, 6);
    w.keys("Books\n");
    let p = w.rt.state.project();
    assert_eq!(p.tables[i].rows, 6);
    assert_eq!(p.results.display(i, Pos::new(0, 1)), "Books");
    assert_eq!(twice(&w), "$2.00", "B5 is another group now");
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[i].rows, 5);
    assert_eq!(twice(&w), "$235.00");
}

#[test]
fn totals_of_the_source_are_not_counted_again() {
    let mut w = Window::open();
    w.go(0, 1, 1);
    w.act("add-pivot");
    let shown = w.pivoted();
    assert_eq!(
        shown[0],
        ["Channel", "Sales (Sum)", "Costs (Sum)", "Profit (Sum)"]
    );
    assert_eq!(shown.len(), 6);
    assert_eq!(
        shown[5],
        ["Grand Total", "$12,000.00", "$5,200.00", "$6,800.00"]
    );
    // An error in one group is an error there and in the total.
    w.go(0, 1, 1);
    w.keys("=1/0\n");
    let shown = w.pivoted();
    let sales = [1, 2, 5].map(|row| shown[row][1].as_str());
    assert_eq!(sales, ["$1,600.00", "#DIV/0!", "#DIV/0!"]);
}

#[test]
fn nobody_changes_the_cells_of_a_pivot_table() {
    let mut w = Window::open();
    w.with_table("Orders", &ORDERS);
    w.act("add-pivot");
    let i = w.rt.state.project().tables.len() - 1;
    let before = w.pivoted();
    let mut tried = 0;
    let mut refused = |w: &mut Window, what: &str| {
        assert_eq!(w.pivoted(), before, "{what}");
        let s = &mut w.rt.state;
        assert!(s.editing.is_none() && s.noting.is_none(), "{what}");
        assert!(s.notice.take().is_some(), "{what}");
        tried += 1;
    };
    w.go(i, 1, 1);
    w.keys("5");
    refused(&mut w, "typing");
    w.press(Key::Delete);
    refused(&mut w, "Delete");
    w.press(Key::Enter);
    refused(&mut w, "Return");
    w.shortcut('b');
    refused(&mut w, "bold");
    w.go(0, 1, 1);
    w.shortcut('c');
    w.go(i, 1, 1);
    w.shortcut('v');
    refused(&mut w, "paste");
    w.shortcut('x');
    refused(&mut w, "cut");
    for id in "row-above delete-cols sort-up percent note hide-rows".split(' ') {
        assert!(!w.rt.state.available(id), "{id}");
        w.act(id);
        refused(&mut w, id);
    }
    for id in ["filter:0:1", "sort-down:1"] {
        w.rt.update(|s, tx| s.command(id, tx));
        refused(&mut w, id);
    }
    assert_eq!(tried, 14);
    assert!(w.rt.find(&format!("table-{i}-resize")).is_none());
    assert!(!w.rt.state.can_fill());
    // Its title, width and colors are one's own.
    assert!(w.rt.state.available("fit-columns") && w.rt.state.available("banded"));
    assert!(w.rt.state.available("add-chart"));
    // Reading is fine, and so is an ordinary cell afterwards.
    w.shortcut('c');
    w.go(0, 1, 2);
    w.shortcut('v');
    assert_eq!(w.input(0, 1, 2), "16.5");
}

#[test]
fn a_pivot_table_says_what_it_cannot_do() {
    let mut w = Window::open();
    let orders = w.with_table("Orders", &ORDERS);
    w.act("add-pivot");
    let pivot = orders + 1;
    // Its source may show a share of the total beside the data.
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[orders]
            .sheet
            .enter(Pos::new(2, 1), "=D2/'Orders Pivot'::B5");
        p.recalculate();
    });
    assert_eq!(w.pivoted()[4][1], "$117.50");
    let share = |w: &Window| w.rt.state.project().results.display(orders, Pos::new(2, 1));
    assert_eq!(share(&w), "0.1063829787");
    // Chance is the same for a cell until the next change, however much of it others need, which
    // here depends on the last digit of what the pivot table said the last time.
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let sheet = &mut p.tables[orders].sheet;
        let need = "=IF(MOD(INT('Orders Pivot'::B5*1000),2)=0,RAND(),0)";
        sheet.enter(Pos::new(2, 1), need);
        sheet.enter(Pos::new(3, 1), "=RAND()+RAND()");
        sheet.enter(Pos::new(2, 2), "=SUM(D2:D7)");
        for _ in 0..20 {
            p.recalculate();
            let value = |i, col, row| p.results.value(i, Pos::new(col, row)).as_num().unwrap();
            assert_eq!(value(orders, 2, 2), value(pivot, 1, 4));
        }
    });

    // More groups than there is room for.
    let long: Vec<_> = (0..150)
        .map(|n| [format!("Name {n}"), "1".into()])
        .collect();
    let long: Vec<_> = long.iter().map(|[a, b]| [a.as_str(), b.as_str()]).collect();
    w.rt.update(|s, _| s.project_mut().selected = vec![pivot]);
    w.act("delete");
    w.with_table("Long", &long);
    w.act("add-pivot");
    assert_eq!(w.pivoted().len(), 151);
    w.pivot(|p| p.cols = std::mem::take(&mut p.rows));
    assert!(
        w.pivoted()[0][0].contains("151 columns, and there is room for 100"),
        "{:?}",
        w.pivoted()
    );
    let empty = w.with_table("Empty", &[["", ""], ["", ""]]);
    w.act("add-pivot");
    assert_eq!(w.rt.state.project().tables.len() - 1, empty);
    assert!(w.rt.state.notice.unwrap().contains("nothing in this table"));
}

#[test]
fn charts_and_the_selection_stay_inside_a_pivot_table_that_shrinks() {
    let file = Workspace::new();
    let mut w = file.open();
    let orders = w.with_table("Orders", &ORDERS);
    w.act("add-pivot");
    let i = orders + 1;
    w.rt.update(|s, tx| {
        let p = s.project_mut();
        p.selected.clear();
        (p.active, p.far) = ((i, Pos::new(0, 1)), Some(Pos::new(1, 4)));
        s.act("add-chart", tx);
    });
    let range = |from, to| Rect::new(Pos::new(0, from), Pos::new(1, to));
    let ranges = |w: &Window| {
        let p = w.rt.state.project();
        (p.charts[0].range, p.range())
    };
    // Without the row in no category there is one group less. What someone types is worked out
    // when they click, maybe on the row that goes away.
    w.go(orders, 1, 4);
    w.keys("Food");
    w.rt.update(|s, tx| {
        let press = |phase| commands::Press {
            phase,
            at: None,
            clicks: 1,
            shift: false,
            cancelled: false,
        };
        s.pointer(i, commands::Target::Row(4), press(rune::Phase::Down), tx);
        s.pointer(i, commands::Target::Row(4), press(rune::Phase::Up), tx);
    });
    assert_eq!(ranges(&w), (range(1, 3), range(3, 3)));
    w.rt.frame(1.0);
    let shown = w.pivoted();
    drop(w);

    // Overnight even more groups can go, as with TODAY() in the source. It opens all the same,
    // also with a chart whose data someone was choosing.
    let mut saved: Json = serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap();
    let p = &mut saved["projects"][0];
    let table = &mut p["tables"][i];
    (table["rows"], table["cols"]) = (json!(9), json!(3));
    p["charts"][0]["range"] = json!([0, 1, 2, 8]);
    (p["chart"], p["far"]) = (json!(0), json!([2, 8]));
    saved["chart_preview"] = json!({"table": i, "range": [0, 1, 2, 8]});
    std::fs::write(file.path(), saved.to_string()).unwrap();
    let mut w = file.open();
    assert_eq!((w.pivoted(), &w.rt.state.chart_data), (shown, &None));
    assert_eq!(ranges(&w).0, range(1, 3));
    assert_eq!(w.rt.state.project().pivot_source(i), Some(orders));
    w.go(orders, 3, 1);
    w.keys("$100\n");
    assert_eq!(w.pivoted()[1], ["Food", "$105.00"]);
    // A preview from before the table got smaller isn't taken over.
    w.rt.update(|s, _| {
        s.project_mut().chart = Some(0);
        s.chart_data = Some((i, range(1, 9)));
    });
    w.rt.click("chart-apply");
    assert_eq!(ranges(&w).0, range(1, 3));
}

#[test]
fn a_pivot_table_follows_what_is_a_heading_or_a_footer_and_what_is_missing() {
    let mut w = Window::open();
    let rows = [
        ["Receipt", "Kind", "Cost"],
        ["R1", "a", "1"],
        ["R2", "A", "2"],
        ["", "b", "4"],
    ];
    let i = w.with_table("Costs", &rows);
    w.act("add-pivot");
    // A receipt that is missing doesn't make them repeat themselves, but a and A do.
    assert_eq!(w.pivoted()[0], ["Kind", "Cost (Sum)"]);
    let total = |w: &Window| w.pivoted().last().unwrap()[1].clone();
    assert_eq!(total(&w), "7");
    w.rt.update(|s, _| s.project_mut().selected = vec![i]);
    w.act("footer");
    assert_eq!(total(&w), "3");
    w.rt.click("inspector-toggle");
    w.rt.click("table-footer");
    assert_eq!(total(&w), "7");
    w.act("header");
    assert_eq!(w.pivoted()[0], ["Column B", "Column C (Sum)"]);
}
