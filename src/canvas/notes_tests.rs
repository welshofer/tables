use super::keys_tests::focused;
use super::*;

const B3: Pos = Pos::new(1, 2);

fn inside_canvas(w: &Window, keys: &[&str]) {
    let all = w.rt.elements();
    let rect = |key: &str| {
        all.iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap()
            .rect
    };
    let canvas = rect("canvas");
    for key in keys {
        let card = rect(key);
        assert!(
            (0..2).all(|axis| {
                card[axis] >= canvas[axis]
                    && card[axis] + card[axis + 2] <= canvas[axis] + canvas[axis + 2]
            }),
            "{key}: {card:?} in {canvas:?}"
        );
    }
}

#[test]
fn fc5_note_card_and_buttons_stay_inside_a_small_window_at_double_size() {
    for window in [(640.0, 480.0), (740.0, 600.0)] {
        let mut w = Window::open();
        w.rt.click("table-0-B2");
        w.rt.set_viewport(window, 2.0);
        w.rt.click("inspector-toggle");
        let (x, y) = w.at("canvas");
        w.rt.magnify_event(rune::MagnifyEvent::new(1.0).at(x, y));
        w.rt.frame(FRAME);
        w.choose("note");
        inside_canvas(&w, &["note-card", "note", "note-delete", "note-done"]);
    }
}

#[test]
fn fc5_notes_stay_inside_the_canvas_while_scrolling() {
    for zoom in [1.0, 2.0] {
        let mut w = Window::open();
        w.rt.click("table-0-B2");
        let (x, y) = w.at("canvas");
        w.rt.magnify_event(rune::MagnifyEvent::new(zoom - 1.0).at(x, y));
        w.rt.frame(FRAME);
        w.choose("note");
        w.keys("Still here");
        w.rt.pointer_move(x, y);
        w.rt.wheel_event(WheelEvent::new(-900.0, -800.0).precise(true).at(x, y));
        w.rt.frame(FRAME);
        inside_canvas(&w, &["note-card"]);
        assert_eq!(w.rt.state.noting.as_ref().unwrap().text.text, "Still here");
    }
}

#[test]
fn fc5_tab_reaches_note_buttons_without_finishing_the_draft() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.set_full_keyboard_access(false);
    w.rt.click("table-0-B2");
    w.choose("note");
    w.keys("Kept with the keyboard");
    for key in ["note-delete", "note-done"] {
        w.press(Key::Tab);
        assert!(w.rt.state.noting.is_some(), "{key}");
        assert_eq!(focused(&w).as_deref(), Some(key));
    }
    w.press(Key::Enter);
    assert!(w.rt.state.noting.is_none());
    assert_eq!(w.table(0).sheet.note(B2), Some("Kept with the keyboard"));
    w.shortcut('z');
    assert_eq!(w.table(0).sheet.note(B2), None);
    w.act("redo");
    w.choose("note");
    let mut back = KeyEvent::from(Key::Tab);
    back.mods.shift = true;
    for key in ["note-done", "note-delete"] {
        w.rt.key(back.clone());
        w.rt.frame(FRAME);
        assert_eq!(focused(&w).as_deref(), Some(key));
    }
    w.keys(" ");
    assert!(w.rt.state.noting.is_none());
    assert_eq!(w.table(0).sheet.note(B2), None);
    w.shortcut('z');
    assert_eq!(w.table(0).sheet.note(B2), Some("Kept with the keyboard"));
    w.choose("note");
    w.keys(" changed");
    w.press(Key::Tab);
    w.press(Key::Escape);
    assert_eq!(w.table(0).sheet.note(B2), Some("Kept with the keyboard"));
    drop(w);
    let w = file.open();
    assert_eq!(w.table(0).sheet.note(B2), Some("Kept with the keyboard"));
}

#[test]
fn fb5_escape_cancels_new_and_existing_notes_without_an_undo_step() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.update(|s, _| {
        s.project_mut().tables[0]
            .sheet
            .set_note(B2, Some("Original"))
    });
    for (at, old) in [(B2, Some("Original")), (B3, None)] {
        w.go(0, at.col, at.row);
        w.act("note");
        let serial = w.rt.state.history.serial;
        w.shortcut('a');
        w.keys("Draft");
        w.press(Key::Escape);
        assert!(w.rt.state.noting.is_none());
        assert_eq!(w.table(0).sheet.note(at), old);
        assert_eq!(w.rt.state.history.serial, serial);
    }
    w.go(0, B3.col, B3.row);
    w.act("note");
    w.keys("Kept");
    w.rt.click("note-done");
    w.rt.frame(FRAME);
    assert_eq!(w.table(0).sheet.note(B3), Some("Kept"));
    w.shortcut('z');
    assert_eq!(w.table(0).sheet.note(B3), None);
    w.act("redo");
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let w = file.open();
    assert_eq!(w.table(0).sheet.note(B2), Some("Original"));
    assert_eq!(w.table(0).sheet.note(B3), Some("Kept"));
}

