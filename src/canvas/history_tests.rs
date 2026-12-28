use super::*;

#[test]
fn sp4_large_table_edits_undo_redo_and_reopen_with_notes() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    let last = Pos::new(49, 1_999);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[0];
        (t.cols, t.rows) = (50, 2_000);
        let cell = crate::engine::Cell {
            input: "1".into(),
            ..Default::default()
        };
        for col in 0..50 {
            for row in 0..2_000 {
                t.sheet.put(Pos::new(col, row), cell.clone());
            }
        }
        t.sheet.enter(B2, "$5");
        t.sheet.set_note(last, Some("Unchanged note"));
        p.recalculate();
    });
    w.rt.frame(FRAME);
    w.rt.click("table-0-B2");
    w.keys("9\n");
    assert_eq!(w.rt.state.project().results.display(1, B2), "$12.00");
    w.shortcut('z');
    assert_eq!(w.rt.state.project().results.display(1, B2), "$8.00");
    w.rt.update(|s, tx| s.undo(true, tx));
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().results.display(1, B2), "$12.00");
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
    drop(w);
    let w = file.open();
    assert_eq!(w.rt.state.project().results.display(1, B2), "$12.00");
    assert_eq!(
        w.rt.state.project().tables[0].sheet.note(last),
        Some("Unchanged note")
    );
}

#[test]
fn polish_notices_long_messages_can_be_read_in_full_and_reopened() {
    let mut w = Window::open();
    w.rt.set_system_screen_reader(true);
    w.menu("table-0-title", "rename-table");
    let name = "Monthly household budget with every recurring bill, planned expense and shared cost for the whole coming year";
    w.keys(&format!("{name}\n"));
    w.rt.click("table-0-title");
    w.press(Key::Delete);
    let message = w.rt.state.said.as_ref().unwrap().message.clone();
    assert!(message.contains(name));
    w.rt.set_viewport((740.0, 440.0), 2.0);
    w.rt.frame(9.0);
    assert_eq!(
        w.rt.state.said.as_ref().map(|said| &said.message),
        Some(&message)
    );
    w.rt.click("notice-details");
    w.rt.frame(FRAME);
    assert!(w.rt.find("notices-panel").is_some());
    assert!(
        w.rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| node.label() == Some(message.as_str()))
    );
    w.press(Key::Escape);
    assert!(w.rt.find("notices-panel").is_none());
    w.press(Key::Escape);
    assert!(w.rt.state.said.is_none());
    w.run("notices");
    assert!(
        w.rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| node.label() == Some(message.as_str()))
    );
}

#[test]
fn polish_notices_keep_the_last_ten_actions_without_speaking_again() {
    let mut w = Window::open();
    w.rt.set_system_screen_reader(true);
    let mut messages = Vec::new();
    for n in 0..13 {
        w.agent(
            "create_table",
            serde_json::json!({
                "name": format!("Archive {n}"), "rows": [["Item"], ["1"]]
            }),
        )
        .unwrap();
        let message = w.rt.state.said.as_ref().unwrap().message.clone();
        assert_eq!(
            w.rt.take_announcements()
                .iter()
                .filter(|(text, _)| text == &message)
                .count(),
            1
        );
        messages.push(message);
    }
    w.shortcut('k');
    w.keys("Recent Notices\n");
    assert!(w.rt.find("notices-panel").is_some());
    let tree = w.rt.accessibility_tree();
    let kept: Vec<_> = (0..13)
        .filter_map(|i| {
            let key = format!("notice-{i}");
            tree.nodes
                .iter()
                .find(|(_, node)| node.author_id() == Some(key.as_str()))
                .and_then(|(_, node)| node.label())
                .map(str::to_owned)
        })
        .collect();
    assert_eq!(
        kept,
        messages[3..].iter().rev().cloned().collect::<Vec<_>>()
    );
    assert!(
        w.rt.take_announcements()
            .iter()
            .all(|(text, _)| !messages.contains(text))
    );
    let active = w.rt.state.project().active;
    w.press(Key::Escape);
    assert_eq!(w.rt.state.project().active, active);
}

