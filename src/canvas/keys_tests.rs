use super::*;
use crate::engine::{Cell, Value};

#[test]
fn fx8_retyping_identical_text_converts_fractions_and_dates() {
    for (source, typed, expected) in [
        ("1 3/4", "1 3/4", Value::Num(1.75)),
        ("'1 3/4", "1 3/4", Value::Num(1.75)),
        ("'2026-03-01", "2026-03-01", Value::Num(46082.0)),
    ] {
        let file = persistence_tests::Workspace::new();
        let mut w = file.open();
        w.rt.update(|s, _| {
            let p = s.project_mut();
            p.tables[0].sheet.put(
                B2,
                Cell {
                    input: source.into(),
                    ..Default::default()
                },
            );
            p.tables[0].sheet.enter(Pos::new(2, 1), "=ISNUMBER(B2)");
            p.recalculate();
        });
        w.rt.click("table-0-B2");
        assert_eq!(w.rt.state.raw(), source);
        assert_eq!(
            w.rt.state.project().results.value(0, B2),
            Value::text(typed)
        );
        w.keys(&format!("{typed}\n"));
        assert_eq!(w.rt.state.project().results.value(0, B2), expected);
        assert_eq!(
            w.rt.state.project().results.value(0, Pos::new(2, 1)),
            Value::Bool(true)
        );
        w.shortcut('z');
        assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), source);
        assert_eq!(
            w.rt.state.project().results.value(0, B2),
            Value::text(typed)
        );
        w.run("redo");
        assert_eq!(w.rt.state.project().results.value(0, B2), expected);
        w.wait_save();
        drop(w);
        let w = file.open();
        assert_eq!(w.rt.state.project().results.value(0, B2), expected);
    }
}

#[test]
fn fx8_replacement_survives_a_click_into_the_editor() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].sheet.put(
            B2,
            Cell {
                input: "1 3/4".into(),
                ..Default::default()
            },
        );
        p.recalculate();
    });
    w.rt.click("table-0-B2");
    w.keys("1 3/4");
    w.rt.click("cell-input");
    assert!(!w.rt.state.fresh);
    w.press(Key::Enter);
    assert_eq!(w.rt.state.project().results.value(0, B2), Value::Num(1.75));
}

#[test]
fn fx8_unchanged_edits_and_canceled_replacements_keep_text_and_undo() {
    for source in ["1 3/4", "'2026-03-01"] {
        let mut w = Window::open();
        w.rt.update(|s, _| {
            let p = s.project_mut();
            p.tables[0].sheet.put(
                B2,
                Cell {
                    input: source.into(),
                    ..Default::default()
                },
            );
            p.recalculate();
        });
        let other = w.rt.state.project().tables[0]
            .sheet
            .input(Pos::new(2, 1))
            .to_owned();
        w.rt.click("table-0-C2");
        w.keys("9\n");
        let before = w.rt.state.project().tables[0].sheet.cell(B2).cloned();
        w.rt.click("table-0-B2");
        w.press(Key::Enter);
        assert!(w.rt.state.editing.is_some());
        w.press(Key::Enter);
        w.rt.click("table-0-B2");
        let typed = w.rt.state.raw().into_owned();
        w.keys(&format!("{typed}\x1b"));
        assert_eq!(
            w.rt.state.project().tables[0].sheet.cell(B2).cloned(),
            before
        );
        w.shortcut('z');
        assert_eq!(
            w.rt.state.project().tables[0].sheet.input(Pos::new(2, 1)),
            other
        );
        assert_eq!(
            w.rt.state.project().tables[0].sheet.cell(B2).cloned(),
            before
        );
    }
}

#[test]
fn fx8_retyping_plain_text_or_the_same_number_adds_no_undo_step() {
    for (format, text, expected) in [
        (Format::Text, "1 3/4", Value::text("1 3/4")),
        (Format::Text, "2026-03-01", Value::text("2026-03-01")),
        (Format::Auto, "2", Value::Num(2.0)),
    ] {
        let mut w = Window::open();
        w.rt.click("table-0-B2");
        w.run(if format == Format::Text {
            "text"
        } else {
            "auto"
        });
        w.keys(&format!("{text}\n"));
        let other = w.rt.state.project().tables[0]
            .sheet
            .input(Pos::new(2, 1))
            .to_owned();
        w.rt.click("table-0-C2");
        w.keys("9\n");
        w.rt.click("table-0-B2");
        let before = w.rt.state.project().tables[0].sheet.cell(B2).cloned();
        w.keys(&format!("{text}\n"));
        assert_eq!(w.rt.state.project().results.value(0, B2), expected);
        assert_eq!(
            w.rt.state.project().tables[0].sheet.cell(B2).cloned(),
            before
        );
        w.shortcut('z');
        assert_eq!(
            w.rt.state.project().tables[0].sheet.input(Pos::new(2, 1)),
            other
        );
    }
}

