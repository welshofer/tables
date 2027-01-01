use super::*;

#[test]
fn polish_wording_searches_show_complete_sentences_without_changing_selection() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    let active = w.rt.state.project().active;
    w.rt.click("canvas-search");
    w.keys("A name that is not here");
    let all = w.rt.elements();
    let empty = all
        .iter()
        .find(|e| e.key.as_deref() == Some("sidebar-empty-search"))
        .unwrap();
    assert_eq!(empty.text.as_deref(), Some("Nothing matches this search."));
    assert!(!empty.text_cut);
    w.rt.click("clear-search");
    assert_eq!(w.rt.state.project().active, active);
    w.shortcut('f');
    w.keys("A name that is not here\n");
    let all = w.rt.elements();
    let count = all
        .iter()
        .find(|e| e.key.as_deref() == Some("find-count"))
        .unwrap();
    assert_eq!(count.text.as_deref(), Some("No matches found."));
    assert_eq!(w.rt.state.project().active, active);
}

#[test]
fn polish_wording_filtered_rows_read_in_full_in_a_one_column_table() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[0];
        t.sheet = Sheet::default();
        (t.cols, t.rows, t.sheet.header) = (1, 2, false);
        t.sheet.enter(Pos::new(0, 0), "10");
        t.sheet.enter(Pos::new(0, 1), "20");
        p.active = (0, Pos::new(0, 0));
        p.far = None;
        p.recalculate();
    });
    w.rt.frame(FRAME);
    w.run("fit-columns");
    assert!(w.rt.state.project().tables[0].sheet.width(0) < 50.0);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.keep_rows(
            0,
            0,
            Some(filters::Keep::Rule(rules::Test::More, vec!["30".into()])),
        );
        p.recalculate();
    });
    w.rt.frame(FRAME);
    let all = w.rt.elements();
    let empty = all
        .iter()
        .find(|e| e.key.as_deref() == Some("table-0-empty-filter"))
        .unwrap();
    assert_eq!(empty.text.as_deref(), Some("No rows match."));
    assert!(!empty.text_cut);
    let [_, height] = empty.text_size.unwrap();
    assert!(
        height <= empty.visible[3] + 0.5,
        "{height} exceeds {:?}",
        empty.visible
    );
    w.run("filter-clear");
    assert!(w.rt.find("table-0-A2").is_some());
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(0, 1)),
        "20"
    );
}

#[test]
fn polish_wording_empty_paste_is_plain_and_spoken_once_for_cells_and_tables() {
    for key in ["table-0-B2", "table-0-title"] {
        let mut w = Window::open();
        w.rt.set_system_screen_reader(true);
        w.rt.click(key);
        let before = w.rt.state.project().tables[0].sheet.clone();
        let _ = w.rt.take_announcements();
        if key == "table-0-B2" {
            w.run("paste-values");
        } else {
            w.rt.update(|s, tx| s.paste("", tx));
        }
        w.rt.frame(FRAME);
        assert_eq!(w.rt.state.notice, Some("There’s no text to paste."));
        let said = w.rt.take_announcements();
        assert_eq!(
            said.iter()
                .filter(|s| s.0 == "There’s no text to paste.")
                .count(),
            1
        );
        assert_eq!(
            w.rt.state.project().tables[0].sheet.input(B2),
            before.input(B2)
        );
    }
}
use crate::engine::{Cell, Value};
use rune::MenuItem;

fn fc2_field(what: &str) -> (Window, String) {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    match what {
        "cell" => w.press(Key::Enter),
        "bar" => w.rt.click("formula"),
        "note" => w.choose("note"),
        "table-title" => w.rt.click("table-0-rename"),
        "canvas-title" => w.choose("rename-canvas"),
        "axis-title" | "axis-value" => {
            w.choose("add-chart");
            w.rt.click("chart-value-steps");
            w.pick(if what == "axis-title" {
                "y-title"
            } else {
                "minimum"
            });
        }
        "caption" => {
            w.choose("show-caption");
            w.choose("edit-caption");
        }
        "words" => w.choose("add-text"),
        "column-width" => {
            w.choose("inspector");
            w.reveal_control("column-width");
            w.rt.click("column-width");
        }
        "number-field" => {
            w.choose("stepper");
            w.choose("inspector");
            w.reveal_control("number-field-0");
            w.rt.click("number-field-0");
        }
        "custom-format" => w.choose("custom-format"),
        "filter-field" | "filter-over-cell" => {
            w.choose("filter-more");
            w.rt.click("filter-test");
            w.pick("Between");
            if what == "filter-over-cell" {
                w.rt.click("table-0-B2");
                w.keys("42");
                w.rt.click("filter-value-0");
            }
        }
        _ => unreachable!(),
    }
    w.shortcut('a');
    w.keys(if what == "filter-over-cell" {
        "10"
    } else {
        "Draft"
    });
    let field =
        w.rt.elements()
            .into_iter()
            .find_map(|e| e.focused.then_some(e.key).flatten())
            .unwrap();
    (w, field)
}

fn fc2_value(w: &mut Window, field: &str) -> Option<String> {
    let tree = w.rt.accessibility_tree();
    tree.nodes
        .iter()
        .find(|(_, n)| n.author_id() == Some(field))
        .and_then(|(_, n)| n.value())
        .map(str::to_owned)
}

#[test]
fn fc2_all_menu_commands_respect_the_active_text_field() {
    let mut unsafe_commands = Vec::new();
    for what in [
        "cell",
        "bar",
        "note",
        "table-title",
        "canvas-title",
        "axis-title",
        "axis-value",
        "caption",
        "words",
        "column-width",
        "number-field",
        "custom-format",
        "filter-field",
        "filter-over-cell",
    ] {
        let (mut w, field) = fc2_field(what);
        let typed = if what == "filter-over-cell" {
            "10"
        } else {
            "Draft"
        };
        let tables = w.rt.state.project().tables.clone();
        let charts = w.rt.state.project().charts.clone();
        for item in flatten(&w.rt.state.menu_items()) {
            let id = item.item_id();
            let reading = match id {
                "delete" | "undo" | "redo" | "open" | "settings" | "export-canvas" => true,
                "share" => true,
                "sidebar" | "inspector" | "focus-inspector" | "assistant" | "fit" => true,
                "gather" | "reset" | "help" | "shortcuts" | "scripting-guide" | "quick" => true,
                "find" | "find-replace" | "find-next" | "find-previous" => true,
                "notices" | "agents" | "spelling" | "spelling-next" | "autocomplete" => true,
                "zoom-in" | "zoom-out" | "zoom-reset" | "show-references" | "show-formulas" => true,
                _ => false,
            };
            if !matches!(what, "cell" | "bar")
                && !reading
                && !(what == "words" && (charts::words::styles(id) || layers::named(id)))
                && !(matches!(what, "table-title" | "canvas-title") && id == "add-table")
                && item.is_enabled()
            {
                unsafe_commands.push(format!("{what}: {id}"));
            }
        }
        if what.starts_with("filter-") {
            let item = w.item("percent");
            w.rt.update(|s, tx| {
                item.invoke(s, tx);
            });
            w.rt.frame(FRAME);
        }
        w.shortcut('a');
        for (id, value) in [("delete", ""), ("undo", typed), ("redo", "")] {
            w.choose(id);
            if fc2_value(&mut w, &field).as_deref() != Some(value) {
                unsafe_commands.push(format!("{what}: {id} did not edit the field"));
                break;
            }
        }
        if what == "filter-over-cell" {
            assert!(w.rt.state.editing.is_some());
            assert_eq!(w.rt.state.input.text, "42");
            assert!(!w.item("percent").is_enabled());
        }
        let p = w.rt.state.project();
        if p.tables.len() != tables.len()
            || !p.tables.iter().zip(&tables).all(|(a, b)| a.same(b))
            || p.charts.len() != charts.len()
            || !p.charts.iter().zip(&charts).all(|(a, b)| a.same(b))
        {
            unsafe_commands.push(format!("{what}: Commands changed the canvas"));
        }
        if matches!(what, "cell" | "bar") {
            let current = |w: &Window| {
                let t = &w.rt.state.project().tables[0];
                (t.sheet.input(B2).to_owned(), t.sheet.style(B2).format)
            };
            w.keys("0.25");
            w.choose("percent");
            assert_eq!(current(&w), ("0.25".into(), Format::Percent));
            w.shortcut('z');
            assert_eq!(current(&w), ("0.25".into(), Format::Currency));
            w.shortcut('z');
            assert_eq!(current(&w), ("$4800".into(), Format::Currency));
        }
    }
    assert!(unsafe_commands.is_empty(), "{unsafe_commands:?}");
}

#[test]
fn fc2_custom_format_undo_and_redo_edit_typing_not_the_table() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("42\n");
    w.rt.click("table-0-B2");
    w.choose("custom-format");
    let original = fc2_value(&mut w, "custom-format-input").unwrap();
    w.keys("0.00");
    w.shortcut('z');
    assert_eq!(fc2_value(&mut w, "custom-format-input"), Some(original));
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "42");
    let mut ev = KeyEvent::from(Key::Command('z'));
    ev.mods = Mods::CMD | Mods::SHIFT;
    ev.mods.logo = true;
    w.rt.key(ev);
    w.rt.frame(FRAME);
    assert_eq!(
        fc2_value(&mut w, "custom-format-input").as_deref(),
        Some("0.00")
    );
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "42");
}

#[test]
fn fc2_toolbar_focus_keeps_a_note_draft_from_delete() {
    let (mut w, field) = fc2_field("note");
    let before = w.rt.state.project().tables[0].sheet.input(B2).to_owned();
    w.toolbar();
    assert!(!w.item("delete").is_enabled());
    w.act("delete");
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), before);
    assert_eq!(fc2_value(&mut w, &field).as_deref(), Some("Draft"));
}

#[test]
fn fc2_undo_to_the_starting_pattern_does_not_apply_it_on_blur() {
    for text in [false, true] {
        let mut w = Window::open();
        w.rt.click("table-0-B2");
        if text {
            w.choose("text");
            w.keys("007\n");
            w.rt.click("table-0-B2");
        } else {
            w.rt.click("table-0-col-1");
        }
        let before = w.rt.state.project().tables[0].sheet.cells().clone();
        w.choose("custom-format");
        w.keys("0.00");
        w.shortcut('z');
        w.rt.click("table-0-A3");
        assert_eq!(w.rt.state.project().tables[0].sheet.cells(), &before);
        for apply in ["return", "retype", "preset"] {
            w.rt.click(if text { "table-0-B2" } else { "table-0-col-1" });
            w.choose("custom-format");
            match apply {
                "return" => {
                    w.keys("0.00");
                    w.shortcut('z');
                    w.press(Key::Enter);
                }
                "retype" => {
                    w.keys("General");
                }
                _ => {
                    w.rt.click("custom-format-examples");
                    w.pick("custom:#,##0.00");
                }
            }
            w.rt.click("table-0-A3");
            assert!(
                w.rt.state.project().tables[0].sheet.cells() != &before,
                "{apply}"
            );
            w.shortcut('z');
            assert!(
                w.rt.state.project().tables[0].sheet.cells() == &before,
                "{apply}"
            );
        }
    }
}

#[test]
fn fc2_abandoned_filter_values_do_not_block_grid_commands() {
    for hide in [false, true] {
        let mut w = Window::open();
        w.rt.click("table-0-B2");
        w.choose("filter-more");
        w.rt.click("filter-test");
        w.pick("Between");
        w.keys("100");
        if hide {
            w.choose("inspector");
        }
        w.rt.click("table-0-C3");
        for id in ["bold", "delete", "filter-more"] {
            assert!(w.item(id).is_enabled(), "{id}, hidden={hide}");
        }
        w.keys("123");
        w.choose("bold");
        let c3 = Pos::new(2, 2);
        assert_eq!(w.rt.state.project().tables[0].sheet.input(c3), "123");
        assert!(w.rt.state.project().tables[0].sheet.style(c3).bold);
        w.rt.frame(0.6);
        w.rt.click("table-0-C3");
        w.choose("delete");
        assert_eq!(w.rt.state.project().tables[0].sheet.input(c3), "");
        w.rt.click("table-0-rename");
        w.keys("Orders");
        w.choose("add-table");
        assert_eq!(w.rt.state.project().tables[0].name, "Orders");
        assert_eq!(w.rt.state.project().tables.len(), 3);
    }
}

#[test]
fn fc3_quick_actions_cancel_back_to_the_same_cell_or_note_draft() {
    let mut lost = Vec::new();
    for note in [false, true] {
        let mut w = Window::open();
        w.rt.click("table-0-B2");
        if note {
            w.choose("note");
        }
        w.keys("1234");
        w.rt.update(|s, _| {
            if note {
                s.noting.as_mut().unwrap().text.set_caret(2);
            } else {
                s.input.set_caret(2);
            }
        });
        let field = if note { "note" } else { "cell-input" };
        w.shortcut('k');
        assert!(w.rt.state.quick.is_some());
        let draft = if note {
            w.rt.state.noting.as_ref().map(|d| d.text.text.as_str())
        } else {
            w.rt.state.editing.map(|_| w.rt.state.input.text.as_str())
        };
        if draft != Some("1234") || w.rt.state.project().tables[0].sheet.input(B2) != "$4800" {
            lost.push(note);
            continue;
        }
        w.press(Key::Escape);
        w.rt.update(|_, tx| assert_eq!(tx.focused(), Some(field)));
        w.keys("X");
        assert_eq!(fc2_value(&mut w, field).as_deref(), Some("12X34"));
        assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
    }
    assert!(lost.is_empty(), "Lost drafts (note): {lost:?}");
}

