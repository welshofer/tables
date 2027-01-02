use super::*;
use crate::engine::Value;

#[test]
fn formula_values_freeze_one_snapshot_with_inferred_format_notes_and_one_undo() {
    let mut w = Window::open();
    let clipboard = rune::clipboard::memory();
    w.rt.use_clipboard(&clipboard);
    let i = w.with_table(
        "Snapshot",
        &[
            ["Source", "Rate", "Code", "Paid", "Dependent"],
            ["25%", "=A2", "=\"=1+2\"", "=TRUE()", "=B2*2"],
            ["10%", "=A3", "=\"007\"", "=FALSE()", "=B3*2"],
            ["35%", "=A4", "=\"007\"", "=FALSE()", "=B4*2"],
        ],
    );
    w.go(i, 0, 1);
    w.rt.update(|s, tx| {
        tx.copy("Unrelated clipboard text");
        let p = s.project_mut();
        p.tables[i].sheet.set_note(B2, Some("Final"));
        p.tables[i].sheet.restyle(Rect::cell(B2), |s| s.bold = true);
        p.tables[i].hidden_rows.insert(2);
        p.far = Some(Pos::new(4, 3));
        p.recalculate();
    });
    w.rt.frame(FRAME);
    let before = w.rt.state.project().results.display(i, B2);
    let runs = w.rt.state.project().results.runs;
    w.shortcut('k');
    w.keys("convert formulas to values\n");
    let p = w.rt.state.project();
    assert_eq!(p.results.runs, runs + 1);
    assert_eq!(p.results.display(i, B2), before);
    assert_eq!(p.tables[i].sheet.style(B2).format, Format::Percent);
    assert!(p.tables[i].sheet.style(B2).bold);
    assert_eq!(p.tables[i].sheet.note(B2), Some("Final"));
    assert_eq!(w.input(i, 0, 1), "25%");
    assert_eq!(w.input(i, 1, 1), "0.25");
    assert_eq!(w.input(i, 2, 1), "'=1+2");
    assert_eq!(p.results.value(i, Pos::new(2, 1)), Value::text("=1+2"));
    assert_eq!(p.results.value(i, Pos::new(3, 1)), Value::Bool(true));
    assert_eq!(w.input(i, 4, 1), "0.5");
    assert_eq!(w.input(i, 1, 2), "=A3");
    assert_eq!(w.input(i, 2, 3), "'007");
    assert_eq!(p.results.value(i, Pos::new(2, 3)), Value::text("007"));
    assert_eq!(
        clipboard.text().unwrap().as_str(),
        "Unrelated clipboard text"
    );
    w.shortcut('z');
    assert_eq!(w.input(i, 1, 1), "=A2");
    assert_eq!(w.input(i, 2, 1), "=\"=1+2\"");
    assert_eq!(w.input(i, 3, 1), "=TRUE()");
    assert_eq!(w.input(i, 4, 1), "=B2*2");
    w.choose("redo");
    w.go(i, 0, 1);
    w.keys("75%\n");
    assert_eq!(w.rt.state.project().results.value(i, B2), Value::Num(0.25));
}

#[test]
fn formula_values_leave_spills_errors_links_and_drafts_intact() {
    let mut w = Window::open();
    let i = w.with_table(
        "Mixed",
        &[
            ["List", "Error", "Link", "Value"],
            [
                "=SEQUENCE(2)",
                "=1/0",
                "=HYPERLINK(\"https://example.com\",\"Site\")",
                "=1/3",
            ],
            ["", "", "", "Other"],
        ],
    );
    w.go(i, 0, 1);
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(3, 1)));
    w.choose("formula-values");
    assert_eq!(w.input(i, 0, 1), "=SEQUENCE(2)");
    assert_eq!(w.input(i, 1, 1), "=1/0");
    assert!(w.input(i, 2, 1).starts_with("=HYPERLINK"));
    assert_eq!(w.input(i, 3, 1), (1.0_f64 / 3.0).to_string());
    assert_eq!(
        w.rt.state.project().results.value(i, Pos::new(0, 2)),
        Value::Num(2.0)
    );
    assert!(
        w.rt.state
            .said
            .as_ref()
            .unwrap()
            .message
            .contains("Skipped 3")
    );
    let undo = w.rt.state.history.last();
    w.choose("formula-values");
    assert_eq!(w.rt.state.history.last(), undo);
    w.go(i, 1, 1);
    w.keys("=10+");
    assert!(!w.enabled("formula-values"));
    w.rt.update(|s, tx| s.act("formula-values", tx));
    assert_eq!(w.rt.state.input.text, "=10+");
    assert_eq!(w.input(i, 1, 1), "=1/0");
    w.press(Key::Escape);
    w.rt.frame(FRAME);
    w.shortcut('x');
    assert!(!w.enabled("formula-values"));
    w.press(Key::Escape);
    w.rt.update(|s, _| s.project_mut().tables[i].locked = true);
    assert!(!w.enabled("formula-values"));
}

#[test]
fn regex_replacement_follows_keyboard_edits_undo_and_reopening() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.select_cell("table-0-D5");
    w.keys("Order-204\n");
    w.select_cell("table-1-D5");
    w.keys("=REGEXREPLACE");
    assert!(w.rt.find("suggestions").is_some());
    assert!(
        w.rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, n)| { n.label().is_some_and(|s| s.contains("dollar sign")) })
    );
    w.press(Key::Tab);
    w.keys("Revenue::D5,\"-(\\d{3})\",\":$1\"\n");
    assert_eq!(
        w.rt.state.project().results.value(1, D5),
        Value::text("Order:204")
    );
    w.select_cell("table-0-D5");
    w.keys("Order-205\n");
    assert_eq!(
        w.rt.state.project().results.value(1, D5),
        Value::text("Order:205")
    );
    w.shortcut('z');
    assert_eq!(
        w.rt.state.project().results.value(1, D5),
        Value::text("Order:204")
    );
    w.wait_save();
    drop(w);
    assert_eq!(
        file.open().rt.state.project().results.value(1, D5),
        Value::text("Order:204")
    );
}

