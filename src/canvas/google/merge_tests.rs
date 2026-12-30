use super::*;
use crate::canvas::google::{Snapshot, merge};
use crate::canvas::{Rename, Table, build};
use crate::engine::{Format, Pos, Rect, Sheet, Style, Tint, sheet::DEFAULT_COL_WIDTH};
use serde_json::{Value, json};

#[path = "pivots_tests.rs"]
mod pivots_tests;
#[path = "send_tests.rs"]
mod send_tests;

const A1: Pos = Pos::new(0, 0);
const A2: Pos = Pos::new(0, 1);
const B2: Pos = Pos::new(1, 1);
const B3: Pos = Pos::new(1, 2);
const B4: Pos = Pos::new(1, 3);

// A tab as the Sheets API describes it, from what someone typed.
fn tab(id: i32, title: &str, rows: &[&[&str]]) -> Value {
    let cell = |v: &&str| match v.parse::<f64>() {
        _ if v.is_empty() => json!({}),
        _ if v.contains("#REF!") => json!({
            "userEnteredValue": {"formulaValue": v},
            "effectiveValue": {"errorValue": {"type": "REF"}}
        }),
        _ if v.starts_with('=') => json!({"userEnteredValue": {"formulaValue": v}}),
        Ok(n) => json!({"userEnteredValue": {"numberValue": n}}),
        Err(_) => json!({"userEnteredValue": {"stringValue": v}}),
    };
    let row = |r: &&[&str]| json!({"values": r.iter().map(cell).collect::<Vec<_>>()});
    let rows: Vec<_> = rows.iter().map(row).collect();
    json!({"properties": {"sheetId": id, "title": title}, "data": [{"rowData": rows}]})
}

fn book(version: u64, sheets: &[Value]) -> Import {
    let props = |key: &'static str| sheets.iter().map(move |s| &s["properties"][key]);
    let tabs = props("title").map(|v| v.as_str().unwrap().into());
    let ids = props("sheetId").map(|v| v.as_i64().unwrap() as i32);
    let file = Spreadsheet {
        id: "book".into(),
        name: "Budget".into(),
        tabs: tabs.collect(),
        sheet_ids: ids.collect(),
        editable: true,
        version,
    };
    Import::read(file, "me".into(), sheets).unwrap()
}

fn sales(b2: &str, b3: &str) -> Value {
    let total = ["Total", "=sum(B2:B3)"];
    let rows: [&[&str]; 4] = [&["Item", "Amount"], &["Pens", b2], &["Paper", b3], &total];
    tab(0, "Sales", &rows)
}

fn summary(formula: &str) -> Value {
    tab(9, "Summary", &[&[formula]])
}

impl Canvas {
    fn imports(sheets: &[Value]) -> Self {
        let mut s = Self::new();
        s.initial_layout = false;
        s.google_import(book(1, sheets), &mut Tx::default())
            .unwrap();
        s
    }

    /// A later copy of the same file comes back from Google.
    fn arrives(&mut self, version: u64, sheets: &[Value]) -> Result<String> {
        self.google.open = true;
        self.google.updating = true;
        let display = Display {
            configured: true,
            account_id: Some("me".into()),
            download: Some(book(version, sheets)),
            ..Display::default()
        };
        self.google_completed(Action::Update, Ok(display), &mut Tx::default());
        let waiting = self.google.error.is_some();
        let comparing = self.google.review.is_some();
        let open = (self.google.open, self.google.updating);
        assert_eq!(open, (waiting || comparing, waiting));
        match self.google.error {
            Some(error) => Err(error),
            None => Ok(self.said.as_ref().unwrap().message.clone()),
        }
    }

    fn types(&mut self, table: usize, at: Pos, input: &str) {
        let p = self.project_mut();
        p.tables[table].sheet.enter(at, input);
        p.recalculate();
    }

    fn cell(&self, table: usize, at: Pos) -> &str {
        self.project().tables[table].sheet.input(at)
    }

    /// The version both sides agree on, and whether this canvas has edits beyond it.
    fn agreed(&self) -> (u64, bool) {
        let link = self.project().google.as_ref().unwrap();
        let version = link.baseline.as_ref().unwrap().version;
        (version, link.has_local_changes(self.project()))
    }
}

#[test]
fn a_spreadsheet_waits_for_a_script_whose_undo_would_take_it_along() {
    let mut s = Canvas::new();
    s.initial_layout = false;
    s.begin_script_step("Report".into());
    let import = book(1, &[sales("1", "2")]);
    let why = s.google_import(import, &mut Tx::default()).unwrap_err();
    assert!(why.starts_with("A script is running."), "{why}");
    assert_eq!(s.projects.len(), 1);
}

#[test]
fn object_locks_allow_google_updates_without_unlocking() {
    let mut s = Canvas::imports(&[sales("10", "20")]);
    let mut tx = Tx::default();
    s.act("lock", &mut tx);
    assert!(s.project().tables[0].locked);
    s.arrives(2, &[sales("15", "20")]).unwrap();
    assert_eq!(s.cell(0, B2), "15");
    assert!(s.project().tables[0].locked);
    assert_eq!(s.agreed(), (2, false));
}

#[test]
fn a_formula_that_comes_out_differently_here_keeps_the_value_google_shows() {
    let formulas = [
        ("=SUM(1,2)", json!({"numberValue": 99})),
        ("=A1*2", json!({"numberValue": 198})),
        ("=0.1+0.2", json!({"numberValue": 0.3})),
        ("=1/0", json!({"errorValue": {"type": "DIVIDE_BY_ZERO"}})),
        ("=UPPER(\"a\")", json!({"stringValue": "a"})),
        ("=NOW()", json!({"numberValue": 1})),
        ("=A6+1", json!({"numberValue": 2})),
        ("=Other!A1", json!({"numberValue": 7})),
        ("=TRUE", json!({"boolValue": true})),
        ("=IF(TRUE,\"\",\"x\")", json!({"stringValue": ""})),
        // Its 99 is no 99% here.
        ("=LEN(\"abc\")", json!({"numberValue": 99})),
        ("=A11+1", json!({"numberValue": 100})),
        (
            "=IF(LEN(\"abc\")=99,\"#done\",1/0)",
            json!({"stringValue": "#done"}),
        ),
        ("=\"#\"&\"N/A\"", json!({"errorValue": {"type": "N_A"}})),
        ("=SQRT(-1)", json!({"errorValue": {"type": "VALUE"}})),
        // Blank cells past the last value count there and here.
        ("=COUNTIF(H1:H99,\"\")", json!({"numberValue": 99})),
    ];
    let rows: Vec<_> = formulas.iter().map(|(formula, _)| vec![*formula]).collect();
    let rows: Vec<_> = rows.iter().map(Vec::as_slice).collect();
    let mut sheet = tab(0, "Sums", &rows);
    for (r, (_, value)) in formulas.iter().enumerate() {
        sheet["data"][0]["rowData"][r]["values"][0]["effectiveValue"] = value.clone();
    }
    sheet["data"][0]["rowData"][10]["values"][0]["userEnteredFormat"] =
        json!({"numberFormat": {"type": "PERCENT", "pattern": "0%"}});
    let other = tab(1, "Other", &[&["=3+3"]]);
    let mut s = Canvas::imports(&[sheet.clone(), other.clone()]);
    let cell = |s: &Canvas, r| s.cell(0, Pos::new(0, r)).to_owned();
    let kept: Vec<_> = (0..16).map(|r| cell(&s, r)).collect();
    let expected = [
        "99",
        "=A1*2",
        "=0.1+0.2",
        "=1/0",
        "a",
        "=NOW()",
        "=A6+1",
        "7",
        "=TRUE",
        "=IF(TRUE,\"\",\"x\")",
        "99",
        "=A11+1",
        "#done",
        "#N/A",
        "=SQRT(-1)",
        "=COUNTIF(H1:H99,\"\")",
    ];
    assert_eq!(kept, expected);
    assert_eq!(s.project().results.display(0, A2), "198");
    // They count as calculated by Google, so an edit here is never sent over one.
    s.types(0, A1, "5");
    sheet["data"][0]["rowData"][0]["values"][0]["effectiveValue"] = json!({"numberValue": 100});
    s.arrives(2, &[sheet, other]).unwrap();
    assert_eq!(cell(&s, 0), "5");
    let review = s.google.review.as_ref().unwrap();
    assert!(review.iter().any(|d| d.at == A1 && d.calculated));
}