#[test]
fn fc3_shortcuts_keep_an_unfinished_column_width_and_its_cursor() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.choose("inspector");
    w.reveal_control("column-width");
    w.rt.click("column-width");
    w.shortcut('a');
    w.keys("14");
    let caret = w.rt.state.size_inputs[0].range();
    w.choose("shortcuts");
    assert!(w.rt.state.sizing.is_some());
    assert_eq!(w.rt.state.size_inputs[0].text, "14");
    w.press(Key::Escape);
    w.rt.update(|_, tx| assert_eq!(tx.focused(), Some("column-width")));
    assert_eq!(w.rt.state.size_inputs[0].range(), caret);
    w.keys("0\n");
    assert_eq!(w.rt.state.project().tables[0].sheet.width(1), 140.0);
}

#[test]
fn fc3_format_examples_keyboard_undo_returns_to_the_pattern_field() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("42\n");
    w.rt.click("table-0-B2");
    w.choose("custom-format");
    let original = w.rt.state.custom_format.as_ref().unwrap().text.text.clone();
    w.keys("0.00");
    w.press(Key::Tab);
    w.rt.update(|_, tx| assert_eq!(tx.focused(), Some("custom-format-examples")));
    w.shortcut('z');
    assert_eq!(fc2_value(&mut w, "custom-format-input"), Some(original));
    w.rt.update(|_, tx| assert_eq!(tx.focused(), Some("custom-format-input")));
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "42");
}

#[test]
fn fc3_read_panels_keep_each_original_field_and_continue_at_its_cursor() {
    for panel in ["quick", "shortcuts"] {
        for what in [
            "table-title",
            "canvas-title",
            "caption",
            "words",
            "column-width",
            "number-field",
            "custom-format",
            "axis-title",
            "axis-value",
        ] {
            let (mut w, field) = fc2_field(what);
            w.press(Key::Left);
            w.choose(panel);
            w.press(Key::Escape);
            w.rt.update(|_, tx| assert_eq!(tx.focused(), Some(field.as_str()), "{what}"));
            assert_eq!(
                fc2_value(&mut w, &field).as_deref(),
                Some("Draft"),
                "{what}"
            );
            w.keys("X");
            assert_eq!(
                fc2_value(&mut w, &field).as_deref(),
                Some("DrafXt"),
                "{what}"
            );
        }
    }
}

#[test]
fn fc3_a_chosen_quick_command_finishes_typing_as_a_separate_undo_step() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("42");
    w.shortcut('k');
    w.keys("row above");
    w.rt.click("quick-row-above");
    assert!(w.rt.state.quick.is_none());
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(1, 2)),
        "42"
    );
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "42");
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
}

#[test]
fn fc3_quick_help_and_settings_return_to_the_original_note() {
    for command in ["shortcuts", "settings"] {
        let (mut w, field) = fc2_field("note");
        w.press(Key::Left);
        w.shortcut('k');
        w.keys(if command == "settings" {
            "settings"
        } else {
            "keyboard shortcuts"
        });
        w.rt.click(&format!("quick-{command}"));
        w.press(Key::Escape);
        w.rt.update(|_, tx| assert_eq!(tx.focused(), Some(field.as_str())));
        assert_eq!(fc2_value(&mut w, &field).as_deref(), Some("Draft"));
        w.keys("X");
        assert_eq!(fc2_value(&mut w, &field).as_deref(), Some("DrafXt"));
    }
}

#[test]
fn fc3_quick_looks_without_committing_a_cell_that_will_be_filtered_out() {
    let mut w = filtered_draft();
    w.shortcut('k');
    assert!(w.rt.state.quick.is_some() && w.rt.state.editing.is_some());
    assert_eq!(w.rt.state.input.text, "123");
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "");
    w.press(Key::Escape);
    w.keys("4\n");
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "1234");
}

#[test]
fn fc3_quick_zoom_keeps_backspace_in_the_original_field() {
    for what in ["caption", "cell", "column-width", "words"] {
        let (mut w, field) = fc2_field(what);
        w.rt.set_full_keyboard_access(false);
        let tables = w.rt.state.project().tables.len();
        let zoom = w.rt.state.project().zoom;
        w.shortcut('k');
        w.keys("zoom in");
        w.press(Key::Enter);
        assert!(w.rt.state.quick.is_none() && w.rt.state.project().zoom > zoom);
        w.rt.update(|_, tx| assert_eq!(tx.focused(), Some(field.as_str()), "{what}"));
        w.press(Key::Backspace);
        assert_eq!(w.rt.state.project().tables.len(), tables, "{what}");
        assert_eq!(fc2_value(&mut w, &field).as_deref(), Some("Draf"), "{what}");
    }
}

#[test]
fn fc3_hiding_the_inspector_finishes_its_width_before_removing_the_field() {
    let (mut w, _) = fc2_field("column-width");
    w.shortcut('a');
    w.keys("140");
    w.shortcut('k');
    w.keys("hide inspector");
    w.rt.click("quick-inspector");
    assert!(!w.rt.state.inspector && w.rt.state.sizing.is_none());
    assert_eq!(w.rt.state.project().tables[0].sheet.width(1), 140.0);
    w.rt.click("table-0-C3");
    w.choose("bold");
    assert!(
        w.rt.state.project().tables[0]
            .sheet
            .style(Pos::new(2, 2))
            .bold
    );
}

#[test]
fn fc3_quick_actions_do_not_offer_cell_delete_from_a_filter_text_field() {
    let (mut w, field) = fc2_field("filter-field");
    let before = w.rt.state.project().tables[0].sheet.input(B2).to_owned();
    w.shortcut('k');
    w.keys("delete");
    assert!(w.rt.find("quick-delete").is_none());
    w.press(Key::Enter);
    assert!(w.rt.state.quick.is_some());
    w.press(Key::Escape);
    assert_eq!(fc2_value(&mut w, &field).as_deref(), Some("Draft"));
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), before);
}

#[test]
fn cell_borders_choose_styles_and_resolve_shared_lines_after_copy_and_undo() {
    use crate::engine::borders::Line;
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    let value = w.rt.state.project().results.value(0, B2);
    w.choose("border:outline");
    assert!(w.rt.find("table-0-borders-0-0").is_some());
    let (book, notice) = xlsx::workbook(w.rt.state.project()).unwrap();
    assert!(!notice.contains("borders"));
    let (copy, _) = xlsx_read::read(&book, "Back").unwrap();
    let outline = copy.tables[0].sheet.style(B2).borders;
    assert!(
        outline
            .iter()
            .all(|side| side.is_some_and(|b| b.line == Line::Thin))
    );
    w.choose("border:line:Thick");
    w.choose("border:color:Blue");
    w.rt.click("table-0-C2");
    w.choose("border:left");
    let edge = |w: &Window, at: Pos, side: usize| {
        let table = &w.rt.state.project().tables[0];
        borders::resolved(table, at, &borders::neighbors(table))[side].unwrap()
    };
    assert_eq!(edge(&w, B2, 1).color, Tint::Blue);
    assert_eq!(w.rt.state.project().results.value(0, B2), value);
    w.drag(w.at("table-0-B2"), w.at("table-0-C2"));
    w.shortcut('c');
    w.rt.click("table-0-A3");
    w.choose("border:color:Red");
    w.choose("border:right");
    w.rt.click("table-0-B3");
    w.shortcut('v');
    assert_eq!(edge(&w, Pos::new(1, 2), 1).color, Tint::Blue);
    assert_eq!(edge(&w, Pos::new(1, 2), 3).color, Tint::Gray);
    w.rt.click("table-0-C3");
    w.choose("border:none");
    assert_eq!(edge(&w, Pos::new(1, 2), 1).line, Line::None);
    w.shortcut('z');
    assert_eq!(edge(&w, Pos::new(1, 2), 1).line, Line::Thick);
    w.rt.click("table-0-B2");
    w.choose("copy-style");
    w.rt.click("table-0-B4");
    w.choose("border:right");
    w.rt.click("table-0-C4");
    w.choose("paste-style");
    assert_eq!(edge(&w, Pos::new(2, 3), 3).color, Tint::Gray);
    w.drag(w.at("table-0-B2"), w.at("table-0-C4"));
    w.choose("border:line:Dashed");
    w.choose("border:inside");
    assert_eq!(edge(&w, B2, 2).line, Line::Dashed);
    assert_eq!(edge(&w, B2, 0).line, Line::Thin);
    let hidden = w.rt.state.project().tables[0]
        .sheet
        .style(Pos::new(1, 2))
        .borders;
    w.rt.click("table-0-row-2");
    w.choose("hide-rows");
    w.drag(w.at("table-0-B2"), w.at("table-0-C4"));
    w.choose("border:color:Red");
    w.choose("border:outline");
    assert_eq!(edge(&w, Pos::new(1, 3), 2).color, Tint::Red);
    assert_eq!(
        w.rt.state.project().tables[0]
            .sheet
            .style(Pos::new(1, 2))
            .borders,
        hidden
    );
}

#[test]
fn cell_borders_follow_inserted_moved_and_sorted_rows_and_reopen() {
    let own = |w: &Window, at| w.rt.state.project().tables[0].sheet.style(at).borders;
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-B2");
    w.choose("border:color:Red");
    w.choose("border:outline");
    let original = own(&w, B2);
    assert!(original.iter().all(Option::is_some));
    w.rt.click("table-0-row-1");
    w.choose("row-above");
    assert_eq!(own(&w, Pos::new(1, 2)), original);
    w.rt.click("table-0-row-2");
    w.choose("move-rows-down");
    assert_eq!(own(&w, Pos::new(1, 3)), original);
    w.shortcut('z');
    w.rt.click("table-0-B3");
    w.choose("sort-up");
    let at = w.rt.state.project().tables[0]
        .sheet
        .cells()
        .iter()
        .find_map(|(&at, c)| (c.input.as_ref() == "$4800").then_some(at))
        .unwrap();
    assert_ne!(at, Pos::new(1, 2));
    assert_eq!(own(&w, at), original);
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    assert_eq!(own(&w, at), original);
}

#[test]
fn cell_borders_keep_percentage_inheritance_and_fills() {
    let own = |w: &Window| {
        w.rt.state.project().tables[0]
            .sheet
            .style(Pos::new(1, 3))
            .borders
    };
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("20%\n");
    w.rt.click("table-0-B2");
    w.choose("percent");
    w.choose("border:outline");
    w.shortcut('c');
    w.rt.click("table-0-B3");
    w.shortcut('v');
    w.rt.click("table-0-row-2");
    w.choose("row-below");
    w.rt.click("table-0-B4");
    w.keys("5\n");
    assert_eq!(
        w.rt.state.project().results.value(0, Pos::new(1, 3)),
        Value::Num(0.05)
    );
    w.rt.click("table-0-row-3");
    w.choose("delete");
    w.choose("clear-style");
    w.drag(w.at("table-0-B2"), w.at("table-0-B4"));
    w.choose("border:all");
    let held = own(&w);
    w.rt.click("table-0-B4");
    w.keys("5\n");
    assert_eq!(
        w.rt.state.project().results.value(0, Pos::new(1, 3)),
        Value::Num(0.05)
    );
    assert_eq!(own(&w), held);
    w.rt.click("table-0-B2");
    w.choose("border:color:Blue");
    w.choose("border:right");
    w.rt.click("table-0-C3");
    w.choose("border:none");
    w.drag(w.at("table-0-B2"), w.at("table-0-B3"));
    w.choose("fill-down");
    let table = &w.rt.state.project().tables[0];
    assert_eq!(
        borders::resolved(table, Pos::new(1, 2), &borders::neighbors(table))[1]
            .unwrap()
            .line,
        crate::engine::borders::Line::Thin
    );
}

#[test]
fn duration_number_formats_choose_styles_and_units_without_changing_values() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("=TIME(1,5,0)\n");
    w.rt.click("table-0-B2");
    let value = w.rt.state.project().results.value(0, B2);
    w.choose("duration");
    assert_eq!(w.rt.state.project().results.display(0, B2), "1:05");
    for (id, display) in [
        ("pattern:[h]:mm:ss", "1:05:00"),
        ("duration:units", "1h 5m"),
        ("duration:minutes", "65m"),
    ] {
        w.rt.click("format-style");
        w.pick(id);
        assert_eq!(w.rt.state.project().results.display(0, B2), display);
        assert_eq!(w.rt.state.project().results.value(0, B2), value);
    }
    w.rt.click("duration-to");
    w.pick("duration:to:2");
    assert_eq!(w.rt.state.project().results.display(0, B2), "65m 0s");
    w.rt.click("duration-from");
    w.pick("duration:from:2");
    assert_eq!(w.rt.state.project().results.display(0, B2), "3900s");
    w.shortcut('z');
    assert_eq!(w.rt.state.project().results.display(0, B2), "65m 0s");
    w.rt.click("duration-to");
    w.pick("duration:to:0");
    assert_eq!(w.rt.state.project().results.display(0, B2), "1h");
    w.rt.click("data-format");
    assert!(w.popup().find("pattern:[h]:mm").unwrap().is_checked());
    w.dismiss_popup();
    w.choose("custom-format");
    assert!(w.rt.find("duration-to").is_none());
    w.press(Key::Escape);
    w.rt.click("format-style");
    let before = w.rt.state.project().style();
    w.rt.update(|s, _| s.project_mut().tables[0].id = uuid::Uuid::new_v4());
    w.pick("duration:minutes");
    assert_eq!(w.rt.state.project().style(), before);
    assert_eq!(
        w.rt.state.notice,
        Some("The selection changed. Choose the duration again.")
    );
}

