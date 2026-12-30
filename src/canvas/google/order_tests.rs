//! Rows and columns that change places here, and what becomes of them in Google.

use super::*;
use crate::canvas::google::order;

const PRICES: [&str; 4] = ["A", "B", "C", "D"];

/// Things to buy. Only Google knows what one of them costs.
fn plan() -> Value {
    let mut sheet = tab(
        0,
        "Plan",
        &[
            &["Item", "Amount", "Price", "Cost"],
            &["Pens", "1", "", "=B2*C2"],
            &["Paper", "2", "", "=B3*C3"],
            &["Ink", "3", "", "=B4*C4"],
            &["Glue", "4", "", "=B5*C5"],
            &["Total", "=SUM(B2:B5)", "", "=SUM(D2:D5)"],
        ],
    );
    for (row, price) in (1..).zip(PRICES) {
        sheet["data"][0]["rowData"][row]["values"][2] = json!({
            "userEnteredValue": {"formulaValue": format!("=GOOGLEFINANCE(\"{price}\")")},
            "effectiveValue": {"numberValue": 10 * row}
        });
    }
    sheet
}

/// What each tab has, by its number.
fn holds(sheets: &[Value]) -> Vec<(Option<i32>, Vec<(u32, u32, String, Style)>)> {
    let tabs = book(1, sheets).tabs.into_iter();
    tabs.map(|tab| (tab.sheet_id, tab.cells)).collect()
}

const fn ordered(sent: usize, calculated: usize) -> Result<Sent> {
    Ok(Sent::Done {
        sent,
        calculated,
        differ: 0,
        turned: 1,
    })
}

impl Google {
    fn formula(&mut self, id: i64, col: usize, row: usize) -> String {
        let value = self.value(id, col, row);
        value["formulaValue"].as_str().unwrap_or_default().into()
    }