#[test]
fn regex_functions_follow_tab_voiceover_edits_undo_and_reopening() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.select_cell("table-0-D5");
    w.keys("Order-204\n");
    w.select_cell("table-1-D5");
    w.keys("=REGEXEXTRACT");
    assert!(w.rt.find("suggestions").is_some());
    assert!(
        w.rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, n)| { n.label().is_some_and(|s| s.contains("order number")) })
    );
    w.press(Key::Tab);
    w.keys("Revenue::D5,\"-(\\d+)\"\n");
    assert_eq!(
        w.rt.state.project().results.value(1, D5),
        Value::text("204")
    );
    w.select_cell("table-0-D5");
    w.keys("Order-205\n");
    assert_eq!(
        w.rt.state.project().results.value(1, D5),
        Value::text("205")
    );
    w.shortcut('z');
    assert_eq!(
        w.rt.state.project().results.value(1, D5),
        Value::text("204")
    );
    w.wait_save();
    drop(w);
    assert_eq!(
        file.open().rt.state.project().results.value(1, D5),
        Value::text("204")
    );
}

#[test]
fn formula_view_review_find_announces_the_shown_source() {
    let mut w = Window::open();
    w.rt.set_system_screen_reader(true);
    w.select_cell("table-0-B2");
    w.formula_view_key();
    w.shortcut('f');
    w.keys("Revenue::");
    w.rt.take_announcements();
    w.press(Key::Enter);
    assert!(
        w.rt.take_announcements()
            .iter()
            .any(|(said, _)| said.contains(TOTAL))
    );
}

impl Window {
    fn formula_view_key(&mut self) {
        let mut key = KeyEvent::from(Key::Text("`".into()));
        key.mods.ctrl = true;
        self.rt.key(key);
        self.rt.frame(FRAME);
    }
}

#[test]
fn formula_view_draws_long_currency_formulas_as_text_and_restores_results() {
    let mut w = Window::open();
    w.select_cell("table-0-D2");
    w.keys("=SUM(B2:B5)-SUM(C2:C5)\n");
    w.select_cell("table-0-D2");
    w.rt.frame(1.0);
    let before =
        w.rt.capture_subtree_pixels("table-0-D2")
            .unwrap()
            .rgba()
            .to_vec();
    w.formula_view_key();
    w.rt.frame(1.0);
    let shown =
        w.rt.capture_subtree_pixels("table-0-D2")
            .unwrap()
            .rgba()
            .to_vec();
    assert!(shown != before, "The drawn cell should show formula text.");
    assert_eq!(
        w.rt.state.project().results.value(0, Pos::new(3, 1)),
        Value::Num(6800.0)
    );
    w.formula_view_key();
    w.rt.frame(1.0);
    assert!(w.rt.capture_subtree_pixels("table-0-D2").unwrap().rgba() == before);
}

#[test]
fn formula_view_keyboard_and_voiceover_follow_selection_without_recalculation() {
    let mut w = Window::open();
    w.rt.set_system_screen_reader(true);
    w.select_cell("table-0-A5");
    w.keys("=RAND()\n");
    let random = w.rt.state.project().results.value(0, Pos::new(0, 4));
    w.select_cell("table-1-B2");
    w.formula_view_key();
    assert_eq!(w.rt.state.checked("show-formulas"), Some(true));
    assert!(w.rt.accessibility_tree().nodes.iter().any(|(_, n)| {
        n.label()
            .is_some_and(|l| l.contains(&format!("showing {TOTAL}")))
    }));
    w.select_cell("table-0-A2");
    assert!(w.rt.state.show_formulas);
    assert_eq!(
        w.rt.state.project().results.value(0, Pos::new(0, 4)),
        random
    );
    assert!(
        w.rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, n)| n.label() == Some("A2, Online"))
    );
}

#[test]
fn formula_view_shows_formula_controls_as_text_but_keeps_plain_controls() {
    let mut w = Window::open();
    w.go(0, 0, 1);
    w.keys("=TRUE\n");
    w.go(0, 0, 2);
    w.keys("TRUE\n");
    w.rt.update(|s, tx| {
        let p = s.project_mut();
        p.active = (0, Pos::new(0, 1));
        p.far = Some(Pos::new(0, 2));
        s.act("checkbox", tx);
    });
    w.rt.frame(FRAME);
    assert!(w.rt.find("table-0-A2-control").is_some());
    assert!(w.rt.find("table-0-A3-control").is_some());
    w.formula_view_key();
    assert!(w.rt.find("table-0-A2-control").is_none());
    assert!(w.rt.find("table-0-A3-control").is_some());
    assert_eq!(
        w.rt.state.project().results.value(0, Pos::new(0, 1)),
        Value::Bool(true)
    );
    w.go(0, 3, 1);
    w.rt.update(|s, tx| s.act("stepper", tx));
    w.rt.frame(FRAME);
    w.press(Key::Enter);
    assert!(w.rt.state.editing.is_some());
    assert!(w.rt.state.number_open.is_none());
    w.press(Key::Escape);
}

#[test]
fn formula_view_preserves_drafts_and_is_not_an_undo_step_or_saved_setting() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.select_cell("table-1-B2");
    w.keys("=1+");
    w.formula_view_key();
    assert!(!w.rt.state.show_formulas);
    w.keys("2");
    assert_eq!(w.rt.state.input.text, "=1+2");
    w.press(Key::Escape);
    w.rt.click("table-0-rename");
    w.keys("Draft");
    w.rt.update(|s, tx| s.act("show-formulas", tx));
    assert!(w.rt.state.renaming.is_some());
    assert_eq!(w.rt.state.title.text, "Draft");
    w.press(Key::Escape);
    w.rt.update(|s, tx| {
        s.pressing = true;
        s.act("show-formulas", tx);
        s.pressing = false;
        assert!(!s.show_formulas);
    });
    w.select_cell("table-0-B2");
    w.keys("5000\n");
    w.formula_view_key();
    w.shortcut('z');
    assert!(w.rt.state.show_formulas);
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
    w.rt.frame(1.0);
    drop(w);
    assert!(!file.open().rt.state.show_formulas);
}