#[test]
fn cell_borders_are_keyboard_and_voiceover_reachable_and_refuse_stale_pickers() {
    let mut w = Window::open();
    w.rt.set_full_keyboard_access(false);
    w.rt.click("table-0-B2");
    w.rt.click("inspector-toggle");
    let tree = w.rt.accessibility_tree();
    assert!(
        tree.nodes
            .iter()
            .any(|(_, n)| n.label() == Some("Cell Borders: Thin, Gray"))
    );
    w.shortcut('k');
    w.keys("Borders Dashed");
    w.press(Key::Enter);
    assert_eq!(w.rt.state.border.line, crate::engine::borders::Line::Dashed);
    w.press(Key::Function(6));
    for _ in 0..100 {
        if focused(&w).as_deref() == Some("cell-borders") {
            break;
        }
        w.press(Key::Tab);
    }
    assert_eq!(focused(&w).as_deref(), Some("cell-borders"));
    let active = w.rt.state.project().active;
    w.keys(" ");
    w.pick("border:line:Dashed");
    w.keys(" ");
    w.pick("border:outline");
    assert_eq!(w.rt.state.project().active, active);
    assert_eq!(
        w.rt.state.project().style().borders[0].unwrap().line,
        crate::engine::borders::Line::Dashed
    );
    w.keys(" ");
    let before = w.rt.state.project().style();
    w.rt.update(|s, _| s.project_mut().tables[0].id = uuid::Uuid::new_v4());
    w.pick("border:none");
    assert_eq!(w.rt.state.project().style(), before);
    assert_eq!(
        w.rt.state.notice,
        Some("The selection changed. Choose the borders again.")
    );
}

#[test]
fn duration_number_formats_offer_keyboard_and_voiceover_unit_choices() {
    let mut w = Window::open();
    w.rt.set_full_keyboard_access(false);
    w.rt.click("table-0-B2");
    w.keys("=TIME(1,5,0)\n");
    w.rt.click("table-0-B2");
    let active = w.rt.state.project().active;
    w.run("duration");
    let tree = w.rt.accessibility_tree();
    for label in [
        "Duration Style: Time",
        "Largest Unit: Hours",
        "Smallest Unit: Minutes",
    ] {
        assert!(tree.nodes.iter().any(|(_, n)| n.label() == Some(label)));
    }
    w.press(Key::Function(6));
    let mut visited = Vec::new();
    for _ in 0..45 {
        w.press(Key::Tab);
        let Some(key) = focused(&w) else { break };
        let choice = match key.as_str() {
            "format-style" => "duration:units",
            "duration-from" => "duration:from:1",
            "duration-to" => "duration:to:2",
            _ => continue,
        };
        visited.push(key);
        w.keys(" ");
        w.pick(choice);
        if visited.len() == 3 {
            break;
        }
    }
    assert_eq!(visited, ["format-style", "duration-from", "duration-to"]);
    assert_eq!(w.rt.state.project().active, active);
    assert_eq!(w.rt.state.project().results.display(0, B2), "65m 0s");
}

