use super::*;
use crate::engine::pattern::Pattern;
use crate::engine::{Format, Value};

#[test]
fn tb4c_slider_updates_formulas_live_and_the_drag_is_one_undo() {
    let mut w = Window::open();
    let formula = |w: &Window| w.rt.state.project().results.value(2, Pos::new(0, 2));
    w.rt.click("add-table");
    w.rt.click("table-2-A2");
    w.keys("20\n=A2*2\n");
    w.act_on("A2", "A2", "slider");
    let r = w.rt.presented("slider-control").unwrap().0;
    let y = r[1] + r[3] / 2.0;
    let x = |f| r[0] + 7.0 + (r[2] - 14.0) * f;
    w.rt.pointer_down(x(0.2), y);
    w.rt.pointer_move(x(0.6), y);
    w.rt.frame(FRAME);
    assert!(w.rt.state.slider_drag.is_some());
    assert_eq!(w.holds("A2:A2"), ["60"]);
    assert_eq!(formula(&w), Value::Num(120.0));
    w.rt.pointer_move(x(0.8), y);
    w.rt.pointer_up(x(0.8), y);
    w.rt.frame(FRAME);
    assert_eq!(w.holds("A2:A2"), ["80"]);
    assert!(w.rt.state.slider_drag.is_none());
    w.shortcut('z');
    assert_eq!(w.holds("A2:A2"), ["20"]);
    assert_eq!(formula(&w), Value::Num(40.0));
}

#[test]
fn tb4c_slider_escape_restores_inherited_cells_and_no_intermediate_save() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("add-table");
    w.rt.click("table-2-A2");
    w.keys("1\n2\n");
    w.rt.click("table-2-B2");
    w.keys("=A2*2\n=A3*2\n");
    w.act_on("A4", "A4", "slider");
    w.rt.update(|s, tx| s.leave(tx));
    let before = w.rt.state.project().tables[2].sheet.clone();
    let bytes = std::fs::read(file.path()).unwrap();
    let r = w.rt.presented("slider-control").unwrap().0;
    let (x, y) = (r[0] + r[2] * 0.5, r[1] + r[3] / 2.0);
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x + 8.0, y);
    w.rt.frame(1.0);
    assert_eq!(w.holds("B4:B4"), ["=A4*2"]);
    assert_eq!(std::fs::read(file.path()).unwrap(), bytes);
    w.press(Key::Escape);
    w.rt.pointer_up(x + 8.0, y);
    w.rt.frame(FRAME);
    assert!(w.rt.state.project().tables[2].sheet.same(&before));
    assert!(w.rt.state.slider_drag.is_none());
    let r = w.rt.presented("slider-control").unwrap().0;
    let (x, y) = (r[0] + r[2] * 0.5, r[1] + r[3] / 2.0);
    w.rt.pointer_down(x, y);
    w.rt.update(|s, tx| s.new_project(tx));
    w.rt.frame(FRAME);
    w.rt.pointer_up(x, y);
    w.rt.frame(FRAME);
    assert!(w.rt.state.slider_drag.is_none());
    assert!(w.rt.state.projects[0].tables[2].sheet.same(&before));
}

#[test]
fn tb4c_slider_keyboard_voiceover_and_formula_controls_are_safe() {
    use rune::a11y::{Action, ActionData};
    let mut w = Window::open();
    w.rt.click("add-table");
    w.rt.click("table-2-A2");
    w.keys("0.2\n=4\n");
    w.act_on("A2", "A3", "stepper");
    w.rt.click("table-2-A2");
    w.rt.click("inspector-toggle");
    w.number_field(1, "1\n");
    w.number_field(2, "0.1\n");
    w.act("slider");
    w.press(Key::Enter);
    w.press(Key::Right);
    assert_eq!(w.holds("A2:A2"), ["0.3"]);
    w.press(Key::Left);
    assert_eq!(w.holds("A2:A2"), ["0.2"]);
    let tree = w.rt.accessibility_tree();
    let node = &tree
        .nodes
        .iter()
        .find(|(_, n)| n.author_id() == Some("slider-control"))
        .unwrap()
        .1;
    let action = node
        .custom_actions()
        .iter()
        .find(|a| a.description == "Increase Value")
        .unwrap()
        .id;
    assert!(w.rt.accessibility_action(
        "slider-control",
        Action::CustomAction,
        Some(ActionData::CustomAction(action))
    ));
    w.rt.frame(FRAME);
    assert_eq!(w.holds("A2:A2"), ["0.3"]);
    w.press(Key::Escape);
    w.rt.click("table-2-A3");
    w.act("slider");
    w.press(Key::Enter);
    w.press(Key::Up);
    assert_eq!(w.holds("A3:A3"), ["=4"]);
}

