use super::*;

#[test]
fn fb5_split_trims_comma_spaces_so_duplicate_rows_match() {
    let mut w = Window::open();
    let i = w.with_table(
        "Names",
        &[["Name", "ID"], ["Lee, Jo", "X"], ["Lee,Jo", "X"]],
    );
    w.go(i, 0, 1);
    w.choose("split-column");
    w.rt.click("split-apply");
    let p = w.rt.state.project();
    assert_eq!(p.results.value(i, B2), Value::text("Jo"));
    assert_eq!(p.results.value(i, Pos::new(1, 2)), Value::text("Jo"));
    w.choose("delete-duplicates");
    assert!(duplicate_preview(&mut w).starts_with("1 duplicate row"));
    w.rt.click("duplicates-delete");
    w.rt.frame(FRAME);
    assert_eq!(w.table(i).rows, 2);
    assert_eq!(w.table(i).sheet.input(Pos::new(2, 1)), "X");
}

#[test]
fn fb5_split_headings_and_trim_choice_use_keyboard_voiceover_undo_and_reopen() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    let i = w.with_table(
        "Names",
        &[
            ["Full Name", "Code"],
            ["Lee, Jo", "'007"],
            ["Doe, Bo", "'008"],
        ],
    );
    w.rt.update(|s, _| {
        s.project_mut().tables[i]
            .sheet
            .set_note(Pos::new(0, 1), Some("Keep this note"))
    });
    w.go(i, 0, 1);
    let before = w.table(i).clone();
    w.choose("split-column");
    assert!(w.rt.find("split-heading-0").is_some());
    for (n, label) in [(0, "Last Name"), (1, "First Name")] {
        w.rt.update(|_, tx| tx.focus(format!("split-heading-{n}"), true));
        w.rt.frame(FRAME);
        w.shortcut('a');
        w.keys(label);
    }
    w.rt.click("split-space");
    w.rt.click("split-comma");
    assert!(w.rt.accessibility_action("split-trim", rune::a11y::Action::Click, None));
    w.rt.frame(FRAME);
    w.rt.click("split-apply");
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    assert_eq!(p.tables[i].sheet.input(Pos::new(0, 0)), "Last Name");
    assert_eq!(p.tables[i].sheet.input(Pos::new(1, 0)), "First Name");
    assert_eq!(p.results.value(i, B2), Value::text(" Jo"));
    assert_eq!(p.results.value(i, Pos::new(2, 1)), Value::text("007"));
    assert_eq!(
        p.tables[i].sheet.note(Pos::new(0, 1)),
        Some("Keep this note")
    );
    assert!(p.tables[i].sheet.note(B2).is_none());
    w.shortcut('z');
    assert!(before.same(w.table(i)));
    w.act("redo");
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let w = file.open();
    assert_eq!(w.table(i).sheet.input(Pos::new(1, 0)), "First Name");
    assert_eq!(
        w.rt.state.project().results.value(i, B2),
        Value::text(" Jo")
    );
}
use crate::engine::Value;

const A2: Pos = Pos::new(0, 1);

#[test]
fn empty_rows_preview_keeps_notes_hidden_ids_footer_and_a_saved_undo() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    duplicate_table(
        &mut w,
        serde_json::json!([
            ["Name", "ID"],
            ["A", 1],
            [null, null],
            [null, null],
            [null, 7],
            [null, null],
            [null, null],
            ["Total", "=SUM(B2:B7)"]
        ]),
        true,
    );
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[2];
        t.hidden_rows.insert(5);
        t.hidden_cols.insert(1);
        t.sheet.set_note(Pos::new(0, 3), Some("Keep this row."));
        t.sheet
            .restyle(Rect::cell(Pos::new(0, 6)), |style| style.bold = true);
        p.recalculate();
    });
    w.run("empty-rows");
    split_message(&mut w, "2 empty rows can be deleted.");
    assert_eq!(w.rt.state.project().tables[2].rows, 8);
    for _ in 0..4 {
        let tree = w.rt.accessibility_tree();
        if tree
            .nodes
            .iter()
            .any(|(id, n)| *id == tree.focus && n.label() == Some("Delete Rows"))
        {
            break;
        }
        w.press(Key::Tab);
    }
    w.press(Key::Enter);
    let p = w.rt.state.project();
    let t = &p.tables[2];
    assert_eq!(
        (t.rows, t.cols, t.footer, t.sheet.header),
        (6, 2, true, true)
    );
    assert_eq!(t.sheet.note(Pos::new(0, 2)), Some("Keep this row."));
    assert_eq!(t.hidden_rows, BTreeSet::from([4]));
    assert_eq!(p.results.value(2, Pos::new(1, 3)), Value::Num(7.0));
    assert_eq!(p.results.value(2, Pos::new(1, 5)), Value::Num(8.0));
    assert!(
        w.rt.state
            .said
            .as_ref()
            .unwrap()
            .message
            .starts_with("2 empty rows deleted")
    );
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[2].rows, 8);
    assert!(
        w.rt.state.project().tables[2]
            .sheet
            .style(Pos::new(0, 6))
            .bold
    );
    w.run("redo");
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(file.open().rt.state.project().tables[2].rows, 6);
}

#[test]
fn fb5_cleared_split_headings_are_empty_and_do_not_count() {
    let mut w = Window::open();
    let i = w.with_table("Names", &[["Name"], ["Lee, Jo"]]);
    w.go(i, 0, 1);
    w.choose("split-column");
    w.rt.update(|_, tx| tx.focus("split-heading-1", true));
    w.rt.frame(FRAME);
    w.shortcut('a');
    w.press(Key::Backspace);
    w.rt.click("split-apply");
    w.rt.frame(FRAME);
    w.go(i, 1, 0);
    w.rt.update(|s, _| s.project_mut().far = Some(B2));
    assert_eq!(w.rt.state.project().summary().filled, 1);
    assert!(w.table(i).sheet.input(Pos::new(1, 0)).is_empty());
}

#[test]
fn fb5_split_leaves_text_in_number_controls_unchanged() {
    let mut w = Window::open();
    let i = w.with_table("Names", &[["Name"], ["Lee, Jo"], ["1"]]);
    w.go(i, 0, 2);
    w.choose("stepper");
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[i].sheet.enter(Pos::new(0, 2), "TBD, pending");
        p.recalculate();
    });
    w.go(i, 0, 1);
    w.choose("split-column");
    w.rt.click("split-apply");
    w.rt.frame(FRAME);
    assert_eq!(w.table(i).sheet.input(Pos::new(0, 2)), "TBD, pending");
    assert!(w.table(i).sheet.style(Pos::new(0, 2)).control.is_some());
    assert!(w.table(i).sheet.input(Pos::new(1, 2)).is_empty());
}

#[test]
fn empty_rows_keeps_one_visible_body_row_and_a_one_row_table() {
    let mut w = Window::open();
    duplicate_table(
        &mut w,
        serde_json::json!([["Value"], [null], [null], [null], [null]]),
        true,
    );
    w.run("empty-rows");
    split_message(&mut w, "2 empty rows can be deleted.");
    w.rt.click("duplicates-delete");
    assert_eq!(
        (
            w.rt.state.project().tables[2].rows,
            w.rt.state.project().tables[2].footer
        ),
        (3, true)
    );
    w.run("empty-rows");
    split_message(&mut w, "0 empty rows can be deleted.");
    w.rt.click("duplicates-cancel");
    let mut w = Window::open();
    duplicate_table(&mut w, serde_json::json!([["Value"], [null]]), false);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[2].sheet.header = false;
        p.tables[2].sheet.enter(Pos::new(0, 0), "");
        p.tables[2].rows = 1;
        p.active = (2, Pos::new(0, 0));
        p.far = None;
        p.recalculate();
    });
    w.run("empty-rows");
    split_message(&mut w, "0 empty rows can be deleted.");
    w.rt.click("duplicates-delete");
    assert_eq!(w.rt.state.project().tables[2].rows, 1);
}

