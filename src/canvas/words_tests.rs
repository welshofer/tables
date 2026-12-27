use super::*;
use charts::Chart;

fn words(w: &Window) -> &Chart {
    w.rt.state.project().charts.last().unwrap()
}

impl Window {
    pub(super) fn reveal_control(&mut self, key: &str) {
        self.rt.update(|_, tx| tx.scroll_key_to(key, 0.0));
        self.rt.frame(FRAME);
    }
}

#[test]
fn tb2_designs_change_the_table_and_keep_cell_formats_in_one_undo() {
    use table_styles::Design;
    let mut w = Window::open();
    w.rt.click("table-0-title");
    w.rt.click("inspector-toggle");
    w.rt.update(|s, _| {
        let t = &mut s.project_mut().tables[0];
        t.header_col = true;
        t.footer = true;
        t.sheet.restyle(Rect::cell(B2), |style| {
            style.fill = Some(Tint::Purple);
            style.bold = true;
            style.format = Format::Percent;
        });
    });
    w.rt.frame(FRAME);
    let before = w.rt.state.project().tables[0].clone();
    let theme = crate::theme::theme(false, false);
    for design in Design::ALL {
        w.rt.click(&format!("table-design-{design:?}"));
        w.rt.frame(FRAME);
        let outline = w.rt.presented("table-0-outline").unwrap().0;
        let bounds = w.rt.presented("table-0").unwrap().0;
        assert_eq!(outline, bounds);
        let table = &w.rt.state.project().tables[0];
        assert_eq!(table.design, design);
        assert!(table.sheet.same(&before.sheet));
        let paint = table.design.palette(&theme, table.tint);
        assert_eq!(
            paint.paint(&theme, table, B2, 1, &table.sheet.style(B2)),
            theme.fill(Tint::Purple)
        );
        assert_ne!(
            paint.paint(&theme, table, Pos::new(1, 0), 0, &Style::default()),
            paint.paint(&theme, table, Pos::new(1, 3), 3, &Style::default())
        );
        if design != Design::Basic {
            w.shortcut('z');
            assert_eq!(
                (
                    w.rt.state.project().tables[0].design,
                    w.rt.state.project().tables[0].tint
                ),
                (before.design, before.tint)
            );
            assert!(w.rt.state.project().tables[0].sheet.same(&before.sheet));
        }
    }
}

#[test]
fn tb2_designs_copy_paste_duplicate_and_reopen() {
    use table_styles::Design;
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-title");
    w.rt.click("inspector-toggle");
    w.rt.click("table-design-Teal");
    w.act("copy-style");
    w.rt.click("table-1-title");
    w.act("paste-style");
    w.shortcut('d');
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    for table in &w.rt.state.project().tables {
        assert_eq!(table.design, Design::Teal);
        assert!(table.banded && !table.gridlines);
    }
    assert_eq!(w.rt.state.project().results.display(1, B2), "$12,000.00");
}

#[test]
fn tb2_designs_use_the_keyboard_and_voiceover_but_do_not_change_during_a_drag() {
    use rune::a11y::Action;
    use table_styles::Design;
    let mut w = Window::open();
    w.rt.click("table-0-title");
    w.rt.click("inspector-toggle");
    w.rt.update(|_, tx| tx.focus("table-design-Purple", true));
    w.press(Key::Enter);
    assert_eq!(w.rt.state.project().tables[0].design, Design::Purple);
    assert!(w.rt.accessibility_action("table-design-Green", Action::Click, None));
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().tables[0].design, Design::Green);
    let (x, y) = w.at("table-0-title");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x + 40.0, y + 40.0);
    w.rt.frame(FRAME);
    assert!(w.rt.accessibility_action("table-design-Red", Action::Click, None));
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().tables[0].design, Design::Green);
    w.rt.pointer_up(x + 40.0, y + 40.0);
    w.rt.frame(FRAME);
}

