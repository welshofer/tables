use super::*;
use crate::canvas::{build, google::Snapshot};
use crate::engine::Pos;
use serde_json::{Value, json};

fn downloaded(file: Spreadsheet, sheets: &[Value]) -> Display {
    Display {
        configured: true,
        account: Some("test@example.com".into()),
        account_id: Some("account-id".into()),
        selected: Some(file.clone()),
        download: Some(Import::read(file, "account-id".into(), sheets).unwrap()),
        warning: None,
        ..Display::default()
    }
}

#[test]
fn search_and_return_reopen_the_matching_canvas_by_id_without_network_or_reimport() {
    let mut rt = build().headless_runtime((900.0, 600.0), rune::Env::new(false, 2.0));
    rt.frame(0.1);
    rt.click("google-settings");
    rt.update(|s, tx| s.google_completed(Action::Pick, Ok(picked()), tx));
    rt.frame(0.1);
    rt.update(|s, tx| {
        s.project_mut().tables[0].sheet.enter(Pos::new(0, 0), "900");
        s.project_mut().recalculate();
        s.switch_project(0, tx);
    });
    rt.frame(0.1);
    rt.click("google-settings");
    rt.update(|s, tx| {
        let listing = Display {
            configured: true,
            account: Some("test@example.com".into()),
            account_id: Some("account-id".into()),
            files: Some(vec![
                File {
                    id: "other".into(),
                    name: "Budget".into(),
                    editable: true,
                },
                File {
                    id: "id-test".into(),
                    name: "Život 2026".into(),
                    editable: false,
                },
            ]),
            ..Display::default()
        };
        s.google_completed(Action::Load, Ok(listing), tx);
    });
    rt.frame(0.1);
    assert!(rt.state.google.selected.is_none());
    rt.click("google-search");
    rt.key(rune::Key::Text("žIV".into()).into());
    rt.frame(0.1);
    assert!(rt.find("google-file-0").is_none());
    assert!(rt.find("google-file-1").is_some());
    rt.key(rune::Key::Enter.into());
    rt.frame(0.1);
    assert!(!rt.state.google.open);
    assert_eq!(rt.state.current, 1);
    assert_eq!(rt.state.projects.len(), 2);
    assert_eq!(rt.state.project().tables.len(), 3);
    assert_eq!(
        rt.state.project().tables[0].sheet.input(Pos::new(0, 0)),
        "900"
    );
    rt.click("google-settings");
    assert!(rt.state.google.search.text.is_empty());
    rt.click("google-file-0");
    assert_eq!(rt.state.google.error, Some(PREVIEW));
    assert_eq!(rt.state.projects.len(), 2);
}

#[test]
fn a_cancelled_listing_cannot_replace_the_browser_or_switch_projects() {
    let mut s = Canvas::new();
    let mut tx = Tx::default();
    s.google_open(&mut tx);
    let mut first = picked();
    first.download = None;
    s.google_completed(Action::SignIn, Ok(first), &mut tx);
    assert_eq!(s.google.files.len(), 1);
    s.google.busy = Some(Action::Load);
    s.google_close(&mut tx);
    s.google_completed(Action::Load, Ok(Display::default()), &mut tx);
    assert!(s.google.busy.is_none());
    assert!(!s.google.open);
    assert_eq!(s.google.files[0].id, "id-test");
    assert_eq!(s.projects.len(), 1);
    s.google.cancel = Arc::default();
    s.google_open(&mut tx);
    s.google_completed(
        Action::Disconnect,
        Ok(Display {
            configured: true,
            ..Display::default()
        }),
        &mut tx,
    );
    assert!(s.google.files.is_empty());
    assert!(s.google.selected.is_none());
    assert!(s.google.account_id.is_none());
    assert!(s.google.configured);
}