#[test]
fn duration_number_formats_keep_long_clocks_copy_and_reopen() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-B2");
    w.keys("26:05\n");
    w.rt.click("table-0-B2");
    w.choose("duration");
    w.rt.click("format-style");
    w.pick("duration:minutes");
    assert_eq!(w.rt.state.project().results.display(0, B2), "1565m");
    w.shortcut('c');
    w.rt.click("table-0-C2");
    w.shortcut('v');
    assert_eq!(
        w.rt.state.project().results.display(0, Pos::new(2, 1)),
        "1565m"
    );
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    assert_eq!(w.rt.state.project().results.display(0, B2), "1565m");
    w.rt.click("table-0-B2");
    w.keys("=DATE(2026,1,2)-DATE(2026,1,1)+TIME(1,5,0)\n");
    w.rt.click("table-0-B2");
    assert_eq!(w.rt.state.project().results.display(0, B2), "1505m");
    w.keys("=-TIME(0,0,5)\n");
    w.rt.click("table-0-B2");
    w.choose("duration");
    w.rt.click("duration-from");
    w.pick("duration:from:2");
    assert_eq!(w.rt.state.project().results.display(0, B2), "-5");
    w.rt.click("format-style");
    w.pick("duration:units");
    assert_eq!(w.rt.state.project().results.display(0, B2), "0h 0m");
    w.keys("0\n");
    w.rt.click("table-0-B2");
    assert_eq!(w.rt.state.project().results.display(0, B2), "0h 0m");
}

#[test]
fn compact_cell_inspector_chooses_formats_and_only_their_settings() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.rt.click("inspector-toggle");
    w.rt.click("data-format");
    assert!(w.popup().find("currency").unwrap().is_checked());
    w.pick("currency");
    w.rt.click("thousands-separator");
    assert_eq!(w.rt.state.project().results.display(0, B2), "$4800.00");
    w.rt.click("table-0-C2");
    w.keys("1900 €\n");
    w.rt.click("table-0-C2");
    w.rt.click("table-0-D2");
    w.keys("123\n");
    w.rt.click("table-0-D2");
    w.choose("custom-format");
    w.keys("\"INV\"00000\n");
    w.drag(w.at("table-0-B2"), w.at("table-0-D2"));
    w.rt.click("thousands-separator");
    assert_eq!(
        w.rt.state.project().results.display(0, Pos::new(3, 1)),
        "INV00123"
    );
    w.rt.click("thousands-separator");
    assert_eq!(
        w.rt.state.project().results.display(0, Pos::new(2, 1)),
        "1900.00 €"
    );
    w.rt.click("table-0-C2");
    w.rt.click("data-format");
    assert!(w.popup().find("currency").unwrap().is_checked());
    w.dismiss_popup();
    w.rt.click("table-0-B2");
    w.rt.click("data-format");
    w.pick("number");
    w.rt.click("thousands-separator");
    assert_eq!(w.rt.state.project().results.display(0, B2), "4800");
    for (id, settings, absent) in [
        ("fraction", "format-style", "more-decimals"),
        ("numerals", "numeral-base", "format-style"),
        ("date", "format-style", "numeral-base"),
        ("pattern:0.00E+00", "more-decimals", "format-style"),
    ] {
        w.rt.click("data-format");
        w.pick(id);
        assert!(w.rt.find(settings).is_some(), "{id}");
        assert!(w.rt.find(absent).is_none(), "{id}");
        w.rt.click("data-format");
        assert!(w.popup().find(id).unwrap().is_checked());
        w.dismiss_popup();
    }
    w.choose("percent");
    w.choose("more-decimals");
    w.rt.click("thousands-separator");
    assert_eq!(w.rt.state.project().results.display(0, B2), "480000.0%");
    w.keys("Open\n");
    w.rt.click("table-0-B2");
    w.rt.click("data-format");
    w.pick("choices");
    assert!(w.rt.find("more-decimals").is_none());
    w.rt.click("data-format");
    assert!(w.popup().find("choices").unwrap().is_checked());
    let before = w.rt.state.project().style();
    w.rt.update(|s, _| s.project_mut().tables[0].id = uuid::Uuid::new_v4());
    w.pick("currency");
    assert_eq!(w.rt.state.project().style(), before);
    assert_eq!(
        w.rt.state.notice,
        Some("The selection changed. Choose the format again.")
    );
}

#[test]
fn compact_cell_inspector_keeps_swatches_keyboard_and_alignment_in_both_themes() {
    for dark in [false, true] {
        let mut w = Window {
            rt: build().headless_runtime((1100.0, 700.0), Env::new(dark, 1.0)),
        };
        w.rt.frame(FRAME);
        w.rt.click("table-0-B2");
        w.rt.click("inspector-toggle");
        w.rt.click("text-default");
        w.rt.click("fill-default");
        let tree = w.rt.accessibility_tree();
        for label in ["Data Format: Currency", "Align Top", "Wrap Text"] {
            assert!(
                tree.nodes.iter().any(|(_, n)| n.label() == Some(label)),
                "{label}"
            );
        }
        w.rt.set_full_keyboard_access(false);
        w.rt.click("table-0-B2");
        w.press(Key::Function(6));
        for _ in 0..50 {
            w.press(Key::Tab);
            if w.rt
                .elements()
                .iter()
                .any(|e| e.focused && e.key.as_deref() == Some("data-format"))
            {
                break;
            }
        }
        w.keys(" ");
        w.pick("number");
        w.rt.click("cell-center");
        w.rt.click("top");
        w.rt.click("wrap");
        let style = w.rt.state.project().style();
        assert_eq!(style.align, Some(crate::engine::HAlign::Center));
        assert_eq!(style.valign, Some(crate::engine::VAlign::Top));
        assert!(style.wrap);
        w.shortcut('z');
        assert!(!w.rt.state.project().style().wrap);
        w.rt.update(|_, tx| tx.focus("wrap", true));
        w.keys(" ");
        assert!(w.rt.state.project().style().wrap);
        assert_eq!(
            w.rt.state.project().results.value(0, B2),
            Value::Num(4800.0)
        );
    }
}

#[test]
fn custom_number_formats_leave_untouched_text_and_keep_automatic_precision() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.choose("text");
    w.keys("007\n");
    w.rt.click("table-0-B2");
    w.choose("custom-format");
    let mut nav = KeyEvent::from(Key::Text("a".into()));
    nav.mods.ctrl = true;
    w.rt.key(nav);
    w.rt.frame(FRAME);
    w.rt.click("table-0-C2");
    assert_eq!(
        w.rt.state.project().results.value(0, B2),
        Value::text("007")
    );
    w.rt.click("table-0-B2");
    w.choose("auto");
    w.keys("12.5\n");
    w.rt.click("table-0-B2");
    w.choose("more-decimals");
    assert_eq!(w.rt.state.project().results.display(0, B2), "12.50");
    w.choose("custom-format");
    assert_eq!(w.rt.state.custom_format.as_ref().unwrap().text.text, "0.00");
    w.keys("0.00 \"kg\"\n");
    assert_eq!(w.rt.state.project().results.display(0, B2), "12.50 kg");
}

#[test]
fn custom_number_formats_apply_explicit_examples_and_mixed_selections() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("1/5/2026 7:08 PM\n");
    w.rt.click("table-0-B2");
    w.choose("custom-format");
    w.rt.click("custom-format-examples");
    w.pick("custom:mmm d, yyyy");
    w.press(Key::Enter);
    assert_eq!(w.rt.state.project().results.display(0, B2), "Jan 5, 2026");
    w.choose("pattern:0");
    w.drag(w.at("table-0-B2"), w.at("table-0-C2"));
    w.choose("custom-format");
    w.keys("0");
    w.rt.click("table-0-C3");
    let t = &w.rt.state.project().tables[0];
    assert_eq!(
        t.sheet.style(B2).format,
        t.sheet.style(Pos::new(2, 1)).format
    );
}

#[test]
fn custom_number_formats_finish_background_clicks_and_separate_following_commands() {
    let mut w = Window::open();
    w.drag(w.at("table-0-B2"), w.at("table-0-C2"));
    w.choose("custom-format");
    w.keys("0.00");
    w.drag((240.0, 520.0), (240.0, 520.0));
    assert!(w.rt.state.custom_format.is_none());
    assert_eq!(w.rt.state.project().results.display(0, B2), "4800.00");
    w.rt.click("table-0-B2");
    w.choose("custom-format");
    w.keys("0.0");
    w.press(Key::Enter);
    w.choose("bold");
    w.shortcut('z');
    assert!(!w.rt.state.project().tables[0].sheet.style(B2).bold);
    assert_eq!(w.rt.state.project().results.display(0, B2), "4800.0");
}

#[test]
fn custom_number_formats_keep_typing_undo_and_end_on_canvas_switch_or_replacement() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.choose("custom-format");
    w.keys("0.000");
    w.shortcut('z');
    assert!(w.rt.state.custom_format.is_some());
    w.press(Key::Escape);
    assert_eq!(w.rt.state.project().results.display(0, B2), "$4,800.00");
    w.choose("custom-format");
    w.keys("0.0");
    w.rt.click("new-canvas");
    assert!(w.rt.state.custom_format.is_none());
    assert_eq!(w.rt.state.projects[0].results.display(0, B2), "4800.0");
    assert_eq!(
        w.rt.state.project().tables[0].sheet.style(B2).format,
        Format::Auto
    );
    w.press(Key::Escape);
    w.rt.click("project-0");
    w.rt.click("table-0-B2");
    w.choose("custom-format");
    w.keys("0.0000");
    w.rt.update(|s, _| s.project_mut().tables[0].id = uuid::Uuid::new_v4());
    w.rt.click("table-0-C2");
    assert!(w.rt.state.custom_format.is_none());
    assert_eq!(w.rt.state.project().results.display(0, B2), "4800.0");
}

#[test]
fn custom_number_formats_preview_apply_undo_and_reopen() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-B2");
    w.keys("12.345\n");
    w.rt.click("table-0-B2");
    w.choose("custom-format");
    w.keys("0.000");
    assert_eq!(w.rt.state.project().results.display(0, B2), "$12.35");
    assert!(
        w.rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, n)| n.label() == Some("Example: 12.345"))
    );
    w.press(Key::Enter);
    assert!(w.rt.state.custom_format.is_none());
    assert_eq!(w.rt.state.project().results.display(0, B2), "12.345");
    w.shortcut('z');
    assert_eq!(w.rt.state.project().results.display(0, B2), "$12.35");
    w.rt.update(|s, tx| s.undo(true, tx));
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    assert_eq!(w.rt.state.project().results.display(0, B2), "12.345");
    assert_eq!(
        w.rt.state.project().results.value(0, B2),
        Value::Num(12.345)
    );
}

#[test]
fn custom_number_formats_cancel_invalid_input_choose_examples_and_finish_on_blur() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.choose("custom-format");
    w.keys("0.00\"");
    w.press(Key::Enter);
    assert!(w.rt.state.custom_format.is_some());
    assert_eq!(w.rt.state.project().results.display(0, B2), "$4,800.00");
    w.press(Key::Escape);
    assert!(w.rt.state.custom_format.is_none());
    w.choose("custom-format");
    w.press(Key::Tab);
    assert!(w.rt.state.custom_format.is_some());
    w.keys(" ");
    w.pick("custom:0.00E+00");
    w.press(Key::Enter);
    assert_eq!(w.rt.state.project().results.display(0, B2), "4.80E+03");
    w.choose("custom-format");
    w.keys("0.0");
    w.rt.click("table-0-C2");
    assert!(w.rt.state.custom_format.is_none());
    assert_eq!(w.rt.state.project().results.display(0, B2), "4800.0");
    assert_eq!(
        w.rt.state.project().tables[0]
            .sheet
            .style(Pos::new(2, 1))
            .format,
        Format::Currency
    );
    w.rt.click("table-0-B2");
    w.choose("custom-format");
    w.keys("0.000");
    w.press(Key::Tab);
    w.press(Key::Escape);
    assert!(w.rt.state.custom_format.is_none());
    assert_eq!(w.rt.state.project().results.display(0, B2), "4800.0");
}

#[test]
fn numeral_system_formats_copy_undo_and_reopen_without_changing_values() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-B2");
    w.keys("255\n");
    w.rt.click("table-0-B2");
    w.choose("numerals");
    w.rt.click("inspector-toggle");
    w.rt.click("numeral-base");
    w.pick("radix:base:16");
    w.rt.click("numeral-places");
    w.pick("radix:places:4");
    assert_eq!(w.rt.state.project().results.display(0, B2), "00FF");
    w.rt.click("table-0-B2");
    w.keys("-10\n");
    w.rt.click("table-0-B2");
    w.rt.click("numeral-negative");
    w.pick("radix:negative:twos");
    assert_eq!(w.rt.state.project().results.display(0, B2), "FFF6");
    assert!(!w.enabled("more-decimals"));
    w.shortcut('z');
    assert_eq!(w.rt.state.project().results.display(0, B2), "-000A");
    w.rt.update(|s, tx| s.undo(true, tx));
    w.rt.frame(FRAME);
    w.shortcut('c');
    w.rt.click("table-0-D2");
    w.shortcut('v');
    w.rt.click("table-0-C2");
    w.choose("auto");
    w.keys("=B2*2\n");
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    let p = w.rt.state.project();
    assert_eq!(p.results.value(0, B2), Value::Num(-10.0));
    assert_eq!(p.results.display(0, B2), "FFF6");
    assert_eq!(p.results.display(0, Pos::new(3, 1)), "FFF6");
    assert_eq!(p.results.value(0, Pos::new(2, 1)), Value::Num(-20.0));
    assert_eq!(p.results.display(0, Pos::new(2, 1)), "FFEC");
}

#[test]
fn fixed_fraction_styles_keep_halfway_rounding_after_subtraction() {
    let mut s = Canvas::new();
    let tx = &mut Tx::default();
    for (amount, whole, pattern, shown, part) in [
        ("2.005", "2", "# ?/100", "2 1/100", "1/100"),
        ("1.249999", "1", "# ?/2", "1", "0"),
        ("1.00499999", "1", "# ?/100", "1", "0"),
        ("129.075", "2", "# ?/100", "129 8/100", "127 8/100"),
        ("129.075", "129", "# ?/100", "129 8/100", "8/100"),
    ] {
        let p = s.project_mut();
        p.active = (0, Pos::new(0, 0));
        p.far = Some(Pos::new(1, 0));
        p.tables[0].sheet.enter(Pos::new(0, 0), amount);
        p.tables[0]
            .sheet
            .enter(Pos::new(1, 0), &format!("=A1-{whole}"));
        p.recalculate();
        s.format(&format!("pattern:{pattern}"), tx);
        let p = s.project();
        assert_eq!(p.results.display(0, Pos::new(0, 0)), shown);
        assert_eq!(p.results.display(0, Pos::new(1, 0)), part);
    }
}