#[test]
fn references_review_consecutive_sorts_refresh_the_selected_formula() {
    let mut w = Window::open();
    w.select_cell("table-1-B3");
    w.rt.update(|s, tx| s.act("inspector", tx));
    for descending in [false, true] {
        w.agent(
            "sort_table",
            serde_json::json!({
                "table": "Summary", "by": [{"column": "A", "descending": descending}]
            }),
        )
        .unwrap();
        let p = w.rt.state.project();
        let refs = names::references(p.tables[1].sheet.input(p.active.1));
        let expected: Vec<_> = refs.iter().filter_map(|r| r.target(&p.tables, 1)).collect();
        let actual = w.rt.state.references.connections(p);
        assert_eq!(actual.reads.len(), expected.len());
        for (link, (_, range)) in actual.reads.iter().zip(expected) {
            assert_eq!(link.range, range);
        }
    }
}

#[test]
fn references_review_actual_button_press_preserves_an_editor_draft() {
    let mut w = Window::open();
    w.select_cell("table-1-B2");
    w.rt.update(|s, tx| s.act("inspector", tx));
    w.rt.update(|_, tx| tx.focus("reference-read-0", true));
    w.rt.frame(FRAME);
    w.select_cell("table-1-B2");
    w.keys("=1+");
    w.rt.wheel_event(
        WheelEvent::new(0.0, -1000.0)
            .precise(true)
            .at(1200.0, 500.0),
    );
    w.rt.frame(FRAME);
    w.rt.click("reference-read-0");
    w.keys("2");
    assert_eq!(w.rt.state.input.text, "=1+2");
    w.press(Key::Escape);
    assert!(w.rt.state.editing.is_none());
    assert_eq!(w.rt.state.project().tables[1].sheet.input(B2), TOTAL);
}

#[test]
fn references_review_pivot_cells_expose_users_to_voiceover() {
    let mut w = Window::open();
    w.select_cell("table-0-B2");
    w.rt.update(|s, tx| s.act("add-pivot", tx));
    w.agent(
        "create_table",
        serde_json::json!({
            "name": "Reader", "header_row": false, "rows": [["='Revenue Pivot'::B2"]]
        }),
    )
    .unwrap();
    w.go(2, 1, 1);
    w.rt.update(|s, tx| {
        if !s.inspector {
            s.act("inspector", tx);
        }
    });
    w.rt.update(|_, tx| tx.focus("reference-user-0", true));
    w.rt.frame(FRAME);
    assert!(w.rt.accessibility_action("reference-user-0", rune::a11y::Action::Click, None));
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().active, (3, Pos::new(0, 0)));
}

#[test]
fn references_switch_marks_both_directions_and_leaves_cells_unchanged() {
    let mut w = Window::open();
    w.select_cell("table-0-B2");
    assert_eq!(w.rt.state.references.builds.get(), 0);
    assert!(w.rt.find("reference-dependent-1-B2").is_none());
    w.rt.update(|s, tx| s.act("show-references", tx));
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.checked("show-references"), Some(true));
    assert!(w.rt.find("reference-dependent-1-B2").is_some());
    let links = w.rt.state.references.connections(w.rt.state.project());
    assert!(links.reads.is_empty());
    assert_eq!(links.users.len(), 5);
    let builds = w.rt.state.references.builds.get();
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.references.builds.get(), builds);
    w.rt.update(|s, tx| s.act("show-references", tx));
    w.rt.frame(FRAME);
    assert!(w.rt.find("reference-dependent-1-B2").is_none());
    assert_eq!(w.rt.state.project().tables[1].sheet.input(B2), TOTAL);
}

#[test]
fn references_inspector_navigates_with_keyboard_and_voiceover() {
    let mut w = Window::open();
    w.rt.set_system_screen_reader(true);
    w.select_cell("table-1-B2");
    w.rt.update(|s, tx| s.act("inspector", tx));
    w.rt.update(|_, tx| tx.focus("reference-read-0", true));
    w.rt.frame(FRAME);
    let tree = w.rt.accessibility_tree();
    assert!(
        tree.nodes
            .iter()
            .any(|(_, n)| n.label() == Some("Go to Revenue::B2:B5"))
    );
    assert!(w.rt.accessibility_action("reference-read-0", rune::a11y::Action::Click, None));
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().active, (0, B2));
    assert_eq!(w.rt.state.project().far, Some(Pos::new(1, 4)));
    w.select_cell("table-1-B2");
    w.rt.update(|_, tx| tx.focus("reference-read-0", true));
    w.press(Key::Enter);
    assert_eq!(w.rt.state.project().active, (0, B2));
}

#[test]
fn references_follow_edits_undo_and_reopened_formulas() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.select_cell("table-1-B2");
    w.keys("=Revenue::B2+Revenue::$B$2+Revenue::C3\n");
    w.select_cell("table-1-B2");
    let links = w.rt.state.references.connections(w.rt.state.project());
    assert_eq!(links.reads.len(), 2);
    w.keys("=Revenue::D3\n");
    w.select_cell("table-1-B2");
    assert_eq!(
        w.rt.state
            .references
            .connections(w.rt.state.project())
            .reads[0]
            .label,
        "Revenue::D3"
    );
    w.shortcut('z');
    assert_eq!(
        w.rt.state
            .references
            .connections(w.rt.state.project())
            .reads
            .len(),
        2
    );
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    w.select_cell("table-1-B2");
    assert_eq!(
        w.rt.state
            .references
            .connections(w.rt.state.project())
            .reads
            .len(),
        2
    );
    assert!(!w.rt.state.references.enabled);
}

#[test]
fn references_leave_drafts_and_drags_alone_and_refuse_hidden_targets() {
    let mut w = Window::open();
    w.select_cell("table-1-B2");
    w.keys("=1+");
    w.rt.update(|s, tx| s.act("show-references", tx));
    assert_eq!(w.rt.state.input.text, "=1+");
    assert!(!w.rt.state.references.enabled);
    w.press(Key::Escape);
    w.rt.update(|s, tx| {
        s.pressing = true;
        s.act("show-references", tx);
        s.pressing = false;
        assert!(!s.references.enabled);
        let p = s.project();
        let owner = (p.tables[1].id, B2);
        let canvas = p.id;
        let link = s.references.connections(p).reads[0].clone();
        for row in 1..=4 {
            s.project_mut().tables[0].hidden_rows.insert(row);
        }
        s.visit_connection(canvas, owner, &link, tx);
    });
    assert_eq!(w.rt.state.project().active, (1, B2));
}