#[test]
fn edits_on_both_sides_meet_and_undo_never_rewinds_what_google_was_last_seen_to_hold() {
    let mut s = Canvas::imports(&[sales("12", "30"), summary("=Sales!B4")]);
    s.record();
    s.types(0, B2, "15");
    s.record();
    let said = s.arrives(2, &[sales("12", "40"), summary("=Sales!B4")]);
    assert_eq!(said.unwrap(), "Updated 1 cell from Google Sheets.");
    assert_eq!((s.cell(0, B2), s.cell(0, B3)), ("15", "40"));
    assert_eq!(s.project().results.display(1, A1), "55");
    assert_eq!(s.agreed(), (2, true));

    s.undo(false, &mut Tx::default());
    assert_eq!((s.cell(0, B2), s.cell(0, B3)), ("15", "30"));
    assert_eq!(s.agreed(), (2, true));
    s.undo(true, &mut Tx::default());
    assert_eq!(s.cell(0, B3), "40");

    // The same edit made in Google settles it, however each side spells the number or formula.
    s.types(0, B2, "15.0");
    s.types(0, B4, "=SUM(B2:B3)");
    let said = s.arrives(3, &[sales("15", "40"), summary("=Sales!B4")]);
    assert_eq!(said.unwrap(), "Already up to date with Google Sheets.");
    assert_eq!(s.cell(0, B2), "15.0");
    assert_eq!(s.agreed(), (3, false));
}

#[test]
fn a_cell_changed_in_both_places_keeps_this_version_and_is_only_counted_once() {
    let mut s = Canvas::imports(&[sales("12", "30")]);
    s.types(0, B2, "15");
    s.types(0, B3, "31");
    s.types(0, A2, "");
    let later = [sales("18", "31")];
    let said = s.arrives(2, &later).unwrap();
    let kept = "Kept your version of 1 cell also changed";
    assert_eq!(said, format!("{kept} in Google Sheets."));
    let cells = [B2, B3, A2].map(|at| s.cell(0, at));
    assert_eq!(cells, ["15", "31", ""]);
    let said = s.arrives(2, &later).unwrap();
    assert!(said.contains("changes of its own"), "{said}");
    let said = s.arrives(4, &[sales("20", "35")]).unwrap();
    let both = format!("Updated 1 cell from Google Sheets. {kept} in Google Sheets.");
    assert_eq!(said, both);
    assert_eq!((s.cell(0, B2), s.cell(0, B3)), ("15", "35"));
    assert_eq!(s.agreed(), (4, true));
}

#[test]
fn a_clash_opens_the_comparison_and_either_version_can_be_chosen() {
    let mut rt = build().headless_runtime((740.0, 440.0), rune::Env::new(false, 2.0));
    rt.frame(0.1);
    let sheets = |b2| [sales(b2, "=Costs!A1"), tab(7, "Costs", &[&["5"]])];
    rt.update(|s, tx| s.google_import(book(1, &sheets("12")), tx).unwrap());
    rt.update(|s, _| {
        s.renaming = Some(Rename::Table(1));
        s.title = TextEdit::new("Spending");
        s.end_rename(true);
        s.types(0, A2, "Pencils");
        s.types(0, B2, "15");
        s.types(0, B3, "31");
    });
    rt.update(|s, _| _ = s.arrives(2, &sheets("18")).unwrap());
    rt.frame(0.1);
    // The cell both sides changed is first, then the others in reading order.
    assert!(rt.find("google-difference-2").is_some());
    assert!(rt.find("google-difference-3").is_none());
    rt.click("google-take-0");
    rt.frame(0.1);
    let cells = |rt: &rune::Runtime<Canvas>| [A2, B2, B3].map(|at| rt.state.cell(0, at).to_owned());
    assert_eq!(cells(&rt), ["Pencils", "18", "31"]);
    assert!(rt.find("google-difference-1").is_some());
    // Choosing a cell goes to it, even if a filter was hiding it.
    let filter = serde_json::from_value(json!({"col": 1, "value": "18"})).unwrap();
    rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].filter = Some(filter);
        p.refresh_filters();
        assert!(!p.tables[0].row_visible(2));
    });
    rt.click("google-difference-1");
    rt.frame(0.1);
    assert!(!rt.state.google.open);
    assert_eq!(rt.state.project().active, (0, B3));
    assert!(rt.state.project().active_visible());

    rt.update(|s, tx| s.act("google-compare", tx));
    rt.frame(0.1);
    rt.click("google-take-all");
    rt.frame(0.1);
    assert!(!rt.state.google.open);
    assert_eq!(cells(&rt), ["Pens", "18", "=Spending::A1"]);
    rt.update(|s, tx| s.act("google-compare", tx));
    rt.frame(0.1);
    assert!(rt.find("google-take-all").is_none());
    rt.click("google-keep");
    rt.update(|s, tx| s.undo(false, tx));
    assert_eq!(cells(&rt), ["Pencils", "18", "31"]);

    // Columns that changed places can be looked at and put back like a cell.
    rt.update(|s, tx| {
        s.moves(0, true, [1, 1], 0);
        s.act("google-compare", tx);
    });
    rt.frame(0.1);
    rt.click("google-difference-0");
    rt.frame(0.1);
    assert!(!rt.state.google.open);
    assert_eq!(rt.state.project().address(), "A1:A4");
    rt.update(|s, tx| s.act("google-compare", tx));
    rt.frame(0.1);
    rt.click("google-take-0");
    rt.frame(0.1);
    assert_eq!(cells(&rt), ["Pencils", "18", "31"]);
    rt.click("google-keep");

    // A long list scrolls, so the buttons stay on screen.
    rt.update(|s, tx| {
        s.project_mut().tables[0].rows = 60;
        (4..60).for_each(|r| s.types(0, Pos::new(1, r), "1"));
        s.act("google-compare", tx);
    });
    rt.frame(0.1);
    assert!(rt.find("google-difference-3").is_some());
    assert!(rt.find("google-difference-40").is_none());
    assert!((300.0..440.0).contains(&rt.find("google-keep").unwrap().1));
}

#[test]
fn a_cell_google_calculates_says_so_when_it_moves_by_itself() {
    let price = |value: f64| {
        let mut sheet = tab(0, "Sales", &[&["=GOOGLEFINANCE()", "4"], &["1"]]);
        let cell = &mut sheet["data"][0]["rowData"][0]["values"][0];
        cell["effectiveValue"] = json!({"numberValue": value});
        sheet
    };
    let mut s = Canvas::imports(&[price(150.0)]);
    s.types(0, A1, "99");
    s.types(0, A2, "2");
    s.arrives(2, &[price(151.0)]).unwrap();
    let rows = s.google.review.as_ref().unwrap();
    let marks: Vec<_> = rows.iter().map(|d| (d.at, d.calculated)).collect();
    assert_eq!(marks, [(A1, true), (A2, false)]);

    // What it calculates can look like a formula.
    let mut sheet = price(150.0);
    let cell = &mut sheet["data"][0]["rowData"][0]["values"][0];
    cell["effectiveValue"] = json!({"stringValue": "=B1"});
    assert_eq!(book(1, &[sheet]).notes[0].calculated, [(0, 0)].into());
}