#[test]
fn tb4c_slider_fits_the_view_at_both_zooms_and_copies_and_reopens() {
    use crate::engine::NumericKind;
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("add-table");
    w.rt.click("table-2-A2");
    w.keys("7\n");
    w.act_on("A2", "A2", "slider");
    w.rt.set_viewport((2300.0, 1500.0), 2.0);
    for zoom in [0.5, 2.0] {
        w.rt.update(|s, tx| s.zoom_at(zoom, [layout::EDGE; 2], tx));
        w.rt.frame(FRAME);
        let p = w.rt.presented("slider-panel").unwrap().0;
        let v = w.rt.presented("canvas").unwrap().0;
        assert!((0..2).all(|a| p[a] >= v[a] && p[a] + p[a + 2] <= v[a] + v[a + 2]));
    }
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[2].position.set([0.0; 2]);
        p.tables[2].freeze_row = true;
        p.pan_to([0.0, -100.0]);
    });
    w.rt.frame(FRAME);
    assert!(w.rt.find("slider-panel").is_none());
    w.press(Key::Enter);
    assert!(w.rt.find("slider-panel").is_some());
    w.shortcut('c');
    w.rt.click("table-2-B2");
    w.shortcut('v');
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let w = file.open();
    assert!(w.rt.find("slider-panel").is_some());
    assert_eq!(
        w.rt.state.project().tables[2]
            .sheet
            .style(B2)
            .control
            .unwrap()
            .kind(),
        NumericKind::Slider
    );
    assert_eq!(w.rt.state.project().results.value(2, B2), Value::Num(7.0));
}

#[test]
fn tb4c_clicking_a_thumb_does_not_change_its_value() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.rt.click("table-2-A2");
    w.keys("0\n");
    w.act_on("A2", "A2", "slider");
    let r = w.rt.presented("slider-control").unwrap().0;
    let (x, y) = (r[0] + 7.0, r[1] + r[3] / 2.0);
    w.rt.pointer_down(x, y);
    w.rt.pointer_up(x, y);
    w.rt.frame(FRAME);
    assert_eq!(w.holds("A2:A2"), ["0"]);
    let start = r[0] + 11.0;
    let end = start + (r[2] - 14.0) / 2.0;
    w.drag((start, y), (end, y));
    assert_eq!(w.holds("A2:A2"), ["50"]);
    w.shortcut('z');
    assert_eq!(w.holds("A2:A2"), ["0"]);
}

#[test]
fn tb4c_a_slider_that_reappears_after_filtering_is_selected_on_release() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.rt.click("table-2-B2");
    w.keys("50\n40\n");
    w.act_on("B2", "B2", "slider");
    w.rt.update(|s, _| {
        s.project_mut().keep_rows(
            2,
            1,
            Some(filters::Keep::Rule(rules::Test::More, vec!["10".into()])),
        )
    });
    w.rt.frame(FRAME);
    let r = w.rt.presented("slider-control").unwrap().0;
    let y = r[1] + r[3] / 2.0;
    let x = |f| r[0] + 7.0 + (r[2] - 14.0) * f;
    w.rt.pointer_down(x(0.5), y);
    w.rt.pointer_move(x(0.05), y);
    w.rt.frame(FRAME);
    w.rt.pointer_move(x(0.6), y);
    w.rt.pointer_up(x(0.6), y);
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().active, (2, B2));
    assert_eq!(w.holds("B2:B2"), ["60"]);
}

impl Window {
    fn number_field(&mut self, field: usize, input: &str) {
        let key = format!("number-field-{field}");
        self.reveal_control(&key);
        self.rt.click(&key);
        self.shortcut('a');
        self.keys(input);
    }
}