#[test]
fn empty_rows_pending_table_cuts_do_not_change_a_summarys_formulas() {
    for opened in [false, true] {
        let mut w = Window::open();
        w.drag(w.at("table-0-A3"), w.at("table-0-D3"));
        w.press(Key::Backspace);
        assert_eq!(
            w.rt.state.project().results.value(1, B2),
            Value::Num(8800.0)
        );
        if opened {
            w.run("empty-rows");
        }
        w.rt.update(|s, tx| {
            s.project_mut().selected = vec![1];
            tx.blur();
        });
        w.shortcut('x');
        assert_eq!(w.rt.state.project().tables.len(), 1);
        assert!(w.rt.state.table_clip.is_some());
        w.rt.update(|s, tx| s.jump_table(0, tx));
        if !opened {
            w.run("empty-rows");
        }
        if w.rt.state.duplicates.is_some() {
            w.rt.click("duplicates-delete");
        }
        assert_eq!(w.rt.state.project().tables[0].rows, 6);
        assert!(w.rt.state.notice.as_ref().unwrap().contains("copy a cell"));
        w.shortcut('v');
        assert_eq!(w.rt.state.project().tables.len(), 2);
        assert_eq!(
            w.rt.state.project().results.value(1, B2),
            Value::Num(8800.0)
        );
    }
}

#[test]
fn empty_rows_table_copies_are_cleared_after_undo_or_redo_before_removal() {
    for stage in ["undo-paste", "redo-paste", "undo-cut"] {
        let mut w = Window::open();
        w.drag(w.at("table-0-A3"), w.at("table-0-D3"));
        w.press(Key::Backspace);
        w.rt.update(|s, tx| {
            s.project_mut().selected = vec![1];
            tx.blur();
        });
        w.shortcut('x');
        if stage == "undo-cut" {
            w.shortcut('z');
        } else {
            w.shortcut('v');
            w.shortcut('z');
            if stage == "redo-paste" {
                w.run("redo");
            }
        }
        w.rt.update(|s, tx| s.jump_table(0, tx));
        w.run("empty-rows");
        if w.rt.state.duplicates.is_some() {
            w.rt.click("duplicates-delete");
        }
        assert_eq!(w.rt.state.project().tables[0].rows, 6, "{stage}");
        if w.rt.state.project().tables.len() == 1 {
            w.shortcut('v');
        }
        assert_eq!(
            w.rt.state.project().results.value(1, B2),
            Value::Num(8800.0)
        );
        w.rt.click("table-0-A2");
        w.shortcut('c');
        assert!(w.rt.state.table_clip.is_none());
        w.run("empty-rows");
        w.rt.click("duplicates-delete");
        assert_eq!(w.rt.state.project().tables[0].rows, 5);
        assert_eq!(
            w.rt.state.project().results.value(1, B2),
            Value::Num(8800.0)
        );
    }
}

#[test]
fn empty_rows_cancel_stale_previews_formulas_cuts_and_pivots_keep_data() {
    let mut w = Window::open();
    duplicate_table(
        &mut w,
        serde_json::json!([["Value"], ["=\"\""], [null], [null]]),
        false,
    );
    w.rt.update(|s, _| {
        s.project_mut().tables[2]
            .sheet
            .set_note(Pos::new(0, 2), Some("Keep."))
    });
    w.run("empty-rows");
    split_message(&mut w, "1 empty row can be deleted.");
    w.rt.click("duplicates-cancel");
    assert_eq!(w.rt.state.project().tables[2].rows, 4);
    w.run("empty-rows");
    w.rt.update(|s, _| {
        s.project_mut().tables[2].sheet.enter(Pos::new(0, 3), "New");
        s.project_mut().recalculate();
    });
    w.rt.click("duplicates-delete");
    assert!(w.rt.state.notice.is_some());
    assert_eq!(w.rt.state.project().tables[2].rows, 4);
    assert_eq!(w.rt.state.project().tables[2].sheet.input(A2), "=\"\"");
    assert_eq!(
        w.rt.state.project().tables[2].sheet.note(Pos::new(0, 2)),
        Some("Keep.")
    );
    w.shortcut('x');
    w.run("empty-rows");
    assert!(
        w.rt.state.duplicates.is_none()
            && w.rt
                .state
                .notice
                .as_ref()
                .unwrap()
                .contains("Finish the cut-and-paste")
    );
    let mut w = Window::open();
    w.run("add-pivot");
    w.rt.update(|s, tx| s.jump_table(2, tx));
    w.rt.frame(FRAME);
    assert!(!w.rt.state.available("empty-rows"));
    w.run("empty-rows");
    assert!(w.rt.state.notice.is_some() && w.rt.state.duplicates.is_none());
}

#[test]
fn clean_text_trim_keeps_formulas_styles_notes_headers_and_a_saved_undo() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    duplicate_table(
        &mut w,
        serde_json::json!([
            ["  Header  ", "Amount"],
            ["  Ada   Lovelace  ", "=UPPER(\"keep\")"],
            ["  Hidden   Row  ", 11],
            ["  Grace  Hopper  ", 12],
            ["  Footer  ", "=SUM(B3:B4)"]
        ]),
        true,
    );
    w.rt.update(|s, _| {
        let t = &mut s.project_mut().tables[2];
        t.hidden_rows.insert(2);
        t.sheet.set_note(A2, Some("Keep this note."));
        t.sheet.restyle(Rect::cell(A2), |style| style.bold = true);
    });
    w.drag(w.at("table-2-A1"), w.at("table-2-B5"));
    w.run("trim-text");
    let t = &w.rt.state.project().tables[2];
    assert_eq!(t.sheet.input(A2), "Ada Lovelace");
    assert_eq!(t.sheet.input(Pos::new(0, 3)), "Grace Hopper");
    assert_eq!(t.sheet.input(Pos::new(0, 2)), "  Hidden   Row  ");
    assert_eq!(t.sheet.input(Pos::new(0, 0)), "  Header  ");
    assert_eq!(t.sheet.input(Pos::new(0, 4)), "  Footer  ");
    assert_eq!(t.sheet.input(B2), "=UPPER(\"keep\")");
    assert!(t.sheet.style(A2).bold && t.sheet.note(A2) == Some("Keep this note."));
    assert!(
        w.rt.state
            .said
            .as_ref()
            .unwrap()
            .message
            .contains("2 text cells changed. 1 formula cell skipped")
    );
    w.shortcut('z');
    assert_eq!(
        w.rt.state.project().tables[2].sheet.input(A2),
        "  Ada   Lovelace  "
    );
    w.run("redo");
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(
        file.open().rt.state.project().tables[2].sheet.input(A2),
        "Ada Lovelace"
    );
}

#[test]
fn clean_text_case_keeps_codes_unicode_formula_like_text_and_noop_undo() {
    for (command, original, name, literal) in [
        (
            "upper-text",
            "éMILE o’BRIEN-ßMITH",
            "ÉMILE O’BRIEN-SSMITH",
            "=\"LITERAL\"",
        ),
        (
            "lower-text",
            "éMILE o’BRIEN-ßMITH",
            "émile o’brien-ßmith",
            "=\"literal\"",
        ),
        (
            "title-text",
            "éMILE o’BRIEN-sMITH",
            "Émile O’Brien-Smith",
            "=\"Literal\"",
        ),
    ] {
        let mut w = Window::open();
        duplicate_table(
            &mut w,
            serde_json::json!([
                ["Text", "Other"],
                [original, "=LOWER(\"KEPT\")"],
                ["' 00501  ", true],
                ["Unused", 12]
            ]),
            false,
        );
        w.rt.update(|s, _| {
            let p = s.project_mut();
            let at = Pos::new(0, 3);
            p.tables[2]
                .sheet
                .restyle(Rect::cell(at), |style| style.format = Format::Text);
            p.tables[2].sheet.enter(at, "=\"LiTeRaL\"");
            p.recalculate();
        });
        w.drag(w.at("table-2-A2"), w.at("table-2-B4"));
        w.run(command);
        let p = w.rt.state.project();
        assert_eq!(p.results.value(2, A2), Value::text(name));
        assert_eq!(p.results.value(2, Pos::new(0, 2)), Value::text(" 00501  "));
        assert_eq!(p.results.value(2, Pos::new(0, 3)), Value::text(literal));
        assert_eq!(p.tables[2].sheet.input(B2), "=LOWER(\"KEPT\")");
        w.run(command);
        assert!(
            w.rt.state
                .said
                .as_ref()
                .unwrap()
                .message
                .starts_with("0 text cells changed")
        );
        w.shortcut('z');
        assert_eq!(w.rt.state.project().tables[2].sheet.input(A2), original);
    }
}

