use super::*;
use crate::canvas::{Rename, Table, build, google::Snapshot};
use crate::engine::{Format, Pos, Rect, Sheet, sheet::DEFAULT_COL_WIDTH};
use serde_json::{Value, json};

const A1: Pos = Pos::new(0, 0);
const A2: Pos = Pos::new(0, 1);
const B2: Pos = Pos::new(1, 1);
const B3: Pos = Pos::new(1, 2);
const B4: Pos = Pos::new(1, 3);

// A tab as the Sheets API describes it, from what someone typed.
fn tab(id: i32, title: &str, rows: &[&[&str]]) -> Value {
    let cell = |v: &&str| match v.parse::<f64>() {
        _ if v.is_empty() => json!({}),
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
        assert_eq!((self.google.open, self.google.updating), (waiting, waiting));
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
    let both = format!("Updated 1 cell from Google Sheets. {kept} there.");
    assert_eq!(said, both);
    assert_eq!((s.cell(0, B2), s.cell(0, B3)), ("15", "35"));
    assert_eq!(s.agreed(), (4, true));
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
    s.undo(false, &mut Tx::default());
    assert_eq!(s.project().tables.len(), 8);
    s.arrives(3, &tabs(10, 90, "7")).unwrap();
    assert_eq!((s.cell(0, A1), s.cell(0, A2)), ("", ""));
    assert!(s.agreed().1);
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
    let mut renamed = sales("99", "99");
    renamed["properties"]["title"] = "Revenue".into();
    let wider = tab(0, "Sales", &[&["Item", "Amount", "Tax"]]);
    for (sheets, reason) in [
        (vec![renamed], "Tabs were added, renamed or deleted"),
        (vec![sales("99", "99"), summary("1")], "Tabs were added"),
        (vec![wider], "The spreadsheet no longer fits"),
    ] {
        let error = s.arrives(2, &sheets).unwrap_err();
        assert!(error.starts_with(reason), "{error}");
        assert_eq!(Snapshot::capture(s.project()), before);
        assert_eq!(s.agreed().0, 1);
    }
}

#[test]
fn an_update_can_be_cancelled_or_continue_after_signing_in() {
    let mut rt = build().headless_runtime((900.0, 600.0), rune::Env::new(false, 2.0));
    rt.frame(0.1);
    assert!(!rt.state.available("google-update"));
    rt.update(|s, tx| s.google_import(book(1, &[sales("12", "30")]), tx).unwrap());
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