#[test]
fn tb4b_limits_steps_decimal_values_undo_and_saving() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("add-table");
    w.rt.click("table-2-A2");
    w.keys("0.2\n=A2*2\n");
    w.act_on("A2", "A2", "stepper");
    w.rt.click("inspector-toggle");
    w.number_field(0, "-1\n");
    w.number_field(1, "2\n");
    w.number_field(2, "0.1\n");
    w.press(Key::Enter);
    w.press(Key::Up);
    assert_eq!(w.holds("A2:A2"), ["0.3"]);
    assert_eq!(
        w.rt.state.project().results.value(2, Pos::new(0, 2)),
        Value::Num(0.6)
    );
    w.shortcut('z');
    assert_eq!(w.holds("A2:A2"), ["0.2"]);
    w.shortcut('z');
    assert_eq!(
        w.rt.state.project().tables[2]
            .sheet
            .style(Pos::new(0, 1))
            .control
            .unwrap()
            .values()[2],
        1.0
    );
    w.act("redo");
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let w = file.open();
    assert_eq!(
        w.rt.state.project().tables[2]
            .sheet
            .style(Pos::new(0, 1))
            .control
            .unwrap()
            .values(),
        [-1.0, 2.0, 0.1]
    );
}

#[test]
fn tb4b_selected_controls_keep_other_settings_and_hidden_rows() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.act_on("A2", "B3", "stepper");
    w.rt.click("table-2-A2");
    w.rt.click("inspector-toggle");
    w.number_field(1, "5\n");
    w.rt.click("table-2-B2");
    w.number_field(1, "10\n");
    w.number_field(2, "2\n");
    w.menu("table-2-row-2", "hide-rows");
    w.drag(w.at("table-2-A2"), w.at("table-2-B2"));
    w.number_field(0, "-1\n");
    let t = &w.rt.state.project().tables[2];
    assert_eq!(
        t.sheet.style(Pos::new(0, 1)).control.unwrap().values(),
        [-1.0, 5.0, 1.0]
    );
    assert_eq!(
        t.sheet.style(B2).control.unwrap().values(),
        [-1.0, 10.0, 2.0]
    );
    assert_eq!(
        t.sheet.style(Pos::new(0, 2)).control.unwrap().values(),
        [0.0, 100.0, 1.0]
    );
    w.number_field(0, "7\n");
    assert!(w.rt.state.notice.unwrap().contains("minimum"));
    assert_eq!(
        w.rt.state.project().tables[2]
            .sheet
            .style(B2)
            .control
            .unwrap()
            .values()[0],
        -1.0
    );
    w.number_field(2, "1\n");
    assert_eq!(
        w.rt.state.project().tables[2]
            .sheet
            .style(B2)
            .control
            .unwrap()
            .values()[2],
        1.0
    );
}

#[test]
fn tb4b_column_headers_expose_settings_and_positive_limits_start_blank_counters() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.rt.click("table-2-A1");
    w.keys("Quantity\n");
    w.act_on("A2", "A4", "stepper");
    w.rt.click("table-2-col-0");
    w.rt.click("inspector-toggle");
    w.number_field(0, "3\n");
    w.number_field(1, "5\n");
    assert_eq!(
        w.rt.state.project().tables[2].sheet.input(Pos::new(0, 0)),
        "Quantity"
    );
    w.rt.click("table-2-A2");
    w.press(Key::Enter);
    w.press(Key::Up);
    assert_eq!(w.holds("A2:A2"), ["3"]);
    w.press(Key::Up);
    assert_eq!(w.holds("A2:A2"), ["4"]);
}

#[test]
fn tb4b_a_blank_counter_can_start_at_a_positive_minimum() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.act_on("A2", "A2", "stepper");
    w.rt.click("inspector-toggle");
    w.press(Key::Enter);
    w.press(Key::Down);
    assert_eq!(w.holds("A2:A2"), [""]);
    w.number_field(0, "1\n");
    w.press(Key::Enter);
    w.press(Key::Down);
    assert_eq!(w.holds("A2:A2"), [""]);
    w.press(Key::Up);
    assert_eq!(w.holds("A2:A2"), ["1"]);
}

#[test]
fn tb4b_unchanged_decimal_spelling_does_not_recalculate_other_cells() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.rt.click("table-2-B2");
    w.keys("=RAND()\n");
    w.act_on("A2", "A2", "stepper");
    w.rt.click("inspector-toggle");
    let before = w.rt.state.project().results.value(2, B2);
    w.number_field(2, "1.0\n");
    assert_eq!(w.rt.state.project().results.value(2, B2), before);
}