#[test]
fn clean_text_trim_keeps_line_breaks_tabs_and_header_columns() {
    let mut w = Window::open();
    duplicate_table(
        &mut w,
        serde_json::json!([
            ["ID", "Body"],
            ["  ID  ", "  first   line\n second   line  "],
            ["  ID2  ", "  a\t\tb  "]
        ]),
        false,
    );
    w.run("header-col");
    w.drag(w.at("table-2-A2"), w.at("table-2-B3"));
    w.run("trim-text");
    let p = w.rt.state.project();
    assert_eq!(p.tables[2].sheet.input(A2), "  ID  ");
    assert_eq!(
        p.results.value(2, B2),
        Value::text("first line\n second line")
    );
    assert_eq!(p.results.value(2, Pos::new(1, 2)), Value::text("a\t\tb"));
}

#[test]
fn clean_text_keeps_a_wrapped_selection_in_view_after_trimming() {
    let mut w = Window::open();
    let before = "alpha                 beta                 gamma                 delta";
    let mut rows = vec![serde_json::json!(["Text"])];
    rows.extend((0..80).map(|_| serde_json::json!([before])));
    duplicate_table(&mut w, serde_json::json!(rows), false);
    let last = Pos::new(0, 80);
    w.rt.update(|s, tx| {
        let p = s.project_mut();
        p.tables[2]
            .sheet
            .restyle(Rect::new(A2, last), |style| style.wrap = true);
        p.active = (2, last);
        p.far = Some(A2);
        p.recalculate();
        s.keep_in_view(2, last);
        tx.instant();
    });
    w.rt.frame(FRAME);
    assert!(w.rt.find("table-2-A81").is_some());
    w.run("trim-text");
    assert_eq!(
        w.rt.state.project().results.value(2, last),
        Value::text("alpha beta gamma delta")
    );
    assert!(w.rt.find("table-2-A81").is_some());
}

#[test]
fn clean_text_keeps_stepper_controls_in_a_mixed_selection() {
    let mut w = Window::open();
    duplicate_table(
        &mut w,
        serde_json::json!([["Quantity", "Name"], ["TBD", "aDA"], ["=1+2", "gRACE"]]),
        false,
    );
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.active = (2, A2);
        p.far = None;
        p.selected.clear();
    });
    w.run("stepper");
    assert!(
        w.rt.state.project().tables[2]
            .sheet
            .style(A2)
            .control
            .is_some()
    );
    w.drag(w.at("table-2-A2"), w.at("table-2-B3"));
    w.run("title-text");
    let p = w.rt.state.project();
    assert_eq!(p.tables[2].sheet.input(A2), "TBD");
    assert!(p.tables[2].sheet.style(A2).control.is_some());
    assert_eq!(p.results.value(2, B2), Value::text("Ada"));
    assert_eq!(p.results.value(2, Pos::new(1, 2)), Value::text("Grace"));
    assert_eq!(p.tables[2].sheet.input(Pos::new(0, 2)), "=1+2");
    assert!(
        w.rt.state
            .said
            .as_ref()
            .unwrap()
            .message
            .contains("2 text cells changed. 1 formula cell skipped")
    );
}

#[test]
fn clean_text_waiting_cuts_and_pivots_are_refused() {
    let mut w = Window::open();
    duplicate_table(&mut w, serde_json::json!([["Text"], [" Mixed "]]), false);
    w.shortcut('x');
    w.run("upper-text");
    assert!(w.rt.state.clip.is_some());
    assert!(
        w.rt.state
            .notice
            .as_ref()
            .unwrap()
            .contains("Finish the cut-and-paste")
    );
    assert_eq!(w.rt.state.project().tables[2].sheet.input(A2), " Mixed ");
    let mut w = Window::open();
    w.run("add-pivot");
    w.rt.update(|s, tx| s.jump_table(2, tx));
    w.rt.frame(FRAME);
    assert!(!w.rt.state.available("upper-text"));
    w.run("upper-text");
    assert!(w.rt.state.notice.is_some());
}

#[test]
fn join_columns_keeps_sources_notes_hidden_rows_footer_and_a_saved_undo() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    duplicate_table(
        &mut w,
        serde_json::json!([
            ["First", "Last", "Amount"],
            ["Ada", "Lovelace", 1],
            ["Hidden", "Name", 2],
            ["Grace", "Hopper", 3],
            ["Total", null, "=SUM(C2:C4)"]
        ]),
        true,
    );
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[2].hidden_rows.insert(2);
        p.tables[2].sheet.set_note(A2, Some("Original note."));
        p.tables[2]
            .sheet
            .restyle(Rect::cell(A2), |style| style.italic = true);
        p.recalculate();
    });
    w.drag(w.at("table-2-A2"), w.at("table-2-B4"));
    w.run("join-space");
    let p = w.rt.state.project();
    let t = &p.tables[2];
    assert_eq!((t.cols, t.rows, t.footer), (4, 5, true));
    assert_eq!(
        p.results.value(2, Pos::new(2, 1)),
        Value::text("Ada Lovelace")
    );
    assert_eq!(
        p.results.value(2, Pos::new(2, 3)),
        Value::text("Grace Hopper")
    );
    assert_eq!(p.results.value(2, Pos::new(2, 2)), Value::Empty);
    assert_eq!(p.results.value(2, Pos::new(3, 4)), Value::Num(6.0));
    assert!(t.sheet.style(Pos::new(2, 1)).italic);
    assert_eq!(t.sheet.note(A2), Some("Original note."));
    assert!(t.sheet.note(Pos::new(2, 1)).is_none());
    assert_eq!(t.sheet.input(Pos::new(3, 0)), "Amount");
    assert_eq!(t.sheet.input(A2), "Ada");
    assert!(w.rt.find("table-2-C2").is_some());
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[2].cols, 3);
    w.run("redo");
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(file.open().rt.state.project().tables[2].cols, 4);
}

#[test]
fn join_columns_preserves_text_and_formulas_and_skips_errors_and_empty_fields() {
    for (command, first, second) in [
        ("join-comma", "005, 01", "12, 34"),
        ("join-none", "00501", "1234"),
    ] {
        let mut w = Window::open();
        duplicate_table(
            &mut w,
            serde_json::json!([
                ["First", "ID", "Last", "Tail"],
                ["'005", "secret", "'01", "keep"],
                ["=10+2", "secret", 34, "keep"],
                ["=1/0", "secret", "Good", "keep"],
                [null, "secret", "Solo", "keep"]
            ]),
            false,
        );
        w.rt.update(|s, _| {
            s.project_mut().tables[2].hidden_cols.insert(1);
            s.project_mut().refresh();
        });
        w.rt.frame(FRAME);
        w.drag(w.at("table-2-A2"), w.at("table-2-C5"));
        w.run(command);
        let p = w.rt.state.project();
        assert_eq!(p.tables[2].cols, 5);
        assert_eq!(p.results.value(2, Pos::new(3, 1)), Value::text(first));
        assert_eq!(p.results.value(2, Pos::new(3, 2)), Value::text(second));
        assert_eq!(p.results.value(2, Pos::new(3, 3)), Value::Empty);
        assert_eq!(p.results.value(2, Pos::new(3, 4)), Value::text("Solo"));
        assert_eq!(p.tables[2].sheet.input(Pos::new(0, 2)), "=10+2");
        assert_eq!(p.tables[2].sheet.input(Pos::new(4, 1)), "keep");
        assert!(
            w.rt.state
                .said
                .as_ref()
                .unwrap()
                .message
                .contains("1 row with errors or trends skipped")
        );
    }
}

#[test]
fn join_columns_excludes_row_headers_and_needs_two_data_columns() {
    let mut w = Window::open();
    duplicate_table(
        &mut w,
        serde_json::json!([["ID", "First", "Last"], ["ID-42", "Ada", "Lovelace"]]),
        false,
    );
    w.run("header-col");
    w.drag(w.at("table-2-A2"), w.at("table-2-C2"));
    w.run("join-space");
    let p = w.rt.state.project();
    assert_eq!(
        p.results.value(2, Pos::new(3, 1)),
        Value::text("Ada Lovelace")
    );
    assert_eq!(p.tables[2].sheet.input(A2), "ID-42");
    w.shortcut('z');
    w.rt.update(|s, _| {
        s.project_mut().active = (2, A2);
        s.project_mut().far = Some(B2);
    });
    assert!(!w.rt.state.available("join-space"));
    w.run("join-space");
    assert_eq!(w.rt.state.project().tables[2].cols, 3);
}