#[test]
fn polish_inspector_table_opens_with_style_and_all_controls_have_keyboard_access() {
    let mut w = Window::open();
    w.rt.set_full_keyboard_access(false);
    w.rt.set_system_screen_reader(true);
    w.rt.click("table-0-B2");
    w.rt.click("table-0-title");
    w.press(Key::Function(6));
    assert!(w.rt.find("table-design-Blue").is_some());
    assert!(w.rt.find("align-left").is_none());
    let mut visited = Vec::new();
    for _ in 0..60 {
        w.press(Key::Tab);
        let Some(key) = focused(&w) else { break };
        visited.push(key.clone());
        if key == "delete-tables" {
            break;
        }
    }
    for key in [
        "inspector-object-tab",
        "inspector-arrange-tab",
        "table-show-title",
        "table-header",
        "table-footer",
        "column-width",
        "row-height",
        "delete-tables",
    ] {
        assert!(visited.iter().any(|v| v == key), "{key}: {visited:?}");
    }
    w.press(Key::Escape);
    assert_eq!(focused(&w), None);
    assert_eq!(w.rt.state.project().active, (0, B2));
    w.press(Key::Function(6));
    w.press(Key::Tab);
    w.press(Key::Tab);
    assert_eq!(focused(&w).as_deref(), Some("inspector-arrange-tab"));
    let _ = w.rt.take_announcements();
    w.press(Key::Enter);
    assert!(w.rt.find("object-arrange").is_some());
    assert!(w.rt.find("align-left").is_none());
    assert!(
        w.rt.take_announcements()
            .iter()
            .any(|a| a.0 == "Arrange tab selected.")
    );
    assert_eq!(w.rt.state.project().active, (0, B2));
}

#[test]
fn polish_inspector_remembers_pages_separately_for_tables_charts_and_text() {
    let mut w = Window::open();
    w.rt.click("table-0-title");
    w.rt.click("inspector-toggle");
    w.rt.click("inspector-arrange-tab");
    w.rt.click("table-1-title");
    assert!(w.rt.find("object-arrange").is_some());
    w.tool("add-chart");
    assert!(w.rt.find("chart-inspector-edit").is_some());
    assert!(w.rt.find("object-arrange").is_none());
    w.rt.click("inspector-arrange-tab");
    w.rt.click("table-0-title");
    assert!(w.rt.find("object-arrange").is_some());
    w.run("add-text");
    w.keys("A note beside the budget.");
    assert!(w.rt.find("text-inspector").is_some());
    assert!(w.rt.find("object-arrange").is_none());
    w.rt.click("inspector-arrange-tab");
    assert!(w.rt.state.wording.is_none());
    assert_eq!(
        w.rt.state.project().charts.last().unwrap().title.as_deref(),
        Some("A note beside the budget.")
    );
    w.rt.click("inspector-object-tab");
    assert!(w.rt.find("object-arrange").is_none());
    w.rt.click("chart-0");
    assert!(w.rt.find("object-arrange").is_some());
    w.rt.click("table-0-title");
    w.rt.click("inspector-object-tab");
    assert!(w.rt.find("table-design-Blue").is_some());
}

#[test]
fn polish_inspector_arrange_reuses_order_lock_and_alignment_with_undo() {
    let mut w = Window::open();
    w.rt.click("table-0-title");
    w.rt.click("inspector-toggle");
    w.rt.click("inspector-arrange-tab");
    let order = w.rt.state.project().layer_order();
    w.rt.click("bring-front");
    let p = w.rt.state.project();
    assert_eq!(
        p.layer_order().last(),
        Some(&layers::Layer::Table(p.tables[0].id))
    );
    w.shortcut('z');
    assert_eq!(w.rt.state.project().layer_order(), order);
    w.rt.click("lock");
    assert!(w.rt.state.project().tables[0].locked);
    w.rt.click("unlock-object");
    assert!(!w.rt.state.project().tables[0].locked);
    w.shortcut('a');
    let before: Vec<_> =
        w.rt.state
            .project()
            .tables
            .iter()
            .map(|t| t.position.get())
            .collect();
    assert!(w.rt.find("align-left").is_some());
    w.rt.click("align-left");
    let p = w.rt.state.project();
    assert_eq!(p.tables[0].position.get()[0], p.tables[1].position.get()[0]);
    w.shortcut('z');
    let after: Vec<_> =
        w.rt.state
            .project()
            .tables
            .iter()
            .map(|t| t.position.get())
            .collect();
    assert_eq!(after, before);
}

#[test]
fn polish_inspector_page_switch_keeps_dimension_edits_and_saved_style() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-title");
    w.rt.click("inspector-toggle");
    w.rt.click(&format!("table-tint-{}", Tint::Red.name()));
    w.rt.click("column-width");
    w.shortcut('a');
    w.keys("150");
    w.rt.click("inspector-arrange-tab");
    assert!(w.rt.state.sizing.is_none());
    assert_eq!(w.rt.state.project().tables[0].sheet.width(0), 150.0);
    w.shortcut('z');
    assert_ne!(w.rt.state.project().tables[0].sheet.width(0), 150.0);
    w.act("redo");
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
    drop(w);
    let w = file.open();
    assert_eq!(w.rt.state.project().tables[0].tint, Tint::Red);
    assert_eq!(w.rt.state.project().tables[0].sheet.width(0), 150.0);
    assert!(w.rt.find("object-arrange").is_none());
}

