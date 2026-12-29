//! What Google says about pivot tables is written as its documentation shows it.

use super::*;
use crate::canvas::google::pivots::list;
use crate::canvas::pivot::{How, ShowAs};

const HEADINGS: [&str; 7] = [
    "Item Category",
    "Model Number",
    "Cost",
    "Quantity",
    "Region",
    "Salesperson",
    "Ship Date",
];

/// The records in Google's examples, with the days of 2016 as Google counts them.
const PARTS: [(&str, &str, f64, u32, &str, &str, u32); 19] = [
    ("Wheel", "W-24", 20.5, 4, "West", "Beth", 42430),
    ("Door", "D-01X", 15.0, 2, "South", "Amir", 42444),
    ("Engine", "ENG-0134", 100.0, 1, "North", "Carmen", 42449),
    ("Frame", "FR-0B1", 34.0, 8, "East", "Hannah", 42441),
    ("Panel", "P-034", 6.0, 4, "North", "Devyn", 42462),
    ("Panel", "P-052", 11.5, 7, "East", "Erik", 42506),
    ("Wheel", "W-24", 20.5, 11, "South", "Sheldon", 42490),
    ("Engine", "ENG-0161", 330.0, 2, "North", "Jessie", 42553),
    ("Door", "D-01Y", 29.0, 6, "West", "Armando", 42442),
    ("Frame", "FR-0B1", 34.0, 9, "South", "Yuliana", 42427),
    ("Panel", "P-102", 3.0, 15, "West", "Carmen", 42478),
    ("Panel", "P-105", 8.25, 13, "West", "Jessie", 42541),
    ("Engine", "ENG-0211", 283.0, 1, "North", "Amir", 42542),
    ("Door", "D-01X", 15.0, 2, "West", "Armando", 42554),
    ("Frame", "FR-0B1", 34.0, 6, "South", "Carmen", 42566),
    ("Wheel", "W-25", 20.0, 8, "South", "Hannah", 42492),
    ("Wheel", "W-11", 29.0, 13, "East", "Erik", 42509),
    ("Door", "D-05", 17.7, 7, "West", "Beth", 42549),
    ("Frame", "FR-0B1", 34.0, 8, "North", "Sheldon", 42459),
];

fn typed(v: Value) -> Value {
    json!({"userEnteredValue": v, "effectiveValue": v})
}

fn text(s: &str) -> Value {
    typed(json!({"stringValue": s}))
}

fn amount(n: f64) -> Value {
    typed(json!({"numberValue": n}))
}

/// The tab with the records. More rows can follow.
fn parts(more: &[Vec<Value>]) -> Value {
    let day = |n: u32| {
        let mut cell = amount(n.into());
        cell["userEnteredFormat"] =
            json!({"numberFormat": {"type": "DATE", "pattern": "m/d/yyyy"}});
        cell
    };
    let rows = PARTS
        .iter()
        .map(|&(item, model, cost, quantity, region, person, date)| {
            json!({"values": [text(item), text(model), amount(cost), amount(quantity.into()),
            text(region), text(person), day(date)]})
        });
    let head = json!({"values": HEADINGS.map(text)});
    let more = more.iter().map(|cells| json!({"values": cells}));
    let rows: Vec<_> = std::iter::once(head).chain(rows).chain(more).collect();
    json!({"properties": {"sheetId": 7, "title": "Parts"}, "data": [{"rowData": rows}]})
}

/// A tab with what a pivot table shows, from the cell at `(left, top)` on. The words and numbers
/// are Google's own, so that nobody typed them.
fn shows(title: &str, (left, top): (usize, usize), pivot: Value, rows: &[&str]) -> Value {
    let shown = |word: &str| match (word, word.parse::<f64>()) {
        ("", _) => json!({}),
        (_, Ok(n)) => json!({"effectiveValue": {"numberValue": n}}),
        _ => json!({"effectiveValue": {"stringValue": word}, "formattedValue": word}),
    };
    let row = |row: &&str| {
        let blank = std::iter::repeat_n(json!({}), left);
        let cells = blank.chain(row.split('|').map(|word| shown(word.trim())));
        json!({"values": cells.collect::<Vec<_>>()})
    };
    let mut rows: Vec<_> = rows.iter().map(row).collect();
    rows[0]["values"][left]["pivotTable"] = pivot;
    let blank = std::iter::repeat_n(json!({}), top);
    let rows: Vec<_> = blank.chain(rows).collect();
    json!({"properties": {"sheetId": 20 + title.len(), "title": title}, "data": [{"rowData": rows}]})
}

/// The range that Google's examples read.
fn source() -> Value {
    json!({"sheetId": 7, "startRowIndex": 0, "startColumnIndex": 0, "endRowIndex": 20, "endColumnIndex": 7})
}

/// The first example, a pivot table with everything it can have by default.
fn regions() -> Value {
    let pivot = json!({
        "source": source(),
        "rows": [
            {"sourceColumnOffset": 0, "showTotals": true, "sortOrder": "ASCENDING"},
            {"sourceColumnOffset": 1, "showTotals": true, "sortOrder": "ASCENDING", "valueBucket": {}}
        ],
        "columns": [{"sourceColumnOffset": 4, "sortOrder": "ASCENDING", "showTotals": true}],
        "values": [{"summarizeFunction": "SUM", "sourceColumnOffset": 3}],
        "valueLayout": "HORIZONTAL"
    });
    shows(
        "Regions",
        (0, 0),
        pivot,
        &[
            "SUM of Quantity | | Region",
            "Item Category | Model Number | East | North | South | West | Grand Total",
            "Door | D-01X | | | 2 | 2 | 4",
            " | D-01Y | | | | 6 | 6",
            " | D-05 | | | | 7 | 7",
            "Door Total | | | | 2 | 15 | 17",
            "Engine | ENG-0134 | | 1 | | | 1",
            " | ENG-0211 | | 1 | | | 1",
            " | ENG-0161 | | 2 | | | 2",
            "Engine Total | | | 4 | | | 4",
            "Frame | FR-0B1 | 8 | 8 | 15 | | 31",
            "Frame Total | | 8 | 8 | 15 | | 31",
            "Panel | P-034 | | 4 | | | 4",
            " | P-052 | 7 | | | | 7",
            " | P-105 | | | | 13 | 13",
            " | P-102 | | | | 15 | 15",
            "Panel Total | | 7 | 4 | | 28 | 39",
            "Wheel | W-25 | | | 8 | | 8",
            " | W-11 | 13 | | | | 13",
            " | W-24 | | | 11 | 4 | 15",
            "Wheel Total | | 13 | | 19 | 4 | 36",
            "Grand Total | | 28 | 16 | 36 | 47 | 127",
        ],
    )
}

impl Canvas {
    fn twin(&self, name: &str) -> Option<usize> {
        let mut tables = self.project().tables.iter();
        tables.position(|t| t.name == name && t.pivot.is_some())
    }

