use super::charts::ChartKind;
use super::*;
use std::{fs, path::PathBuf};

// Each test owns a fresh directory, including the lock file and any backups.
pub(super) struct Workspace(PathBuf);

impl Workspace {
    pub(super) fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "tables-canvas-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    pub(super) fn path(&self) -> PathBuf {
        self.0.join("canvases.json")
    }

    pub(super) fn open(&self) -> Window {
        let state = Canvas::open(self.path()).unwrap();
        let mut rt = build()
            .with_state(state)
            .headless_runtime((1330.0, 740.0), Env::new(false, 2.0));
        rt.use_clipboard(&rune::clipboard::memory());
        rt.frame(FRAME);
        Window { rt }
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).ok();
    }
}

impl Window {
    pub(super) fn wait_save(&mut self) {
        self.rt.update(|s, tx| {
            s.complete_save(true, tx);
        });
    }
}

fn saved(file: &Workspace) -> serde_json::Value {
    serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap()
}

#[test]
fn sp3b_continuous_entries_save_each_five_second_batch() {
    let file = Workspace::new();
    let mut w = file.open();
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
    drop(w);
    let mut w = file.open();
    w.rt.click("table-0-B2");
    for n in 1_000..1_020 {
        w.keys(&format!("{n}\n"));
        w.rt.frame(0.2);
    }
    w.wait_save();
    let cells = saved(&file);
    assert!(
        cells["projects"][0]["tables"][0]["sheet"]["cells"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c[2] == "1000")
    );
    let draft = "Still a draft";
    w.keys(draft);
    w.rt.frame(5.5);
    w.wait_save();
    let cells = saved(&file);
    assert!(
        cells["projects"][0]["tables"][0]["sheet"]["cells"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c[2] == "1019")
    );
    assert!(!cells.to_string().contains(draft));
    assert!(w.rt.state.editing.is_some());
    assert_eq!(w.rt.state.input.text, draft);
}

#[test]
fn sp3b_a_lunch_break_draft_does_not_hold_committed_edits() {
    let file = Workspace::new();
    let mut w = file.open();
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
    drop(w);
    let original = fs::read(file.path()).unwrap();
    let mut w = file.open();
    w.rt.click("table-0-B2");
    w.keys("6400\n");
    let draft = "Not committed";
    w.keys(draft);
    w.rt.frame(4.0);
    w.wait_save();
    assert_eq!(fs::read(file.path()).unwrap(), original);
    w.rt.frame(1.2);
    w.wait_save();
    assert!(
        saved(&file)["projects"][0]["tables"][0]["sheet"]["cells"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c[2] == "6400")
    );
    assert!(!saved(&file).to_string().contains(draft));
    assert!(w.rt.state.editing.is_some());
    assert_eq!(w.rt.state.input.text, draft);
}

#[test]
fn sp3b_a_long_drag_saves_the_content_from_before_its_preview() {
    for action in ["move", "resize"] {
        let file = Workspace::new();
        let mut w = file.open();
        assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
        drop(w);
        let mut w = file.open();
        w.rt.click("table-0-B2");
        w.keys("7000\n");
        if action == "resize" {
            w.rt.update(|s, tx| {
                google_tests::linked(s.project_mut());
                s.changed();
                tx.request_poll();
            });
        }
        let table = &w.rt.state.project().tables[0];
        let (position, cols, rows) = (table.position.get(), table.cols, table.rows);
        let key = if action == "move" {
            "table-0-title"
        } else {
            "table-0-resize"
        };
        let (x, y) = w.at(key);
        let (dx, dy) = if action == "move" {
            (80.0, 40.0)
        } else {
            (104.0, 68.0)
        };
        w.rt.pointer_down(x, y);
        w.rt.pointer_move(x + dx, y + dy);
        w.rt.frame(FRAME);
        assert!(!w.rt.state.settled());
        w.rt.frame(6.0);
        w.wait_save();
        assert!(!w.rt.state.settled());
        let data = saved(&file);
        let table = &data["projects"][0]["tables"][0];
        assert_eq!(
            serde_json::from_value::<[f32; 2]>(table["position"].clone()).unwrap(),
            position
        );
        assert_eq!(table["cols"], cols);
        assert_eq!(table["rows"], rows);
        assert!(
            table["sheet"]["cells"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c[2] == "7000")
        );
        w.rt.pointer_up(x + dx, y + dy);
        w.rt.frame(FRAME);
        w.rt.frame(1.0);
        w.wait_save();
        let data = saved(&file);
        let table = &w.rt.state.project().tables[0];
        assert_eq!(data["projects"][0]["tables"][0]["cols"], table.cols);
        assert_eq!(data["projects"][0]["tables"][0]["rows"], table.rows);
        assert_eq!(
            serde_json::from_value::<[f32; 2]>(
                data["projects"][0]["tables"][0]["position"].clone()
            )
            .unwrap(),
            table.position.get()
        );
    }
}