#[test]
fn join_columns_empty_results_size_limits_cuts_and_pivots_do_not_change_data() {
    let mut w = Window::open();
    duplicate_table(
        &mut w,
        serde_json::json!([["First", "Last"], ["=1/0", "Good"]]),
        false,
    );
    w.drag(w.at("table-2-A2"), w.at("table-2-B2"));
    w.run("join-space");
    assert_eq!(w.rt.state.project().tables[2].cols, 2);
    assert!(
        w.rt.state
            .said
            .as_ref()
            .unwrap()
            .message
            .starts_with("No values to join")
    );
    w.rt.update(|s, _| s.project_mut().tables[2].cols = layout::MAX_TABLE_COLS);
    w.run("join-space");
    assert!(w.rt.state.notice.is_some());
    assert_eq!(w.rt.state.project().tables[2].cols, layout::MAX_TABLE_COLS);
    w.shortcut('x');
    w.run("join-space");
    assert!(w.rt.state.clip.is_some());
    assert!(
        w.rt.state
            .notice
            .as_ref()
            .unwrap()
            .contains("Finish the cut-and-paste")
    );
    let mut w = Window::open();
    w.run("add-pivot");
    w.rt.update(|s, tx| s.jump_table(2, tx));
    w.rt.frame(FRAME);
    assert!(!w.rt.state.available("join-space"));
    w.run("join-space");
    assert!(w.rt.state.notice.is_some());
}

fn split_message(w: &mut Window, message: &str) {
    assert!(
        w.rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, n)| n.label() == Some(message))
    );
}

#[test]
fn split_column_keeps_neighbours_hidden_rows_notes_and_a_saved_undo() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    duplicate_table(
        &mut w,
        serde_json::json!([
            ["Name", "Amount"],
            ["Ada,Lovelace", 1],
            ["Hidden,Name", 2],
            ["Grace,Hopper", 3],
            ["Total", "=SUM(B2:B4)"]
        ]),
        true,
    );
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[2].hidden_rows.insert(2);
        p.tables[2].sheet.set_note(A2, Some("Name note."));
        p.tables[2]
            .sheet
            .restyle(Rect::cell(A2), |style| style.bold = true);
        p.tables[0].sheet.enter(A2, "=Duplicates::B2");
        p.recalculate();
    });
    w.run("split-column");
    split_message(&mut w, "2 rows will split into 2 columns.");
    w.press(Key::Enter);
    let p = w.rt.state.project();
    let t = &p.tables[2];
    assert_eq!((t.cols, t.rows, t.footer), (3, 5, true));
    assert_eq!(p.results.value(2, A2), Value::text("Ada"));
    assert_eq!(p.results.value(2, B2), Value::text("Lovelace"));
    assert_eq!(t.sheet.note(A2), Some("Name note."));
    assert!(t.sheet.style(B2).bold && t.sheet.note(B2).is_none());
    assert_eq!(t.sheet.input(Pos::new(0, 2)), "Hidden,Name");
    assert_eq!(p.results.value(2, Pos::new(1, 2)), Value::Empty);
    assert_eq!(p.results.value(2, Pos::new(2, 4)), Value::Num(6.0));
    assert_eq!(t.sheet.input(Pos::new(0, 0)), "Name");
    assert_eq!(t.sheet.input(Pos::new(2, 0)), "Amount");
    assert_eq!(p.tables[0].sheet.input(A2), "=Duplicates::C2");
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[2].cols, 2);
    assert_eq!(
        w.rt.state.project().tables[2].sheet.input(A2),
        "Ada,Lovelace"
    );
    w.run("redo");
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(file.open().rt.state.project().tables[2].cols, 3);
}

#[test]
fn split_column_literal_separators_keep_empty_parts_text_types_and_formulas() {
    for separator in [",", " ", "::", "—"] {
        let mut w = Window::open();
        duplicate_table(
            &mut w,
            serde_json::json!([
                ["Raw"],
                [format!("00501{separator}=literal{separator}")],
                ["=\"Do,Not\""],
                [17]
            ]),
            false,
        );
        if separator == "::" {
            w.rt.update(|s, _| {
                s.project_mut().tables[2]
                    .sheet
                    .restyle(Rect::cell(A2), |style| style.format = Format::Text);
                s.project_mut().tables[2]
                    .sheet
                    .restyle(Rect::cell(Pos::new(0, 0)), |style| {
                        style.format = Format::Text
                    });
                s.project_mut().tables[2]
                    .sheet
                    .enter(Pos::new(0, 0), "=Code");
                s.project_mut().recalculate();
            });
        }
        w.run("split-column");
        if separator == " " {
            w.rt.click("split-space");
        } else if separator != "," {
            w.shortcut('a');
            w.keys(separator);
        }
        w.rt.click("split-apply");
        let p = w.rt.state.project();
        assert_eq!(p.tables[2].cols, 3, "{separator}");
        assert_eq!(p.results.value(2, A2), Value::text("00501"));
        assert_eq!(p.results.value(2, B2), Value::text("=literal"));
        assert_eq!(p.results.value(2, Pos::new(2, 1)), Value::Empty);
        assert_eq!(p.tables[2].sheet.input(Pos::new(0, 2)), "=\"Do,Not\"");
        assert_eq!(p.results.value(2, Pos::new(0, 3)), Value::Num(17.0));
        if separator == "::" {
            assert_eq!(p.results.value(2, Pos::new(1, 0)), Value::text("=Code 2"));
        }
    }
}

#[test]
fn split_column_cancel_empty_separator_and_stale_preview_keep_data() {
    let mut w = Window::open();
    duplicate_table(&mut w, serde_json::json!([["Raw"], ["A,B"], ["C"]]), false);
    w.run("split-column");
    w.press(Key::Escape);
    assert!(w.rt.state.splitting.is_none());
    w.run("split-column");
    w.shortcut('a');
    w.press(Key::Backspace);
    split_message(&mut w, "Enter a separator.");
    w.press(Key::Enter);
    assert_eq!(w.rt.state.project().tables[2].cols, 1);
    w.rt.click("split-comma");
    w.rt.update(|s, _| {
        s.project_mut().tables[2].sheet.enter(A2, "Changed");
        s.project_mut().recalculate();
    });
    w.rt.click("split-apply");
    assert!(w.rt.state.notice.is_some() && w.rt.state.splitting.is_none());
    assert_eq!(w.rt.state.project().tables[2].sheet.input(A2), "Changed");
    assert_eq!(w.rt.state.project().tables[2].cols, 1);
    w.run("split-column");
    split_message(&mut w, "No text contains this separator.");
    w.press(Key::Escape);
}

#[test]
fn split_column_keeps_a_header_column_unchanged() {
    let mut w = Window::open();
    duplicate_table(
        &mut w,
        serde_json::json!([["Name"], ["Alice Smith"]]),
        false,
    );
    w.run("header-col");
    assert!(!w.rt.state.available("split-column"));
    w.run("split-column");
    assert!(w.rt.state.notice.is_some() && w.rt.state.splitting.is_none());
    assert_eq!(
        w.rt.state.project().tables[2].sheet.input(A2),
        "Alice Smith"
    );
}

#[test]
fn split_column_refuses_size_limits_waiting_cuts_and_pivots() {
    let mut w = Window::open();
    duplicate_table(&mut w, serde_json::json!([["Raw"], ["A,B"]]), false);
    w.rt.update(|s, _| s.project_mut().tables[2].cols = layout::MAX_TABLE_COLS);
    w.run("split-column");
    split_message(
        &mut w,
        "This table or canvas has no room for that many new columns.",
    );
    w.rt.click("split-apply");
    assert_eq!(w.rt.state.project().tables[2].cols, layout::MAX_TABLE_COLS);
    w.press(Key::Escape);
    w.shortcut('x');
    w.run("split-column");
    assert!(w.rt.state.notice.is_some() && w.rt.state.splitting.is_none());
    assert!(w.rt.state.clip.is_some());
    let mut w = Window::open();
    w.run("add-pivot");
    w.rt.update(|s, tx| s.jump_table(2, tx));
    w.rt.frame(FRAME);
    assert!(!w.rt.state.available("split-column"));
    w.run("split-column");
    assert!(w.rt.state.notice.is_some() && w.rt.state.splitting.is_none());
}