impl Window {
    fn leave_link_editor(&mut self) {
        if self.rt.state.editing.is_some() {
            self.press(Key::Escape);
        }
    }

    fn link_url(&self, at: Pos) -> Option<String> {
        self.rt.state.project().cell_link(0, at)
    }

    /// Selects a cell. A second click on it soon after the first one would edit it.
    fn select_cell(&mut self, cell: &str) {
        self.rt.click(cell);
        self.leave_link_editor();
    }

    fn open_link_shortcut(&mut self) {
        let mut key = KeyEvent::from(Key::Command('o'));
        key.mods = Mods::CMD;
        key.mods.alt = true;
        self.rt.key(key);
        self.rt.frame(FRAME);
    }
}

#[test]
fn reference_totals_follow_keyboard_visibility_undo_filters_and_reopening() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-1-D5");
    w.keys("=SUBT");
    w.press(Key::Tab);
    w.keys("109,Revenue::B2:B5\n");
    assert_eq!(w.rt.state.project().results.display(1, D5), "$12,000.00");
    w.rt.click("table-0-row-2");
    w.menu("table-0-row-2", "hide-rows");
    assert_eq!(w.rt.state.project().results.display(1, D5), "$8,800.00");
    w.shortcut('z');
    assert_eq!(w.rt.state.project().results.display(1, D5), "$12,000.00");
    w.menu("table-0-col-1", "filter:1:2");
    assert_eq!(w.rt.state.project().results.display(1, D5), "$3,200.00");
    w.rt.click("table-0-clear-filter");
    assert_eq!(w.rt.state.project().results.display(1, D5), "$12,000.00");
    w.menu("table-0-col-1", "filter:1:2");
    w.menu("table-0-col-1", "filter-clear");
    assert_eq!(w.rt.state.project().results.display(1, D5), "$12,000.00");
    w.menu("table-0-col-1", "filter:1:2");
    w.rt.click("table-0-B3");
    w.keys("9999\n");
    assert_eq!(w.rt.state.project().results.display(1, D5), "$0.00");
    w.shortcut('z');
    assert_eq!(w.rt.state.project().results.display(1, D5), "$3,200.00");
    w.wait_save();
    drop(w);
    let w = file.open();
    assert_eq!(w.rt.state.project().results.display(1, D5), "$3,200.00");
    assert!(
        w.rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, n)| n.label().is_some_and(|s| s.contains("3,200")))
    );
}

#[test]
fn reference_totals_after_qualified_references_follow_filtering_and_clearing() {
    for total in [
        "SUBTOTAL(109,Revenue::B2:B5)",
        "AGGREGATE(9,1,Revenue::B2:B5)",
    ] {
        let mut w = Window::open();
        w.rt.click("table-1-D5");
        w.keys(&format!("=SUM(Revenue::B2:B5)-{total}\n"));
        assert_eq!(w.rt.state.project().results.display(1, D5), "$0.00");
        w.menu("table-0-col-1", "filter:1:2");
        assert_eq!(w.rt.state.project().results.display(1, D5), "$8,800.00");
        w.rt.click("table-0-clear-filter");
        assert_eq!(w.rt.state.project().results.display(1, D5), "$0.00");
    }
}

#[test]
fn reference_totals_update_one_way_dependent_filters() {
    let mut a = Sheet::default();
    for (at, s) in [
        (B2, "$4800"),
        (Pos::new(1, 2), "$3200"),
        (Pos::new(1, 3), "$2400"),
        (Pos::new(1, 4), "$1600"),
    ] {
        a.enter(at, s);
    }
    let mut b = Sheet::default();
    b.enter(B2, "=SUBTOTAL(109,Revenue::B2:B5)");
    b.enter(Pos::new(1, 2), "$7000");
    let mut p = Project::new(
        "Totals".into(),
        vec![Table::new("Revenue", a), Table::new("Summary", b)],
    );
    p.recalculate();
    p.active = (1, B2);
    p.filter_command("filter:1:1");
    assert!(p.tables[1].row_visible(1));
    p.active = (0, Pos::new(1, 2));
    p.filter_command("filter:1:2");
    assert_eq!(p.results.display(1, B2), "$3,200.00");
    assert!(!p.tables[1].row_visible(1));
}

#[test]
fn durations_follow_keyboard_examples_edits_undo_and_reopening() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-D5");
    w.keys("2\n");
    w.rt.click("table-1-D5");
    w.keys("=DURATION");
    assert!(w.rt.find("suggestions").is_some());
    assert!(
        w.rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, n)| n.label().is_some_and(|s| s.contains("26 hours")))
    );
    w.press(Key::Tab);
    w.keys("0,1,Revenue::D5\n");
    assert_eq!(w.rt.state.project().results.display(1, D5), "26:00:00.000");
    w.rt.click("table-0-D5");
    w.keys("3\n");
    assert_eq!(w.rt.state.project().results.display(1, D5), "27:00:00.000");
    w.shortcut('z');
    assert_eq!(w.rt.state.project().results.display(1, D5), "26:00:00.000");
    w.wait_save();
    drop(w);
    let w = file.open();
    assert_eq!(w.rt.state.project().results.display(1, D5), "26:00:00.000");
}

#[test]
fn cell_links_follow_formulas_copy_open_undo_and_reopen() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    let clipboard = rune::clipboard::memory();
    w.rt.use_clipboard(&clipboard);
    w.rt.click("table-0-A3");
    w.keys("https://example.com/one\n");
    w.keys("=HYPERLINK(A3,\"Website\")\n");
    let at = Pos::new(0, 3);
    assert_eq!(w.rt.state.project().results.display(0, at), "Website");
    w.rt.click("table-0-A4");
    let p = w.rt.state.project();
    assert_eq!(
        p.cell_name(0, at, &p.results.value(0, at)),
        "A4, Website, formula, link"
    );
    w.menu("table-0-A4", "copy-link");
    assert_eq!(
        clipboard.text().unwrap().as_str(),
        "https://example.com/one"
    );
    w.open_link_shortcut();
    assert_eq!(w.rt.take_url_requests(), ["https://example.com/one"]);
    w.rt.click("table-0-A3");
    w.keys("https://example.com/two\n");
    assert_eq!(w.link_url(at).as_deref(), Some("https://example.com/two"));
    w.shortcut('z');
    assert_eq!(w.link_url(at).as_deref(), Some("https://example.com/one"));
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(
        file.open().link_url(at).as_deref(),
        Some("https://example.com/one")
    );
}