#[test]
fn sp3_busy_save_keeps_newer_edits_undo_and_quit() {
    let file = Workspace::new();
    let mut w = file.open();
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
    drop(w);
    let original = fs::read(file.path()).unwrap();
    let mut w = file.open();
    let (began, started) = std::sync::mpsc::channel();
    let (go, wait) = std::sync::mpsc::channel();
    w.rt.update(|s, _| s.hold_save(began, wait));
    w.rt.click("table-0-B2");
    w.keys("5100\n");
    w.rt.frame(1.0);
    assert!(w.rt.state.saving());
    assert_ne!(started.recv().unwrap(), std::thread::current().id());
    assert_eq!(fs::read(file.path()).unwrap(), original);
    w.rt.click("table-0-B2");
    w.keys("5200\n");
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "5100");
    w.rt.update(|s, tx| s.undo(true, tx));
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "5200");
    go.send(()).unwrap();
    w.rt.update(|s, tx| {
        s.complete_save(true, tx);
    });
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
    drop(w);
    assert_eq!(
        file.open().rt.state.project().tables[0].sheet.input(B2),
        "5200"
    );
}

#[test]
#[cfg(unix)]
fn sp3_autosave_waits_for_drafts_and_preserves_notes_on_quit() {
    use std::os::unix::fs::MetadataExt;
    let file = Workspace::new();
    let mut w = file.open();
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
    drop(w);
    let mut w = file.open();
    let (began, started) = std::sync::mpsc::channel();
    let (go, wait) = std::sync::mpsc::channel();
    w.rt.update(|s, _| s.hold_save(began, wait));
    w.rt.click("table-0-B2");
    w.keys("5000\n");
    w.rt.click("table-0-B3");
    w.keys("An unfinished draft");
    w.rt.frame(1.0);
    assert!(!w.rt.state.saving());
    w.press(Key::Escape);
    w.rt.frame(1.0);
    assert!(w.rt.state.saving());
    assert_ne!(started.recv().unwrap(), std::thread::current().id());
    go.send(()).unwrap();
    w.rt.update(|s, tx| {
        s.complete_save(true, tx);
    });
    w.rt.frame(1.0);
    assert!(!w.rt.state.saving());
    let inode = fs::metadata(file.path()).unwrap().ino();
    w.rt.update(|s, tx| {
        s.changed();
        tx.request_poll();
    });
    w.rt.frame(FRAME);
    w.rt.frame(1.0);
    w.rt.update(|s, tx| {
        s.complete_save(true, tx);
    });
    assert_eq!(fs::metadata(file.path()).unwrap().ino(), inode);
    w.rt.update(|s, tx| s.act("note", tx));
    w.rt.frame(FRAME);
    w.keys("Keep this note.");
    assert_eq!(
        w.rt.request_quit(rune::QuitReason::User),
        rune::QuitResponse::Quit
    );
    drop(w);
    let w = file.open();
    assert_eq!(
        w.rt.state.project().tables[0].sheet.note(Pos::new(1, 2)),
        Some("Keep this note.")
    );
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "5000");
}