#[test]
fn fixed_fraction_styles_work_in_the_menu_inspector_and_quick_actions() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("1 3/4\n");
    w.rt.click("table-0-C2");
    w.choose("auto");
    w.keys("=B2*2\n");
    w.rt.click("table-0-B2");
    w.rt.click("inspector-toggle");
    for (id, expected) in [
        ("pattern:# ?/2", "2"),
        ("pattern:# ?/4", "1 3/4"),
        ("pattern:# ?/8", "1 6/8"),
        ("pattern:# ?/16", "1 12/16"),
        ("pattern:# ?/10", "1 8/10"),
        ("pattern:# ?/100", "1 75/100"),
    ] {
        w.choose(id);
        assert_eq!(w.rt.state.project().results.display(0, B2), expected);
        assert_eq!(w.item(id).checked_state(), Some(true));
        w.rt.click("format-style");
        w.pick(id);
        assert_eq!(w.rt.state.project().results.display(0, B2), expected);
        assert!(!w.enabled("more-decimals"));
    }
    w.shortcut('k');
    w.keys("fraction eighths\n");
    assert_eq!(w.rt.state.project().results.display(0, B2), "1 6/8");
    w.shortcut('z');
    let p = w.rt.state.project();
    assert_eq!(p.results.display(0, B2), "1 75/100");
    assert_eq!(p.results.value(0, B2), Value::Num(1.75));
    assert_eq!(p.results.value(0, Pos::new(2, 1)), Value::Num(3.5));
}

#[test]
fn fixed_fraction_styles_copy_and_reopen_without_rounding_the_number() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-B2");
    w.keys("16 3/20\n");
    w.rt.click("table-0-B2");
    w.choose("pattern:# ?/10");
    w.shortcut('c');
    w.rt.click("table-0-D2");
    w.shortcut('v');
    w.rt.click("table-0-C2");
    w.choose("auto");
    w.keys("=B2*2\n");
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    let p = w.rt.state.project();
    assert_eq!(p.results.value(0, B2), Value::Num(16.15));
    assert_eq!(p.results.display(0, B2), "16 2/10");
    assert_eq!(p.results.display(0, Pos::new(3, 1)), "16 2/10");
    assert_eq!(p.results.value(0, Pos::new(2, 1)), Value::Num(32.3));
    assert_eq!(p.results.display(0, Pos::new(2, 1)), "32 3/10");
}

fn flatten(items: &[MenuItem<Canvas>]) -> Vec<MenuItem<Canvas>> {
    let one = |item: &MenuItem<Canvas>| match item.children() {
        Some(children) => flatten(children),
        None => vec![item.clone()],
    };
    items
        .iter()
        .filter(|i| !i.is_separator())
        .flat_map(one)
        .collect()
}

impl Window {
    fn heading_key(&mut self) {
        let mut key = KeyEvent::from(Key::Function(10));
        key.mods.shift = true;
        self.rt.key(key);
        self.rt.frame(FRAME);
    }

    pub(super) fn headings() -> Self {
        let mut rt = build()
            .in_window_popup_menus(true)
            .headless_runtime((1330.0, 740.0), Env::new(false, 2.0));
        rt.use_clipboard(&rune::clipboard::memory());
        rt.frame(FRAME);
        Self { rt }
    }

    fn popup(&self) -> rune::PopupMenu {
        self.rt
            .popup_menu()
            .cloned()
            .or_else(|| self.rt.state.menu.as_ref().map(|m| m.menu().clone()))
            .expect("the heading menu is open")
    }

    fn heading_title(&self, id: &str) -> String {
        self.popup().find(id).unwrap().title().to_owned()
    }

    pub(super) fn dismiss_popup(&mut self) {
        if self.rt.state.menu.is_none() {
            self.rt.resolve_popup(None).unwrap();
        } else {
            self.rt.update(|s, tx| {
                s.menu = None;
                tx.resolve_popup_menu(None);
            });
        }
        self.rt.frame(FRAME);
    }

    fn heading_anchor(&mut self, key: &str) {
        let all = self.rt.elements();
        let rect = all
            .iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap()
            .rect;
        let menu = self.rt.state.menu.as_ref().unwrap();
        assert_eq!(menu.anchor(), &rune::PopupAnchor::Key(key.into()));
        assert_eq!(menu.anchor_rect(), Some(rect));
        assert_eq!(
            (menu.point().x, menu.point().y),
            (rect[0], rect[1] + rect[3])
        );
    }

    fn arrow_opacity(&self, key: &str) -> f32 {
        self.rt
            .elements()
            .iter()
            .find(|e| e.key.as_deref() == Some(&format!("{key}-mark")))
            .unwrap()
            .opacity
    }

    // From the menu bar as it is now. A dimmed item can't be chosen.
    pub(super) fn item(&self, id: &str) -> MenuItem<Canvas> {
        let mut items = flatten(&self.rt.state.menu_items()).into_iter();
        items.find(|i| i.item_id() == id).unwrap()
    }

    /// Control-F5 goes to the first button of the toolbar.
    fn toolbar(&mut self) {
        let mut key = KeyEvent::from(Key::Function(5));
        key.mods.ctrl = true;
        self.rt.key(key);
        self.rt.frame(FRAME);
    }

    pub(super) fn choose(&mut self, id: &str) {
        let item = self.item(id);
        assert!(item.is_enabled(), "{id} is dimmed");
        self.rt.update(|s, tx| {
            assert!(item.invoke(s, tx));
        });
        self.rt.frame(FRAME);
    }

    pub(super) fn enabled(&self, id: &str) -> bool {
        self.rt.state.available(id)
    }

    // One of each kind of selection, freshly opened.
    fn selecting(what: &str) -> Self {
        let mut w = Self::open();
        match what {
            "cells" => w.drag(w.at("table-0-B2"), w.at("table-0-C3")),
            "rows" => w.rt.click("table-0-row-2"),
            "columns" => w.rt.click("table-0-col-1"),
            "tables" => {
                w.rt.click("add-table");
                w.rt.frame(FRAME);
                w.shortcut('a');
                w.shortcut('a');
            }
            "chart" => {
                w.tool("add-chart");
                w.rt.frame(FRAME);
            }
            "caption" => w.choose("show-caption"),
            _ => unreachable!(),
        }
        w
    }
}

#[test]
fn heading_keys_use_visible_axes() {
    let mut w = Window::headings();
    w.rt.update(|s, _| _ = s.project_mut().tables[0].hidden_cols.insert(0));
    w.rt.click("table-0-row-1");
    w.heading_key();
    w.heading_anchor("table-0-row-1");
    w.dismiss_popup();
    w.rt.update(|s, _| s.project_mut().tables[0].hidden_rows.extend([0, 5]));
    w.rt.frame(FRAME);
    w.drag(w.at("table-0-B2"), w.at("table-0-B5"));
    w.heading_key();
    w.heading_anchor("table-0-col-1");
}

#[test]
fn heading_keys_reveal_offscreen_headers() {
    for (name, pan) in [("col-1", [18.0, -66.0]), ("row-1", [-34.0, 18.0])] {
        let mut w = Window::headings();
        let key = format!("table-0-{name}");
        w.rt.click(&key);
        w.rt.update(|s, _| s.project().pan_to(pan));
        w.rt.frame(FRAME);
        w.heading_key();
        let menu = w.rt.state.menu.as_ref().unwrap();
        let r = menu.anchor_rect().unwrap();
        let stage = w.rt.presented("canvas").unwrap().0;
        assert!((0..2).all(|a| r[a] >= stage[a] && r[a] + r[a + 2] <= stage[a] + stage[a + 2]));
        w.heading_anchor(&key);
    }
}

#[test]
fn fx5_whole_rows_keep_their_menu_with_a_hidden_first_column() {
    for zoom in [1.0, 0.2, MIN_ZOOM] {
        let mut w = Window::headings();
        w.rt.update(|s, _| {
            s.project_mut().tables[0].hidden_cols.insert(0);
        });
        w.rt.frame(FRAME);
        w.drag(w.at("table-0-row-1"), w.at("table-0-row-3"));
        let selection = (w.rt.state.project().active, w.rt.state.project().far);
        w.rt.update(|s, _| s.project_mut().zoom = zoom);
        w.rt.frame(FRAME);
        w.heading_key();
        assert_eq!(
            (w.rt.state.project().active, w.rt.state.project().far),
            selection
        );
        assert_eq!(w.heading_title("row-above"), "Add 3 Rows Above");
        w.heading_anchor("table-0-row-1");
    }
}

#[test]
fn fx5_whole_columns_keep_their_menu_with_a_hidden_first_row() {
    for zoom in [1.0, 0.2, MIN_ZOOM] {
        let mut w = Window::headings();
        w.rt.update(|s, _| {
            s.project_mut().tables[0].hidden_rows.insert(0);
        });
        w.rt.frame(FRAME);
        w.drag(w.at("table-0-col-1"), w.at("table-0-col-2"));
        let selection = (w.rt.state.project().active, w.rt.state.project().far);
        w.rt.update(|s, _| s.project_mut().zoom = zoom);
        w.rt.frame(FRAME);
        w.heading_key();
        assert_eq!(
            (w.rt.state.project().active, w.rt.state.project().far),
            selection
        );
        assert_eq!(w.heading_title("col-left"), "Add 2 Columns Before");
        w.heading_anchor("table-0-col-1");
    }
}

#[test]
fn heading_filter_choices_work_without_matching_rows() {
    let mut w = Window::headings();
    w.rt.update(|s, _| s.project_mut().tables[0].sheet.header = false);
    w.menu("table-0-col-0", "filter:0:blank");
    assert!(w.rt.find("table-0-A2").is_none());
    w.rt.click("table-0-menu-col-0");
    let menu = w.popup();
    for id in ["filter:0:1", "filter:0:filled", "filter-more:0"] {
        assert!(menu.find(id).unwrap().is_enabled(), "{id}");
    }
    w.pick("filter:0:1");
    assert!(w.rt.find("table-0-A2").is_some());
}

#[test]
fn heading_arrows_leave_room_for_hidden_columns() {
    let mut w = Window::headings();
    w.rt.update(|s, _| _ = s.project_mut().tables[0].hidden_cols.insert(3));
    w.rt.frame(FRAME);
    let arrow = w.rt.presented("table-0-menu-col-2").unwrap().0;
    let hidden = w.rt.presented("table-0-hidden-column-3").unwrap().0;
    assert!(arrow[0] + arrow[2] <= hidden[0]);
    w.rt.click("table-0-menu-col-2");
    w.heading_anchor("table-0-col-2");
}

#[test]
fn heading_filter_status_is_distinct_from_selection_arrows() {
    let mut w = Window::headings();
    w.menu("table-0-col-1", "filter:1:filled");
    w.rt.click("table-0-row-1");
    w.rt.pointer_move(1000.0, 600.0);
    w.rt.frame(FRAME);
    let items = w.rt.elements();
    let head = items
        .iter()
        .find(|e| e.key.as_deref() == Some("table-0-col-1"))
        .unwrap();
    assert_eq!(head.text.as_deref(), Some("B ▾"));
    assert!(head.accessible_name.as_ref().unwrap().ends_with("filtered"));
    assert_eq!(w.arrow_opacity("table-0-menu-col-1"), 0.0);
    assert_eq!(w.arrow_opacity("table-0-menu-row-1"), 1.0);
}

#[test]
fn heading_titles_say_what_will_happen() {
    let mut w = Window::headings();
    w.rt.update(|s, _| _ = s.project_mut().tables[0].hidden_cols.insert(1));
    w.rt.click("table-0-menu-row-1");
    assert_eq!(w.heading_title("fit-columns"), "Fit 3 Columns");
    // On a footer a row goes above it, whatever the command is called elsewhere.
    let mut w = Window::headings();
    w.rt.update(|s, _| s.project_mut().tables[0].footer = true);
    w.rt.click("table-0-menu-row-5");
    assert_eq!(w.heading_title("row-below"), "Add Row Above Footer");
    w.pick("row-below");
    let t = &w.rt.state.project().tables[0];
    assert_eq!(t.sheet.input(Pos::new(1, 6)), "=SUM(B2:B6)");
}