fn duplicate_table(w: &mut Window, rows: serde_json::Value, footer: bool) {
    w.agent(
        "create_table",
        serde_json::json!({"name": "Duplicates", "rows": rows, "footer_row": footer}),
    )
    .unwrap();
    w.rt.update(|s, tx| s.jump_table(2, tx));
    w.rt.frame(FRAME);
}

fn duplicate_preview(w: &mut Window) -> String {
    w.rt.accessibility_tree()
        .nodes
        .iter()
        .find_map(|(_, node)| {
            node.label()
                .filter(|label| label.contains("found. The first row stays."))
                .map(str::to_string)
        })
        .unwrap()
}

#[test]
fn duplicate_rows_keeps_first_visible_rows_headers_footer_and_one_saved_undo() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    duplicate_table(
        &mut w,
        serde_json::json!([
            ["Name", "Amount"],
            ["A", 1],
            ["B", 2],
            ["A", 1],
            ["C", 3],
            ["B", 2],
            ["Total", "=SUM(B2:B6)"]
        ]),
        true,
    );
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[2].hidden_rows.insert(4);
        p.tables[2]
            .sheet
            .set_note(Pos::new(0, 1), Some("First note."));
        p.tables[2]
            .sheet
            .set_note(Pos::new(0, 3), Some("Duplicate note."));
        p.recalculate();
    });
    w.run("delete-duplicates");
    assert!(duplicate_preview(&mut w).starts_with("2 duplicate rows"));
    let elements = w.rt.elements();
    let dialog = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("duplicates-dialog"))
        .unwrap()
        .rect;
    for key in [
        "duplicates-all",
        "duplicates-selected",
        "duplicates-cancel",
        "duplicates-delete",
    ] {
        let rect = elements
            .iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap()
            .rect;
        assert!(
            rect[0] >= dialog[0] && rect[0] + rect[2] <= dialog[0] + dialog[2],
            "{key} must fit in the dialog"
        );
    }
    assert_eq!(w.rt.state.project().tables[2].rows, 7);
    for _ in 0..8 {
        let tree = w.rt.accessibility_tree();
        if tree
            .nodes
            .iter()
            .any(|(id, node)| *id == tree.focus && node.label() == Some("Delete Rows"))
        {
            break;
        }
        w.press(Key::Tab);
    }
    w.press(Key::Enter);
    let p = w.rt.state.project();
    let t = &p.tables[2];
    assert_eq!((t.rows, t.footer, t.sheet.header), (5, true, true));
    assert_eq!(t.sheet.input(Pos::new(0, 1)), "A");
    assert_eq!(t.sheet.note(Pos::new(0, 1)), Some("First note."));
    assert_eq!(t.hidden_rows, BTreeSet::from([3]));
    assert_eq!(p.results.value(2, Pos::new(1, 4)), Value::Num(6.0));
    assert!(
        w.rt.state
            .said
            .as_ref()
            .unwrap()
            .message
            .starts_with("2 duplicate rows deleted")
    );
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[2].rows, 7);
    assert_eq!(
        w.rt.state.project().tables[2].sheet.note(Pos::new(0, 3)),
        Some("Duplicate note.")
    );
    w.run("redo");
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(file.open().rt.state.project().tables[2].rows, 5);
}

#[test]
fn duplicate_rows_chosen_columns_keep_case_types_and_equal_numbers() {
    let mut w = Window::open();
    duplicate_table(
        &mut w,
        serde_json::json!([
            ["Name", "Amount", "Trend"],
            ["A", 1],
            ["A", 2],
            ["a", 1],
            ["'00501", 3],
            [501, 3],
            [0.3, 4, "=SPARK(A7:B7)"],
            ["=0.1+0.2", 4, "=SPARK(A8:B8)"],
            ["=SPARK(B10:B11)", 7],
            ["=SPARK(B10:B11)", 7],
            ["=1/0", 8]
        ]),
        false,
    );
    w.rt.click("table-2-A2");
    w.run("delete-duplicates");
    assert!(duplicate_preview(&mut w).starts_with("2 duplicate rows"));
    assert!(duplicate_preview(&mut w).contains("1 row with errors skipped"));
    w.rt.click("duplicates-selected");
    assert!(duplicate_preview(&mut w).starts_with("3 duplicate rows"));
    w.rt.click("duplicates-delete");
    let t = &w.rt.state.project().tables[2];
    assert_eq!(t.rows, 8);
    assert_eq!(t.sheet.input(Pos::new(0, 2)), "a");
    assert_eq!(
        w.rt.state.project().results.value(2, Pos::new(0, 3)),
        Value::text("00501")
    );
    assert_eq!(
        w.rt.state.project().results.value(2, Pos::new(0, 4)),
        Value::Num(501.0)
    );
}

#[test]
fn duplicate_rows_protects_an_unmarked_closing_total_below_a_blank_separator() {
    for total in ["=SUM(C2:C4)", "4"] {
        let mut w = Window::open();
        duplicate_table(
            &mut w,
            serde_json::json!([
                ["Order", "Description", "Amount"],
                [101, "A", 1],
                [102, "B", 2],
                [101, "A", 1],
                [null, null, null],
                [null, "Total", total],
                [null, null, null]
            ]),
            false,
        );
        w.rt.click("table-2-A2");
        w.run("delete-duplicates");
        w.rt.click("duplicates-selected");
        assert!(duplicate_preview(&mut w).starts_with("1 duplicate row"));
        w.rt.click("duplicates-delete");
        let p = w.rt.state.project();
        assert_eq!(p.tables[2].rows, 6);
        assert_eq!(p.tables[2].sheet.input(Pos::new(1, 4)), "Total");
        assert_eq!(
            p.results.value(2, Pos::new(2, 4)),
            Value::Num(if total.starts_with('=') { 3.0 } else { 4.0 })
        );
    }
}

#[test]
fn duplicate_rows_keeps_imported_closing_total_with_a_repeated_label() {
    for footer in [false, true] {
        let mut w = Window::open();
        let mut rows = serde_json::json!([
            ["Channel", "Amount"],
            ["Online", 4800],
            ["Retail", 3200],
            ["Total", 8000],
            ["Online", 4800],
            ["Retail", 3200],
            ["Wholesale", 2400],
            ["Events", 1600],
            ["Total", 12000]
        ]);
        if footer {
            rows.as_array_mut()
                .unwrap()
                .push(serde_json::json!([null, null]));
        }
        duplicate_table(&mut w, rows, footer);
        w.rt.click("table-2-A2");
        w.run("delete-duplicates");
        w.rt.click("duplicates-selected");
        assert!(duplicate_preview(&mut w).starts_with("2 duplicate rows"));
        w.rt.click("duplicates-delete");
        let p = w.rt.state.project();
        assert_eq!(p.tables[2].rows, 7 + u32::from(footer));
        assert_eq!(p.results.value(2, Pos::new(1, 3)), Value::Num(8000.0));
        assert_eq!(p.tables[2].sheet.input(Pos::new(0, 6)), "Total");
        assert_eq!(p.results.value(2, Pos::new(1, 6)), Value::Num(12000.0));
    }
}

#[test]
fn duplicate_rows_cancel_and_changed_previews_do_not_delete_data() {
    let mut w = Window::open();
    duplicate_table(&mut w, serde_json::json!([["Name"], ["A"], ["A"]]), false);
    w.run("delete-duplicates");
    w.press(Key::Escape);
    assert!(w.rt.state.duplicates.is_none());
    assert_eq!(w.rt.state.project().tables[2].rows, 3);
    w.run("delete-duplicates");
    w.rt.update(|s, _| {
        s.project_mut().tables[2]
            .sheet
            .enter(Pos::new(0, 2), "Changed");
        s.project_mut().recalculate();
    });
    w.rt.click("duplicates-delete");
    assert!(w.rt.state.notice.is_some());
    assert_eq!(w.rt.state.project().tables[2].rows, 3);
    assert_eq!(
        w.rt.state.project().tables[2].sheet.input(Pos::new(0, 2)),
        "Changed"
    );
    w.run("delete-duplicates");
    assert!(duplicate_preview(&mut w).starts_with("0 duplicate rows"));
    w.press(Key::Escape);
    w.shortcut('x');
    w.run("delete-duplicates");
    assert!(w.rt.state.notice.is_some() && w.rt.state.duplicates.is_none());
}

