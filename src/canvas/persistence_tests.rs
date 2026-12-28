use super::charts::ChartKind;
use super::*;
use serde_json::{Value, json};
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
        opened(Canvas::open(self.path()).unwrap())
    }
}

fn opened(state: Canvas) -> Window {
    let mut rt = build()
        .with_state(state)
        .headless_runtime((1330.0, 740.0), Env::new(false, 2.0));
    rt.use_clipboard(&rune::clipboard::memory());
    rt.frame(FRAME);
    Window { rt }
}

#[test]
fn daily_copies_keep_changed_days_only_and_never_more_than_seven() {
    use std::time::{Duration, UNIX_EPOCH};
    let file = Workspace::new();
    assert_eq!(file.open().rt.request_close(), rune::CloseResponse::Close);
    let original = fs::read(file.path()).unwrap();
    let base = 1_700_000_000;
    let open = |at| {
        drop(
            Canvas::open_with_copy(file.path(), UNIX_EPOCH + Duration::from_secs(at), |_, _| {
                false
            })
            .unwrap(),
        );
    };
    open(base);
    let first = persistence::copies::list(&file.path()).unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(fs::read(&first[0].path).unwrap(), original);
    open(base + 86400);
    assert_eq!(persistence::copies::list(&file.path()).unwrap().len(), 1);
    let mut data: Value = serde_json::from_slice(&original).unwrap();
    data["projects"][0]["name"] = "Changed today".into();
    fs::write(file.path(), data.to_string()).unwrap();
    open(base + 1);
    assert_eq!(persistence::copies::list(&file.path()).unwrap().len(), 1);
    assert_eq!(fs::read(&first[0].path).unwrap(), original);
    for day in 2..=11 {
        data["projects"][0]["name"] = format!("Day {day}").into();
        fs::write(file.path(), data.to_string()).unwrap();
        open(base + day * 86400);
    }
    let copies = persistence::copies::list(&file.path()).unwrap();
    assert_eq!(copies.len(), 7);
    assert_eq!(
        (copies[0].at, copies[6].at),
        (base + 11 * 86400, base + 5 * 86400)
    );
    assert!(!first[0].path.exists());
    assert_eq!(
        fs::read(&copies[0].path).unwrap(),
        fs::read(file.path()).unwrap()
    );
}

#[test]
fn daily_copies_offer_recovery_once_keep_broken_bytes_and_save_restored_edits() {
    use std::time::{Duration, UNIX_EPOCH};
    let file = Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-B2");
    w.keys("6200\n");
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
    drop(w);
    let now = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    drop(Canvas::open_with_copy(file.path(), now, |_, _| false).unwrap());
    for broken in [
        b"{".to_vec(),
        fs::read(file.path()).unwrap()[..100].to_vec(),
    ] {
        fs::write(file.path(), &broken).unwrap();
        let declined = Canvas::open_with_copy(file.path(), now, |_, when| {
            assert!(when.contains("2023"));
            false
        })
        .err()
        .unwrap()
        .to_string();
        assert!(declined.contains("last good copy") && declined.contains("2023"));
        assert_eq!(fs::read(file.path()).unwrap(), broken);
        let calls = std::cell::Cell::new(0);
        let state = Canvas::open_with_copy(file.path(), now, |copy, when| {
            calls.set(calls.get() + 1);
            assert!(copy.path.exists() && when.contains("2023"));
            true
        })
        .unwrap();
        let mut w = opened(state);
        assert_eq!(calls.get(), 1);
        assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "6200");
        let message = w.rt.state.said.as_ref().unwrap().message.clone();
        let saved = message
            .split(" is kept in ")
            .nth(1)
            .unwrap()
            .split(". Automatic")
            .next()
            .unwrap();
        assert_eq!(fs::read(saved).unwrap(), broken);
        assert_eq!(
            w.rt.take_announcements()
                .iter()
                .filter(|a| a.0 == message)
                .count(),
            1
        );
        w.rt.frame(FRAME);
        assert!(w.rt.take_announcements().iter().all(|a| a.0 != message));
        w.rt.click("table-0-B2");
        w.keys("6300\n");
        assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
        drop(w);
        let w = opened(Canvas::open_with_copy(file.path(), now, |_, _| false).unwrap());
        assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "6300");
        assert!(w.rt.state.said.is_none());
        drop(w);
        let mut good: Value = serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap();
        good["projects"][0]["tables"][0]["sheet"]["cells"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|c| c[0] == 1 && c[1] == 1)
            .unwrap()[2] = "6200".into();
        fs::write(file.path(), good.to_string()).unwrap();
    }
}