#[test]
fn polish_inspector_accessibility_tab_does_not_change_a_drag() {
    let mut w = Window::open();
    w.rt.set_system_screen_reader(true);
    w.rt.click("table-0-title");
    w.rt.click("inspector-toggle");
    let (x, y) = w.at("table-0-resize");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x + 40.0, y + 40.0);
    w.rt.frame(FRAME);
    assert!(w.rt.state.resizing.is_some());
    assert!(w.rt.accessibility_action("inspector-arrange-tab", rune::a11y::Action::Click, None));
    w.rt.frame(FRAME);
    assert!(w.rt.find("object-arrange").is_none());
    w.press(Key::Escape);
    w.rt.pointer_up(x, y);
    w.rt.frame(FRAME);
    assert!(w.rt.state.resizing.is_none());
    assert!(w.rt.find("table-design-Blue").is_some());
}

#[test]
fn numeral_system_formats_support_tab_and_space_with_keyboard_navigation_off() {
    let mut w = Window::open();
    w.rt.set_full_keyboard_access(false);
    w.rt.click("table-0-B2");
    let active = w.rt.state.project().active;
    w.run("numerals");
    w.press(Key::Function(6));
    let mut visited = Vec::new();
    for _ in 0..45 {
        w.press(Key::Tab);
        let Some(key) = focused(&w) else { break };
        let choice = match key.as_str() {
            "numeral-base" => "radix:base:16",
            "numeral-places" => "radix:places:4",
            "numeral-negative" => "radix:negative:twos",
            _ => continue,
        };
        visited.push(key);
        w.keys(" ");
        w.pick(choice);
        if visited.len() == 3 {
            break;
        }
    }
    assert_eq!(
        visited,
        ["numeral-base", "numeral-places", "numeral-negative"]
    );
    assert_eq!(w.rt.state.project().active, active);
    assert_eq!(w.rt.state.project().results.display(0, B2), "12C0");
}

impl Window {
    fn arrow(&mut self, key: Key, cmd: bool, shift: bool) {
        let mut ev: rune::KeyEvent = key.into();
        (ev.mods.cmd, ev.mods.shift) = (cmd, shift);
        self.rt.key(ev);
        self.rt.frame(FRAME);
    }

    fn active(&self) -> String {
        self.rt.state.project().range().to_string()
    }

    fn blank(cols: u32, rows: u32) -> Self {
        let mut w = Self::open();
        w.rt.click("new-canvas");
        w.keys("Entry\n");
        let t = &mut w.rt.state.project_mut().tables[0];
        (t.cols, t.rows) = (cols, rows);
        w.rt.state.project_mut().recalculate();
        w.rt.invalidate();
        w.rt.frame(FRAME);
        w
    }
}

#[test]
fn the_keyboard_never_moves_the_active_cell_out_of_sight() {
    for frozen in [false, true] {
        let mut w = Window::blank(30, 60);
        let t = &mut w.rt.state.project_mut().tables[0];
        (t.freeze_row, t.freeze_col) = (frozen, frozen);
        w.rt.click("table-0-B2");
        let [vw, vh] = w.rt.state.viewport;
        let left = sidebar::WIDTH;
        let top = view::BAR + 38.0;
        let visible = |w: &mut Window, key: Key, times: usize, shift: bool| {
            for _ in 0..times {
                w.arrow(key.clone(), false, shift);
                let p = w.rt.state.project();
                let at = p.far.unwrap_or(p.active.1);
                let (x, y) = w.at(&format!("table-0-{at}"));
                assert!((left..left + vw).contains(&x), "{at} at {x}");
                // A frozen first column must not cover what the keyboard moved to.
                if frozen && at.col > 0 {
                    assert!(x - 52.0 >= left + view::GUTTER + 103.0, "{at} at {x}");
                }
                assert!((top..top + vh).contains(&y), "{at} at {y}");
            }
        };
        visible(&mut w, Key::Down, 40, false);
        visible(&mut w, Key::Right, 25, false);
        visible(&mut w, Key::Up, 30, true);
        visible(&mut w, Key::Left, 24, true);
    }
    // A cell already in view leaves the canvas where it is.
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    let pan = w.rt.state.project().pan.get();
    w.arrow(Key::Down, false, false);
    assert_eq!(w.rt.state.project().pan.get(), pan);
}

