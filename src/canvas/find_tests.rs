use super::*;

#[test]
fn data_errors_review_mismatched_ranges_do_not_name_an_input() {
    let mut w = Window::open();
    w.agent(
        "create_table",
        serde_json::json!({
            "name": "Invoices", "rows": [
                ["Item", "Quantity", "Price", "Total"],
                ["Sale", "2", "=1+\"wrong\"", ""], ["Sale", "3", "4", ""], ["Sale", "5", "6", ""]
            ]
        }),
    )
    .unwrap();
    for formula in ["=SUM(B1:B4*C2:C4)", "=C2"] {
        let out = w
            .agent(
                "check_formula",
                serde_json::json!({
                    "table": "Invoices", "cell": "D2", "formula": formula
                }),
            )
            .unwrap();
        assert_eq!(out["error"]["code"], "#VALUE!");
        assert!(out["error"].get("source").is_none(), "{formula}");
    }
}

#[test]
fn data_errors_review_scalar_totals_keep_the_fee_source() {
    let mut w = Window::open();
    w.error_tables();
    let out = w
        .agent(
            "check_formula",
            serde_json::json!({
                "table": "Results", "cell": "A1", "formula": "=Inputs::A1+SUM(Revenue::B2:B5)"
            }),
        )
        .unwrap();
    assert_eq!(out["error"]["source"]["name"], "Inputs");
    assert_eq!(out["error"]["source"]["cell"], "A1");
    let out = w
        .agent(
            "check_formula",
            serde_json::json!({
                "table": "Results", "cell": "A1", "formula": "=ROUND(Revenue::A2,Inputs::A1)"
            }),
        )
        .unwrap();
    assert!(out["error"].get("source").is_none());
}

#[test]
fn data_errors_review_resize_preview_does_not_inspect_an_outside_cell() {
    let mut w = Window::open();
    w.error_action("add-table");
    w.agent(
        "create_table",
        serde_json::json!({
            "name": "Next", "rows": [["", ""], ["", "=1/0"]]
        }),
    )
    .unwrap();
    w.go(2, 3, 1);
    w.error_action("inspector");
    let (x, y) = w.at("table-2-resize");
    w.rt.pointer_down(x, y);
    w.rt.frame(FRAME);
    w.rt.pointer_move(x - 208.0, y);
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().tables[2].cols, 2);
    w.rt.pointer_up(x - 208.0, y);
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().active.1.col, 1);
}

#[test]
fn data_errors_review_range_arithmetic_does_not_blame_a_price() {
    let mut w = Window::open();
    w.agent(
        "create_table",
        serde_json::json!({
            "name": "Invoices", "rows": [
                ["Item", "Quantity", "Price", "Total"],
                ["Sale", "2", "=1+\"wrong\"", "=SUM(B:B*C:C)"]
            ]
        }),
    )
    .unwrap();
    let out = w
        .agent(
            "check_formula",
            serde_json::json!({
                "table": "Invoices", "cell": "D2", "formula": "=SUM(B:B*C:C)"
            }),
        )
        .unwrap();
    assert_eq!(out["error"]["code"], "#VALUE!");
    assert!(out["error"].get("source").is_none());
    let out = w
        .agent(
            "check_formula",
            serde_json::json!({
                "table": "Invoices", "cell": "D2", "formula": "=SUM(\"wrong\",C2)"
            }),
        )
        .unwrap();
    assert!(out["error"].get("source").is_none());
}

#[test]
fn data_errors_review_keeps_an_unfinished_chart_range() {
    let mut w = Window::open();
    w.error_tables();
    w.go(0, 1, 1);
    w.error_action("add-chart");
    w.rt.click("chart-edit");
    w.rt.frame(FRAME);
    w.drag(w.at("table-1-A1"), w.at("table-1-B3"));
    let draft = w.rt.state.chart_data;
    assert!(draft.is_some());
    for command in ["next-error", "previous-error"] {
        assert!(!w.rt.state.available(command));
        w.error_action(command);
        assert_eq!(w.rt.state.chart_data, draft);
    }
    w.rt.click("chart-apply");
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().charts[0].table, 1);
}

