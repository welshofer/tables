use super::google::Auto;
use super::google::{Baseline, Link, Snapshot};
use super::persistence_tests::Workspace;
use super::*;
use crate::engine::sheet::DEFAULT_COL_WIDTH;
use std::fs;

#[cfg(target_os = "macos")]
#[test]
fn google_dialog_blocks_canvas_edits_and_previews_never_start_authentication() {
    let mut w = Window::open();
    let before = Snapshot::capture(w.rt.state.project());
    w.rt.click("google-settings");
    w.rt.frame(FRAME);
    assert!(w.rt.find("google-panel").is_some());
    w.rt.click("google-configure");
    w.rt.frame(FRAME);
    assert!(w.rt.find("google-error").is_some());
    assert!(w.rt.state.google.busy.is_none());
    w.keys("text");
    w.rt.key(Key::Delete.into());
    assert!(w.rt.state.editing.is_none());
    w.rt.key(Key::Escape.into());
    w.rt.frame(FRAME);
    assert!(!w.rt.state.google.open);
    assert_eq!(before, Snapshot::capture(w.rt.state.project()));
}

#[cfg(target_os = "macos")]
#[test]
fn selected_file_is_a_preview_and_account_details_never_enter_the_workspace() {
    let file = Workspace::new();
    let mut w = file.open();
    w.rt.state.google.configured = true;
    w.rt.state.google.account = Some("private@example.com".into());
    w.rt.state.google.selected = Some(google::Spreadsheet {
        name: "Private file".into(),
        id: "spreadsheet-id".into(),
        tabs: vec!["First".into(), "Second".into()],
        sheet_ids: vec![0, 42],
        editable: false,
        version: 27,
    });
    w.rt.click("google-settings");
    w.rt.frame(FRAME);
    for key in [
        "google-account",
        "google-pick",
        "google-selection",
        "google-disconnect",
    ] {
        assert!(w.rt.find(key).is_some(), "{key}");
    }
    w.rt.click("google-close");
    w.rt.frame(1.0);
    w.wait_save();
    assert!(!w.rt.state.google.open);
    assert!(w.rt.state.project().google.is_none());
    let json = fs::read_to_string(file.path()).unwrap();
    for private in [
        "private@example.com",
        "spreadsheet-id",
        "Private file",
        "refresh_token",
    ] {
        assert!(!json.contains(private));
    }
}

pub(super) fn linked(p: &mut Project) -> Link {
    p.tables[0].sheet_id = Some(0);
    p.tables[1].sheet_id = Some(42);
    let link = Link {
        adding: vec![],
        twins: vec![],
        spreadsheet_id: "sales".into(),
        account_id: "test-account".into(),
        last_seen_version: Some(20),
        baseline: Some(Baseline {
            version: 19,
            synced_at_ms: 1_700_000_000_000,
            snapshot: Snapshot::capture(p),
        }),
        live: Auto::Off,
        undone: 0,
        turning: vec![],
    };
    p.google = Some(link.clone());
    link
}

#[test]
fn library_recovery_stops_automatic_sending_and_refuses_unreadable_google_mapping() {
    let file = Workspace::new();
    let mut w = file.open();
    linked(w.rt.state.project_mut());
    w.rt.frame(1.0);
    drop(w);
    let good: serde_json::Value = serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap();
    for hidden in [false, true] {
        let mut data = good.clone();
        data["projects"][0]["google"]["live"] = serde_json::to_value(Auto::Both).unwrap();
        if hidden {
            data["projects"][0]["tables"][0]["hidden_rows"] = serde_json::json!([1, 999]);
        } else {
            let cells = data["projects"][0]["tables"][0]["sheet"]["cells"]
                .as_array_mut()
                .unwrap();
            cells.iter_mut().find(|c| c[0] == 1 && c[1] == 1).unwrap()[2] = serde_json::Value::Null;
        }
        let mut w = super::persistence_tests::repaired(&file, data, "Automatic syncing is off");
        assert_eq!(
            w.rt.state.project().google.as_ref().unwrap().live,
            Auto::Off
        );
        w.rt.frame(4.0);
        drop(w);
        assert_eq!(
            file.open().rt.state.project().google.as_ref().unwrap().live,
            Auto::Off
        );
    }
    for id in [serde_json::Value::from("bad"), (-1).into()] {
        let mut data = good.clone();
        data["projects"][0]["tables"][0]["sheet_id"] = id;
        let bytes = data.to_string();
        fs::write(file.path(), &bytes).unwrap();
        assert!(Canvas::open(file.path()).is_err());
        assert_eq!(fs::read_to_string(file.path()).unwrap(), bytes);
    }
}