#[test]
fn a_list_typed_from_the_last_row_keeps_every_entry() {
    let mut w = Window::blank(2, 2);
    w.rt.click("table-0-A2");
    w.keys("one\ntwo\nthree\n");
    let t = &w.rt.state.project().tables[0];
    assert_eq!(t.rows, 5);
    let input = |r| t.sheet.input(Pos::new(0, r));
    assert_eq!([input(1), input(2), input(3)], ["one", "two", "three"]);
    // An empty last row is room enough.
    w.keys("\n\n\n\n");
    assert_eq!(w.rt.state.project().tables[0].rows, 5);
    // The row an entry added goes with it.
    w.shortcut('z');
    let t = &w.rt.state.project().tables[0];
    assert_eq!((t.rows, t.sheet.input(Pos::new(0, 3))), (4, ""));

    // Totals close a table, until something else is typed over them.
    let mut w = Window::blank(1, 3);
    w.rt.click("table-0-A3");
    w.keys("=SUM(A1:A2)\n");
    assert_eq!(w.rt.state.project().tables[0].rows, 3);
    w.keys("42\n");
    w.keys("43\n");
    let t = &w.rt.state.project().tables[0];
    let input = |r| t.sheet.input(Pos::new(0, r));
    assert_eq!([input(2), input(3)], ["42", "43"]);
}

#[test]
fn tab_fills_rows_and_return_goes_back_to_where_they_began() {
    let mut w = Window::blank(3, 2);
    w.rt.click("table-0-B1");
    w.keys("b");
    w.press(Key::Tab);
    w.keys("c\n");
    assert_eq!(w.active(), "B2");
    w.press(Key::Tab);
    w.press(Key::Tab);
    assert_eq!(w.active(), "C2", "nothing was typed, so no row is added");
    w.keys("x");
    w.press(Key::Tab);
    assert_eq!(w.active(), "A3");
    assert_eq!(w.rt.state.project().tables[0].rows, 3);
    w.arrow(Key::Tab, false, true);
    assert_eq!(w.active(), "C2");
    // Moving any other way starts afresh, even back to the same cell.
    w.arrow(Key::Up, false, false);
    w.keys("d\n");
    assert_eq!(w.active(), "C2");
    w.rt.click("table-0-A1");
    w.press(Key::Tab);
    w.arrow(Key::Down, false, false);
    w.arrow(Key::Up, false, false);
    w.keys("e\n");
    assert_eq!(w.active(), "B2");
    // Nor does a run carry over to the same place on another canvas.
    w.rt.click("table-0-C1");
    w.rt.click("project-0");
    w.rt.click("table-0-B1");
    w.press(Key::Tab);
    w.rt.click("project-1");
    w.keys("f\n");
    assert_eq!(w.active(), "C2");
}

#[test]
fn command_arrows_jump_over_data_and_gaps_and_command_a_widens() {
    let mut w = Window::blank(3, 12);
    for (row, text) in [(1, "1"), (2, "2"), (3, "3"), (8, "9")] {
        w.rt.state.project_mut().tables[0]
            .sheet
            .enter(Pos::new(1, row), text);
    }
    w.rt.click("table-0-B2");
    let mut went = Vec::new();
    for _ in 0..3 {
        w.arrow(Key::Down, true, false);
        went.push(w.active());
    }
    assert_eq!(went, ["B4", "B9", "B12"]);
    w.arrow(Key::Up, true, true);
    assert_eq!(w.active(), "B9:B12");
    w.shortcut('a');
    assert_eq!(w.active(), "A1:C12");
    assert!(w.rt.state.project().selected.is_empty());
    w.shortcut('a');
    assert_eq!(w.rt.state.project().selected, [0]);
}

pub(super) fn focused(w: &Window) -> Option<String> {
    w.rt.elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key)
}

