use super::*;
use crate::canvas::google::{Auto, Link, Tab, live, live::Step};
use crate::canvas::{moving::Order, names};
use crate::engine::HAlign;
use std::collections::BTreeSet;
use std::time::{Duration, Instant};
use uuid::Uuid;

#[path = "order_tests.rs"]
mod order_tests;

#[test]
fn cell_borders_stay_local_through_other_google_format_changes() {
    let source = tab(0, "Work", &[&["12"]]);
    let (mut s, mut google) = Canvas::linked(&[source]);
    s.project_mut().active = (0, Pos::new(0, 0));
    s.act("border:all", &mut Tx::default());
    let before = s.project().style().borders;
    assert!(before.iter().all(Option::is_some));
    assert_eq!(s.sends(&mut google), done(0, 0));
    s.act("bold", &mut Tx::default());
    assert_eq!(s.sends(&mut google), done(1, 0));
    assert_eq!(s.project().style().borders, before);
    s.types(0, Pos::new(0, 0), "13");
    s.google_compare(&[], &mut Tx::default());
    s.google_take(0..1, &mut Tx::default());
    assert_eq!(s.project().tables[0].sheet.input(A1), "12");
    assert_eq!(s.project().style().borders, before);
    let mut s = Canvas::imports(&[tab(0, "Work", &[&["Name"], &["12"]])]);
    s.project_mut().active = (0, A2);
    s.act("border:all", &mut Tx::default());
    s.arrives(2, &[tab(0, "Work", &[&["Name"]])]).unwrap();
    assert_eq!(s.cell(0, A2), "");
    assert!(
        s.project().tables[0]
            .sheet
            .style(A2)
            .borders
            .iter()
            .all(Option::is_some)
    );
}

#[test]
fn duration_number_formats_send_existing_elapsed_patterns_to_google() {
    let source = tab(0, "Work", &[&["0.04513888888888889"]]);
    let (mut s, mut google) = Canvas::linked(&[source]);
    s.project_mut().active = (0, Pos::new(0, 0));
    s.duration("duration", &mut Tx::default());
    s.duration("duration:units", &mut Tx::default());
    assert_eq!(s.project().results.display(0, Pos::new(0, 0)), "1h 5m");
    assert_eq!(s.sends(&mut google), done(1, 0));
    assert_eq!(
        google.cell(0, 0, 0)["userEnteredFormat"]["numberFormat"]["pattern"],
        "[h]\"h \"m\"m\""
    );
    assert_eq!(s.sends(&mut google), done(0, 0));
    assert_eq!(
        s.project().results.value(0, Pos::new(0, 0)),
        crate::engine::Value::Num(65.0 / 1440.0)
    );
}

#[test]
fn custom_number_formats_edit_imported_google_patterns_and_send_them() {
    let mut source = tab(0, "Sales", &[&["12.345"]]);
    source["data"][0]["rowData"][0]["values"][0]["userEnteredFormat"]["numberFormat"] =
        json!({"type":"NUMBER","pattern":"0.0 \"kg\""});
    let (mut s, mut google) = Canvas::linked(&[source]);
    s.project_mut().active = (0, Pos::new(0, 0));
    s.begin_custom_format(&mut Tx::default());
    assert_eq!(s.custom_format.as_ref().unwrap().text.text, "0.0 \"kg\"");
    s.custom_format.as_mut().unwrap().text = rune::TextEdit::new("0.00 \"kg\"");
    s.end_custom_format(true, &mut Tx::default());
    assert_eq!(s.project().results.display(0, Pos::new(0, 0)), "12.35 kg");
    assert_eq!(s.sends(&mut google), done(1, 0));
    assert_eq!(
        google.cell(0, 0, 0)["userEnteredFormat"]["numberFormat"]["pattern"],
        "0.00 \"kg\""
    );
    assert_eq!(s.sends(&mut google), done(0, 0));
    let mut source = tab(0, "Rates", &[&["0.125"]]);
    source["data"][0]["rowData"][0]["values"][0]["userEnteredFormat"]["numberFormat"] =
        json!({"type":"PERCENT","pattern":"0.00%"});
    let (mut s, _) = Canvas::linked(&[source]);
    s.project_mut().active = (0, Pos::new(0, 0));
    s.begin_custom_format(&mut Tx::default());
    assert_eq!(s.custom_format.as_ref().unwrap().text.text, "0.00%");
    s.custom_format.as_mut().unwrap().text = rune::TextEdit::new("0.00% \"Annual\"");
    s.end_custom_format(true, &mut Tx::default());
    assert_eq!(
        s.project().results.display(0, Pos::new(0, 0)),
        "12.50% Annual"
    );
}

#[test]
fn numeral_system_formats_stay_local_while_google_values_and_looks_update() {
    let mut source = tab(0, "Sales", &[&["255", "-10", "=A1"]]);
    source["data"][0]["rowData"][0]["values"][0]["userEnteredFormat"]["numberFormat"] =
        json!({"type":"NUMBER","pattern":"0000"});
    let (mut s, mut google) = Canvas::linked(&[source]);
    let format = crate::engine::numeral::Numeral::new(16, 4, true)
        .unwrap()
        .format();
    s.project_mut().tables[0]
        .sheet
        .restyle(Rect::new(Pos::new(0, 0), Pos::new(1, 0)), |st| {
            st.format = format
        });
    s.project_mut().recalculate();
    s.project_mut().active = (0, Pos::new(0, 0));
    s.format("bold", &mut Tx::default());
    assert_eq!(s.sends(&mut google), done(1, 0));
    assert_eq!(
        google.cell(0, 0, 0)["userEnteredFormat"]["numberFormat"]["pattern"],
        "0000"
    );
    google.types(0, 0, 0, 256.0);
    google.cell(0, 1, 0)["userEnteredFormat"]["textFormat"]["bold"] = true.into();
    s.google_merge(
        &book(google.version, &google.sheets),
        None,
        &mut Tx::default(),
    )
    .unwrap();
    let p = s.project();
    assert_eq!(
        p.results.value(0, Pos::new(0, 0)),
        crate::engine::Value::Num(256.0)
    );
    assert_eq!(p.results.display(0, Pos::new(0, 0)), "0100");
    assert_eq!(p.results.display(0, Pos::new(1, 0)), "FFF6");
    assert_eq!(p.results.display(0, Pos::new(2, 0)), "0100");
    assert!(p.tables[0].sheet.style(Pos::new(1, 0)).bold);
    assert_eq!(s.sends(&mut google), done(0, 0));
}

#[test]
fn fixed_fraction_styles_send_the_same_denominator_and_value() {
    let (mut s, mut google) = Canvas::linked(&[tab(0, "Sales", &[&["16.15", "1.75"]])]);
    for (col, pattern, shown) in [(0, "# ?/10", "16 2/10"), (1, "# ?/16", "1 12/16")] {
        s.project_mut().active = (0, Pos::new(col, 0));
        s.format(&format!("pattern:{pattern}"), &mut Tx::default());
        assert_eq!(s.project().results.display(0, Pos::new(col, 0)), shown);
    }
    assert_eq!(s.sends(&mut google), done(2, 0));
    for (col, pattern) in [(0, "# ?/10"), (1, "# ?/16")] {
        assert_eq!(
            google.cell(0, col, 0)["userEnteredFormat"]["numberFormat"]["pattern"],
            pattern
        );
    }
    assert_eq!(google.value(0, 0, 0)["numberValue"], 16.15);
    assert_eq!(google.value(0, 1, 0)["numberValue"], 1.75);
    let (back, _) = Canvas::linked(&google.sheets);
    assert_eq!(back.project().results.display(0, Pos::new(0, 0)), "16 2/10");
    assert_eq!(back.project().results.display(0, Pos::new(1, 0)), "1 12/16");
    assert_eq!(s.sends(&mut google), done(0, 0));
}

/// A spreadsheet in memory that takes the same requests as Google.
struct Google {
    sheets: Vec<Value>,
    version: u64,
    writes: usize,
    /// What every formula written comes out as.
    shows: Option<f64>,
}

impl Google {
    fn sheet(&mut self, id: i64) -> &mut Value {
        let mut sheets = self.sheets.iter_mut();
        sheets.find(|s| s["properties"]["sheetId"] == id).unwrap()
    }

    fn cell(&mut self, id: i64, col: usize, row: usize) -> &mut Value {
        let rows = self.sheet(id)["data"][0]["rowData"].as_array_mut().unwrap();
        while rows.len() <= row {
            rows.push(json!({"values": []}));
        }
        let cells = rows[row]["values"].as_array_mut().unwrap();
        while cells.len() <= col {
            cells.push(json!({}));
        }
        &mut cells[col]
    }

    fn value(&mut self, id: i64, col: usize, row: usize) -> Value {
        self.cell(id, col, row)["userEnteredValue"].clone()
    }

    /// Someone else types a number.
    fn types(&mut self, id: i64, col: usize, row: usize, n: f64) {
        self.cell(id, col, row)["userEnteredValue"] = json!({ "numberValue": n });
        self.version += 1;
    }

    /// Every field that is named is replaced, or cleared if the data doesn't have it.
    fn fill(&mut self, id: i64, (col, row): (usize, usize), data: &Value, fields: &Value) {
        let cell = self.cell(id, col, row);
        for field in fields.as_str().unwrap().split(',') {
            let path: Vec<_> = field.split('.').collect();
            let new = path.iter().fold(data, |v, key| &v[*key]).clone();
            *path.iter().fold(&mut *cell, |v, key| &mut v[*key]) = new;
        }
    }

    /// Rows or columns go somewhere else with all that is in them. Formulas follow their cells,
    /// also those at the two ends of a range, so that it can cover others than before.
    fn moves(&mut self, id: i64, order: &Order) -> Result<()> {
        const NO: &str = "Google didn’t accept these changes, so nothing was sent.";
        let sheet = self.sheet(id);
        let title = sheet["properties"]["title"].as_str().unwrap().to_owned();
        let key = if order.cols {
            "columnCount"
        } else {
            "rowCount"
        };
        let size = sheet["properties"]["gridProperties"][key].as_u64();
        if size.is_some_and(|size| order.reach().1 as u64 >= size) {
            return Err(NO);
        }
        for area in sheet["merges"].as_array_mut().into_iter().flatten() {
            let edge = |key: &str| area[key].as_u64().unwrap() as u32;
            let cells = Rect::new(
                Pos::new(edge("startColumnIndex"), edge("startRowIndex")),
                Pos::new(edge("endColumnIndex") - 1, edge("endRowIndex") - 1),
            );
            let to = order.whole(cells).ok_or(NO)?;
            *area = json!({
                "startColumnIndex": to.min.col, "endColumnIndex": to.max.col + 1,
                "startRowIndex": to.min.row, "endRowIndex": to.max.row + 1
            });
        }
        let turn = |list: &mut Vec<Value>, blank: Value| {
            let (first, last) = order.reach();
            list.resize(list.len().max(last as usize + 1), blank);
            let old = list.clone();
            for at in first..=last {
                list[order.axis(at) as usize].clone_from(&old[at as usize]);
            }
        };
        let rows = sheet["data"][0]["rowData"].as_array_mut().unwrap();
        if order.cols {
            for row in rows.iter_mut() {
                turn(row["values"].as_array_mut().unwrap(), json!({}));
            }
            if let Some(columns) = sheet["data"][0]["columnMetadata"].as_array_mut() {
                turn(columns, json!({"pixelSize": 100}));
            }
        } else {
            turn(rows, json!({"values": []}));
        }
        for sheet in &mut self.sheets {
            let own = sheet["properties"]["sheetId"] == id;
            let rows = sheet["data"][0]["rowData"].as_array_mut().unwrap();
            let cells = rows
                .iter_mut()
                .flat_map(|row| row["values"].as_array_mut().unwrap());
            for cell in cells {
                let Some(formula) = cell["userEnteredValue"]["formulaValue"].as_str() else {
                    continue;
                };
                let follow = names::rewrite(&formula.replace('!', "::"), |r| {
                    let mut to = r.reference;
                    if r.name
                        .as_deref()
                        .map_or(own, |name| names::same(name, &title))
                    {
                        let mut ends: Vec<_> = std::iter::once(&mut to.start)
                            .chain(&mut to.end)
                            .filter_map(|c| {
                                if order.cols {
                                    c.col.as_mut()
                                } else {
                                    c.row.as_mut()
                                }
                            })
                            .collect();
                        ends.iter_mut().for_each(|end| end.at = order.axis(end.at));
                        if let [a, b] = &mut ends[..]
                            && a.at > b.at
                        {
                            std::mem::swap(&mut a.at, &mut b.at);
                        }
                    }
                    Some(to)
                });
                let follow = follow.replace("::", "!");
                cell["userEnteredValue"] = json!({ "formulaValue": follow });
            }
        }
        Ok(())
    }