#[test]
fn an_order_that_google_does_not_have_yet_survives_closing_the_app() {
    let file = Workspace::new();
    let mut w = file.open();
    let link = linked(w.rt.state.project_mut());
    w.rt.update(|s, _| s.moves(0, false, [2, 2], 1));
    let moved = w.rt.state.project().tables[0].clone();
    assert!(link.has_local_changes(w.rt.state.project()));
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    assert!(w.rt.state.project().tables[0].same(&moved));
    // Back in its place, nothing is left to send.
    w.rt.update(|s, _| s.moves(0, false, [2, 2], 1));
    let p = w.rt.state.project();
    assert!(!p.google.as_ref().unwrap().has_local_changes(p));
}

#[test]
fn snapshots_ignore_local_view_state_and_keep_original_inputs_including_hidden_rows() {
    let mut s = Canvas::new();
    let p = s.project_mut();
    let original = Snapshot::capture(p);
    p.active = (0, B2);
    p.filter_command("filter:0:2");
    assert!(!p.tables[0].row_visible(1));
    p.pan_to([61.0, 12.0]);
    p.order.reverse();
    p.tables[0].position.set([40.0, 52.0]);
    p.tables[0].sheet.set_width(0, DEFAULT_COL_WIDTH);
    p.tables[0].sheet.set_width(5, 200.0);
    p.charts.push(charts::Chart::new(0, p.range(), [0.0; 2]));
    p.recalculate();
    assert_eq!(Snapshot::capture(p), original);

    let tab = |i: usize| {
        original
            .tables
            .iter()
            .find(|t| t.id == p.tables[i].id)
            .unwrap()
    };
    let input = |i| {
        &tab(i)
            .cells
            .iter()
            .find(|(c, r, _, _)| (*c, *r) == (1, 1))
            .unwrap()
            .2
    };
    assert_eq!(input(0), "$4800");
    assert_eq!(input(1), TOTAL);
    p.tables[0].sheet.enter(B2, "$9999");
    assert_ne!(Snapshot::capture(p), original);
    p.tables[0].sheet.enter(B2, "$4800");
    assert_eq!(Snapshot::capture(p), original);
}

#[test]
fn blank_table_shape_formatting_widths_and_freezes_are_shared() {
    let mut p = Project::new("Canvas".into(), vec![Table::new("Table", Sheet::default())]);
    let original = Snapshot::capture(&p);
    p.tables[0].cols += 1;
    p.tables[0].rows += 2;
    p.tables[0].freeze_col = true;
    p.tables[0].freeze_row = true;
    p.tables[0].sheet.set_width(1, 132.0);
    p.tables[0]
        .sheet
        .restyle(Rect::new(B2, B2), |style| style.bold = true);
    let changed = Snapshot::capture(&p);
    assert_ne!(original, changed);
    let tab = &changed.tables[0];
    assert_eq!((tab.cols, tab.rows), (5, 8));
    assert!(tab.freeze_col && tab.freeze_row);
    assert_eq!(tab.widths, [(1, 132.0)]);
    assert_eq!(tab.cells.len(), 1);
    assert!(tab.cells[0].2.is_empty() && tab.cells[0].3.bold);
}