#[test]
fn taking_a_cell_from_a_table_made_smaller_here_makes_room_for_it() {
    let mut s = Canvas::imports(&[sales("12", "30")]);
    let t = &mut s.project_mut().tables[0];
    t.sheet.clear(Rect::new(Pos::new(1, 0), B4));
    t.cols = 1;
    let mut tx = Tx::default();
    // Once other tables have the rest of the canvas, what doesn't fit stays listed.
    for (i, cols) in (1..).zip([100, 100, 100, 100, 100, 100, 100, 1]) {
        let mut wide = Table::new(&format!("Wide {i}"), Sheet::default());
        wide.cols = cols;
        s.project_mut().tables.push(wide);
        s.project_mut().order.push(i);
    }
    s.google_compare(&[], &mut tx);
    s.google_take(0..4, &mut tx);
    assert!(s.google.open && s.said.as_ref().unwrap().message.contains("no room"));
    assert_eq!(s.google.review.as_ref().unwrap().len(), 4);
    s.project_mut().tables.truncate(1);
    s.project_mut().order.truncate(1);
    s.google_take(0..4, &mut tx);
    assert!(!s.google.open);
    assert_eq!(
        (s.project().tables[0].cols, s.cell(0, B4)),
        (2, "=sum(B2:B3)")
    );
    assert_eq!(s.agreed(), (1, false));
}

#[test]
fn a_table_renamed_or_deleted_here_does_not_turn_its_readers_into_edits() {
    let costs = |v| tab(7, "Costs", &[&[v]]);
    let mut s = Canvas::imports(&[costs("5"), summary("=Costs!A1"), sales("1", "2")]);
    s.renaming = Some(Rename::Table(0));
    s.title = TextEdit::new("My costs");
    s.end_rename(true);
    let said = s.arrives(2, &[costs("6"), summary("=Costs!A1*2"), sales("1", "2")]);
    assert_eq!(said.unwrap(), "Updated 2 cells from Google Sheets.");
    assert_eq!(s.cell(1, A1), "='My costs'::A1*2");
    assert_eq!(s.project().results.display(1, A1), "12");

    let mut s = Canvas::imports(&[costs("5"), summary("=Costs!A1"), sales("1", "2")]);
    s.record();
    s.project_mut().selected = vec![0];
    s.delete_tables(&mut Tx::default());
    s.record();
    let later = [costs("7"), summary("=Costs!A1"), sales("1", "2")];
    let said = s.arrives(2, &later).unwrap();
    assert!(said.starts_with("Nothing to take"), "{said}");
    assert_eq!(s.project().tables.len(), 2);
    // Undo brings it back as it was. The next update still knows what it missed.
    s.undo(false, &mut Tx::default());
    s.arrives(3, &later).unwrap();
    assert_eq!((s.cell(0, A1), s.agreed()), ("7", (3, false)));

    // A new table that takes a deleted one's name is not what Google's formulas mean.
    s.project_mut().selected = vec![0];
    s.delete_tables(&mut Tx::default());
    s.add_table(&mut Tx::default());
    s.project_mut().tables[2].name = "Costs".into();
    s.types(2, A1, "999");
    let more = [costs("7"), summary("=Costs!A1*2"), sales("=Costs!A1", "2")];
    s.arrives(4, &more).unwrap();
    assert_eq!(s.cell(1, B2), "='Costs (deleted here)'::A1");
    assert_eq!(s.project().results.display(1, B2), "#REF!");
    s.arrives(5, &[costs("7"), summary("1"), sales("42", "2")])
        .unwrap();
    assert_eq!(s.cell(1, B2), "42");
}