#[test]
fn tb2_older_files_keep_their_existing_table_look() {
    use table_styles::Design;
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-title");
    w.rt.click("inspector-toggle");
    w.reveal_control("table-tint-Purple");
    w.rt.click("table-tint-Purple");
    w.rt.click("table-banded");
    w.rt.frame(1.0);
    drop(w);
    let mut json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap();
    json["version"] = (persistence::VERSION - 1).into();
    for table in json["projects"][0]["tables"].as_array_mut().unwrap() {
        table.as_object_mut().unwrap().remove("design");
    }
    std::fs::write(file.path(), json.to_string()).unwrap();
    let w = file.open();
    let table = &w.rt.state.project().tables[0];
    assert_eq!(
        (table.design, table.tint, table.banded),
        (Design::Basic, Tint::Purple, true)
    );
    assert_eq!(w.rt.state.project().results.display(1, B2), "$12,000.00");
}

fn edit_caption_with_voiceover(w: &mut Window) {
    use rune::a11y::{Action, ActionData};
    let tree = w.rt.accessibility_tree();
    let node = &tree
        .nodes
        .iter()
        .find(|(_, n)| n.author_id() == Some("table-0-caption"))
        .unwrap()
        .1;
    let action = node
        .custom_actions()
        .iter()
        .find(|a| a.description == "Edit Caption")
        .unwrap()
        .id;
    assert!(w.rt.accessibility_action(
        "table-0-caption",
        Action::CustomAction,
        Some(ActionData::CustomAction(action))
    ));
    w.rt.frame(FRAME);
}

#[test]
fn tb1_caption_exits_chart_data_and_reopens() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-B2");
    w.act("show-caption");
    w.act("add-chart");
    w.rt.click("inspector-toggle");
    w.rt.click("chart-edit");
    w.rt.frame(FRAME);
    assert!(w.rt.state.chart_data.is_some());
    edit_caption_with_voiceover(&mut w);
    assert!(w.rt.state.chart_data.is_none());
    assert_eq!(w.rt.state.save_status().0, "Editing");
    w.keys("Chart source\n");
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    assert_eq!(
        file.open().rt.state.project().tables[0].caption,
        "Chart source"
    );
}

#[test]
fn tb1_edit_caption_reveals_a_distant_caption() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.rt.update(|s, _| s.project_mut().tables[0].rows = 100);
    w.act("show-caption");
    w.act("fit");
    w.act("edit-caption");
    let field = w.rt.presented("table-caption").unwrap().0;
    let stage = w.rt.presented("canvas").unwrap().0;
    assert!(field[1] >= stage[1] && field[1] + field[3] <= stage[1] + stage[3]);
    w.keys("Visible\n");
    assert_eq!(w.rt.state.project().tables[0].caption, "Visible");
}

#[test]
fn tb1_hidden_titles_keep_cells_formulas_movement_and_undo() {
    for zoom in [0.5, 2.0] {
        let mut w = Window::open();
        w.rt.set_viewport((2300.0, 1500.0), 2.0);
        w.rt.click("table-0-B2");
        w.rt.update(|s, tx| s.zoom_at(zoom, [layout::EDGE; 2], tx));
        w.rt.frame(FRAME);
        let cell = w.at("table-0-B2");
        let size = w.rt.state.project().tables[0].size();
        w.act("show-title");
        assert!(!w.rt.state.project().tables[0].show_title);
        assert!((w.at("table-0-B2").1 - cell.1 + view::TITLE * zoom).abs() < 0.01);
        assert_eq!(w.rt.state.project().results.display(1, B2), "$12,000.00");
        w.rt.click("table-0-B2");
        w.keys("5000\n");
        assert_eq!(w.rt.state.project().results.display(1, B2), "$12,200.00");
        let at = w.at("table-0-title");
        let before = w.rt.state.project().tables[0].position.get();
        w.drag(at, (at.0 + 60.0 * zoom, at.1 + 40.0 * zoom));
        assert_ne!(w.rt.state.project().tables[0].position.get(), before);
        assert_eq!(w.rt.state.project().selected, [0]);
        w.shortcut('z');
        assert_eq!(w.rt.state.project().tables[0].position.get(), before);
        w.shortcut('z');
        w.shortcut('z');
        assert!(w.rt.state.project().tables[0].show_title);
        assert_eq!(w.rt.state.project().tables[0].size(), size);
    }
}