#[test]
fn object_layers_reopen_duplicate_and_migrate_older_order() {
    use layers::Layer;
    let file = Workspace::new();
    let mut w = file.open();
    w.act("add-chart");
    w.act("add-text");
    w.keys("Note\x1b");
    w.rt.click("jump-table-0");
    w.act("bring-front");
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    let p = w.rt.state.project();
    assert_eq!(p.layer_order().last(), Some(&Layer::Table(p.tables[0].id)));
    w.menu("project-0", "duplicate");
    let p = w.rt.state.project();
    assert_eq!(p.layer_order().last(), Some(&Layer::Table(p.tables[0].id)));
    w.rt.frame(1.0);
    drop(w);
    let mut json: serde_json::Value =
        serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap();
    json["version"] = (persistence::VERSION - 1).into();
    fs::write(file.path(), serde_json::to_vec(&json).unwrap()).unwrap();
    let w = file.open();
    let p = w.rt.state.project();
    assert_eq!(p.layer_order().last(), Some(&Layer::Table(p.tables[0].id)));
    drop(w);
    for p in json["projects"].as_array_mut().unwrap() {
        p.as_object_mut().unwrap().remove("stacking");
    }
    fs::write(file.path(), serde_json::to_vec(&json).unwrap()).unwrap();
    let w = file.open();
    let p = w.rt.state.project();
    let order = p.layer_order();
    assert!(matches!(order[0], Layer::Table(_)) && matches!(order[1], Layer::Table(_)));
    assert!(matches!(order[2], Layer::Chart(_)));
}

#[test]
fn object_layers_reject_duplicate_or_missing_saved_entries() {
    let file = Workspace::new();
    let mut w = file.open();
    w.act("add-chart");
    w.rt.frame(1.0);
    drop(w);
    let original: serde_json::Value =
        serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap();
    for duplicate in [false, true] {
        let mut json = original.clone();
        let order = json["projects"][0]["stacking"].as_array_mut().unwrap();
        if duplicate {
            order[1] = order[0].clone();
        } else {
            order.pop();
        }
        fs::write(file.path(), serde_json::to_vec(&json).unwrap()).unwrap();
        assert!(Canvas::open(file.path()).is_err());
    }
}

#[test]
fn sidebar_object_clicks_rename_undo_and_reopen() {
    let file = Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-B2");
    w.run("add-chart");
    w.run("add-text");
    w.keys("Plan\x1b");
    let key = format!("jump-chart-{}", w.rt.state.project().charts[0].id);
    let (x, y) = w.at(&key);
    for _ in 0..2 {
        w.rt.pointer_down(x, y);
        w.rt.pointer_up(x, y);
        w.rt.frame(FRAME);
    }
    assert!(w.rt.state.renaming == Some(Rename::Chart(0)));
    w.keys("Sales\n");
    w.shortcut('z');
    assert_eq!(w.rt.state.project().chart_title(0), "Revenue");
    w.rt.update(|s, tx| s.undo(true, tx));
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(file.open().rt.state.project().chart_title(0), "Sales");
}