#[test]
fn tb4b_invalid_unchanged_cancelled_and_stale_settings_do_not_mutate_cells() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.act_on("A2", "A2", "stepper");
    w.rt.click("inspector-toggle");
    w.number_field(1, "20\n");
    let before = w.rt.state.project().tables[2].sheet.clone();
    for (field, text) in [
        (0, "21\n"),
        (1, "-1\n"),
        (2, "0\n"),
        (2, "NaN\n"),
        (0, "10\x1b"),
        (0, "0.0\n"),
    ] {
        w.number_field(field, text);
        assert!(w.rt.state.project().tables[2].sheet.same(&before));
        assert!(w.rt.state.number_draft.is_none());
    }
    w.number_field(2, "3");
    w.shortcut('z');
    assert!(w.rt.state.project().tables[2].sheet.same(&before));
    w.number_field(2, "3");
    w.rt.update(|s, tx| {
        s.project_mut().tables.swap(1, 2);
        s.end_number_field(true, tx);
    });
    assert!(w.rt.state.notice.unwrap().contains("selection changed"));
    assert!(w.rt.state.project().tables[1].sheet.same(&before));
}

#[test]
fn tb4b_clicking_another_cell_commits_the_setting_and_undo_edits_only_a_draft() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.act_on("A2", "A2", "stepper");
    w.rt.click("inspector-toggle");
    w.number_field(1, "30");
    w.rt.click("table-2-B2");
    assert_eq!(
        w.rt.state.project().tables[2]
            .sheet
            .style(Pos::new(0, 1))
            .control
            .unwrap()
            .values()[1],
        30.0
    );
    w.keys("42\n");
    w.rt.click("table-2-A2");
    w.number_field(0, "bad");
    w.act("undo");
    assert!(w.rt.state.number_draft.is_some());
    assert_eq!(w.rt.state.number_inputs[0].text, "0");
    assert_eq!(w.rt.state.project().tables[2].sheet.input(B2), "42");
    w.press(Key::Escape);
    w.number_field(2, "0");
    w.rt.click("canvas");
    w.rt.frame(FRAME);
    assert!(w.rt.state.notice.unwrap().contains("step"));
    w.number_field(2, "1.0\n");
    assert!(w.rt.state.notice.is_none());
}

#[test]
fn fx11_reapplying_a_menu_keeps_unused_choices_without_an_undo_step() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("add-table");
    for (at, input) in [("A2", "Open"), ("A3", "Done")] {
        w.rt.click(&format!("table-2-{at}"));
        w.keys(&format!("{input}\n"));
    }
    w.act_on("A2", "A4", "choices");
    w.act("inspector");
    w.rt.click("choice-new");
    w.keys("Waiting\n");
    w.rt.click("table-2-A3");
    w.keys("Open\n");
    let format = Format::Menu(Pattern::new("Open\nDone\nWaiting"));
    w.act_on("A2", "A4", "choices");
    assert_eq!(
        w.rt.state.project().tables[2]
            .sheet
            .style(Pos::new(0, 3))
            .format,
        format
    );
    w.shortcut('z');
    assert_eq!(w.holds("A3:A3"), ["Done"]);
    w.run("redo");
    assert_eq!(w.holds("A3:A3"), ["Open"]);
    w.rt.click("table-2-A2");
    w.press(Key::Text(" ".into()));
    w.pick("Waiting");
    assert_eq!(w.holds("A2:A2"), ["Waiting"]);
    w.press(Key::Text(" ".into()));
    w.pick("\n");
    assert_eq!(w.holds("A2:A2"), [""]);
    w.shortcut('z');
    w.wait_save();
    drop(w);
    let w = file.open();
    assert_eq!(w.holds("A2:A2"), ["Waiting"]);
    assert_eq!(
        w.rt.state.project().tables[2]
            .sheet
            .style(Pos::new(0, 3))
            .format,
        format
    );
}

