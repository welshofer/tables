use super::*;
use std::{fs, path::PathBuf};

// Each test owns a fresh directory, including the lock file and any backups.
struct Workspace(PathBuf);

impl Workspace {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "tables-canvas-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> PathBuf {
        self.0.join("canvases.json")
    }

    fn open(&self) -> Window {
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

#[test]
fn autosave_restores_the_view_styles_and_live_formulas_without_a_close_event() {
    let file = Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-rename");
    w.keys("Net sales\n");
    w.rt.click("table-0-B2");
    w.keys("5100\n");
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
    w.rt.click("table-banded");
    w.rt.click("table-tint-Teal");
    w.rt.click("sidebar-toggle");
    w.rt.frame(FRAME);
    w.drag(w.at("table-0-B2"), w.at("table-0-C4"));
    w.rt.click("italic");
    w.rt.click("fill-Purple");
    w.rt.frame(FRAME);
    w.rt.frame(1.0);
    let cell = w.at("table-0-B2");
    let pan = w.rt.state.project().pan.get();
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
    let last_good = fs::read(file.path()).unwrap();
    // Block creation of the temporary file without relying on directory permissions.
    let temp = file
        .path()
        .with_extension(format!("{}.tmp", std::process::id()));
    fs::create_dir(&temp).unwrap();
    w.rt.click("table-0-B2");
    w.keys("3400\n");
    w.rt.frame(1.0);
    assert!(w.rt.state.save_status().2);
    assert_eq!(fs::read(file.path()).unwrap(), last_good);
    fs::remove_dir(temp).unwrap();
    w.rt.frame(4.0);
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
    w.rt.click("fill-Blue");
    w.rt.click("table-2-title");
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