#[test]
fn fc1_mac_command_return_finishes_a_note_and_plain_return_keeps_typing() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-B2");
    w.act("note");
    w.keys("First line");
    w.press(Key::Enter);
    assert!(w.rt.state.noting.is_some());
    w.keys(" Second line");
    assert_eq!(
        w.rt.state.noting.as_ref().unwrap().text.text,
        "First line Second line"
    );
    for extra in [Mods::CTRL, Mods::SHIFT, Mods::ALT] {
        let mut ev = KeyEvent::from(Key::Enter);
        ev.mods = Mods {
            logo: true,
            ..Mods::CMD | extra
        };
        w.rt.key(ev);
        w.rt.frame(FRAME);
        assert!(w.rt.state.noting.is_some());
    }
    let expected =
        w.rt.state
            .noting
            .as_ref()
            .unwrap()
            .text
            .text
            .trim_end()
            .to_owned();
    let mut ev = KeyEvent::from(Key::Enter);
    ev.mods = Mods {
        logo: true,
        ..Mods::CMD
    };
    w.rt.key(ev);
    w.rt.frame(FRAME);
    assert!(w.rt.state.noting.is_none());
    assert_eq!(
        w.rt.state.project().tables[0].sheet.note(B2),
        Some(expected.as_str())
    );
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[0].sheet.note(B2), None);
    w.act("redo");
    drop(w);
    let w = file.open();
    assert_eq!(
        w.rt.state.project().tables[0].sheet.note(B2),
        Some(expected.as_str())
    );
}

#[test]
fn a_note_is_written_on_a_card_and_stays_with_its_cell() {
    let workspace = persistence_tests::Workspace::new();
    let mut w = workspace.open();
    let note = |w: &Window, at| {
        let note = w.rt.state.project().tables[0].sheet.note(at);
        note.map(str::to_owned)
    };
    w.rt.click("table-0-B2");
    w.rt.update(|s, tx| s.act("note", tx));
    w.rt.frame(FRAME);
    w.keys("Includes the fair");
    // The grid doesn't take what is typed, and a click elsewhere keeps the note.
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
    w.rt.click("table-0-A5");
    w.rt.frame(FRAME);
    assert!(w.rt.find("note-card").is_none());
    assert_eq!(note(&w, B2).as_deref(), Some("Includes the fair"));

    // Emptying a cell keeps it, filling doesn't copy it, and sorting takes it along.
    w.rt.click("table-0-B2");
    w.press(Key::Backspace);
    assert!(note(&w, B2).is_some() && note(&w, B3).is_none());
    w.shortcut('z');
    w.drag(w.at("table-0-B2"), w.at("table-0-B3"));
    w.rt.update(|s, tx| s.act("fill-down", tx));
    w.rt.frame(FRAME);
    assert!(note(&w, B2).is_some() && note(&w, B3).is_none());
    w.shortcut('z');
    w.rt.click("table-0-A2");
    w.rt.update(|s, tx| s.act("sort-up", tx));
    w.rt.frame(FRAME);
    assert_eq!(
        (note(&w, B2), note(&w, B3)),
        (None, Some("Includes the fair".into()))
    );

    // Pasting a value or a cell without a note leaves the note where it is.
    let clipboard = rune::clipboard::memory();
    w.rt.use_clipboard(&clipboard);
    for command in ["paste-values", "paste"] {
        w.rt.click("table-0-B5");
        w.rt.update(|s, tx| s.command("copy", tx));
        w.rt.frame(FRAME);
        w.rt.click("table-0-B3");
        w.rt.update(|s, tx| s.command(command, tx));
        w.rt.frame(FRAME);
        let p = w.rt.state.project();
        assert_eq!(
            p.results.display(0, B3),
            p.results.display(0, Pos::new(1, 4))
        );
        assert!(note(&w, B3).is_some(), "{command}");
    }
    // A click beside all tables keeps a note as well, and Undo then takes back only that.
    w.rt.click("table-0-B4");
    w.rt.update(|s, tx| s.act("note", tx));
    w.rt.frame(FRAME);
    w.keys("Estimate");
    let (x, y) = w.at("table-0-resize");
    w.rt.pointer_down(x, y + 60.0);
    w.rt.pointer_up(x, y + 60.0);
    w.rt.frame(FRAME);
    let b4 = Pos::new(1, 3);
    assert_eq!(
        (note(&w, b4), w.rt.state.noting.is_none()),
        (Some("Estimate".into()), true)
    );
    w.rt.update(|s, tx| s.act("note", tx));
    w.keys("d");
    w.rt.update(|s, tx| s.undo(false, tx));
    assert_eq!(note(&w, b4).as_deref(), Some("Estimate"));

    // It is kept with the canvas, on an empty cell as well.
    w.rt.update(|s, _| {
        s.project_mut().tables[1]
            .sheet
            .set_note(Pos::new(3, 5), Some("Later"))
    });
    w.rt.click("table-0-B3");
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let mut w = workspace.open();
    assert_eq!(note(&w, B3).as_deref(), Some("Includes the fair"));
    assert_eq!(
        w.rt.state.project().tables[1].sheet.note(Pos::new(3, 5)),
        Some("Later")
    );
    // Done keeps the edit, and a note without text is gone. So is one that is deleted.
    w.menu("table-0-B3", "note");
    w.rt.frame(FRAME);
    assert_eq!(
        w.rt.state.noting.as_ref().unwrap().text.text,
        "Includes the fair"
    );
    w.shortcut('a');
    w.press(Key::Backspace);
    w.rt.click("note-done");
    w.rt.frame(FRAME);
    assert!(w.rt.state.noting.is_none());
    assert_eq!(note(&w, B3), None);
    w.shortcut('z');
    assert!(note(&w, B3).is_some());
    w.menu("table-0-B3", "delete-notes");
    assert_eq!(note(&w, B3), None);
}

#[test]
fn the_card_stays_in_a_window_with_little_room() {
    let mut rt = build().headless_runtime((740.0, 600.0), Env::new(false, 1.0));
    rt.state.inspector = true;
    rt.frame(FRAME);
    rt.click("table-0-B2");
    rt.update(|s, tx| s.act("note", tx));
    rt.frame(FRAME);
    let all = rt.elements();
    let left = |key: &str| {
        all.iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap()
            .rect[0]
    };
    assert!(left("note-card") >= left("canvas"));
}