fn picked() -> Display {
    let file = Spreadsheet {
        id: "id-test".into(),
        name: "Sales overview".into(),
        tabs: vec!["Net sales".into(), "Summary".into(), "Empty".into()],
        sheet_ids: vec![0, 35, 2],
        editable: false,
        version: 123,
    };
    let sheets = [
        json!({"properties":{"sheetId":0,"title":"Net sales","gridProperties":{"frozenRowCount":1}},
            "data":[{"rowData":[{"values":[{"userEnteredValue":{"numberValue":12}}]}]},
                    {"startRow":500,"rowData":[{"values":[{"userEnteredValue":{"numberValue":1}}]}]}]}),
        json!({"properties":{"sheetId":35,"title":"Summary"},
        "data":[{"rowData":[{"values":[
            {"userEnteredValue":{"formulaValue":"=SUM('Net sales'!A1:A501)"}},
            {"userEnteredValue":{"formulaValue":"=GOOGLEFINANCE(\"GOOG\")"},"effectiveValue":{"numberValue":7}}
        ]}]}]}),
        json!({"properties":{"sheetId":2,"title":"Empty"}}),
    ];
    downloaded(file, &sheets)
}

#[test]
fn one_spreadsheet_with_22_tabs_opens_one_canvas_with_22_tables() {
    let file = Spreadsheet {
        id: "annual-report".into(),
        name: "Annual report".into(),
        tabs: (1..=22).map(|i| format!("Section {i}")).collect(),
        sheet_ids: (0..22).rev().map(|i| i * 17).collect(),
        editable: true,
        version: 1,
    };
    let mut sheets: Vec<_> = file
        .tabs
        .iter()
        .zip(&file.sheet_ids)
        .map(|(title, id)| {
            json!({
                "properties": {"sheetId": id, "title": title},
                "data": [{"rowData": [{"values": [{"userEnteredValue": {"stringValue": title}}]}]}]
            })
        })
        .collect();
    // A blank calculated result in one tab must not abort the other 21.
    sheets[0]["data"].as_array_mut().unwrap().push(json!({
        "startRow": 46, "startColumn": 4, "rowData": [{"values": [
            {"userEnteredValue": {"formulaValue": "=IFERROR(GOOGLEFINANCE(A1))"}},
            {"effectiveValue": {"numberValue": 42}}
        ]}]
    }));
    let mut s = Canvas::new();
    let mut tx = Tx::default();
    let initial_count = s.projects.len();
    s.viewport = [1000.0, 600.0];
    s.google_open(&mut tx);
    s.google_completed(Action::Pick, Ok(downloaded(file.clone(), &sheets)), &mut tx);
    assert_eq!(s.projects.len(), initial_count + 1);
    let p = s.project();
    assert_eq!(p.name, file.name);
    assert_eq!(p.google.as_ref().unwrap().spreadsheet_id, file.id);
    assert_eq!(p.tables.len(), 22);
    assert!(p.tables.iter().any(|t| t.position.get()[0] > 0.0));
    let [left, top, right, bottom] = p.bounds();
    assert!((right - left) * p.zoom <= s.viewport[0]);
    assert!((bottom - top) * p.zoom <= s.viewport[1]);
    assert_eq!(p.results.display(0, Pos::new(4, 46)), "");
    assert_eq!(p.results.display(0, Pos::new(5, 46)), "42");
    for (i, table) in p.tables.iter().enumerate() {
        assert_eq!(table.name, file.tabs[i]);
        assert_eq!(table.sheet_id, Some(file.sheet_ids[i]));
        assert_eq!(table.sheet.input(Pos::new(0, 0)), file.tabs[i]);
    }

    let imported = Snapshot::capture(p);
    p.tables[0].position.set([-147.0, 271.0]);
    s.switch_project(0, &mut tx);
    s.google_open(&mut tx);
    // A repeat pick returns the file metadata without re-downloading its grid.
    let repeat = Display {
        selected: Some(file),
        configured: true,
        account: s.google.account.clone(),
        ..Display::default()
    };
    s.google_completed(Action::Pick, Ok(repeat), &mut tx);
    assert_eq!(s.projects.len(), initial_count + 1);
    assert_eq!(Snapshot::capture(s.project()), imported);
    assert_eq!(s.project().tables[0].position.get(), [-147.0, 271.0]);
}