#[test]
fn autosave_restores_the_view_styles_and_live_formulas_without_a_close_event() {
    let file = Workspace::new();
    let mut w = file.open();
    w.inland();
    w.rt.click("table-0-rename");
    w.keys("Net sales\n");
    w.rt.click("table-0-B2");
    w.keys("5100\n");
    w.rt.click("table-1-D5");
    w.keys("=NORMSINV(0.5)\n");
    w.rt.click("table-1-C5");
    w.keys("=CONVERT(1,\"m\",\"cm\")\n");
    let (x, y) = w.at("table-0-resize");
    w.drag((x, y), (x, y + 2.0 * view::CELL_H));
    let width = w.rt.state.project().tables[0].sheet.width(0);
    let (x, y) = w.at("table-0-resize-col-0");
    w.drag((x, y), (x + 42.0, y));
    let (x, y) = w.at("table-0-title");
    let [left, top] = w.rt.state.project().tables[0].position.get();
    w.drag((x, y), (x - 28.0, y + 35.0));
    w.drag((240.0, 520.0), (258.0, 502.0));
    w.rt.click("inspector-toggle");
    w.reveal_control("table-tint-Teal");
    w.rt.click("table-banded");
    w.rt.click("table-tint-Teal");
    w.rt.click("sidebar-toggle");
    w.rt.frame(FRAME);
    w.drag(w.at("table-0-B2"), w.at("table-0-C4"));
    w.rt.click("italic");
    w.reveal_control("fill-Purple");
    w.rt.click("fill-Purple");
    w.rt.frame(FRAME);
    w.rt.frame(1.0);
    let cell = w.at("table-0-B2");
    let pan = w.rt.state.project().pan.get();
    w.rt.update(|s, tx| {
        s.complete_save(true, tx);
    });
    assert!(fs::metadata(file.path()).unwrap().len() > 0);
    drop(w);

    let mut w = file.open();
    assert!(!w.rt.state.sidebar && w.rt.state.inspector);
    let p = w.rt.state.project();
    let t = &p.tables[0];
    assert_eq!(p.pan.get(), pan);
    assert_eq!(p.order, [1, 0]);
    assert_eq!(t.position.get(), [left - 28.0, top + 35.0]);
    assert_eq!((t.cols, t.rows), (4, 8));
    assert_eq!(t.sheet.width(0), width + 42.0);
    assert_eq!(w.at("table-0-B2"), cell);
    assert_eq!(p.range().to_string(), "B2:C4");
    assert!(t.banded && t.tint == Tint::Teal);
    assert!(t.sheet.style(B2).italic);
    assert_eq!(t.sheet.style(Pos::new(2, 3)).fill, Some(Tint::Purple));
    assert_eq!(t.name, "Net sales");
    assert_eq!(p.tables[1].sheet.input(B2), "=SUM('Net sales'::B2:B5)");
    assert_eq!(p.tables[1].sheet.input(D5), "=NORMSINV(0.5)");
    assert_eq!(p.results.display(1, D5), "0");
    assert_eq!(
        p.tables[1].sheet.input(Pos::new(2, 4)),
        "=CONVERT(1,\"m\",\"cm\")"
    );
    assert_eq!(p.results.display(1, Pos::new(2, 4)), "$100.00");
    assert_eq!(p.results.display(1, B2), "$12,300.00");

    w.rt.click("table-0-B2");
    w.keys("5200\n");
    assert_eq!(w.rt.state.project().results.display(1, B2), "$12,400.00");
}

#[test]
fn reopening_returns_to_the_current_canvas_and_keeps_deleted_copies_recoverable() {
    let file = Workspace::new();
    let mut w = file.open();
    w.menu("project-0", "duplicate");
    w.rt.click("table-0-B2");
    w.keys("6200\n");
    w.menu("project-1", "delete");
    w.rt.click("new-canvas");
    w.keys("Forecast\n");
    w.rt.click("table-0-B2");
    w.keys("42\n");
    w.rt.click("table-0-title");
    w.rt.frame(FRAME);
    w.rt.frame(1.0);
    drop(w);

    let mut w = file.open();
    assert_eq!(w.rt.state.project().name, "Forecast");
    assert_eq!(w.rt.state.project().selected, [0]);
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "42");
    w.menu("deleted-project-0", "recover");
    assert_eq!(w.rt.state.project().results.display(1, B2), "$13,400.00");
    w.rt.click("project-0");
    assert_eq!(w.rt.state.project().results.display(1, B2), "$12,000.00");
}

#[test]
fn close_and_quit_flush_uncommitted_edits_before_the_autosave_deadline() {
    let file = Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-B2");
    w.keys("6000");
    assert!(w.rt.state.editing.is_some());
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
    drop(w);

    let mut w = file.open();
    assert_eq!(w.rt.state.project().results.display(1, B2), "$13,200.00");
    w.rt.click("table-0-rename");
    w.keys("Sales");
    assert!(w.rt.state.renaming.is_some());
    assert_eq!(
        w.rt.request_quit(rune::QuitReason::User),
        rune::QuitResponse::Quit
    );
    drop(w);

    let w = file.open();
    let p = w.rt.state.project();
    assert_eq!(p.tables[0].name, "Sales");
    assert_eq!(p.tables[1].sheet.input(B2), "=SUM(Sales::B2:B5)");
    assert_eq!(p.results.display(1, B2), "$13,200.00");
}