    /// What a pivot table shows, line by line.
    fn lines(&self, name: &str) -> Vec<String> {
        let i = self.twin(name).unwrap_or_else(|| panic!("no {name}"));
        let p = self.project();
        let t = &p.tables[i];
        let line = |row| {
            let cells = t
                .visible_cols()
                .map(|col| p.results.display(i, Pos::new(col, row)));
            cells.collect::<Vec<_>>().join("|")
        };
        t.visible_rows().map(line).collect()
    }

    fn pivots(&self) -> Vec<&str> {
        let tables = self.project().tables.iter();
        tables
            .filter(|t| t.pivot.is_some())
            .map(|t| &*t.name)
            .collect()
    }

    fn noted(&self) -> Vec<String> {
        let notes = self.project().google_pivot_notes().into_iter();
        notes.map(|(note, _)| note).collect()
    }

    fn told(&self) -> &str {
        self.said.as_ref().map_or("", |said| &said.message)
    }

    /// Why a tab with a pivot table has none that is worked out here.
    fn reason(&self) -> &str {
        let link = self.project().google.as_ref().unwrap();
        match &link.twins[..] {
            [twin] => twin.why.as_deref().unwrap_or_default(),
            _ => panic!("{} pivot tables", link.twins.len()),
        }
    }
}

#[test]
fn googles_example_is_worked_out_next_to_its_values() {
    let mut s = Canvas::imports(&[parts(&[]), regions()]);
    assert_eq!(s.pivots(), ["Regions (live)"]);
    assert_eq!(
        s.told(),
        "Added “Regions (live)”, a pivot table that follows your data here."
    );
    let lines = s.lines("Regions (live)");
    assert_eq!(
        lines[0],
        "Item Category|Model Number|East|North|South|West|Grand Total"
    );
    // Its models go by their amounts, as they do there.
    assert_eq!(
        lines[5..9],
        [
            "Engine|ENG-0134||1|||1",
            "|ENG-0211||1|||1",
            "|ENG-0161||2|||2",
            "Engine Total|||4|||4"
        ]
    );
    assert_eq!(lines[21 - 1], "Grand Total||28|16|36|47|127");
    let i = s.twin("Regions (live)").unwrap();
    let own = s.project().tables[i].pivot.clone().unwrap();
    assert_eq!((own.span, own.values[0].how), (None, How::Sum));
    // Google's values are there as before, and there is nothing to send.
    assert_eq!(s.cell(1, Pos::new(6, 21)), "127");
    assert_eq!(s.agreed(), (1, false));
    // An edit here shows at once.
    s.types(0, Pos::new(3, 1), "104");
    assert_eq!(
        s.lines("Regions (live)")[20],
        "Grand Total||28|16|36|147|227"
    );
    assert_eq!(s.cell(1, Pos::new(6, 21)), "127");
}

#[test]
fn a_formula_of_its_own_keeps_googles_values_and_says_so() {
    let pivot = json!({
        "source": source(),
        "rows": [{"sourceColumnOffset": 0, "showTotals": true, "sortOrder": "DESCENDING"}],
        "values": [
            {"summarizeFunction": "SUM", "name": "Quantity Total", "sourceColumnOffset": 3},
            {"summarizeFunction": "CUSTOM", "name": "Total Price", "formula": "=Cost*SUM(Quantity)"}
        ],
        "valueLayout": "VERTICAL"
    });
    let rows = [
        "Item Category | Values",
        "Wheel | Quantity Total | 36",
        " | Total Price | 834",
    ];
    let mut s = Canvas::imports(&[parts(&[]), shows("Prices", (0, 0), pivot, &rows)]);
    assert!(s.pivots().is_empty());
    let why = "The pivot table in “Prices” stays as values, because it has a formula of its own.";
    assert_eq!(s.told(), why);
    s.project_mut().active = (1, A1);
    let note = "The pivot table here has Google’s values. It can’t follow your data, because it has a formula of its own.";
    assert_eq!(s.noted(), [note]);
    // Once is enough.
    let pivot = s.project().google.as_ref().unwrap().twins[0].known.clone();
    let again = [parts(&[]), shows("Prices", (0, 0), pivot, &rows)];
    assert_eq!(
        s.arrives(2, &again).unwrap(),
        "Already up to date with Google Sheets."
    );
}

/// The third example, where three regions only show their total.
#[test]
fn collapsed_groups_show_all_that_is_in_them_here() {
    let pivot = json!({
        "source": source(),
        "rows": [{"sourceColumnOffset": 0, "showTotals": true, "sortOrder": "ASCENDING"}],
        "columns": [
            {"sourceColumnOffset": 4, "sortOrder": "ASCENDING", "showTotals": true, "valueMetadata": [
                {"value": {"stringValue": "North"}, "collapsed": true},
                {"value": {"stringValue": "South"}, "collapsed": true},
                {"value": {"stringValue": "East"}, "collapsed": true}
            ]},
            {"sourceColumnOffset": 5, "sortOrder": "DESCENDING", "showTotals": false, "valueBucket": {}}
        ],
        "values": [{"summarizeFunction": "SUM", "sourceColumnOffset": 3}],
        "valueLayout": "HORIZONTAL"
    });
    let rows = [
        "SUM of Quantity | Region | Salesperson",
        " | East | North | South | West",
        "Item Category | | | | Carmen | Jessie | Beth | Armando | Grand Total",
        "Door | | | 2 | | | 7 | 8 | 17",
        "Engine | | 4 | | | | | | 4",
        "Frame | 8 | 8 | 15 | | | | | 31",
        "Panel | 7 | 4 | | 15 | 13 | | | 39",
        "Wheel | 13 | | 19 | | | 4 | | 36",
        "Grand Total | 28 | 16 | 36 | 15 | 13 | 11 | 8 | 127",
    ];
    let s = Canvas::imports(&[parts(&[]), shows("Sellers", (0, 0), pivot, &rows)]);
    let lines = s.lines("Sellers (live)");
    let head = "Item Category|East · Erik|East · Hannah|East Total|North · Sheldon|";
    assert!(lines[0].starts_with(head), "{}", lines[0]);
    assert!(lines[6].ends_with("|15|13|11|8|47|127"), "{}", lines[6]);
}