#[test]
fn heading_arrows_follow_hover_selection_and_zoom_without_overlapping() {
    for zoom in [0.5, 1.0, 2.0] {
        let mut w = Window::headings();
        w.rt.set_viewport((2300.0, 1500.0), 2.0);
        w.rt.update(|s, tx| {
            s.project().tables[1].position.set([1500.0, 0.0]);
            s.zoom_at(zoom, [layout::EDGE; 2], tx);
        });
        w.rt.frame(FRAME);
        assert_eq!(w.arrow_opacity("table-0-menu-col-1"), 0.0);
        let (x, y) = w.at("table-0-col-1");
        w.rt.pointer_move(x, y);
        w.rt.frame(FRAME);
        assert_eq!(w.arrow_opacity("table-0-menu-col-1"), 1.0);
        w.rt.pointer_move(1000.0, 1200.0);
        w.rt.frame(FRAME);
        assert_eq!(w.arrow_opacity("table-0-menu-col-1"), 0.0);
        w.rt.click("table-0-col-1");
        w.rt.frame(FRAME);
        assert_eq!(w.rt.state.project().range().to_string(), "B1:B6");
        w.rt.pointer_move(1000.0, 1200.0);
        w.rt.frame(FRAME);
        // Its menu is about columns, so the rows stay calm.
        assert_eq!(w.arrow_opacity("table-0-menu-col-1"), 1.0);
        assert_eq!(w.arrow_opacity("table-0-menu-row-2"), 0.0);
        w.rt.click("table-0-menu-col-1");
        w.rt.frame(FRAME);
        w.heading_anchor("table-0-col-1");
        w.pick("col-right");
        assert_eq!(w.rt.state.project().tables[0].cols, 5);
        w.shortcut('z');
        assert_eq!(w.rt.state.project().tables[0].cols, 4);
        w.drag(w.at("table-0-row-1"), w.at("table-0-row-3"));
        assert_eq!(w.rt.state.project().range().to_string(), "A2:D4");
        for row in 1..=3 {
            assert_eq!(w.arrow_opacity(&format!("table-0-menu-row-{row}")), 1.0);
        }
        let all = w.rt.elements();
        let rect = |key: &str| {
            all.iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap()
                .rect
        };
        let arrow = rect("table-0-menu-col-1");
        let divider = rect("table-0-resize-col-1");
        assert!(arrow[0] + arrow[2] <= divider[0]);
        let arrow = rect("table-0-menu-row-2");
        let divider = rect("table-0-resize-row-2");
        assert!(arrow[1] + arrow[3] <= divider[1]);
        w.rt.click("table-0-menu-row-2");
        w.rt.frame(FRAME);
        w.heading_anchor("table-0-row-2");
        assert_eq!(w.heading_title("delete-rows"), "Delete 3 Rows");
        w.pick("row-below");
        assert_eq!(w.rt.state.project().tables[0].rows, 9);
        w.shortcut('z');
        assert_eq!(w.rt.state.project().tables[0].rows, 6);
    }
    let mut w = Window::headings();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].sheet.set_width(1, 32.0);
        p.tables[0].rows = 1002;
        p.tables[0].hidden_rows.extend(0..999);
        p.recalculate();
    });
    w.rt.frame(FRAME);
    assert!(w.rt.find("table-0-menu-col-1").is_none());
    let all = w.rt.elements();
    let number = all
        .iter()
        .find(|e| e.key.as_deref() == Some("table-0-row-999"))
        .unwrap();
    assert_eq!(number.text.as_deref(), Some("1000"));
    assert!(number.text_size.unwrap()[0] <= number.rect[2] - 12.0);
    w.rt.click("table-0-menu-row-999");
    w.rt.frame(FRAME);
    assert!(w.popup().find("fit-rows").is_some());
}

#[test]
fn heading_menus_match_right_clicks_offer_table_commands_and_name_counts() {
    for (arrow, heading) in [
        ("table-0-menu-col-1", "table-0-col-1"),
        ("table-0-menu-row-2", "table-0-row-2"),
    ] {
        let mut w = Window::headings();
        w.rt.click(arrow);
        w.rt.frame(FRAME);
        let menu = w.popup();
        w.dismiss_popup();
        let (x, y) = w.at(heading);
        w.rt.secondary_down(x, y);
        w.rt.secondary_up(x, y);
        w.rt.frame(FRAME);
        assert_eq!(w.popup(), menu, "the same menu: {heading}");
        let ids = "row-above row-below col-left col-right delete-cols delete-rows fit-columns \
                   fit-rows freeze-row freeze-col sort-more filter-more header header-col footer \
                   banded gridlines fill-down fill-right";
        for id in ids.split(' ') {
            assert!(menu.find(id).is_some(), "missing {id} for {heading}");
        }
        if heading.contains("-col-") {
            for id in ["sort-up", "sort-down", "hide-cols", "filter:1:filled"] {
                assert!(menu.find(id).unwrap().is_enabled(), "{id}");
            }
            assert!(menu.find("header").unwrap().is_checked());
            w.pick("sort-up");
            assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$1600");
            w.shortcut('z');
            assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
            w.rt.click(arrow);
            w.pick("filter:1:filled");
            assert!(w.rt.state.project().tables[0].filter.is_some());
            w.shortcut('z');
            assert!(w.rt.state.project().tables[0].filter.is_none());
            w.rt.update(|s, _| s.project_mut().tables[0].sheet.set_width(1, 300.0));
            w.rt.frame(FRAME);
            w.rt.click(arrow);
            w.pick("fit-columns");
            assert!(w.rt.state.project().tables[0].sheet.width(1) < 300.0);
            w.shortcut('z');
            assert_eq!(w.rt.state.project().tables[0].sheet.width(1), 300.0);
            w.rt.update(|s, _| _ = s.project_mut().tables[0].hidden_rows.insert(0));
            w.rt.click(arrow);
            assert_eq!(w.heading_title("row-above"), "Add 6 Rows Above");
            w.dismiss_popup();
        } else {
            assert!(menu.find("hide-rows").unwrap().is_enabled());
            assert_eq!(menu.find("delete-rows").unwrap().title(), "Delete Row");
            w.pick("fit-rows");
            w.rt.click(arrow);
            w.pick("hide-rows");
            assert!(w.rt.state.project().tables[0].hidden_rows.contains(&2));
            w.shortcut('z');
            assert!(!w.rt.state.project().tables[0].hidden_rows.contains(&2));
        }
    }
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.drag(w.at("table-0-col-0"), w.at("table-0-col-2"));
    w.rt.click("table-0-menu-col-1");
    w.rt.frame(FRAME);
    let menu = w.popup();
    for (id, title) in [
        ("delete-cols", "Delete 3 Columns"),
        ("hide-cols", "Hide 3 Columns"),
        ("col-right", "Add 3 Columns After"),
        ("fit-columns", "Fit 3 Columns"),
    ] {
        assert_eq!(menu.find(id).unwrap().title(), title);
        assert_eq!(w.item(id).title(), title);
    }
    w.pick("hide-cols");
    assert_eq!(w.rt.state.project().tables[0].hidden_cols, [0, 1, 2].into());
    w.shortcut('z');
    assert!(w.rt.state.project().tables[0].hidden_cols.is_empty());
    w.rt.update(|s, _| _ = s.project_mut().tables[0].heights.insert(2, 90.0));
    w.rt.frame(FRAME);
    w.rt.click("table-0-menu-row-2");
    w.pick("fit-rows");
    assert!(!w.rt.state.project().tables[0].heights.contains_key(&2));
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[0].heights[&2], 90.0);
    w.rt.click("table-0-menu-row-0");
    w.pick("footer");
    assert!(w.rt.state.project().tables[0].footer);
    w.shortcut('z');
    assert!(!w.rt.state.project().tables[0].footer);
    w.rt.click("table-0-menu-row-0");
    w.pick("footer");
    w.rt.frame(1.0);
    drop(w);
    assert!(file.open().rt.state.project().tables[0].footer);
}

#[test]
fn heading_arrow_drags_do_nothing_and_keyboard_and_voiceover_open_the_menu() {
    use rune::a11y::{Action, ActionData};
    let mut w = Window::headings();
    let place = |w: &Window| (w.rt.state.project().active, w.rt.state.project().far);
    let closed = |w: &Window| w.rt.popup_menu().is_none() && w.rt.state.menu.is_none();
    let was = place(&w);
    for key in ["table-0-menu-col-1", "table-0-menu-row-2"] {
        let (x, y) = w.at(key);
        w.drag((x, y), (x + 90.0, y + 68.0));
        assert!(place(&w) == was && closed(&w));
        w.rt.pointer_down(x, y);
        w.rt.pointer_move(x + 90.0, y);
        w.rt.frame(FRAME);
        w.rt.pointer_move(x, y);
        w.rt.pointer_up(x, y);
        w.rt.frame(FRAME);
        assert!(place(&w) == was && closed(&w));
        w.rt.pointer_down(x, y);
        w.press(Key::Escape);
        w.rt.pointer_up(x, y);
        w.rt.frame(FRAME);
        assert!(closed(&w));
    }
    for (heading, label) in [
        ("table-0-col-1", "Menu for Column B"),
        ("table-0-row-1", "Menu for Row 2"),
    ] {
        w.rt.click(heading);
        w.rt.frame(FRAME);
        w.heading_key();
        w.heading_anchor(heading);
        w.dismiss_popup();
        let tree = w.rt.accessibility_tree();
        let node = tree
            .nodes
            .iter()
            .find(|(_, n)| n.author_id() == Some(heading))
            .unwrap();
        let action = node
            .1
            .custom_actions()
            .iter()
            .find(|a| a.description == label)
            .unwrap()
            .id;
        assert!(w.rt.accessibility_action(
            heading,
            Action::CustomAction,
            Some(ActionData::CustomAction(action))
        ));
        w.rt.frame(FRAME);
        w.heading_anchor(heading);
        assert!(w.popup().find("fit-rows").is_some());
        w.dismiss_popup();
    }
}

#[test]
fn heading_menus_are_about_what_shows_and_leave_other_controls_alone() {
    let mut w = Window::headings();
    // Row 6 is hidden: B1:D5 is all there is to see of three columns.
    w.rt.click("table-0-B1");
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].hidden_rows.insert(5);
        (p.active, p.far) = ((0, Pos::new(1, 0)), Some(Pos::new(3, 4)));
    });
    w.rt.frame(FRAME);
    w.heading_key();
    assert_eq!(w.heading_title("delete-cols"), "Delete 3 Columns");
    w.dismiss_popup();
    w.shortcut('z');
    // Only the header and row 2 are left, and both are selected by their numbers.
    w.menu("table-0-col-0", "filter:0:1");
    w.drag(w.at("table-0-row-0"), w.at("table-0-row-1"));
    w.heading_key();
    assert!(w.heading_title("delete-rows").contains("Rows"));
    w.heading_anchor("table-0-row-0");
    w.dismiss_popup();
    // A button that has the keyboard gets the key.
    w.rt.click("table-0-B2");
    w.rt.update(|_, tx| tx.focus("new-canvas", true));
    w.rt.frame(FRAME);
    w.heading_key();
    assert!(w.rt.popup_menu().is_none() && w.rt.state.menu.is_none());
}

#[test]
fn heading_sorts_keep_hidden_cells_with_their_rows() {
    let mut w = Window::headings();
    w.rt.update(|s, _| s.project_mut().tables[0].hidden_cols.extend([2, 3]));
    w.drag(w.at("table-0-row-1"), w.at("table-0-row-3"));
    w.rt.update(|s, tx| s.command("sort-up:1", tx));
    let input = |col| w.rt.state.project().tables[0].sheet.input(Pos::new(col, 3));
    assert_eq!([input(1), input(2)], ["$4800", "$1900"]);
    // A column of which row 6 is hidden is sorted as a whole, also past a blank.
    let mut w = Window::headings();
    w.rt.update(|s, _| {
        let t = &mut s.project_mut().tables[0];
        t.sheet.enter(Pos::new(1, 3), "");
        t.hidden_rows.insert(5);
        s.project_mut().recalculate();
    });
    w.rt.frame(FRAME);
    w.drag(w.at("table-0-B1"), w.at("table-0-B5"));
    w.menu("table-0-col-1", "sort-up");
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$1600");
}