#[test]
fn wheel_pan_alone_wakes_autosave_and_does_not_snap_back_on_launch() {
    let file = Workspace::new();
    let mut w = file.open();
    w.rt.frame(1.0);
    w.rt.update(|s, tx| {
        s.complete_save(true, tx);
    });
    assert!(file.path().exists());
    let initial = w.rt.state.project().pan.get();
    let mut wheel = WheelEvent::new(-43.0, 7.0).precise(true);
    (wheel.x, wheel.y) = w.at("table-0-B2");
    w.rt.pointer_move(wheel.x, wheel.y);
    w.rt.wheel_event(wheel);
    w.rt.frame(FRAME);
    let pan = w.rt.state.project().pan.get();
    assert_ne!(pan, initial);
    assert!(w.rt.wake_deadline().is_some());
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(file.open().rt.state.project().pan.get(), pan);
}

#[test]
fn reopening_restores_each_canvas_zoom_and_logical_pan() {
    let file = Workspace::new();
    let mut w = file.open();
    let p = w.rt.state.project_mut();
    let contents = google::Snapshot::capture(p);
    p.zoom = 0.5;
    p.pan_to([17.5, -21.25]);
    w.rt.click("new-canvas");
    w.keys("Forecast\n");
    assert_eq!(w.rt.state.project().zoom, 1.0);
    let p = w.rt.state.project_mut();
    p.zoom = MAX_ZOOM;
    p.pan_to([-8.0, -16.0]);
    w.rt.frame(FRAME);
    w.rt.frame(1.0);
    drop(w);

    let w = file.open();
    let p = &w.rt.state.projects[0];
    assert_eq!(p.zoom, 0.5);
    assert_eq!(p.pan.get(), [17.5, -21.25]);
    assert_eq!(google::Snapshot::capture(p), contents);
    let p = w.rt.state.project();
    assert_eq!(p.zoom, MAX_ZOOM);
    assert_eq!(p.pan.get(), [-8.0, -16.0]);
}

#[test]
fn missing_zoom_defaults_to_actual_size_and_invalid_zoom_is_rejected() {
    let file = Workspace::new();
    let mut w = file.open();
    w.rt.frame(1.0);
    drop(w);
    let mut json: serde_json::Value =
        serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap();
    json["projects"][0].as_object_mut().unwrap().remove("zoom");
    json["projects"][0]
        .as_object_mut()
        .unwrap()
        .remove("tables_collapsed");
    let original = json.to_string();
    fs::write(file.path(), &original).unwrap();
    let mut w = file.open();
    assert_eq!(w.rt.state.project().zoom, 1.0);
    assert!(w.rt.state.project().tables_expanded);
    w.rt.state.project_mut().zoom = f32::NAN;
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Defer);
    drop(w);
    assert_eq!(fs::read_to_string(file.path()).unwrap(), original);

    for zoom in [0.0, MIN_ZOOM * 0.5, MAX_ZOOM + 1.0] {
        json["projects"][0]["zoom"] = zoom.into();
        fs::write(file.path(), json.to_string()).unwrap();
        assert!(Canvas::open(file.path()).is_err());
    }
}

#[test]
fn a_second_instance_cannot_stomp_the_workspace() {
    let file = Workspace::new();
    let mut w = file.open();
    w.rt.frame(1.0);
    assert!(Canvas::open(file.path()).is_err());
    w.rt.click("table-0-B2");
    w.keys("1900\n");
    w.rt.frame(1.0);
    assert!(Canvas::open(file.path()).is_err());
    drop(w);
    let w = file.open();
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "1900");
}

#[test]
fn a_lock_released_a_moment_later_still_opens_the_workspace() {
    let file = Workspace::new();
    let held = fs::File::create(file.path().with_extension("lock")).unwrap();
    held.lock().unwrap();
    let release = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(80));
        drop(held);
    });
    assert!(Canvas::open(file.path()).is_ok());
    release.join().unwrap();
}