#[test]
fn tb1_caption_edits_blur_cancel_copy_duplicate_and_save() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-title");
    w.rt.click("inspector-toggle");
    w.rt.click("table-show-caption");
    w.rt.frame(FRAME);
    w.rt.click("table-0-caption");
    w.press(Key::Enter);
    assert!(w.rt.state.captioning.is_some());
    w.keys("Sales without tax.");
    w.rt.click("table-0-B2");
    assert_eq!(w.rt.state.project().tables[0].caption, "Sales without tax.");
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[0].caption, "");
    w.act("redo");
    w.rt.click("table-0-caption");
    w.rt.click("table-0-caption");
    w.keys("Discard this");
    w.press(Key::Escape);
    assert_eq!(w.rt.state.project().tables[0].caption, "Sales without tax.");
    w.rt.click("table-0-title");
    w.shortcut('d');
    assert_eq!(w.rt.state.project().tables[2].caption, "Sales without tax.");
    w.act("edit-caption");
    w.keys("Moved copy");
    let (x, y) = w.at("table-2-title");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x + 40.0, y + 40.0);
    w.rt.frame(FRAME);
    assert!(w.rt.state.captioning.is_none());
    w.shortcut('z');
    w.rt.pointer_up(x + 40.0, y + 40.0);
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().tables[2].caption, "Moved copy");
    w.act("undo");
    w.act("undo");
    assert_eq!(w.rt.state.project().tables[2].caption, "Sales without tax.");
    w.shortcut('c');
    w.shortcut('v');
    assert_eq!(w.rt.state.project().tables[3].caption, "Sales without tax.");
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let w = file.open();
    for i in [0, 2, 3] {
        assert!(w.rt.state.project().tables[i].show_caption);
        assert_eq!(w.rt.state.project().tables[i].caption, "Sales without tax.");
    }
}

#[test]
fn tb1_caption_ends_on_undo_switch_and_a_deleted_table() {
    let mut w = Window::open();
    w.rt.click("table-0-title");
    w.act("show-caption");
    w.act("edit-caption");
    w.keys("Draft");
    w.shortcut('z');
    assert!(w.rt.state.captioning.is_none());
    assert_eq!(w.rt.state.project().tables[0].caption, "");
    w.act("redo");
    w.rt.frame(0.6);
    w.rt.click("table-0-caption");
    w.press(Key::Enter);
    w.keys("Saved before switching");
    assert!(w.rt.state.captioning.is_some());
    w.rt.update(|s, tx| s.new_project(tx));
    assert_eq!(
        w.rt.state.projects[0].tables[0].caption,
        "Saved before switching"
    );
    assert!(w.rt.state.captioning.is_none());
    w.press(Key::Escape);
    w.rt.click("project-0");
    w.rt.frame(0.6);
    w.rt.click("table-0-caption");
    w.press(Key::Enter);
    w.keys("Not for another table");
    w.rt.update(|s, tx| {
        let p = s.project_mut();
        p.tables.remove(0);
        p.order = vec![0];
        p.active = (0, B2);
        p.selected.clear();
        p.recalculate();
        s.finish(true, tx);
    });
    assert!(w.rt.state.captioning.is_none());
    assert!(w.rt.state.project().tables[0].caption.is_empty());
}