/// A budget with sums and notes below the rows that count, and formulas someone typed next to the
/// pivot table. Another has one value left out and a title above it.
#[test]
fn only_the_rows_and_values_that_count_in_google_do_here() {
    let row = |name: &str, a: f64, b: f64| vec![text(name), amount(a), amount(b)];
    let rows = [
        vec![text("Category"), text("Haus"), text("Cabin")],
        row("Food", 10.0, 1.0),
        row("Rent", 20.5, 2.0),
        row("Food", 30.25, 3.0),
        row("Service", 100.0, 200.0),
        row("Totals", 160.75, 206.0),
    ];
    let rows = rows.iter().map(|cells| json!({"values": cells}));
    let rows = rows.collect::<Vec<_>>();
    let budget =
        json!({"properties": {"sheetId": 0, "title": "Budget"}, "data": [{"rowData": rows}]});
    // What is zero is left out, and so is what is off.
    let values = json!([
        {"summarizeFunction": "SUM", "sourceColumnOffset": 1},
        {"summarizeFunction": "SUM", "sourceColumnOffset": 2}
    ]);
    let pivot = json!({
        "source": {"endRowIndex": 4, "endColumnIndex": 3},
        "rows": [{"showTotals": true, "sortOrder": "ASCENDING", "valueBucket": null}],
        "values": values
    });
    let shown = [
        "Category | SUM of Haus | SUM of Cabin",
        "Food | 40.25 | 4",
        "Rent | 20.5 | 2",
        "Grand Total | 60.75 | 6",
    ];
    let mut sums = shows("Budget Pivot", (0, 0), pivot, &shown);
    for row in 1..4 {
        let formula = json!({"userEnteredValue": {"formulaValue": format!("=B{0}+C{0}", row + 1)},
            "effectiveValue": {"numberValue": 1000}});
        let cells = sums["data"][0]["rowData"][row]["values"]
            .as_array_mut()
            .unwrap();
        cells.push(formula);
    }
    let pivot = json!({
        "source": {"endRowIndex": 6, "endColumnIndex": 3},
        "rows": [{"sortOrder": "ASCENDING"}],
        "values": values,
        "filterSpecs": [{"filterCriteria": {"visibleValues": ["Food", "Service"]}}],
    });
    let shown = [
        "Category | SUM of Haus | SUM of Cabin",
        "Food | 40.25 | 4",
        "Service | 100 | 200",
    ];
    let mut chosen = shows("Chosen", (1, 1), pivot, &shown);
    chosen["data"][0]["rowData"][0] = json!({"values": [{}, text("Overview")]});
    let s = Canvas::imports(&[budget, sums, chosen]);
    let right = [
        "Category|Haus (Sum)|Cabin (Sum)",
        "Food|40.25|4",
        "Rent|20.5|2",
        "Grand Total|60.75|6",
    ];
    assert_eq!(s.lines("Budget Pivot (live)"), right);
    let own = |name: &str| {
        s.project().tables[s.twin(name).unwrap()]
            .pivot
            .clone()
            .unwrap()
    };
    assert_eq!(own("Budget Pivot (live)").span, Some([0, 3]));
    let right = [
        "Category|Haus (Sum)|Cabin (Sum)",
        "Food|40.25|4",
        "Service|100|200",
    ];
    assert_eq!(s.lines("Chosen (live)"), right);
    // All of its rows count, so more can follow.
    assert_eq!(own("Chosen (live)").span, None);
    assert_eq!(s.told(), "Added 2 pivot tables that follow your data here.");
}

#[test]
fn dates_ranges_shares_and_the_largest_groups_are_the_same_here() {
    let pivot =
        |rows: Value, value: Value| json!({"source": source(), "rows": rows, "values": [value]});
    let sum = json!({"summarizeFunction": "SUM", "sourceColumnOffset": 3});
    let month = |kind: &str| {
        json!([{"sourceColumnOffset": 6, "showTotals": true, "sortOrder": "ASCENDING",
        "groupRule": {"dateTimeRule": {"type": kind}}}])
    };
    let cases = [
        (
            pivot(month("YEAR_MONTH"), sum.clone()),
            vec![
                "Ship Date | SUM of Quantity",
                "2016-Feb | 9",
                "2016-Mar | 31",
                "2016-Apr | 30",
                "2016-May | 28",
                "2016-Jun | 21",
                "2016-Jul | 10",
                "Grand Total | 129",
            ],
            None,
        ),
        (
            pivot(month("YEAR_MONTH"), sum.clone()),
            vec![
                "Ship Date | SUM of Quantity",
                "2016-Feb | 9",
                "2016-Mar | 29",
                "2016-Apr | 30",
                "2016-May | 28",
                "2016-Jun | 21",
                "2016-Jul | 10",
                "Grand Total | 127",
            ],
            Some("March 2016|29"),
        ),
        (
            pivot(month("MONTH"), sum.clone()),
            vec![
                "Ship Date | SUM of Quantity",
                "Feb | 9",
                "Mar | 29",
                "Apr | 30",
                "May | 28",
                "Jun | 21",
                "Jul | 10",
                "Grand Total | 127",
            ],
            Some("March|29"),
        ),
        (
            pivot(month("QUARTER"), sum.clone()),
            vec![
                "Ship Date | SUM of Quantity",
                "Q1 | 38",
                "Q2 | 79",
                "Q3 | 10",
                "Grand Total | 127",
            ],
            Some("Q2|79"),
        ),
        (
            pivot(
                json!([{"sourceColumnOffset": 2, "showTotals": true, "sortOrder": "ASCENDING",
                "groupRule": {"histogramRule": {"interval": 100}}}]),
                sum.clone(),
            ),
            vec![
                "Cost | SUM of Quantity",
                "0 - 100 | 123",
                "100 - 200 | 1",
                "200 - 300 | 1",
                "300 - 400 | 2",
                "Grand Total | 127",
            ],
            Some("0–100|123"),
        ),
        (
            pivot(
                json!([{"showTotals": true, "sortOrder": "DESCENDING", "valueBucket": {}, "groupLimit": {"countLimit": 2, "applyOrder": 0}}]),
                sum.clone(),
            ),
            vec![
                "Item Category | SUM of Quantity",
                "Panel | 39",
                "Wheel | 36",
                "Grand Total | 75",
            ],
            Some("Panel|39"),
        ),
        (
            pivot(
                json!([{"showTotals": true, "sortOrder": "ASCENDING"}]),
                json!({"summarizeFunction": "SUM", "sourceColumnOffset": 3, "calculatedDisplayType": "PERCENT_OF_COLUMN_TOTAL"}),
            ),
            vec![
                "Item Category | SUM of Quantity",
                "Door | 0.13385826771653545",
                "Engine | 0.031496062992125984",
                "Frame | 0.2440944881889764",
                "Panel | 0.30708661417322836",
                "Wheel | 0.28346456692913385",
                "Grand Total | 1",
            ],
            Some("Door|13.39%"),
        ),
        (
            pivot(
                json!([{"showTotals": true, "sortOrder": "ASCENDING"}]),
                json!({"summarizeFunction": "AVERAGE", "sourceColumnOffset": 2}),
            ),
            vec![
                "Item Category | AVERAGE of Cost",
                "Door | 19.175",
                "Engine | 237.66666666666666",
                "Frame | 34",
                "Panel | 7.1875",
                "Wheel | 22.5",
                "Grand Total | 54.97105263157895",
            ],
            Some("Door|19.175"),
        ),
    ];
    for (n, (pivot, rows, expected)) in cases.into_iter().enumerate() {
        let s = Canvas::imports(&[parts(&[]), shows("Report", (0, 0), pivot, &rows)]);
        match expected {
            Some(line) => {
                let lines = s.lines("Report (live)");
                assert!(lines.iter().any(|shown| shown == line), "{n}: {lines:?}");
            }
            None => assert_eq!(s.reason(), "its numbers would be different here", "{n}"),
        }
    }
}