#[test]
fn fx11_menu_choices_merge_in_order_and_leave_hidden_cells_and_values_alone() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[2];
        t.sheet.header = true;
        t.rows = 7;
        for (row, input) in [
            (0, "Status"),
            (1, "Active"),
            (2, "Done"),
            (3, "Secret"),
            (4, "Line\nBreak"),
            (5, "007"),
            (6, "=\"Review\""),
        ] {
            if row == 5 {
                t.sheet.restyle(Rect::cell(Pos::new(0, row)), |style| {
                    style.format = Format::Text
                });
            }
            t.sheet.enter(Pos::new(0, row), input);
        }
        for (row, list) in [(1, "Open\nDone"), (2, "Done\nWaiting"), (3, "Secret")] {
            t.sheet.restyle(Rect::cell(Pos::new(0, row)), |style| {
                style.format = Format::Menu(Pattern::new(list));
            });
        }
        t.hidden_rows.insert(3);
        p.recalculate();
        (p.active, p.far) = ((2, Pos::new(0, 0)), Some(Pos::new(0, 6)));
        s.record();
    });
    w.act("choices");
    let t = &w.rt.state.project().tables[2];
    let format = Format::Menu(Pattern::new("Open\nDone\nWaiting\nActive\n007\nReview"));
    assert_eq!(t.sheet.style(Pos::new(0, 1)).format, format);
    assert_eq!(t.sheet.style(Pos::new(0, 6)).format, format);
    assert_eq!(
        t.sheet.style(Pos::new(0, 3)).format,
        Format::Menu(Pattern::new("Secret"))
    );
    assert_eq!(
        w.holds("A1:A7"),
        [
            "Status",
            "Active",
            "Done",
            "Secret",
            "Line\nBreak",
            "'007",
            "=\"Review\""
        ]
    );
    assert_eq!(
        w.rt.state.project().results.value(2, Pos::new(0, 5)),
        Value::text("007")
    );
    w.shortcut('z');
    assert_eq!(
        w.rt.state.project().tables[2]
            .sheet
            .style(Pos::new(0, 5))
            .format,
        Format::Text
    );
    assert_eq!(w.holds("A6:A6"), ["007"]);
}

#[test]
fn fx11_large_menu_collection_stops_displaying_values_at_one_hundred() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[2];
        t.sheet.header = false;
        t.rows = 2000;
        for row in 0..2000 {
            t.sheet.enter(Pos::new(0, row), "=\"Item \"&ROW()");
        }
        p.recalculate();
        (p.active, p.far) = ((2, Pos::new(0, 0)), Some(Pos::new(0, 1999)));
        p.results.displays.set(0);
    });
    w.act("choices");
    let p = w.rt.state.project();
    let expected = (1..=100)
        .map(|n| format!("Item {n}"))
        .collect::<Vec<_>>()
        .join("\n");
    let format = Format::Menu(Pattern::new(&expected));
    assert_eq!(p.tables[2].sheet.style(Pos::new(0, 0)).format, format);
    assert_eq!(p.tables[2].sheet.style(Pos::new(0, 1999)).format, format);
    assert_eq!(
        p.tables[2].sheet.input(Pos::new(0, 1999)),
        "=\"Item \"&ROW()"
    );
    assert!(
        p.results.displays.get() < 500,
        "{} values displayed during collection and redraw",
        p.results.displays.get()
    );
}

#[test]
fn tb4a_stepper_mouse_keyboard_limits_formulas_and_undo() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.rt.click("table-2-A2");
    w.keys("99\n=A2*2\n");
    w.rt.click("table-2-A2");
    w.act("stepper");
    let r = w.rt.presented("table-2-A2-stepper").unwrap().0;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 4.0);
    w.rt.pointer_down(x, y);
    w.rt.pointer_up(x, y);
    w.rt.frame(FRAME);
    assert_eq!(w.holds("A2:A3"), ["100", "=A2*2"]);
    assert_eq!(
        w.rt.state.project().results.value(2, Pos::new(0, 2)),
        Value::Num(200.0)
    );
    w.press(Key::Up);
    assert_eq!(w.holds("A2:A2"), ["100"]);
    w.press(Key::Down);
    assert_eq!(w.holds("A2:A2"), ["99"]);
    w.shortcut('z');
    assert_eq!(w.holds("A2:A2"), ["100"]);
    w.shortcut('z');
    assert_eq!(w.holds("A2:A2"), ["99"]);
    w.press(Key::Escape);
    w.press(Key::Text(" ".into()));
    w.press(Key::Up);
    assert_eq!(w.holds("A2:A2"), ["100"]);
    w.press(Key::Escape);
    assert!(w.rt.state.number_open.is_none());
    w.keys("1234\n");
    w.rt.click("table-2-A2");
    w.press(Key::Text(" ".into()));
    w.press(Key::Down);
    assert_eq!(w.holds("A2:A2"), ["1234"]);
    assert!(w.rt.state.notice.unwrap().contains("limits"));
}