#[test]
fn duplicate_rows_all_columns_include_hidden_data_and_pivots_are_read_only() {
    let mut w = Window::open();
    duplicate_table(
        &mut w,
        serde_json::json!([["Name", "ID"], ["A", 1], ["A", 2], ["B", 3], ["B", 3]]),
        false,
    );
    w.rt.update(|s, _| {
        s.project_mut().tables[2].hidden_cols.insert(1);
        s.project_mut().refresh();
    });
    w.run("delete-duplicates");
    assert!(duplicate_preview(&mut w).starts_with("1 duplicate row"));
    w.rt.click("duplicates-delete");
    assert_eq!(w.rt.state.project().tables[2].rows, 4);
    assert_eq!(
        w.rt.state.project().results.value(2, Pos::new(1, 1)),
        Value::Num(1.0)
    );
    assert_eq!(
        w.rt.state.project().results.value(2, Pos::new(1, 2)),
        Value::Num(2.0)
    );
    let mut w = Window::open();
    w.run("add-pivot");
    w.rt.update(|s, tx| s.jump_table(2, tx));
    w.rt.frame(FRAME);
    assert!(!w.rt.state.available("delete-duplicates"));
    w.run("delete-duplicates");
    assert!(w.rt.state.notice.is_some() && w.rt.state.duplicates.is_none());
}
#[test]
fn sp7_numeric_filters_prepare_once_and_do_not_format_every_cell() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[0];
        t.sheet = Sheet::default();
        t.sheet.header = true;
        (t.cols, t.rows) = (50, 1_001);
        for col in 0..50 {
            for row in 1..=1_000 {
                t.sheet.enter(Pos::new(col, row), "1");
            }
        }
        p.recalculate();
        let columns: Vec<_> = (0..50)
            .map(|col| {
                serde_json::json!([
                    col,
                    filters::Keep::Rule(rules::Test::More, vec!["0".into()])
                ])
            })
            .collect();
        p.tables[0].filter =
            Some(serde_json::from_value(serde_json::json!({"columns":columns})).unwrap());
        rules::NUMBER_READS.with(|count| count.set(0));
        p.results.displays.set(0);
        p.refresh_filters();
        assert_eq!(rules::NUMBER_READS.with(|count| count.get()), 50);
        assert_eq!(p.results.displays.get(), 0);
        assert_eq!(p.tables[0].visible_rows().count(), 1_001);
    });
}

#[test]
fn sp7_prepared_filters_match_numbers_text_dates_and_errors() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[0];
        t.sheet = Sheet::default();
        t.sheet.header = true;
        (t.cols, t.rows, t.footer) = (2, 11, true);
        for (row, input) in [
            "Value",
            "0.1",
            "5",
            "$7",
            "Rent",
            "'5",
            "Jan 5, 2026",
            "TRUE",
            "=1/0",
            "",
            "Footer",
        ]
        .iter()
        .enumerate()
        {
            t.sheet.enter(Pos::new(0, row as u32), input);
        }
        t.hidden_rows.insert(3);
        p.recalculate();
        for test in [
            rules::Test::More,
            rules::Test::AtLeast,
            rules::Test::Less,
            rules::Test::AtMost,
            rules::Test::Between,
            rules::Test::Outside,
            rules::Test::Is,
            rules::Test::IsNot,
            rules::Test::Contains,
            rules::Test::Lacks,
            rules::Test::Starts,
            rules::Test::Ends,
            rules::Test::Empty,
            rules::Test::Filled,
        ] {
            for values in [["$2", "9"], ["Jan 1, 2026", "Jan 6, 2026"], ["'5", "rent"]] {
                let keep = filters::Keep::Rule(test, values.map(String::from).to_vec());
                p.keep_rows(0, 0, Some(keep.clone()));
                for row in 1..10 {
                    let at = Pos::new(0, row);
                    let expected = keep.passes(&p.results.value(0, at), &p.results.display(0, at));
                    assert_eq!(
                        p.tables[0].row_visible(row),
                        expected && row != 3,
                        "{test:?}, {row}"
                    );
                }
                assert!(p.tables[0].row_visible(0) && p.tables[0].row_visible(10));
            }
        }
    });
}

#[test]
fn sp7_numeric_filters_refresh_through_edit_undo_and_reopening() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.update(|s, _| {
        s.project_mut().keep_rows(
            0,
            1,
            Some(filters::Keep::Rule(
                rules::Test::AtLeast,
                vec!["$4,000".into()],
            )),
        )
    });
    w.rt.frame(FRAME);
    assert!(w.rt.state.project().tables[0].row_visible(1));
    w.rt.click("table-0-B2");
    w.keys("3500\n");
    assert!(!w.rt.state.project().tables[0].row_visible(1));
    w.shortcut('z');
    assert!(w.rt.state.project().tables[0].row_visible(1));
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
    drop(w);
    let w = file.open();
    assert!(w.rt.state.project().tables[0].row_visible(1));
    assert_eq!(w.rt.state.project().results.display(1, B2), "$12,000.00");
}

#[test]
#[ignore]
fn sp7_timing_fifty_thousand_cell_operations() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[0];
        t.sheet = Sheet::default();
        t.sheet.header = true;
        (t.cols, t.rows) = (50, 1_001);
        for col in 0..50 {
            for row in 1..=1_000 {
                t.sheet
                    .enter(Pos::new(col, row), &(1_001 - row).to_string());
            }
        }
        p.selected.clear();
        p.chart = None;
        p.active = (0, Pos::new(0, 1));
        p.far = Some(Pos::new(49, 1_000));
        p.recalculate();
    });
    w.rt.frame(FRAME);
    let start = std::time::Instant::now();
    w.rt.update(|s, tx| s.command("sort-up", tx));
    w.rt.frame(FRAME);
    eprintln!(
        "SP-7 sort 50,000 cells: {:.2} ms",
        start.elapsed().as_secs_f64() * 1_000.0
    );
    let columns: Vec<_> = (0..50)
        .map(|col| {
            serde_json::json!([
                col,
                filters::Keep::Rule(rules::Test::More, vec!["0".into()])
            ])
        })
        .collect();
    let filter = serde_json::from_value(serde_json::json!({"columns":columns})).unwrap();
    let start = std::time::Instant::now();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].filter = Some(filter);
        p.refresh_filters();
    });
    w.rt.frame(FRAME);
    eprintln!(
        "SP-7 filter 50,000 cells: {:.2} ms",
        start.elapsed().as_secs_f64() * 1_000.0
    );
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].filter = None;
        for col in 0..50 {
            for row in 1..=1_000 {
                p.tables[0].sheet.enter(Pos::new(col, row), "1");
            }
        }
        p.recalculate();
    });
    w.rt.update(|s, tx| s.show_find(true, tx));
    w.rt.frame(FRAME);
    let start = std::time::Instant::now();
    w.keys("1");
    eprintln!(
        "SP-7 find 50,000 cells: {:.2} ms",
        start.elapsed().as_secs_f64() * 1_000.0
    );
    w.rt.click("find-replacement");
    w.keys("2");
    let start = std::time::Instant::now();
    w.rt.click("replace-all");
    w.rt.frame(FRAME);
    eprintln!(
        "SP-7 replace 50,000 cells: {:.2} ms",
        start.elapsed().as_secs_f64() * 1_000.0
    );
    w.press(Key::Escape);
    let text = vec![vec!["3"; 50].join("\t"); 1_000].join("\n");
    let start = std::time::Instant::now();
    w.rt.update(|s, tx| {
        let p = s.project_mut();
        p.active = (0, Pos::new(0, 1));
        p.far = None;
        p.selected.clear();
        p.chart = None;
        s.paste(&text, tx);
    });
    w.rt.frame(FRAME);
    eprintln!(
        "SP-7 paste 50,000 cells: {:.2} ms",
        start.elapsed().as_secs_f64() * 1_000.0
    );
    assert_eq!(
        w.rt.state.project().tables[0]
            .sheet
            .input(Pos::new(49, 1_000)),
        "3"
    );
}