    fn items(&mut self) -> Vec<String> {
        let text = |row| {
            self.value(0, 0, row)["stringValue"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        (0..6).map(text).collect()
    }
}

impl Canvas {
    fn column(&self, table: usize, col: u32) -> Vec<&str> {
        let rows = self.project().tables[table].rows;
        (0..rows)
            .map(|row| self.cell(table, Pos::new(col, row)))
            .collect()
    }

    fn orders(&self) -> Vec<bool> {
        let list = self.project().google_differences(&[]);
        list.iter().filter_map(|d| d.order).collect()
    }
}

#[test]
fn moved_rows_and_columns_reach_google_with_all_that_is_in_them() {
    let sheets = [plan(), summary("=Plan!A5&Plan!B2")];
    let (mut s, mut google) = Canvas::linked(&sheets);
    s.moves(0, false, [4, 4], 1);
    s.moves(0, true, [2, 2], 1);
    let items = ["Item", "Glue", "Pens", "Paper", "Ink", "Total"];
    assert_eq!(s.column(0, 0), items);
    assert_eq!((s.orders(), s.listed()), (vec![true, false], 2));
    let here = s.project().tables.iter().map(|t| t.sheet.cells().clone());
    let here: Vec<_> = here.collect();
    assert_eq!(s.sends(&mut google), ordered(0, 0));
    assert_eq!(s.message(), "Google Sheets has the new order now.");
    assert_eq!(google.items(), items);
    // What only Google can work out went along, and formulas are the same on both sides.
    let prices: Vec<_> = (1..5).map(|row| google.formula(0, 1, row)).collect();
    let moved = ["D", "A", "B", "C"].map(|p| format!("=GOOGLEFINANCE(\"{p}\")"));
    assert_eq!(prices, moved);
    assert_eq!(google.formula(0, 3, 1), "=C2*B2");
    assert_eq!(google.formula(0, 3, 5), "=SUM(D2:D5)");
    assert_eq!(google.formula(9, 0, 0), "=Plan!A2&Plan!C3");
    for (t, before) in s.project().tables.iter().zip(&here) {
        assert_eq!(t.sheet.cells(), before);
    }
    assert_eq!((s.agreed(), s.listed()), ((2, false), 0));
    assert_eq!(s.sends(&mut google), done(0, 0));

    // Undo takes back one of the two, also in Google.
    s.undo(false, &mut Tx::default());
    assert_eq!(s.orders(), [true]);
    s.undo(false, &mut Tx::default());
    assert_eq!(s.orders(), [true, false]);
    assert_eq!(s.sends(&mut google), ordered(0, 0));
    assert_eq!(holds(&google.sheets), holds(&sheets));
    assert_eq!((s.agreed(), s.listed()), ((3, false), 0));
    s.undo(true, &mut Tx::default());
    assert_eq!(s.orders(), [false]);
    assert_eq!(s.sends(&mut google), ordered(0, 0));
    assert_eq!(google.items(), items);
}

#[test]
fn edits_on_both_sides_find_the_rows_that_moved() {
    let (mut s, mut google) = Canvas::linked(&[plan()]);
    s.moves(0, false, [4, 4], 1);
    s.types(0, B2, "40");
    s.types(0, Pos::new(1, 4), "30");
    // Someone changes other amounts, and one of the same.
    google.types(0, 1, 1, 10.0);
    google.types(0, 1, 3, 33.0);
    assert_eq!(s.sends(&mut google), STALE);
    assert_eq!(s.column(0, 0)[1], "Glue");
    assert_eq!(s.column(0, 1)[1..5], ["40", "10", "2", "30"]);
    let review = s.google.review.as_ref().unwrap();
    let list: Vec<_> = review.iter().map(|d| (d.order, d.at)).collect();
    let ink = Pos::new(1, 4);
    assert_eq!(list, [(Some(false), A2), (None, ink), (None, B2)]);
    assert!(google.items()[1] == "Pens" && google.writes == 0);

    assert_eq!(s.sends(&mut google), ordered(2, 0));
    let said = "Sent the new order and 2 cells to Google Sheets.";
    assert_eq!(s.message(), said);
    let amounts: Vec<_> = (1..5).map(|row| google.value(0, 1, row)).collect();
    let numbers = [40.0, 10.0, 2.0, 30.0].map(|n| json!({ "numberValue": n }));
    assert_eq!(amounts, numbers);
    assert_eq!((s.agreed().1, s.listed()), (false, 0));
}

#[test]
fn a_range_covers_the_same_cells_on_both_sides_wherever_its_ends_go() {
    let sheets = [
        tab(
            0,
            "Plan",
            &[&["n"], &["1"], &["2"], &["3"], &["4"], &["5"], &["6"]],
        ),
        tab(
            9,
            "Sums",
            &[&[
                "=SUM(Plan!A2:A5)",
                "=SUM(Plan!A3:A7)",
                "=SUM(Plan!A2:A7)",
                "=Plan!A3",
                "=SUMIF(Plan!A2:A7,\">1\",Plan!A2)",
            ]],
        ),
    ];
    for (block, to) in [
        ([4, 4], 1),
        ([1, 1], 3),
        ([2, 3], 1),
        ([1, 2], 3),
        ([2, 2], 4),
    ] {
        let (mut s, mut google) = Canvas::linked(&sheets);
        s.moves(0, false, block, to);
        let formulas = s.project().tables[1].sheet.cells().clone();
        assert_eq!(s.orders(), [false]);
        let sent = s.sends(&mut google).unwrap();
        assert!(matches!(sent, Sent::Done { turned: 1, .. }), "{sent:?}");
        assert_eq!(*s.project().tables[1].sheet.cells(), formulas, "{block:?}");
        assert_eq!(s.project().results.display(1, Pos::new(4, 0)), "20");
        for col in 0..5 {
            let ours = s.cell(1, Pos::new(col, 0)).replace("::", "!");
            let theirs = google.formula(9, col as usize, 0).replace('\'', "");
            assert_eq!(theirs, ours, "{block:?} to {to}");
        }
        assert_eq!((s.agreed().1, s.listed()), (false, 0));
    }
}

#[test]
fn a_new_order_counts_as_sent_although_the_answer_never_came() {
    for undone in [false, true] {
        let (mut s, mut google) = Canvas::linked(&[plan()]);
        s.moves(0, false, [4, 4], 1);
        let out = s.project().google_outgoing().unwrap();
        s.google_turning(Some(&out));
        let shared = std::cell::RefCell::new(&mut google);
        let mut reads = 0;
        let read = || {
            reads += 1;
            let google = shared.borrow();
            match reads {
                1 => Ok(book(google.version, &google.sheets)),
                _ => Err("No connection."),
            }
        };
        let sent = send::send(&out, read, |body| shared.borrow_mut().write(body));
        assert_eq!(sent.map(|_| ()), Err(send::UNSURE));
        // Meanwhile it moves back here, or something else moves.
        match undone {
            true => s.undo(false, &mut Tx::default()),
            false => s.moves(0, true, [2, 2], 1),
        }
        s.arrives(google.version, &google.sheets).unwrap();
        assert_eq!(s.orders(), [!undone]);
        let items = s.column(0, 0).join(" ");
        assert_eq!(s.sends(&mut google), ordered(0, 0));
        assert_eq!(google.items().join(" "), items);
        assert_eq!((s.agreed().1, s.listed()), (false, 0));
        assert_eq!(items.starts_with("Item Glue"), !undone);
    }
}

#[test]
fn a_table_goes_back_to_the_order_of_google_where_others_moved_the_same_rows() {
    let row = |first, to| Order {
        cols: false,
        block: [first, first],
        to,
    };
    let (mut s, mut google) = Canvas::linked(&[plan()]);
    s.moves(0, false, [4, 4], 1);
    s.types(0, Pos::new(1, 1), "44");
    google.moves(0, &row(1, 4)).unwrap();
    let said = s.arrives(2, &google.sheets).unwrap();
    assert!(
        said.contains("“Plan” has the order of rows and columns that Google Sheets has"),
        "{said}"
    );
    assert_eq!(
        s.column(0, 0),
        ["Item", "Paper", "Ink", "Glue", "Pens", "Total"]
    );
    assert!(s.orders().is_empty());
    // The edit stays in the place it had, so that someone looks at it.
    assert_eq!(s.listed(), 1);

    // The same order on both sides needs nothing.
    let (mut s, mut google) = Canvas::linked(&[plan()]);
    s.moves(0, false, [4, 4], 1);
    google.moves(0, &row(4, 1)).unwrap();
    s.arrives(2, &google.sheets).unwrap();
    assert_eq!((s.agreed(), s.listed()), ((2, false), 0));

    // Others can move what stays in its place here.
    let (mut s, mut google) = Canvas::linked(&[plan()]);
    s.moves(0, false, [2, 2], 1);
    google.moves(0, &row(4, 3)).unwrap();
    s.arrives(2, &google.sheets).unwrap();
    assert_eq!(s.orders(), [false]);
    assert_eq!(
        s.column(0, 0),
        ["Item", "Paper", "Pens", "Glue", "Ink", "Total"]
    );
    assert_eq!(s.sends(&mut google), ordered(0, 0));
    assert_eq!(google.items(), s.column(0, 0));
}

#[test]
fn columns_that_came_in_there_find_their_place_among_those_that_moved_here() {
    let wide = |titles: &[&str]| {
        let row = |n: usize| {
            titles.iter().map(move |t| {
                if n == 0 {
                    (*t).into()
                } else {
                    format!("{t}{n}")
                }
            })
        };
        let rows: Vec<Vec<String>> = (0..4).map(|n| row(n).collect()).collect();
        let rows: Vec<Vec<&str>> = rows
            .iter()
            .map(|row| row.iter().map(|c| &**c).collect())
            .collect();
        let rows: Vec<&[&str]> = rows.iter().map(|row| &row[..]).collect();
        tab(0, "Plan", &rows)
    };
    let titles = |s: &Canvas| {
        let t = &s.project().tables[0];
        let titles = (0..t.cols).map(|c| t.sheet.input(Pos::new(c, 0)).to_owned());
        titles
            .filter(|title| !title.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let before = ["Name", "One", "Two", "Three", "Four"];
    for (cols, block, to, there, here) in [
        (
            true,
            [4, 4],
            2,
            "Name New One Two Three Four",
            "Name New One Four Two Three",
        ),
        (
            true,
            [4, 4],
            2,
            "Name One Two New Three Four",
            "Name One Four Two New Three",
        ),
        (
            true,
            [1, 2],
            3,
            "Name One Two Three New Four",
            "Name Three New Four One Two",
        ),
        (
            true,
            [1, 2],
            3,
            "Name One New Two Three Four",
            "Name Three Four One New Two",
        ),
        (
            true,
            [1, 1],
            2,
            "Name One Two Three Four New",
            "Name Two One Three Four New",
        ),
        (
            false,
            [3, 3],
            1,
            "Name One New Two Three Four",
            "Name One New Two Three Four",
        ),
    ] {
        let (mut s, mut google) = Canvas::linked(&[wide(&before)]);
        s.moves(0, cols, block, to);
        s.types(0, Pos::new(0, 2), "Mine");
        let there: Vec<_> = there.split(' ').collect();
        google.sheets = vec![wide(&there)];
        google.version += 1;
        s.arrives(2, &google.sheets).unwrap();
        assert_eq!((titles(&s), s.orders()), (here.into(), vec![cols]));
        assert_eq!(s.listed(), 2, "{here}");
        assert_eq!(s.sends(&mut google), ordered(1, 0));
        let cells = &Snapshot::capture(s.project()).tables[0].cells;
        assert_eq!(holds(&google.sheets)[0].1, *cells);
    }
}

#[test]
fn whoever_compares_can_take_the_order_of_google_or_send_this_one() {
    let mut tx = Tx::default();
    let (mut s, mut google) = Canvas::linked(&[plan()]);
    s.moves(0, false, [4, 4], 1);
    s.moves(0, true, [2, 2], 1);
    s.types(0, Pos::new(2, 1), "44");
    google.types(0, 1, 4, 45.0);
    s.arrives(2, &google.sheets).unwrap();
    let list = |s: &Canvas| {
        let review = s.google.review.as_ref().unwrap();
        let list = review.iter().map(|d| (d.order, d.at.to_string(), d.clash));
        list.collect::<Vec<_>>()
    };
    let cell = |at: &str, clash| (None, at.to_owned(), clash);
    let order = |cols, at: &str| (Some(cols), at.to_owned(), false);
    assert_eq!(
        list(&s),
        [order(true, "B1"), order(false, "A2"), cell("C2", true)]
    );
    // The rows go back where they were, and the edit with them.
    s.google_take(1..2, &mut tx);
    s.record();
    assert_eq!(s.message(), "Took Google’s order.");
    assert_eq!(list(&s), [order(true, "B1"), cell("C5", true)]);
    assert_eq!(
        s.column(0, 0),
        ["Item", "Pens", "Paper", "Ink", "Glue", "Total"]
    );
    s.google_take(0..2, &mut tx);
    assert_eq!(
        s.message(),
        "Took Google’s order and its version of 1 cell."
    );
    assert_eq!(
        (s.agreed(), s.listed(), s.google.open),
        ((2, false), 0, false)
    );
    assert_eq!(
        s.column(0, 1),
        ["Amount", "1", "2", "3", "45", "=SUM(B2:B5)"]
    );
    // Taking it is an edit like any other.
    s.undo(false, &mut tx);
    assert_eq!(s.orders(), [true]);
}

#[test]
fn merged_cells_and_whatever_else_google_holds_in_place_stop_a_send() {
    let mut sheet = plan();
    sheet["merges"] = json!([{
        "startRowIndex": 3, "endRowIndex": 5, "startColumnIndex": 0, "endColumnIndex": 1
    }]);
    let (mut s, mut google) = Canvas::linked(&[sheet]);
    s.moves(0, false, [4, 4], 1);
    assert!(
        s.sends(&mut google)
            .unwrap_err()
            .starts_with("Merged cells in Google Sheets")
    );
    assert_eq!((google.writes, s.orders()), (0, vec![false]));
    // Both rows together can go.
    s.undo(false, &mut Tx::default());
    s.moves(0, false, [3, 4], 1);
    assert_eq!(s.sends(&mut google), ordered(0, 0));

    let out = s.project().google_outgoing().unwrap();
    assert!(out.is_empty());
    s.moves(0, true, [2, 2], 1);
    let out = s.project().google_outgoing().unwrap();
    let import = || Ok(book(google.version, &google.sheets));
    let refused = send::send(&out, import, |_| Err(api::REFUSED));
    let error = refused.map(|_| ()).unwrap_err();
    assert!(
        error.starts_with("Google Sheets didn’t accept the new order"),
        "{error}"
    );
}

#[test]
fn automatic_sync_sends_a_new_order_once_and_takes_updates_along() {
    let (mut s, mut google) = Canvas::linked(&[plan()]);
    s.syncs(Auto::Both);
    assert!(s.round(&mut google));
    s.moves(0, false, [4, 4], 1);
    // While it is on its way, someone here goes on, and someone there as well.
    let mut there = None;
    assert!(s.round_with(&mut google, |s| {
        s.moves(0, false, [4, 4], 1);
        s.types(0, B2, "33");
        there = Some(s.column(0, 0).join(" "));
    }));
    assert_eq!(s.message(), "Google Sheets has the new order now.");
    assert_eq!(s.column(0, 0).join(" "), there.unwrap());
    assert_eq!(google.items().join(" "), "Item Glue Pens Paper Ink Total");
    google.types(0, 1, 2, 11.0);
    // It sees that first, and sends the rest with the next round.
    assert!(s.round(&mut google) && s.round(&mut google));
    assert_eq!(google.items(), s.column(0, 0));
    assert_eq!(s.column(0, 0).join(" "), "Item Ink Glue Pens Paper Total");
    assert_eq!(s.column(0, 1)[1..5], ["33", "4", "11", "2"]);
    assert_eq!((s.footer(), s.agreed().1), (Some("Synced"), false));
    let writes = google.writes;
    assert!(s.round(&mut google));
    assert_eq!(google.writes, writes);
}

#[test]
fn both_sides_agree_in_the_end_whatever_happened_on_the_way() {
    // An edit of what Google calculates never goes there, so nothing of that kind is here.
    let mut plan = plan();
    for row in 1..5 {
        plan["data"][0]["rowData"][row]["values"][2] =
            json!({"userEnteredValue": {"numberValue": 10 * row}});
    }
    let sheets = [
        plan,
        tab(
            9,
            "Sums",
            &[
                &["Sum", "Most", "First"],
                &["=SUM(Plan!B2:B4)", "=MAX(Plan!B2:B5)", "=Plan!A2"],
                &["=SUM(B2:C2)", "7", "=Plan!D4"],
                &["x", "8", "=SUM(Plan!D3:D4)"],
            ],
        ),
    ];
    let mut turns = 0;
    for seed in 0..60 {
        let mut luck: u32 = seed * 7919 + 1;
        let mut next = |most: u32| {
            luck = luck.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (luck >> 16) % most
        };
        let (mut s, mut google) = Canvas::linked(&sheets);
        // As long as nobody types here, Google has all it had, only elsewhere. A range can be
        // another one here after some moves, which is an edit of its formula.
        let only_moves = seed % 2 == 0;
        let values = |google: &Google| {
            let cells = holds(&google.sheets)
                .into_iter()
                .flat_map(|(_, cells)| cells);
            let values = cells
                .map(|cell| cell.2)
                .filter(|input| !input.starts_with('='));
            let mut values: Vec<_> = values.collect();
            values.sort();
            values
        };
        let mut before = values(&google);
        let mut done = vec![];
        for _ in 0..40 {
            let (i, id) = [(0, 0), (1, 9)][next(2) as usize];
            let (cols, rows) = [(4, 6), (3, 4)][i];
            let at = Pos::new(next(cols), 1 + next(rows - 1));
            match next(12) {
                0..4 => {
                    let along = next(3) == 0;
                    let first = 1 + next(if along { cols } else { rows } - 1);
                    let last = first + next(2);
                    let to = 1 + next(if along { cols } else { rows } - 1);
                    let end = if along { cols } else { rows } - (last - first);
                    if last < end + last - first && to < end && to != first {
                        done.push(format!("move {i} {along} {first}-{last} to {to}"));
                        s.moves(i, along, [first, last], to);
                    }
                }
                4..8 if only_moves => {}
                4..6 => {
                    done.push(format!("type {i} {at}"));
                    s.types(i, at, &format!("{}", 100 + next(900)));
                    s.record();
                }
                6 => {
                    done.push("undo".into());
                    s.undo(false, &mut Tx::default());
                }
                7 => {
                    done.push("redo".into());
                    s.undo(true, &mut Tx::default());
                }
                8 if only_moves
                    && !google
                        .formula(id, at.col as usize, at.row as usize)
                        .is_empty() => {}
                8 => {
                    done.push(format!("google types {i} {at}"));
                    google.types(id, at.col as usize, at.row as usize, f64::from(next(90)));
                    before = values(&google);
                }
                9 if next(3) == 0 => {
                    let (first, to) = (1 + next(rows - 1), 1 + next(rows - 1));
                    if first != to {
                        done.push(format!("google moves {i} {first} to {to}"));
                        let block = [first, first];
                        google
                            .moves(
                                id,
                                &Order {
                                    cols: false,
                                    block,
                                    to,
                                },
                            )
                            .unwrap();
                        google.version += 1;
                    }
                }
                10 => {
                    done.push("update".into());
                    s.arrives(google.version, &google.sheets).unwrap();
                    s.google_close(&mut Tx::default());
                }
                _ => {
                    let sent = s.sends(&mut google).unwrap();
                    done.push(format!("send {sent:?}"));
                    s.google_close(&mut Tx::default());
                    if only_moves {
                        assert_eq!(values(&google), before, "{seed}: {done:#?}");
                    }
                    turns += usize::from(matches!(sent, Sent::Done { turned: 1.., .. }));
                }
            }
        }
        s.arrives(google.version, &google.sheets).unwrap();
        let mut tries = 0;
        while s.listed() > 0 {
            tries += 1;
            let left = s.project().google_differences(&[]);
            let left: Vec<_> = left.iter().map(|d| (d.order, d.at)).collect();
            assert!(tries < 4, "{seed}: {left:?} {done:#?}");
            s.sends(&mut google).unwrap();
        }
        assert!(!s.agreed().1, "{seed}: {done:#?}");
        let mut here = Snapshot::capture(s.project()).tables;
        here.sort_by_key(|tab| tab.sheet_id);
        for (tab, (_, there)) in here.iter().zip(holds(&google.sheets)) {
            let mut cells = there.iter().zip(&tab.cells);
            let other = cells.find(|(a, b)| a != b);
            let same = there.len() == tab.cells.len() && other.is_none();
            assert!(same, "{seed}: {} {other:?} {done:#?}", tab.name);
        }
    }
    assert!(turns > 50, "{turns}");
}

#[test]
fn a_pivot_table_in_google_keeps_what_lies_beside_and_below_it_in_place() {
    let (mut s, _) = Canvas::linked(&[plan()]);
    let link = s.project_mut().google.as_mut().unwrap();
    link.twins.push(crate::canvas::google::Twin {
        tab: 0,
        at: (3, 4),
        known: json!({}),
        here: None,
        missed: false,
        why: None,
    });
    for (cols, block, to, moves) in [
        (true, [1, 1], 2, true),
        (true, [1, 1], 3, false),
        (true, [3, 3], 1, false),
        (false, [2, 3], 1, true),
        (false, [1, 1], 4, false),
        (false, [4, 4], 1, false),
    ] {
        s.notice = None;
        s.moves(0, cols, block, to);
        assert_eq!(s.orders().is_empty(), !moves, "{block:?} to {to}");
        assert_eq!(
            s.notice.is_some_and(|why| why.contains("pivot table")),
            !moves
        );
        if moves {
            s.undo(false, &mut Tx::default());
        }
    }
}

#[test]
fn what_goes_back_to_its_place_shows_although_the_table_is_smaller_by_now() {
    let (mut s, _) = Canvas::linked(&[plan()]);
    s.moves(0, false, [4, 4], 1);
    s.moves(0, true, [3, 3], 1);
    let t = &mut s.project_mut().tables[0];
    for row in 3..6 {
        (0..4).for_each(|col| t.sheet.put(Pos::new(col, row), Default::default()));
    }
    (0..3).for_each(|row| t.sheet.put(Pos::new(3, row), Default::default()));
    (t.cols, t.rows) = (3, 3);
    s.project_mut().recalculate();
    s.google_compare(&[], &mut Tx::default());
    s.google_take(0..1, &mut Tx::default());
    s.google_take(0..1, &mut Tx::default());
    let t = &s.project().tables[0];
    assert_eq!((t.cols, t.rows), (4, 5));
    assert_eq!(s.column(0, 0), ["Item", "Pens", "", "", "Glue"]);
    assert_eq!(s.cell(0, Pos::new(3, 4)), "=B5*C5");
    assert!(s.orders().is_empty());
}

#[test]
fn a_table_that_google_does_not_have_can_be_sorted_next_to_those_it_has() {
    let (mut s, mut google) = Canvas::linked(&[sales("12", "30")]);
    s.add_table(&mut Tx::default());
    for (row, input) in ["Costs", "3", "1", "2"].into_iter().enumerate() {
        s.types(1, Pos::new(0, row as u32), input);
    }
    let name = s.project().tables[1].name.clone();
    s.types(0, B2, &format!("='{name}'::A2"));
    s.record();
    s.project_mut().active = (1, A2);
    s.command("sort-up:0", &mut Tx::default());
    assert_eq!(s.column(1, 0)[..4], ["Costs", "1", "2", "3"]);
    assert_eq!(s.project().results.display(0, B2), "3");
    s.undo(false, &mut Tx::default());
    assert_eq!(s.column(1, 0)[..4], ["Costs", "3", "1", "2"]);
    // And its rows move without a word to Google.
    s.moves(1, false, [3, 3], 1);
    assert_eq!(s.column(1, 0)[..4], ["Costs", "2", "3", "1"]);
    assert!(s.orders().is_empty() && google.writes == 0);
    s.types(0, B2, "12");
    assert_eq!(s.sends(&mut google), done(0, 0));
}

#[test]
fn a_move_is_described_in_the_way_google_counts() {
    // As in its reference: the place is counted while the rows are still where they come from.
    let sheet = tab(5, "Plan", &[&["0"], &["1"], &["2"], &["3"], &["4"], &["5"]]);
    for (block, to, shows, wants) in [
        ([1, 2], 4, "0 3 4 5 1 2", [1, 3, 6]),
        ([4, 5], 1, "0 4 5 1 2 3", [4, 6, 1]),
    ] {
        let (mut s, google) = Canvas::linked(std::slice::from_ref(&sheet));
        s.moves(0, false, block, to);
        assert_eq!(s.column(0, 0).join(" "), shows);
        let turns = s.project().google_turns();
        let requests = order::requests(&turns, &book(1, &google.sheets)).unwrap();
        let [first, end, before] = wants;
        let source =
            json!({"sheetId": 5, "dimension": "ROWS", "startIndex": first, "endIndex": end});
        let wanted = json!({"moveDimension": {"source": source, "destinationIndex": before}});
        assert_eq!(requests, [wanted]);
    }
}