#[test]
fn a_format_google_holds_the_same_way_is_not_a_difference() {
    let cell = |value: f64, kind: &str, pattern: &str| {
        let format = json!({"numberFormat": {"type": kind, "pattern": pattern}});
        let value = json!({"numberValue": value});
        json!({"userEnteredValue": value, "userEnteredFormat": format})
    };
    let book = |cells: [Value; 4]| {
        let rows: Vec<_> = cells.map(|cell| json!({"values": [cell]})).into();
        json!({"properties": {"sheetId": 0, "title": "Sales"}, "data": [{"rowData": rows}]})
    };
    let plain = || json!({"userEnteredValue": {"numberValue": 1}});
    let mut s = Canvas::imports(&[book([plain(), plain(), plain(), plain()])]);
    // Typed here, each format leaves its decimals open. Google always holds a number of them.
    for (r, input) in ["$5", "12.5%", "1,234.25"].into_iter().enumerate() {
        s.types(0, Pos::new(0, r as u32), input);
    }
    let places = |style: &mut Style| style.decimals = Some(1);
    let t = &mut s.project_mut().tables[0];
    t.sheet.restyle(Rect::cell(Pos::new(0, 3)), places);
    let same = [
        cell(5.0, "CURRENCY", r##""$"#,##0.00"##),
        cell(0.125, "PERCENT", "0.0%"),
        cell(1234.25, "NUMBER", "#,##0.00"),
        cell(1.0, "NUMBER", "0.0"),
    ];
    let said = s.arrives(2, &[book(same.clone())]).unwrap();
    assert_eq!(said, "Already up to date with Google Sheets.");
    assert_eq!(s.agreed(), (2, false));
    // The canvas keeps its own way of showing them, now and after the next update.
    let styles =
        |s: &Canvas| [0, 1, 2, 3].map(|r| s.project().tables[0].sheet.style(Pos::new(0, r)));
    let before = styles(&s);
    assert_eq!(
        before.map(|style| style.decimals),
        [None, None, None, Some(1)]
    );
    s.arrives(3, &[book(same.clone())]).unwrap();
    assert_eq!(styles(&s), before);

    // Scientific notation has no fixed number of decimals, so it matches none.
    let style = Style {
        format: Format::Number,
        ..Style::default()
    };
    let shown = |input: &str| merge::number(&(input.into(), style)).1;
    assert_eq!(
        [shown("1E-8"), shown("1.23456E20"), shown("-1234.5")],
        [None, None, Some(1)]
    );

    // A number typed over one there still has one decimal, and so it does here.
    let mut later = same;
    later[1] = cell(0.5, "PERCENT", "0.0%");
    s.arrives(4, &[book(later.clone())]).unwrap();
    assert_eq!(s.project().results.display(0, A2), "50.0%");
    assert_eq!(s.agreed(), (4, false));

    // A different number of decimals is still an edit.
    let mut fewer = later;
    fewer[0] = cell(5.0, "CURRENCY", r##""$"#,##0"##);
    let said = s.arrives(5, &[book(fewer)]).unwrap();
    assert_eq!(said, "Updated 1 cell from Google Sheets.");
    assert_eq!(styles(&s)[0].decimals, Some(0));
}

#[test]
fn text_after_an_apostrophe_and_a_row_emptied_here_match_what_google_holds() {
    let mut code = tab(0, "Codes", &[&["1"], &["x"], &["2"]]);
    let mut s = Canvas::imports(&[code.clone()]);
    let mut other = Canvas::imports(&[code.clone()]);
    s.types(0, A2, "'007");
    s.types(0, Pos::new(0, 2), "");
    let rows = code["data"][0]["rowData"].as_array_mut().unwrap();
    rows.pop();
    rows[1]["values"][0] = json!({
        "userEnteredValue": {"stringValue": "007"},
        "userEnteredFormat": {"numberFormat": {"type": "TEXT", "pattern": "@"}}
    });
    for canvas in [&mut s, &mut other] {
        canvas.arrives(2, &[code.clone()]).unwrap();
        assert_eq!(canvas.project().results.display(0, A2), "007");
        assert!(canvas.project().google_differences(&[]).is_empty());
    }
    // Nor is another spelling of a formula, or words with the Text format.
    let mut sums = tab(0, "Codes", &[&["=SUM(Costs!A1)&\"a  B\""], &["x"]]);
    sums["data"][0]["rowData"][1]["values"][0]["userEnteredFormat"] =
        json!({"numberFormat": {"type": "TEXT", "pattern": "@"}});
    let costs = tab(7, "Costs", &[&["5"]]);
    let mut typed = Canvas::imports(&[tab(0, "Codes", &[&["1"], &["x"]]), costs.clone()]);
    let formula = "=sum( Costs :: a1 ) & \"a  B\"";
    typed.types(0, A1, formula);
    typed.arrives(2, &[sums, costs]).unwrap();
    assert!(typed.project().google_differences(&[]).is_empty());
    assert_eq!(typed.cell(0, A1), formula);
    let meaning = |formula: &str| merge::meaning(&(formula.into(), Style::default()));
    for (one, other) in [
        (r#"="a  B""#, r#"="a B""#),
        (r#"="a""#, r#"="A""#),
        (r#"='FY "Q 1"'::A1"#, r#"='FY "Q1"'::A1"#),
        ("=$A1", "=A1"),
        ("=1 2", "=12"),
        ("=1Costs::A1", "=1 Costs::A1"),
        ("=IF(TRUE,7,A1())", "=IF(TRUE,7,A1 ())"),
        ("=1E -5", "=1E-5"),
        ("=1 < = 2", "=1 <= 2"),
        (r#"="a" "b""#, r#"="a""b""#),
    ] {
        assert_ne!(meaning(one), meaning(other));
    }
    let tidy = meaning(r#"=IF(a1<=2,Costs::b2:C3,"x y")"#);
    assert_eq!(tidy, meaning(r#"= if( A1 <= 2 , costs :: B2:c3, "x y" )"#));

    // A row that only Google emptied goes.
    assert_eq!(s.project().tables[0].rows, 3);
    assert_eq!(other.project().tables[0].rows, 2);
}

#[test]
fn what_is_hidden_in_google_is_hidden_here_until_someone_shows_it() {
    let hide = |mut sheet: Value| {
        let meta = &mut sheet["data"][0];
        meta["rowMetadata"] = json!([{}, {"hiddenByUser": true}, {}, {}, {"hiddenByUser": true}]);
        meta["columnMetadata"] = json!([{"hiddenByUser": true, "pixelSize": 180}]);
        sheet
    };
    let mut s = Canvas::imports(&[hide(sales("12", "30"))]);
    let hidden = |s: &Canvas, i: usize| {
        let t = &s.project().tables[i];
        [t.hidden_rows.clone(), t.hidden_cols.clone()]
    };
    // The formulas still count it, and it is no edit to send.
    assert_eq!(hidden(&s, 0), [[1].into(), [0].into()]);
    assert_eq!(s.project().results.display(0, Pos::new(1, 3)), "42");
    assert!(s.project().active_visible());
    assert_eq!(s.project().google_outgoing().unwrap().changes.len(), 0);
    // An update leaves tables here as they are, and brings new ones as they are there.
    s.project_mut().unhide(true);
    let sheets = [
        hide(sales("13", "30")),
        hide(tab(9, "More", &[&["1", "2"], &["3", "4"]])),
    ];
    s.arrives(2, &sheets).unwrap();
    assert_eq!(hidden(&s, 0), [[1].into(), [].into()]);
    assert_eq!(hidden(&s, 1), [[1].into(), [0].into()]);
    assert_eq!(s.cell(0, B2), "13");
    // If everything in use is hidden, the next empty row and column can be seen.
    let mut one = tab(0, "Rate", &[&["19%"]]);
    one["data"][0]["rowMetadata"] = json!([{"hiddenByUser": true}, {"hiddenByUser": true}, {}]);
    one["data"][0]["columnMetadata"] = json!([{"hiddenByUser": true}]);
    let red = json!({"backgroundColorStyle": {"rgbColor": {"red": 1}}});
    let values = one["data"][0]["rowData"][0]["values"].as_array_mut();
    values.unwrap().push(json!({ "userEnteredFormat": red }));
    let mut s = Canvas::imports(&[one.clone()]);
    assert_eq!(hidden(&s, 0), [[0, 1].into(), [0].into()]);
    let t = &s.project().tables[0];
    assert!((t.cols, t.rows) == (2, 3) && s.project().active_visible());
    // It comes with its look.
    assert!(t.sheet.style(Pos::new(1, 0)).fill.is_some());
    let said = s.arrives(2, &[one]).unwrap();
    assert_eq!(said, "Already up to date with Google Sheets.");
}

#[test]
fn polish_google_columns_keep_edits_notes_and_dependent_fields_with_their_headings() {
    struct Saved(std::path::PathBuf);
    impl Drop for Saved {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }
    use crate::canvas::{
        filters::Keep,
        pivot::{Every, Group, How, Measure, ShowAs},
        rules::{Rule, Test},
    };
    let c2 = Pos::new(2, 1);
    let d2 = Pos::new(3, 1);
    let old = tab(
        0,
        "Sales",
        &[
            &["Item", "Month", "Amount"],
            &["Pens", "Jan", "10"],
            &["Paper", "Feb", "20"],
            &["Total", "", "=SUM(C2:C3)"],
        ],
    );
    let new = tab(
        0,
        "Sales",
        &[
            &["Item", "Tax", "Month", "Amount"],
            &["Pens", "0", "Jan", "10"],
            &["Paper", "0", "Feb", "20"],
            &["Total", "", "", "=SUM(D2:D3)"],
        ],
    );
    let saved = Saved(std::env::temp_dir().join(uuid::Uuid::new_v4().to_string()));
    let path = saved.0.join("canvases.json");
    let mut s = Canvas::open(path.clone()).unwrap();
    s.initial_layout = false;
    let mut tx = Tx::default();
    s.google_import(book(1, &[old, summary("=SUM(Sales!C2:C3)")]), &mut tx)
        .unwrap();
    s.project_mut().far = Some(Pos::new(2, 3));
    s.add_chart_of(crate::canvas::charts::ChartKind::Pie, &mut tx);
    s.project_mut().chart = None;
    s.project_mut().selected = vec![0];
    s.add_pivot(&mut tx);
    let p = s.project_mut();
    let pivot = p.tables[2].pivot.as_mut().unwrap();
    pivot.rows = vec![Group {
        col: 1,
        every: Every::Unique,
        sort: Default::default(),
        top: None,
        subtotals: false,
    }];
    pivot.values = vec![Measure {
        col: 2,
        how: How::Sum,
        show_as: ShowAs::default(),
    }];
    p.active = (0, c2);
    p.selected.clear();
    p.far = None;
    p.tables[0].sheet.enter(c2, "15");
    p.tables[0].sheet.set_note(c2, Some("Reviewed."));
    p.tables[0].sheet.set_width(2, 208.0);
    p.tables[0].hidden_cols.insert(1);
    p.tables[0].rules.push(Rule {
        area: [2, 2, 1, 2],
        test: Test::More,
        values: vec!["0".into()],
        fill: None,
        color: None,
        bold: true,
    });
    p.tables[0].sort = vec![(2, false)];
    p.keep_rows(0, 2, Some(Keep::Rule(Test::More, vec!["0".into()])));
    p.recalculate();
    s.record();
    s.arrives(2, &[new, summary("=SUM(Sales!D2:D3)")]).unwrap();
    let p = s.project();
    let source = &p.tables[0];
    assert_eq!(
        (source.sheet.input(c2), source.sheet.input(d2)),
        ("Jan", "15")
    );
    assert_eq!(source.sheet.note(d2), Some("Reviewed."));
    assert_eq!(source.sheet.width(3), 208.0);
    assert_eq!(source.hidden_cols, [2].into());
    assert_eq!(source.rules[0].area, [3, 3, 1, 2]);
    assert_eq!(source.sort, [(3, false)]);
    assert!(source.row_visible(1) && source.row_visible(2));
    let pivot = p.tables[2].pivot.as_ref().unwrap();
    assert_eq!((pivot.rows[0].col, pivot.values[0].col), (2, 3));
    assert_eq!(p.charts[0].range.max.col, 3);
    assert_eq!(p.charts[0].series, Some(3));
    assert_eq!(p.active, (0, d2));
    assert_eq!(p.results.display(1, A1), "35");
    s.undo(false, &mut tx);
    assert_eq!(s.cell(0, c2), "15");
    assert_eq!(s.project().tables[0].rules[0].area, [2, 2, 1, 2]);
    assert_eq!(
        s.project().tables[2].pivot.as_ref().unwrap().values[0].col,
        2
    );
    s.undo(true, &mut tx);
    s.leave(&mut tx);
    drop(s);
    let s = Canvas::open(path).unwrap();
    assert_eq!(s.cell(0, d2), "15");
    assert_eq!(s.project().tables[0].sheet.note(d2), Some("Reviewed."));
    assert_eq!(
        s.project().tables[2].pivot.as_ref().unwrap().values[0].col,
        3
    );
    assert_eq!(s.agreed().0, 2);
}

#[test]
fn polish_google_columns_leading_and_multiple_insertions_keep_formula_sources() {
    let mut s = Canvas::imports(&[sales("10", "20"), summary("=SUM(Sales!B2:B3)")]);
    let mut tx = Tx::default();
    s.project_mut().far = Some(Pos::new(1, 3));
    s.add_chart_of(crate::canvas::charts::ChartKind::Donut, &mut tx);
    s.project_mut().chart = None;
    s.project_mut().active = (0, B2);
    s.project_mut().far = None;
    s.types(0, B2, "15");
    let new = tab(
        0,
        "Sales",
        &[
            &["Code", "Item", "Tax", "Amount"],
            &["P1", "Pens", "0", "10"],
            &["P2", "Paper", "0", "20"],
            &["", "Total", "", "=SUM(D2:D3)"],
        ],
    );
    s.arrives(2, &[new, summary("=SUM(Sales!D2:D3)")]).unwrap();
    let p = s.project();
    assert_eq!(
        (s.cell(0, A2), s.cell(0, B2), s.cell(0, Pos::new(3, 1))),
        ("P1", "Pens", "15")
    );
    assert_eq!(p.charts[0].range.min.col, 1);
    assert_eq!(p.charts[0].range.max.col, 3);
    assert_eq!(p.charts[0].series, Some(3));
    assert_eq!(p.results.display(1, A1), "35");
    assert!(s.google.review.is_none());
}

#[test]
fn polish_google_columns_refuse_an_oversized_remap_without_changing_the_canvas() {
    let mut s = Canvas::imports(&[sales("10", "20")]);
    let mut tx = Tx::default();
    s.project_mut().far = Some(Pos::new(1, 3));
    s.add_chart(&mut tx);
    s.project_mut().tables[0].cols = 99;
    let before = Snapshot::capture(s.project());
    let range = s.project().charts[0].range;
    let active = s.project().active;
    let new = tab(
        0,
        "Sales",
        &[
            &["Code", "Item", "Tax", "Amount"],
            &["P1", "Pens", "0", "10"],
            &["P2", "Paper", "0", "20"],
            &["", "Total", "", "=SUM(D2:D3)"],
        ],
    );
    assert!(s.arrives(2, &[new]).unwrap_err().contains("column limit"));
    assert_eq!(Snapshot::capture(s.project()), before);
    assert_eq!(s.project().charts[0].range, range);
    assert_eq!(s.project().active, active);
    assert_eq!(s.agreed().0, 1);
}

#[test]
fn polish_google_columns_confirmed_local_growth_uses_the_ordinary_sync_path() {
    use crate::canvas::google::send::{Change, Sent};
    let mut s = Canvas::imports(&[sales("10", "20")]);
    let mut tx = Tx::default();
    s.project_mut().active = (0, B2);
    s.project_mut().change_structure("col-right").unwrap();
    s.types(0, Pos::new(2, 0), "Tax");
    let new = tab(
        0,
        "Sales",
        &[
            &["Item", "Amount", "Tax"],
            &["Pens", "10", "1"],
            &["Paper", "20", "2"],
            &["Total", "=SUM(B2:B3)", ""],
        ],
    );
    let confirmed = Change {
        tab: 0,
        at: (2, 0),
        from: (String::new(), Style::default()),
        to: ("Tax".into(), Style::default()),
        note: None,
        again: false,
    };
    let sent = Sent::Done {
        sent: 1,
        calculated: 0,
        differ: 0,
        turned: 0,
    };
    s.google_merge_quietly(&book(2, &[new]), Some((sent, vec![confirmed])), &mut tx)
        .unwrap();
    assert_eq!(s.cell(0, Pos::new(2, 1)), "1");
    assert_eq!(s.agreed().0, 2);
    assert_eq!(s.project().tables[0].cols, 3);
}

#[test]
fn polish_google_columns_incoming_numbers_do_not_inherit_synthetic_text_blanks() {
    let old = tab(0, "Stock", &[&["SKU", "Bin"], &["A1", "B1"], &["A2", "B2"]]);
    let mut s = Canvas::imports(&[old]);
    s.project_mut().active = (0, A1);
    s.project_mut().far = Some(B3);
    s.format("text", &mut Tx::default());
    let new = tab(
        0,
        "Stock",
        &[
            &["SKU", "Quantity", "Bin"],
            &["A1", "3", "B1"],
            &["A2", "5", "B2"],
        ],
    );
    s.arrives(2, &[new]).unwrap();
    assert_eq!(s.cell(0, B2), "3");
    assert_eq!(s.project().results.display(0, B3), "5");
    assert_eq!(s.project().tables[0].sheet.style(A2).format, Format::Text);
    assert_eq!(
        s.project().tables[0].sheet.style(Pos::new(2, 1)).format,
        Format::Text
    );
    assert_ne!(s.project().tables[0].sheet.style(B2).format, Format::Text);
    assert!(s.google.review.is_none());
}

#[test]
fn formatting_widths_and_freezes_merge_one_by_one() {
    let tab = |width: f32, format: Value, b1: Value, frozen: u32| {
        let number = json!({"numberValue": 4800});
        let a1 = json!({"userEnteredValue": number, "userEnteredFormat": format});
        let props =
            json!({"sheetId": 0, "title": "Sales", "gridProperties": {"frozenRowCount": frozen}});
        json!({"properties": props, "data": [{
            "columnMetadata": [{"pixelSize": width as u32}],
            "rowData": [{"values": [a1, {"userEnteredValue": b1}]}]
        }]})
    };
    let one = json!({"numberValue": 1});
    let mut s = Canvas::imports(&[tab(180.0, json!({}), one, 0)]);
    let t = &mut s.project_mut().tables[0];
    t.sheet.enter(A1, "$4800");
    t.sheet.restyle(Rect::cell(A1), |style| style.bold = true);
    t.sheet.set_width(1, 200.0);
    t.freeze_col = true;
    let red = json!({"textFormat": {"foregroundColor": {"red": 1.0}}});
    let said = s.arrives(2, &[tab(DEFAULT_COL_WIDTH, red, json!({}), 1)]);
    assert_eq!(said.unwrap(), "Updated 2 cells from Google Sheets.");
    let t = &s.project().tables[0];
    let style = t.sheet.style(A1);
    assert!(style.bold && style.color.is_some() && t.sheet.input(A1) == "$4800");
    // Google emptied the column that was resized here.
    let widths = (t.cols, t.sheet.width(0), t.sheet.width(1));
    assert_eq!(widths, (2, DEFAULT_COL_WIDTH, 200.0));
    assert!(t.freeze_col && t.freeze_row);
    let percent = json!({"numberFormat": {"type": "PERCENT"}});
    let later = tab(DEFAULT_COL_WIDTH, percent, json!({}), 1);
    let said = s.arrives(3, &[later]).unwrap();
    assert!(said.contains("Kept your version of 1 cell"), "{said}");
    let style = s.project().tables[0].sheet.style(A1);
    assert_eq!(style.format, Format::Currency);
}

#[test]
fn fx9_bold_and_color_merges_keep_automatic_formats_and_decimal_preferences() {
    for (format, shown) in [
        ("fraction", "1 3/4"),
        ("pattern:0.00E+00", "1.750E+00"),
        ("auto", "1.750"),
    ] {
        let at = Pos::new(1, 0);
        let original = tab(0, "Sales", &[&["1.75", "=A1"]]);
        let mut s = Canvas::imports(&[original.clone()]);
        s.project_mut().tables[0]
            .sheet
            .restyle(Rect::cell(at), |style| style.decimals = Some(3));
        s.project_mut().active = (0, A1);
        s.format(format, &mut Tx::default());
        s.record();
        let before = s.project().tables[0].sheet.style(at);
        assert_eq!(before.format, Format::Auto);
        assert_eq!(s.project().results.display(0, at), shown);
        let mut bold = original.clone();
        bold["data"][0]["rowData"][0]["values"][1]["userEnteredFormat"] =
            json!({"textFormat": {"bold": true}});
        assert_eq!(
            s.arrives(2, &[bold.clone()]).unwrap(),
            "Updated 1 cell from Google Sheets."
        );
        let style = s.project().tables[0].sheet.style(at);
        assert_eq!((style.format, style.decimals), (Format::Auto, Some(3)));
        assert!(style.bold);
        assert_eq!(s.project().results.display(0, at), shown);
        let mut color = bold.clone();
        color["data"][0]["rowData"][0]["values"][1]["userEnteredFormat"]["backgroundColor"] =
            json!({"red": 1.0});
        s.arrives(3, &[color.clone()]).unwrap();
        let colored = s.project().tables[0].sheet.style(at);
        assert_eq!((colored.format, colored.decimals), (Format::Auto, Some(3)));
        assert!(colored.bold && colored.fill.is_some());
        s.undo(false, &mut Tx::default());
        assert_eq!(s.project().tables[0].sheet.style(at), style);
        s.undo(false, &mut Tx::default());
        assert_eq!(s.project().tables[0].sheet.style(at), before);
        s.undo(true, &mut Tx::default());
        s.undo(true, &mut Tx::default());
        s.arrives(4, &[color]).unwrap();
        assert_eq!(s.project().tables[0].sheet.style(at), colored);
        s.types(0, A1, "2.25");
        assert_eq!(s.project().tables[0].sheet.style(at).format, Format::Auto);
        assert_eq!(
            s.project().results.display(0, at),
            match format {
                "fraction" => "2 1/4",
                "auto" => "2.250",
                _ => "2.250E+00",
            }
        );
    }
}

#[test]
fn fx9_merged_automatic_fraction_and_precision_survive_reopening() {
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let path = dir.join("canvases.json");
    let original = tab(0, "Sales", &[&["1.75", "=A1"]]);
    let at = Pos::new(1, 0);
    let mut s = Canvas::open(path.clone()).unwrap();
    let mut tx = Tx::default();
    s.google_import(book(1, &[original.clone()]), &mut tx)
        .unwrap();
    s.project_mut().tables[0]
        .sheet
        .restyle(Rect::cell(at), |style| style.decimals = Some(3));
    s.project_mut().active = (0, A1);
    s.format("fraction", &mut tx);
    let mut bold = original;
    bold["data"][0]["rowData"][0]["values"][1]["userEnteredFormat"] =
        json!({"textFormat": {"bold": true}});
    s.arrives(2, &[bold]).unwrap();
    s.leave(&mut tx);
    drop(s);
    let mut s = Canvas::open(path).unwrap();
    let style = s.project().tables[0].sheet.style(at);
    assert_eq!((style.format, style.decimals), (Format::Auto, Some(3)));
    assert!(style.bold);
    s.types(0, A1, "2");
    s.project_mut().active = (0, A1);
    s.format("auto", &mut tx);
    assert_eq!(s.project().results.display(0, at), "2.000");
    drop(s);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_shorter_tab_leaves_room_for_what_this_canvas_uses_and_survives_a_relaunch() {
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let path = dir.join("canvases.json");
    let mut s = Canvas::open(path.clone()).unwrap();
    let mut tx = Tx::default();
    s.google_import(book(1, &[sales("12", "30")]), &mut tx)
        .unwrap();
    s.add_table(&mut tx);
    s.types(1, A1, "=SUM(Sales::B2:B4)");
    let shorter = tab(0, "Sales", &[&["Item", "Amount"], &["Pens", "12"]]);
    s.arrives(2, &[shorter]).unwrap();
    assert_eq!((s.project().tables[0].rows, s.cell(0, B3)), (4, ""));
    assert_eq!(s.project().results.display(1, A1), "12");
    s.leave(&mut tx);
    assert_eq!(s.save_status().0, "Saved locally");
    drop(s);
    assert_eq!(Canvas::open(path).unwrap().agreed(), (2, true));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_wide_tab_deleted_here_leaves_its_columns_to_the_others() {
    let tabs = |first: usize, last: usize, a1: &str| -> Vec<Value> {
        let row = |n| [vec![a1], vec!["1"; n - 1]].concat();
        let tab = |(id, n)| tab(id, &format!("Tab {id}"), &[&row(n)]);
        let cols = [first, 100, 100, 100, 100, 100, last, 10];
        (0..).zip(cols).map(tab).collect()
    };
    let mut s = Canvas::imports(&tabs(100, 90, "5"));
    s.types(0, A1, "");
    s.record();
    s.project_mut().selected = vec![0];
    s.delete_tables(&mut Tx::default());
    s.arrives(2, &tabs(10, 100, "7")).unwrap();
    assert_eq!((s.project().tables[5].cols, s.agreed().0), (100, 2));
    // Undo brings it back with the cell someone had cleared. That is still their edit.
    for _ in 0..2 {
        s.undo(false, &mut Tx::default());
    }
    assert_eq!(s.project().tables.len(), 8);
    s.arrives(3, &tabs(10, 90, "7")).unwrap();
    assert_eq!((s.cell(0, A1), s.cell(0, A2)), ("", ""));
    assert!(s.agreed().1);
}

#[test]
fn a_tab_that_arrived_empty_keeps_its_room_to_type_in() {
    let empty = tab(0, "New", &[]);
    let mut s = Canvas::imports(&[empty]);
    let room = |s: &Canvas| (s.project().tables[0].cols, s.project().tables[0].rows);
    let before = room(&s);
    s.arrives(2, &[tab(0, "New", &[&["1", "2"]])]).unwrap();
    assert_eq!((room(&s), s.cell(0, A1)), (before, "1"));
}

#[test]
fn a_table_made_smaller_here_stays_smaller() {
    let mut wide = sales("12", "30");
    wide["data"][0]["columnMetadata"] = json!([{}, {"pixelSize": 200}]);
    let mut s = Canvas::imports(&[wide.clone()]);
    let t = &mut s.project_mut().tables[0];
    t.sheet.clear(Rect::new(Pos::new(1, 0), B4));
    t.cols = 1;
    s.arrives(2, &[wide]).unwrap();
    assert_eq!(s.project().tables[0].cols, 1);
}

#[test]
fn an_update_that_cannot_finish_changes_nothing_and_says_why() {
    let mut s = Canvas::imports(&[sales("12", "30")]);
    for i in 1..8 {
        let mut wide = Table::new(&format!("Wide {i}"), Sheet::default());
        wide.cols = 100;
        s.project_mut().tables.push(wide);
        s.project_mut().order.push(i);
    }
    let before = Snapshot::capture(s.project());
    let wider = tab(0, "Sales", &[&["Item", "Amount", "Tax"]]);
    let added = vec![sales("99", "99"), summary("=Sales!B4")];
    for sheets in [vec![wider], added] {
        let error = s.arrives(2, &sheets).unwrap_err();
        assert!(
            error.starts_with("The spreadsheet no longer fits"),
            "{error}"
        );
        assert_eq!(Snapshot::capture(s.project()), before);
        assert_eq!((s.agreed().0, s.project().order.len()), (1, 8));
    }
}

#[test]
fn tabs_added_renamed_and_deleted_in_google_leave_every_formula_reading_the_right_table() {
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let path = dir.join("canvases.json");
    let mut s = Canvas::open(path.clone()).unwrap();
    let mut tx = Tx::default();
    let readers = |a: &str, b: &str| tab(9, "Summary", &[&[a], &[b]]);
    let costs = || tab(7, "Costs", &[&["5"]]);
    let first = tab(0, "Sales", &[&["12"]]);
    let first = [first, costs(), readers("=Sales!A1", "=Costs!A1")];
    s.google_import(book(1, &first), &mut tx).unwrap();
    s.renaming = Some(Rename::Table(1));
    s.title = TextEdit::new("Spending");
    s.end_rename(true);

    let revenue = tab(0, "Revenue", &[&["12"]]);
    let new = tab(11, "Spending", &[&["=Revenue!A1+Costs!A1"]]);
    let later = readers("=Revenue!A1", "=Costs!A1*2");
    let said = s.arrives(2, &[revenue, costs(), later, new]);
    let expected = "Updated 1 cell and added “Spending (2)” from Google Sheets.";
    assert_eq!(said.unwrap(), expected);
    let p = s.project();
    let names: Vec<_> = p.tables.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["Revenue", "Spending", "Summary", "Spending (2)"]);
    assert_eq!(
        (s.cell(2, A1), s.cell(2, A2)),
        ("=Revenue::A1", "=Spending::A1*2")
    );
    assert_eq!(s.cell(3, A1), "=Revenue::A1+Spending::A1");
    let edge = |t: &Table| t.position.get()[0] + t.size()[0];
    let new_x = p.tables[3].position.get()[0];
    assert!(p.tables[..3].iter().all(|t| edge(t) < new_x));

    // Google breaks the readers of a tab it deletes. The table is still here to read.
    let new = tab(11, "Spending", &[&["=#REF!+Costs!A1"]]);
    let said = s.arrives(3, &[costs(), readers("=#REF!", "=Costs!A1*3"), new]);
    let expected = "Updated 1 cell from Google Sheets. Kept “Revenue”, no longer in Google Sheets.";
    assert_eq!(said.unwrap(), expected);
    assert_eq!(
        (s.cell(2, A1), s.cell(2, A2)),
        ("=Revenue::A1", "=Spending::A1*3")
    );
    assert_eq!(s.project().tables[0].sheet_id, None);
    s.leave(&mut tx);
    drop(s);
    let s = Canvas::open(path).unwrap();
    assert_eq!(s.agreed(), (3, true));
    assert_eq!(s.project().results.display(2, A1), "12");
    drop(s);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_table_deleted_here_stays_deleted_and_undo_never_binds_two_tables_to_one_tab() {
    let costs = |title, v| tab(7, title, &[&[v]]);
    let mut s = Canvas::imports(&[costs("Costs", "5"), summary("=Costs!A1")]);
    let mut tx = Tx::default();
    s.record();
    s.project_mut().selected = vec![0];
    s.delete_tables(&mut tx);
    s.record();
    s.arrives(2, &[costs("Spending", "6"), summary("=Spending!A1")])
        .unwrap();
    assert_eq!(
        (s.project().tables.len(), s.cell(0, A1)),
        (1, "=Spending::A1")
    );
    s.undo(false, &mut tx);
    s.undo(false, &mut tx);
    let sheets = [costs("Spending", "6"), summary("=Spending!A1")];
    s.arrives(3, &sheets).unwrap();
    assert_eq!((s.cell(0, A1), s.cell(1, A1)), ("6", "=Costs::A1"));

    // Both sides delete it, undo returns it, then Google returns it as well.
    s.record();
    s.project_mut().selected = vec![0];
    s.delete_tables(&mut tx);
    s.record();
    s.arrives(4, &[summary("=#REF!")]).unwrap();
    s.undo(false, &mut tx);
    s.undo(false, &mut tx);
    s.arrives(5, &sheets).unwrap();
    let ids: Vec<_> = s.project().tables.iter().map(|t| t.sheet_id).collect();
    assert_eq!(ids, [None, Some(9), Some(7)]);
    s.record();
    // Whichever of the two is on the canvas, the file can be saved.
    for redo in [false, false, false, false, true, true, true, true] {
        s.undo(redo, &mut tx);
        let p = s.project();
        let link = p.google.as_ref().unwrap();
        assert!(
            p.tables
                .iter()
                .all(|t| link.matches_table(t.id, t.sheet_id))
        );
    }
}

#[test]
fn a_stand_in_name_is_never_a_real_table_and_a_caught_error_keeps_its_table() {
    let mut s = Canvas::imports(&[tab(7, "Costs", &[&["5"]]), summary("")]);
    let mut tx = Tx::default();
    s.project_mut().selected = vec![0];
    s.delete_tables(&mut tx);
    let taken = "Spending (deleted here)";
    let numbered = (2..11).map(|n| format!("{taken} ({n})"));
    let names = ["Spending", taken].map(String::from);
    for (i, name) in (1..).zip(names.into_iter().chain(numbered)) {
        s.add_table(&mut tx);
        s.project_mut().tables[i].name = name;
        s.types(i, A1, "999");
    }
    let sheets = [tab(7, "Spending", &[&["6"]]), summary("=Spending!A1")];
    s.arrives(2, &sheets).unwrap();
    assert_eq!(s.cell(0, A1), "='Spending (deleted here) (11)'::A1");
    assert_eq!(s.project().results.display(0, A1), "#REF!");
    // Names aren't case sensitive, so this is still the same formula.
    s.types(0, A1, "='SPENDING (Deleted Here) (11)'::A1");
    s.arrives(3, &[tab(7, "Spending", &[&["6"]]), summary("4")])
        .unwrap();
    assert_eq!(s.cell(0, A1), "4");

    let caught = [tab(0, "Sales", &[&["12"]]), summary("=IFERROR(Sales!A1,0)")];
    let mut s = Canvas::imports(&caught);
    let mut broken = summary("=IFERROR(#REF!,0)");
    let shown = &mut broken["data"][0]["rowData"][0]["values"][0];
    shown["effectiveValue"] = json!({"numberValue": 0});
    s.arrives(2, &[broken]).unwrap();
    assert_eq!(s.cell(1, A1), "=IFERROR(Sales::A1,0)");
    assert_eq!(s.project().results.display(1, A1), "12");
    // Text that only mentions the error is an edit like any other.
    let mut quoted = summary(r##"=IFERROR(COLUMN(),"#REF!")"##);
    let shown = &mut quoted["data"][0]["rowData"][0]["values"][0];
    shown["effectiveValue"] = json!({"numberValue": 1});
    let mut s = Canvas::imports(&caught);
    s.arrives(2, &[quoted]).unwrap();
    assert_eq!(s.cell(1, A1), "1");
}

#[test]
fn an_update_can_be_cancelled_or_continue_after_signing_in() {
    let mut rt = build().headless_runtime((900.0, 600.0), rune::Env::new(false, 2.0));
    rt.frame(0.1);
    assert!(!rt.state.available("google-update"));
    rt.update(|s, tx| s.google_import(book(1, &[sales("12", "30")]), tx).unwrap());
    rt.update(|s, tx| s.act("google-visit", tx));
    let url = "https://docs.google.com/spreadsheets/d/book/edit#gid=0";
    assert_eq!(rt.take_url_requests(), [url]);
    rt.update(|s, tx| s.act("google-update", tx));
    rt.frame(0.1);
    assert_eq!(rt.state.google.error, Some(PREVIEW));
    assert!(rt.find("google-try-again").is_some());
    rt.update(|s, _| s.google.error = Some(api::SIGN_IN));
    rt.frame(0.1);
    assert!(rt.find("google-sign-in").is_some());
    rt.update(|s, tx| s.google_completed(Action::SignIn, Ok(Display::default()), tx));
    // It tried again, which a preview can't do.
    assert_eq!(rt.state.google.error, Some(PREVIEW));

    rt.update(|s, _| s.google.busy = Some(Action::Update));
    rt.frame(0.1);
    rt.click("google-cancel");
    rt.frame(0.1);
    assert!(!rt.state.google.open && !rt.state.google.updating);
    let mut late = Display::default();
    late.download = Some(book(2, &[sales("99", "99")]));
    rt.update(|s, tx| s.google_completed(Action::Update, Ok(late), tx));
    assert_eq!(rt.state.cell(0, B2), "12");
    assert!(rt.state.google.busy.is_none() && !rt.state.google.open);
}

#[test]
fn highlighting_comes_from_google_and_stays_when_it_was_changed_here() {
    let mut sheet = sales("12", "30");
    let red = json!({"backgroundColor": {"red": 1.0, "green": 0.8, "blue": 0.8}});
    let rule = |kind: &str, values: &[&str], range: Value| {
        let values: Vec<_> = values
            .iter()
            .map(|v| json!({"userEnteredValue": v}))
            .collect();
        let condition = json!({"type": kind, "values": values});
        json!({"ranges": [range], "booleanRule": {"condition": condition, "format": red}})
    };
    sheet["conditionalFormats"] = json!([
        rule("CUSTOM_FORMULA", &["=A1>1"], json!({})),
        rule(
            "NUMBER_GREATER",
            &["20"],
            json!({"startColumnIndex": 1, "endColumnIndex": 9})
        ),
        rule("NUMBER_LESS", &["=A1"], json!({})),
        rule("TEXT_CONTAINS", &["+A1"], json!({})),
        rule(
            "BLANK",
            &[],
            json!({"startRowIndex": 900, "endRowIndex": 950})
        ),
    ]);
    let mut s = Canvas::imports(&[sheet.clone()]);
    let rules = |s: &Canvas| s.project().tables[0].rules.clone();
    let found = rules(&s);
    assert_eq!(found.len(), 1);
    let (cols, rows) = (s.project().tables[0].cols, s.project().tables[0].rows);
    assert_eq!(found[0].area, [1, cols - 1, 0, rows - 1]);
    assert_eq!(
        (found[0].values[0].as_str(), found[0].fill),
        ("20", Some(Tint::Shade { hue: 0, step: 2 }))
    );

    // Text that is exactly 5 isn't the number.
    for typed in ["5", "'5"] {
        let mut exact = sheet.clone();
        exact["conditionalFormats"] = json!([rule("TEXT_EQ", &[typed], json!({}))]);
        assert_eq!(rules(&Canvas::imports(&[exact]))[0].values, ["'5"]);
    }

    sheet["conditionalFormats"][1]["booleanRule"]["condition"]["values"][0] =
        json!({"userEnteredValue": "25"});
    s.arrives(2, &[sheet.clone()]).unwrap();
    assert_eq!(rules(&s)[0].values, ["25"]);
    s.project_mut().tables[0].rules[0].bold = true;
    sheet["conditionalFormats"] = json!([]);
    s.arrives(3, &[sheet]).unwrap();
    assert!(rules(&s)[0].bold);
}

#[test]
fn notes_come_from_google_and_change_there_unless_they_were_changed_here() {
    let noted = |notes: [&str; 4]| {
        let mut sheet = tab(0, "Costs", &[&["Item", "Cost"], &["Rent", "900"]]);
        for (n, note) in notes
            .into_iter()
            .enumerate()
            .filter(|(_, note)| !note.is_empty())
        {
            sheet["data"][0]["rowData"][n / 2]["values"][n % 2]["note"] = json!(note);
        }
        sheet
    };
    let mut s = Canvas::imports(&[noted(["Per month", "", "Old", "Gone soon"])]);
    let notes = |s: &Canvas| {
        let sheet = &s.project().tables[0].sheet;
        [A1, Pos::new(1, 0), A2, B2].map(|at| sheet.note(at).unwrap_or("").to_owned())
    };
    assert_eq!(notes(&s), ["Per month", "", "Old", "Gone soon"]);
    let sheet = &mut s.project_mut().tables[0].sheet;
    sheet.set_note(A2, Some("Mine"));
    s.arrives(2, &[noted(["Per year", "New", "Theirs", ""])])
        .unwrap();
    assert_eq!(notes(&s), ["Per year", "New", "Mine", ""]);
    // Both sides wrote one, so someone has to choose. Google's version of a cell has its note.
    assert!(s.google.review.as_ref().is_some_and(|list| list.len() == 1));
    s.types(0, A2, "Rents");
    s.google_compare(&[], &mut Tx::default());
    s.google_take(0..1, &mut Tx::default());
    assert_eq!((s.cell(0, A2), notes(&s)[2].as_str()), ("Rent", "Theirs"));
    let sheet = &mut s.project_mut().tables[0].sheet;
    sheet.set_note(A2, Some("Mine"));
    // A new value there leaves the note here alone.
    let mut sheet = noted(["Per year", "New", "Theirs", ""]);
    sheet["data"][0]["rowData"][1]["values"][0]["userEnteredValue"] =
        json!({"stringValue": "Flat"});
    // A note can be on an empty cell below the last value.
    let rows = sheet["data"][0]["rowData"].as_array_mut().unwrap();
    rows.push(json!({}));
    rows.push(json!({"values": [{"note": "More to come"}]}));
    s.arrives(3, &[sheet]).unwrap();
    assert_eq!((s.cell(0, A2), notes(&s)[2].as_str()), ("Flat", "Mine"));
    let t = &s.project().tables[0];
    assert_eq!(
        (t.rows, t.sheet.note(Pos::new(0, 3))),
        (4, Some("More to come"))
    );
}

#[test]
fn merged_cells_stay_here_and_never_hide_what_comes_from_google() {
    let rows = |note: &str, pens: &str| {
        tab(
            0,
            "Sales",
            &[&["Item", "Amount"], &["Pens", pens], &["Notes", note]],
        )
    };
    let mut s = Canvas::imports(&[rows("", "10")]);
    let mut tx = Tx::default();
    s.project_mut().active = (0, Pos::new(0, 2));
    s.project_mut().far = Some(B3);
    s.act("merge-cells", &mut tx);
    let said = |s: &Canvas| s.said.as_ref().unwrap().message.clone();
    assert_eq!(
        said(&s),
        "Merged A3:B3. They stay separate cells in Google Sheets."
    );
    // Nothing to send: the cells themselves are as they were.
    assert_eq!(s.agreed(), (1, false));
    s.arrives(2, &[rows("", "15")]).unwrap();
    s.poll(0.0, &mut tx);
    let areas = |s: &Canvas| s.project().tables[0].merges.saved();
    assert_eq!((areas(&s), s.cell(0, B2)), (vec![[0, 2, 1, 2]], "15"));
    s.arrives(3, &[rows("Late", "15")]).unwrap();
    s.poll(0.0, &mut tx);
    assert_eq!((areas(&s), s.cell(0, B3)), (vec![], "Late"));
    assert!(said(&s).starts_with("Updated 1 cell from Google Sheets. Unmerged A3:B3 in “Sales”"));
    assert_eq!(s.agreed(), (3, false));
}

#[test]
fn rows_that_an_update_brings_join_no_range_on_a_canvas_of_its_own() {
    let orders = |rows: &[[&str; 2]]| {
        let rows: Vec<&[&str]> = rows.iter().map(|row| &row[..]).collect();
        tab(0, "Orders", &rows)
    };
    let mut rows = vec![
        ["Channel", "Amount"],
        ["Online", "10"],
        ["Online", "30"],
        ["Phone", "20"],
        ["Retail", "60"],
    ];
    let mut s = Canvas::imports(&[orders(&rows), summary("=SUM(Orders!B2:B3)")]);
    let level = s.project().usual_level(0, 0);
    let p = s.project_mut();
    p.categorize(0, |c| c.levels.push(level)).unwrap();
    s.record();
    // Someone inserts a row there, so each one below it is another one now.
    rows.insert(2, ["Retail", "5"]);
    s.arrives(2, &[orders(&rows), summary("=SUM(Orders!B2:B4)")])
        .unwrap();
    let p = s.project_mut();
    p.google = None;
    p.tables[0].sheet.enter(B2, "11");
    p.recalculate();
    s.record();
    let p = s.project();
    assert_eq!(p.tables[1].sheet.input(A1), "=SUM(Orders::B2:B4)");
    assert_eq!(p.results.display(1, A1), "46");
}