#[test]
fn copied_totals_and_csv_ignore_hidden_rows_without_poisoning_the_range_cache() {
    let mut w = Window::open();
    let clipboard = rune::clipboard::memory();
    w.rt.use_clipboard(&clipboard);
    w.rt.click("table-0-A4");
    w.keys("Online\n");
    w.drag(w.at("table-0-B2"), w.at("table-0-B4"));
    assert_eq!(w.rt.state.project().summary().sum, 10400.0);
    w.menu("table-0-col-0", "filter:0:1");
    w.drag(w.at("table-0-B2"), w.at("table-0-B4"));
    w.rt.click("copy-stat-sum");
    w.rt.frame(FRAME);
    assert_eq!(clipboard.text().unwrap().as_str(), "$7,200.00");
    w.menu("table-0-B2", "copy-selection-csv");
    assert_eq!(
        clipboard.text().unwrap().as_str(),
        "\"$4,800.00\"\n\"$2,400.00\""
    );
    w.rt.click("table-0-clear-filter");
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().summary().sum, 10400.0);
}

#[test]
fn filtering_keeps_row_addresses_navigation_and_cross_table_totals() {
    let mut w = Window::open();
    let first = w.at("table-0-B2");
    w.menu("table-0-col-0", "filter:0:2");
    assert!(w.rt.find("table-0-B2").is_none());
    assert_eq!(w.at("table-0-B3"), first);
    w.rt.click("table-0-B1");
    w.rt.key(Key::Down.into());
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().active, (0, Pos::new(1, 2)));
    w.keys("3300\n");
    let p = w.rt.state.project();
    assert_eq!(p.tables[0].sheet.input(B2), "$4800");
    assert_eq!(p.results.display(1, B2), "$12,100.00");
    w.rt.click("table-0-clear-filter");
    w.rt.frame(FRAME);
    assert_eq!(w.at("table-0-B2"), first);
}

#[test]
fn filtering_by_formula_result_tracks_recalculation_and_column_edits() {
    let mut w = Window::open();
    w.menu("table-0-row-2", "filter:3:2");
    assert!(w.rt.find("table-0-B2").is_none());
    w.rt.click("table-0-B3");
    w.keys("3400\n");
    let p = w.rt.state.project();
    assert_eq!(p.tables[0].visible_rows().collect::<Vec<_>>(), [0]);
    assert_eq!(p.active.1.row, 0);
    w.menu("table-0-col-3", "col-left");
    let t = &w.rt.state.project().tables[0];
    assert_eq!(t.filter.as_ref().unwrap().columns()[0].0, 4);
    assert_eq!(t.visible_rows().count(), 1);
    w.menu("table-0-col-4", "delete-cols");
    let t = &w.rt.state.project().tables[0];
    assert!(t.filter.is_none());
    assert_eq!(t.visible_rows().count(), 6);
    assert_eq!(t.sheet.input(Pos::new(1, 2)), "3400");
}

#[test]
fn frozen_headers_stay_selectable_while_the_rest_of_the_grid_pans() {
    let mut w = Window::open();
    let (x, y) = w.at("table-0-resize");
    w.drag((x, y), (x + 900.0, y + 600.0));
    w.menu("table-0-row-0", "freeze-row");
    w.menu("table-0-col-0", "freeze-col");
    let pan = |w: &mut Window, dx: f32, dy: f32| {
        let mut ev = WheelEvent::new(dx, dy).precise(true);
        (ev.x, ev.y) = w.at("table-0-E9");
        w.rt.pointer_move(ev.x, ev.y);
        w.rt.wheel_event(ev);
        w.rt.frame(FRAME);
    };
    let p = w.rt.state.project();
    let [x, y] = p.tables[0].position.get();
    let [dx, dy] = p.pan.get();
    pan(&mut w, -x - dx - 80.0, -y - dy - view::TITLE - 80.0);
    let pin = w.at("table-0-A1");
    let (x, y) = w.at("table-0-E9");
    pan(&mut w, -24.0, -20.0);
    assert_eq!(w.at("table-0-A1"), pin);
    assert_eq!(w.at("table-0-E9"), (x - 24.0, y - 20.0));
    w.rt.click("table-0-A1");
    assert_eq!(w.rt.state.project().active, (0, Pos::new(0, 0)));
    w.menu("table-0-row-0", "freeze-row");
    assert!(!w.rt.state.project().tables[0].freeze_row);
}

#[test]
fn sort_and_format_touch_only_visible_rows() {
    let mut w = Window::open();
    w.rt.click("table-0-A4");
    w.keys("Online\n");
    w.menu("table-0-col-0", "filter:0:1");
    w.menu("table-0-col-1", "sort-up");
    w.drag(w.at("table-0-B2"), w.at("table-0-B4"));
    w.rt.click("italic");
    w.menu("table-0-col-0", "filter-clear");
    let sheet = &w.rt.state.project().tables[0].sheet;
    for (row, input, italic) in [(1, "$2400", true), (2, "$3200", false), (3, "$4800", true)] {
        let p = Pos::new(1, row);
        assert_eq!(sheet.input(p), input);
        assert_eq!(sheet.style(p).italic, italic);
    }
}

#[test]
fn no_matches_without_a_header_keeps_the_menu_but_blocks_hidden_edits() {
    let mut w = Window::open();
    w.rt.click("table-0-title");
    w.rt.click("inspector-toggle");
    w.reveal_control("table-header");
    w.rt.click("table-header");
    w.rt.click("inspector-toggle");
    let before = w.rt.state.project().tables[0].sheet.clone();
    w.menu("table-0-col-0", "filter:0:blank");
    assert!(w.rt.find("table-0-A1").is_none());
    w.keys("42\n");
    w.menu("table-0-col-0", "filter-clear");
    assert!(w.rt.find("table-0-A1").is_some());
    assert_eq!(w.rt.state.project().tables[0].sheet, before);

    w.menu("table-0-col-0", "filter:0:2");
    w.rt.click("table-0-col-1");
    let p = w.rt.state.project();
    assert_eq!(p.active.1, Pos::new(1, 2));
    assert_eq!(p.structure_range().to_string(), "B1:B6");
    w.menu("table-0-col-1", "copy");
    w.menu("table-1-A4", "paste");
    w.rt.frame(FRAME);
    let summary = &w.rt.state.project().tables[1].sheet;
    assert_eq!(summary.input(Pos::new(0, 3)), "$3200");
    assert_eq!(summary.input(Pos::new(0, 4)), "Peak sales");
}

#[test]
fn each_column_has_a_filter_of_its_own_and_rows_pass_all_of_them() {
    let mut w = Window::open();
    let rows = |w: &Window| {
        w.rt.state.project().tables[0]
            .visible_rows()
            .collect::<Vec<_>>()
    };
    let columns = |w: &Window| {
        let filter = w.rt.state.project().tables[0].filter.clone();
        filter.map_or(vec![], |f| f.columns().iter().map(|(c, _)| *c).collect())
    };
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].sheet.enter(Pos::new(0, 1), "Retail");
        p.recalculate();
    });
    w.menu("table-0-col-0", "filter:0:1");
    assert_eq!(rows(&w), [0, 1, 2]);
    w.menu("table-0-col-1", "filter:1:2");
    assert_eq!((rows(&w), columns(&w)), (vec![0, 2], vec![0, 1]));
    // They follow their columns, and choosing the same value again takes one back.
    w.menu("table-0-col-0", "col-left");
    assert_eq!((rows(&w), columns(&w)), (vec![0, 2], vec![1, 2]));
    w.menu("table-0-col-1", "filter:1:1");
    assert_eq!((rows(&w), columns(&w)), (vec![0, 2], vec![2]));
    w.menu("table-0-col-2", "delete-cols");
    assert_eq!((rows(&w).len(), columns(&w)), (6, vec![]));
    w.shortcut('z');
    assert_eq!((rows(&w), columns(&w)), (vec![0, 2], vec![2]));
}