#[test]
fn daily_copies_never_offer_newer_formats_and_do_not_copy_repairs() {
    use std::time::{Duration, UNIX_EPOCH};
    let file = Workspace::new();
    assert_eq!(file.open().rt.request_close(), rune::CloseResponse::Close);
    let now = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let mut data: Value = serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap();
    data["projects"][0]["tables"][0]["sheet"]["cells"]
        .as_array_mut()
        .unwrap()
        .push(json!([999, 999, "Bad", {}]));
    fs::write(file.path(), data.to_string()).unwrap();
    drop(Canvas::open_with_copy(file.path(), now, |_, _| panic!("not invalid JSON")).unwrap());
    assert!(persistence::copies::list(&file.path()).unwrap().is_empty());
    data["projects"][0]["tables"][0]["sheet"]["cells"]
        .as_array_mut()
        .unwrap()
        .pop();
    fs::write(file.path(), data.to_string()).unwrap();
    drop(Canvas::open_with_copy(file.path(), now, |_, _| false).unwrap());
    data["version"] = (persistence::VERSION + 1).into();
    let bytes = data.to_string();
    fs::write(file.path(), &bytes).unwrap();
    assert!(Canvas::open_with_copy(file.path(), now, |_, _| panic!("newer format")).is_err());
    assert_eq!(fs::read_to_string(file.path()).unwrap(), bytes);
}

#[test]
fn daily_copies_background_launch_returns_without_a_dialog_and_releases_the_lock() {
    use std::time::{Duration, UNIX_EPOCH};
    let file = Workspace::new();
    assert_eq!(file.open().rt.request_close(), rune::CloseResponse::Close);
    let now = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    drop(Canvas::open_with_copy(file.path(), now, |_, _| false).unwrap());
    fs::write(file.path(), "{").unwrap();
    let error = Canvas::open_for_launch(file.path(), now, true, |_, _| panic!("background dialog"))
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("last good copy"));
    assert_eq!(fs::read_to_string(file.path()).unwrap(), "{");
    let state = Canvas::open_for_launch(file.path(), now, false, |_, _| true).unwrap();
    assert_eq!(state.project().tables[0].sheet.input(B2), "$4800");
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

fn deferred_library() -> Workspace {
    let file = Workspace::new();
    let mut w = file.open();
    w.rt.update(|s, tx| {
        let mut data = Table::new("Data", Sheet::default());
        data.sheet.enter(Pos::new(0, 0), "7");
        data.sheet.enter(Pos::new(1, 0), "=A1*2");
        let mut linked = Table::new("Linked", Sheet::default());
        linked.position.set([500.0, 0.0]);
        linked.sheet.enter(Pos::new(0, 0), "=Data::B1+1");
        s.projects
            .push(Project::new("Later".into(), vec![data, linked]));
        s.changed();
        tx.request_poll();
    });
    w.rt.frame(FRAME);
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
    drop(w);
    file
}

#[test]
fn sp5_closed_canvases_calculate_on_visit_and_keep_saved_inputs() {
    let file = deferred_library();
    let mut w = file.open();
    assert!(w.rt.state.projects[0].results.ready());
    assert!(!w.rt.state.projects[1].results.ready());
    assert_eq!(
        w.rt.state.projects[1].tables[0].sheet.input(Pos::new(1, 0)),
        "=A1*2"
    );
    w.rt.click("project-1");
    w.rt.frame(FRAME);
    assert!(w.rt.state.project().results.ready());
    assert_eq!(
        w.rt.state.project().results.value(1, Pos::new(0, 0)),
        crate::engine::Value::Num(15.0)
    );
    w.rt.click("table-0-A1");
    w.keys("8\n");
    assert_eq!(
        w.rt.state.project().results.value(1, Pos::new(0, 0)),
        crate::engine::Value::Num(17.0)
    );
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
    drop(w);
    let w = file.open();
    assert_eq!(w.rt.state.current, 1);
    assert!(!w.rt.state.projects[0].results.ready());
    assert_eq!(
        w.rt.state.project().results.value(1, Pos::new(0, 0)),
        crate::engine::Value::Num(17.0)
    );
}

#[cfg(unix)]
#[test]
fn sp5_agents_read_closed_canvas_results_without_switching() {
    let file = deferred_library();
    let mut w = file.open();
    let id = w.rt.state.projects[1].tables[1].id;
    assert!(!w.rt.state.projects[1].results.ready());
    let read = w
        .agent(
            "read_table",
            serde_json::json!({"table":id.to_string(),"range":"A1","plain":true}),
        )
        .unwrap();
    assert_eq!(read["rows"][0][0].as_f64(), Some(15.0));
    assert_eq!(w.rt.state.current, 0);
    assert!(w.rt.state.projects[1].results.ready());
}