#[test]
fn bad_or_future_workspaces_are_never_replaced_with_samples() {
    let file = Workspace::new();
    let mut w = file.open();
    w.rt.frame(1.0);
    drop(w);
    let good: serde_json::Value = serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap();
    let mut unknown = good.clone();
    unknown["version"] = 999.into();
    let mut invalid = good.clone();
    invalid["projects"][0]["order"] = serde_json::json!([0, 0]);
    let mut empty = good;
    empty["projects"][0]["tables"][0]["cols"] = 0.into();
    for data in [
        String::from("{"),
        unknown.to_string(),
        invalid.to_string(),
        empty.to_string(),
    ] {
        fs::write(file.path(), &data).unwrap();
        assert!(Canvas::open(file.path()).is_err());
        assert_eq!(fs::read_to_string(file.path()).unwrap(), data);
    }
}

#[test]
fn failed_save_keeps_the_last_good_file_and_retries_without_new_input() {
    let file = Workspace::new();
    let mut w = file.open();
    w.rt.frame(1.0);
    w.rt.update(|s, tx| {
        s.complete_save(true, tx);
    });
    let last_good = fs::read(file.path()).unwrap();
    // Block creation of the temporary file without relying on directory permissions.
    let temp = file
        .path()
        .with_extension(format!("{}.tmp", std::process::id()));
    fs::create_dir(&temp).unwrap();
    w.rt.click("table-0-B2");
    w.keys("3400\n");
    w.rt.frame(1.0);
    w.rt.update(|s, tx| {
        s.complete_save(true, tx);
    });
    assert!(w.rt.state.save_status().2);
    assert_eq!(fs::read(file.path()).unwrap(), last_good);
    // Headless dialogs have no affirmative response to discarding edits.
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Defer);
    assert_eq!(
        w.rt.request_quit(rune::QuitReason::User),
        rune::QuitResponse::Defer
    );
    fs::remove_dir(temp).unwrap();
    w.rt.frame(4.0);
    w.rt.update(|s, tx| {
        s.complete_save(true, tx);
    });
    assert!(!w.rt.state.save_status().2);
    drop(w);
    assert_eq!(
        file.open().rt.state.project().tables[0].sheet.input(B2),
        "3400"
    );
}

#[test]
fn a_blank_resized_table_keeps_its_dimensions_and_styling() {
    let file = Workspace::new();
    let mut w = file.open();
    w.rt.click("add-table");
    let (x, y) = w.at("table-2-resize");
    w.drag((x, y), (x + 104.0, y + view::CELL_H));
    w.rt.click("table-2-E7");
    w.rt.click("inspector-toggle");
    w.rt.click("currency");
    w.rt.click("text-Red");
    w.reveal_control("fill-Blue");
    w.rt.click("fill-Blue");
    w.rt.click("table-2-title");
    w.reveal_control("table-header");
    w.rt.click("table-header");
    w.rt.click("table-gridlines");
    w.rt.frame(FRAME);
    w.rt.frame(1.0);
    drop(w);

    let w = file.open();
    let state = &w.rt.state;
    assert_eq!(state.window, (1330.0, 740.0));
    let t = &state.project().tables[2];
    assert_eq!((t.cols, t.rows), (5, 7));
    assert!(!t.sheet.header && !t.gridlines);
    let style = t.sheet.style(Pos::new(4, 6));
    assert_eq!(style.format, crate::engine::Format::Currency);
    assert_eq!(style.color, Some(Tint::Red));
    assert_eq!(style.fill, Some(Tint::Blue));
}

#[test]
fn a_long_drag_saves_its_final_selection_after_the_first_deadline() {
    let file = Workspace::new();
    let mut w = file.open();
    let (x, y) = w.at("table-0-B2");
    let (a, b) = w.at("table-0-D5");
    w.rt.pointer_move(x, y);
    w.rt.pointer_down(x, y);
    w.rt.frame(FRAME);
    w.rt.frame(1.0);
    w.rt.pointer_move(a, b);
    w.rt.pointer_up(a, b);
    w.rt.frame(FRAME);
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(file.open().rt.state.project().range(), Rect::new(B2, D5));
}