#[test]
fn tb4a_stepper_keeps_text_formulas_hidden_cells_and_copies() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("add-table");
    w.act_on("A2", "A2", "text");
    w.keys("=1+1\n");
    w.act_on("A3", "A3", "auto");
    w.keys("=2+2\n");
    w.rt.update(|s, _| _ = s.project_mut().tables[2].hidden_rows.insert(3));
    w.rt.frame(FRAME);
    w.act_on("A2", "A5", "stepper");
    assert_eq!(
        w.rt.state.project().results.value(2, Pos::new(0, 1)),
        Value::text("=1+1")
    );
    assert!(
        w.rt.state.project().tables[2]
            .sheet
            .style(Pos::new(0, 3))
            .control
            .is_none()
    );
    w.rt.click("table-2-A3");
    w.press(Key::Enter);
    w.press(Key::Up);
    assert_eq!(w.holds("A3:A3"), ["=2+2"]);
    w.rt.click("table-2-A2");
    w.shortcut('c');
    w.rt.click("table-2-B2");
    w.shortcut('v');
    assert_eq!(
        w.rt.state.project().results.value(2, B2),
        Value::text("=1+1")
    );
    assert!(
        w.rt.state.project().tables[2]
            .sheet
            .style(B2)
            .control
            .is_some()
    );
    w.rt.click("table-2-C2");
    w.act("copy-style");
    w.rt.click("table-2-B2");
    w.act("paste-style");
    assert!(
        w.rt.state.project().tables[2]
            .sheet
            .style(B2)
            .control
            .is_some()
    );
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let w = file.open();
    assert!(
        w.rt.state.project().tables[2]
            .sheet
            .style(B2)
            .control
            .is_some()
    );
    assert_eq!(
        w.rt.state.project().results.value(2, B2),
        Value::text("=1+1")
    );
}

#[test]
fn tb4a_stepper_voiceover_works_but_a_press_blocks_other_changes() {
    use rune::a11y::{Action, ActionData};
    let mut w = Window::open();
    w.rt.click("add-table");
    w.act_on("A2", "B2", "stepper");
    let key = "table-2-A2-stepper";
    let tree = w.rt.accessibility_tree();
    let node = &tree
        .nodes
        .iter()
        .find(|(_, n)| n.author_id() == Some(key))
        .unwrap()
        .1;
    let action = node
        .custom_actions()
        .iter()
        .find(|a| a.description == "Increase Value")
        .unwrap()
        .id;
    assert!(w.rt.accessibility_action(
        key,
        Action::CustomAction,
        Some(ActionData::CustomAction(action))
    ));
    w.rt.frame(FRAME);
    assert_eq!(w.holds("A2:A2"), ["1"]);
    w.press(Key::Right);
    w.press(Key::Left);
    w.press(Key::Down);
    assert_eq!(w.holds("A2:A2"), ["1"]);
    assert_eq!(w.rt.state.project().active.1, Pos::new(0, 2));
    w.rt.click("table-2-A2");
    let r = w.rt.presented(key).unwrap().0;
    w.rt.pointer_down(r[0] + r[2] / 2.0, r[1] + r[3] / 4.0);
    w.rt.frame(FRAME);
    assert!(w.rt.accessibility_action(
        key,
        Action::CustomAction,
        Some(ActionData::CustomAction(action))
    ));
    w.rt.frame(FRAME);
    assert_eq!(w.holds("A2:A2"), ["1"]);
    w.press(Key::Escape);
    w.rt.pointer_up(r[0] + r[2] / 2.0, r[1] + r[3] / 4.0);
    w.rt.frame(FRAME);
    assert_eq!(w.holds("A2:A2"), ["1"]);
}