#[test]
fn data_errors_review_deleted_references_do_not_blame_another_input() {
    let mut w = Window::open();
    w.agent(
        "create_table",
        serde_json::json!({
            "name": "Invoices", "rows": [
                ["Item", "Amount", "Tax", "Total"], ["Sale", "100", "=B2*8%", "=SUM(B2,C2)"]
            ]
        }),
    )
    .unwrap();
    w.go(2, 1, 1);
    w.error_action("delete-cols");
    let formula = w.input(2, 2, 1).to_owned();
    assert_eq!(formula, "=SUM(#REF!,B2)");
    let out = w
        .agent(
            "check_formula",
            serde_json::json!({
                "table": "Invoices", "cell": "C2", "formula": formula
            }),
        )
        .unwrap();
    assert_eq!(out["error"]["code"], "#REF!");
    assert!(out["error"].get("source").is_none());
    let p = w.rt.state.project();
    assert!(
        p.results
            .error_source(
                &p.tables,
                2,
                Pos::new(2, 1),
                crate::engine::value::ErrorKind::Ref
            )
            .is_none()
    );
    w.error_tables();
    let out = w
        .agent(
            "check_formula",
            serde_json::json!({
                "table": "Results", "cell": "A1", "formula": "=1/0+Inputs::A1"
            }),
        )
        .unwrap();
    assert!(out["error"].get("source").is_none());
}

impl Window {
    fn error_action(&mut self, id: &str) {
        self.rt.update(|s, tx| s.act(id, tx));
        self.rt.frame(FRAME);
    }

    fn error_tables(&mut self) {
        for (name, rows) in [
            ("Inputs", vec![vec!["=1/0"], vec!["=1+"]]),
            (
                "Results",
                vec![vec!["=Inputs::A1*2"], vec!["=IFERROR(Inputs::A1,0)+1/0"]],
            ),
        ] {
            self.agent(
                "create_table",
                serde_json::json!({
                    "name": name, "header_row": false, "rows": rows
                }),
            )
            .unwrap();
        }
    }
}

#[test]
fn data_errors_navigation_wraps_and_skips_hidden_cells() {
    let mut w = Window::open();
    w.error_tables();
    w.go(0, 0, 0);
    for (command, expected) in [
        ("next-error", (2, "A1")),
        ("next-error", (2, "A2")),
        ("next-error", (3, "A1")),
        ("previous-error", (2, "A2")),
    ] {
        w.error_action(command);
        assert_eq!(w.at_cell(), (expected.0, expected.1.into()));
    }
    w.rt.update(|s, _| {
        s.project_mut().tables[2].hidden_rows.insert(1);
    });
    w.go(2, 0, 0);
    w.error_action("next-error");
    assert_eq!(w.at_cell(), (3, "A1".into()));
    w.error_action("previous-error");
    assert_eq!(w.at_cell(), (2, "A1".into()));
    w.error_action("previous-error");
    assert_eq!(w.at_cell(), (3, "A2".into()));
}

#[test]
fn data_errors_inspector_and_agent_share_explanations_and_source_navigation() {
    let mut w = Window::open();
    w.error_tables();
    w.go(3, 0, 0);
    w.error_action("inspector");
    let out = w
        .agent(
            "check_formula",
            serde_json::json!({
                "table": "Results", "cell": "A1", "formula": "=Inputs::A1*2"
            }),
        )
        .unwrap();
    assert_eq!(out["error"]["explanation"], "This formula divides by zero.");
    assert!(
        w.rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, n)| { n.label() == out["error"]["explanation"].as_str() })
    );
    assert_eq!(out["error"]["source"]["name"], "Inputs");
    assert_eq!(out["error"]["source"]["cell"], "A1");
    assert!(w.rt.accessibility_action("error-source", rune::a11y::Action::Click, None));
    w.rt.frame(FRAME);
    assert_eq!(w.at_cell(), (2, "A1".into()));
    w.go(3, 0, 0);
    w.rt.update(|_, tx| tx.focus("error-source", true));
    w.press(Key::Enter);
    assert_eq!(w.at_cell(), (2, "A1".into()));
    w.go(3, 0, 1);
    let p = w.rt.state.project();
    assert!(
        p.results
            .error_source(
                &p.tables,
                3,
                Pos::new(0, 1),
                crate::engine::value::ErrorKind::Div0
            )
            .is_none()
    );
}

#[test]
fn data_errors_update_after_edit_undo_and_reopening() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.error_tables();
    w.go(2, 0, 0);
    w.keys("2\n");
    assert_eq!(w.rt.state.project().results.errors().count(), 2);
    w.shortcut('z');
    assert_eq!(w.rt.state.project().results.errors().count(), 4);
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    w.go(0, 0, 0);
    w.error_action("next-error");
    assert_eq!(w.at_cell(), (2, "A1".into()));
}