#[cfg(unix)]
#[test]
fn sp5_listing_closed_pie_charts_is_a_safe_first_request() {
    let file = deferred_library();
    let mut w = file.open();
    w.rt.update(|s, tx| {
        let p = &mut s.projects[1];
        for (at, text) in [
            (Pos::new(0, 1), "Rent"),
            (Pos::new(1, 1), "15"),
            (Pos::new(0, 2), "Food"),
            (Pos::new(1, 2), "10"),
        ] {
            p.tables[0].sheet.enter(at, text);
        }
        let mut chart =
            charts::Chart::new(0, Rect::new(Pos::new(0, 1), Pos::new(1, 2)), [0.0, 300.0]);
        chart.kind = charts::ChartKind::Pie;
        p.charts.push(chart);
        p.recalculate();
        s.changed();
        tx.request_poll();
    });
    w.rt.frame(FRAME);
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
    drop(w);
    let mut w = file.open();
    assert!(!w.rt.state.projects[1].results.ready());
    let listed = w.agent("list_canvases", serde_json::json!({})).unwrap();
    assert!(!listed.is_null());
    assert!(w.rt.state.projects[1].results.ready());
    assert_eq!(w.rt.state.current, 0);
}

#[test]
fn sp5_damaged_closed_canvases_are_repaired_and_the_original_is_kept() {
    let file = deferred_library();
    let mut data = saved(&file);
    data["projects"][1]["tables"][0]["sheet"]["cells"][0][0] = 20.into();
    let count = data["projects"].as_array().unwrap().len();
    let w = repaired(&file, data, "cells");
    assert_eq!(w.rt.state.projects.len(), count);
}

#[test]
#[ignore]
fn sp5_timing_opening_a_formula_library() {
    let file = Workspace::new();
    let mut w = file.open();
    w.rt.update(|s, tx| {
        s.projects = vec![Project::new(
            "Open".into(),
            vec![Table::new("Blank", Sheet::default())],
        )];
        s.current = 0;
        for i in 0..12 {
            let mut t = Table::new("Formulas", Sheet::default());
            (t.cols, t.rows) = (20, 1_000);
            for col in 0..20 {
                for row in 0..1_000 {
                    t.sheet
                        .enter(Pos::new(col, row), &format!("=1+{row}+{col}"));
                }
            }
            s.projects
                .push(Project::new(format!("Closed {i}"), vec![t]));
        }
        s.changed();
        tx.request_poll();
    });
    w.rt.frame(FRAME);
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
    drop(w);
    let mut times = Vec::new();
    for _ in 0..3 {
        let start = std::time::Instant::now();
        let w = file.open();
        times.push(start.elapsed().as_secs_f64() * 1_000.0);
        assert_eq!(w.rt.state.projects.len(), 13);
        drop(w);
    }
    times.sort_by(f64::total_cmp);
    eprintln!("SP-5: open + first frame, 240,000 formulas in closed canvases: {times:?} ms");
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
    let mut data: Value = serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap();
    data["projects"][0]["tables"][0]["sheet"]["cells"]
        .as_array_mut()
        .unwrap()
        .push(json!([999, 999, "Bad", {}]));
    let original = serde_json::to_vec(&data).unwrap();
    fs::write(file.path(), &original).unwrap();
    let mut w = file.open();
    let message = &w.rt.state.said.as_ref().unwrap().message;
    let (_, backup) = message.rsplit_once(" is in ").unwrap();
    assert_eq!(fs::read(backup.trim_end_matches('.')).unwrap(), original);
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
fn snapshot_checks_write_after_immediate_identity_repair() {
    use std::os::unix::fs::MetadataExt;
    let file = Workspace::new();
    let mut w = file.open();
    w.tool("add-chart");
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
    drop(w);
    let mut data: Value = serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap();
    data["projects"][0]["charts"][0]["id"] = Uuid::nil().to_string().into();
    let original = serde_json::to_vec(&data).unwrap();
    fs::write(file.path(), &original).unwrap();
    let mut w = file.open();
    let message = &w.rt.state.said.as_ref().unwrap().message;
    let (_, backup) = message.rsplit_once(" is in ").unwrap();
    assert_eq!(fs::read(backup.trim_end_matches('.')).unwrap(), original);
    let inode = fs::metadata(file.path()).unwrap().ino();
    w.rt.frame(1.0);
    w.wait_save();
    assert_ne!(fs::metadata(file.path()).unwrap().ino(), inode);
    drop(w);
    assert!(file.open().rt.state.said.is_none());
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
fn mixed_objects_canvas_copies_remap_selection_and_positions_reopen() {
    let file = Workspace::new();
    let mut w = file.open();
    w.act("shape-arrow");
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.select_objects(vec![
            layers::Layer::Table(p.tables[0].id),
            layers::Layer::Chart(p.charts[0].id),
        ]);
    });
    w.press(Key::Right);
    w.act("duplicate-canvas");
    let p = w.rt.state.project();
    assert!(p.mixed.contains(&layers::Layer::Table(p.tables[0].id)));
    assert!(p.mixed.contains(&layers::Layer::Chart(p.charts[0].id)));
    let positions = [p.tables[0].position.get(), p.charts[0].position.get()];
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    let p = w.rt.state.project();
    assert_eq!(
        [p.tables[0].position.get(), p.charts[0].position.get()],
        positions
    );
}