#[test]
fn polish_notices_errors_are_spoken_once_and_edits_are_kept_before_reading() {
    let mut w = Window::open();
    w.rt.set_system_screen_reader(true);
    w.rt.click("table-0-B2");
    w.run("align-left");
    let message = w.rt.state.notice.unwrap().to_owned();
    w.run("align-left");
    w.rt.frame(1.0);
    assert_eq!(
        w.rt.take_announcements()
            .iter()
            .filter(|(text, _)| text == &message)
            .count(),
        1
    );
    w.press(Key::Escape);
    let active = w.rt.state.project().active;
    w.keys("42");
    w.run("notices");
    assert!(w.rt.find("notices-panel").is_some());
    assert_eq!(w.rt.state.project().active, active);
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "42");
    w.press(Key::Escape);
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
}

#[test]
fn polish_notices_panel_shortcuts_do_not_edit_or_copy_the_canvas() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("42\n");
    w.rt.click("table-0-B2");
    w.run("copy-style");
    let range = w.rt.state.project().range();
    w.run("notices");
    for key in ['a', 'c', 'x', 'z', 'v'] {
        w.shortcut(key);
    }
    w.keys("7");
    assert!(w.rt.find("notices-panel").is_some());
    assert_eq!(w.rt.state.project().range(), range);
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "42");
    assert!(w.rt.state.clip.is_none());
    w.press(Key::Escape);
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
}

#[test]
fn polish_notices_unbroken_names_wrap_in_the_rendered_panel() {
    let mut w = Window::open();
    w.menu("table-0-title", "rename-table");
    let name = "X".repeat(250);
    w.keys(&format!("{name}\n"));
    w.rt.click("table-0-title");
    w.press(Key::Delete);
    w.rt.set_viewport((740.0, 440.0), 2.0);
    w.rt.frame(FRAME);
    w.rt.click("notice-details");
    w.rt.frame(FRAME);
    let rect = w.rt.presented("notice-0").unwrap().0;
    assert!(
        rect[3] > 60.0,
        "The unbroken name needs several lines: {rect:?}"
    );
}

#[test]
fn polish_notices_rename_errors_are_announced_and_kept_in_history() {
    let mut w = Window::open();
    w.rt.set_system_screen_reader(true);
    w.menu("table-0-title", "rename-table");
    w.keys("Summary");
    let message = w.rt.state.name_error().unwrap().to_owned();
    w.press(Key::Enter);
    assert_eq!(
        w.rt.take_announcements()
            .iter()
            .filter(|(text, _)| text == &message)
            .count(),
        1
    );
    w.rt.click("notice-details");
    w.press(Key::Escape);
    w.run("notices");
    assert!(
        w.rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| node.label() == Some(message.as_str()))
    );
    assert_eq!(w.rt.state.project().tables[0].name, "Revenue");
}
use std::collections::BTreeMap;

impl Window {
    fn undo(&mut self) {
        self.command('z', false);
    }

    fn redo(&mut self) {
        self.command('z', true);
    }

    pub(super) fn command(&mut self, c: char, shift: bool) {
        let mut ev = rune::KeyEvent::from(Key::Command(c));
        ev.mods.cmd = true;
        ev.mods.shift = shift;
        self.rt.key(ev);
        self.rt.frame(FRAME);
    }

    pub(super) fn table(&self, i: usize) -> &Table {
        &self.rt.state.project().tables[i]
    }

    /// The widths and heights that someone gave the first table.
    fn sizes(&self) -> (BTreeMap<u32, f32>, BTreeMap<u32, f32>) {
        let table = self.table(0);
        (table.sheet.widths().clone(), table.heights.clone())
    }
}

#[test]
fn an_edit_undoes_with_everything_that_read_it_and_returns_to_its_cell() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("5000\n");
    w.rt.click("table-0-B3");
    w.keys("1\n");
    let total = |w: &Window| w.rt.state.project().results.display(1, B2);
    assert_eq!(total(&w), "$9,001.00");
    w.undo();
    assert_eq!(total(&w), "$12,200.00");
    w.undo();
    assert_eq!(w.table(0).sheet.input(B2), "$4800");
    assert_eq!(total(&w), "$12,000.00");
    assert_eq!(w.rt.state.project().active, (0, B2));
    w.undo();
    assert_eq!(total(&w), "$12,000.00", "nothing earlier to undo");
    w.redo();
    w.redo();
    assert_eq!(total(&w), "$9,001.00");

    // A new edit starts a new future.
    w.undo();
    w.rt.click("table-0-C2");
    w.keys("7\n");
    w.redo();
    assert_eq!(w.table(0).sheet.input(Pos::new(1, 2)), "$3200");
    assert_eq!(w.table(0).sheet.input(Pos::new(2, 1)), "7");
}