#[test]
fn cell_links_recognize_web_and_mail_but_refuse_unsafe_addresses() {
    let mut w = Window::open();
    for (input, url) in [
        ("www.example.com/about", "https://www.example.com/about"),
        ("anna@example.com", "mailto:anna@example.com"),
        ("HTTP://example.com", "http://example.com"),
        ("https://[::1]:8080", "https://[::1]:8080"),
        (
            "=HYPERLINK(\"mailto:anna@example.com\",\"Email Anna\")",
            "mailto:anna@example.com",
        ),
    ] {
        w.select_cell("table-0-A3");
        w.keys(input);
        w.press(Key::Enter);
        w.select_cell("table-0-A3");
        assert_eq!(w.rt.state.active_link().as_deref(), Some(url));
        w.rt.update(|s, tx| s.act("open-link", tx));
        assert_eq!(w.rt.take_url_requests(), [url]);
    }
    for input in [
        "javascript:alert(1)",
        "file:///etc/hosts",
        "data:text/plain,hello",
        "https://",
        "https://a b.example",
        "mailto:",
        "https://example.com:abc",
        "https://[broken",
        "https://example.com/search?q=50%+discount",
        "anna@example..com",
        "mailto:anna%2E%2Esmith@example.com",
        "mailto://anna@example.com",
        "mailto:#sales@example.com",
        "=HYPERLINK(\"file:///etc/hosts\",\"https://example.com\")",
        "=HYPERLINK(\"https://example.com\",1,2)",
    ] {
        w.select_cell("table-0-A3");
        w.keys(input);
        w.press(Key::Enter);
        w.select_cell("table-0-A3");
        assert!(w.rt.state.active_link().is_none(), "{input}");
        assert!(!w.rt.state.available("open-link"));
        assert!(w.rt.take_url_requests().is_empty());
    }
    w.select_cell("table-0-A3");
    w.keys("www.example.com/@anna\n");
    assert_eq!(
        w.link_url(Pos::new(0, 2)).as_deref(),
        Some("https://www.example.com/@anna")
    );
    w.select_cell("table-0-A3");
    w.keys("www.example.com/agenda?at=09:30\n");
    assert_eq!(
        w.link_url(Pos::new(0, 2)).as_deref(),
        Some("https://www.example.com/agenda?at=09:30")
    );
}

#[test]
fn cell_links_command_click_opens_but_clicks_and_drags_only_select() {
    let mut w = Window::open();
    w.rt.click("table-0-A3");
    w.keys("https://example.com\n");
    w.rt.click("table-0-A3");
    assert_eq!(w.rt.state.project().active, (0, Pos::new(0, 2)));
    assert!(w.rt.take_url_requests().is_empty());
    w.leave_link_editor();
    let mods = Mods {
        cmd: true,
        logo: true,
        ..Default::default()
    };
    w.rt.physical_key_input_with_modifier(rune::PhysicalInput::Modifiers(mods), None, None, None);
    w.rt.frame(FRAME);
    let (x, y) = w.at("table-0-A3");
    w.rt.pointer_down(x, y);
    w.rt.frame(FRAME);
    w.rt.pointer_up(x, y);
    w.rt.frame(FRAME);
    assert_eq!(w.rt.take_url_requests(), ["https://example.com"]);
    w.drag((x, y), (x + 20.0, y));
    assert!(w.rt.take_url_requests().is_empty());
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(0, 2)),
        "https://example.com"
    );
}

#[test]
fn cell_links_recheck_the_target_after_a_menu_or_a_hidden_row() {
    let mut w = Window::open();
    w.rt.click("table-0-A3");
    w.keys("https://example.com/one\n");
    let at = Pos::new(0, 2);
    let link = w.rt.state.project().link_at(0, at);
    assert!(link.is_some());
    w.rt.update(|s, tx| {
        let p = s.project_mut();
        p.tables[0].sheet.enter(at, "https://example.com/two");
        p.recalculate();
        s.use_link(link.as_ref(), "open-link", tx);
    });
    assert!(w.rt.state.notice.is_some() && w.rt.take_url_requests().is_empty());
    w.rt.update(|s, _| {
        s.project_mut().tables[0].hidden_rows.insert(2);
        s.project_mut().refresh();
    });
    assert!(w.rt.state.project().cell_link(0, at).is_none());
    let mut w = Window::open();
    w.rt.update(|s, _| {
        s.project_mut().tables[0]
            .sheet
            .enter(Pos::new(0, 0), "https://example.com/one");
        s.project_mut().recalculate();
    });
    w.rt.click("table-0-A2");
    w.keys("https://example.com/two\n");
    w.menu("table-0-col-0", "filter:0:filled");
    w.rt.click("table-0-A2");
    w.leave_link_editor();
    w.press(Key::Enter);
    w.shortcut('a');
    w.press(Key::Backspace);
    assert!(w.rt.state.input.text.is_empty());
    w.rt.update(|s, tx| s.act("open-link", tx));
    assert!(w.rt.state.editing.is_some());
    assert!(w.rt.take_url_requests().is_empty());
    w.leave_link_editor();
    w.rt.update(|s, tx| {
        s.act("filter-clear", tx);
        s.act("filter-more", tx);
    });
    w.rt.frame(FRAME);
    assert!(w.rt.find("filter-value-0").is_some());
    w.keys("example");
    assert!(w.rt.state.editing.is_none());
    assert!(!w.rt.state.available("open-link"));
    assert!(!w.rt.state.available("copy-link"));
    w.open_link_shortcut();
    assert!(w.rt.take_url_requests().is_empty());
}