#[test]
fn what_is_not_the_same_here_is_named() {
    let by_item = json!([{"showTotals": true, "sortOrder": "ASCENDING"}]);
    let sum = json!([{"summarizeFunction": "SUM", "sourceColumnOffset": 3}]);
    let with = |key: &str, value: Value| {
        let mut pivot = json!({"source": source(), "rows": by_item, "values": sum});
        pivot[key] = value;
        pivot
    };
    let field = |key: &str, value: Value| {
        let mut rows = by_item.clone();
        rows[0][key] = value;
        with("rows", rows)
    };
    let filter = |criteria: Value| {
        with(
            "filterSpecs",
            json!([{"columnOffsetIndex": 3, "filterCriteria": criteria}]),
        )
    };
    let cases = [
        (with("source", Value::Null), "its data comes from outside"),
        (
            with("source", json!({"sheetId": 99})),
            "isn’t on this canvas",
        ),
        (
            with(
                "values",
                json!([{"summarizeFunction": "STDEVP", "sourceColumnOffset": 3}]),
            ),
            "it uses STDEVP",
        ),
        (
            field(
                "groupRule",
                json!({"manualRule": {"groups": [{"groupName": {"stringValue": "Round"}}]}}),
            ),
            "by hand",
        ),
        (
            field(
                "groupRule",
                json!({"dateTimeRule": {"type": "DAY_OF_YEAR"}}),
            ),
            "it groups dates",
        ),
        (
            field(
                "groupRule",
                json!({"histogramRule": {"interval": 10, "start": 5}}),
            ),
            "it groups numbers",
        ),
        (
            field("groupLimit", json!({"countLimit": 3})),
            "the first of its groups by name",
        ),
        (
            filter(
                json!({"visibleByDefault": true, "condition": {"type": "CUSTOM_FORMULA", "values": [{"userEnteredValue": "=D2>3"}]}}),
            ),
            "a filter",
        ),
        (with("values", json!([])), "any numbers"),
    ];
    let rows = ["Item Category | SUM of Quantity", "Grand Total | 1"];
    for (pivot, why) in cases {
        let numbers = !list(&pivot["values"]).is_empty();
        let rows = if numbers {
            &rows[..]
        } else {
            &["Item Category"]
        };
        let s = Canvas::imports(&[parts(&[]), shows("Report", (0, 0), pivot, rows)]);
        assert!(s.pivots().is_empty(), "{why}");
        assert!(s.reason().contains(why), "{why}: {}", s.reason());
    }
    // One that nobody has filled in yet isn't worth a word.
    let s = Canvas::imports(&[
        parts(&[]),
        shows("Report", (0, 0), json!({"source": source()}), &["x"]),
    ]);
    assert!(s.project().google.as_ref().unwrap().twins.is_empty());
    assert_eq!(s.told(), "");
}

/// Conditions and choices both have to be met. Blank cells below the records make a group without
/// a name there, which has nothing to show here.
#[test]
fn filters_and_blank_rows_come_out_the_same() {
    let pivot = json!({
        "source": {"sheetId": 7},
        "rows": [{"showTotals": true, "sortOrder": "ASCENDING"}],
        "values": [{"summarizeFunction": "SUM", "sourceColumnOffset": 3}, {"summarizeFunction": "COUNTA"}],
        "criteria": {
            "3": {"visibleByDefault": true, "condition": {"type": "NUMBER_GREATER_THAN_EQ", "values": [{"userEnteredValue": "7"}]}},
            "4": {"visibleValues": ["", "East", "West"]}
        }
    });
    let rows = [
        "Item Category | SUM of Quantity | COUNTA of Item Category",
        "Door | 7 | 1",
        "Frame | 8 | 1",
        "Panel | 35 | 3",
        "Wheel | 13 | 1",
        "",
        "Grand Total | 63 | 6",
    ];
    let mut s = Canvas::imports(&[parts(&[]), shows("Big", (2, 3), pivot, &rows)]);
    assert_eq!(s.lines("Big (live)")[3], "Panel|35|3");
    // More rows below the last one count at once.
    s.project_mut().tables[0].rows = 21;
    for (col, input) in [(0, "Panel"), (3, "10"), (4, "East")] {
        s.types(0, Pos::new(col, 20), input);
    }
    assert_eq!(s.lines("Big (live)")[3], "Panel|45|4");
}

/// Google's numbers decide, not which of the totals show or what a list of values means there.
#[test]
fn every_number_has_to_be_there_but_not_every_total() {
    let pivot = |keep: Value| {
        let mut pivot = json!({
            "source": source(),
            "rows": [{"showTotals": true}, {"sourceColumnOffset": 1, "showTotals": true}],
            "values": [{"summarizeFunction": "SUM", "sourceColumnOffset": 3}]
        });
        pivot["filterSpecs"] = json!([{"filterCriteria": keep}]);
        pivot
    };
    let doors = json!({"visibleValues": ["Door"], "visibleByDefault": true});
    let head = "Item Category | Model Number | SUM of Quantity";
    let models = ["Door | D-01X | 4", " | D-01Y | 6", " | D-05 | 7"];
    let live = |pivot: &Value, last: &[&str]| {
        let rows: Vec<_> = [head]
            .into_iter()
            .chain(models)
            .chain(last.iter().copied())
            .collect();
        let s = Canvas::imports(&[parts(&[]), shows("Doors", (0, 0), pivot.clone(), &rows)]);
        s.twin("Doors (live)").map(|_| s.lines("Doors (live)"))
    };
    let pivot = pivot(doors);
    let all = live(&pivot, &["Door Total | | 17", "Grand Total | | 17"]).unwrap();
    assert_eq!(all[1..4], ["Door|D-01X|4", "|D-01Y|6", "|D-05|7"]);
    assert_eq!(live(&pivot, &["Grand Total | | 17"]), Some(all.clone()));
    assert_eq!(live(&pivot, &[]), Some(all));
    assert_eq!(live(&pivot, &["Grand Total | | 18"]), None);
    assert_eq!(live(&pivot, &["Engine | ENG-0134 | 1"]), None);
    assert_eq!(
        live(&pivot, &["Door | D-06 | 7", "Grand Total | | 24"]),
        None
    );
}

#[test]
fn an_update_adds_them_to_a_canvas_from_before_and_undo_takes_only_them_away() {
    // As an earlier version left it, which knew nothing of pivot tables.
    let mut plain = regions();
    plain["data"][0]["rowData"][0]["values"][0]["pivotTable"] = Value::Null;
    let mut s = Canvas::imports(&[parts(&[]), plain]);
    s.record();
    assert!(s.pivots().is_empty());
    let view = (s.project().zoom, s.project().pan.get(), s.project().active);
    let sheets = [parts(&[]), regions()];
    let said = s.arrives(1, &sheets).unwrap();
    assert_eq!(
        said,
        "Already up to date with Google Sheets. Added “Regions (live)”, a pivot table that follows your data here."
    );
    assert_eq!(s.lines("Regions (live)").len(), 21);
    assert_eq!(
        (s.project().zoom, s.project().pan.get(), s.project().active),
        view
    );
    // It is next to Google's values, on top of nothing.
    let p = s.project();
    let [at, live] = [1, 2].map(|i| (p.tables[i].position.get(), p.tables[i].size()));
    assert_eq!(
        live.0,
        [at.0[0] + at.1[0] + crate::canvas::layout::GAP, at.0[1]]
    );
    s.undo(false, &mut Tx::default());
    assert!(s.pivots().is_empty());
    // Whoever takes it away doesn't get it again.
    let said = s.arrives(2, &sheets).unwrap();
    assert_eq!(said, "Already up to date with Google Sheets.");
    assert!(s.pivots().is_empty());
    s.undo(true, &mut Tx::default());
    assert_eq!(s.pivots(), ["Regions (live)"]);
    s.project_mut().active = (1, A1);
    let note = "The pivot table here has Google’s values. “Regions (live)” follows your data.";
    assert_eq!(s.noted(), [note]);
}