#[test]
fn reopen_preserves_the_selected_chart_and_filtered_frozen_source() {
    let file = Workspace::new();
    let mut w = file.open();
    w.menu("table-0-row-0", "freeze-row");
    w.menu("table-0-col-0", "freeze-col");
    w.rt.state.project_mut().filter_command("filter:0:2");
    w.rt.frame(FRAME);
    w.rt.click("table-0-title");
    w.tool("add-chart");
    w.rt.frame(FRAME);
    w.rt.key(Key::Right.into());
    w.rt.frame(FRAME);
    let chart = &w.rt.state.project().charts[0];
    let (position, range) = (chart.position.get(), chart.range);
    w.rt.frame(1.0);
    drop(w);

    let mut w = file.open();
    let p = w.rt.state.project();
    assert_eq!(p.chart, Some(0));
    assert!(w.rt.find("chart-inspector").is_some());
    assert!(p.tables[0].freeze_row && p.tables[0].freeze_col);
    assert_eq!(p.tables[0].visible_rows().collect::<Vec<_>>(), [0, 2]);
    assert_eq!(p.results.display(1, B2), "$12,000.00");
    assert_eq!(p.charts[0].table, 0);
    assert_eq!(p.charts[0].range, range);
    assert_eq!(p.charts[0].position.get(), position);
    w.menu("project-0", "duplicate");
    w.rt.key(Key::Left.into());
    w.rt.frame(FRAME);
    let s = &w.rt.state;
    assert_eq!(s.projects[0].charts[0].position.get(), position);
    assert_ne!(s.projects[1].charts[0].position.get(), position);
    assert!(s.projects[1].tables[0].filter.is_some());
}

#[test]
fn resized_chart_keeps_its_position_and_size_on_reopen_and_duplicate() {
    let file = Workspace::new();
    let mut w = file.open();
    w.tool("add-chart");
    w.rt.frame(FRAME);
    w.rt.frame(1.0);
    let [x, y] = w.rt.state.project().charts[0].position.get();
    let (gx, gy) = w.at("chart-0-resize-nw");
    w.drag((gx, gy), (gx + 40.0, gy + 20.0));
    w.rt.frame(1.0);
    drop(w);

    let mut w = file.open();
    let check = |p: &Project| {
        let chart = &p.charts[0];
        assert_eq!(chart.position.get(), [x + 40.0, y + 20.0]);
        assert_eq!(chart.size, [charts::SIZE[0] - 40.0, charts::SIZE[1] - 20.0]);
    };
    check(w.rt.state.project());
    w.menu("project-0", "duplicate");
    check(&w.rt.state.projects[1]);
}

#[test]
fn missing_chart_sizes_use_the_default_and_invalid_sizes_never_replace_a_good_file() {
    let file = Workspace::new();
    let mut w = file.open();
    w.tool("add-chart");
    w.rt.frame(FRAME);
    w.rt.frame(1.0);
    drop(w);

    let mut json: serde_json::Value =
        serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap();
    assert_eq!(json["version"], persistence::VERSION);
    json["projects"][0]["charts"][0]
        .as_object_mut()
        .unwrap()
        .remove("size");
    let original = json.to_string();
    fs::write(file.path(), &original).unwrap();
    let mut w = file.open();
    assert_eq!(w.rt.state.project().charts[0].size, charts::SIZE);
    w.rt.state.project_mut().charts[0].size[0] = f32::NAN;
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Defer);
    drop(w);
    assert_eq!(fs::read_to_string(file.path()).unwrap(), original);

    for size in [
        [charts::MIN_SIZE[0] - 1.0, charts::SIZE[1]],
        [charts::SIZE[0], charts::MAX_SIZE[1] + 1.0],
    ] {
        json["projects"][0]["charts"][0]["size"] = serde_json::json!(size);
        fs::write(file.path(), json.to_string()).unwrap();
        assert!(Canvas::open(file.path()).is_err());
    }
}