#[test]
fn import_switches_canvas_keeps_tabs_and_local_edits_across_relaunch() {
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let path = dir.join("canvases.json");
    let mut rt = build()
        .with_state(Canvas::open(path.clone()).unwrap())
        .headless_runtime((840.0, 500.0), rune::Env::new(false, 2.0));
    rt.frame(0.1);
    let before = Snapshot::capture(rt.state.project());
    rt.click("google-settings");
    rt.update(|s, tx| s.google_completed(Action::Pick, Ok(picked()), tx));
    rt.frame(0.1);
    assert!(!rt.state.google.open);
    assert_eq!(rt.state.current, 1);
    assert_eq!(Snapshot::capture(&rt.state.projects[0]), before);
    let p = rt.state.project();
    assert_eq!(p.name, "Sales overview (2)");
    assert_eq!(
        p.tables.iter().map(|t| t.sheet_id).collect::<Vec<_>>(),
        [Some(0), Some(35), Some(2)]
    );
    assert!(p.tables[0].freeze_row);
    assert_eq!(p.tables[0].rows, 501);
    assert!(p.tables[2].sheet.cells().is_empty());
    let a1 = Pos::new(0, 0);
    assert_eq!(p.results.display(1, a1), "13");
    assert_eq!(p.tables[1].sheet.input(Pos::new(1, 0)), "7");
    let link = p.google.as_ref().unwrap().clone();
    assert_eq!(link.account_id, "account-id");
    assert_eq!(link.last_seen_version, Some(123));
    assert!(!link.has_local_changes(p));
    rt.click("jump-table-1");
    rt.frame(0.1);
    assert_eq!(rt.state.project().active, (1, a1));
    assert!(rt.find("table-1-A1").is_some());
    rt.update(|s, _| {
        s.project_mut().tables[0].sheet.enter(a1, "15");
        s.project_mut().recalculate();
    });
    rt.frame(0.1);
    rt.frame(1.0);
    rt.update(|s, tx| {
        s.complete_save(true, tx);
    });
    assert_eq!(rt.state.save_status().0, "Saved locally");
    drop(rt);
    assert!(
        !std::fs::read_to_string(&path)
            .unwrap()
            .contains("test@example.com")
    );

    let mut s = Canvas::open(path).unwrap();
    let mut tx = Tx::default();
    s.switch_project(0, &mut tx);
    s.google.open = true;
    let mut display = picked();
    display.download = None;
    s.google_completed(Action::Resume, Ok(display), &mut tx);
    assert_eq!(s.current, 1);
    assert_eq!(s.projects.len(), 2);
    assert_eq!(s.project().results.display(1, a1), "16");
    assert_eq!(s.project().google.as_ref(), Some(&link));
    drop(s);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cancel_error_or_deleted_link_never_creates_a_partial_or_duplicate_canvas() {
    let mut s = Canvas::new();
    let mut tx = Tx::default();
    s.google.open = true;
    s.google.busy = Some(Action::Import);
    s.google_cancel(&mut tx);
    s.google_completed(Action::Pick, Ok(picked()), &mut tx);
    assert_eq!(s.projects.len(), 1);
    assert!(s.google.open);

    s.google.cancel = Arc::default();
    let mut failed = picked();
    failed.download = None;
    failed.warning = Some("File changed.");
    s.google_completed(Action::Pick, Ok(failed), &mut tx);
    assert_eq!(s.google.error, Some("File changed."));
    assert!(s.google.selected.is_some());
    assert_eq!(s.projects.len(), 1);

    s.google_completed(Action::Import, Ok(picked()), &mut tx);
    s.switch_project(0, &mut tx);
    s.deleted.push(s.projects.pop().unwrap());
    s.google.open = true;
    s.google_completed(Action::Pick, Ok(picked()), &mut tx);
    assert!(s.google.error.unwrap().contains("Recently Deleted"));
    assert_eq!(s.current, 0);
    assert_eq!(s.projects.len(), 1);
    assert_eq!(s.deleted.len(), 1);
}