/// A pivot table that sums up the quantities of a few categories.
fn by_item(at: (usize, usize), last: u32, keep: &[&str], rows: &[&str]) -> Value {
    let mut pivot = json!({
        "source": {"sheetId": 7, "endRowIndex": last, "endColumnIndex": 7},
        "rows": [{"showTotals": true, "sortOrder": "ASCENDING"}],
        "values": [{"summarizeFunction": "SUM", "sourceColumnOffset": 3}]
    });
    if !keep.is_empty() {
        pivot["filterSpecs"] = json!([{"filterCriteria": {"visibleValues": keep}}]);
    }
    shows("Items", at, pivot, rows)
}

#[test]
fn a_change_in_google_is_followed_until_someone_changes_it_here() {
    let first = by_item(
        (0, 0),
        20,
        &["Door", "Engine"],
        &["Item | Sum", "Door | 17", "Engine | 4", "Grand Total | 21"],
    );
    let mut s = Canvas::imports(&[parts(&[]), first.clone()]);
    s.record();
    let live = |s: &Canvas| s.lines("Items (live)");
    assert_eq!(
        live(&s),
        [
            "Item Category|Quantity (Sum)",
            "Door|17",
            "Engine|4",
            "Grand Total|21"
        ]
    );
    let i = s.twin("Items (live)").unwrap();
    s.project_mut().selected = vec![i];
    let note =
        "This follows the pivot table in “Items” from Google Sheets until you change its fields.";
    assert_eq!(s.noted(), [note]);
    // Rows above it only move it.
    let below = by_item(
        (0, 2),
        20,
        &["Door", "Engine"],
        &["Item | Sum", "Door | 17", "Engine | 4", "Grand Total | 21"],
    );
    s.arrives(2, &[parts(&[]), below]).unwrap();
    assert_eq!(s.pivots(), ["Items (live)"]);
    let wider = by_item(
        (0, 2),
        20,
        &["Door", "Frame"],
        &["Item | Sum", "Door | 17", "Frame | 31", "Grand Total | 48"],
    );
    let said = s.arrives(3, &[parts(&[]), wider]).unwrap();
    assert!(
        said.ends_with("“Items (live)” now has the fields of its pivot table in Google Sheets."),
        "{said}"
    );
    assert_eq!(live(&s)[2..], ["Frame|31", "Grand Total|48"]);
    s.undo(false, &mut Tx::default());
    assert_eq!(live(&s)[2..], ["Engine|4", "Grand Total|21"]);
    s.undo(true, &mut Tx::default());
    // A new column at the left moves its fields, which is no change of it.
    s.project_mut().active = (0, A1);
    s.project_mut().selected.clear();
    s.act("col-left", &mut Tx::default());
    assert_eq!(live(&s)[2..], ["Frame|31", "Grand Total|48"]);
    let one = by_item(
        (0, 2),
        20,
        &["Frame"],
        &["Item | Sum", "Frame | 31", "Grand Total | 31"],
    );
    let said = s.arrives(4, &[parts(&[]), one]).unwrap();
    assert!(said.contains("“Items (live)” now has"), "{said}");
    assert_eq!(
        live(&s),
        ["Item Category|Quantity (Sum)", "Frame|31", "Grand Total|31"]
    );
    let own = |s: &mut Canvas, how| {
        let i = s.twin("Items (live)").unwrap();
        s.project_mut().tables[i].pivot.as_mut().unwrap().values[0].how = how;
        s.project_mut().recalculate();
    };
    own(&mut s, How::Average);
    let said = s.arrives(5, &[parts(&[]), first.clone()]).unwrap();
    assert!(said.contains("“Items (live)” keeps your changes, although its pivot table is different in Google Sheets now."), "{said}");
    assert_eq!(live(&s)[1], "Frame|7.75");
    s.project_mut().selected = vec![i];
    let note = "You changed the fields, so this no longer follows the pivot table in “Items” from Google Sheets.";
    assert_eq!(s.noted(), [note]);
    // Someone puts it into another tab there. Its values here can be gone by then.
    let mut other = first.clone();
    other["properties"] = json!({"sheetId": 77, "title": "Elsewhere"});
    let mut before = first.clone();
    before["data"][0]["rowData"][0]["values"][0]["pivotTable"] = Value::Null;
    s.arrives(6, &[parts(&[]), before.clone(), other.clone()])
        .unwrap();
    assert_eq!(s.pivots(), ["Items (live)"]);
    let p = s.project_mut();
    p.selected = vec![
        p.tables
            .iter()
            .position(|t| t.sheet_id == Some(77))
            .unwrap(),
    ];
    s.delete_tables(&mut Tx::default());
    s.arrives(7, &[parts(&[]), before, other]).unwrap();
    assert_eq!(s.pivots(), ["Items (live)"]);
    s.project_mut().selected = vec![s.twin("Items (live)").unwrap()];
    let note =
        "You changed the fields, so this no longer follows a pivot table from Google Sheets.";
    assert_eq!(s.noted(), [note]);
    // Once Google has none any more it is one like any other.
    let mut gone = first;
    gone["data"][0]["rowData"][0]["values"][0]["pivotTable"] = Value::Null;
    s.arrives(8, &[parts(&[]), gone]).unwrap();
    assert_eq!(s.pivots(), ["Items (live)"]);
    assert!(s.project().google.as_ref().unwrap().twins.is_empty());
}