#[test]
fn data_errors_navigation_leaves_typing_and_drags_alone() {
    let mut w = Window::open();
    w.error_tables();
    w.go(3, 0, 0);
    w.keys("=1+");
    assert!(!w.rt.state.available("next-error"));
    w.rt.update(|s, tx| s.act("next-error", tx));
    assert_eq!(w.rt.state.input.text, "=1+");
    assert!(w.rt.state.editing.is_some());
    w.press(Key::Escape);
    w.rt.update(|s, tx| {
        s.pressing = true;
        s.act("previous-error", tx);
        s.pressing = false;
    });
    assert_eq!(w.at_cell(), (3, "A1".into()));
}

impl Window {
    fn count(&self) -> bool {
        self.rt.find("find-count").is_some()
    }

    fn at_cell(&self) -> (usize, String) {
        let (table, at) = self.rt.state.project().active;
        (table, at.to_string())
    }

    pub(super) fn input(&self, table: usize, col: u32, row: u32) -> &str {
        self.rt.state.project().tables[table]
            .sheet
            .input(Pos::new(col, row))
    }
}

#[test]
fn find_in_notes_wraps_visible_notes_and_leaves_cell_search_and_history_alone() {
    let mut w = Window::open();
    w.rt.set_system_screen_reader(true);
    let blank = Pos::new(2, 1);
    let long = format!("{}Check Été\nbefore filing", "İ".repeat(160));
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].sheet.set_note(B2, Some(&long));
        p.tables[0].sheet.set_note(D5, Some("Check hidden"));
        p.tables[0].hidden_rows.insert(D5.row);
        p.tables[1].sheet.enter(blank, "");
        p.tables[1].sheet.set_note(blank, Some("CHECK tax"));
        p.tables[1].locked = true;
        p.recalculate();
    });
    w.go(0, 0, 0);
    w.shortcut('f');
    w.keys("costs\n");
    assert_eq!(w.at_cell(), (0, "C1".into()));
    w.press(Key::Escape);
    let undo = w.rt.state.history.last();
    let runs = w.rt.state.project().results.runs;
    w.shortcut('k');
    w.keys("find in notes\n");
    assert!(w.rt.find("find-replacing").is_none());
    assert!(w.rt.find("replace-all").is_none());
    w.press(Key::Enter);
    assert_eq!(w.at_cell(), (0, "B2".into()));
    w.keys("check\n");
    let preview = |w: &mut Window| {
        let tree = w.rt.accessibility_tree();
        tree.nodes
            .iter()
            .find(|(_, n)| n.author_id() == Some("find-note-preview"))
            .unwrap()
            .1
            .label()
            .unwrap()
            .to_owned()
    };
    let message = preview(&mut w);
    assert!(message.contains("Check Été before filing"), "{message}");
    assert!(message.chars().count() < 130);
    w.shortcut('g');
    assert_eq!(w.at_cell(), (1, "C2".into()));
    assert!(preview(&mut w).contains("CHECK tax"));
    assert!(
        w.rt.take_announcements()
            .iter()
            .any(|(m, _)| m.contains("CHECK tax"))
    );
    w.press(Key::Enter);
    assert_eq!(w.at_cell(), (0, "B2".into()));
    w.rt.click("find-prev");
    w.rt.frame(FRAME);
    assert_eq!(w.at_cell(), (1, "C2".into()));
    w.press(Key::Escape);
    assert!(w.rt.find("find-note-preview").is_none());
    assert!(w.rt.state.notices.recent.iter().all(|m| !m.contains("tax")));
    assert_eq!(w.rt.state.project().results.runs, runs);
    assert_eq!(w.rt.state.history.last(), undo);
    assert_eq!(w.table(0).sheet.note(B2), Some(long.as_str()));
    w.shortcut('g');
    assert_eq!(w.at_cell(), (1, "A3".into()));
}

#[test]
fn find_notes_does_not_match_cell_input_or_filtered_notes_or_commit_a_draft() {
    let mut w = Window::open();
    w.go(0, 0, 1);
    w.rt.update(|s, tx| {
        s.project_mut().tables[0]
            .sheet
            .set_note(Pos::new(0, 2), Some("Sales"));
        s.command("filter:0:1", tx);
    });
    assert!(!w.table(0).row_visible(2));
    w.choose("find-notes");
    w.keys("Sales\n");
    assert_eq!(w.at_cell(), (0, "A2".into()));
    assert!(w.rt.accessibility_tree().nodes.iter().any(|(_, n)| {
        n.author_id() == Some("find-count") && n.label() == Some("No matches found.")
    }));
    w.press(Key::Escape);
    w.keys("Draft");
    assert!(!w.enabled("find-notes"));
    w.rt.update(|s, tx| s.act("find-notes", tx));
    assert_eq!(w.rt.state.input.text, "Draft");
    assert_eq!(w.input(0, 0, 1), "Online");
    assert!(!w.rt.state.find.visible);
}