#[test]
fn cell_links_only_use_the_outer_hyperlink_destination() {
    let mut w = Window::open();
    w.rt.click("table-0-A3");
    w.keys("=LET(x,HYPERLINK(\"https://example.com/a\",\"A\"),y,HYPERLINK(\"https://example.com/b\",\"B\"),x)\n");
    let at = Pos::new(0, 2);
    assert_eq!(w.rt.state.project().results.display(0, at), "A");
    assert!(w.rt.state.project().cell_link(0, at).is_none());
    w.select_cell("table-0-A3");
    w.keys("=LET(x,HYPERLINK(\"https://example.com\",\"sales@example.com\"),x)\n");
    assert_eq!(
        w.rt.state.project().results.display(0, at),
        "sales@example.com"
    );
    assert!(w.rt.state.project().cell_link(0, at).is_none());
    w.select_cell("table-0-A3");
    w.keys("=HYPERLINK(LET(base,\"https://example.com\",base&\"/a\"),\"A\")\n");
    assert_eq!(w.link_url(at).as_deref(), Some("https://example.com/a"));
}

#[test]
fn cell_links_keyboard_menu_works_in_a_single_column_table() {
    let mut w = Window::open();
    let clipboard = rune::clipboard::memory();
    w.rt.use_clipboard(&clipboard);
    w.rt.update(|s, _| {
        let mut t = Table::new("Contacts", Sheet::default());
        t.sheet.enter(Pos::new(0, 1), "a@example.com");
        t.cols = 1;
        t.rows = 2;
        s.projects = vec![Project::new("Contacts".into(), vec![t])];
    });
    w.press(Key::Down);
    let mut key = KeyEvent::from(Key::Function(10));
    key.mods.shift = true;
    w.rt.key(key);
    w.rt.frame(FRAME);
    w.pick("copy-link");
    assert_eq!(clipboard.text().unwrap().as_str(), "mailto:a@example.com");
}
use crate::theme::theme;

#[test]
fn text_arrays_calculate_edit_and_reopen_in_a_real_window() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-1-B2");
    w.keys("=TEXTJOIN(\"|\",FALSE,TEXTSPLIT(\"a,b\",\",\"))\n");
    assert_eq!(w.rt.state.project().results.display(1, B2), "a|b");
    w.rt.click("table-1-B2");
    w.keys("=TEXTAFTER(\"a/b\",\"/\")\n");
    assert_eq!(w.rt.state.project().results.display(1, B2), "b");
    w.shortcut('z');
    assert_eq!(w.rt.state.project().results.display(1, B2), "a|b");
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(file.open().rt.state.project().results.display(1, B2), "a|b");
}

#[test]
fn shape_arrays_summaries_edit_undo_and_reopen() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-1-B2");
    w.keys("=SUM(EXPAND(SEQUENCE(2),3,2,0))\n");
    assert_eq!(
        w.rt.state.project().results.value(1, B2),
        crate::engine::Value::Num(3.0)
    );
    w.rt.click("table-1-B2");
    w.keys("=SUM(XLOOKUP(2,SEQUENCE(3),SEQUENCE(3,2)))\n");
    assert_eq!(
        w.rt.state.project().results.value(1, B2),
        crate::engine::Value::Num(7.0)
    );
    w.shortcut('z');
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(
        file.open().rt.state.project().results.value(1, B2),
        crate::engine::Value::Num(3.0)
    );
}
use serde_json::json;

#[test]
fn array_range_summaries_edit_undo_and_reopen() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.agent(
        "create_table",
        json!({"name":"Ranges","header_row":false,
        "rows":[["=SUM(HSTACK(SEQUENCE(2),SEQUENCE(2)))"]]}),
    )
    .unwrap();
    let at = Pos::new(0, 0);
    assert_eq!(w.rt.state.project().results.display(2, at), "6");
    w.rt.click("jump-table-2");
    w.rt.click("table-2-A1");
    w.keys("=SUM(DROP(SEQUENCE(4),1))\n");
    assert_eq!(w.rt.state.project().results.display(2, at), "9");
    w.shortcut('z');
    assert_eq!(w.rt.state.project().results.display(2, at), "6");
    w.agent(
        "create_table",
        json!({"name":"Names","rows":[["Name"],["Amy"],["Zoe"]]}),
    )
    .unwrap();
    w.agent(
        "create_table",
        json!({"name":"Scores","rows":[["Name","Score"],["Amy",1],["Zoe",0]]}),
    )
    .unwrap();
    let ranked = Pos::new(3, 4);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[1]
            .sheet
            .enter(ranked, "=INDEX(SORT(Names::A2:A3,Scores::B2:B3,FALSE),1)");
        p.recalculate();
    });
    assert_eq!(w.rt.state.project().results.display(1, ranked), "Amy");
    w.rt.update(|s, tx| {
        s.project_mut().active = (4, Pos::new(0, 2));
        s.command("delete-rows", tx);
    });
    assert_eq!(w.rt.state.project().results.display(1, ranked), "#VALUE!");
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(file.open().rt.state.project().results.display(2, at), "6");
}

#[test]
fn sp1_computed_offset_targets_recover_after_undo() {
    for formula in [
        "=SUMIF(A3:A4,\">0\",B3)",
        "=LOOKUP(2,A3:A4,B3)",
        "=LET(r,A3:A4,s,B3,SUMIF(r,\">0\",s))",
    ] {
        let mut w = Window::open();
        w.rt.update(|s, _| {
            let p = s.project_mut();
            p.tables[0].sheet = Sheet::default();
            for (at, text) in [
                (Pos::new(0, 2), "1"),
                (Pos::new(0, 3), "2"),
                (Pos::new(1, 2), "10"),
                (Pos::new(1, 3), "=A4*10"),
                (B2, formula),
            ] {
                p.tables[0].sheet.enter(at, text);
            }
            p.recalculate();
        });
        w.rt.frame(FRAME);
        let expected = if formula.contains("LOOKUP") {
            20.0
        } else {
            30.0
        };
        assert_eq!(
            w.rt.state.project().results.value(0, B2),
            Value::Num(expected)
        );
        w.rt.click("table-0-B4");
        w.keys("\u{7f}");
        w.shortcut('z');
        assert_eq!(
            w.rt.state.project().results.value(0, B2),
            Value::Num(expected)
        );
    }
}