/// Undo leaves what is known about Google alone, but not whether someone changed the fields.
#[test]
fn undo_never_cuts_it_off_from_google() {
    let rows = ["Item | Sum", "Door | 17", "Grand Total | 17"];
    let doors = by_item((0, 0), 20, &["Door"], &rows);
    let rows = ["Item | Sum", "Frame | 31", "Grand Total | 31"];
    let frames = by_item((0, 0), 20, &["Frame"], &rows);
    let live = |s: &Canvas| s.lines("Items (live)")[1].clone();
    let follows = |s: &Canvas| s.project().tables[2].pivot.as_ref().unwrap().follows();
    let start = || {
        let mut s = Canvas::imports(&[parts(&[]), doors.clone()]);
        s.record();
        s
    };
    let mut tx = Tx::default();
    // A column that comes and goes.
    let mut s = start();
    s.project_mut().active = (0, A1);
    s.act("col-left", &mut tx);
    s.record();
    assert!(follows(&s));
    s.undo(false, &mut tx);
    assert!(follows(&s));
    s.arrives(2, &[parts(&[]), frames.clone()]).unwrap();
    assert_eq!(live(&s), "Frame|31");
    // An update that is undone stays undone until there is something new.
    s.undo(false, &mut tx);
    assert_eq!(live(&s), "Door|17");
    s.arrives(3, &[parts(&[]), frames.clone()]).unwrap();
    assert_eq!(live(&s), "Door|17");
    s.project_mut().selected = vec![2];
    let note = "The last change of its fields was undone here. This follows the next one of the pivot table in “Items” from Google Sheets.";
    assert_eq!(s.noted(), [note]);
    s.arrives(4, &[parts(&[]), doors.clone()]).unwrap();
    s.arrives(5, &[parts(&[]), frames.clone()]).unwrap();
    assert_eq!(live(&s), "Frame|31");
    // It was deleted or changed while Google had something new.
    let delete = |s: &mut Canvas| {
        s.project_mut().selected = vec![2];
        s.delete_tables(&mut Tx::default());
    };
    let change = |s: &mut Canvas| {
        let pivot = s.project_mut().tables[2].pivot.as_mut().unwrap();
        pivot.values[0].how = How::Average;
        s.project_mut().recalculate();
    };
    let ways: [&dyn Fn(&mut Canvas); 2] = [&delete, &change];
    for (changed, away) in [false, true].into_iter().zip(ways) {
        let mut s = start();
        away(&mut s);
        s.record();
        let said = s.arrives(2, &[parts(&[]), frames.clone()]).unwrap();
        assert_eq!(said.contains("keeps your changes"), changed, "{said}");
        let said = s.arrives(3, &[parts(&[]), frames.clone()]).unwrap();
        assert!(!said.contains("keeps your changes"), "{said}");
        // First the update of Google's values, and then what happened here.
        s.undo(false, &mut tx);
        s.undo(false, &mut tx);
        assert_eq!(live(&s), "Door|17");
        let said = s.arrives(4, &[parts(&[]), frames.clone()]).unwrap();
        assert!(said.contains("now has the fields"), "{said}");
        assert_eq!(live(&s), "Frame|31");
    }
}

/// Rows far below the last one make no difference to anyone.
#[test]
fn a_longer_range_there_is_no_step_here() {
    // The headings are in the second row, so the rows are named.
    let mut data = parts(&[]);
    let rows = data["data"][0]["rowData"].as_array_mut().unwrap();
    rows.insert(0, json!({"values": [text("All parts")]}));
    let from = |end: u32| {
        let rows = ["Item | Sum", "Door | 17", "Grand Total | 17"];
        let mut sheet = by_item((0, 0), end, &["Door"], &rows);
        let pivot = &mut sheet["data"][0]["rowData"][0]["values"][0]["pivotTable"];
        pivot["source"]["startRowIndex"] = json!(1);
        sheet
    };
    let mut s = Canvas::imports(&[data.clone(), from(1000)]);
    s.record();
    let i = s.twin("Items (live)").unwrap();
    let pivot = |s: &Canvas| s.project().tables[i].pivot.clone().unwrap();
    assert_eq!(pivot(&s).span, Some([1, crate::canvas::pivot::OPEN]));
    let steps = s.history.serial;
    let said = s.arrives(2, &[data, from(1001)]).unwrap();
    assert_eq!(said, "Already up to date with Google Sheets.");
    assert_eq!(s.history.serial, steps);
    assert!(pivot(&s).follows());
}

/// Rows that someone added, deleted or changed here, and nobody sent yet, move the end of those
/// that count. What is around it tells where that is.
#[test]
fn rows_that_are_only_here_stay_among_the_records() {
    let data = parts(&[vec![text("Totals"), json!({}), json!({}), amount(127.0)]]);
    let items = |last: u32, keep: &[&str], rows: &[&str]| by_item((0, 0), last, keep, rows);
    let first = items(
        20,
        &["Frame"],
        &["Item | Sum", "Frame | 31", "Grand Total | 31"],
    );
    // The last record is in row 20, and has 8 frames.
    let next = items(
        20,
        &["Door", "Frame"],
        &["Item | Sum", "Door | 17", "Frame | 31", "Grand Total | 48"],
    );
    let start = |change: &dyn Fn(&mut Canvas)| {
        let mut s = Canvas::imports(&[data.clone(), first.clone()]);
        change(&mut s);
        s
    };
    let row = |s: &mut Canvas, at: u32, id: &str| {
        s.project_mut().active = (0, Pos::new(0, at));
        s.project_mut().far = Some(Pos::new(6, at));
        s.act(id, &mut Tx::default());
    };
    let door = |s: &mut Canvas, at: u32| {
        s.types(0, Pos::new(0, at), "Door");
        s.types(0, Pos::new(3, at), "100");
    };
    let state = |s: &Canvas| {
        let i = s.twin("Items (live)").unwrap();
        let span = s.project().tables[i].pivot.as_ref().unwrap().span.unwrap();
        (span[1], s.lines("Items (live)")[1..3].join(" "))
    };
    let changes: [(&dyn Fn(&mut Canvas), u32, &str); 5] = [
        (&|_| (), 19, "Door|17 Frame|31"),
        // Near the beginning, and right before the last one.
        (
            &|s| {
                row(s, 2, "row-above");
                door(s, 2);
            },
            20,
            "Door|117 Frame|31",
        ),
        (
            &|s| {
                row(s, 19, "row-above");
                door(s, 19);
            },
            20,
            "Door|117 Frame|31",
        ),
        (&|s| row(s, 19, "delete-rows"), 18, "Door|17 Frame|23"),
        (
            &|s| s.types(0, Pos::new(3, 19), "9"),
            19,
            "Door|17 Frame|32",
        ),
    ];
    for (n, (change, last, shown)) in changes.into_iter().enumerate() {
        let mut s = start(change);
        assert_eq!(state(&s).0, last, "{n}");
        s.arrives(2, &[data.clone(), next.clone()]).unwrap();
        assert_eq!(state(&s), (last, shown.into()), "{n}");
    }
    // Once Google has the row, too, there is no difference to make up for.
    let mut s = start(changes[1].0);
    let mut sent = data.clone();
    let cells = [text("Door"), json!({}), json!({}), amount(100.0)];
    let rows = sent["data"][0]["rowData"].as_array_mut().unwrap();
    rows.insert(2, json!({"values": cells}));
    let all = [
        "Item | Sum",
        "Door | 117",
        "Frame | 31",
        "Grand Total | 148",
    ];
    s.arrives(2, &[sent, items(21, &["Door", "Frame"], &all)])
        .unwrap();
    assert_eq!(state(&s), (20, "Door|117 Frame|31".into()));
}