#[test]
fn each_gesture_is_one_step_and_looking_around_is_none() {
    let mut w = Window::open();
    let place = |w: &Window| {
        let p = w.rt.state.project();
        let chart = p.charts.first().map(|c| (c.position.get(), c.size));
        (
            p.tables[0].position.get(),
            p.tables[0].sheet.width(0),
            chart,
        )
    };
    w.inland();
    w.tool("add-chart");
    w.rt.frame(FRAME);
    let mut seen = vec![place(&w)];
    for (key, dx, dy) in [
        ("table-0-title", -30.0, 44.0),
        ("table-0-resize-col-0", 37.0, 0.0),
        ("chart-0-title", 18.0, -25.0),
        ("chart-0-resize-se", 40.0, 30.0),
    ] {
        let (x, y) = w.at(key);
        w.drag((x, y), (x + dx, y + dy));
        seen.push(place(&w));
        assert_ne!(seen[seen.len() - 1], seen[seen.len() - 2], "{key}");
    }
    // Selecting, raising, panning and zooming are not edits.
    w.rt.click("table-1-B2");
    w.rt.click("table-0-B2");
    w.drag((900.0, 560.0), (922.0, 571.0));
    w.rt.click("zoom-in");
    w.rt.click("inspector-toggle");
    w.rt.frame(FRAME);
    let zoom = w.rt.state.project().zoom;
    for before in seen.iter().rev().skip(1) {
        w.undo();
        assert_eq!(place(&w), *before);
    }
    assert_eq!(w.rt.state.project().zoom, zoom);
    w.undo();
    assert!(w.rt.state.project().charts.is_empty());
    for after in &seen {
        w.redo();
        assert_eq!(place(&w), *after);
    }
}

#[test]
fn a_divider_put_back_is_no_step_and_keeps_what_can_be_redone() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("5000\n");
    w.undo();
    let before = w.sizes();
    let keys = ["table-0-resize-col-1", "table-0-resize-row-1"];
    for (zoom, key) in [1.0, 0.5].into_iter().flat_map(|z| keys.map(|k| (z, k))) {
        w.rt.update(|s, tx| s.zoom_at(zoom, [0.0; 2], tx));
        // With Escape, by dragging it to where it was as far as anyone can see, or by a click that
        // moves a little.
        for (far, end) in [(40.0, None), (40.0, Some(0.4)), (0.9, Some(0.9))] {
            // Later than a double-click.
            w.rt.frame(1.0);
            let (x, y) = w.at(key);
            w.rt.pointer_move(x, y);
            w.rt.pointer_down(x, y);
            w.rt.pointer_move(x + far, y + far);
            w.rt.frame(FRAME);
            assert_eq!(w.sizes() == before, far < 1.0);
            match end {
                Some(end) => w.rt.pointer_move(x + end, y + end),
                None => w.press(Key::Escape),
            }
            w.rt.frame(FRAME);
            let end = end.unwrap_or(far);
            w.rt.pointer_up(x + end, y + end);
            w.rt.frame(FRAME);
            assert_eq!(w.sizes(), before, "{key} {zoom} {far} {end}");
        }
    }
    w.redo();
    assert_eq!(w.table(0).sheet.input(B2), "5000");
}