#[test]
fn sp1_offset_reads_stay_in_their_table_after_deletion_and_undo() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        for t in &mut p.tables {
            t.sheet = Sheet::default();
        }
        for (at, text) in [
            (Pos::new(0, 1), "1"),
            (B2, "2"),
            (Pos::new(2, 1), "10"),
            (Pos::new(0, 2), "=SUMIF(A2:B2,\">0\",C2)"),
        ] {
            p.tables[0].sheet.enter(at, text);
        }
        p.tables[1].sheet.enter(Pos::new(0, 1), "=10*2");
        p.recalculate();
    });
    w.rt.frame(FRAME);
    let total = |w: &Window| w.rt.state.project().results.value(0, Pos::new(0, 2));
    assert_eq!(total(&w), Value::Num(10.0));
    w.rt.click("table-0-D2");
    w.rt.update(|s, tx| s.act("delete-cols", tx));
    w.rt.frame(FRAME);
    assert_eq!(total(&w), Value::Num(10.0));
    w.shortcut('z');
    assert_eq!(total(&w), Value::Num(10.0));
    w.rt.click("table-0-C4");
    w.keys("=IFNA(LOOKUP(2,A2:B3,C2:C3),0)\n");
    assert_eq!(
        w.rt.state.project().results.value(0, Pos::new(2, 3)),
        Value::Num(0.0)
    );
}

#[test]
fn address_text_functions_follow_edits_renames_rows_undo_and_reopening() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    let a5 = Pos::new(0, 4);
    let value = |w: &Window| w.rt.state.project().results.value(1, a5);
    w.rt.click("table-1-A5");
    w.keys("=FORMULATEXT(Summary::B2)\n");
    assert_eq!(value(&w), Value::text(TOTAL));
    w.rt.click("table-1-B2");
    w.keys("=SUM(Revenue::B2:B3)\n");
    assert_eq!(value(&w), Value::text("=SUM(Revenue::B2:B3)"));
    w.shortcut('z');
    assert_eq!(value(&w), Value::text(TOTAL));
    w.rt.click("table-0-rename");
    w.keys("Net sales\n");
    assert_eq!(value(&w), Value::text("=SUM('Net sales'::B2:B5)"));
    w.rt.click("table-0-B2");
    w.rt.update(|s, tx| s.act("row-above", tx));
    w.rt.frame(FRAME);
    assert_eq!(value(&w), Value::text("=SUM('Net sales'::B3:B6)"));
    w.shortcut('z');
    assert_eq!(value(&w), Value::text("=SUM('Net sales'::B2:B5)"));
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    assert_eq!(value(&w), Value::text("=SUM('Net sales'::B2:B5)"));
}

#[test]
fn dynamic_references_follow_edits_renames_rows_undo_and_reopening() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-1-D5");
    w.keys("=INDIRECT(\"Revenue::B2\")\n");
    let value = |w: &Window| w.rt.state.project().results.value(1, D5);
    assert_eq!(value(&w), Value::Num(4800.0));
    w.rt.click("table-0-B2");
    w.keys("42\n");
    assert_eq!(value(&w), Value::Num(42.0));
    w.shortcut('z');
    assert_eq!(value(&w), Value::Num(4800.0));
    w.rt.click("table-0-rename");
    w.keys("Net sales\n");
    assert_eq!(value(&w), Value::Err(crate::engine::value::ErrorKind::Ref));
    w.shortcut('z');
    w.rt.click("table-0-B2");
    w.rt.update(|s, tx| s.act("row-above", tx));
    w.rt.frame(FRAME);
    assert_eq!(value(&w), Value::Num(0.0));
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(value(&file.open()), Value::Num(0.0));
}

#[test]
fn dynamic_references_are_local_and_keyboard_accessible() {
    let mut w = Window::open();
    w.rt.click("table-1-D5");
    w.rt.click("functions");
    w.keys("indirect");
    assert!(w.rt.accessibility_tree().nodes.iter().any(|(_, node)| {
        node.label()
            .is_some_and(|s| s.contains("text does not follow"))
    }));
    w.keys("\n\"B2\"\n");
    assert_eq!(
        w.rt.state.project().results.value(1, D5),
        Value::Num(12000.0)
    );
    w.rt.click("table-1-C5");
    w.keys("=INDIRECT(\"Revenue::E2\")\n");
    assert_eq!(
        w.rt.state.project().results.display(1, Pos::new(2, 4)),
        "#REF!"
    );
    w.rt.click("table-0-B2");
    w.keys("=INDIRECT(\"Summary::D5\")\n");
    assert_eq!(w.rt.state.project().results.display(1, D5), "#CIRC!");
    for formula in ["=STRASSE::B2", "=INDIRECT(\"STRASSE::B2\")"] {
        let mut w = Window::open();
        w.rt.click("table-0-rename");
        w.keys("Straße\n");
        w.rt.click("table-1-D5");
        w.keys(&format!("{formula}\n"));
        assert_eq!(
            w.rt.state.project().results.value(1, D5),
            Value::Num(4800.0),
            "{formula}"
        );
    }
}

#[test]
fn address_text_functions_are_offered_with_examples_and_inserted_by_keyboard() {
    let mut w = Window::open();
    w.rt.click("table-1-D5");
    w.rt.click("functions");
    w.keys("address");
    let tree = w.rt.accessibility_tree();
    assert!(
        tree.nodes
            .iter()
            .any(|(_, node)| node.label().is_some_and(|s| s.contains("ADDRESS(2, 2)")))
    );
    w.keys("\n2,2\n");
    assert_eq!(
        w.rt.state.project().results.value(1, D5),
        Value::text("$B$2")
    );
    w.rt.click("table-1-D5");
    w.keys("=FORMULATEXT(D5)\n");
    assert_eq!(
        w.rt.state.project().results.value(1, D5),
        Value::text("=FORMULATEXT(D5)")
    );
    w.rt.click("table-1-A5");
    w.rt.click("functions");
    w.keys("formulatext\n");
    w.keys("Revenue::D2\n");
    assert_eq!(
        w.rt.state.project().tables[1].sheet.input(Pos::new(0, 4)),
        "=FORMULATEXT(Revenue::D2)"
    );
    assert!(matches!(
        w.rt.state.project().results.value(1, Pos::new(0, 4)),
        Value::Text(_)
    ));
}