    /// All of it, or nothing.
    fn write(&mut self, body: &Value) -> Result<()> {
        let before = self.sheets.clone();
        let done = self.apply(body);
        if done.is_err() {
            self.sheets = before;
        }
        done
    }

    fn apply(&mut self, body: &Value) -> Result<()> {
        self.version += 1;
        self.writes += 1;
        let shows = self.shows;
        for request in body["requests"].as_array().unwrap() {
            if let Some(request) = request.get("moveDimension") {
                let source = &request["source"];
                let number = |v: &Value| v.as_u64().unwrap() as u32;
                let (first, end) = (number(&source["startIndex"]), number(&source["endIndex"]));
                let to = number(&request["destinationIndex"]);
                assert!(!(first..=end).contains(&to), "{request}");
                let order = Order {
                    cols: source["dimension"] == "COLUMNS",
                    block: [first, end - 1],
                    to: if to > first { to + first - end } else { to },
                };
                self.moves(source["sheetId"].as_i64().unwrap(), &order)?;
                continue;
            }
            if let Some(more) = request.get("appendDimension") {
                let rows = more["dimension"] == "ROWS";
                let key = if rows { "rowCount" } else { "columnCount" };
                let sheet = self.sheet(more["sheetId"].as_i64().unwrap());
                let size = &mut sheet["properties"]["gridProperties"][key];
                *size = (size.as_u64().unwrap() + more["length"].as_u64().unwrap()).into();
                continue;
            }
            if let Some(tab) = request.get("addSheet") {
                let mut sheet = json!({"data": [{"rowData": []}]});
                sheet["properties"] = tab["properties"].clone();
                sheet["properties"]["sheetType"] = json!("GRID");
                let title = &tab["properties"]["title"];
                if self
                    .sheets
                    .iter()
                    .any(|s| s["properties"]["title"] == *title)
                {
                    return Err("Google didn’t accept these changes, so nothing was sent.");
                }
                self.sheets.push(sheet);
                continue;
            }
            if let Some(size) = request.get("updateDimensionProperties") {
                let sheet = self.sheet(size["range"]["sheetId"].as_i64().unwrap());
                let col = size["range"]["startIndex"].as_u64().unwrap() as usize;
                let columns = &mut sheet["data"][0]["columnMetadata"];
                if columns.is_null() {
                    *columns = json!([]);
                }
                let columns = columns.as_array_mut().unwrap();
                while columns.len() <= col {
                    columns.push(json!({"pixelSize": 100}));
                }
                columns[col] = size["properties"].clone();
                continue;
            }
            if let Some(repeat) = request.get("repeatCell") {
                let range = |key: &str| repeat["range"][key].as_u64().unwrap() as usize;
                let id = repeat["range"]["sheetId"].as_i64().unwrap();
                for row in range("startRowIndex")..range("endRowIndex") {
                    for col in range("startColumnIndex")..range("endColumnIndex") {
                        self.fill(id, (col, row), &repeat["cell"], &repeat["fields"]);
                    }
                }
                continue;
            }
            let update = &request["updateCells"];
            let start = |key: &str| update["start"][key].as_u64().unwrap() as usize;
            let id = update["start"]["sheetId"].as_i64().unwrap();
            let data = &update["rows"][0]["values"][0];
            let at = (start("columnIndex"), start("rowIndex"));
            self.fill(id, at, data, &update["fields"]);
            let cell = self.cell(id, at.0, at.1);
            if let Some(n) = shows.filter(|_| !cell["userEnteredValue"]["formulaValue"].is_null()) {
                cell["effectiveValue"] = json!({ "numberValue": n });
            }
        }
        Ok(())
    }
}

impl Canvas {
    fn linked(sheets: &[Value]) -> (Self, Google) {
        let sheets = sheets.to_vec();
        let (version, writes) = (1, 0);
        let google = Google {
            sheets,
            version,
            writes,
            shows: None,
        };
        (Self::imports(&google.sheets), google)
    }

    /// Sends to the spreadsheet in memory, as the worker does with the real one.
    fn sends(&mut self, google: &mut Google) -> Result<Sent> {
        let out = self.project().google_outgoing().unwrap();
        let google = std::cell::RefCell::new(google);
        let read = || {
            let google = google.borrow();
            Ok(book(google.version, &google.sheets))
        };
        let (import, sent) = send::send(&out, read, |body| google.borrow_mut().write(body))?;
        self.google_merge(&import, Some(sent), &mut Tx::default())?;
        Ok(sent)
    }

    fn listed(&self) -> usize {
        self.project().google_differences(&[]).len()
    }

    fn message(&self) -> &str {
        &self.said.as_ref().unwrap().message
    }
}

const STALE: Result<Sent> = Ok(Sent::Stale);

#[test]
fn a_sort_never_sends_half_of_a_row_that_google_calculates() {
    let mut sheet = sales("12", "30");
    let cell = &mut sheet["data"][0]["rowData"][1]["values"][0];
    cell["userEnteredValue"] = json!({"formulaValue": "=GOOGLEFINANCE()"});
    cell["effectiveValue"] = json!({"numberValue": 150});
    let (mut s, google) = Canvas::linked(&[sheet]);
    let before = s.project().tables[0].clone();
    let p = s.project_mut();
    (p.active, p.far) = ((0, Pos::new(0, 2)), Some(Pos::new(1, 2)));
    s.command("sort-down:1", &mut Tx::default());
    assert!(s.notice.unwrap().contains("Google Sheets"));
    assert!(s.project().tables[0].same(&before));
    assert_eq!(google.writes, 0);
}

const fn done(sent: usize, calculated: usize) -> Result<Sent> {
    let (differ, turned) = (0, 0);
    Ok(Sent::Done {
        sent,
        calculated,
        differ,
        turned,
    })
}