#[test]
fn every_menu_command_works_somewhere_and_none_is_a_dead_end() {
    fn prepare(w: &mut Window, what: &str, viewport: [f32; 2], window: (f32, f32)) {
        if w.rt.popup_menu().is_some() || w.rt.state.menu.is_some() {
            w.dismiss_popup();
        }
        w.rt.use_clipboard(&rune::clipboard::memory());
        w.rt.update(|s, tx| {
            *s = Canvas::new();
            tx.blur();
            s.viewport = viewport;
            s.window = window;
            s.initial_layout = false;
            s.project().arrange(s.project().logical(viewport));
            match what {
                "cells" => {
                    let p = s.project_mut();
                    p.selected.clear();
                    p.chart = None;
                    p.active = (0, B2);
                    p.far = Some(Pos::new(2, 2));
                    tx.instant();
                }
                "tables" => {
                    s.add_table(tx);
                    s.select_all_tables(tx);
                }
                "chart" => s.add_chart(tx),
                "caption" => s.act("show-caption", tx),
                "rows" | "columns" => {
                    let p = s.project_mut();
                    let end = Pos::new(p.tables[0].cols - 1, p.tables[0].rows - 1);
                    let (from, to) = match what {
                        "rows" => (Pos::new(0, 2), Pos::new(end.col, 2)),
                        _ => (Pos::new(1, 0), Pos::new(1, end.row)),
                    };
                    (p.active, p.far) = ((0, from), Some(to));
                    tx.instant();
                }
                _ => unreachable!(),
            }
        });
        w.rt.frame(FRAME);
    }

    let mut missed = std::collections::BTreeSet::new();
    for item in flatten(&Canvas::new().menu_items()) {
        assert!(missed.insert(item.item_id().to_owned()), "listed twice");
    }
    let mut w = Window::open();
    let (viewport, window) = (w.rt.state.viewport, w.rt.state.window);
    for what in ["cells", "tables", "chart", "caption", "rows", "columns"] {
        prepare(&mut w, what, viewport, window);
        let available: Vec<_> = missed
            .iter()
            .filter(|id| {
                w.enabled(id)
                    || matches!(
                        id.as_str(),
                        "open-link"
                            | "copy-link"
                            | "script-edit"
                            | "script-copy"
                            | "script-run"
                            | "script-stop"
                            | "paste-transposed"
                            | "paste-formats"
                            | "notices"
                            | "undo"
                            | "redo"
                            | "unlock"
                            | "next-error"
                            | "previous-error"
                            | "categories"
                            | "remove-category"
                            | "collapse-groups"
                            | "expand-groups"
                    )
            })
            .cloned()
            .collect();
        for id in available {
            prepare(&mut w, what, viewport, window);
            let mut dialog;
            let w = if id.starts_with("import") || id.starts_with("export") || id == "add-image" {
                dialog = Window::selecting(what);
                &mut dialog
            } else {
                &mut w
            };
            if id == "notices" && w.enabled("copy-style") {
                w.choose("copy-style");
            }
            if matches!(
                id.as_str(),
                "script-edit" | "script-copy" | "script-run" | "script-stop"
            ) {
                w.choose("script-new");
                if id == "script-edit" {
                    w.rt.click("script-done");
                    w.rt.frame(FRAME);
                }
                #[cfg(target_os = "macos")]
                if id == "script-stop" {
                    w.rt.update(|s, tx| {
                        s.scripts.editor.as_mut().unwrap().source =
                            TextEdit::new("while (true) {}");
                        s.run_script(tx);
                    });
                    w.rt.frame(FRAME);
                }
            }
            if matches!(id.as_str(), "open-link" | "copy-link") {
                w.rt.update(|s, tx| {
                    let p = s.project_mut();
                    p.selected.clear();
                    p.chart = None;
                    p.active = (0, Pos::new(0, 2));
                    p.far = None;
                    s.write("https://example.com");
                    tx.instant();
                });
            }
            if matches!(id.as_str(), "paste-transposed" | "paste-formats") {
                w.rt.update(|s, tx| {
                    let p = s.project_mut();
                    p.selected.clear();
                    p.chart = None;
                    p.active = (0, B2);
                    p.far = Some(Pos::new(2, 2));
                    s.copy(false, tx);
                });
                w.rt.frame(FRAME);
            }
            if matches!(
                id.as_str(),
                "categories" | "remove-category" | "collapse-groups" | "expand-groups"
            ) && w.enabled("add-category")
            {
                w.choose("add-category");
                if id == "expand-groups" {
                    w.choose("collapse-groups");
                }
            }
            if id == "transpose-table" {
                w.rt.click("add-table");
                w.rt.frame(FRAME);
            }
            if matches!(id.as_str(), "undo" | "redo") {
                w.rt.frame(FRAME);
                w.choose("add-table");
            }
            if id == "redo" {
                w.choose("undo");
            }
            if id == "unlock" {
                w.choose("lock");
            }
            if matches!(id.as_str(), "next-error" | "previous-error") {
                w.rt.update(|s, _| {
                    let p = s.project_mut();
                    p.selected.clear();
                    p.chart = None;
                    p.active = (0, B2);
                    p.far = None;
                    s.write("=1/0");
                });
            }
            // Help opens a browser and Google Sheets a dialog.
            if w.enabled(&id) && !["help", "google"].contains(&id.as_str()) {
                // An unknown command panics in a debug build.
                w.choose(&id);
                let notice =
                    w.rt.state
                        .notice
                        .filter(|_| !id.starts_with("total-"))
                        .filter(|_| id != "print");
                assert!(notice.is_none() || id == "paste-values", "{id}: {notice:?}");
                missed.remove(&id);
            }
        }
    }
    let mut w = Window::selecting("cells");
    w.choose("add-pivot");
    w.choose("plain-table");
    assert!(w.rt.state.notice.is_none());
    assert!(missed.remove("plain-table"));
    let mut w = Window::selecting("cells");
    w.choose("merge-cells");
    w.choose("unmerge-cells");
    assert!(w.rt.state.notice.is_none());
    assert!(missed.remove("unmerge-cells"));
    for id in ["stamp-date", "stamp-time", "stamp-both"] {
        let mut w = Window::open();
        w.choose("add-table");
        w.go(2, 1, 1);
        w.choose(id);
        assert!(!w.rt.state.project().tables[2].sheet.input(B2).is_empty());
        assert!(missed.remove(id));
    }
    // The other tables have no empty cells to go on into.
    for way in ["down", "left", "right", "up"] {
        let mut w = Window::selecting("cells");
        w.choose("add-table");
        w.rt.click("table-2-B3");
        w.rt.update(|s, _| s.write("Mon"));
        let id = format!("autofill-{way}");
        w.choose(&id);
        assert!(w.rt.state.notice.is_none());
        assert!(missed.remove(&id));
    }
    let missed: Vec<_> = missed.iter().map(String::as_str).collect();
    let linked = [
        "google",
        "google-add",
        "google-compare",
        "google-live-both",
        "google-live-off",
        "google-live-updates",
        "google-update",
        "google-visit",
    ];
    let expected = [
        &["filter-clear"][..],
        &linked,
        &["help", "paste-style", "show-cols", "show-rows"],
    ]
    .concat();
    assert_eq!(missed, expected);
}

#[test]
fn stamp_commands_log_fixed_local_values_through_menus_and_quick_actions() {
    let day = crate::engine::date::serial(2024, 2, 29);
    let time = 45_296.0 / 86_400.0;
    let _clock = rules::dates::Clock::at(day + time);
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.choose("add-table");
    w.go(2, 0, 1);
    w.choose("stamp-date");
    w.go(2, 1, 1);
    w.tool("stamp-time");
    w.go(2, 2, 1);
    w.choose("bold");
    let width = w.rt.state.project().tables[2].sheet.width(2);
    w.rt.update(|s, _| {
        s.project_mut().tables[2]
            .sheet
            .set_note(Pos::new(2, 1), Some("Logged"))
    });
    w.shortcut('k');
    w.keys("timestamp\n");
    let at = Pos::new(2, 1);
    let check = |w: &Window| {
        let p = w.rt.state.project();
        for (col, expected) in [(0, day), (1, time), (2, day + time)] {
            let pos = Pos::new(col, 1);
            assert_eq!(p.results.value(2, pos), Value::num(expected));
            assert!(!p.tables[2].sheet.input(pos).starts_with('='));
        }
        assert_eq!(p.results.display(2, B2), "12:34:56");
        assert_eq!(p.tables[2].sheet.note(at), Some("Logged"));
        assert!(p.tables[2].sheet.style(at).bold);
        assert!(p.tables[2].sheet.width(2) > width);
    };
    check(&w);
    let _next = rules::dates::Clock::at(day + 1.0);
    w.shortcut('z');
    let sheet = &w.rt.state.project().tables[2].sheet;
    assert!(sheet.input(at).is_empty() && sheet.style(at).bold);
    assert_eq!(sheet.note(at), Some("Logged"));
    assert_eq!(sheet.width(2), width);
    w.choose("redo");
    w.go(2, 2, 2);
    w.shortcut('k');
    w.keys("timestamp\n");
    assert_eq!(
        w.rt.state.project().results.value(2, Pos::new(2, 2)),
        Value::num(day + 1.0)
    );
    w.rt.update(|s, _| s.project_mut().recalculate());
    check(&w);
    w.rt.frame(1.0);
    w.wait_save();
    drop(w);
    check(&file.open());
}

#[test]
fn stamp_never_replaces_a_value_draft_selection_or_spill() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    assert!(!w.enabled("stamp-date"));
    w.choose("add-table");
    w.go(2, 1, 1);
    w.rt.frame(1.0);
    w.drag(w.at("table-2-B2"), w.at("table-2-C2"));
    assert!(!w.enabled("stamp-both"));
    w.rt.click("table-2-B2");
    w.keys("=SEQUENCE(2)");
    assert!(!w.enabled("stamp-time"));
    w.press(Key::Enter);
    w.rt.click("table-2-B3");
    assert_eq!(
        w.rt.state.project().results.value(2, Pos::new(1, 2)),
        Value::num(2.)
    );
    assert!(!w.enabled("stamp-date"));
    w.rt.click("table-2-C2");
    w.rt.update(|s, _| s.project_mut().tables[2].sheet.set_width(2, 80.0));
    w.choose("stamp-both");
    assert_eq!(w.rt.state.project().tables[2].sheet.width(2), 80.0);
    w.go(2, 2, 2);
    w.choose("lock");
    assert!(!w.enabled("stamp-time"));
}

#[test]
fn menu_commands_do_what_their_buttons_do() {
    let mut w = Window::selecting("cells");
    w.choose("bold");
    assert!(w.rt.state.project().tables[0].sheet.style(B2).bold);
    w.choose("row-below");
    assert_eq!(w.rt.state.project().tables[0].rows, 8);
    w.choose("gridlines");
    assert!(!w.rt.state.project().tables[0].gridlines);
    assert!(w.rt.state.project().tables[1].gridlines);
    w.choose("add-chart-pie");
    assert_eq!(w.rt.state.project().charts[0].kind, charts::ChartKind::Pie);
    w.choose("delete");
    assert!(w.rt.state.project().charts.is_empty());

    let mut w = Window::selecting("tables");
    w.choose("align-top");
    w.choose("header");
    let tables = &w.rt.state.project().tables;
    assert!(tables.iter().all(|t| !t.sheet.header));
    let tops: Vec<_> = tables.iter().map(|t| t.position.get()[1]).collect();
    assert_eq!(tops, [tops[0]; 3]);
    w.choose("duplicate-canvas");
    assert_eq!(w.rt.state.projects.len(), 2);
    w.choose("delete-canvas");
    assert_eq!(
        (w.rt.state.projects.len(), w.rt.state.deleted.len()),
        (1, 1)
    );
}

#[test]
fn commands_dim_and_check_with_the_selection() {
    let state = |w: &Window, ids: &[&str]| ids.iter().map(|id| w.enabled(id)).collect::<Vec<_>>();
    let ids = ["bold", "row-above", "align-left", "duplicate", "add-chart"];
    let cells = Window::selecting("cells");
    assert_eq!(state(&cells, &ids), [true, true, false, false, true]);
    let tables = Window::selecting("tables");
    assert_eq!(state(&tables, &ids), [false, false, true, true, false]);
    let chart = Window::selecting("chart");
    assert_eq!(state(&chart, &ids), [false, false, false, true, false]);

    let mut w = cells;
    assert_eq!(w.item("bold").checked_state(), Some(false));
    assert_eq!(w.item("currency").checked_state(), Some(true));
    assert_eq!(w.item("delete-rows").title(), "Delete 2 Rows");
    assert_eq!(w.item("sidebar").title(), "Hide Sidebar");
    w.choose("bold");
    w.choose("sidebar");
    assert_eq!(w.item("bold").checked_state(), Some(true));
    assert_eq!(w.item("sidebar").title(), "Show Sidebar");
    assert!(!w.item("align-left").is_enabled());
}

#[test]
fn a_command_keeps_the_cell_or_name_being_typed_first() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("77");
    w.choose("row-above");
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(1, 2)),
        "77"
    );
    w.rt.click("table-0-rename");
    w.keys("Takings");
    assert!(w.enabled("add-table"));
    w.choose("add-table");
    assert_eq!(w.rt.state.project().tables[0].name, "Takings");
    // Finding moves to another cell, so the draft has to be in its own first.
    w.rt.click("table-0-B3");
    w.keys("88");
    w.choose("find");
    w.keys("1900\n\x1b");
    w.rt.click("table-0-D2");
    let input = |c, r| w.rt.state.project().tables[0].sheet.input(Pos::new(c, r));
    assert_eq!((input(1, 2), input(2, 2)), ("88", "$1900"));
    // While something is on top, commands wait.
    w.choose("quick");
    assert!(w.rt.state.quick.is_some() && !w.enabled("add-table"));
}

#[test]
fn option_shortcuts_add_rows_and_columns_and_show_the_inspector() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    let mut ev: rune::KeyEvent = Key::Command('i').into();
    (ev.mods.alt, ev.mods.cmd) = (true, true);
    w.rt.key(ev);
    w.rt.frame(FRAME);
    assert!(w.rt.state.inspector && !w.rt.state.project().style().italic);
    let mut at = |key: Key| {
        let mut ev: rune::KeyEvent = key.into();
        ev.mods.alt = true;
        w.rt.key(ev);
        w.rt.frame(FRAME);
        let t = &w.rt.state.project().tables[0];
        (t.cols, t.rows, t.sheet.input(Pos::new(2, 2)).to_owned())
    };
    assert_eq!(at(Key::Up), (4, 7, "$1900".into()));
    assert_eq!(at(Key::Left), (5, 7, "$4800".into()));
    assert_eq!(at(Key::Right).0, 6);
    assert_eq!(at(Key::Down).1, 8);
}

#[test]
fn scientific_and_fraction_formats_work_from_the_menu_and_inspector() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("12345\n");
    w.rt.click("table-0-B2");
    w.choose("pattern:0.00E+00");
    assert_eq!(w.rt.state.project().results.display(0, B2), "1.23E+04");
    w.choose("more-decimals");
    assert_eq!(w.rt.state.project().results.display(0, B2), "1.235E+04");
    w.shortcut('z');
    assert_eq!(w.rt.state.project().results.display(0, B2), "1.23E+04");
    w.choose("fewer-decimals");
    assert_eq!(w.rt.state.project().results.display(0, B2), "1.2E+04");
    w.rt.click("inspector-toggle");
    w.rt.click("data-format");
    w.pick("fraction");
    assert_eq!(w.rt.state.project().results.display(0, B2), "12345");
    assert!(!w.enabled("more-decimals"));
    assert!(!w.item("fewer-decimals").is_enabled());
    w.rt.click("table-0-B2");
    w.keys("1 3/4\n");
    w.rt.click("table-0-B2");
    for (id, expected) in [
        ("fraction", "1 3/4"),
        ("pattern:# ??/??", "1 3/4"),
        ("pattern:# ???/???", "1 3/4"),
    ] {
        w.choose(id);
        assert_eq!(w.rt.state.project().results.display(0, B2), expected);
        assert_eq!(w.item(id).checked_state(), Some(true));
    }
    w.rt.click("format-style");
    w.pick("fraction");
    assert_eq!(w.rt.state.project().results.display(0, B2), "1 3/4");
    assert!(
        w.rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| node.label().is_some_and(|name| name.contains("1 3/4")))
    );
    w.shortcut('z');
    assert_eq!(w.item("pattern:# ???/???").checked_state(), Some(true));
}