#[test]
fn tb1_caption_and_corner_are_accessible_and_older_files_open() {
    use rune::a11y::Action;
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-title");
    w.act("show-title");
    w.act("show-caption");
    assert!(w.rt.accessibility_action("table-0-title", Action::Click, None));
    assert_eq!(w.rt.state.project().selected, [0]);
    w.rt.frame(FRAME);
    edit_caption_with_voiceover(&mut w);
    w.keys("Accessible\n");
    w.act("show-caption");
    w.act("show-caption");
    assert_eq!(w.rt.state.project().tables[0].caption, "Accessible");
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let mut json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap();
    json["version"] = (persistence::VERSION - 1).into();
    for table in json["projects"][0]["tables"].as_array_mut().unwrap() {
        for key in ["show_title", "show_caption", "caption"] {
            table.as_object_mut().unwrap().remove(key);
        }
    }
    std::fs::write(file.path(), json.to_string()).unwrap();
    let w = file.open();
    assert!(w.rt.state.project().tables[0].show_title);
    assert!(!w.rt.state.project().tables[0].show_caption);
    assert_eq!(w.rt.state.project().results.display(1, B2), "$12,000.00");
}

impl Window {
    pub(super) fn act(&mut self, id: &str) {
        self.rt.update(|s, tx| s.act(id, tx));
        self.rt.frame(FRAME);
    }
}

#[test]
fn what_is_being_typed_ends_before_something_else_begins() {
    let mut w = Window::open();
    let tables = w.rt.state.project().tables.len();
    w.act("add-text");
    w.keys("Notes");
    w.rt.update(|s, _| s.project().pan_to([0.0; 2]));
    w.rt.frame(FRAME);
    // Moving a table selects that, and then the keys are about it.
    let (x, y) = w.at("table-0-title");
    w.drag((x, y), (x + 60.0, y + 40.0));
    assert_eq!(words(&w).title.as_deref(), Some("Notes"));
    w.press(Key::Backspace);
    assert_eq!(w.rt.state.project().tables.len(), tables - 1);
    assert_eq!(words(&w).title.as_deref(), Some("Notes"));
    w.act("undo");

    // A new canvas and the entry before it are two steps.
    w.rt.click("table-0-B2");
    w.keys("7");
    w.rt.update(|s, tx| s.new_project(tx));
    w.rt.frame(FRAME);
    w.press(Key::Escape);
    w.act("undo");
    assert_eq!(w.rt.state.projects.len(), 1);
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "7");

    // VoiceOver can remove a chart while its title is being typed.
    w.act("add-chart");
    let chart = w.rt.state.project().charts.len() - 1;
    w.rt.update(|s, tx| s.rename(Rename::Chart(chart), tx));
    w.keys("Costs");
    w.act("delete");
    w.press(Key::Escape);
    assert_eq!(w.rt.state.project().charts.len(), chart);
    w.act("undo");
    assert_eq!(words(&w).title.as_deref(), Some("Costs"));
}

#[test]
fn a_text_box_is_typed_moved_and_made_wider_like_everything_else() {
    let workspace = persistence_tests::Workspace::new();
    let mut w = workspace.open();
    w.tool("add-text");
    w.rt.frame(FRAME);
    // Backspace has nothing to delete yet, and what is typed doesn't reach the tables.
    w.press(Key::Backspace);
    w.keys("Costs are without tax. Paper went up in March and stays there until autumn.");
    assert!(w.rt.state.project().charts[0].title.is_none());
    w.rt.click("table-0-A5");
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    assert_eq!((p.charts.len(), p.cells_selected()), (1, true));
    assert!(words(&w).title.as_ref().unwrap().starts_with("Costs are"));
    assert_eq!(p.tables[0].sheet.input(Pos::new(0, 4)), "Events");

    // Its height follows from its width.
    let [width, high] = words(&w).size;
    w.rt.click("chart-0");
    w.rt.frame(FRAME);
    let (x, y) = w.at("chart-0-resize-e");
    w.drag((x, y), (x + 260.0, y));
    assert!(words(&w).size[0] > width + 200.0 && words(&w).size[1] < high);
    let (x, y) = w.at("chart-0-resize-w");
    w.drag((x, y), (x + 900.0, y));
    assert_eq!(words(&w).size[0], charts::words::LEAST);
    w.shortcut('z');
    w.shortcut('z');
    assert_eq!(words(&w).size, [width, high]);
    let before = words(&w).position.get();
    w.drag(w.at("chart-0"), (640.0, 560.0));
    assert_ne!(words(&w).position.get(), before);

    // Return goes on typing where all of it is selected. Escape keeps the new words.
    w.press(Key::Enter);
    w.keys("Net");
    w.press(Key::Escape);
    assert_eq!(words(&w).title.as_deref(), Some("Net"));
    assert!(words(&w).size[1] < high);
    w.shortcut('d');
    w.rt.frame(FRAME);
    assert_eq!(
        (
            w.rt.state.project().charts.len(),
            words(&w).title.as_deref()
        ),
        (2, Some("Net"))
    );

    // It stays when the last table goes.
    w.rt.update(|s, tx| {
        s.project_mut().chart = None;
        s.project_mut().selected = vec![0, 1];
        s.delete_tables(tx);
        s.leave(tx);
    });
    drop(w);
    let w = workspace.open();
    let p = w.rt.state.project();
    assert_eq!((p.tables.len(), p.charts.len()), (1, 2));
    assert_eq!(words(&w).title.as_deref(), Some("Net"));
}