#[test]
fn polish_objects_tab_visits_every_object_and_escape_keeps_the_cells() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.run("add-chart");
    w.run("add-text");
    w.keys("Budget\x1b");
    w.run("fit");
    w.rt.frame(0.6);
    w.drag(w.at("table-0-B2"), w.at("table-0-C3"));
    let active = w.rt.state.project().active;
    let range = w.active();
    assert_eq!(active, (0, B2));
    assert_eq!(focused(&w), None);
    w.press(Key::Escape);
    assert_eq!(w.rt.state.project().selected, [0]);
    w.press(Key::Tab);
    assert_eq!(w.rt.state.project().selected, [1]);
    w.press(Key::Tab);
    assert_eq!(w.rt.state.project().chart, Some(0));
    w.press(Key::Tab);
    assert_eq!(w.rt.state.project().chart, Some(1));
    w.press(Key::Tab);
    assert_eq!(w.rt.state.project().selected, [0]);
    w.arrow(Key::Tab, false, true);
    assert_eq!(w.rt.state.project().chart, Some(1));
    w.press(Key::Escape);
    let p = w.rt.state.project();
    assert!(p.cells_selected());
    assert_eq!(p.active, active);
    assert_eq!(w.active(), range);
    w.press(Key::Tab);
    assert_eq!(w.active(), "C2", "Tab still moves through cells");
}

#[test]
fn polish_objects_return_edits_tables_charts_and_text() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-B2");
    w.press(Key::Escape);
    w.press(Key::Enter);
    assert_eq!(w.rt.state.editing, Some(Place::Cell));
    w.shortcut('a');
    w.keys("99\n");
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "99");
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
    w.run("add-chart");
    w.press(Key::Escape);
    w.press(Key::Escape);
    w.press(Key::Tab);
    w.press(Key::Tab);
    w.press(Key::Enter);
    assert!(w.rt.state.chart_data.is_some());
    w.press(Key::Escape);
    w.run("add-text");
    w.keys("Plan\x1b");
    w.press(Key::Enter);
    assert!(w.rt.state.wording.is_some());
    w.keys("Budget\x1b");
    assert_eq!(
        w.rt.state.project().charts[1].title.as_deref(),
        Some("Budget")
    );
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(
        file.open().rt.state.project().charts[1].title.as_deref(),
        Some("Budget")
    );
}

#[test]
fn polish_objects_inspector_tabs_work_with_keyboard_navigation_off() {
    let mut w = Window::open();
    w.rt.set_full_keyboard_access(false);
    w.rt.click("table-0-B2");
    let active = w.rt.state.project().active;
    w.press(Key::Function(6));
    assert_eq!(focused(&w).as_deref(), Some("inspector-content"));
    let mut visited = Vec::new();
    for _ in 0..55 {
        w.press(Key::Tab);
        let Some(key) = focused(&w) else { break };
        visited.push(key);
        if visited.last().is_some_and(|key| key == "strike") {
            break;
        }
    }
    for key in [
        "data-format",
        "fewer-decimals",
        "more-decimals",
        "clear-style",
        "copy-style",
        "bigger",
        "underline",
        "strike",
    ] {
        assert!(
            visited.iter().any(|v| v == key),
            "missing {key}: {visited:?}"
        );
    }
    assert_eq!(w.rt.state.project().active, active);
    w.press(Key::Function(6));
    assert_eq!(focused(&w), None);
    w.run("add-chart");
    w.press(Key::Function(6));
    for _ in 0..5 {
        w.press(Key::Tab);
    }
    assert_eq!(focused(&w).as_deref(), Some("chart-type-line"));
    w.keys(" ");
    assert_eq!(w.rt.state.project().charts[0].kind, charts::ChartKind::Line);
    assert!(
        w.rt.state.chart_data.is_none(),
        "controls must not edit chart data"
    );
    w.press(Key::Function(6));
    assert_eq!(w.rt.state.project().chart, Some(0));
}

#[test]
fn polish_objects_voiceover_follows_and_dragging_blocks_navigation() {
    let mut w = Window::open();
    w.rt.set_system_screen_reader(true);
    w.rt.click("table-0-B2");
    w.press(Key::Escape);
    let tree = w.rt.accessibility_tree();
    let node = tree.nodes.iter().find(|(id, _)| *id == tree.focus).unwrap();
    assert_eq!(node.1.label(), Some("Table Revenue, 4 × 6"));
    w.press(Key::Tab);
    let tree = w.rt.accessibility_tree();
    let node = tree.nodes.iter().find(|(id, _)| *id == tree.focus).unwrap();
    assert_eq!(node.1.label(), Some("Table Summary, 4 × 6"));
    let (x, y) = w.at("table-1-title");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x + 20.0, y + 20.0);
    w.rt.frame(FRAME);
    w.press(Key::Tab);
    w.press(Key::Function(6));
    assert_eq!(w.rt.state.project().selected, [1]);
    assert!(!w.rt.state.inspector);
    assert_eq!(focused(&w), None);
    w.rt.pointer_up(x + 20.0, y + 20.0);
    w.rt.frame(FRAME);
    w.press(Key::Tab);
    assert_eq!(w.rt.state.project().selected, [0]);
}