#[test]
fn pending_edits_survive_restart_without_advancing_the_agreement() {
    let file = Workspace::new();
    let mut w = file.open();
    let agreed = linked(w.rt.state.project_mut());
    w.rt.frame(FRAME);
    w.rt.frame(1.0);
    w.wait_save();
    assert_eq!(w.rt.state.save_status().0, "Saved");
    w.rt.click("table-0-rename");
    w.keys("Net sales\n");
    w.rt.click("add-table");
    w.rt.frame(1.0);
    w.wait_save();
    assert_eq!(w.rt.state.save_status().0, "Saved locally");
    drop(w);

    let mut w = file.open();
    let p = w.rt.state.project();
    assert_eq!(p.google.as_ref(), Some(&agreed));
    assert_eq!(p.tables[0].sheet_id, Some(0));
    assert_eq!(p.tables[1].sheet_id, Some(42));
    assert_eq!(p.tables[2].sheet_id, None);
    assert_eq!(p.tables[1].sheet.input(B2), "=SUM('Net sales'::B2:B5)");
    assert!(w.rt.find("project-google-0").is_some());
    assert_eq!(w.rt.state.save_status().0, "Saved locally");
    w.menu("project-0", "duplicate");
    let copy = w.rt.state.project();
    assert!(copy.google.is_none());
    assert!(w.rt.find("project-google-1").is_none());
    assert!(copy.tables.iter().all(|t| t.sheet_id.is_none()));
    w.menu("project-0", "delete");
    w.rt.frame(1.0);
    drop(w);

    let mut w = file.open();
    assert_eq!(w.rt.state.save_status().0, "Saved");
    w.menu("deleted-project-0", "recover");
    w.rt.frame(1.0);
    w.wait_save();
    assert_eq!(w.rt.state.project().google.as_ref(), Some(&agreed));
    assert_eq!(w.rt.state.save_status().0, "Saved locally");
}

#[test]
fn one_canvas_per_document_including_deleted_canvases_but_tab_ids_are_per_document() {
    let file = Workspace::new();
    let mut w = file.open();
    linked(w.rt.state.project_mut());
    w.menu("project-0", "duplicate");
    let p = w.rt.state.project_mut();
    let mut link = linked(p);
    link.spreadsheet_id = "another-spreadsheet".into();
    link.baseline = None;
    p.google = Some(link);
    w.rt.frame(FRAME);
    w.rt.frame(1.0);
    w.wait_save();
    assert_eq!(w.rt.state.save_status().0, "Saved locally");
    w.menu("project-0", "delete");
    w.rt.frame(1.0);
    drop(w);

    let mut w = file.open();
    let good = fs::read(file.path()).unwrap();
    let p = w.rt.state.project_mut();
    p.google.as_mut().unwrap().spreadsheet_id = "sales".into();
    w.rt.state.changed();
    w.rt.frame(FRAME);
    w.rt.frame(1.0);
    w.wait_save();
    assert!(w.rt.state.save_status().2);
    assert_eq!(fs::read(file.path()).unwrap(), good);
}

#[test]
fn invalid_links_and_baselines_cannot_replace_a_good_workspace() {
    let file = Workspace::new();
    let mut w = file.open();
    linked(w.rt.state.project_mut());
    w.rt.frame(FRAME);
    w.rt.frame(1.0);
    w.wait_save();
    let good = fs::read(file.path()).unwrap();
    w.rt.state.project_mut().tables[1].sheet_id = Some(0);
    w.rt.state.changed();
    w.rt.frame(FRAME);
    w.rt.frame(1.0);
    w.wait_save();
    assert!(w.rt.state.save_status().2);
    assert_eq!(fs::read(file.path()).unwrap(), good);
    drop(w);

    for (path, value) in [
        ("/google", serde_json::Value::Null),
        ("/google/account_id", "".into()),
        ("/google/spreadsheet_id", " ".into()),
        ("/tables/0/sheet_id", (-1).into()),
        ("/tables/0/sheet_id", serde_json::Value::Null),
        ("/tables/0/sheet_id", 21.into()),
        ("/tables/0/id", Uuid::new_v4().to_string().into()),
        ("/tables/1/sheet_id", 0.into()),
        ("/google/baseline/version", 21.into()),
        (
            "/google/baseline/snapshot/id",
            Uuid::new_v4().to_string().into(),
        ),
        ("/google/baseline/snapshot/tables/0/cells/0/1", 100.into()),
        (
            "/google/baseline/snapshot/tables/0/widths",
            serde_json::json!([[0, -1]]),
        ),
    ] {
        let mut data: serde_json::Value = serde_json::from_slice(&good).unwrap();
        *data["projects"][0].pointer_mut(path).unwrap() = value;
        let bytes = serde_json::to_vec(&data).unwrap();
        fs::write(file.path(), &bytes).unwrap();
        assert!(Canvas::open(file.path()).is_err(), "{path}");
        assert_eq!(fs::read(file.path()).unwrap(), bytes);
    }
}