#[test]
fn a_text_box_takes_styles_while_it_is_typed_and_keeps_them() {
    let workspace = persistence_tests::Workspace::new();
    let mut w = workspace.open();
    w.rt.click("inspector-toggle");
    w.tool("add-text");
    w.rt.frame(FRAME);
    let line = words(&w).size[1];
    // Neither a command nor a button in the inspector ends the typing.
    w.keys("Fair");
    w.shortcut('b');
    w.keys(" and");
    w.rt.click("bigger");
    w.rt.frame(FRAME);
    w.keys(" square");
    w.rt.click("words-fill-Yellow");
    w.rt.frame(FRAME);
    w.keys(".");
    assert!(w.rt.state.wording.is_some());
    w.press(Key::Escape);
    let style = words(&w).style;
    assert_eq!(words(&w).title.as_deref(), Some("Fair and square."));
    assert!(style.bold && style.points() > 20 && style.fill == Some(Tint::Yellow));
    assert!(words(&w).size[1] > line);
    // The tables have none of it, and each step can be taken back.
    let revenue = &w.rt.state.project().tables[0].sheet;
    assert!(!revenue.style(B2).bold && revenue.style(B2).fill.is_none());
    w.act("center");
    assert_eq!(words(&w).style.align, Some(HAlign::Center));
    w.shortcut('z');
    assert_eq!(words(&w).style, style);
    w.shortcut('z');
    assert_eq!((words(&w).title.as_deref(), words(&w).style), (None, style));
    w.act("redo");
    assert_eq!(words(&w).title.as_deref(), Some("Fair and square."));

    // One that is higher than any chart can be is saved as well, also while it is typed.
    let long = "Another line.\n".repeat(900);
    w.press(Key::Enter);
    w.rt.update(|s, tx| {
        s.wording.as_mut().unwrap().text = TextEdit::new(long.clone());
        s.leave(tx);
    });
    drop(w);
    let w = workspace.open();
    assert_eq!(
        (words(&w).title.as_ref(), words(&w).style),
        (Some(&long), style)
    );
    assert!(words(&w).size[1] > charts::MAX_SIZE[1]);
}