#[test]
fn edits_reach_google_in_its_own_terms_and_both_sides_agree_afterwards() {
    let costs = tab(7, "Bob's costs", &[&["5"]]);
    let (mut s, mut google) = Canvas::linked(&[sales("12", "30"), costs]);
    s.renaming = Some(Rename::Table(1));
    s.title = TextEdit::new("Spending");
    s.end_rename(true);
    let t = &mut s.project_mut().tables[0];
    t.cols = 4;
    t.sheet
        .restyle(Rect::cell(A2), |style| style.format = Format::Text);
    let typed = [
        (0, 1, "007"),
        (1, 1, "$15.5"),
        (1, 2, ""),
        (2, 0, r#"= Spending :: A1*2&"Spending::A1""#),
        (2, 1, "12.5%"),
        (2, 2, "2026-03-01"),
        (2, 3, "true"),
        (3, 0, "Notes"),
        (3, 1, "'42"),
        (3, 2, r#"=CONCAT(A1,"!")"#),
    ];
    for (c, r, input) in typed {
        s.types(0, Pos::new(c, r), input);
    }
    assert_eq!(s.sends(&mut google), done(10, 0));
    assert_eq!(s.listed(), 0);
    let formula = r#"= 'Bob''s costs'!A1*2&"Spending::A1""#;
    assert_eq!(google.value(0, 2, 0), json!({ "formulaValue": formula }));
    assert_eq!(google.value(0, 0, 1), json!({"stringValue": "007"}));
    assert_eq!(google.value(0, 3, 1), json!({"stringValue": "42"}));
    assert_eq!(google.value(0, 1, 1), json!({"numberValue": 15.5}));
    assert!(google.value(0, 1, 2).is_null());

    // Nothing is left to send, and the next update finds nothing new.
    let before = Snapshot::capture(s.project());
    assert_eq!(s.sends(&mut google), done(0, 0));
    assert_eq!(google.writes, 1);
    s.arrives(3, &google.sheets).unwrap();
    assert_eq!(Snapshot::capture(s.project()), before);
    // A number typed over 12.5% there still has one decimal, and so it does here.
    google.types(0, 2, 1, 0.3);
    s.arrives(4, &google.sheets).unwrap();
    assert_eq!(s.listed(), 0);
}

#[test]
fn nothing_is_written_over_an_edit_this_canvas_has_not_seen() {
    let (mut s, mut google) = Canvas::linked(&[sales("12", "30"), summary("1")]);
    s.types(0, B2, "15");
    s.types(1, A1, "2");
    google.types(0, 1, 2, 31.0);
    assert_eq!(s.sends(&mut google), STALE);
    assert_eq!((s.cell(0, B2), s.cell(0, B3)), ("15", "31"));
    assert!(s.message().contains("nothing was sent"));
    assert_eq!(s.google.review.as_ref().unwrap().len(), 2);
    // Another number format or a new tab stops it too.
    let format = json!({"numberFormat": {"type": "PERCENT", "pattern": "0%"}});
    google.cell(0, 1, 1)["userEnteredFormat"] = format;
    google.version += 1;
    assert_eq!(s.sends(&mut google), STALE);
    google.sheets.push(tab(11, "New", &[&["1"]]));
    google.version += 1;
    assert_eq!(s.sends(&mut google), STALE);
    assert_eq!(google.writes, 0);
    assert_eq!(s.sends(&mut google), done(2, 0));
    assert_eq!((google.writes, s.agreed().1), (1, false));
}

#[test]
fn what_google_calculates_or_could_not_stays_as_it_is() {
    let mut sheet = tab(0, "Sales", &[&["1", "2"], &["=GOOGLEFINANCE()", "4"]]);
    let price = &mut sheet["data"][0]["rowData"][1]["values"][0];
    price["effectiveValue"] = json!({"numberValue": 150});
    let (mut s, mut google) = Canvas::linked(&[sheet, summary("1")]);
    s.add_table(&mut Tx::default());
    s.types(0, A1, "=Table1::A1");
    s.types(0, A2, "99");
    s.types(0, B2, "5");
    s.types(0, B3, r#"=IF(TRUE,concat("a","b","c"),1)"#);
    // A table deleted here no longer follows its tab, so edits to that don't matter.
    s.project_mut().selected = vec![1];
    s.delete_tables(&mut Tx::default());
    google.types(9, 0, 0, 5.0);
    // The price moves by itself, which isn't an edit to stop for either.
    google.cell(0, 0, 1)["effectiveValue"] = json!({"numberValue": 151});
    assert_eq!(s.sends(&mut google), done(1, 1));
    let message = "Sent 1 cell to Google Sheets. Skipped 1 cell that Google calculates.";
    assert_eq!(s.message(), message);
    assert_eq!(google.value(0, 0, 0), json!({"numberValue": 1.0}));
    let price = json!({"formulaValue": "=GOOGLEFINANCE()"});
    assert_eq!(google.value(0, 0, 1), price);
    assert_eq!(google.value(9, 0, 0), json!({"numberValue": 5.0}));
    assert_eq!(s.listed(), 3);
}

#[test]
fn a_formula_google_calculates_differently_is_reported_and_listed() {
    let (mut s, mut google) = Canvas::linked(&[sales("12", "30")]);
    google.shows = Some(41.0);
    s.types(0, B2, "=SUM(2,3)");
    let differ = Sent::Done {
        sent: 0,
        calculated: 0,
        differ: 1,
        turned: 0,
    };
    assert_eq!(s.sends(&mut google), Ok(differ));
    let said = "Sent 1 cell to Google Sheets. Google shows another result for 1 formula.";
    assert_eq!(s.message(), said);
    assert_eq!(s.cell(0, B2), "=SUM(2,3)");
    let review = s.google.review.as_ref().unwrap();
    assert!(review.len() == 1 && review[0].at == B2 && review[0].calculated);
    // One that agrees is simply sent.
    google.shows = Some(5.0);
    s.types(0, B3, "=SUM(2,3)");
    assert_eq!(s.sends(&mut google), done(1, 1));
}

#[test]
fn a_grid_grows_for_what_is_written_and_read_and_a_failed_send_keeps_every_edit() {
    let mut sheets = [sales("12", "30"), summary("1")];
    let size = |cols: u32, rows: u32| json!({"rowCount": rows, "columnCount": cols});
    sheets[0]["properties"]["gridProperties"] = size(2, 5);
    sheets[1]["properties"]["gridProperties"] = size(1, 1);
    let (mut s, mut google) = Canvas::linked(&sheets);
    s.project_mut().tables[0].rows = 9;
    s.types(0, Pos::new(0, 8), "=SUM(Summary::C:C, Summary::A3)");
    let out = s.project().google_outgoing().unwrap();
    let read = || Ok(book(1, &google.sheets));
    let failed = send::send(&out, read, |_| Err(send::UNSURE));
    assert_eq!(failed.err(), Some(send::UNSURE));
    assert_eq!((s.listed(), s.agreed()), (1, (1, true)));

    assert_eq!(s.sends(&mut google), done(1, 0));
    let mut grid = |id| google.sheet(id)["properties"]["gridProperties"].clone();
    assert_eq!([grid(0), grid(9)], [size(2, 9), size(3, 3)]);
    // An emptied last row stays here, though Google's copy now ends before it.
    s.types(0, Pos::new(0, 8), "");
    assert_eq!(s.sends(&mut google), done(1, 0));
    assert_eq!((s.project().tables[0].rows, s.agreed()), (9, (3, true)));
    // A new tab arrives with room to type in, and keeps it too.
    google.sheets.push(tab(11, "New", &[]));
    google.version += 1;
    s.arrives(google.version, &google.sheets).unwrap();
    let rows = s.project().tables[2].rows;
    s.types(2, A1, "hello");
    assert_eq!(s.sends(&mut google), done(1, 0));
    assert_eq!(s.project().tables[2].rows, rows);
}

#[test]
fn return_never_sends_and_the_sheet_stays_until_a_send_is_over() {
    let mut rt = build().headless_runtime((740.0, 440.0), rune::Env::new(false, 2.0));
    rt.frame(0.1);
    rt.update(|s, tx| s.google_import(book(1, &[sales("12", "30")]), tx).unwrap());
    for click in [false, true] {
        rt.update(|s, tx| s.google_compare(&[], tx));
        rt.frame(0.1);
        assert_eq!(rt.find("google-send").is_some(), click);
        rt.update(|s, tx| {
            s.types(0, B2, "15");
            s.google_compare(&[], tx);
        });
        rt.frame(0.1);
        match click {
            true => _ = rt.click("google-send"),
            false => _ = rt.key(rune::Key::Enter.into()),
        }
        rt.frame(0.1);
        assert_eq!(rt.state.google.error, click.then_some(PREVIEW));
        assert_eq!(rt.state.google.open, click);
    }
    rt.update(|s, _| s.google.busy = Some(Action::Send));
    rt.frame(0.1);
    assert!(rt.find("google-cancel").is_none());
    rt.key(rune::Key::Escape.into());
    rt.frame(0.1);
    assert!(rt.state.google.open);
}

#[test]
fn a_cell_someone_replaces_right_after_a_send_is_not_counted_as_sent() {
    let (mut s, google) = Canvas::linked(&[sales("12", "30")]);
    s.types(0, B2, "15");
    let out = s.project().google_outgoing().unwrap();
    let google = std::cell::RefCell::new(google);
    let read = || {
        let google = google.borrow();
        Ok(book(google.version, &google.sheets))
    };
    let write = |body: &Value| {
        let mut google = google.borrow_mut();
        google.write(body)?;
        let entered = json!({"formulaValue": "=GOOGLEFINANCE(\"X\")"});
        let shown = json!({"numberValue": 3});
        *google.cell(0, 1, 1) = json!({"userEnteredValue": entered, "effectiveValue": shown});
        Ok(())
    };
    let sent = send::send(&out, read, write).map(|(_, sent)| sent);
    assert_eq!(sent, done(0, 0));
}

#[test]
fn a_number_looks_like_in_google_and_more_decimals_keep_its_currency() {
    let cell = |value: f64, kind: &str, pattern: &str| {
        let format = json!({"numberFormat": {"type": kind, "pattern": pattern}});
        json!({"userEnteredValue": {"numberValue": value}, "userEnteredFormat": format})
    };
    let cells = [
        (cell(4.5, "CURRENCY", "[$€-407]#,##0.00"), "€4.50"),
        (
            cell(-4.5, "CURRENCY", "\"$\"#,##0.00_);(\"$\"#,##0.00)"),
            "($4.50)",
        ),
        (cell(2026.0, "NUMBER", "0"), "2026"),
        (cell(1234.5, "NUMBER", "#,##0.0"), "1,234.5"),
        (cell(46_090.0, "DATE", "yyyy-mm-dd"), "2026-03-09"),
        (cell(0.75, "TIME", "h:mm am/pm"), "6:00 PM"),
        (cell(0.75, "TIME", ""), "6:00:00 PM"),
        (cell(0.75, "TIME", "hh:mm:ss.000"), "18:00:00.000"),
    ];
    let rows: Vec<_> = cells
        .iter()
        .map(|(cell, _)| json!({"values": [cell]}))
        .collect();
    let mut sheet = tab(0, "Sales", &[&["1"]]);
    sheet["data"][0]["rowData"] = rows.into();
    let (mut s, mut google) = Canvas::linked(&[sheet]);
    let at = |row: usize| Pos::new(0, row as u32);
    for (row, (_, shown)) in cells.iter().enumerate() {
        assert_eq!(s.project().results.display(0, at(row)), *shown);
    }

    s.project_mut().active = (0, at(0));
    s.format("more-decimals", &mut Tx::default());
    s.project_mut().active = (0, at(4));
    s.format("pattern:h:mm am/pm", &mut Tx::default());
    s.project_mut().active = (0, at(2));
    s.format("more-decimals", &mut Tx::default());
    // One of this app's own formats that Google sees as a common one.
    s.project_mut().active = (0, at(3));
    s.format("pattern:\"$\"#,##0", &mut Tx::default());
    assert_eq!(s.project().results.display(0, at(0)), "€4.500");
    assert_eq!(s.sends(&mut google), done(4, 0));
    let mut held = |row| {
        let format = &google.cell(0, 0, row)["userEnteredFormat"]["numberFormat"];
        [&format["type"], &format["pattern"]].map(|v| v.as_str().unwrap().to_owned())
    };
    assert_eq!(held(0), ["CURRENCY", "[$€-407]#,##0.000"]);
    assert_eq!(held(4), ["TIME", "h:mm am/pm"]);
    assert_eq!(held(2), ["NUMBER", "0.0"]);
    assert_eq!(held(3), ["CURRENCY", "\"$\"#,##0"]);
    // A format that was chosen stays, also for what reads a percentage.
    s.types(0, at(1), "50%");
    s.types(0, at(2), "=A2");
    assert_eq!(s.project().results.display(0, at(2)), "0.5");
    assert_eq!(s.sends(&mut google), done(2, 0));
    // Nothing is left to send, also after the canvas was saved and opened again.
    let saved = serde_json::to_string(&s.project().tables[0].sheet.style(at(4))).unwrap();
    let read: crate::engine::Style = serde_json::from_str(&saved).unwrap();
    assert_eq!(read, s.project().tables[0].sheet.style(at(4)));
    assert_eq!(s.listed(), 0);
}

#[test]
fn scientific_and_fraction_formats_send_and_read_back_unchanged() {
    let (mut s, mut google) = Canvas::linked(&[tab(0, "Sales", &[&["1.75", "12345"]])]);
    let at = Pos::new(0, 0);
    s.project_mut().active = (0, at);
    s.format("fraction", &mut Tx::default());
    s.project_mut().tables[0]
        .sheet
        .restyle(Rect::cell(at), |st| st.decimals = Some(2));
    s.project_mut().active = (0, Pos::new(1, 0));
    s.format("pattern:0.00E+00", &mut Tx::default());
    s.format("more-decimals", &mut Tx::default());
    assert_eq!(s.sends(&mut google), done(2, 0));
    for (col, kind, pattern) in [(0, "NUMBER", "# ?/?"), (1, "SCIENTIFIC", "0.000E+00")] {
        let held = &google.cell(0, col, 0)["userEnteredFormat"]["numberFormat"];
        assert_eq!(held["type"], kind);
        assert_eq!(held["pattern"], pattern);
    }
    assert_eq!(s.sends(&mut google), done(0, 0));
    let (back, _) = Canvas::linked(&google.sheets);
    assert_eq!(back.project().results.display(0, at), "1 3/4");
    assert_eq!(
        back.project().results.display(0, Pos::new(1, 0)),
        "1.235E+04"
    );

    let (mut s, mut google) = Canvas::linked(&[tab(0, "Sales", &[&["2", "=C1", "1.75"]])]);
    let (b, c) = (Pos::new(1, 0), Pos::new(2, 0));
    for (format, shown) in [("fraction", "1 3/4"), ("pattern:0.00E+00", "1.75E+00")] {
        s.project_mut().active = (0, c);
        s.project_mut().far = None;
        s.format(format, &mut Tx::default());
        s.project_mut().active = (0, at);
        s.project_mut().far = Some(b);
        s.format("more-decimals", &mut Tx::default());
        let style = s.project().tables[0].sheet.style(b);
        if format == "fraction" {
            assert_eq!(style.decimals, None);
            assert_eq!(s.project().results.display(0, b), shown);
        } else {
            assert!(matches!(style.format, Format::Custom(_)));
        }
        assert!(s.sends(&mut google).is_ok());
        let (back, _) = Canvas::linked(&google.sheets);
        assert_eq!(
            back.project().results.display(0, b),
            s.project().results.display(0, b)
        );
        assert_eq!(s.sends(&mut google), done(0, 0));
    }
    let (mut s, mut google) = Canvas::linked(&[tab(0, "Sales", &[&["1.75", "=A1"]])]);
    s.project_mut().active = (0, b);
    s.format("fewer-decimals", &mut Tx::default());
    s.project_mut().active = (0, at);
    s.format("fraction", &mut Tx::default());
    assert!(s.sends(&mut google).is_ok());
    let (back, _) = Canvas::linked(&google.sheets);
    assert_eq!(back.project().results.display(0, b), "1 3/4");
    assert_eq!(s.sends(&mut google), done(0, 0));
}

#[test]
fn fx9_sharing_inherited_formats_does_not_make_them_explicit_here() {
    for (format, pattern) in [("fraction", "# ?/?"), ("pattern:0.00E+00", "0.000E+00")] {
        let (mut s, mut google) = Canvas::linked(&[tab(0, "Sales", &[&["1.75", "=A1"]])]);
        let at = Pos::new(1, 0);
        s.project_mut().tables[0]
            .sheet
            .restyle(Rect::cell(at), |style| style.decimals = Some(3));
        s.project_mut().active = (0, A1);
        s.format(format, &mut Tx::default());
        google.cell(0, 1, 0)["userEnteredFormat"]["textFormat"]["bold"] = json!(true);
        google.version += 1;
        s.arrives(google.version, &google.sheets).unwrap();
        assert_eq!(s.sends(&mut google), done(2, 0));
        assert_eq!(
            google.cell(0, 1, 0)["userEnteredFormat"]["numberFormat"]["pattern"],
            pattern
        );
        let style = s.project().tables[0].sheet.style(at);
        assert_eq!((style.format, style.decimals), (Format::Auto, Some(3)));
        assert!(style.bold);
        assert_eq!(s.listed(), 0);
        assert_eq!(s.sends(&mut google), done(0, 0));
    }
}

#[test]
fn fx9_google_value_replacements_keep_the_merged_number_format() {
    for format in ["fraction", "pattern:0.00E+00"] {
        let (mut s, mut google) = Canvas::linked(&[tab(0, "Sales", &[&["1.75", "=A1"]])]);
        let at = Pos::new(1, 0);
        s.project_mut().active = (0, at);
        s.format("fewer-decimals", &mut Tx::default());
        s.format("fewer-decimals", &mut Tx::default());
        s.project_mut().active = (0, A1);
        s.format(format, &mut Tx::default());
        assert_eq!(s.sends(&mut google), done(2, 0));
        let shown = s.project().results.display(0, at);
        google.types(0, 1, 0, 1.75);
        s.arrives(google.version, &google.sheets).unwrap();
        assert_eq!(s.cell(0, at), "1.75");
        assert_eq!(s.project().results.display(0, at), shown);
        assert_ne!(s.project().tables[0].sheet.style(at).format, Format::Auto);
        assert_eq!(s.listed(), 0);
        assert_eq!(s.sends(&mut google), done(0, 0));
    }
}

#[test]
fn checkboxes_and_choices_come_from_google_and_go_there() {
    let mut sheet = sales("12", "30");
    let dollars = json!({"type": "CURRENCY", "pattern": "\"$\"#,##0.00"});
    sheet["data"][0]["rowData"][1]["values"][1]["userEnteredFormat"]["numberFormat"] = dollars;
    let choices = json!([{"userEnteredValue": "Open"}, {"userEnteredValue": "Done"}]);
    let row = &mut sheet["data"][0]["rowData"][0]["values"];
    row.as_array_mut().unwrap().extend([
        json!({
            "userEnteredValue": {"boolValue": false},
            "dataValidation": {"condition": {"type": "BOOLEAN"}}
        }),
        json!({
            "userEnteredValue": {"stringValue": "Open"},
            "dataValidation": {"condition": {"type": "ONE_OF_LIST", "values": choices}}
        }),
    ]);
    let before = sheet.clone();
    let (mut s, mut google) = Canvas::linked(&[sheet]);
    let format = |s: &Canvas, at| s.project().tables[0].sheet.style(at).format;
    let (check, menu) = (Pos::new(2, 0), Pos::new(3, 0));
    let list = Format::Menu(crate::engine::pattern::Pattern::new("Open\nDone"));
    assert_eq!(
        (format(&s, check), format(&s, menu)),
        (Format::Checkbox, list)
    );
    s.types(0, check, "TRUE");
    s.types(0, menu, "Done");
    // A new checkbox, stars that Google doesn't have, and a list that goes away.
    let t = &mut s.project_mut().tables[0];
    t.sheet.enter(A2, "FALSE");
    t.sheet
        .restyle(Rect::cell(A2), |style| style.format = Format::Checkbox);
    t.sheet
        .restyle(Rect::cell(B2), |style| style.format = Format::Rating);
    t.sheet
        .restyle(Rect::cell(menu), |style| style.format = Format::Auto);
    assert_eq!(s.sends(&mut google), done(3, 0));
    assert_eq!(google.value(0, 2, 0), json!({"boolValue": true}));
    let rule = |google: &mut Google, col, row| google.cell(0, col, row)["dataValidation"].clone();
    assert_eq!(rule(&mut google, 0, 1)["condition"]["type"], "BOOLEAN");
    assert!(rule(&mut google, 3, 0).is_null());
    assert_eq!(s.listed(), 0);
    // A new number there keeps its stars here.
    google.types(0, 1, 1, 4.0);
    s.arrives(9, &google.sheets).unwrap();
    assert_eq!((s.cell(0, B2), format(&s, B2)), ("4", Format::Rating));
    // Text or a list there takes the place of the stars, and stays there.
    let choices = json!([{"userEnteredValue": "4"}, {"userEnteredValue": "5"}]);
    let list = json!({"condition": {"type": "ONE_OF_LIST", "values": choices}});
    google.types(0, 1, 1, 5.0);
    google.cell(0, 1, 1)["dataValidation"] = list.clone();
    s.arrives(10, &google.sheets).unwrap();
    assert!(matches!(format(&s, B2), Format::Menu(_)));
    assert_eq!((s.listed(), rule(&mut google, 1, 1)), (0, list.clone()));
    // Also if the stars weren't known to both sides yet, on a cell with a currency.
    let (mut other, _) = Canvas::linked(&[before]);
    let t = &mut other.project_mut().tables[0];
    t.sheet
        .restyle(Rect::cell(B2), |style| style.format = Format::Rating);
    other.arrives(2, &google.sheets).unwrap();
    assert!(matches!(format(&other, B2), Format::Menu(_)));
    let changes = other.project().google_outgoing().unwrap().changes;
    assert!(changes.is_empty(), "{}", changes.len());
    let t = &mut s.project_mut().tables[0];
    t.sheet
        .restyle(Rect::cell(B3), |style| style.format = Format::Rating);
    google.cell(0, 1, 2)["userEnteredValue"] = json!({"stringValue": "007"});
    s.arrives(11, &google.sheets).unwrap();
    assert_eq!(
        (s.project().results.display(0, B3), s.listed()),
        ("007".into(), 0)
    );
}

#[test]
fn a_new_value_leaves_what_a_cell_accepts_alone_and_a_new_list_keeps_its_hint() {
    let mut sheet = tab(0, "Tasks", &[&["Open", "", "x"], &["Open", "5", "x"]]);
    let list = |choices: &[&str]| {
        let values: Vec<_> = choices
            .iter()
            .map(|c| json!({"userEnteredValue": c}))
            .collect();
        json!({"condition": {"type": "ONE_OF_LIST", "values": values},
            "inputMessage": "Pick one", "strict": true, "showCustomUi": true})
    };
    let range =
        json!({"condition": {"type": "ONE_OF_RANGE", "values": [{"userEnteredValue": "=C1:C2"}]}});
    let rows = &mut sheet["data"][0]["rowData"];
    rows[0]["values"][0]["dataValidation"] = list(&["Open", "007"]);
    rows[1]["values"][0]["dataValidation"] = list(&["Open", "Done"]);
    rows[1]["values"][1]["dataValidation"] = range.clone();
    let (mut s, mut google) = Canvas::linked(&[sheet]);
    let accepts = |google: &mut Google, c, r| google.cell(0, c, r)["dataValidation"].clone();
    s.types(0, A1, "007");
    s.types(0, B2, "6");
    assert_eq!(s.sends(&mut google), done(2, 0));
    assert_eq!(google.value(0, 0, 0), json!({"stringValue": "007"}));
    assert_eq!(accepts(&mut google, 0, 0), list(&["Open", "007"]));
    assert_eq!(accepts(&mut google, 1, 1), range);
    assert_eq!(s.listed(), 0);

    let menu = |list: &str| Format::Menu(crate::engine::pattern::Pattern::new(list));
    let t = &mut s.project_mut().tables[0];
    let mut set = |at, format| {
        t.sheet
            .restyle(Rect::cell(at), |style| style.format = format)
    };
    set(A2, menu("Open\nDone\nLate"));
    // An empty cell gets a list, and one that is emptied loses its own.
    set(Pos::new(1, 0), menu("Yes\nNo"));
    set(A1, Format::Auto);
    s.types(0, A1, "");
    assert_eq!(s.sends(&mut google), done(3, 0));
    assert_eq!(accepts(&mut google, 0, 1), list(&["Open", "Done", "Late"]));
    let new = accepts(&mut google, 1, 0);
    assert_eq!(
        (&new["condition"]["type"], &new["strict"]),
        (&"ONE_OF_LIST".into(), &false.into())
    );
    assert!(accepts(&mut google, 0, 0).is_null());
    assert_eq!(s.listed(), 0);
}

#[test]
fn a_control_on_a_cell_with_a_number_format_is_recognized_once_it_is_sent() {
    let mut sheet = tab(0, "Tasks", &[&["FALSE", "5"]]);
    let rows = &mut sheet["data"][0]["rowData"];
    let number = json!({"numberFormat": {"type": "NUMBER", "pattern": "#,##0.00"}});
    for col in 0..2 {
        rows[0]["values"][col]["userEnteredFormat"] = number.clone();
    }
    rows[0]["values"][1]["formattedValue"] = "5.00".into();
    let (mut s, mut google) = Canvas::linked(&[sheet]);
    let menu = Format::Menu(crate::engine::pattern::Pattern::new("5.00\n6.00"));
    for (col, format) in [(0, Format::Checkbox), (1, menu)] {
        let at = Rect::cell(Pos::new(col, 0));
        let sheet = &mut s.project_mut().tables[0].sheet;
        sheet.restyle(at, |style| (style.format, style.decimals) = (format, None));
    }
    assert_eq!(s.sends(&mut google), done(2, 0));
    assert_eq!(s.listed(), 0);
    for col in 0..2 {
        assert_eq!(google.cell(0, col, 0)["userEnteredFormat"], number);
    }
}

#[test]
fn what_an_empty_cell_or_text_in_a_checkbox_holds_settles_after_sending() {
    let mut sheet = tab(0, "Tasks", &[&["", "x"], &["x", "x"]]);
    let row = &mut sheet["data"][0]["rowData"][0]["values"];
    row[0]["dataValidation"] = json!({"condition": {"type": "BOOLEAN"}});
    row[0]["userEnteredFormat"] =
        json!({"numberFormat": {"type": "NUMBER", "pattern": "#,##0.00"}});
    row[1]["dataValidation"] = json!({"condition": {"type": "BOOLEAN"}});
    let (mut s, mut google) = Canvas::linked(&[sheet]);
    s.types(0, Pos::new(1, 0), "'007");
    let t = &mut s.project_mut().tables[0];
    t.sheet
        .restyle(Rect::cell(A1), |style| style.format = Format::Auto);
    assert_eq!(s.sends(&mut google), done(2, 0));
    assert_eq!(google.value(0, 1, 0), json!({"stringValue": "007"}));
    assert_eq!((s.cell(0, Pos::new(1, 0)), s.listed()), ("'007", 0));

    // Beyond the last value Google wouldn't say it has this one, so it waits for a value.
    let below = Pos::new(0, 3);
    let menu = Format::Menu(crate::engine::pattern::Pattern::new("Yes\nNo"));
    let t = &mut s.project_mut().tables[0];
    t.rows = 5;
    t.sheet
        .restyle(Rect::cell(below), |style| style.format = menu);
    assert_eq!(s.project().google_outgoing().unwrap().changes.len(), 0);
    s.types(0, below, "Yes");
    assert_eq!(s.sends(&mut google), done(1, 0));
    assert_eq!(s.listed(), 0);
}

impl Canvas {
    /// One round of automatic sync, as its worker does it, with whatever someone does meanwhile.
    /// False if there was nothing to do now.
    fn round_with(&mut self, google: &mut Google, meanwhile: impl FnOnce(&mut Self)) -> bool {
        let Step::Go(request) = self.live_step(Instant::now(), &mut Tx::default()) else {
            return false;
        };
        let google = std::cell::RefCell::new(google);
        let read = || {
            let google = google.borrow();
            Ok(book(google.version, &google.sheets))
        };
        let write = |body: &Value| google.borrow_mut().write(body);
        let news = live::round(&request, || Ok(google.borrow().version), read, write);
        let project = self.project().id;
        meanwhile(self);
        self.live_news(project, news, Instant::now(), &mut Tx::default());
        true
    }

    fn round(&mut self, google: &mut Google) -> bool {
        self.round_with(google, |_| {})
    }

    fn syncs(&mut self, live: Auto) {
        self.set_live(live, &mut Tx::default());
    }

    fn footer(&self) -> Option<&str> {
        self.live_status().map(|(status, _)| status)
    }
}

#[test]
fn automatic_sync_takes_updates_and_only_sends_when_asked_to() {
    let (mut s, mut google) = Canvas::linked(&[sales("12", "30")]);
    s.types(0, B2, "15");
    assert!(!s.round(&mut google));
    assert_eq!(s.footer(), None);

    s.syncs(Auto::Updates);
    assert_eq!(s.footer(), Some("Syncing…"));
    google.types(0, 1, 2, 31.0);
    assert!(s.round(&mut google));
    assert_eq!((s.cell(0, B2), s.cell(0, B3)), ("15", "31"));
    assert_eq!((google.writes, s.footer()), (0, Some("Synced")));

    s.syncs(Auto::Both);
    assert!(s.round(&mut google));
    assert_eq!(google.value(0, 1, 1), json!({"numberValue": 15.0}));
    assert_eq!(s.message(), "Sent 1 cell to Google Sheets.");
    // Then both sides agree and nothing is read or written.
    let agreed = s.agreed();
    assert!(s.round(&mut google));
    assert_eq!((google.writes, s.agreed()), (1, agreed));

    // Nobody is interrupted.
    s.editing = Some(crate::edit::Place::Cell);
    google.types(0, 1, 2, 32.0);
    assert!(!s.round(&mut google));
    s.editing = None;
    s.google.open = true;
    assert!(!s.round(&mut google));
}

#[test]
fn merging_and_unmerging_leave_how_the_covered_cells_look_in_google_alone() {
    let look = json!({
        "textFormat": {"bold": true},
        "horizontalAlignment": "CENTER",
        "backgroundColorStyle": {"rgbColor": {"red": 1.0, "green": 0.95, "blue": 0.8}}
    });
    let rows: &[&[&str]] = &[&["Sales", "", "", ""], &["Pens", "10", "x", "y"]];
    let mut sheet = tab(0, "Sales", rows);
    let title = sheet["data"][0]["rowData"][0]["values"].as_array_mut();
    for cell in title.unwrap() {
        cell["userEnteredFormat"] = look.clone();
    }
    let (mut s, mut google) = Canvas::linked(&[sheet]);
    s.syncs(Auto::Both);
    let act = |s: &mut Canvas, id: &str| {
        let p = s.project_mut();
        (p.active, p.far) = ((0, A1), Some(Pos::new(3, 0)));
        s.act(id, &mut Tx::default());
        s.record();
    };
    let quiet = |s: &mut Canvas, google: &mut Google| {
        assert_eq!((s.listed(), s.agreed().1), (0, false));
        assert!(s.round(google));
        assert_eq!((google.writes, s.footer()), (0, Some("Synced")));
    };
    let merged = |s: &Canvas| s.project().tables[0].merges.saved();
    act(&mut s, "merge-cells");
    assert_eq!(merged(&s), [[0, 0, 3, 0]]);
    quiet(&mut s, &mut google);
    assert_eq!(google.cell(0, 2, 0)["userEnteredFormat"], look);
    // Someone gives a covered cell another color there. It stays covered, and nothing goes back.
    let blue = json!({"rgbColor": {"red": 0.8, "green": 0.9, "blue": 1.0}});
    google.cell(0, 2, 0)["userEnteredFormat"]["backgroundColorStyle"] = blue;
    google.version += 1;
    assert!(s.round(&mut google));
    assert_eq!(merged(&s), [[0, 0, 3, 0]]);
    quiet(&mut s, &mut google);
    let fill = |s: &Canvas, col| s.project().tables[0].sheet.style(Pos::new(col, 0)).fill;
    act(&mut s, "unmerge-cells");
    assert!(merged(&s).is_empty() && fill(&s, 2).is_some() && fill(&s, 2) != fill(&s, 0));
    assert_eq!(fill(&s, 1), fill(&s, 0));
    quiet(&mut s, &mut google);
    // Only what was in a covered cell goes, and its look stays there too.
    let p = s.project_mut();
    (p.active, p.far) = ((0, A2), Some(Pos::new(2, 1)));
    s.act("bold", &mut Tx::default());
    assert_eq!(s.sends(&mut google), done(3, 0));
    s.act("merge-cells", &mut Tx::default());
    assert_eq!(s.sends(&mut google), done(3, 0));
    assert_eq!(google.value(0, 2, 1), Value::Null);
    // A new look is for all of its cells, there as well.
    s.act("italic", &mut Tx::default());
    assert_eq!(s.sends(&mut google), done(3, 0));
    let text = &google.cell(0, 2, 1)["userEnteredFormat"]["textFormat"];
    assert_eq!([&text["bold"], &text["italic"]], [true, true]);
}

#[test]
fn a_cell_changed_on_both_sides_stops_sending_until_someone_chose() {
    let (mut s, mut google) = Canvas::linked(&[sales("12", "30")]);
    s.syncs(Auto::Both);
    s.types(0, B2, "15");
    google.types(0, 1, 1, 14.0);
    // The first round finds Google's edit, and sends nothing over it.
    s.round(&mut google);
    assert_eq!((google.writes, s.footer()), (0, Some("Sync paused")));
    assert_eq!(s.cell(0, B2), "15");
    let said = "Sync paused: 1 cell changed here and in Google Sheets.";
    assert!(s.message().starts_with(said));
    assert!(!s.google.open);
    s.types(0, B3, "40");
    google.types(0, 0, 1, 7.0);
    s.round(&mut google);
    assert_eq!((google.writes, s.cell(0, A2)), (0, "7"));
    // It asks again rather than sending this version when someone turns it on again.
    s.choose_live(Auto::Both, &mut Tx::default());
    assert!(s.google.open && s.live_is(Auto::Both));
    s.google.open = false;
    s.round(&mut google);
    assert_eq!(google.writes, 0);
    // Google's version for both cells settles it.
    s.types(0, B2, "14");
    s.types(0, B3, "30");
    s.round(&mut google);
    assert_eq!(s.footer(), Some("Synced"));
    s.types(0, B3, "41");
    s.round(&mut google);
    assert_eq!(google.value(0, 1, 2), json!({"numberValue": 41.0}));

    // So does sending from the comparison.
    s.types(0, B2, "20");
    google.types(0, 1, 1, 21.0);
    s.round(&mut google);
    assert_eq!(s.footer(), Some("Sync paused"));
    assert_eq!(s.sends(&mut google), done(1, 0));
    assert_eq!(s.footer(), Some("Synced"));
    assert_eq!(google.value(0, 1, 1), json!({"numberValue": 20.0}));
}

#[test]
fn what_someone_types_while_a_round_runs_is_the_next_edit() {
    let (mut s, mut google) = Canvas::linked(&[sales("12", "30")]);
    s.syncs(Auto::Both);
    s.types(0, B2, "15");
    // Still typing when the answer arrives, and then the same cell again.
    let place = crate::edit::Place::Cell;
    s.round_with(&mut google, |s| s.editing = Some(place));
    assert_eq!(google.value(0, 1, 1), json!({"numberValue": 15.0}));
    s.editing = None;
    s.types(0, B2, "16");
    s.round_with(&mut google, |s| s.types(0, B2, "17"));
    assert_eq!(google.value(0, 1, 1), json!({"numberValue": 16.0}));
    assert_eq!((s.cell(0, B2), s.footer()), ("17", Some("Synced")));
    s.round(&mut google);
    assert_eq!(google.value(0, 1, 1), json!({"numberValue": 17.0}));
    assert_eq!(s.listed(), 0);
}

#[test]
fn undoing_what_came_from_google_does_not_take_it_back_there() {
    let (mut s, mut google) = Canvas::linked(&[sales("12", "30")]);
    s.syncs(Auto::Both);
    google.types(0, 1, 1, 14.0);
    s.round(&mut google);
    google.types(0, 1, 2, 31.0);
    s.round(&mut google);
    let mut tx = Tx::default();
    s.undo(false, &mut tx);
    let said = "Sync paused, so Google Sheets keeps its version.";
    assert!(s.message().ends_with(said));
    s.undo(false, &mut tx);
    assert_eq!((s.cell(0, B2), s.cell(0, B3)), ("12", "30"));
    s.round(&mut google);
    s.undo(true, &mut tx);
    s.round(&mut google);
    assert_eq!((google.writes, s.footer()), (0, Some("Sync paused")));
    s.undo(true, &mut tx);
    assert!(s.message().ends_with("Sync goes on."));
    s.types(0, B2, "16");
    s.round(&mut google);
    assert_eq!((google.writes, s.footer()), (1, Some("Synced")));
    assert_eq!(google.value(0, 1, 2), json!({"numberValue": 31.0}));
    // What someone does with their own edits goes along.
    s.undo(false, &mut tx);
    s.round(&mut google);
    assert_eq!(google.value(0, 1, 1), json!({"numberValue": 14.0}));

    // Redoing an update never settles a cell that was changed on both sides in the meantime.
    s.types(0, B2, "17");
    google.types(0, 0, 1, 7.0);
    s.round(&mut google);
    google.types(0, 1, 1, 18.0);
    s.undo(false, &mut tx);
    s.round(&mut google);
    s.undo(true, &mut tx);
    s.round(&mut google);
    assert_eq!((google.writes, s.footer()), (2, Some("Sync paused")));
}

#[test]
fn trouble_is_said_once_and_tried_again_later_and_again_later_still() {
    let (mut s, mut google) = Canvas::linked(&[sales("12", "30")]);
    s.syncs(Auto::Both);
    let start = Instant::now();
    let (project, mut tx) = (s.project().id, Tx::default());
    s.live_news(project, Err("No connection."), start, &mut tx);
    let said = "Automatic sync will try again later. No connection.";
    assert_eq!((s.message(), s.footer()), (said, Some("Not synced")));
    let goes = |s: &mut Canvas, seconds| {
        let now = start + Duration::from_secs(seconds);
        matches!(s.live_step(now, &mut Tx::default()), Step::Go(_))
    };
    assert!(!goes(&mut s, 30) && goes(&mut s, 41));
    s.said = None;
    s.live_news(project, Err("No connection."), start, &mut tx);
    assert!(s.said.is_none());
    assert!(!goes(&mut s, 41) && goes(&mut s, 81));
    s.google.rounds = live::Rounds::default();
    s.round(&mut google);
    assert_eq!(s.footer(), Some("Synced"));

    // An answer for a canvas that isn't open any more is left alone.
    google.types(0, 1, 1, 14.0);
    let news = Ok(Some((book(google.version, &google.sheets), None)));
    s.live_news(uuid::Uuid::new_v4(), news, start, &mut tx);
    assert_eq!(s.cell(0, B2), "12");
    // What Google calculates differently isn't written again and again.
    google.shows = Some(99.0);
    s.round(&mut google);
    s.types(0, B3, "=B2*2");
    let writes = google.writes;
    for _ in 0..4 {
        s.round(&mut google);
    }
    assert_eq!(google.writes, writes + 1);
}

#[test]
fn whether_a_canvas_syncs_is_kept_and_an_older_file_does_not() {
    let (mut s, _) = Canvas::linked(&[sales("12", "30")]);
    let link = |s: &Canvas| serde_json::to_value(s.project().google.as_ref()).unwrap();
    let before = link(&s);
    assert!(before.get("live").is_none());
    s.syncs(Auto::Both);
    let after = link(&s);
    let live = |v: Value| serde_json::from_value::<Link>(v).unwrap().live;
    assert_eq!((live(before), live(after)), (Auto::Off, Auto::Both));
}

#[test]
fn a_number_format_changed_on_both_sides_is_a_clash_too() {
    let (mut s, mut google) = Canvas::linked(&[sales("12", "30")]);
    s.syncs(Auto::Both);
    s.project_mut().active = (0, B2);
    s.format("currency", &mut Tx::default());
    let theirs = json!({"type": "PERCENT", "pattern": "0%"});
    google.cell(0, 1, 1)["userEnteredFormat"]["numberFormat"] = theirs.clone();
    google.version += 1;
    for _ in 0..3 {
        s.round(&mut google);
    }
    assert_eq!((google.writes, s.footer()), (0, Some("Sync paused")));
    assert_eq!(
        google.cell(0, 1, 1)["userEnteredFormat"]["numberFormat"],
        theirs
    );
}

#[test]
fn an_update_waits_for_the_end_of_a_drag_and_turning_sending_off_stops_a_round() {
    let (mut s, mut google) = Canvas::linked(&[sales("12", "30")]);
    s.syncs(Auto::Both);
    let (project, now) = (s.project().id, Instant::now());
    let mut tx = Tx::default();
    google.types(0, 1, 1, 14.0);
    s.round_with(&mut google, |s| s.resizing = Some(0));
    assert_eq!(s.cell(0, B2), "12");
    s.project_mut().tables[0].rows += 1;
    s.resizing = None;
    s.record();
    s.live_step(now, &mut tx);
    assert_eq!(s.cell(0, B2), "14");
    // Two steps, and only the one from Google pauses.
    s.undo(false, &mut tx);
    assert_eq!((s.cell(0, B2), s.footer()), ("12", Some("Sync paused")));
    s.undo(true, &mut tx);
    assert!(s.live_allows(project));

    s.types(0, B3, "31");
    let Step::Go(request) = s.live_step(now, &mut tx) else {
        panic!("nothing to do");
    };
    s.syncs(Auto::Updates);
    let sheets = google.sheets.clone();
    let read = || Ok(book(google.version, &sheets));
    let stopped = live::round(
        &request,
        || Ok(1),
        read,
        |_| match s.live_allows(project) {
            true => panic!("sent without permission"),
            false => Err("stopped"),
        },
    );
    assert_eq!(stopped.err(), Some("stopped"));
}

#[test]
fn half_of_an_answer_agrees_on_nothing_where_text_became_a_number() {
    // Someone else changes the value or the format right after this canvas wrote $2 over text.
    let three = json!({"numberValue": 3.0});
    let percent = json!({"type": "PERCENT", "pattern": "0%"});
    for (theirs, mine) in [
        (Some(&three), ("1", Format::Auto)),
        (None, ("3", Format::Currency)),
    ] {
        let (mut s, mut google) = Canvas::linked(&[tab(0, "Codes", &[&["x"]])]);
        google.cell(0, 0, 0)["userEnteredValue"] = json!({"stringValue": "1"});
        google.version += 1;
        let sheets = google.sheets.clone();
        s.arrives(google.version, &sheets).unwrap();
        s.syncs(Auto::Both);
        let set = |s: &mut Canvas, input: &str, format| {
            let sheet = &mut s.project_mut().tables[0].sheet;
            sheet.restyle(Rect::cell(A1), |style| {
                (style.format, style.decimals) = (format, None);
            });
            s.types(0, A1, input);
        };
        set(&mut s, "2", Format::Currency);
        let Step::Go(request) = s.live_step(Instant::now(), &mut Tx::default()) else {
            panic!("nothing to do");
        };
        let google = std::cell::RefCell::new(&mut google);
        let read = || {
            let google = google.borrow();
            Ok(book(google.version, &google.sheets))
        };
        let write = |body: &Value| {
            let mut google = google.borrow_mut();
            google.write(body)?;
            let cell = google.cell(0, 0, 0);
            match theirs {
                Some(value) => cell["userEnteredValue"] = value.clone(),
                None => cell["userEnteredFormat"]["numberFormat"] = percent.clone(),
            }
            Ok(())
        };
        let news = live::round(&request, || Ok(1), read, write);
        set(&mut s, mine.0, mine.1);
        let project = s.project().id;
        s.live_news(project, news, Instant::now(), &mut Tx::default());
        let cell = google.borrow_mut().cell(0, 0, 0).clone();
        assert_eq!(
            (s.cell(0, A1), s.footer()),
            (mine.0, Some("Sync paused")),
            "{cell}"
        );
    }
}

#[test]
fn how_cells_look_goes_to_google_part_by_part() {
    let mut sheet = tab(
        0,
        "Sales",
        &[&["Item", "Cost"], &["Rent", "900"], &["Food", "300"]],
    );
    let title = &mut sheet["data"][0]["rowData"][0]["values"][0];
    // A font and a color this app doesn't have exactly.
    title["userEnteredFormat"] = json!({
        "textFormat": {"fontFamily": "Lora", "fontSize": 14},
        "backgroundColorStyle": {"rgbColor": {"red": 1.0, "green": 0.95, "blue": 0.8}}
    });
    let (mut s, mut google) = Canvas::linked(&[sheet, tab(9, "Other", &[&["1"]])]);
    let restyle = |s: &mut Canvas, area: &str, change: fn(&mut Style)| {
        let area = names::references(&format!("={area}"))[0].reference.rect();
        s.project_mut().tables[0].sheet.restyle(area, change);
    };
    let look =
        |google: &mut Google, col, row| google.cell(0, col, row)["userEnteredFormat"].clone();
    restyle(&mut s, "A1:B3", |style| style.bold = true);
    restyle(&mut s, "A1:B1", |style| style.align = Some(HAlign::Center));
    restyle(&mut s, "B2", |style| {
        (style.color, style.fill) = (Some(Tint::Red), Some(Tint::Blue));
        (style.size, style.wrap) = (Some(20), true);
    });
    s.types(0, B3, "310");
    let out = s.project().google_outgoing().unwrap();
    let import = book(google.version, &google.sheets);
    let all: Vec<_> = out.changes.iter().collect();
    // One for the value, one for each of the areas that look the same.
    let requests = send::requests(&all, &import, &[], vec![]).unwrap();
    assert_eq!(requests.len(), 4, "{requests:#?}");
    assert_eq!(s.sends(&mut google), done(6, 0));
    assert_eq!(s.listed(), 0);
    let title = look(&mut google, 0, 0);
    // Only what changed was sent: the font, the size and the color there are as they were.
    assert_eq!(
        title["textFormat"],
        json!({"fontFamily": "Lora", "fontSize": 14, "bold": true})
    );
    assert_eq!(title["horizontalAlignment"], "CENTER");
    assert_eq!(title["backgroundColorStyle"]["rgbColor"]["green"], 0.95);
    let cost = look(&mut google, 1, 1);
    assert_eq!(
        (&cost["textFormat"]["fontSize"], &cost["wrapStrategy"]),
        (&json!(15), &json!("WRAP"))
    );
    let blue = json!({"red": 223.0 / 255.0, "green": 236.0 / 255.0, "blue": 1.0});
    assert_eq!(
        (
            &cost["backgroundColorStyle"]["rgbColor"],
            &cost["backgroundColor"]
        ),
        (&blue, &blue)
    );

    // Nothing changes with the next update. A color someone else picks there arrives, and one
    // taken away here goes there too.
    let before = Snapshot::capture(s.project());
    s.arrives(google.version, &google.sheets).unwrap();
    assert_eq!(Snapshot::capture(s.project()), before);
    google.cell(0, 1, 1)["userEnteredFormat"]["backgroundColorStyle"] =
        json!({"rgbColor": {"red": 1.0}});
    google.version += 1;
    restyle(&mut s, "B2", |style| style.color = None);
    s.arrives(google.version, &google.sheets).unwrap();
    let style = s.project().tables[0].sheet.style(B2);
    assert!(style.fill.is_some_and(|fill| fill != Tint::Blue) && style.color.is_none());
    assert_eq!(s.project().google_differences(&[]).len(), 1);
    assert_eq!(s.sends(&mut google), done(1, 0));
    let cost = look(&mut google, 1, 1);
    assert!(cost["textFormat"]["foregroundColorStyle"].is_null());
    assert_eq!(cost["backgroundColorStyle"]["rgbColor"]["red"], 1.0);
}

#[test]
fn the_same_look_on_both_sides_is_no_clash_and_another_one_is() {
    let (mut s, mut google) = Canvas::linked(&[sales("12", "30")]);
    let paint = |s: &mut Canvas, at, tint| {
        let sheet = &mut s.project_mut().tables[0].sheet;
        sheet.restyle(Rect::cell(at), |style| style.fill = Some(tint));
    };
    paint(&mut s, B2, Tint::Yellow);
    paint(&mut s, B3, Tint::Yellow);
    let rgb = |hex: [f64; 3]| {
        let [red, green, blue] = hex.map(|c| c / 255.0);
        json!({"rgbColor": {"red": red, "green": green, "blue": blue}})
    };
    google.cell(0, 1, 1)["userEnteredFormat"]["backgroundColorStyle"] = rgb([255.0, 244.0, 199.0]);
    google.cell(0, 1, 2)["userEnteredFormat"]["backgroundColorStyle"] = rgb([0.0, 128.0, 0.0]);
    google.version += 1;
    assert_eq!(s.sends(&mut google), STALE);
    // The yellow one is agreed on. The green one waits for someone to choose.
    let left = s.project().google_differences(&[]);
    assert_eq!(left.iter().map(|d| d.at).collect::<Vec<_>>(), [B3]);
    let clashes = |s: &Canvas| s.google.review.as_ref().map_or(0, Vec::len);
    assert_eq!(clashes(&s), 1);
    assert_eq!(
        s.project().tables[0].sheet.style(B3).fill,
        Some(Tint::Yellow)
    );
}

#[test]
fn cells_that_look_the_same_are_covered_exactly_once() {
    let places = |rows: &[&str]| {
        let rows = (0..).zip(rows);
        let cells = rows.flat_map(|(r, line)| (0..).zip(line.bytes()).map(move |(c, b)| (r, c, b)));
        let filled = cells.filter(|(_, _, b)| *b == b'#');
        filled
            .map(|(r, c, _)| (r, c))
            .collect::<BTreeSet<(u32, u32)>>()
    };
    for (rows, count) in [
        (&["###", "###", "###"][..], 1),
        (&["#.#", "#.#"], 2),
        (&["##.", "###", "##."], 3),
        (&["....", ".##.", ".##.", "#..#"], 3),
    ] {
        let places = places(rows);
        let areas = send::areas(&places);
        assert_eq!(areas.len(), count, "{rows:?} {areas:?}");
        let covered = areas.iter().flat_map(|&[left, right, top, bottom]| {
            (top..=bottom).flat_map(move |r| (left..=right).map(move |c| (r, c)))
        });
        let covered: Vec<_> = covered.collect();
        assert_eq!(covered.len(), places.len());
        assert_eq!(covered.into_iter().collect::<BTreeSet<_>>(), places);
    }
}

#[test]
fn a_color_or_size_that_only_google_tells_apart_is_an_edit_as_well() {
    let look = |google: &mut Google, rgb: [f64; 3], size: u32, wrap: &str| {
        let [red, green, blue] = rgb.map(|c| c / 255.0);
        google.cell(0, 1, 1)["userEnteredFormat"] = json!({
            "textFormat": {"fontSize": size}, "wrapStrategy": wrap,
            "backgroundColorStyle": {"rgbColor": {"red": red, "green": green, "blue": blue}}
        });
        google.version += 1;
    };
    let first = |google: &mut Google| look(google, [0.0, 255.0, 0.0], 80, "OVERFLOW_CELL");
    for (rgb, size, wrap, change) in [
        (
            [0.0, 201.0, 80.0],
            80,
            "",
            (|s| s.fill = Some(Tint::Blue)) as fn(&mut Style),
        ),
        ([0.0, 255.0, 0.0], 100, "", |s| s.size = Some(20)),
        ([0.0, 255.0, 0.0], 80, "CLIP", |s| s.wrap = true),
    ] {
        let (_, mut google) = Canvas::linked(&[sales("12", "30")]);
        first(&mut google);
        let mut s = Canvas::imports(&google.sheets);
        s.project_mut().tables[0]
            .sheet
            .restyle(Rect::cell(B2), change);
        look(&mut google, rgb, size, wrap);
        assert_eq!(s.sends(&mut google), STALE);
        assert_eq!(
            (google.writes, s.google.review.as_ref().unwrap().len()),
            (0, 1)
        );
        // Whoever chose this version sends it, and then both agree.
        assert_eq!(s.sends(&mut google), done(1, 0));
        assert_eq!((s.listed(), s.sends(&mut google)), (0, done(0, 0)));
        // What wasn't changed here isn't in the way.
        look(&mut google, [0.0, 254.0, 1.0], 81, "");
        s.types(0, B3, "31");
        assert_eq!(s.sends(&mut google), STALE);
        assert_eq!(s.sends(&mut google), done(1, 0));
    }
}

#[test]
fn the_look_of_a_calculated_cell_is_never_changed_over_an_unseen_one() {
    let mut sheet = tab(0, "Prices", &[&["=GOOGLEFINANCE()", "4"]]);
    let price = &mut sheet["data"][0]["rowData"][0]["values"][0];
    price["effectiveValue"] = json!({"numberValue": 150});
    let (mut s, mut google) = Canvas::linked(&[sheet]);
    let paint = |s: &mut Canvas, tint| {
        let sheet = &mut s.project_mut().tables[0].sheet;
        sheet.restyle(Rect::cell(A1), |style| style.fill = Some(tint));
    };
    paint(&mut s, Tint::Blue);
    google.cell(0, 0, 0)["userEnteredFormat"]["backgroundColorStyle"] =
        json!({"rgbColor": {"red": 1.0}});
    google.version += 1;
    assert_eq!(s.sends(&mut google), STALE);
    assert_eq!(google.writes, 0);
    // Its value can move all the time, which stops nothing.
    google.cell(0, 0, 0)["effectiveValue"] = json!({"numberValue": 151});
    assert_eq!(s.sends(&mut google), done(1, 0));
    assert_eq!(
        google.value(0, 0, 0),
        json!({"formulaValue": "=GOOGLEFINANCE()"})
    );
    assert_eq!(s.listed(), 0);
}

/// Sends a table that is only here as a new tab. `answers` says whether Google's answer arrives.
fn add_tab(s: &mut Canvas, i: usize, google: &mut Google, answers: bool) -> Result<Sent> {
    let out = s.project_mut().google_new_tab(i, 4242).unwrap();
    let google = std::cell::RefCell::new(google);
    let mut reads = 0;
    let read = || {
        reads += 1;
        let google = google.borrow();
        match reads == 1 || answers {
            true => Ok(book(google.version, &google.sheets)),
            false => Err("No connection."),
        }
    };
    let id = s.project().tables[i].id;
    let result = send::send(&out, read, |body| google.borrow_mut().write(body));
    // As the end of a request does.
    let refused = result.as_ref().is_err_and(|error| *error != send::UNSURE);
    let stale = result.as_ref().is_ok_and(|(_, sent)| *sent == Sent::Stale);
    s.project_mut().google_tried(id, refused || stale);
    let (import, sent) = result?;
    s.google_merge(&import, Some(sent), &mut Tx::default())?;
    Ok(sent)
}

#[test]
fn a_table_that_is_only_here_becomes_a_tab_with_everything_in_it() {
    let (mut s, mut google) = Canvas::linked(&[sales("12", "30")]);
    s.add_table(&mut Tx::default());
    let p = s.project_mut();
    assert_eq!(p.google_addable(), Some(1));
    p.tables[1].name = "Plan's".into();
    p.tables[1].freeze_row = true;
    let sheet = &mut p.tables[1].sheet;
    sheet.set_width(1, 180.0);
    for (at, input) in [
        (A1, "Item"),
        (Pos::new(1, 0), "$1,200"),
        (A2, "=Sales::B2*2"),
        (B2, "='Plan''s'::A2+1"),
    ] {
        sheet.enter(at, input);
    }
    sheet.restyle(Rect::cell(A1), |style| style.bold = true);
    // Another table can't tell Google about it yet.
    s.types(0, B3, "='Plan''s'::A2");
    let first = Snapshot::capture(s.project());
    assert_eq!(add_tab(&mut s, 1, &mut google, true), done(4, 0));
    assert_eq!(s.message(), "Added “Plan's” to Google Sheets.");
    let props = &google.sheets[1]["properties"];
    assert_eq!(
        (&props["title"], &props["sheetId"]),
        (&json!("Plan's"), &json!(4242))
    );
    assert_eq!(props["gridProperties"]["frozenRowCount"], 1);
    assert_eq!(
        google.value(4242, 0, 1),
        json!({"formulaValue": "='Sales'!B2*2"})
    );
    assert_eq!(
        google.value(4242, 1, 1),
        json!({"formulaValue": "='Plan''s'!A2+1"})
    );
    assert_eq!(
        google.cell(4242, 0, 0)["userEnteredFormat"]["textFormat"]["bold"],
        true
    );
    // It is the same table, and nothing about it is left to send.
    let p = s.project();
    assert_eq!(
        (p.tables.len(), p.tables[1].sheet_id, p.google_addable()),
        (2, Some(4242), None)
    );
    assert_eq!(Snapshot::capture(p).tables.len(), first.tables.len());
    let left = p.google_differences(&[]);
    assert_eq!(
        left.iter()
            .map(|d| (d.at, d.change.is_some()))
            .collect::<Vec<_>>(),
        [(B3, true)]
    );
    assert_eq!(s.sends(&mut google), done(1, 0));
    assert_eq!(
        google.value(0, 1, 2),
        json!({"formulaValue": "='Plan''s'!A2"})
    );
    // Later edits go both ways, and undo doesn't take the tab away from its table.
    google.types(4242, 1, 0, 1300.0);
    s.arrives(google.version, &google.sheets).unwrap();
    assert_eq!(s.cell(1, Pos::new(1, 0)), "1300");
    s.types(1, A1, "Thing");
    s.record();
    s.undo(false, &mut Tx::default());
    s.undo(false, &mut Tx::default());
    assert_eq!(s.project().tables[1].sheet_id, Some(4242));
}

#[test]
fn a_new_tab_is_never_made_twice_nor_under_a_name_that_is_taken() {
    let (mut s, mut google) = Canvas::linked(&[sales("12", "30")]);
    s.add_table(&mut Tx::default());
    s.types(1, A1, "5");
    // Someone else changed something first: nothing is made, and it works the next time.
    google.types(0, 1, 2, 31.0);
    assert_eq!(add_tab(&mut s, 1, &mut google, true), STALE);
    assert_eq!((google.sheets.len(), google.writes), (1, 0));
    // Google made it, but its answer got lost. The next update finds the table's own tab.
    assert_eq!(add_tab(&mut s, 1, &mut google, false), Err(send::UNSURE));
    assert_eq!(
        (google.sheets.len(), s.project().tables[1].sheet_id),
        (2, None)
    );
    // Meanwhile someone else changed a value there, and another cell is typed here.
    s.types(1, B2, "7");
    google.types(4242, 0, 0, 9.0);
    s.arrives(google.version, &google.sheets).unwrap();
    let p = s.project();
    assert_eq!((p.tables.len(), p.tables[1].sheet_id), (2, Some(4242)));
    assert!(p.google.as_ref().unwrap().adding.is_empty());
    assert_eq!((s.cell(1, A1), s.cell(1, B2)), ("9", "7"));
    assert_eq!(s.sends(&mut google), done(1, 0));
    assert_eq!(google.value(4242, 0, 0), json!({"numberValue": 9.0}));

    s.add_table(&mut Tx::default());
    s.project_mut().tables[2].name = "Budget".into();
    google.sheets.push(tab(77, "Budget", &[&["1"]]));
    let known = s.project_mut().google.as_mut().unwrap();
    known.baseline.as_mut().unwrap().snapshot.tables.push(Tab {
        id: Uuid::from_u128(u128::MAX),
        ..book(1, &google.sheets[2..]).tabs.remove(0)
    });
    let writes = google.writes;
    assert!(
        add_tab(&mut s, 2, &mut google, true)
            .unwrap_err()
            .contains("already has a tab")
    );
    assert_eq!(google.writes, writes);
}

#[test]
fn a_new_tab_leaves_the_others_and_the_canvas_as_they_are() {
    let (mut s, mut google) = Canvas::linked(&[sales("12", "30")]);
    google.sheets[0]["properties"]["gridProperties"] = json!({"rowCount": 3, "columnCount": 2});
    // It counts as larger than it is while a formula somewhere reads beyond its end.
    s.project_mut().tables[0].rows = 1500;
    let link = s.project_mut().google.as_mut().unwrap();
    link.baseline.as_mut().unwrap().snapshot.tables[0].rows = 1500;
    s.add_table(&mut Tx::default());
    s.types(1, A1, "=Sales::B1500");
    s.types(1, B2, "=Sales::B3");
    // The formula that reads cells the other tab doesn't have waits. It is still here, and listed.
    assert_eq!(add_tab(&mut s, 1, &mut google, true), done(1, 0));
    let grid = json!({"rowCount": 3, "columnCount": 2});
    assert_eq!(google.sheets[0]["properties"]["gridProperties"], grid);
    assert_eq!(s.cell(1, A1), "=Sales::B1500");
    let left = s.project().google_differences(&[]);
    assert_eq!(
        left.iter()
            .map(|d| (d.at, d.change.is_some()))
            .collect::<Vec<_>>(),
        [(A1, true)]
    );

    // A canvas has to be able to read all tabs afterwards. Together these have 699 columns, and
    // even an empty tab of one column is read as four.
    s.add_table(&mut Tx::default());
    s.project_mut().tables[2].cols = 1;
    for id in 50..57 {
        let wide = vec!["x"; if id == 50 { 95 } else { 100 }];
        google.sheets.push(tab(id, &format!("Wide{id}"), &[&wide]));
    }
    let now = s.project_mut().google.as_mut().unwrap();
    let seen = &mut now.baseline.as_mut().unwrap().snapshot.tables;
    for (n, tab) in book(1, &google.sheets[2..]).tabs.into_iter().enumerate() {
        seen.push(Tab {
            id: Uuid::from_u128(u128::MAX - n as u128),
            ..tab
        });
    }
    let writes = google.writes;
    let error = add_tab(&mut s, 2, &mut google, true).unwrap_err();
    assert!(error.contains("more columns"), "{error}");
    assert_eq!(google.writes, writes);
    assert!(s.project().google.as_ref().unwrap().adding.is_empty());
}

#[test]
fn a_new_tab_leaves_a_tab_alone_whose_table_was_deleted_here() {
    let (mut s, mut google) = Canvas::linked(&[sales("12", "30"), summary("=1")]);
    s.project_mut().chart = None;
    s.project_mut().selected = vec![0];
    s.delete_tables(&mut Tx::default());
    s.add_table(&mut Tx::default());
    // Nobody here looks at that tab any more. It has become smaller, and stays like that.
    google.sheets[0]["properties"]["gridProperties"] = json!({"rowCount": 1, "columnCount": 2});
    google.sheets[0]["data"][0]["rowData"]
        .as_array_mut()
        .unwrap()
        .truncate(1);
    google.version += 1;
    s.types(1, A1, "=Sales::B3");
    s.types(1, B2, "=Summary::A1");
    assert_eq!(add_tab(&mut s, 1, &mut google, true), done(1, 0));
    let grid = json!({"rowCount": 1, "columnCount": 2});
    assert_eq!(google.sheets[0]["properties"]["gridProperties"], grid);
    assert_eq!(google.sheets.len(), 3);
}

#[test]
fn a_tab_that_may_be_on_its_way_is_not_sent_again() {
    let (mut s, mut google) = Canvas::linked(&[sales("12", "30")]);
    s.add_table(&mut Tx::default());
    s.types(1, A1, "5");
    let id = s.project().tables[1].id;
    let sent = s.project_mut().google_new_tab(1, 4242).unwrap();
    assert_eq!(sent.changes.len(), 1);
    let missed = |s: &Canvas| s.project().google.as_ref().unwrap().adding[0].missed_ms;
    // Automatic sync was still reading when this began, and permission may take minutes to come.
    s.arrives(google.version, &google.sheets).unwrap();
    assert_eq!(missed(&s), None);
    // Then Google's answer got lost. It doesn't show the tab yet, but could still make it.
    s.project_mut().google_tried(id, false);
    s.arrives(google.version, &google.sheets).unwrap();
    assert!(s.message().contains("isn’t in Google Sheets yet") && missed(&s).is_some());
    let link = s.project().google.clone().unwrap();
    let saved = serde_json::to_string(&link).unwrap();
    assert_eq!(serde_json::from_str::<Link>(&saved).unwrap(), link);
    assert_eq!(link.adding[0].tab.sheet_id, Some(4242));
    // After some minutes it never came, and the table can be sent again. What was read before
    // that and only arrives now doesn't say so.
    let long_ago = missed(&s).map(|at| at - 300_000);
    s.project_mut().google.as_mut().unwrap().adding[0].missed_ms = long_ago;
    let mut late = book(google.version, &google.sheets);
    late.read_ms -= 200_000;
    s.google_merge(&late, None, &mut Tx::default()).unwrap();
    assert_eq!(missed(&s), long_ago);
    s.arrives(google.version, &google.sheets).unwrap();
    assert!(s.project().google.as_ref().unwrap().adding.is_empty());
    assert_eq!(add_tab(&mut s, 1, &mut google, true), done(1, 0));
}

#[test]
fn notes_go_to_google_and_never_over_one_nobody_here_has_seen() {
    let mut sheet = tab(0, "Sales", &[&["Pens", "12"], &["=GOOGLEFINANCE()", "4"]]);
    let price = &mut sheet["data"][0]["rowData"][1]["values"][0];
    price["effectiveValue"] = json!({"numberValue": 150});
    let (mut s, mut google) = Canvas::linked(&[sheet]);
    google.cell(0, 0, 0)["note"] = json!("Blue ones");
    google.version += 1;
    s.arrives(google.version, &google.sheets).unwrap();
    let write = |s: &mut Canvas, at, note: Option<&str>| {
        s.project_mut().tables[0].sheet.set_note(at, note);
    };
    let [b1, d9] = [Pos::new(1, 0), Pos::new(3, 8)];
    let note = |google: &mut Google, at: Pos| {
        let cell = google.cell(0, at.col as usize, at.row as usize);
        cell["note"].as_str().map(str::to_owned)
    };
    (
        s.project_mut().tables[0].cols,
        s.project_mut().tables[0].rows,
    ) = (4, 9);
    // One is changed, one is new beside a new value, one is on a cell Google calculates, and one
    // on an empty cell further out. Nothing else about these cells changes.
    write(&mut s, A1, Some("Red ones"));
    write(&mut s, b1, Some("Per box"));
    s.types(0, b1, "13");
    write(&mut s, A2, Some("Ask Ann"));
    write(&mut s, d9, Some("More to come"));
    assert_eq!(s.sends(&mut google), done(4, 0));
    let notes = [A1, b1, A2, d9].map(|at| note(&mut google, at).unwrap());
    assert_eq!(notes, ["Red ones", "Per box", "Ask Ann", "More to come"]);
    assert_eq!(google.value(0, 0, 0), json!({"stringValue": "Pens"}));
    let price = json!({"formulaValue": "=GOOGLEFINANCE()"});
    assert_eq!((google.value(0, 0, 1), s.listed()), (price, 0));
    // Google keeps the value it calculates, but takes the note beside another one typed here.
    s.types(0, A2, "99");
    write(&mut s, A2, Some("Ask Bob"));
    assert_eq!(s.sends(&mut google), done(1, 1));
    assert_eq!(note(&mut google, A2).as_deref(), Some("Ask Bob"));
    let price = json!({"formulaValue": "=GOOGLEFINANCE()"});
    assert_eq!((google.value(0, 0, 1), s.listed()), (price, 1));
    s.google_compare(&[], &mut Tx::default());
    s.google_take(0..1, &mut Tx::default());
    // Deleting one deletes it there.
    write(&mut s, A1, None);
    assert_eq!(s.sends(&mut google), done(1, 0));
    assert_eq!((note(&mut google, A1), s.listed()), (None, 0));

    // Someone there wrote another one first. Nothing is sent, and both can be compared.
    write(&mut s, b1, Some("Per dozen"));
    google.cell(0, 1, 0)["note"] = json!("Per crate");
    google.version += 1;
    assert_eq!(s.sends(&mut google), STALE);
    assert_eq!(note(&mut google, b1).as_deref(), Some("Per crate"));
    assert_eq!(s.google.review.as_ref().unwrap().len(), 1);
    s.google_take(0..1, &mut Tx::default());
    let sheet = &s.project().tables[0].sheet;
    assert_eq!((sheet.note(b1), sheet.input(b1)), (Some("Per crate"), "13"));
    assert_eq!(s.listed(), 0);
}

#[test]
fn automatic_sync_sends_notes_and_pauses_when_both_sides_wrote_one() {
    let (mut s, mut google) = Canvas::linked(&[sales("12", "30")]);
    s.syncs(Auto::Both);
    let write = |s: &mut Canvas, note| s.project_mut().tables[0].sheet.set_note(B2, Some(note));
    write(&mut s, "One");
    // While it is on its way, someone here goes on writing. That is the next edit and no clash.
    assert!(s.round_with(&mut google, |s| write(s, "Two")));
    assert_eq!(google.cell(0, 1, 1)["note"], "One");
    assert!(s.live_is(Auto::Both) && s.footer() == Some("Synced"));
    assert!(s.round(&mut google));
    assert_eq!(
        (google.cell(0, 1, 1)["note"].as_str(), s.listed()),
        (Some("Two"), 0)
    );
    write(&mut s, "Three");
    google.cell(0, 1, 1)["note"] = json!("Four");
    google.version += 1;
    let writes = google.writes;
    s.round(&mut google);
    assert_eq!((google.writes, s.footer()), (writes, Some("Sync paused")));
    assert_eq!(s.project().tables[0].sheet.note(B2), Some("Three"));

    // A new tab takes its notes along, also one whose cell can't be sent.
    s.syncs(Auto::Off);
    s.add_table(&mut Tx::default());
    s.types(1, A1, "5");
    s.types(1, A2, "=SPARK(A1:A2)");
    s.types(1, B2, "=NORM.S.DIST(0,1)");
    for (at, note) in [(A1, "Boxes"), (A2, "Drawn here")] {
        s.project_mut().tables[1].sheet.set_note(at, Some(note));
    }
    google.version += 1;
    s.arrives(google.version, &google.sheets).unwrap();
    assert_eq!(add_tab(&mut s, 1, &mut google, true), done(2, 0));
    assert_eq!(google.cell(4242, 0, 0)["note"], "Boxes");
    assert_eq!(google.cell(4242, 0, 1)["note"], "Drawn here");
    assert_eq!(google.value(4242, 0, 1), Value::Null);
    assert_eq!(s.project().tables[1].sheet.input(A2), "=SPARK(A1:A2)");
    assert_eq!(google.value(4242, 1, 1), Value::Null);
    assert_eq!(s.project().tables[1].sheet.input(B2), "=NORM.S.DIST(0,1)");
}