#[test]
fn scientific_and_fraction_formats_keep_values_copy_and_reopen() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-B2");
    w.keys("1 3/4\n");
    w.rt.click("table-0-C2");
    w.keys("=B2*2\n");
    w.rt.click("table-0-B2");
    w.choose("fraction");
    w.shortcut('c');
    w.rt.click("table-0-D2");
    w.shortcut('v');
    w.rt.click("table-0-C2");
    w.choose("pattern:0.00E+00");
    let reply = w
        .agent(
            "read_table",
            serde_json::json!({"table": "Revenue", "range": "B2:D2", "styles": true, "plain": true}),
        )
        .unwrap();
    assert_eq!(reply["rows"][0], serde_json::json!([1.75, 3.5, 1.75]));
    assert!(reply.to_string().contains("# ?/?"));
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    let p = w.rt.state.project();
    assert_eq!(p.results.value(0, B2), Value::Num(1.75));
    assert_eq!(p.results.display(0, B2), "1 3/4");
    assert_eq!(p.results.display(0, Pos::new(2, 1)), "3.50E+00");
    assert_eq!(p.results.display(0, Pos::new(3, 1)), "1 3/4");
}

#[test]
fn scientific_and_fraction_style_menu_rechecks_its_selection() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.choose("fraction");
    w.rt.click("inspector-toggle");
    w.rt.click("format-style");
    w.rt.update(|s, _| {
        s.project_mut().active = (0, Pos::new(2, 1));
        s.project_mut().far = None;
    });
    w.pick("pattern:# ??/??");
    let style = w.rt.state.project().tables[0].sheet.style(Pos::new(2, 1));
    assert_eq!(style.format, Format::Currency);
    assert_eq!(
        w.rt.state.notice,
        Some("The selection changed. Choose the format again.")
    );
}

#[test]
fn scientific_and_fraction_keep_old_text_when_older_files_reopen() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let sheet = &mut p.tables[0].sheet;
        sheet.put(
            B2,
            Cell {
                input: "1 3/4".into(),
                ..Default::default()
            },
        );
        sheet.enter(Pos::new(1, 2), "2");
        sheet.enter(Pos::new(2, 1), "=SUM(B2:B3)");
        p.recalculate();
    });
    w.rt.frame(1.0);
    drop(w);
    let mut old: serde_json::Value =
        serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap();
    old["version"] = (persistence::VERSION - 1).into();
    std::fs::write(file.path(), serde_json::to_vec(&old).unwrap()).unwrap();
    let mut w = file.open();
    let p = w.rt.state.project();
    assert_eq!(p.results.value(0, B2), Value::text("1 3/4"));
    assert_eq!(p.results.value(0, Pos::new(2, 1)), Value::Num(2.0));
    w.rt.click("table-0-B2");
    w.keys("2 1/4\n");
    let p = w.rt.state.project();
    assert_eq!(p.results.value(0, B2), Value::Num(2.25));
    assert_eq!(p.results.value(0, Pos::new(2, 1)), Value::Num(4.25));
}

#[test]
fn scientific_and_fraction_decimals_use_the_effective_format() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("1 3/4\n");
    w.rt.click("table-0-B2");
    w.choose("fraction");
    w.rt.click("table-0-C2");
    w.choose("auto");
    w.keys("=B2\n");
    w.rt.click("table-0-C2");
    let at = Pos::new(2, 1);
    assert_eq!(w.rt.state.project().style().format, Format::Auto);
    assert_eq!(w.rt.state.project().results.display(0, at), "1 3/4");
    assert!(!w.enabled("more-decimals"));
    w.rt.update(|s, tx| s.format("more-decimals", tx));
    assert_eq!(
        w.rt.state.project().tables[0].sheet.style(at).decimals,
        None
    );
    w.choose("pattern:0.00E+00");
    assert_eq!(w.rt.state.project().results.display(0, at), "1.75E+00");
    w.rt.click("table-0-col-1");
    w.choose("pattern:0.00E+00");
    w.choose("more-decimals");
    assert_eq!(w.rt.state.project().results.display(0, B2), "1.750E+00");
    w.rt.click("table-0-B2");
    w.choose("fraction");
    w.rt.click("table-0-C2");
    w.choose("auto");
    w.choose("delete");
    w.rt.click("table-0-D2");
    w.keys("12345\n");
    w.rt.click("table-0-D2");
    w.choose("pattern:0.00E+00");
    for (from, to, expected) in [
        ("table-0-B2", "table-0-D2", "1.235E+04"),
        ("table-0-D2", "table-0-B2", "1.2345E+04"),
    ] {
        w.drag(w.at(from), w.at(to));
        assert!(w.enabled("more-decimals"));
        w.choose("more-decimals");
        assert_eq!(
            w.rt.state.project().results.display(0, Pos::new(3, 1)),
            expected
        );
        assert_eq!(w.rt.state.project().results.display(0, B2), "1 3/4");
    }
}

#[test]
fn toolbar_menus_share_commands_and_work_with_keyboard_and_voiceover() {
    let mut w = Window::headings();
    let items = flatten(&w.rt.state.menu_items());
    w.rt.update(|_, tx| tx.focus("insert", true));
    w.rt.frame(FRAME);
    w.press(Key::Enter);
    let menu = w.popup();
    for id in [
        "add-table",
        "add-pivot",
        "add-chart",
        "add-chart-bar",
        "add-chart-line",
        "add-chart-area",
        "add-chart-pie",
        "add-chart-donut",
        "add-text",
        "function",
        "note",
    ] {
        let popup = menu.find(id).unwrap();
        let bar = items.iter().find(|item| item.item_id() == id).unwrap();
        assert_eq!(popup.title(), bar.title());
        assert_eq!(popup.is_enabled(), bar.is_enabled());
        assert_eq!(
            popup.key_equivalent_shortcut(),
            bar.key_equivalent_shortcut()
        );
    }
    w.pick("add-chart-line");
    assert_eq!(w.rt.state.project().charts[0].kind, charts::ChartKind::Line);
    w.shortcut('z');
    assert!(w.rt.state.project().charts.is_empty());
    let items = flatten(&w.rt.state.menu_items());
    assert!(w.rt.accessibility_action("arrange", rune::a11y::Action::Click, None));
    w.rt.frame(FRAME);
    for id in ["gather", "reset", "align-left", "distribute-horizontal"] {
        let popup = w.popup();
        assert_eq!(
            popup.find(id).unwrap().is_enabled(),
            items
                .iter()
                .find(|item| item.item_id() == id)
                .unwrap()
                .is_enabled()
        );
    }
    w.pick("gather");
    w.rt.click("table-0-title");
    w.shortcut('a');
    w.rt.click("insert");
    w.rt.frame(FRAME);
    assert!(!w.popup().find("add-chart").unwrap().is_enabled());
    assert!(!w.popup().find("note").unwrap().is_enabled());
    w.dismiss_popup();
    w.rt.click("table-0-B2");
    w.tool("add-text");
    w.keys("A heading\x1b");
    assert_eq!(
        w.rt.state.project().charts[0].title.as_deref(),
        Some("A heading")
    );
}

#[test]
fn toolbar_fits_three_widths_in_both_themes_with_panels_and_exposes_states() {
    for dark in [false, true] {
        for width in [740.0, 1000.0, 1330.0] {
            for sidebar in [false, true] {
                for inspector in [false, true] {
                    let mut rt = build()
                        .in_window_popup_menus(true)
                        .headless_runtime((width, 440.0), Env::new(dark, 2.0));
                    rt.update(|s, _| {
                        s.sidebar = sidebar;
                        s.inspector = inspector;
                    });
                    rt.frame(FRAME);
                    let elements = rt.elements();
                    let bar = elements
                        .iter()
                        .find(|e| e.key.as_deref() == Some("toolbar"))
                        .unwrap()
                        .rect;
                    let mut buttons = Vec::new();
                    for key in [
                        "add-table",
                        "insert",
                        "arrange",
                        "quick",
                        "inspector-toggle",
                        "format",
                        "bold",
                        "italic",
                        "left",
                        "center",
                        "right",
                    ] {
                        if let Some(e) = elements.iter().find(|e| e.key.as_deref() == Some(key)) {
                            assert!(
                                e.rect[0] >= bar[0] && e.rect[0] + e.rect[2] <= width,
                                "{key} at {width}, sidebar {sidebar}, inspector {inspector}: {:?}",
                                e.rect
                            );
                            assert!(e.help.as_ref().is_some_and(|help| !help.is_empty()));
                            buttons.push(e.rect);
                        }
                    }
                    buttons.sort_by(|a, b| a[0].total_cmp(&b[0]));
                    assert!(
                        buttons
                            .windows(2)
                            .all(|pair| pair[0][0] + pair[0][2] <= pair[1][0] + 0.1)
                    );
                    if width == 740.0 {
                        let mut w = Window { rt };
                        w.rt.click("quick");
                        w.rt.frame(FRAME);
                        assert!(w.popup().find("quick").is_some());
                        let menu = w.popup();
                        w.dismiss_popup();
                        w.rt.update(|_, tx| tx.focus("quick", true));
                        w.rt.frame(FRAME);
                        w.press(Key::Enter);
                        assert_eq!(w.popup(), menu);
                        w.pick("center");
                        assert_eq!(w.rt.state.project().style().align, Some(HAlign::Center));
                    }
                }
            }
        }
    }
    let mut w = Window::open();
    let toggled = |w: &Window| {
        let tree = w.rt.accessibility_tree();
        let node = tree
            .nodes
            .iter()
            .find(|(_, n)| n.author_id() == Some("bold"))
            .unwrap();
        node.1.toggled()
    };
    let before = toggled(&w);
    assert_eq!(
        w.rt.elements()
            .iter()
            .find(|e| e.key.as_deref() == Some("bold"))
            .unwrap()
            .help
            .as_deref(),
        Some("Bold (⌘B)")
    );
    w.rt.click("bold");
    assert_ne!(before, toggled(&w));
}

#[test]
fn toolbar_menus_refuse_changed_canvases_tables_and_selections() {
    for change in 0..4 {
        let mut w = Window::headings();
        w.rt.click("insert");
        w.rt.frame(FRAME);
        w.rt.update(|s, _| {
            let p = s.project_mut();
            match change {
                0 => p.active.1 = Pos::new(2, 2),
                1 => p.tables[p.active.0].id = Uuid::new_v4(),
                2 => p.id = Uuid::new_v4(),
                _ => p.selected.push(0),
            }
        });
        w.pick("add-table");
        assert_eq!(w.rt.state.project().tables.len(), 2);
        assert!(w.rt.state.notice.unwrap().contains("selection changed"));
    }
    let mut w = Window::headings();
    w.rt.click("insert");
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.order.push(p.tables.len());
        p.tables.push(Table::new("Other", Sheet::default()));
        p.recalculate();
    });
    w.pick("add-table");
    assert_eq!(w.rt.state.project().tables.len(), 4);
    assert!(w.rt.state.notice.is_none());
}

#[test]
fn toolbar_menus_leave_unfinished_names_and_restore_the_name_field() {
    for project in [false, true] {
        for key in ["insert", "arrange", "quick"] {
            let mut w = Window::headings();
            if project {
                w.choose("rename-canvas");
            } else {
                w.rt.click("table-0-rename");
            }
            w.keys("Half");
            w.rt.click(key);
            w.rt.frame(FRAME);
            assert!(w.rt.state.renaming.is_some());
            w.dismiss_popup();
            w.keys(" Name\n");
            let p = w.rt.state.project();
            let name = if project { &p.name } else { &p.tables[0].name };
            assert_eq!(name, "Half Name");
            assert_eq!(p.tables[0].sheet.input(B2), "$4800");
        }
    }
}

#[test]
fn scientific_and_fraction_filter_changes_invalidate_decimal_eligibility() {
    let mut s = Canvas::new();
    let tx = &mut Tx::default();
    let p = s.project_mut();
    let sheet = &mut p.tables[0].sheet;
    sheet.enter(Pos::new(0, 3), "Online");
    sheet.restyle(Rect::new(B2, Pos::new(1, 3)), |st| {
        st.format = Format::Custom(crate::engine::pattern::Pattern::new("# ?/?"))
    });
    sheet.restyle(Rect::cell(Pos::new(1, 2)), |st| {
        st.format = Format::Custom(crate::engine::pattern::Pattern::new("0.00E+00"))
    });
    p.recalculate();
    p.keep_rows(0, 0, Some(filters::Keep::only("Online".into())));
    p.active = (0, B2);
    p.far = Some(Pos::new(1, 3));
    assert!(!s.available("more-decimals"));
    s.command("filter-clear", tx);
    assert!(s.available("more-decimals"));
    s.format("more-decimals", tx);
    assert_eq!(s.project().results.display(0, Pos::new(1, 2)), "3.200E+03");
}

#[test]
fn toolbar_keyboard_regions_navigation_and_escape_keep_the_cells_selected() {
    let mut w = Window::headings();
    w.rt.set_full_keyboard_access(false);
    w.drag(w.at("table-0-B2"), w.at("table-0-C3"));
    let before = (w.rt.state.project().active, w.rt.state.project().far);
    w.toolbar();
    w.press(Key::Tab);
    w.press(Key::Right);
    w.rt.update(|_, tx| assert_eq!(tx.focused(), Some("italic")));
    w.press(Key::Escape);
    let p = w.rt.state.project();
    assert_eq!((p.active, p.far), before);
}

#[test]
fn toolbar_arrows_reach_menus_without_full_keyboard_access_and_keep_shortcuts() {
    let mut w = Window::headings();
    w.rt.click("table-0-B2");
    w.rt.set_full_keyboard_access(false);
    w.rt.update(|_, tx| tx.focus("add-table", true));
    for key in [
        "insert",
        "arrange",
        "share",
        "quick",
        "assistant-toggle",
        "inspector-toggle",
    ] {
        // Only Macs have the assistant.
        if key == "assistant-toggle" && !cfg!(target_os = "macos") {
            continue;
        }
        w.press(Key::Right);
        w.rt.update(|_, tx| assert_eq!(tx.focused(), Some(key)));
    }
    let rows = w.rt.state.project().tables[0].rows;
    let mut ev = KeyEvent::from(Key::Up);
    ev.mods.alt = true;
    w.rt.key(ev);
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().tables[0].rows, rows + 1);
}