#[test]
fn a_second_press_on_a_divider_fits_unless_it_moves() {
    let mut w = Window::open();
    let before = w.sizes();
    let twice = |w: &mut Window, key: &str, far: f32, end: f32| {
        w.rt.frame(1.0);
        let (x, y) = w.at(key);
        w.rt.pointer_move(x, y);
        w.rt.pointer_down(x, y);
        w.rt.pointer_up(x, y);
        w.rt.pointer_down(x, y);
        for by in [far, end] {
            w.rt.pointer_move(x + by, y + by);
            w.rt.frame(FRAME);
        }
        w.rt.pointer_up(x + end, y + end);
        w.rt.frame(FRAME);
    };
    twice(&mut w, "table-0-resize-col-1", 40.0, 40.0);
    assert_eq!(w.sizes(), ([(1, 144.0)].into(), [].into()));
    twice(&mut w, "table-0-resize-row-1", 40.0, 40.0);
    // Coming back is not staying.
    twice(&mut w, "table-0-resize-col-1", 40.0, 0.0);
    twice(&mut w, "table-0-resize-row-1", 40.0, 0.0);
    assert_eq!(w.sizes(), ([(1, 144.0)].into(), [(1, 74.0)].into()));
    twice(&mut w, "table-0-resize-row-1", 3.0, 3.0);
    twice(&mut w, "table-0-resize-col-1", 3.0, 3.0);
    let fitted = w.sizes();
    assert!(fitted.0[&1] < 104.0 && fitted.1.is_empty(), "{fitted:?}");
    // Each is one step.
    for _ in 0..4 {
        assert_ne!(w.sizes(), before);
        w.undo();
    }
    assert_eq!(w.sizes(), before);
    // An empty column fits already.
    w.rt.click("add-table");
    w.rt.frame(FRAME);
    twice(&mut w, "table-2-resize-col-1", 0.0, 0.0);
    assert!(w.table(2).sheet.widths().is_empty());
}

#[test]
fn undo_repairs_formulas_in_other_tables_after_a_deletion_and_saves_the_result() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.drag(w.at("table-0-row-2"), w.at("table-0-row-4"));
    w.menu("table-0-row-3", "delete-rows");
    assert_eq!(w.table(0).rows, 3);
    assert_ne!(w.table(1).sheet.input(B2), TOTAL);
    w.undo();
    assert_eq!(w.table(0).rows, 6);
    assert_eq!(w.table(1).sheet.input(B2), TOTAL);
    assert_eq!(w.rt.state.project().results.display(1, B2), "$12,000.00");
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    assert_eq!(w.table(0).rows, 6);
    assert_eq!(w.table(1).sheet.input(B2), TOTAL);
}

#[test]
fn canvases_come_back_whole_but_never_after_deleting_them_for_good() {
    let mut w = Window::open();
    let name = w.rt.state.project().name.clone();
    let said = |w: &Window| w.rt.state.said.as_ref().unwrap().message.clone();
    w.menu("project-0", "delete");
    assert_eq!(said(&w), format!("Moved “{name}” to Recently Deleted."));
    w.undo();
    assert_eq!(said(&w), format!("Brought back “{name}”."));
    w.redo();
    assert_eq!(said(&w), format!("Moved “{name}” to Recently Deleted."));

    let mut w = Window::open();
    w.rt.click("new-canvas");
    w.keys("Forecast\n");
    w.rt.click("table-0-B2");
    w.keys("42\n");
    let id = w.rt.state.project().id;
    w.menu("project-1", "delete");
    assert_eq!(
        (w.rt.state.projects.len(), w.rt.state.deleted.len()),
        (1, 1)
    );
    w.undo();
    assert_eq!(
        (w.rt.state.projects.len(), w.rt.state.deleted.len()),
        (2, 0)
    );
    assert_eq!(w.rt.state.project().id, id);
    assert_eq!(w.table(0).sheet.input(B2), "42");
    w.redo();
    assert_eq!(
        (w.rt.state.projects.len(), w.rt.state.deleted.len()),
        (1, 1)
    );

    // Undoing past its creation takes a canvas away without filling Recently Deleted.
    w.undo();
    for _ in 0..3 {
        w.undo();
    }
    assert_eq!(
        (w.rt.state.projects.len(), w.rt.state.deleted.len()),
        (1, 0)
    );
    for _ in 0..3 {
        w.redo();
    }
    assert_eq!(w.rt.state.project().name, "Forecast");
    assert_eq!(w.table(0).sheet.input(B2), "42");

    // Deleting for good takes its steps too, so undo moves on to the edit before it.
    w.rt.click("project-0");
    w.rt.click("table-0-B2");
    w.keys("5000\n");
    w.menu("project-1", "delete");
    w.menu("deleted-project-0", "purge");
    w.undo();
    assert_eq!(w.rt.state.projects.len(), 1);
    assert_eq!(w.rt.state.project().name, "Sales overview");
    assert_eq!(w.table(0).sheet.input(B2), "$4800");
    w.redo();
    assert_eq!(w.table(0).sheet.input(B2), "5000");

    // The last canvas leaves a blank one behind, which must outlive it.
    w.menu("project-0", "delete");
    w.menu("deleted-project-0", "purge");
    w.undo();
    w.redo();
    assert_eq!(w.rt.state.projects.len(), 1);
    assert_eq!(w.rt.state.project().name, "Canvas 1");
}