/// A range that ends with the records goes on with new ones, but not with their total.
#[test]
fn a_total_below_the_range_does_not_count() {
    let titled = |more: &[Vec<Value>]| {
        let mut data = parts(more);
        let rows = data["data"][0]["rowData"].as_array_mut().unwrap();
        rows.insert(0, json!({"values": [text("All parts")]}));
        data
    };
    let mut doors = by_item((0, 0), 21, &[], &["Item | Sum", "Grand Total | 127"]);
    let pivot = &mut doors["data"][0]["rowData"][0]["values"][0]["pivotTable"];
    pivot["source"]["startRowIndex"] = json!(1);
    pivot["rows"] = json!([]);
    let mut s = Canvas::imports(&[titled(&[]), doors.clone()]);
    let total = |s: &Canvas| s.lines("Items (live)").last().unwrap().clone();
    assert_eq!(total(&s), "Grand Total|127");
    let sum = json!({"userEnteredValue": {"formulaValue": "=SUM(D3:D21)"},
        "effectiveValue": {"numberValue": 127}});
    let more = vec![text("Total"), json!({}), json!({}), sum];
    s.arrives(2, &[titled(&[more]), doors]).unwrap();
    assert_eq!(total(&s), "Grand Total|127");
}

/// Someone duplicates its tab there and goes on with the original.
#[test]
fn a_copy_of_its_tab_does_not_take_its_place() {
    let rows = ["Item | Sum", "Door | 17", "Grand Total | 17"];
    let doors = by_item((0, 0), 20, &["Door"], &rows);
    let mut s = Canvas::imports(&[parts(&[]), doors.clone()]);
    let mut copy = doors;
    copy["properties"] = json!({"sheetId": 77, "title": "Copy of Items"});
    let rows = ["Item | Sum", "Frame | 31", "Grand Total | 31"];
    let frames = by_item((0, 0), 20, &["Frame"], &rows);
    s.arrives(2, &[parts(&[]), frames, copy]).unwrap();
    assert_eq!(s.lines("Items (live)")[1], "Frame|31");
    assert_eq!(s.lines("Copy of Items (live)")[1], "Door|17");
}

/// It has room for its groups, but would have none for a total of each.
#[test]
fn one_that_just_fits_comes_along() {
    let rows = (0..1300).map(|n| {
        let cells = [
            text(&format!("c{n}")),
            text(&format!("o{n}")),
            amount(n.into()),
        ];
        json!({"values": cells})
    });
    let head = json!({"values": [text("Customer"), text("Order"), text("Amount")]});
    let rows: Vec<_> = std::iter::once(head).chain(rows).collect();
    let properties = json!({"sheetId": 7, "title": "Orders"});
    let data = json!({"properties": properties, "data": [{"rowData": rows}]});
    let pivot = json!({
        "source": {"sheetId": 7, "endRowIndex": 1301, "endColumnIndex": 3},
        "rows": [{"showTotals": true}, {"sourceColumnOffset": 1}],
        "values": [{"summarizeFunction": "SUM", "sourceColumnOffset": 2}]
    });
    let mut lines = vec!["Customer | Order | SUM of Amount".to_owned()];
    lines.extend((0..1300).map(|n| format!("c{n} | o{n} | {n}")));
    lines.push("Grand Total | | 844350".into());
    let lines: Vec<_> = lines.iter().map(String::as_str).collect();
    let s = Canvas::imports(&[data, shows("Report", (0, 0), pivot, &lines)]);
    assert_eq!(s.lines("Report (live)").len(), 1302, "{}", s.told());
}

/// Several in one tab, one right after the other, with a formula that fills cells next to them.
#[test]
fn neighbours_are_told_apart_and_each_goes_on_as_itself() {
    let pivot = |keep: &str| {
        json!({
            "source": source(),
            "rows": [{"showTotals": true, "sortOrder": "ASCENDING"}],
            "values": [{"summarizeFunction": "SUM", "sourceColumnOffset": 3}],
            "filterSpecs": [{"filterCriteria": {"visibleValues": [keep]}}]
        })
    };
    let two = |rows: &[&str], begins: &[((usize, usize), &str)]| {
        let mut sheet = shows("Two", (0, 0), Value::Null, rows);
        for ((col, row), keep) in begins {
            let cells = sheet["data"][0]["rowData"][*row]["values"].as_array_mut();
            cells.unwrap()[*col]["pivotTable"] = pivot(keep);
        }
        sheet
    };
    let rows = [
        " | | Item | Sum | 900",
        "Item | Sum | Door | 17 | 901",
        "Frame | 31 | Grand Total | 17 | 902",
        "Grand Total | 31 | | | 903",
        " | | | | 904",
        "Item | Sum | | | 905",
        "Wheel | 36 | | | 906",
        "Grand Total | 36 | | | 907",
    ];
    let begins = [((2, 0), "Door"), ((0, 1), "Frame"), ((0, 5), "Wheel")];
    let mut sheet = two(&rows, &begins);
    // It fills the cells below it.
    let formula = json!({"formulaValue": "=SEQUENCE(8, 1, 900)"});
    sheet["data"][0]["rowData"][0]["values"][4]["userEnteredValue"] = formula;
    let s = Canvas::imports(&[parts(&[]), sheet]);
    let names = ["Two (live)", "Two (live 2)", "Two (live 3)"];
    assert_eq!(s.pivots(), names, "{}", s.told());
    let firsts = names.map(|name| s.lines(name)[1].clone());
    assert_eq!(firsts, ["Door|17", "Frame|31", "Wheel|36"]);

    let rows = [
        " | Item | Sum",
        " | Door | 17",
        " | Grand Total | 17",
        "",
        "Item | Sum",
        "Wheel | 36",
        "Grand Total | 36",
    ];
    let sheet = two(&rows, &[((1, 0), "Door"), ((0, 4), "Wheel")]);
    let s = Canvas::imports(&[parts(&[]), sheet]);
    assert_eq!(s.pivots(), names[..2], "{}", s.told());

    // The columns of the first one go there, so that the second one begins where it did.
    let rows = [
        "Item | Sum | | Item | Sum",
        "Door | 17 | | Frame | 31",
        "Grand Total | 17 | | Grand Total | 31",
    ];
    let sheet = two(&rows, &[((0, 0), "Door"), ((3, 0), "Frame")]);
    let mut s = Canvas::imports(&[parts(&[]), sheet]);
    let rows = ["Item | Sum", "Frame | 31", "Grand Total | 31"];
    let sheet = two(&rows, &[((0, 0), "Frame")]);
    s.arrives(2, &[parts(&[]), sheet]).unwrap();
    let firsts = ["Two (live)", "Two (live 2)"].map(|name| s.lines(name)[1].clone());
    assert_eq!(firsts, ["Door|17", "Frame|31"]);
    let twins = &s.project().google.as_ref().unwrap().twins;
    let i = s.twin("Two (live 2)").unwrap();
    assert_eq!(twins.len(), 1);
    assert_eq!(twins[0].here, Some(s.project().tables[i].id));
}