#[test]
fn tb4a_dragging_from_an_existing_control_keeps_formula_picking() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.act_on("B2", "B4", "rating");
    w.rt.click("table-2-A2");
    w.keys("=SUM(");
    w.drag(w.at("table-2-B2-control-1"), w.at("table-2-B4"));
    assert!(w.rt.state.editing.is_some());
    assert_eq!(w.rt.state.input.text, "=SUM(B2:B4");
    w.keys(")\n");
    assert_eq!(w.holds("A2:A2"), ["=SUM(B2:B4)"]);
    assert_eq!(w.holds("B2:B2"), [""]);
}

impl Window {
    fn holds(&self, range: &str) -> Vec<String> {
        let range = names::references(&format!("={range}"))[0].reference.rect();
        let t = &self.rt.state.project().tables[2];
        range
            .iter()
            .map(|at| t.sheet.input(at).to_owned())
            .collect()
    }

    fn act_on(&mut self, from: &str, to: &str, id: &str) {
        let [from, to] = [from, to].map(|at| self.at(&format!("table-2-{at}")));
        self.drag(from, to);
        self.rt.update(|s, tx| s.act(id, tx));
        self.rt.frame(FRAME);
    }
}

#[test]
fn a_checkbox_is_clicked_or_worked_with_space() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.act_on("A1", "A3", "checkbox");
    assert_eq!(w.holds("A1:A3"), ["FALSE"; 3]);
    w.rt.click("table-2-A2-control");
    assert_eq!(w.holds("A1:A3"), ["FALSE", "TRUE", "FALSE"]);
    assert_eq!(w.rt.state.project().active, (2, Pos::new(0, 1)));
    // Space sets all selected ones like the first.
    w.rt.update(|s, _| {
        let p = s.project_mut();
        (p.active.1, p.far) = (Pos::new(0, 0), Some(Pos::new(0, 2)));
    });
    w.keys(" ");
    assert_eq!(w.holds("A1:A3"), ["TRUE"; 3]);
    w.rt.update(|s, tx| s.act("undo", tx));
    assert_eq!(w.holds("A1:A3"), ["FALSE", "TRUE", "FALSE"]);
    // They count like any true value, and a calculated one can't be clicked.
    w.rt.click("table-2-A3");
    w.keys("=COUNTIF(A1:A2,TRUE)=1\n");
    w.rt.click("table-2-A3-control");
    assert_eq!(w.holds("A3:A3"), ["=COUNTIF(A1:A2,TRUE)=1"]);
    assert!(w.rt.state.notice.is_some());
    // Typing still works where there is no control.
    w.rt.click("table-2-B1");
    w.keys(" x\n");
    assert_eq!(w.holds("B1:B1"), [" x"]);
}

#[test]
fn a_drag_from_a_control_selects_cells_and_changes_nothing() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.act_on("A1", "A3", "checkbox");
    w.act_on("B2", "B2", "rating");
    for (from, to, range) in [("A1", "A3", "A1:A3"), ("B2", "C3", "B2:C3")] {
        w.rt.click("table-2-D1");
        let control = match from {
            "A1" => "table-2-A1-control",
            _ => "table-2-B2-control-1",
        };
        let (start, end) = (w.at(control), w.at(&format!("table-2-{to}")));
        w.drag(start, end);
        assert_eq!(w.rt.state.project().range().to_string(), range);
    }
    assert_eq!(w.holds("A1:A3"), ["FALSE"; 3]);
    assert_eq!(w.holds("B2:B2"), [""]);
}

#[test]
fn a_choice_that_reads_as_a_date_or_number_stays_the_text_it_was() {
    let mut w = Window::open();
    w.rt.click("add-table");
    for (at, input) in [("A2", "2026-12-26"), ("A3", "50%"), ("A4", "5")] {
        w.rt.click(&format!("table-2-{at}"));
        w.keys(&format!("{input}\n"));
    }
    w.act_on("A2", "A5", "choices");
    let menu = Format::Menu(Pattern::new("Dec 26, 2026\n50%\n5"));
    let style = |w: &Window, row| {
        let t = &w.rt.state.project().tables[2];
        t.sheet.style(Pos::new(0, row)).format
    };
    let shown = |w: &Window, row| w.rt.state.project().results.display(2, Pos::new(0, row));
    assert_eq!((style(&w, 1), shown(&w, 1)), (menu, "Dec 26, 2026".into()));
    w.rt.click("table-2-A5-control");
    w.pick("Dec 26, 2026");
    assert_eq!((style(&w, 4), shown(&w, 4)), (menu, "Dec 26, 2026".into()));
    w.rt.click("table-2-A5");
    w.keys("1/2/2026\n");
    assert_eq!((style(&w, 4), shown(&w, 4)), (menu, "Jan 2, 2026".into()));
    assert_eq!(w.holds("A4:A4"), ["5"]);
}