#[test]
fn formula_colors_follow_resolved_ranges_in_both_drafts_and_saved_cells() {
    let mut w = Window::open();
    let t = theme(false, false);
    assert_eq!(
        formulas::Links::new(&w.rt.state, &t).highlights(0),
        [(Rect::new(B2, Pos::new(1, 4)), t.reference(0))]
    );
    w.rt.click("table-1-D5");
    w.keys("=B2+SUM('Revenue'::$C:$C)+Summary::$B$2+Missing::B2+\"A1\"");
    let links = formulas::Links::new(&w.rt.state, &t);
    let colors: Vec<_> = links.editing_chips().map(|h| h.fg.unwrap()).collect();
    assert_eq!(
        colors,
        [t.reference(0), t.reference(1), t.reference(0), t.danger]
    );
    assert_eq!(links.highlights(1), [(Rect::cell(B2), t.reference(0))]);
    assert_eq!(
        links.highlights(0),
        [(Rect::new(Pos::new(2, 0), Pos::new(2, 5)), t.reference(1))]
    );
    w.keys("\x1b");
    assert!(
        formulas::Links::new(&w.rt.state, &t)
            .highlights(0)
            .is_empty()
    );
}

#[test]
fn function_search_keeps_range_picking_inside_the_inserted_call() {
    let mut w = Window::open();
    w.rt.click("table-1-D5");
    w.rt.click("functions");
    w.keys("adds the numbers");
    w.rt.click("function-SUM");
    assert_eq!(w.rt.state.editing, Some(Place::Bar));
    assert_eq!(w.rt.state.input.text, "=SUM()");
    assert_eq!(w.rt.state.input.range(), (5, 5));
    w.drag(w.at("table-0-B2"), w.at("table-0-B5"));
    assert_eq!(w.rt.state.input.text, TOTAL);
    w.keys("\n");
    assert_eq!(w.rt.state.project().tables[1].sheet.input(D5), TOTAL);
    assert_eq!(w.rt.state.project().results.display(1, D5), "$12,000.00");
}

#[test]
fn keyboard_function_search_completes_a_partial_name_inside_an_inline_draft() {
    let mut w = Window::open();
    w.rt.click("table-1-D5");
    w.keys("=1+av");
    w.rt.click("functions");
    w.keys("\n");
    assert_eq!(w.rt.state.editing, Some(Place::Cell));
    assert_eq!(w.rt.state.input.text, "=1+AVERAGE()");
    w.keys("2,6\n");
    assert_eq!(
        w.rt.state.project().tables[1].sheet.input(D5),
        "=1+AVERAGE(2,6)"
    );
}

#[test]
fn cancelling_search_restores_focus_and_preserves_the_original_draft() {
    let mut w = Window::open();
    w.rt.click("formula");
    w.keys("+");
    w.rt.click("functions");
    w.keys("no such function\n");
    assert!(w.rt.state.functions.is_some());
    w.keys("\x1b");
    assert!(w.rt.state.functions.is_none());
    w.keys("3\n");
    assert_eq!(
        w.rt.state.project().tables[1].sheet.input(B2),
        format!("{TOTAL}+3")
    );
}

#[test]
fn arrow_selection_wraps_a_finished_draft_and_keeps_the_caret_in_the_call() {
    let mut w = Window::open();
    w.rt.click("table-1-D5");
    w.keys("=B2+C2");
    w.rt.click("functions");
    w.rt.key(Key::Down.into());
    w.rt.frame(FRAME);
    w.keys("\n");
    assert_eq!(w.rt.state.input.text, "=AVERAGE(B2+C2)");
    w.keys(",10\n");
    assert_eq!(
        w.rt.state.project().tables[1].sheet.input(D5),
        "=AVERAGE(B2+C2,10)"
    );
}

#[test]
fn selecting_a_range_or_text_cell_hides_source_highlights() {
    let mut w = Window::open();
    let t = theme(false, false);
    w.drag(w.at("table-1-B2"), w.at("table-1-D5"));
    assert!(
        formulas::Links::new(&w.rt.state, &t)
            .highlights(0)
            .is_empty()
    );
    w.rt.click("table-1-B2");
    let p = w.rt.state.project_mut();
    p.tables[1].sheet.restyle(Rect::cell(B2), |style| {
        style.format = crate::engine::Format::Text;
    });
    assert!(
        formulas::Links::new(&w.rt.state, &t)
            .highlights(0)
            .is_empty()
    );
}

#[test]
fn spill_engine_results_stay_safe_while_typing_undoing_copying_and_reopening() {
    let cell = |at: &str| {
        let row = at[1..].parse::<u32>().unwrap() - 1;
        Pos::new(u32::from(at.as_bytes()[0] - b'A'), row)
    };
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-B2");
    w.choose("add-table");
    w.rt.frame(FRAME);
    let i = w.rt.state.project().tables.len() - 1;
    let go = |w: &mut Window, at: &str| {
        let at = cell(at);
        w.rt.update(|s, tx| {
            let p = s.project_mut();
            p.selected.clear();
            (p.active, p.far) = ((i, at), None);
            tx.instant();
        });
        w.rt.frame(FRAME);
    };
    let shown = |w: &Window, cells: [&str; 3]| {
        cells.map(|at| w.rt.state.project().results.display(i, cell(at)))
    };
    const LIST: [&str; 3] = ["A2", "A3", "A4"];
    go(&mut w, "A2");
    w.keys("=SEQUENCE(3)\n");
    assert_eq!(shown(&w, LIST), ["1", "2", "3"]);
    // Typing in the way is kept, says so, and one Undo brings the list back.
    w.keys("77\n");
    assert_eq!(shown(&w, LIST), ["#SPILL!", "77", ""]);
    w.shortcut('z');
    assert_eq!(shown(&w, LIST), ["1", "2", "3"]);
    go(&mut w, "A3");
    w.press(Key::Backspace);
    assert_eq!(shown(&w, LIST), ["1", "2", "3"]);
    go(&mut w, "A2");
    w.rt.update(|s, tx| {
        s.project_mut().far = Some(cell("A4"));
        tx.instant();
    });
    w.rt.frame(FRAME);
    w.shortcut('c');
    go(&mut w, "C2");
    w.run("paste-values");
    w.rt.frame(FRAME);
    assert_eq!(shown(&w, ["C2", "C3", "C4"]), ["1", "2", "3"]);
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
    drop(w);
    let w = file.open();
    assert_eq!(shown(&w, LIST), ["1", "2", "3"]);
}