#[test]
fn chart_inspector_choices_survive_autosave_and_reopen() {
    let file = Workspace::new();
    let mut w = file.open();
    w.drag(w.at("table-0-A1"), w.at("table-0-D5"));
    w.tool("add-chart");
    w.rt.frame(FRAME);

    // Reopen after each action so a series-only change must trigger its own save.
    for (button, kind, preferred) in [
        ("chart-type-bar", ChartKind::Bar, None),
        ("chart-type-line", ChartKind::Line, None),
        ("chart-type-scatter", ChartKind::Scatter, None),
        ("chart-type-pie", ChartKind::Pie, None),
        ("chart-series-2", ChartKind::Pie, Some(2)),
        ("chart-type-donut", ChartKind::Donut, Some(2)),
        ("chart-series-3", ChartKind::Donut, Some(3)),
        ("chart-type-column", ChartKind::Column, Some(3)),
    ] {
        w.rt.click(button);
        w.rt.frame(FRAME);
        w.rt.frame(1.0);
        drop(w);
        w = file.open();
        let chart = &w.rt.state.project().charts[0];
        assert_eq!(chart.kind, kind);
        assert_eq!(chart.range.to_string(), "A1:D5");
        assert_eq!(chart.series, preferred);
        if kind == ChartKind::Scatter {
            assert!(w.rt.find("chart-0-point-C2").is_some());
            assert!(w.rt.find("chart-0-point-B2").is_none());
        }
    }
    let json: serde_json::Value = serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap();
    assert!(json["version"].as_u64().unwrap() > 2);
}

#[test]
fn previous_workspace_format_loads_and_invalid_chart_sources_are_rejected() {
    let file = Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-B2");
    w.keys("7999\n");
    w.rt.frame(1.0);
    drop(w);
    let mut json: serde_json::Value =
        serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap();
    json["version"] = 1.into();
    let project = json["projects"][0].as_object_mut().unwrap();
    project.remove("charts");
    project.remove("chart");
    project.remove("stacking");
    for table in project["tables"].as_array_mut().unwrap() {
        let obj = table.as_object_mut().unwrap();
        obj.remove("filter");
        obj.remove("freeze_row");
        obj.remove("freeze_col");
    }
    fs::write(file.path(), json.to_string()).unwrap();
    let w = file.open();
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "7999");
    drop(w);
    json["version"] = 2.into();
    json["projects"][0]["charts"] = serde_json::json!([{
        "table": 0, "range": [1, 1, 2, 5], "position": [12, 34], "unlinked": false
    }]);
    fs::write(file.path(), json.to_string()).unwrap();
    let w = file.open();
    let chart = &w.rt.state.project().charts[0];
    assert_eq!(chart.kind, ChartKind::Column);
    assert_eq!(chart.series, None);
    assert_eq!(chart.size, charts::SIZE);
    drop(w);

    json["projects"][0]["charts"][0]["range"][2] = 999.into();
    fs::write(file.path(), json.to_string()).unwrap();
    assert!(Canvas::open(file.path()).is_err());
    assert_eq!(fs::read_to_string(file.path()).unwrap(), json.to_string());

    // Column D exists in the table but lies outside this chart's B:C range.
    json["version"] = 3.into();
    let chart = &mut json["projects"][0]["charts"][0];
    chart["range"][2] = 2.into();
    chart["kind"] = serde_json::to_value(ChartKind::Pie).unwrap();
    chart["series"] = 3.into();
    fs::write(file.path(), json.to_string()).unwrap();
    assert!(Canvas::open(file.path()).is_err());
    assert_eq!(fs::read_to_string(file.path()).unwrap(), json.to_string());
}

#[test]
fn reopened_chart_preview_can_still_be_cancelled() {
    let file = Workspace::new();
    let mut w = file.open();
    w.drag(w.at("table-0-B2"), w.at("table-0-B4"));
    w.tool("add-chart");
    w.rt.frame(FRAME);
    w.rt.click("chart-edit");
    w.rt.frame(FRAME);
    w.drag(w.at("table-1-A1"), w.at("table-1-B3"));
    let draft = Some((1, Rect::new(Pos::new(0, 0), Pos::new(1, 2))));
    assert_eq!(w.rt.state.chart_data, draft);
    w.rt.frame(1.0);
    drop(w);

    let mut w = file.open();
    assert_eq!(w.rt.state.chart_data, draft);
    w.rt.click("chart-cancel");
    w.rt.frame(FRAME);
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
    drop(w);

    let w = file.open();
    let s = &w.rt.state;
    assert_eq!(s.chart_data, None);
    assert_eq!(s.project().charts[0].table, 0);
    assert_eq!(s.project().charts[0].range.to_string(), "B2:B4");
}