#[test]
fn filters_saved_by_earlier_versions_still_work() {
    for (saved, passes) in [
        (r#"{"col":2,"value":"Rent"}"#, [true, false, false]),
        (r#"{"col":2,"value":null}"#, [true, true, false]),
        (r#"{"col":2,"value":""}"#, [false, false, true]),
    ] {
        let filter: filters::Filter = serde_json::from_str(saved).unwrap();
        let again = serde_json::to_string(&filter).unwrap();
        let filter: filters::Filter = serde_json::from_str(&again).unwrap();
        let [(2, keep)] = filter.columns() else {
            panic!("{saved}")
        };
        let shown = ["Rent", "Food", ""];
        assert_eq!(shown.map(|s| keep.passes(&Value::text(s), s)), passes);
    }
}

#[test]
fn columns_filter_together_by_values_and_by_a_rule() {
    let mut w = Window::open();
    let rows = |w: &Window| {
        w.rt.state.project().tables[0]
            .visible_rows()
            .collect::<Vec<_>>()
    };
    w.menu("table-0-col-0", "filter-more:0");
    assert!(w.rt.state.organizing && w.rt.find("cell-inspector").is_some());
    // Online, Retail, Wholesale, Events and Total are there in order, all checked.
    let names: Vec<_> = w.rt.state.project().column_values(0, 0);
    let names: Vec<_> = names.iter().map(|(shown, _)| &**shown).collect();
    assert_eq!(names, ["Events", "Online", "Retail", "Total", "Wholesale"]);
    w.rt.click("filter-is-1");
    w.rt.frame(FRAME);
    assert_eq!(rows(&w), [0, 2, 3, 4, 5]);
    // What is typed later shows up, since only Online is left out.
    w.rt.update(|s, _| {
        s.project_mut().tables[0]
            .sheet
            .enter(Pos::new(0, 1), "Mail");
        s.project_mut().recalculate();
    });
    assert_eq!(rows(&w), [0, 1, 2, 3, 4, 5]);
    w.rt.update(|s, _| {
        s.project_mut().tables[0]
            .sheet
            .enter(Pos::new(0, 1), "Online");
        s.project_mut().recalculate();
    });

    // It stays left out while no cell has it.
    let on = w.rt.state.project().tables[0].filter.as_ref();
    let on = on.and_then(|f| f.on(0)).cloned();
    let without = filters::Keep::toggled(on.as_ref(), "Retail".into(), &[]).unwrap();
    assert_eq!(without.describe(), "Not Online, Retail");
    // What is being typed goes into its cell before the row is hidden.
    w.rt.click("table-0-A3");
    w.keys("Shop");
    w.rt.click("filter-is-2");
    w.rt.frame(FRAME);
    let input = |w: &Window, row| {
        let p = w.rt.state.project();
        p.tables[0].sheet.input(Pos::new(0, row)).to_owned()
    };
    assert_eq!([input(&w, 0), input(&w, 2)], ["Channel", "Shop"]);
    w.shortcut('z');
    w.shortcut('z');
    assert_eq!(
        (input(&w, 2), rows(&w)),
        ("Retail".into(), vec![0, 2, 3, 4, 5])
    );

    // A rule on another column narrows it further.
    w.menu("table-0-col-1", "filter-more:1");
    w.rt.click("filter-test");
    w.pick("Between");
    w.rt.frame(FRAME);
    w.keys("$2000");
    w.rt.click("filter-value-1");
    w.keys("5000\n");
    assert_eq!(rows(&w), [0, 2, 3]);
    let filter = w.rt.state.project().tables[0].filter.clone().unwrap();
    let told: Vec<_> = filter
        .columns()
        .iter()
        .map(|(c, keep)| (*c, keep.describe()))
        .collect();
    assert_eq!(
        told,
        [
            (0, "Not Online".into()),
            (1, "Between $2000 and 5000".into())
        ]
    );
    // The rule is there again when the page is opened for that column.
    w.menu("table-0-col-0", "filter-more:0");
    w.menu("table-0-col-1", "filter-more:1");
    assert!(w.rt.state.sift.read().unwrap().1 == ["$2000", "5000"]);

    // They follow their columns, are kept with the canvas, and go away one by one.
    w.menu("table-0-col-0", "col-left");
    let columns = |w: &Window| {
        let filter = w.rt.state.project().tables[0].filter.clone();
        filter.map(|f| f.columns().iter().map(|(c, _)| *c).collect::<Vec<_>>())
    };
    assert_eq!((columns(&w), rows(&w)), (Some(vec![1, 2]), vec![0, 2, 3]));
    let saved = serde_json::to_string(&w.rt.state.project().tables[0].filter).unwrap();
    let back: Option<filters::Filter> = serde_json::from_str(&saved).unwrap();
    assert_eq!(back.unwrap().columns().len(), 2);
    w.rt.click("filter-remove-1");
    w.rt.frame(FRAME);
    assert_eq!((columns(&w), rows(&w)), (Some(vec![2]), vec![0, 1, 2, 3]));
    w.rt.click("filter-remove-2");
    w.rt.frame(FRAME);
    assert_eq!((columns(&w), rows(&w).len()), (None, 6));

    // Nothing checked shows no rows but the header, and the menu shows just one value.
    w.rt.click("filter-all");
    w.rt.frame(FRAME);
    assert_eq!(rows(&w), [0]);
    w.rt.click("filter-all");
    w.rt.frame(FRAME);
    assert_eq!(rows(&w).len(), 6);
    w.shortcut('z');
    assert_eq!(rows(&w), [0]);
}

#[test]
fn a_table_is_sorted_by_several_columns_and_again_after_it_changed() {
    let mut w = Window::open();
    let names = |w: &Window| {
        let p = w.rt.state.project();
        (1..6)
            .map(|r| p.results.display(0, Pos::new(0, r)))
            .collect::<Vec<_>>()
    };
    w.rt.update(|s, _| {
        let p = s.project_mut();
        // Two channels sell the same, and one row has no sales yet.
        for (row, sales) in [(1, "$3200"), (3, "")] {
            p.tables[0].sheet.enter(Pos::new(1, row), sales);
        }
        p.recalculate();
    });
    w.rt.click("table-0-B1");
    w.rt.update(|s, tx| s.act("sort-more", tx));
    w.rt.frame(FRAME);
    w.rt.click("sort-way-0");
    w.rt.click("sort-add");
    w.pick("0");
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().tables[0].sort, [(1, true), (0, false)]);
    assert_eq!(
        names(&w),
        ["Online", "Retail", "Wholesale", "Events", "Total"]
    );
    w.rt.click("sort-now");
    w.rt.frame(FRAME);
    assert_eq!(
        names(&w),
        ["Online", "Retail", "Events", "Wholesale", "Total"]
    );
    w.rt.click("sort-way-1");
    w.rt.click("sort-now");
    w.rt.frame(FRAME);
    assert_eq!(
        names(&w),
        ["Retail", "Online", "Events", "Wholesale", "Total"]
    );
    // Formulas went along with their rows.
    let p = w.rt.state.project();
    assert_eq!(p.tables[0].sheet.input(Pos::new(3, 1)), "=B2-C2");
    w.shortcut('z');
    assert_eq!(
        names(&w),
        ["Online", "Retail", "Events", "Wholesale", "Total"]
    );

    // The list follows its columns and is kept with the canvas.
    w.menu("table-0-col-0", "col-left");
    assert_eq!(w.rt.state.project().tables[0].sort, [(2, true), (1, true)]);
    w.menu("table-0-col-1", "delete-cols");
    assert_eq!(w.rt.state.project().tables[0].sort, [(1, true)]);
    // A column that isn't there any more doesn't count.
    w.rt.update(|s, _| s.project_mut().tables[0].sort.push((9, true)));
    w.rt.frame(FRAME);
    assert!(w.rt.find("sort-by-0").is_some() && w.rt.find("sort-by-1").is_none());
    let keys = |w: &Window| w.rt.state.project().tables[0].sort_keys().count();
    assert_eq!(keys(&w), 1);
    w.rt.click("sort-remove-0");
    w.rt.frame(FRAME);
    assert_eq!(keys(&w), 0);
    let before = names(&w);
    w.rt.update(|s, _| s.project_mut().sort_table().unwrap());
    assert_eq!(names(&w), before);
}