#[test]
fn canvas_shapes_reopen_copy_and_reject_invalid_shape_metadata() {
    let file = Workspace::new();
    let mut w = file.open();
    w.act("shape-rounded");
    w.press(Key::Enter);
    w.keys("Saved heading\x1b");
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    assert_eq!(
        w.rt.state.project().charts[0].shape.unwrap().kind,
        shapes::Kind::RoundedRectangle
    );
    w.menu("project-0", "duplicate");
    assert_eq!(
        w.rt.state.project().charts[0].title.as_deref(),
        Some("Saved heading")
    );
    w.rt.frame(1.0);
    drop(w);
    let mut json: serde_json::Value =
        serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap();
    for width in [
        serde_json::json!(0),
        serde_json::json!(-1),
        serde_json::json!("bad"),
    ] {
        json["projects"][0]["charts"][0]["shape"]["width"] = width;
        let bytes = serde_json::to_vec(&json).unwrap();
        fs::write(file.path(), &bytes).unwrap();
        assert!(Canvas::open(file.path()).is_err());
        assert_eq!(fs::read(file.path()).unwrap(), bytes);
    }
}

#[test]
fn canvas_order_reopens_and_remaps_a_pending_cut_to_its_canvas() {
    let file = Workspace::new();
    let mut w = file.open();
    w.menu("project-0", "duplicate");
    let original = w.rt.state.projects[0].id;
    w.rt.click(&format!("canvas-open-{original}"));
    w.rt.click("table-0-D2");
    w.shortcut('x');
    w.menu("project-0", "move-down");
    w.shortcut('z');
    w.act("redo");
    w.rt.click("table-0-D3");
    w.shortcut('v');
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(3, 1)),
        ""
    );
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(3, 2)),
        "=B2-C2"
    );
    assert_eq!(
        w.rt.state.projects[0].tables[0].sheet.input(Pos::new(3, 1)),
        "=B2-C2"
    );
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    assert_eq!(w.rt.state.projects[1].id, original);
    assert_eq!(w.rt.state.project().id, original);
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(3, 1)),
        ""
    );
}

#[test]
fn chart_object_locks_reopen_copy_and_leave_older_objects_unlocked() {
    let file = Workspace::new();
    let mut w = file.open();
    w.act("add-chart");
    w.act("lock");
    w.act("add-text");
    w.keys("Note\x1b");
    w.act("lock");
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    assert!(w.rt.state.project().charts.iter().all(|c| c.locked));
    w.menu("project-0", "duplicate");
    assert!(w.rt.state.project().charts.iter().all(|c| c.locked));
    w.rt.frame(1.0);
    drop(w);
    let mut json: serde_json::Value =
        serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap();
    json["version"] = (persistence::VERSION - 1).into();
    for p in json["projects"].as_array_mut().unwrap() {
        for c in p["charts"].as_array_mut().unwrap() {
            c.as_object_mut().unwrap().remove("locked");
        }
    }
    fs::write(file.path(), serde_json::to_vec(&json).unwrap()).unwrap();
    let w = file.open();
    assert!(
        w.rt.state
            .projects
            .iter()
            .flat_map(|p| &p.charts)
            .all(|c| !c.locked)
    );
}

