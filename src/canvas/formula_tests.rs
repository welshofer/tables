use super::*;
use crate::engine::Value;
use crate::theme::theme;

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