#[test]
fn undo_never_crosses_a_moment_that_only_held_a_purged_canvas() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("5000\n");
    w.menu("project-0", "delete");
    w.rt.click("table-0-B2");
    w.keys("keep\n");
    w.menu("project-0", "duplicate");
    w.menu("project-0", "delete");
    w.menu("deleted-project-0", "purge");
    for _ in 0..3 {
        w.undo();
    }
    for _ in 0..3 {
        w.redo();
    }
    assert_eq!(w.rt.state.projects.len(), 1);
    assert_eq!(w.rt.state.project().name, "Canvas 1 copy");
    assert_eq!(w.table(0).sheet.input(B2), "keep");
    assert_eq!(
        w.rt.state.deleted.len(),
        1,
        "the first canvas can still be recovered"
    );
}

#[test]
fn text_fields_keep_their_own_undo_and_a_misplaced_paste_can_be_repeated() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("5000\n");
    w.rt.click("table-0-B3");
    w.keys("12");
    w.undo();
    assert!(w.rt.state.editing.is_some());
    assert_eq!(w.table(0).sheet.input(B2), "5000");
    w.keys("\x1b");

    w.rt.click("table-0-D2");
    w.command('c', false);
    w.rt.click("table-1-D2");
    w.command('v', false);
    w.rt.frame(FRAME);
    assert_eq!(w.table(1).sheet.input(Pos::new(3, 1)), "=B2-C2");
    w.undo();
    w.rt.click("table-0-D3");
    w.command('v', false);
    w.rt.frame(FRAME);
    assert_eq!(w.table(0).sheet.input(Pos::new(3, 2)), "=B3-C3");
}

#[test]
fn shortcuts_edit_menu_names_real_steps_and_keeps_unnamed_changes_honest() {
    let mut w = Window::open();
    assert_eq!(w.item("undo").title(), "Undo");
    assert!(!w.item("undo").is_enabled());
    w.rt.click("table-0-B2");
    w.keys("5000\n");
    assert_eq!(w.item("undo").title(), "Undo Typing");
    w.rt.click("canvas-search");
    assert_eq!(w.item("undo").title(), "Undo");
    assert_eq!(w.item("redo").title(), "Redo");
    w.rt.click("table-0-C2");
    w.choose("undo");
    assert_eq!(w.item("redo").title(), "Redo Typing");
    w.choose("redo");
    assert_eq!(w.table(0).sheet.input(B2), "5000");
    w.rt.click("table-0-C2");
    w.rt.click("table-0-B2");
    w.rt.update(|_, tx| tx.copy("22\t33"));
    w.shortcut('v');
    assert_eq!(w.item("undo").title(), "Undo Paste");
    w.choose("undo");
    w.drag(w.at("table-0-row-1"), w.at("table-0-row-3"));
    w.choose("delete-rows");
    assert_eq!(w.item("undo").title(), "Undo Delete 3 Rows");
    w.choose("undo");
    assert_eq!(w.table(0).rows, 6);
    w.inland();
    let (x, y) = w.at("table-0-title");
    w.drag((x, y), (x + 40.0, y + 40.0));
    assert_eq!(w.item("undo").title(), "Undo Move Table");
    w.choose("undo");
    assert_eq!(w.item("redo").title(), "Redo Move Table");
    w.choose("redo");
    w.rt.update(|s, _| {
        s.project_mut().tables[0]
            .sheet
            .restyle(Rect::cell(B2), |style| style.fill = Some(Tint::Purple));
        s.project_mut().recalculate();
    });
    w.rt.frame(FRAME);
    assert_eq!(w.item("undo").title(), "Undo");
    w.choose("undo");
    assert_eq!(w.table(0).sheet.style(B2).fill, None);
}