#[test]
fn polish_objects_review_clicking_cells_after_text_keeps_the_keyboard() {
    let mut w = Window::open();
    w.run("add-text");
    w.keys("Budget");
    w.rt.update(|s, _| s.project().pan_to([0.0; 2]));
    w.rt.frame(FRAME);
    w.rt.click("table-0-A3");
    w.keys("Rent\n");
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(0, 2)),
        "Rent"
    );
    assert_eq!(
        w.rt.state.project().charts[0].title.as_deref(),
        Some("Budget")
    );
    w.run("note");
    w.keys("Monthly");
    w.rt.click("table-0-A2");
    w.keys("5\n");
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(0, 1)),
        "5"
    );
}

#[test]
fn polish_objects_review_inspector_opens_from_quick_actions_and_search() {
    let mut w = Window::open();
    w.shortcut('k');
    w.keys("Focus Inspector\n");
    assert!(w.rt.state.inspector);
    assert_eq!(focused(&w).as_deref(), Some("inspector-content"));
    w.press(Key::Function(6));
    w.rt.click("canvas-search");
    w.press(Key::Function(6));
    assert_eq!(focused(&w).as_deref(), Some("inspector-content"));
}

#[test]
fn polish_objects_review_organize_controls_are_tab_stops() {
    let mut w = Window::open();
    w.rt.set_full_keyboard_access(false);
    w.rt.click("table-0-B2");
    w.run("sort-more");
    w.press(Key::Function(6));
    let mut visited = Vec::new();
    for _ in 0..60 {
        w.press(Key::Tab);
        let Some(key) = focused(&w) else { break };
        visited.push(key);
    }
    for key in [
        "sort-add",
        "sort-way-0",
        "sort-now",
        "filter-test",
        "filter-add",
        "filter-all",
        "rule-test",
    ] {
        assert!(
            visited.iter().any(|v| v == key),
            "missing {key}: {visited:?}"
        );
    }
}

#[test]
fn polish_objects_review_voiceover_follows_overview_tables() {
    let mut w = Window::open();
    w.rt.set_system_screen_reader(true);
    w.rt.update(|s, tx| s.zoom_at(0.2, [0.0; 2], tx));
    w.rt.frame(FRAME);
    w.press(Key::Escape);
    for name in ["Open Summary", "Open Revenue"] {
        let tree = w.rt.accessibility_tree();
        let node = tree.nodes.iter().find(|(id, _)| *id == tree.focus).unwrap();
        assert_eq!(node.1.label(), Some(name));
        w.press(Key::Tab);
    }
    assert!(w.rt.accessibility_action("table-0", rune::a11y::Action::Click, None));
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().zoom, 1.0);
    assert_eq!(w.rt.state.project().active.0, 0);
}

#[test]
fn polish_focus_note_title_keeps_object_navigation_and_saves_the_note() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.set_system_screen_reader(true);
    w.rt.click("table-0-A3");
    w.run("note");
    w.keys("Pay each month.");
    w.rt.click("table-0-title");
    assert!(w.rt.state.noting.is_none());
    assert_eq!(focused(&w), None);
    w.press(Key::Tab);
    assert_eq!(w.rt.state.project().selected, [1]);
    let tree = w.rt.accessibility_tree();
    let node = tree.nodes.iter().find(|(id, _)| *id == tree.focus).unwrap();
    assert_eq!(node.1.label(), Some("Table Summary, 4 × 6"));
    assert_eq!(
        w.rt.state.project().tables[0].sheet.note(Pos::new(0, 2)),
        Some("Pay each month.")
    );
    w.shortcut('z');
    assert_eq!(
        w.rt.state.project().tables[0].sheet.note(Pos::new(0, 2)),
        None
    );
    w.rt.update(|s, tx| s.undo(true, tx));
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(
        file.open().rt.state.project().tables[0]
            .sheet
            .note(Pos::new(0, 2)),
        Some("Pay each month.")
    );
}