/// With several values, the first of them is no name of a group. COUNT is about numbers only.
#[test]
fn a_total_that_counts_in_google_counts_here() {
    let row = |name: &str, a: Value, b: Value| json!({"values": [text(name), a, b]});
    let sum = json!({
        "userEnteredValue": {"formulaValue": "=SUM(B2:B3)"},
        "effectiveValue": {"numberValue": 160.75}
    });
    let rows = [
        row("Item", text("Amount"), text("Price")),
        row("Food", amount(60.5), amount(5.0)),
        row("Rent", amount(100.25), text("free")),
        row("Total", sum, json!({})),
    ];
    let properties = json!({"sheetId": 7, "title": "Data"});
    let data = json!({"properties": properties, "data": [{"rowData": rows}]});
    let mut pivot = json!({
        "source": {"sheetId": 7, "endRowIndex": 4, "endColumnIndex": 3},
        "rows": [{"showTotals": true, "sortOrder": "ASCENDING"}],
        "values": [
            {"summarizeFunction": "SUM", "sourceColumnOffset": 1},
            {"summarizeFunction": "COUNT", "sourceColumnOffset": 2}
        ]
    });
    let shown = [
        "Item | SUM of Amount | COUNT of Price",
        "Food | 60.5 | 1",
        "Rent | 100.25 | 0",
        "Total | 160.75 | 0",
        "Grand Total | 321.5 | 1",
    ];
    let sums = shows("Sums", (0, 0), pivot.clone(), &shown);
    let mut s = Canvas::imports(&[data.clone(), sums]);
    let lines = s.lines("Sums (live)");
    assert_eq!(lines[3..], ["Total|160.75|0", "Grand Total|321.5|1"]);
    s.types(0, Pos::new(2, 1), "gone");
    assert_eq!(s.lines("Sums (live)")[1], "Food|60.5|0");
    // The group is not taken for the grand total that doesn't show.
    pivot["rows"][0]["showTotals"] = json!(false);
    let s = Canvas::imports(&[data, shows("Sums", (0, 0), pivot, &shown[..4])]);
    assert_eq!(s.lines("Sums (live)")[3..], ["Total|160.75|0"]);
}

#[test]
fn one_that_cannot_follow_for_a_while_says_so_once_and_goes_on_later() {
    let rows = ["Item | Sum", "Door | 17", "Grand Total | 17"];
    let doors = by_item((0, 0), 20, &["Door"], &rows);
    let mut s = Canvas::imports(&[parts(&[]), doors.clone()]);
    let mut own = doors.clone();
    let pivot = &mut own["data"][0]["rowData"][0]["values"][0]["pivotTable"];
    pivot["values"][0] = json!({"summarizeFunction": "CUSTOM", "formula": "=SUM(Quantity)*2"});
    let said = s.arrives(2, &[parts(&[]), own.clone()]).unwrap();
    let why = "“Items (live)” no longer follows its pivot table in Google Sheets, because it has a formula of its own.";
    assert!(said.ends_with(why), "{said}");
    s.project_mut().selected = vec![s.twin("Items (live)").unwrap()];
    let note = "This no longer follows the pivot table in “Items” from Google Sheets, because it has a formula of its own.";
    assert_eq!(s.noted(), [note]);
    let said = s.arrives(3, &[parts(&[]), own]).unwrap();
    assert_eq!(said, "Already up to date with Google Sheets.");
    let frames = by_item(
        (0, 0),
        20,
        &["Frame"],
        &["Item | Sum", "Frame | 31", "Grand Total | 31"],
    );
    s.arrives(4, &[parts(&[]), frames]).unwrap();
    assert_eq!(s.pivots(), ["Items (live)"]);
    assert_eq!(s.lines("Items (live)")[1..], ["Frame|31", "Grand Total|31"]);
    // Without Google's values here it goes on all the same.
    s.project_mut().selected = vec![1];
    s.delete_tables(&mut Tx::default());
    s.arrives(5, &[parts(&[]), doors]).unwrap();
    assert_eq!(s.lines("Items (live)")[1..], ["Door|17", "Grand Total|17"]);
}

#[test]
fn a_crowded_canvas_keeps_room_for_what_else_comes_from_google() {
    let mut plain = regions();
    plain["data"][0]["rowData"][0]["values"][0]["pivotTable"] = Value::Null;
    let mut s = Canvas::imports(&[parts(&[]), plain]);
    s.project_mut().tables[0].cols = 640;
    let sheets = [parts(&[]), regions()];
    let said = s.arrives(2, &sheets).unwrap();
    let why = "The pivot table in “Regions” stays as values, because this canvas has no room for more columns.";
    assert!(said.ends_with(why), "{said}");
    assert!(!s.arrives(3, &sheets).unwrap().contains("Regions"));
    s.project_mut().tables[0].cols = 7;
    assert!(
        s.arrives(4, &sheets)
            .unwrap()
            .contains("Added “Regions (live)”")
    );
    // If there is none left for Google's own, the message says what to do.
    s.project_mut().tables[0].cols = 688;
    let more = json!({"properties": {"sheetId": 3, "title": "More"},
        "data": [{"rowData": [{"values": [text("a"), text("b")]}]}]});
    let why = s.arrives(5, &[parts(&[]), regions(), more]).unwrap_err();
    assert!(
        why.contains("Delete pivot tables that are only here"),
        "{why}"
    );
}

#[test]
fn it_is_there_after_a_restart_and_never_goes_to_google() {
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let path = dir.join("canvases.json");
    let mut s = Canvas::open(path.clone()).unwrap();
    s.initial_layout = false;
    let sheets = [parts(&[]), regions()];
    s.google_import(book(1, &sheets), &mut Tx::default())
        .unwrap();
    let lines = s.lines("Regions (live)");
    let out = s.project().google_outgoing().unwrap();
    assert!(out.changes.is_empty());
    s.leave(&mut Tx::default());
    drop(s);
    let mut s = Canvas::open(path).unwrap();
    s.initial_layout = false;
    assert_eq!(s.lines("Regions (live)"), lines);
    assert_eq!(s.agreed(), (1, false));
    let said = s.arrives(2, &sheets).unwrap();
    assert_eq!(said, "Already up to date with Google Sheets.");
    assert_eq!(s.pivots(), ["Regions (live)"]);
    let i = s.twin("Regions (live)").unwrap();
    assert_eq!(
        s.project().tables[i].pivot.as_ref().unwrap().values[0].show_as,
        ShowAs::Values
    );
    drop(s);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Headings can be anywhere, and columns can be elsewhere here.
#[test]
fn its_fields_are_found_by_their_headings_here() {
    let mut plain = regions();
    plain["data"][0]["rowData"][0]["values"][0]["pivotTable"] = Value::Null;
    let mut s = Canvas::imports(&[parts(&[]), plain.clone()]);
    s.project_mut().active = (0, A1);
    s.act("col-left", &mut Tx::default());
    s.arrives(2, &[parts(&[]), regions()]).unwrap();
    assert_eq!(
        s.lines("Regions (live)")[20],
        "Grand Total||28|16|36|47|127"
    );
    let mut s = Canvas::imports(&[parts(&[]), plain]);
    s.project_mut().active = (0, A1);
    s.act("col-left", &mut Tx::default());
    s.types(0, Pos::new(4, 0), "Count");
    s.arrives(2, &[parts(&[]), regions()]).unwrap();
    assert!(s.pivots().is_empty());
    assert_eq!(s.reason(), "the table it reads has other headings here");
}