#[test]
fn toolbar_escape_returns_to_an_unfinished_cell_after_space_opens_a_menu() {
    let mut w = Window::headings();
    w.rt.click("table-0-B2");
    w.keys("12");
    w.toolbar();
    w.rt.update(|_, tx| assert_eq!(tx.focused(), Some("format")));
    for _ in 0..7 {
        w.press(Key::Right);
    }
    w.rt.update(|_, tx| assert_eq!(tx.focused(), Some("insert")));
    w.keys(" ");
    w.popup();
    w.press(Key::Escape);
    w.rt.update(|_, tx| assert_eq!(tx.focused(), Some("cell-input")));
    w.keys("3\n");
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "123");
    for key in ["insert", "arrange", "quick"] {
        let mut w = Window::headings();
        w.rt.click("table-0-B2");
        w.keys("12");
        w.rt.update(|_, tx| tx.focus(key, true));
        w.press(Key::Enter);
        w.popup();
        assert_eq!(&*w.rt.state.input.text, "12");
    }
}

#[test]
fn separator_only_submenus_are_disabled_and_the_format_inspector_is_named() {
    let mut w = Window::selecting("chart");
    let items = w.rt.state.menu_items();
    let sizes = items
        .iter()
        .find(|item| item.title() == "Text Size")
        .unwrap();
    assert!(!sizes.is_enabled());
    w.rt.click("table-0-title");
    let all = w.rt.elements();
    let toggle = all
        .iter()
        .find(|e| e.key.as_deref() == Some("inspector-toggle"))
        .unwrap();
    assert_eq!(toggle.accessible_name.as_deref(), Some("Format Inspector"));
}

#[test]
fn toolbar_escape_restores_text_box_cut_and_paste() {
    let mut w = Window::headings();
    w.tool("add-text");
    w.keys("Keep\x1b");
    w.press(Key::Enter);
    w.toolbar();
    w.press(Key::Escape);
    w.shortcut('x');
    assert!(w.rt.state.wording.as_ref().unwrap().text.text.is_empty());
    w.shortcut('v');
    assert_eq!(&*w.rt.state.wording.as_ref().unwrap().text.text, "Keep");
}

#[test]
fn toolbar_number_format_opens_on_return_during_an_edit() {
    let mut w = Window::headings();
    w.rt.click("table-0-B2");
    w.keys("12");
    w.toolbar();
    w.press(Key::Enter);
    assert!(w.popup().find("number").is_some());
    w.press(Key::Escape);
    w.keys("3\n");
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "123");
    for id in ["text", "note"] {
        let mut w = Window::headings();
        w.rt.click("table-0-B2");
        w.choose("delete");
        w.rt.update(|s, _| {
            s.project_mut()
                .keep_rows(0, 1, Some(filters::Keep::only("".into())))
        });
        w.keys("00123");
        if id == "text" {
            w.rt.click("format");
            w.pick(id);
        } else {
            w.tool(id);
        }
        let p = w.rt.state.project();
        assert_ne!(p.tables[0].sheet.style(Pos::new(1, 0)).format, Format::Text);
        assert!(w.rt.state.noting.is_none());
        assert!(w.rt.state.notice.unwrap().contains("selection changed"));
    }
}

fn filtered_draft() -> Window {
    let mut w = Window::headings();
    w.rt.click("table-0-col-1");
    w.choose("currency");
    w.rt.click("table-0-B2");
    w.choose("delete");
    w.rt.update(|s, _| {
        s.project_mut()
            .keep_rows(0, 1, Some(filters::Keep::only("".into())));
    });
    w.rt.frame(FRAME);
    w.keys("123");
    assert!(w.rt.state.editing.is_some());
    w.rt.take_announcements();
    w
}

#[test]
fn fx4_menu_commands_do_not_follow_a_hidden_edited_row() {
    for (id, shortcut) in [
        ("note", false),
        ("bold", false),
        ("row-above", false),
        ("add-chart", false),
        ("add-chart", true),
    ] {
        let mut w = filtered_draft();
        let before = w.rt.state.project().tables[0].sheet.style(Pos::new(1, 0));
        if shortcut {
            let mut key: KeyEvent = Key::Command('k').into();
            if id == "add-chart" {
                key.mods = rune::Mods::SHIFT;
            }
            w.rt.key(key);
            w.rt.frame(FRAME);
        } else {
            w.choose(id);
        }
        let p = w.rt.state.project();
        assert_eq!(p.tables[0].sheet.input(B2), "123", "{id}");
        assert_eq!(p.tables[0].rows, 6, "{id}");
        assert!(p.charts.is_empty(), "{id}");
        assert_eq!(p.tables[0].sheet.style(Pos::new(1, 0)), before, "{id}");
        assert!(w.rt.state.editing.is_none(), "{id}");
        assert!(w.rt.state.noting.is_none(), "{id}");
        assert!(w.rt.state.quick.is_none(), "{id}");
        assert_eq!(
            w.rt.state.notice,
            Some("The selection changed. Choose the command again."),
            "{id}"
        );
        assert!(w.rt.take_announcements().iter().any(|(text, region)| {
            text == "The selection changed. Choose the command again."
                && *region == rune::LiveRegion::Assertive
        }));
        w.shortcut('z');
        assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "", "{id}");
    }
}

#[test]
fn fx4_direct_format_and_note_share_the_commit_guard() {
    for id in ["bold", "note"] {
        let mut w = filtered_draft();
        let before = w.rt.state.project().tables[0].sheet.style(Pos::new(1, 0));
        w.rt.update(|s, tx| match id {
            "bold" => s.format(id, tx),
            _ => s.command(id, tx),
        });
        w.rt.frame(FRAME);
        assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "123");
        assert_eq!(
            w.rt.state.project().tables[0].sheet.style(Pos::new(1, 0)),
            before
        );
        assert!(w.rt.state.noting.is_none());
        assert_eq!(
            w.rt.state.notice,
            Some("The selection changed. Choose the command again.")
        );
    }
    let mut w = filtered_draft();
    let mut key: KeyEvent = Key::Command('m').into();
    key.mods = rune::Mods::ALT;
    w.rt.key(key);
    w.rt.frame(FRAME);
    assert!(w.rt.state.noting.is_none());
    assert!(w.rt.state.notice.unwrap().contains("selection changed"));
    let mut w = filtered_draft();
    w.choose("inspector");
    w.rt.click("format-style");
    w.rt.frame(FRAME);
    assert!(w.rt.popup_menu().is_none() && w.rt.state.menu.is_none());
    assert!(w.rt.state.notice.unwrap().contains("selection changed"));
}

#[test]
fn fx4_commands_keep_editing_and_formatting_as_separate_undo_steps() {
    let mut w = Window::headings();
    w.rt.click("table-0-B2");
    w.keys("123");
    w.choose("bold");
    let p = w.rt.state.project();
    assert_eq!(p.tables[0].sheet.input(B2), "123");
    assert!(p.tables[0].sheet.style(B2).bold);
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "123");
    assert!(!w.rt.state.project().tables[0].sheet.style(B2).bold);
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
}

#[test]
fn fx4_looking_around_and_styling_text_keep_the_draft() {
    let mut w = Window::headings();
    w.rt.click("table-0-B2");
    w.keys("123");
    w.choose("sidebar");
    w.choose("zoom-out");
    assert!(w.rt.state.editing.is_some());
    assert_eq!(w.rt.state.input.text, "123");
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
    let mut w = Window::headings();
    w.choose("add-text");
    w.keys("Draft");
    let before = w.rt.state.project().charts[0].style.bold;
    w.choose("bold");
    assert_eq!(w.rt.state.wording.as_ref().unwrap().text.text, "Draft");
    assert_ne!(w.rt.state.project().charts[0].style.bold, before);
}

#[test]
fn fx4_open_menus_keep_object_ids_not_reused_indices() {
    let mut w = Window::headings();
    w.choose("add-chart");
    w.rt.click("arrange");
    w.rt.frame(FRAME);
    w.rt.update(|s, _| {
        s.project_mut().charts[0].id = Uuid::new_v4();
    });
    let before = w.rt.state.project().charts[0].position.get();
    w.pick("gather");
    assert_eq!(w.rt.state.project().charts[0].position.get(), before);
    assert_eq!(
        w.rt.state.notice,
        Some("The selection changed. Choose the command again.")
    );
}

#[test]
fn shortcuts_come_from_menus_search_and_navigate_with_voiceover_and_escape() {
    let mut w = Window::open();
    w.rt.set_system_screen_reader(true);
    w.rt.click("table-0-B2");
    w.keys("12");
    let selection = w.rt.state.input.range();
    w.choose("shortcuts");
    assert!(w.rt.find("keyboard-shortcuts").is_some());
    assert!(!w.rt.state.available("add-table"));
    w.keys("sum");
    let all = w.rt.elements();
    let sum = all
        .iter()
        .find(|e| e.key.as_deref() == Some("shortcut-total-sum"))
        .unwrap();
    assert_eq!(sum.accessible_name.as_deref(), Some("Total: Sum, ⇧⌘T"));
    assert!(w.rt.find("shortcut-bold").is_none());
    w.keys("\x1b");
    assert!(w.rt.state.shortcuts.is_none());
    assert_eq!(w.rt.state.input.range(), selection);
    assert!(w.rt.state.editing.is_some());
    w.keys("3\n");
    let p = w.rt.state.project();
    assert_eq!(p.tables[0].sheet.input(B2), "123");
    w.choose("shortcuts");
    w.keys("zoom");
    w.press(Key::Down);
    let tree = w.rt.accessibility_tree();
    let search = tree
        .nodes
        .iter()
        .find(|(_, n)| n.author_id() == Some("shortcuts-search"))
        .unwrap();
    let selected = search.1.active_descendant().unwrap();
    assert!(
        tree.nodes
            .iter()
            .find(|(id, _)| *id == selected)
            .unwrap()
            .1
            .label()
            .unwrap()
            .contains("Zoom Out")
    );
    w.press(Key::Escape);
    w.choose("shortcuts");
    w.keys("not a shortcut");
    assert!(w.rt.find("shortcuts-empty").is_some());
    w.rt.click("close-shortcuts");
    assert!(w.rt.state.shortcuts.is_none());
}

#[test]
fn shortcuts_panel_fits_three_widths_and_both_themes_without_hiding_tools() {
    for dark in [false, true] {
        for (width, height) in [(740.0, 440.0), (1000.0, 640.0), (1330.0, 740.0)] {
            let rt = build().headless_runtime((width, height), Env::new(dark, 2.0));
            let mut w = Window { rt };
            w.rt.frame(FRAME);
            w.rt.click("inspector-toggle");
            w.choose("shortcuts");
            let (rect, _) = w.rt.presented("keyboard-shortcuts").unwrap();
            assert!(rect[0] >= 0.0 && rect[0] + rect[2] <= width);
            assert!(rect[1] >= view::BAR && rect[1] + rect[3] <= height);
            w.keys("sum");
            let y = w.at("shortcuts-search").1;
            assert!(w.at("shortcut-total-sum").1 - y < 80.0);
            w.press(Key::Escape);
            assert!(w.rt.find("insert").is_some() && w.rt.find("arrange").is_some());
        }
    }
}

#[test]
fn shortcuts_key_queries_match_modifiers_and_whole_key_names() {
    for (query, found, absent) in [
        ("command shift t", "total-sum", "redo"),
        ("option up", "row-above", "row-below"),
        ("control f5", "extra-1", "extra-0"),
        ("command -", "zoom-out", "zoom-in"),
    ] {
        let mut w = Window::open();
        w.choose("shortcuts");
        w.keys(query);
        assert!(w.rt.find(&format!("shortcut-{found}")).is_some());
        assert!(w.rt.find(&format!("shortcut-{absent}")).is_none());
    }
}

#[test]
fn shortcuts_keep_name_drafts_and_block_stale_menu_commands() {
    for id in ["rename-canvas", "table-0-rename"] {
        let mut w = Window::open();
        w.rt.click(id);
        w.keys("Sales");
        let add = w.item("add-table");
        w.choose("shortcuts");
        assert!(w.rt.state.renaming.is_some() && !w.enabled("add-table"));
        w.rt.update(|s, tx| _ = add.invoke(s, tx));
        assert_eq!(w.rt.state.project().tables.len(), 2);
        w.press(Key::Escape);
        w.keys("2026\n");
        let p = w.rt.state.project();
        let names = [&p.name, &p.tables[0].name];
        assert_eq!(names[usize::from(id != "rename-canvas")], "Sales2026");
    }
}

#[test]
fn shortcuts_return_the_toolbar_focus_ring_as_it_was() {
    for ring in [false, true] {
        let mut w = Window::open();
        w.rt.update(|_, tx| tx.focus("insert", ring));
        w.rt.frame(FRAME);
        w.choose("shortcuts");
        w.press(Key::Escape);
        w.rt.update(|_, tx| assert_eq!((tx.focused(), tx.focus_visible()), (Some("insert"), ring)));
    }
}

#[test]
fn shortcuts_keep_caption_drafts_so_backspace_cannot_delete_the_table() {
    let mut w = Window::open();
    w.rt.click("table-0-title");
    w.choose("show-caption");
    w.choose("edit-caption");
    w.keys("Sales");
    w.choose("shortcuts");
    assert!(w.rt.state.captioning.is_some());
    w.press(Key::Escape);
    w.press(Key::Backspace);
    w.press(Key::Enter);
    assert_eq!(w.rt.state.project().tables.len(), 2);
    assert_eq!(w.rt.state.project().tables[0].caption, "Sale");
}