#[test]
fn making_a_menu_keeps_every_value_and_leaves_hidden_rows_alone() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.rt.update(|s, tx| {
        let p = s.project_mut();
        let t = &mut p.tables[2];
        for (row, input) in [(1, "1.23456"), (2, "007"), (3, "$9"), (4, "x")] {
            t.sheet
                .restyle(Rect::cell(Pos::new(0, row)), |style| match row {
                    1 => style.decimals = Some(2),
                    2 => style.format = Format::Text,
                    _ => {}
                });
            t.sheet.enter(Pos::new(0, row), input);
            if row != 3 {
                t.sheet.enter(Pos::new(1, row), "shown");
            }
        }
        p.recalculate();
        (p.active, p.far) = ((2, Pos::new(1, 1)), None);
        s.command("filter:1:filled", tx);
        let p = s.project_mut();
        assert!(!p.tables[2].row_visible(3));
        (p.active, p.far) = ((2, Pos::new(0, 1)), Some(Pos::new(0, 4)));
        s.act("choices", tx);
    });
    assert_eq!(w.holds("A2:A5"), ["1.23456", "'007", "$9", "x"]);
    // Text that looks like a formula isn't one afterwards either.
    w.rt.update(|s, tx| {
        let p = s.project_mut();
        let (at, sheet) = (Pos::new(2, 1), &mut p.tables[2].sheet);
        sheet.restyle(Rect::cell(at), |style| style.format = Format::Text);
        sheet.enter(at, "=1+1");
        p.recalculate();
        (p.active, p.far) = ((2, at), None);
        s.act("choices", tx);
        assert_eq!(s.project().results.display(2, at), "=1+1");
    });
    let t = &w.rt.state.project().tables[2];
    let format = |row| t.sheet.style(Pos::new(0, row)).format;
    assert_eq!(format(1), Format::Menu(Pattern::new("1.23\n007\nx")));
    assert_eq!(format(3), Format::Currency);
}

#[test]
fn stars_set_a_number_and_the_last_one_clears_it() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.act_on("B2", "B2", "rating");
    w.rt.click("table-2-B2-control-4");
    assert_eq!(w.holds("B2:B2"), ["4"]);
    w.rt.click("table-2-B2-control-2");
    w.rt.frame(FRAME);
    w.rt.click("table-2-B2-control-2");
    assert_eq!(w.holds("B2:B2"), ["0"]);
    // Text shows as text.
    w.rt.click("table-2-B2");
    w.keys("none\n");
    assert!(w.rt.find("table-2-B2-control-1").is_none());
}

#[test]
fn a_menu_offers_what_its_cells_held_and_more_can_be_added() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("add-table");
    for (at, input) in [("A2", "Open"), ("A3", "Done"), ("A4", "Open")] {
        w.rt.click(&format!("table-2-{at}"));
        w.keys(&format!("{input}\n"));
        w.rt.click("table-2-D1");
    }
    w.act_on("A2", "A5", "choices");
    let format = |w: &Window, row| {
        let t = &w.rt.state.project().tables[2];
        t.sheet.style(Pos::new(0, row)).format
    };
    assert_eq!(format(&w, 4), Format::Menu(Pattern::new("Open\nDone")));
    w.rt.click("table-2-A5-control");
    w.pick("Done");
    assert_eq!(w.holds("A2:A5"), ["Open", "Done", "Open", "Done"]);

    w.rt.update(|s, tx| s.act("inspector", tx));
    w.rt.frame(FRAME);
    w.rt.click("choice-new");
    w.keys("Waiting\nDone\n");
    assert_eq!(
        format(&w, 4),
        Format::Menu(Pattern::new("Open\nDone\nWaiting"))
    );
    w.rt.click("choice-remove-0");
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    assert_eq!(format(&w, 4), Format::Menu(Pattern::new("Done\nWaiting")));
    assert_eq!(w.holds("A2:A5"), ["Open", "Done", "Open", "Done"]);
}