#[test]
fn find_includes_unstored_spill_results_once_in_visible_reading_order() {
    let mut w = Window::open();
    let i = w.with_table(
        "Batches",
        &[
            ["Name", "First", "Second"],
            ["A", "=SEQUENCE(4,2,871)", ""],
            ["B", "", ""],
            ["C", "", ""],
            ["D", "", ""],
        ],
    );
    w.rt.update(|s, _| {
        let t = &mut s.project_mut().tables[i];
        t.sheet.set_note(Pos::new(2, 1), Some("Reference"));
        t.hidden_rows.insert(3);
    });
    let child = Pos::new(2, 2);
    assert!(w.table(i).sheet.cell(child).is_none());
    assert_eq!(w.rt.state.project().results.display(i, child), "874");
    w.go(i, 0, 0);
    w.shortcut('f');
    w.keys("87");
    for expected in ["B2", "C2", "B3", "C3", "B5", "C5", "B2"] {
        w.press(Key::Enter);
        assert_eq!(w.at_cell(), (i, expected.into()));
    }
    w.rt.click("find-prev");
    w.rt.frame(FRAME);
    assert_eq!(w.at_cell(), (i, "C5".into()));
    w.press(Key::Escape);
    w.rt.frame(FRAME);
    assert!(!w.rt.state.find.visible);
    w.choose("find-notes");
    w.keys("874\n");
    assert_eq!(w.at_cell(), (i, "C5".into()));
}

#[test]
fn find_and_replace_skips_generated_results_but_replaces_typed_peers() {
    let mut w = Window::open();
    let i = w.with_table(
        "Codes",
        &[
            ["Typed", "Generated"],
            ["", "=SEQUENCE(2,1,870)"],
            ["871", ""],
        ],
    );
    w.go(i, 1, 1);
    w.choose("find-replace");
    w.keys("871\n");
    assert_eq!(w.at_cell(), (i, "A3".into()));
    w.press(Key::Enter);
    assert_eq!(w.at_cell(), (i, "B3".into()));
    w.rt.click("find-replacement");
    w.keys("900");
    w.rt.click("replace-all");
    w.rt.frame(FRAME);
    assert_eq!(w.input(i, 0, 2), "900");
    assert_eq!(w.input(i, 1, 2), "");
    assert_eq!(
        w.rt.state.project().results.display(i, Pos::new(1, 2)),
        "871"
    );
    assert!(w.rt.state.said.as_ref().unwrap().message.contains("Left 1"));
    w.shortcut('z');
    assert_eq!(w.input(i, 0, 2), "871");
}

#[test]
fn find_goes_through_every_table_in_order_and_round_again() {
    let mut w = Window::open();
    w.rt.click("table-0-D2");
    w.shortcut('f');
    // Costs is a heading in the first table and a row in the second.
    w.keys("costs\n");
    assert_eq!(w.at_cell(), (1, "A3".into()));
    assert!(w.count());
    w.keys("\n");
    assert_eq!(w.at_cell(), (0, "C1".into()));
    w.rt.click("find-prev");
    w.rt.frame(FRAME);
    assert_eq!(w.at_cell(), (1, "A3".into()));
    // It also finds what a format shows, and skips rows a filter hides.
    w.press(Key::Escape);
    w.rt.update(|s, tx| {
        s.project_mut().active = (0, Pos::new(0, 1));
        s.command("filter:0:1", tx);
    });
    w.shortcut('f');
    w.keys("$1,650.00\n");
    assert_eq!(w.at_cell(), (0, "A2".into()));
    w.press(Key::Escape);
    w.rt.update(|s, tx| s.command("filter-clear", tx));
    w.shortcut('g');
    assert_eq!(w.at_cell(), (0, "C3".into()));
}