#[test]
fn what_is_typed_in_a_text_box_survives_buttons_and_deleting_it() {
    let mut w = Window::open();
    w.rt.click("inspector-toggle");
    w.tool("add-text");
    w.rt.frame(FRAME);
    w.keys("Fair");
    // These may take the keyboard away for a moment, but no key gets lost.
    let toggles = ["sidebar-toggle", "inspector-toggle", "inspector-toggle"];
    for button in toggles.iter().chain(&["zoom-in", "reset", "gather"]) {
        if matches!(*button, "reset" | "gather") {
            w.tool(button);
        } else {
            w.rt.click(button);
        }
        w.rt.frame(FRAME);
        w.keys("!");
        let typed = &w.rt.state.wording.as_ref().unwrap().text.text;
        assert_eq!(typed, "Fair!", "{button}");
        w.rt.update(|_, tx| tx.blur());
        w.rt.frame(FRAME);
        w.press(Key::Backspace);
        assert_eq!(w.rt.state.project().charts.len(), 1, "{button}");
    }
    w.keys(" and square");
    w.rt.click("words-delete");
    w.rt.frame(FRAME);
    assert!(w.rt.state.project().charts.is_empty() && w.rt.state.wording.is_none());
    w.shortcut('z');
    assert_eq!(words(&w).title.as_deref(), Some("Fair and square"));

    // Adding one ends the choice of data for a chart.
    w.rt.click("table-0-title");
    w.tool("add-chart");
    w.rt.frame(FRAME);
    w.rt.click("chart-edit");
    w.rt.frame(FRAME);
    assert!(w.rt.state.chart_data.is_some());
    w.tool("add-text");
    w.rt.frame(FRAME);
    w.keys("Net");
    w.rt.click("table-0-B3");
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    assert!(p.cells_selected() && w.rt.state.chart_data.is_none());
    assert_eq!(words(&w).title.as_deref(), Some("Net"));
}

#[test]
fn a_style_goes_from_a_cell_to_others_and_to_a_text_box() {
    let mut w = Window::open();
    let alt = |w: &mut Window, c| {
        let mut ev = rune::KeyEvent::from(Key::Command(c));
        (ev.mods.cmd, ev.mods.alt) = (true, true);
        w.rt.key(ev);
        w.rt.frame(FRAME);
    };
    let style = |w: &Window, at| w.rt.state.project().tables[1].sheet.style(at);
    w.rt.click("table-0-B2");
    w.act("paste-style");
    assert!(w.rt.state.notice.is_some());
    for id in ["bold", "strike", "size:18", "center", "more-decimals"] {
        w.act(id);
    }
    alt(&mut w, 'c');
    // Every selected cell takes the look and keeps its value and number format.
    let before = style(&w, B2);
    w.drag(w.at("table-1-B2"), w.at("table-1-C4"));
    alt(&mut w, 'v');
    for at in [B2, Pos::new(2, 3)] {
        let style = style(&w, at);
        assert!(
            style.bold && style.strike && style.align == Some(HAlign::Center),
            "{at}"
        );
        assert_eq!((style.points(), style.format), (18, before.format));
        assert_eq!(style.decimals, before.decimals);
    }
    assert!(!style(&w, D5).bold);
    assert_eq!(w.rt.state.project().results.display(1, B2), "$12,000.00");
    w.shortcut('z');
    assert_eq!(style(&w, B2), before);

    // A text box takes it while someone is typing, and has one to give.
    w.tool("add-text");
    w.rt.frame(FRAME);
    w.keys("Total");
    alt(&mut w, 'v');
    w.keys("s");
    w.press(Key::Escape);
    assert_eq!(words(&w).title.as_deref(), Some("Totals"));
    assert!(words(&w).style.bold && words(&w).style.points() == 18);
    w.act("italic");
    w.act("copy-style");
    w.rt.click("table-1-D5");
    w.act("paste-style");
    assert!(style(&w, D5).italic && style(&w, D5).bold);

    // Tables give theirs to other tables, and to nothing else.
    w.rt.click("table-0-title");
    w.act("banded");
    w.act("copy-style");
    w.rt.click("table-1-A1");
    let cell = style(&w, Pos::new(0, 0));
    w.act("paste-style");
    assert_eq!(style(&w, Pos::new(0, 0)), cell);
    w.rt.click("table-1-title");
    w.act("paste-style");
    let p = w.rt.state.project();
    assert!(p.tables[1].banded && p.tables[1].tint == p.tables[0].tint);
    assert_eq!(p.tables[1].name, "Summary");
}