fn click_after_text(command: &str, control: &str) -> Window {
    let mut w = Window::open();
    w.run("add-table");
    w.run("fit");
    w.rt.click("table-2-B2");
    w.run(command);
    let pan = w.rt.state.project().pan.get();
    w.run("add-text");
    w.keys("Budget");
    w.rt.update(|s, _| s.project().pan_to(pan));
    w.rt.frame(FRAME);
    w.rt.click(control);
    assert_eq!(focused(&w), None);
    assert!(w.rt.state.project().cells_selected());
    assert_eq!(
        w.rt.state.project().charts[0].title.as_deref(),
        Some("Budget")
    );
    w
}

#[test]
fn polish_focus_checkbox_after_text_keeps_tab_and_space_in_cells() {
    let mut w = click_after_text("checkbox", "table-2-B2-control");
    assert_eq!(w.rt.state.project().tables[2].sheet.input(B2), "TRUE");
    w.keys(" ");
    assert_eq!(w.rt.state.project().tables[2].sheet.input(B2), "FALSE");
    w.press(Key::Tab);
    assert_eq!(w.rt.state.project().active, (2, Pos::new(2, 1)));
    w.keys("7\n");
    assert_eq!(
        w.rt.state.project().tables[2].sheet.input(Pos::new(2, 1)),
        "7"
    );
    w.shortcut('z');
    assert_eq!(
        w.rt.state.project().tables[2].sheet.input(Pos::new(2, 1)),
        ""
    );
}

#[test]
fn polish_focus_rating_after_text_keeps_tab_and_the_rating() {
    let mut w = click_after_text("rating", "table-2-B2-control-3");
    assert_eq!(w.rt.state.project().tables[2].sheet.input(B2), "3");
    w.press(Key::Tab);
    assert_eq!(w.rt.state.project().active, (2, Pos::new(2, 1)));
    w.keys("7\n");
    assert_eq!(
        w.rt.state.project().tables[2].sheet.input(Pos::new(2, 1)),
        "7"
    );
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[2].sheet.input(B2), "3");
}

#[test]
fn polish_focus_voiceover_title_keeps_tab_after_a_note() {
    let mut w = Window::open();
    w.rt.set_system_screen_reader(true);
    w.rt.click("table-0-A3");
    w.run("note");
    w.keys("Pay each month.");
    assert!(w.rt.accessibility_action("table-0-title", rune::a11y::Action::Click, None));
    w.rt.frame(FRAME);
    assert!(w.rt.state.noting.is_none());
    assert_eq!(focused(&w), None);
    w.press(Key::Tab);
    assert_eq!(w.rt.state.project().selected, [1]);
    assert_eq!(
        w.rt.state.project().tables[0].sheet.note(Pos::new(0, 2)),
        Some("Pay each month.")
    );
}

#[test]
fn polish_focus_escape_ends_copy_or_cut_before_leaving_cells() {
    for key in ['c', 'x'] {
        let mut w = Window::open();
        w.rt.click("table-0-B2");
        w.shortcut(key);
        assert!(w.rt.state.clip.is_some());
        w.press(Key::Escape);
        assert!(w.rt.state.clip.is_none());
        assert!(w.rt.state.project().cells_selected());
        assert_eq!(w.rt.state.project().active, (0, B2));
        assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
        w.press(Key::Escape);
        assert_eq!(w.rt.state.project().selected, [0]);
    }
}

#[test]
fn polish_focus_escape_dismisses_a_message_before_selecting_the_table() {
    for command in ["copy-style", "align-left"] {
        let mut w = Window::open();
        w.rt.click("table-0-B2");
        w.run(command);
        assert!(w.rt.state.said.is_some() || w.rt.state.notice.is_some());
        w.press(Key::Escape);
        assert!(w.rt.state.said.is_none() && w.rt.state.notice.is_none());
        assert!(w.rt.state.project().cells_selected());
        w.press(Key::Escape);
        assert_eq!(w.rt.state.project().selected, [0]);
    }
}

#[test]
fn polish_focus_escape_returns_from_the_inspector_without_changing_cells() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.press(Key::Function(6));
    w.press(Key::Tab);
    assert!(focused(&w).is_some());
    w.press(Key::Escape);
    assert_eq!(focused(&w), None);
    assert_eq!(w.rt.state.project().active, (0, B2));
    assert!(w.rt.state.project().cells_selected());
    w.press(Key::Tab);
    assert_eq!(w.rt.state.project().active, (0, Pos::new(2, 1)));
}