#[test]
fn replacing_changes_typed_text_only_and_all_of_it_is_one_undo() {
    let mut w = Window::open();
    w.rt.click("table-0-A1");
    w.rt.update(|s, tx| s.act("find-replace", tx));
    w.rt.frame(FRAME);
    w.keys("sales\n");
    assert_eq!(w.at_cell(), (0, "B1".into()));
    w.rt.click("find-replacement");
    w.keys("Income");
    w.rt.click("replace-one");
    w.rt.frame(FRAME);
    assert_eq!(
        (w.input(0, 1, 0), w.at_cell()),
        ("Income", (1, "A4".into()))
    );
    w.rt.click("replace-all");
    w.rt.frame(FRAME);
    assert_eq!(
        (w.input(1, 0, 3), w.input(1, 0, 4)),
        ("Avg. Income", "Peak Income")
    );
    assert!(!w.rt.state.find.visible);
    let said = |w: &Window| w.rt.state.said.as_ref().unwrap().message.clone();
    assert_eq!(said(&w), "Replaced text in 2 cells.");
    w.rt.update(|s, tx| s.act("undo", tx));
    assert_eq!(
        (w.input(1, 0, 3), w.input(1, 0, 4)),
        ("Avg. sales", "Peak sales")
    );
    assert_eq!(w.input(0, 1, 0), "Income");

    // A formula keeps its text, and a number keeps its format.
    w.rt.update(|s, tx| s.act("find-replace", tx));
    w.rt.frame(FRAME);
    w.keys("00");
    w.rt.click("find-replacement");
    w.keys("50");
    w.rt.click("replace-all");
    w.rt.frame(FRAME);
    assert_eq!(w.input(0, 1, 1), "$4850");
    let p = w.rt.state.project();
    assert_eq!(p.results.display(0, Pos::new(1, 1)), "$4,850.00");
    assert_eq!(w.input(1, 1, 1), TOTAL);
    assert!(said(&w).contains("where a formula, format or pivot table makes the text"));

    w.rt.update(|s, tx| s.act("find-replace", tx));
    w.rt.frame(FRAME);
    w.keys("nowhere");
    w.rt.click("replace-all");
    w.rt.frame(FRAME);
    assert!(w.rt.state.find.visible && w.count());
    assert_eq!(w.input(0, 1, 1), "$4850");
}

#[test]
fn replacing_a_new_query_can_visit_a_cell_completed_by_the_previous_query() {
    for navigate in [false, true] {
        let mut w = Window::open();
        w.go(0, 0, 1);
        w.choose("find-replace");
        w.keys("Online\n");
        w.rt.click("find-replacement");
        w.keys("Online pending");
        for _ in 0..2 {
            w.rt.click("replace-one");
            w.rt.frame(FRAME);
            assert_eq!(w.input(0, 0, 1), "Online pending");
        }

        w.rt.click("find-query");
        w.shortcut('a');
        w.keys("pending");
        if navigate {
            w.press(Key::Enter);
            assert_eq!(w.at_cell(), (0, "A2".into()));
        }
        w.rt.click("find-replacement");
        w.shortcut('a');
        w.keys("paid");
        w.rt.click(if navigate {
            "replace-one"
        } else {
            "replace-all"
        });
        w.rt.frame(FRAME);
        assert_eq!(w.input(0, 0, 1), "Online paid", "navigate={navigate}");
        if navigate {
            w.press(Key::Escape);
        }
        w.shortcut('z');
        assert_eq!(w.input(0, 0, 1), "Online pending");
        w.shortcut('z');
        assert_eq!(w.input(0, 0, 1), "Online");
    }
}

#[test]
fn replacing_goes_on_from_a_row_that_a_filter_then_hides() {
    let mut w = Window::open();
    w.rt.update(|s, tx| {
        let p = s.project_mut();
        for (row, input) in ["Status", "Tea", "Tea", "Tea", "Milk"]
            .into_iter()
            .enumerate()
        {
            p.tables[0].sheet.enter(Pos::new(0, row as u32), input);
        }
        p.recalculate();
        p.active = (0, Pos::new(0, 1));
        s.command("filter:0:1", tx);
        s.project_mut().active = (0, Pos::new(0, 2));
        s.act("find-replace", tx);
    });
    w.rt.frame(FRAME);
    w.keys("tea\n");
    assert_eq!(w.at_cell(), (0, "A3".into()));
    w.rt.click("find-replacement");
    w.keys("Coffee");
    w.rt.click("replace-one");
    w.rt.frame(FRAME);
    assert_eq!(
        (w.input(0, 0, 2), w.at_cell()),
        ("Coffee", (0, "A4".into()))
    );
}