#[test]
fn object_locks_are_saved_copied_and_old_objects_start_unlocked() {
    let file = Workspace::new();
    let mut w = file.open();
    w.menu("jump-table-0", "lock");
    assert!(
        w.rt.state.project().tables[0].locked,
        "table is locked before saving"
    );
    w.act("add-chart");
    w.rt.click("table-0-title");
    assert!(w.rt.state.project().chart.is_none());
    assert_eq!(w.rt.state.project().selected, [0]);
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    let p = w.rt.state.project();
    assert!(p.tables[0].locked);
    w.menu("project-0", "duplicate");
    let p = w.rt.state.project();
    assert!(p.tables[0].locked);
    w.rt.frame(1.0);
    drop(w);
    let mut json: serde_json::Value =
        serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap();
    json["version"] = (persistence::VERSION - 1).into();
    for p in json["projects"].as_array_mut().unwrap() {
        for object in p["tables"].as_array_mut().unwrap() {
            object.as_object_mut().unwrap().remove("locked");
        }
    }
    fs::write(file.path(), serde_json::to_vec(&json).unwrap()).unwrap();
    let w = file.open();
    assert!(w.rt.state.projects.iter().all(|p| !p.has_locks()));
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
fn object_layers_recover_duplicate_or_missing_saved_entries() {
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
        let w = repaired(&file, json, "drawing order");
        assert_eq!(w.rt.state.project().stacking.len(), 3);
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
fn library_recovery_defaults_missing_zoom_and_repairs_invalid_zoom() {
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
    if cfg!(debug_assertions) {
        w.rt.state.project_mut().zoom = f32::NAN;
        assert_eq!(w.rt.request_close(), rune::CloseResponse::Defer);
    }
    drop(w);
    assert_eq!(fs::read_to_string(file.path()).unwrap(), original);

    for zoom in [0.0, MIN_ZOOM * 0.5, MAX_ZOOM + 1.0] {
        json["projects"][0]["zoom"] = zoom.into();
        fs::write(file.path(), json.to_string()).unwrap();
        assert_eq!(Canvas::open(file.path()).unwrap().project().zoom, 1.0);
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
fn library_recovery_refuses_bad_json_and_future_versions_without_replacing_them() {
    let file = Workspace::new();
    let mut w = file.open();
    w.rt.frame(1.0);
    drop(w);
    let good: serde_json::Value = serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap();
    let mut unknown = good.clone();
    unknown["version"] = 999.into();
    for data in [String::from("{"), unknown.to_string()] {
        fs::write(file.path(), &data).unwrap();
        assert!(Canvas::open(file.path()).is_err());
        assert_eq!(fs::read_to_string(file.path()).unwrap(), data);
    }
}

#[test]
fn atomic_saves_retry_error_stays_visible_and_quitting_protects_edits() {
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
    assert!(w.rt.find("save-error").is_some());
    let notice = persistence::SAVE_FAILED;
    assert_eq!(
        w.rt.take_announcements()
            .iter()
            .filter(|a| a.0 == notice)
            .count(),
        1
    );
    assert_eq!(fs::read(file.path()).unwrap(), last_good);
    w.drag(w.at("table-0-B2"), w.at("table-0-C4"));
    w.rt.frame(10.0);
    assert!(w.rt.find("save-error").is_some());
    assert!(w.rt.take_announcements().iter().all(|a| a.0 != notice));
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
    w.rt.frame(FRAME);
    assert!(w.rt.find("save-error").is_none());
    drop(w);
    assert_eq!(
        file.open().rt.state.project().tables[0].sheet.input(B2),
        "3400"
    );
}

#[test]
fn atomic_saves_sync_before_replacement_and_keep_complete_files_on_failure() {
    use persistence::{Barrier, store_with, sync_barrier};
    use std::{
        cell::RefCell,
        io::{Error, ErrorKind, Write},
    };
    let file = Workspace::new();
    file.open().rt.frame(1.0);
    let old = fs::read(file.path()).unwrap();
    let mut data: Value = serde_json::from_slice(&old).unwrap();
    data["projects"][0]["name"] = "After save".into();
    let new = serde_json::to_vec(&data).unwrap();
    let temp = file
        .path()
        .with_extension(format!("{}.tmp", std::process::id()));
    for failure in [
        None,
        Some(Barrier::File),
        Some(Barrier::BeforeRename),
        Some(Barrier::AfterRename),
    ] {
        fs::write(file.path(), &old).unwrap();
        let order = RefCell::new(Vec::new());
        let result = store_with(
            &file.path(),
            |out| {
                if failure.is_none() {
                    out.write_all(&new[..new.len() / 2])?;
                    return Err(Error::from(ErrorKind::StorageFull));
                }
                out.write_all(&new)
            },
            || {
                assert_eq!(*order.borrow(), [Barrier::File]);
                assert_eq!(fs::read(file.path()).unwrap(), old);
                assert_eq!(fs::read(&temp).unwrap(), new);
                Ok(())
            },
            |barrier, handle| {
                order.borrow_mut().push(barrier);
                if failure == Some(barrier) {
                    return Err(Error::from(ErrorKind::StorageFull));
                }
                sync_barrier(barrier, handle)
            },
        );
        assert_eq!(result.unwrap_err().kind(), ErrorKind::StorageFull);
        let expected = if failure == Some(Barrier::AfterRename) {
            &new
        } else {
            &old
        };
        assert_eq!(&fs::read(file.path()).unwrap(), expected);
        assert!(!temp.exists());
        assert!(Canvas::open(file.path()).is_ok());
    }
    let order = RefCell::new(Vec::new());
    store_with(
        &file.path(),
        |out| out.write_all(&new),
        || Ok(()),
        |barrier, handle| {
            order.borrow_mut().push(barrier);
            sync_barrier(barrier, handle)
        },
    )
    .unwrap();
    assert_eq!(
        *order.borrow(),
        [Barrier::File, Barrier::BeforeRename, Barrier::AfterRename]
    );
    assert_eq!(
        Canvas::open(file.path()).unwrap().project().name,
        "After save"
    );
}

#[test]
#[ignore = "runs only in a subprocess"]
fn atomic_saves_crash_child() {
    use std::io::Write;
    let path = PathBuf::from(std::env::var_os("TABLES_CRASH_PATH").unwrap());
    let stage = std::env::var("TABLES_CRASH_STAGE").unwrap();
    let _held = Canvas::open(path.clone()).unwrap();
    let bytes = fs::read(&path).unwrap();
    persistence::store_with(
        &path,
        |out| {
            out.write_all(&bytes[..bytes.len() / 2])?;
            if stage == "partial" {
                std::process::exit(99)
            }
            out.write_all(&bytes[bytes.len() / 2..])
        },
        || std::process::exit(99),
        persistence::sync_barrier,
    )
    .unwrap();
}

#[test]
fn atomic_saves_a_process_crash_never_replaces_the_previous_library() {
    let file = Workspace::new();
    file.open().rt.frame(1.0);
    let old = fs::read(file.path()).unwrap();
    for stage in ["partial", "synced"] {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "canvas::tests::persistence_tests::atomic_saves_crash_child",
            ])
            .env("TABLES_CRASH_PATH", file.path())
            .env("TABLES_CRASH_STAGE", stage)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(99), "{output:?}");
        assert_eq!(fs::read(file.path()).unwrap(), old);
    }

    let mut w = file.open();
    w.rt.click("table-0-B2");
    w.keys("42\n");
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(
        file.open().rt.state.project().tables[0].sheet.input(B2),
        "42"
    );
}

#[test]
fn atomic_saves_retry_post_rename_sync_and_quitting_still_protects_edits() {
    let file = Workspace::new();
    let mut w = file.open();
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
    drop(w);
    let mut w = file.open();
    persistence::fail_sync(&file.path(), persistence::Barrier::AfterRename, 3);
    w.rt.click("table-0-B2");
    w.keys("6100\n");
    w.rt.frame(1.0);
    w.wait_save();
    assert!(w.rt.state.save_status().2);
    let written = fs::read(file.path()).unwrap();
    w.rt.frame(4.0);
    w.wait_save();
    assert!(w.rt.state.save_status().2);
    assert_eq!(fs::read(file.path()).unwrap(), written);
    assert_eq!(
        w.rt.request_quit(rune::QuitReason::User),
        rune::QuitResponse::Defer
    );
    w.rt.frame(4.0);
    w.wait_save();
    assert!(!w.rt.state.save_status().2);
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
    drop(w);
    assert_eq!(
        file.open().rt.state.project().tables[0].sheet.input(B2),
        "6100"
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
    w.rt.click("data-format");
    w.pick("currency");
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
fn library_recovery_defaults_missing_chart_sizes_and_repairs_invalid_sizes() {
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
    if cfg!(debug_assertions) {
        w.rt.state.project_mut().charts[0].size[0] = f32::NAN;
        assert_eq!(w.rt.request_close(), rune::CloseResponse::Defer);
    }
    drop(w);
    assert_eq!(fs::read_to_string(file.path()).unwrap(), original);

    for size in [
        [charts::MIN_SIZE[0] - 1.0, charts::SIZE[1]],
        [charts::SIZE[0], charts::MAX_SIZE[1] + 1.0],
    ] {
        json["projects"][0]["charts"][0]["size"] = serde_json::json!(size);
        fs::write(file.path(), json.to_string()).unwrap();
        assert!(
            Canvas::open(file.path()).unwrap().project().charts[0].size[0] >= charts::MIN_SIZE[0]
        );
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
fn library_recovery_opens_legacy_files_and_repairs_chart_sources_and_series() {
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
    assert!(Canvas::open(file.path()).unwrap().project().charts[0].unlinked);

    // Column D exists in the table but lies outside this chart's B:C range.
    json["version"] = 3.into();
    let chart = &mut json["projects"][0]["charts"][0];
    chart["range"][2] = 2.into();
    chart["kind"] = serde_json::to_value(ChartKind::Pie).unwrap();
    chart["series"] = 3.into();
    fs::write(file.path(), json.to_string()).unwrap();
    assert_eq!(
        Canvas::open(file.path()).unwrap().project().charts[0].series,
        None
    );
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

pub(super) fn repaired(file: &Workspace, data: Value, expected: &str) -> Window {
    let bytes = serde_json::to_vec(&data).unwrap();
    fs::write(file.path(), &bytes).unwrap();
    let mut w = file.open();
    let message = w.rt.state.said.as_ref().unwrap().message.clone();
    assert!(message.contains(expected), "{message}");
    let (_, backup) = message.rsplit_once(" is in ").unwrap();
    assert_eq!(fs::read(backup.trim_end_matches('.')).unwrap(), bytes);
    let announced = w.rt.take_announcements();
    assert_eq!(announced.iter().filter(|a| a.0 == message).count(), 1);
    w.rt.frame(FRAME);
    assert!(w.rt.take_announcements().iter().all(|a| a.0 != message));
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    assert!(w.rt.state.said.is_none());
    w
}

#[test]
fn library_recovery_keeps_good_entries_when_coordinates_or_values_are_bad() {
    let file = Workspace::new();
    let mut w = file.open();
    w.tool("add-chart");
    w.rt.frame(FRAME);
    w.rt.frame(1.0);
    drop(w);
    let good: Value = serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap();
    for unreadable in [false, true] {
        let mut data = good.clone();
        let bad = [json!(999), json!("bad")][usize::from(unreadable)].clone();
        let p = &mut data["projects"][0];
        p["order"] = json!([bad, 0, 0]);
        p["selected"] = json!([bad, 1, 1]);
        p["active"] = json!([bad, 0, 0]);
        p["charts"][0]["series"] = 99.into();
        if unreadable {
            p["charts"][0]["id"] = bad.clone();
        }
        let mut chart = p["charts"][0].clone();
        chart["table"] = bad.clone();
        p["charts"].as_array_mut().unwrap().push(chart);
        if !unreadable {
            p["stacking"]
                .as_array_mut()
                .unwrap()
                .push(json!({"chart": 1}));
        }
        let t = &mut p["tables"][0];
        let cells = t["sheet"]["cells"].as_array_mut().unwrap();
        cells.push(json!([bad, 1, "Bad", {}]));
        t["sheet"]["widths"] = json!([[0, 150], [bad, 150]]);
        t["sheet"]["notes"] = json!([[1, 1, "Keep"], [bad, 1, "Bad"]]);
        t["heights"] = json!({"1": 40, if unreadable { "bad" } else { "999" }: 40});
        t["hidden_rows"] = json!([1, bad]);
        t["hidden_cols"] = json!([2, bad]);
        t["rules"] =
            json!([{"area":[0,1,0,2],"test":"Filled"}, {"area":[0,bad,0,2],"test":"Filled"}]);
        t["sort"] = json!([[0, true], [bad, false]]);
        t["filter"] = json!({"columns":[[0,{"Rule":["Filled",[]]}], [bad,{"Rule":["Filled",[]]}]]});
        let expected = ["chart data", "One chart couldn’t be read"][usize::from(unreadable)];
        let w = repaired(&file, data, expected);
        let p = w.rt.state.project();
        let t = &p.tables[0];
        assert_eq!(p.order, [0, 1]);
        assert_eq!(p.selected, [1]);
        assert_eq!(t.sheet.input(B2), "$4800");
        assert_eq!(p.tables[1].sheet.input(B2), TOTAL);
        let cells = t.sheet.cells();
        assert!(cells.keys().all(|at| at.col < t.cols && at.row < t.rows));
        assert_eq!(t.sheet.cells()[&B2].note.as_deref(), Some("Keep"));
        assert_eq!((t.sheet.widths().len(), t.sheet.width(0)), (1, 150.0));
        assert_eq!(t.heights, std::collections::BTreeMap::from([(1, 40.0)]));
        assert_eq!(t.hidden_rows.iter().copied().collect::<Vec<_>>(), [1]);
        assert_eq!(t.hidden_cols.iter().copied().collect::<Vec<_>>(), [2]);
        assert_eq!(t.rules.len(), 1);
        assert_eq!(t.sort, [(0, true)]);
        assert_eq!(t.filter.as_ref().unwrap().columns().len(), 1);
        assert_eq!(p.charts[0].series, None);
        assert_eq!(p.charts.len(), if unreadable { 1 } else { 2 });
        if !unreadable {
            assert!(p.charts[1].unlinked);
        }
    }
    let mut data = good.clone();
    data["projects"]
        .as_array_mut()
        .unwrap()
        .insert(0, json!(null));
    data["current"] = 1.into();
    data["sidebar"] = json!("bad");
    data["chart_preview"] = json!({"table": 2, "range": [1, 1, 2, 4]});
    let p = &mut data["projects"][1];
    p["tables"].as_array_mut().unwrap().insert(0, json!(null));
    p["order"] = json!([2, 1, 0]);
    p["active"] = json!([2, 999, 999]);
    p["far"] = json!([999, 999]);
    p["selected"] = json!([]);
    p["charts"][0]["table"] = 1.into();
    p["charts"]
        .as_array_mut()
        .unwrap()
        .insert(0, json!({"kind":"bad"}));
    p["chart"] = 1.into();
    let w = repaired(&file, data, "One table couldn’t be read");
    let p = w.rt.state.project();
    assert_eq!(p.order, [1, 0]);
    let last = Pos::new(3, 5);
    assert_eq!((p.active, p.far), ((1, last), Some(last)));
    assert_eq!(
        (p.chart, p.charts[0].table, p.charts[0].unlinked),
        (Some(0), 0, false)
    );
    assert_eq!(p.tables[0].sheet.input(B2), "$4800");
    assert_eq!(
        w.rt.state.chart_data,
        Some((1, Rect::new(B2, Pos::new(2, 4))))
    );
    drop(w);
    for current in [json!(1), json!(null), json!(999)] {
        let mut data = good.clone();
        data["projects"]
            .as_array_mut()
            .unwrap()
            .push(good["projects"][0].clone());
        if current == 1 {
            data["projects"][1]["name"] = json!(9);
        }
        data["current"] = current;
        data["chart_preview"] = json!({"table": 1, "range": [1, 1, 2, 4]});
        let w = repaired(&file, data, "copy of your library");
        assert!(w.rt.state.chart_data.is_none());
        drop(w);
    }
    let entries = fs::read_dir(file.path().parent().unwrap()).unwrap();
    assert_eq!(
        entries
            .filter(|e| e
                .as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .contains(".recovered-"))
            .count(),
        6
    );
}

#[test]
fn snapshot_checks_reject_outside_cells_without_replacing_the_library() {
    let file = Workspace::new();
    assert_eq!(file.open().rt.request_close(), rune::CloseResponse::Close);
    let mut w = file.open();
    let before = fs::read(file.path()).unwrap();
    w.rt.state.project_mut().tables[0]
        .sheet
        .enter(Pos::new(99, 99), "Bad");
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| w.rt.request_close()));
    assert_eq!(result.is_err(), cfg!(debug_assertions));
    w.rt.state.project_mut().tables[0]
        .sheet
        .put(Pos::new(99, 99), crate::engine::Cell::default());
    drop(w);
    assert_eq!(fs::read(file.path()).unwrap(), before);
}

#[test]
fn library_recovery_keeps_a_chart_preview_on_its_source_after_a_table_is_removed() {
    let file = Workspace::new();
    let mut w = file.open();
    w.tool("add-chart");
    w.rt.frame(1.0);
    drop(w);
    let mut data: Value = serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap();
    let mut other = data["projects"][0]["tables"][1].clone();
    other["id"] = Uuid::new_v4().to_string().into();
    other["name"] = "Other".into();
    let p = &mut data["projects"][0];
    p["tables"].as_array_mut().unwrap().push(other);
    p["tables"][0]["cols"] = 0.into();
    p["charts"][0]["table"] = 1.into();
    p["charts"][0]["range"] = json!([1, 1, 2, 4]);
    p["order"] = json!([0, 1, 2]);
    data["chart_preview"] = json!({"table": 1, "range": [1, 1, 2, 4]});
    let w = repaired(&file, data, "tables");
    assert_eq!(
        w.rt.state.chart_data,
        Some((0, Rect::new(B2, Pos::new(2, 4))))
    );
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), TOTAL);
}

#[test]
fn snapshot_checks_preserve_smaller_table_highlighting_and_metadata() {
    let file = Workspace::new();
    let mut w = file.open();
    w.rt.click("add-table");
    let t = &mut w.rt.state.project_mut().tables[2];
    t.sheet.enter(B2, "42");
    t.sheet.set_width(3, 150.0);
    t.heights.insert(5, 40.0);
    t.sort = vec![(3, true)];
    t.rules.push(
        serde_json::from_value(json!({"area":[1,3,1,5],
        "test":"Filled", "fill":Tint::Red}))
        .unwrap(),
    );
    let (dx, dy) = (t.x(2) - t.x(4), t.y(3) - t.y(6));
    w.rt.frame(FRAME);
    let (x, y) = w.at("table-2-resize");
    w.drag((x, y), (x + dx, y + dy));
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    let t = &w.rt.state.project().tables[2];
    assert_eq!((t.cols, t.rows), (2, 3));
    assert_eq!(t.sheet.input(B2), "42");
    assert_eq!(t.rules[0].area, [1, 1, 1, 2]);
    assert!(t.sheet.widths().is_empty() && t.heights.is_empty() && t.sort.is_empty());
    assert!(w.rt.state.said.is_none());
    drop(w);
    let mut data: Value = serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap();
    data["projects"][0]["tables"][2]["rules"][0]["area"] = json!([1, 3, 1, 5]);
    let w = repaired(&file, data, "highlighting rules");
    assert_eq!(w.rt.state.project().tables[2].rules[0].area, [1, 1, 1, 2]);
}

#[test]
fn library_recovery_follows_unique_pivot_sources_and_detaches_ambiguous_ones() {
    let file = Workspace::new();
    let mut w = file.open();
    let source = w.with_table(
        "Orders",
        &[["Category", "Amount"], ["Food", "12"], ["Food", "4"]],
    );
    w.act("add-pivot");
    w.rt.frame(1.0);
    drop(w);
    let good: Value = serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap();
    let mut data = good.clone();
    data["projects"]
        .as_array_mut()
        .unwrap()
        .push(good["projects"][0].clone());
    data["current"] = 1.into();
    let mut w = repaired(&file, data, "identities");
    let p = w.rt.state.project();
    assert_eq!(p.pivot_source(source + 1), Some(source));
    w.go(source, 1, 1);
    w.keys("20\n");
    assert_eq!(
        w.rt.state.project().results.value(source + 1, B2),
        crate::engine::Value::Num(24.0)
    );
    drop(w);
    let mut data = good;
    data["projects"][0]["tables"][0]["id"] = data["projects"][0]["tables"][source]["id"].clone();
    let w = repaired(&file, data, "pivot tables");
    assert!(w.rt.state.project().tables[source + 1].pivot.is_none());
}