#[test]
fn undo_and_escape_bring_back_the_same_random_numbers() {
    let mut w = Window::open();
    w.rt.click("table-1-A2");
    w.keys("=RAND()\n");
    let shown = |w: &Window| w.rt.state.project().results.display(1, Pos::new(0, 1));
    let before = shown(&w);
    w.rt.click("table-0-A2");
    w.keys("Web\n");
    let after = shown(&w);
    assert_ne!(after, before);
    w.undo();
    assert_eq!(shown(&w), before);
    w.redo();
    assert_eq!(shown(&w), after);
    w.undo();
    // Letting go of an edge with Escape changes nothing, nor does replacing what nobody typed.
    let (x, y) = w.at("table-0-resize");
    w.rt.pointer_move(x, y);
    w.rt.pointer_down(x, y);
    w.rt.frame(FRAME);
    w.rt.pointer_move(x, y + 90.0);
    w.rt.frame(FRAME);
    assert_eq!((w.table(0).rows > 6, shown(&w)), (true, before.clone()));
    w.keys("\x1b");
    w.rt.pointer_up(x, y + 90.0);
    w.rt.update(|s, tx| s.act("find-replace", tx));
    w.rt.frame(FRAME);
    w.keys("$4,800");
    w.rt.click("replace-all");
    w.rt.frame(FRAME);
    assert_eq!(shown(&w), before);
    w.redo();
    assert_eq!((shown(&w), w.input(0, 0, 1)), (after, "Web"));
}

#[test]
fn shortcuts_whole_table_paste_is_named_but_a_google_merge_is_not() {
    let mut w = Window::open();
    w.rt.click("table-0-title");
    w.shortcut('c');
    w.shortcut('v');
    assert_eq!(w.item("undo").title(), "Undo Paste");
    w.choose("undo");
    w.rt.update(|_, tx| tx.copy("One\tTwo\n3\t4"));
    w.shortcut('v');
    assert_eq!(w.item("undo").title(), "Undo Paste");
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].sheet.enter(B2, "1");
        p.put_tables(vec![Table::new("From Google", Sheet::default())])
            .unwrap();
        p.recalculate();
        s.record_merge();
    });
    w.rt.frame(FRAME);
    assert_eq!(w.item("undo").title(), "Undo");
}

#[test]
fn a_resize_in_progress_leaves_what_is_hidden_elsewhere_alone() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[1];
        for row in 1..t.rows {
            let size = "=IF(ROWS(Revenue::A:A)=6,\"six\",\"more\")";
            t.sheet.enter(Pos::new(3, row), size);
        }
        t.hidden_rows.insert(0);
        p.recalculate();
        let six = filters::Keep::Values(["six".to_owned()].into());
        p.keep_rows(1, 3, Some(six));
    });
    w.rt.frame(FRAME);
    let (x, y) = w.at("table-0-resize");
    w.rt.pointer_move(x, y);
    w.rt.pointer_down(x, y);
    w.rt.frame(FRAME);
    w.rt.pointer_move(x, y + 90.0);
    w.rt.frame(FRAME);
    // For now no row of the other table passes its filter, and nothing would be left of it.
    w.rt.pointer_move(x, y);
    w.rt.frame(FRAME);
    w.rt.pointer_up(x, y);
    w.rt.frame(FRAME);
    let shown = |w: &Window| w.table(1).visible_rows().collect::<Vec<_>>();
    assert_eq!(shown(&w), [1, 2, 3, 4, 5]);
    // The same with Escape in the middle of it.
    w.rt.pointer_down(x, y);
    w.rt.frame(FRAME);
    w.rt.pointer_move(x, y + 90.0);
    w.rt.frame(FRAME);
    w.keys("\x1b");
    w.rt.pointer_up(x, y + 90.0);
    w.rt.frame(FRAME);
    assert_eq!((w.table(0).rows, shown(&w)), (6, vec![1, 2, 3, 4, 5]));
}
