use super::*;
use crate::engine::Value;

const A2: Pos = Pos::new(0, 1);
const A5: Pos = Pos::new(0, 4);

const FB2_ORDERS: [[&str; 2]; 3] = [["Item", "Amount"], ["First", "10"], ["Second", "20"]];

#[test]
fn tb6b_review_top_values_can_receive_a_visible_total() {
    let mut w = Window::open();
    w.rt.update(|s, tx| {
        let p = s.project_mut();
        p.tables[0]
            .sheet
            .clear(Rect::new(Pos::new(0, 0), Pos::new(3, 5)));
        for (row, value) in [(1, "10"), (2, "20"), (3, "30")] {
            p.tables[0].sheet.enter(Pos::new(1, row), value);
        }
        p.recalculate();
        p.keep_rows(
            0,
            1,
            Some(filters::Keep::Rule(rules::Test::Top, vec!["2".into()])),
        );
        p.active = (0, Pos::new(1, 2));
        p.far = Some(Pos::new(1, 3));
        s.act("total-sum", tx);
    });
    assert_eq!(
        w.rt.state.project().results.value(0, Pos::new(1, 4)),
        Value::Num(50.0)
    );
    assert!(w.rt.state.project().tables[0].row_visible(4));
}

#[test]
fn fb2_footer_preserves_the_last_entry_in_filters_pivots_and_totals() {
    let mut w = Window::open();
    let i = w.with_table("Orders", &FB2_ORDERS);
    w.go(i, 1, 1);
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(1, 2)));
    w.choose("footer");
    let p = w.rt.state.project();
    assert_eq!(p.tables[i].rows, 4);
    assert!(!p.tables[i].is_footer(2) && p.tables[i].is_footer(3));
    assert_eq!(p.tables[i].sheet.input(Pos::new(1, 2)), "20");
    assert!(p.tables[i].sheet.input(Pos::new(1, 3)).is_empty());
    assert_eq!(p.summary().sum, 30.0);
    w.rt.update(|s, tx| s.command("filter:0:1", tx));
    w.rt.frame(FRAME);
    assert!(!w.table(i).row_visible(2));
    w.act("filter-clear");
    w.go(i, 0, 0);
    w.act("add-pivot");
    let p = w.rt.state.project();
    let pivot = p.tables.len() - 1;
    assert_eq!(
        p.results
            .value(pivot, Pos::new(1, p.tables[pivot].rows - 1)),
        Value::Num(30.0)
    );
    w.go(i, 1, 1);
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(1, 2)));
    w.choose("total-sum");
    assert_eq!(w.table(i).sheet.input(Pos::new(1, 3)), "=SUM(B2:B3)");
}

#[test]
fn fb2_footer_growth_is_one_undo_and_reopens_with_notes_and_charts() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    let i = w.with_table("Orders", &FB2_ORDERS);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[i]
            .sheet
            .set_note(Pos::new(0, 2), Some("Keep this entry"));
        p.tables[1].sheet.enter(A2, "=ROWS(Orders::A:A)");
        p.tables[1].sheet.enter(B2, "=Orders::B3");
        p.recalculate();
    });
    w.go(i, 0, 0);
    w.act("add-chart");
    w.go(i, 1, 1);
    let before = w.table(i).clone();
    w.choose("footer");
    assert_eq!(w.table(i).rows, 4);
    assert_eq!(w.rt.state.project().results.value(1, A2), Value::Num(4.0));
    assert_eq!(w.rt.state.project().charts[0].range.max.row, 3);
    assert!(w.rt.find("chart-0-bar-B3").is_some());
    w.shortcut('z');
    assert!(before.same(w.table(i)));
    assert_eq!(w.rt.state.project().results.value(1, A2), Value::Num(3.0));
    assert_eq!(w.rt.state.project().charts[0].range.max.row, 2);
    w.act("redo");
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let w = file.open();
    let p = w.rt.state.project();
    assert!(p.tables[i].is_footer(3));
    assert_eq!(
        p.tables[i].sheet.note(Pos::new(0, 2)),
        Some("Keep this entry")
    );
    assert_eq!(p.tables[1].sheet.input(B2), "=Orders::B3");
    assert_eq!(p.results.value(1, B2), Value::Num(20.0));
    assert_eq!(p.results.value(1, A2), Value::Num(4.0));
    assert_eq!(p.charts[0].range.max.row, 3);
}

#[test]
fn fb2_footer_inspector_reuses_totals_empty_rows_and_existing_footers() {
    use rune::a11y::Action;
    let mut w = Window::open();
    w.rt.set_viewport((1800.0, 1200.0), 2.0);
    w.rt.set_system_screen_reader(true);
    let total = w.with_table(
        "Totals",
        &[
            ["Item", "Amount"],
            ["First", "10"],
            ["Total", "=SUM(B2:B2)"],
        ],
    );
    w.go(total, 1, 1);
    w.choose("footer");
    let kept = w.table(total).clone();
    assert_eq!(kept.rows, 3);
    let empty = w.with_table(
        "Empty Footer",
        &[["Item", "Amount"], ["First", "10"], ["", ""]],
    );
    let entries = w.with_table("Entries", &FB2_ORDERS);
    let before = w.table(entries).clone();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.selected = vec![total, empty, entries];
        p.chart = None;
    });
    w.rt.frame(FRAME);
    w.rt.click("inspector-toggle");
    w.reveal_control("table-footer");
    assert!(w.rt.accessibility_action("table-footer", Action::Click, None));
    w.rt.frame(FRAME);
    assert!(kept.same(w.table(total)));
    assert!(w.table(empty).is_footer(2));
    assert_eq!(w.table(empty).rows, 3);
    assert!(w.table(entries).is_footer(3));
    assert_eq!(w.table(entries).rows, 4);
    w.shortcut('z');
    assert!(before.same(w.table(entries)));
    assert!(!w.table(empty).footer && kept.same(w.table(total)));
}

#[test]
fn fb2_full_tables_refuse_growth_and_messages_do_not_call_entries_totals() {
    let mut w = Window::open();
    let i = w.with_table("Orders", &FB2_ORDERS);
    w.go(i, 1, 1);
    w.rt.update(|s, _| {
        let t = &mut s.project_mut().tables[i];
        t.rows = layout::MAX_TABLE_ROWS;
        t.sheet.enter(Pos::new(1, t.rows - 1), "20");
    });
    let before = w.table(i).clone();
    w.act("footer");
    assert!(before.same(w.table(i)));
    assert!(w.rt.state.notice.unwrap().contains("row limit"));
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[i].footer = true;
        p.far = Some(Pos::new(1, 2));
        p.refresh();
    });
    w.act("total-sum");
    let message = w.rt.state.notice.unwrap();
    assert!(message.contains("cell already"));
    assert!(!message.contains("has a total"));
    assert_eq!(
        w.table(i)
            .sheet
            .input(Pos::new(1, layout::MAX_TABLE_ROWS - 1)),
        "20"
    );
}

#[test]
fn fb2_agent_footer_uses_the_same_rule_after_validating_all_arguments() {
    let mut w = Window::open();
    let i = w.with_table("Orders", &FB2_ORDERS);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[1].sheet.enter(A2, "=ROWS(Orders::A:A)");
        p.recalculate();
    });
    let before = w.table(i).clone();
    assert!(
        w.agent(
            "format_table",
            serde_json::json!({"table": "Orders", "footer_row": true, "widths": {"A": 801}})
        )
        .is_err()
    );
    assert!(before.same(w.table(i)));
    w.agent(
        "format_table",
        serde_json::json!({"table": "Orders", "footer_row": true}),
    )
    .unwrap();
    assert!(w.table(i).is_footer(3));
    assert_eq!(w.rt.state.project().results.value(1, A2), Value::Num(4.0));
    assert_eq!(w.table(i).sheet.input(Pos::new(1, 2)), "20");
    w.shortcut('z');
    assert!(before.same(w.table(i)));
}

const FB3_ORDERS: [[&str; 2]; 5] = [
    ["Item", "Amount"],
    ["First", "10"],
    ["Hidden", "40"],
    ["First", "20"],
    ["", ""],
];

fn fb3_footer<const N: usize>(w: &mut Window, data: &[[&str; N]]) -> usize {
    let i = w.with_table("Orders", data);
    w.go(i, (N - 1).min(1) as u32, 1);
    w.choose("footer");
    i
}

fn fb3_input(w: &Window, i: usize) -> &str {
    w.table(i).sheet.input(Pos::new(1, 4))
}

fn fb3_value(w: &Window, i: usize) -> Value {
    w.rt.state.project().results.value(i, Pos::new(1, 4))
}

fn fb3_said(w: &Window) -> &str {
    &w.rt.state.said.as_ref().unwrap().message
}

fn fb3_keep(w: &mut Window, i: usize, column: u32, values: &[&str]) {
    let keep = filters::Keep::Values(values.iter().map(|value| (*value).into()).collect());
    w.rt.update(|s, _| s.project_mut().keep_rows(i, column, Some(keep)));
}

#[test]
fn fb3_filtered_totals_follow_filters_including_hidden_end_rows() {
    for inferred in [false, true] {
        let mut w = Window::open();
        let i = fb3_footer(&mut w, &FB3_ORDERS);
        w.rt.update(|s, tx| s.command(if inferred { "filter:0:2" } else { "filter:0:1" }, tx));
        w.go(i, 1, if inferred { 4 } else { 1 });
        if !inferred {
            w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(1, 3)));
        }
        w.choose("total-sum");
        assert_eq!(fb3_input(&w, i), "=SUBTOTAL(109,B2:B4)");
        let shown = if inferred { 40.0 } else { 30.0 };
        assert_eq!(fb3_value(&w, i), Value::Num(shown));
        assert!(fb3_said(&w).contains("visible rows"));
        w.act("filter-clear");
        assert_eq!(fb3_value(&w, i), Value::Num(70.0));
    }
}

#[test]
fn fb3_filtered_totals_undo_and_reopen_without_losing_visibility() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    let i = fb3_footer(&mut w, &FB3_ORDERS);
    w.rt.update(|s, tx| s.command("filter:0:1", tx));
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(1, 3)));
    w.choose("total-sum");
    assert_eq!(fb3_input(&w, i), "=SUBTOTAL(109,B2:B4)");
    assert_eq!(w.table(i).rows, 5);
    assert!(fb3_said(&w).contains("visible rows"));
    w.shortcut('z');
    assert_eq!(fb3_input(&w, i), "");
    w.act("redo");
    w.rt.update(|s, _| {
        s.project_mut().tables[i]
            .sheet
            .set_note(Pos::new(1, 4), Some("Visible total"))
    });
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let mut w = file.open();
    assert_eq!(fb3_input(&w, i), "=SUBTOTAL(109,B2:B4)");
    assert_eq!(fb3_value(&w, i), Value::Num(30.0));
    assert_eq!(w.table(i).sheet.note(Pos::new(1, 4)), Some("Visible total"));
    w.act("filter-clear");
    assert_eq!(fb3_value(&w, i), Value::Num(70.0));
}

#[test]
fn fb3_filtered_body_totals_stay_out_of_charts_sorting_and_pivots() {
    let mut w = Window::open();
    let i = w.with_table("Orders", &FB3_ORDERS[..4]);
    w.go(i, 1, 1);
    w.rt.update(|s, tx| s.command("filter:1:filled", tx));
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(1, 3)));
    w.choose("total-sum");
    assert_eq!(w.table(i).closing_row(), Some(4));
    w.act("filter-clear");
    w.act("add-chart");
    assert_eq!(w.rt.state.project().charts[0].range.max.row, 3);
    w.go(i, 1, 1);
    w.choose("sort-up");
    assert_eq!(fb3_input(&w, i), "=SUBTOTAL(109,B2:B4)");
    w.go(i, 0, 0);
    w.act("add-pivot");
    let p = w.rt.state.project();
    let pivot = p.tables.len() - 1;
    assert_eq!(
        p.results
            .value(pivot, Pos::new(1, p.tables[pivot].rows - 1)),
        Value::Num(70.0)
    );
}

#[test]
fn fb3_all_total_commands_follow_visible_rows_and_keep_count_numeric() {
    for (id, code, filtered, all) in [
        ("total-sum", 109, 30.0, 70.0),
        ("total-average", 101, 15.0, 70.0 / 3.0),
        ("total-min", 105, 10.0, 10.0),
        ("total-max", 104, 20.0, 40.0),
        ("total-count", 102, 2.0, 3.0),
    ] {
        let mut w = Window::open();
        let i = fb3_footer(&mut w, &FB3_ORDERS);
        w.rt.update(|s, tx| s.command("filter:0:1", tx));
        w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(1, 3)));
        if id == "total-sum" {
            w.command('t', true);
        } else {
            w.choose(id);
        }
        assert_eq!(fb3_input(&w, i), format!("=SUBTOTAL({code},B2:B4)"));
        assert_eq!(fb3_value(&w, i), Value::Num(filtered));
        if id == "total-count" {
            let format = w.table(i).sheet.style(Pos::new(1, 4)).format;
            assert_eq!(format, Format::Number);
        }
        w.act("filter-clear");
        assert_eq!(fb3_value(&w, i), Value::Num(all));
    }
}

#[test]
fn fb3_hidden_only_runs_do_not_count_a_visible_closing_total_or_block_labels() {
    let mut w = Window::open();
    let i = w.with_table(
        "Orders",
        &[
            ["Item", "Amount"],
            ["First", "10"],
            ["Second", "20"],
            ["", "=SUM(B2:B3)"],
            ["", ""],
        ],
    );
    w.rt.update(|s, tx| s.command("filter:0:blank", tx));
    w.go(i, 1, 4);
    let before = w.table(i).clone();
    w.command('t', true);
    assert!(before.same(w.table(i)));
    assert!(w.rt.state.notice.unwrap().contains("Select numbers"));
}

#[test]
fn excel_filtered_column_totals_stay_live_on_reopening_and_revealing_rows() {
    for (command, code, filtered, all, edited) in [
        ("total-sum", 109, 30.0, 70.0, 65.0),
        ("total-average", 101, 15.0, 70.0 / 3.0, 65.0 / 3.0),
        ("total-min", 105, 10.0, 10.0, 5.0),
        ("total-max", 104, 20.0, 40.0, 40.0),
        ("total-count", 102, 2.0, 3.0, 3.0),
    ] {
        let mut w = Window::open();
        let i = fb3_footer(&mut w, &FB3_ORDERS);
        w.rt.update(|s, tx| s.command("filter:0:1", tx));
        w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(1, 3)));
        w.choose(command);
        let (bytes, _) = xlsx::workbook(w.rt.state.project()).unwrap();
        let parts = files_tests::excel_parts(&bytes);
        let xml = &parts[&format!("xl/worksheets/sheet{}.xml", i + 1)];
        let formula = format!("SUBTOTAL({code},B2:B4)");
        assert!(xml.contains(&format!("<f>{formula}</f><v>{filtered}</v>")));
        let (mut copy, _) = xlsx_read::read(&bytes, "Orders").unwrap();
        let total = Pos::new(1, 4);
        assert_eq!(copy.tables[i].sheet.input(total), format!("={formula}"));
        assert_eq!(copy.results.value(i, total), Value::Num(filtered));
        assert!(copy.tables[i].hidden_rows.remove(&2));
        copy.recalculate();
        assert_eq!(copy.results.value(i, total), Value::Num(all));
        copy.tables[i].sheet.enter(B2, "5");
        copy.recalculate();
        assert_eq!(copy.results.value(i, total), Value::Num(edited));
    }
}

#[test]
fn excel_subtotal_keeps_ambiguous_visibility_and_nested_inputs_as_values() {
    let mut w = Window::open();
    let i = fb3_footer(&mut w, &FB3_ORDERS);
    let p = w.rt.state.project_mut();
    for (input, middle) in [
        ("=SUBTOTAL(9,B2:B4)", "40"),
        ("=SUBTOTAL(109,B2:B4)", "=SUBTOTAL(109,B2:B2)"),
        ("=SUBTOTAL(109,B2:B4)", "1/5/2026"),
        ("=SUBTOTAL(109,B2:B4)", "=40"),
        ("=SUBTOTAL(109,B2:B2,B4:B4)", "40"),
        ("=SUBTOTAL(109,Revenue::B2:B4)", "40"),
        ("=SUBTOTAL(100+9,B2:B4)", "40"),
        ("=SUBTOTAL(109,B2:B4)+1", "40"),
        ("=AGGREGATE(9,1,B2:B4)", "40"),
    ] {
        p.tables[i].sheet.enter(Pos::new(1, 2), middle);
        p.tables[i].sheet.enter(Pos::new(1, 4), input);
        p.recalculate();
        let (bytes, notice) = xlsx::workbook(p).unwrap();
        let parts = files_tests::excel_parts(&bytes);
        let xml = &parts[&format!("xl/worksheets/sheet{}.xml", i + 1)];
        let cell = xml
            .split_once("<c r=\"B5\"")
            .unwrap()
            .1
            .split("</c>")
            .next()
            .unwrap();
        assert!(!cell.contains("<f") && cell.contains("<v>"), "{input}");
        assert!(notice.contains("formulas were exported as values"));
    }
}

#[test]
fn fb3_hidden_label_runs_leave_adjacent_visible_amounts_available() {
    let mut w = Window::open();
    let i = fb3_footer(&mut w, &FB3_ORDERS);
    w.rt.update(|s, tx| s.command("filter:0:2", tx));
    w.go(i, 0, 4);
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(1, 4)));
    w.choose("total-sum");
    assert_eq!(fb3_input(&w, i), "=SUBTOTAL(109,B2:B4)");
    assert_eq!(fb3_value(&w, i), Value::Num(40.0));
    assert!(w.table(i).sheet.input(Pos::new(0, 4)).is_empty());
}

#[test]
fn fb3_whole_headerless_columns_include_filtered_leading_records() {
    let mut w = Window::open();
    let i = fb3_footer(&mut w, &[["10"], ["20"], ["40"], [""]]);
    w.rt.update(|s, _| s.project_mut().tables[i].sheet.header = false);
    fb3_keep(&mut w, i, 0, &["20", "40"]);
    w.rt.frame(FRAME);
    w.rt.click(&format!("table-{i}-col-0"));
    w.choose("total-sum");
    let input = w.table(i).sheet.input(Pos::new(0, 3));
    assert_eq!(input, "=SUBTOTAL(109,A1:A3)");
    w.act("filter-clear");
    let p = w.rt.state.project();
    assert_eq!(p.results.value(i, Pos::new(0, 3)), Value::Num(70.0));
}

#[test]
fn fb3_visible_matches_do_not_replace_mismatched_single_range_totals() {
    let mut w = Window::open();
    let mut data = FB3_ORDERS;
    data[3][0] = "Last";
    let i = fb3_footer(&mut w, &data);
    w.rt.update(|s, _| {
        s.project_mut().tables[i]
            .sheet
            .enter(Pos::new(1, 4), "=SUM(B2:B3)")
    });
    fb3_keep(&mut w, i, 0, &["First", "Hidden"]);
    w.rt.frame(FRAME);
    w.rt.click(&format!("table-{i}-col-1"));
    w.choose("total-sum");
    assert_eq!(fb3_input(&w, i), "=SUM(B2:B3)");
    assert!(w.rt.state.notice.unwrap().contains("cell already"));
}

#[test]
fn fb3_mixed_totals_name_their_different_visibility_rules() {
    let mut w = Window::open();
    let i = fb3_footer(
        &mut w,
        &[
            ["Item", "Sales", "Costs"],
            ["First", "10", "1"],
            ["Hidden", "40", "4"],
            ["First", "20", "2"],
            ["", "", ""],
        ],
    );
    w.rt.update(|s, tx| s.command("filter:0:1", tx));
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(1, 3)));
    w.choose("total-sum");
    w.act("filter-clear");
    w.go(i, 1, 1);
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(2, 3)));
    w.choose("total-sum");
    assert!(fb3_said(&w).contains("Some totals follow visible rows"));
    assert!(fb3_said(&w).contains("others include all rows"));
    w.rt.update(|s, tx| s.command("filter:0:1", tx));
    w.rt.frame(FRAME);
    assert_eq!(fb3_value(&w, i), Value::Num(30.0));
    let p = w.rt.state.project();
    assert_eq!(p.results.value(i, Pos::new(2, 4)), Value::Num(7.0));
}

#[test]
fn fb3_matching_subtotals_below_data_do_not_block_adjacent_totals() {
    let mut w = Window::open();
    let i = w.with_table(
        "Orders",
        &[
            ["Item", "Sales", "Costs"],
            ["First", "10", "1"],
            ["Second", "20", "2"],
            ["Third", "40", "4"],
            ["", "", ""],
            ["", "", ""],
        ],
    );
    w.go(i, 1, 1);
    w.rt.update(|s, tx| s.command("filter:1:filled", tx));
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(1, 3)));
    w.choose("total-sum");
    w.act("filter-clear");
    w.go(i, 1, 5);
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(2, 5)));
    w.command('t', true);
    assert_eq!(fb3_input(&w, i), "=SUBTOTAL(109,B2:B4)");
    let p = w.rt.state.project();
    assert_eq!(p.tables[i].sheet.input(Pos::new(2, 4)), "=SUM(C2:C4)");
    assert_eq!(p.results.value(i, Pos::new(2, 4)), Value::Num(7.0));
}

#[test]
fn fb3b_repeating_from_the_result_or_next_blank_preserves_the_source() {
    for row in [4, 5] {
        let mut w = Window::open();
        let i = w.with_table(
            "Orders",
            &[
                ["Item", "Amount"],
                ["First", "10"],
                ["Second", ""],
                ["Third", "20"],
                ["", ""],
                ["", ""],
            ],
        );
        w.go(i, 1, 1);
        w.rt.update(|s, tx| s.command("filter:1:filled", tx));
        w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(1, 3)));
        w.choose("total-sum");
        w.rt.update(|s, _| {
            let p = s.project_mut();
            p.tables[i]
                .sheet
                .restyle(Rect::cell(Pos::new(1, 4)), |style| {
                    style.format = Format::Number;
                    style.decimals = Some(3);
                });
            p.recalculate();
        });
        w.act("filter-clear");
        w.go(i, 1, row);
        w.choose("total-average");
        assert_eq!(fb3_input(&w, i), "=SUBTOTAL(101,B2:B4)");
        assert_eq!(fb3_value(&w, i), Value::Num(15.0));
        assert_eq!(
            w.rt.state.project().results.display(i, Pos::new(1, 4)),
            "15.000"
        );
        assert_eq!(w.table(i).rows, 6);
    }
}

#[test]
fn fb3b_ineligible_prior_sources_are_skipped_without_widening() {
    for whole in [false, true] {
        let mut w = Window::open();
        let i = fb3_footer(
            &mut w,
            &[
                ["Region", "Fees", "Sales"],
                ["East", "10", "1"],
                ["East", "20", "2"],
                ["West", "40", "4"],
                ["", "", ""],
            ],
        );
        w.rt.update(|s, tx| s.command("filter:0:filled", tx));
        w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(1, 2)));
        w.choose("total-sum");
        fb3_keep(&mut w, i, 0, &["West"]);
        if whole {
            w.go(i, 0, 0);
            w.shortcut('a');
        } else {
            w.go(i, 1, 4);
            w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(2, 4)));
        }
        w.choose("total-sum");
        assert_eq!(fb3_input(&w, i), "=SUBTOTAL(109,B2:B3)");
        let p = w.rt.state.project();
        assert_eq!(p.results.value(i, Pos::new(2, 4)), Value::Num(4.0));
        w.act("filter-clear");
        assert_eq!(fb3_value(&w, i), Value::Num(30.0));
    }
}

#[test]
fn fb3b_legacy_split_totals_keep_the_span_notes_undo_and_reopening() {
    for (middle, expected) in [("40", 70.0), ("", 30.0)] {
        let file = persistence_tests::Workspace::new();
        let mut w = file.open();
        let mut data = FB3_ORDERS;
        data[2][1] = middle;
        let i = fb3_footer(&mut w, &data);
        w.rt.update(|s, _| {
            let p = s.project_mut();
            p.tables[i].sheet.enter(Pos::new(1, 4), "=SUM(B2:B2,B4:B4)");
            p.tables[i]
                .sheet
                .set_note(Pos::new(1, 4), Some("Keep this note"));
            p.recalculate();
        });
        w.go(i, 1, 4);
        w.command('t', true);
        assert_eq!(fb3_input(&w, i), "=SUM(B2:B4)");
        assert_eq!(fb3_value(&w, i), Value::Num(expected));
        w.shortcut('z');
        assert_eq!(fb3_input(&w, i), "=SUM(B2:B2,B4:B4)");
        w.act("redo");
        w.rt.update(|s, tx| s.leave(tx));
        drop(w);
        let w = file.open();
        assert_eq!(fb3_input(&w, i), "=SUM(B2:B4)");
        assert_eq!(fb3_value(&w, i), Value::Num(expected));
        assert_eq!(
            w.table(i).sheet.note(Pos::new(1, 4)),
            Some("Keep this note")
        );
    }
}

#[test]
fn fb3b_single_cell_spelling_and_handwritten_multi_subtotals_stay_safe() {
    for row in [1, 2] {
        let mut w = Window::open();
        let i = w.with_table(
            "Orders",
            &[["Item", "Sales", "Costs"], ["x", "10", "5"], ["", "", ""]],
        );
        w.go(i, 1, 2);
        w.choose("total-sum");
        assert_eq!(w.table(i).sheet.input(Pos::new(1, 2)), "=SUM(B2)");
        w.rt.update(|s, tx| s.command("filter:1:filled", tx));
        w.go(i, 1, row);
        w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(2, 2)));
        w.choose("total-sum");
        let p = w.rt.state.project();
        assert_eq!(p.tables[i].sheet.input(Pos::new(1, 2)), "=SUM(B2)");
        assert_eq!(p.results.value(i, Pos::new(2, 2)), Value::Num(5.0));
    }
    for input in [
        "=B2*2",
        "=SUM(B2:B3)",
        "=SUBTOTAL(109,B2:B2,B4:B4)",
        "=SUM(B2:B3,B3:B4)",
    ] {
        let mut w = Window::open();
        let i = fb3_footer(&mut w, &FB3_ORDERS);
        w.rt.update(|s, _| {
            let p = s.project_mut();
            p.tables[i].sheet.enter(Pos::new(1, 4), input);
            p.recalculate();
        });
        w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(1, 3)));
        w.choose("total-sum");
        assert_eq!(fb3_input(&w, i), input);
        assert!(w.rt.state.notice.unwrap().contains("cell already"));
    }
}

#[test]
fn fb3b_provisional_positions_do_not_take_an_intermediate_subtotals_source() {
    let mut w = Window::open();
    let i = w.with_table(
        "Orders",
        &[
            ["Item", "Amount"],
            ["First", "10"],
            ["Second", "20"],
            ["Third", "40"],
            ["Group", "=SUBTOTAL(109,B2:B4)"],
            ["Last", "50"],
        ],
    );
    w.go(i, 1, 2);
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(1, 3)));
    w.choose("total-sum");
    let p = w.rt.state.project();
    assert_eq!(p.tables[i].sheet.input(Pos::new(1, 6)), "=SUM(B3:B4)");
    assert_eq!(p.results.value(i, Pos::new(1, 6)), Value::Num(60.0));
    assert_eq!(
        p.tables[i].sheet.input(Pos::new(1, 4)),
        "=SUBTOTAL(109,B2:B4)"
    );
}

#[test]
fn fb3b_unfiltered_hidden_rows_do_not_make_adjacent_totals_inconsistent() {
    let mut w = Window::open();
    w.go(0, 1, 1);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].sheet.enter(Pos::new(2, 5), "");
        p.tables[0].hidden_rows.insert(2);
        p.recalculate();
        p.far = Some(Pos::new(2, 4));
    });
    w.choose("total-sum");
    assert!(w.table(0).sheet.input(Pos::new(2, 5)).is_empty());
    assert_eq!(w.table(0).sheet.input(Pos::new(1, 5)), "=SUM(B2:B5)");
    assert!(w.rt.state.notice.unwrap().contains("cell already"));
}

#[test]
fn fb3b_one_cell_range_after_deleting_an_order_reuses_the_total() {
    let mut w = Window::open();
    let i = w.with_table(
        "Orders",
        &[
            ["Item", "Sales", "Costs"],
            ["First", "10", "5"],
            ["Second", "20", "7"],
            ["", "", ""],
        ],
    );
    w.go(i, 1, 1);
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(1, 2)));
    w.choose("total-sum");
    w.go(i, 0, 2);
    w.choose("delete-rows");
    assert_eq!(w.table(i).sheet.input(Pos::new(1, 2)), "=SUM(B2:B2)");
    w.go(i, 1, 2);
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(2, 2)));
    w.choose("total-sum");
    let p = w.rt.state.project();
    assert_eq!(p.tables[i].sheet.input(Pos::new(1, 2)), "=SUM(B2:B2)");
    assert_eq!(p.results.value(i, Pos::new(2, 2)), Value::Num(5.0));
}

/// The sample's first table with a plain number in its last row, marked as a footer.
fn closed() -> Canvas {
    let mut s = Canvas::new();
    s.initial_layout = false;
    s.project_mut().active = (0, A2);
    s.act("footer", &mut Tx::default());
    let p = s.project_mut();
    for (row, input) in ["Key", "3", "1", "2", "", "6"].into_iter().enumerate() {
        p.tables[0].sheet.enter(Pos::new(0, row as u32), input);
    }
    p.recalculate();
    s
}

fn column(s: &Canvas) -> Vec<&str> {
    let t = &s.project().tables[0];
    (0..t.rows).map(|r| t.sheet.input(Pos::new(0, r))).collect()
}

#[test]
fn a_footer_stays_last_when_rows_are_sorted_filtered_or_added() {
    let mut s = closed();
    let tx = &mut Tx::default();
    s.command("sort-up:0", tx);
    assert_eq!(column(&s), ["Key", "1", "2", "3", "", "6"]);
    s.command("filter:0:1", tx);
    let t = &s.project().tables[0];
    assert_eq!(t.visible_rows().collect::<Vec<_>>(), [0, 1, 5]);
    s.command("filter-clear", tx);

    // From the footer itself, a new row goes above it.
    s.project_mut().active.1 = Pos::new(0, 5);
    s.command("row-below", tx);
    assert_eq!(column(&s), ["Key", "1", "2", "3", "", "", "6"]);
    // Typing in the row before it adds none.
    s.project_mut().active.1 = Pos::new(0, 5);
    s.begin(crate::edit::Place::Cell, Some("9"), tx);
    s.enter(false, tx);
    assert_eq!(column(&s), ["Key", "1", "2", "3", "", "9", "6"]);
}

#[test]
fn a_footer_is_not_overwritten_and_not_replaced_by_the_row_above() {
    let mut s = closed();
    let tx = &mut Tx::default();
    s.project_mut().active.1 = Pos::new(0, 3);
    s.paste("7\n8\n9\n10", tx);
    assert_eq!(column(&s), ["Key", "3", "1", "7", "8", "9", "10", "6"]);
    let p = s.project_mut();
    p.active.1 = Pos::new(0, 1);
    p.far = Some(Pos::new(0, 7));
    assert_eq!(p.summary().sum, 38.0);
    // B follows A down to the last row before it.
    p.far = None;
    let b2 = Rect::cell(Pos::new(1, 1));
    assert_eq!(p.tables[0].alongside(b2).max, Pos::new(1, 6));

    // Cells on their way from elsewhere stay where they are.
    p.tables[1].sheet.enter(A2, "=Revenue::A8");
    p.recalculate();
    (p.active, p.far) = ((1, A2), Some(Pos::new(0, 2)));
    s.copy(true, tx);
    let shown = |row| s.project().results.display(1, Pos::new(0, row));
    let text = [shown(1), shown(2)].join("\n");
    s.project_mut().active = (0, Pos::new(0, 6));
    s.project_mut().far = None;
    s.paste(&text, tx);
    assert!(s.notice.is_some());
    assert_eq!(column(&s), ["Key", "3", "1", "7", "8", "9", "10", "6"]);
    assert_eq!(s.project().tables[1].sheet.input(A2), "=Revenue::A8");

    s.project_mut().active.1 = Pos::new(0, 7);
    s.act("header-col", tx);
    s.command("delete-rows", tx);
    let t = &s.project().tables[0];
    assert_eq!((t.footer, t.header_col, t.rows), (false, true, 7));
    s.project_mut().active.1 = A2;
    s.command("delete-cols", tx);
    assert!(!s.project().tables[0].header_col);
}

#[test]
fn pulling_the_grip_adds_rows_above_the_footer_and_formulas_follow_it() {
    let mut w = Window::open();
    let total = |s: &Canvas| s.project().tables[0].sheet.input(Pos::new(1, 7)).to_owned();
    let own = |s: &Canvas| s.project().tables[0].sheet.input(Pos::new(2, 7)).to_owned();
    w.rt.update(|s, tx| {
        s.project_mut().active = (0, A2);
        s.act("footer", tx);
        let p = s.project_mut();
        p.tables[1].sheet.enter(A2, "=Revenue::B6");
        let other = "=SUM(Revenue::C2:C5,Summary::C2:C5)";
        p.tables[0].sheet.enter(Pos::new(2, 5), other);
        p.recalculate();
    });
    w.rt.frame(FRAME);
    let (x, y) = w.at("table-0-resize");
    w.drag((x, y), (x, y + 68.0));
    let p = w.rt.state.project();
    assert_eq!(
        (p.tables[0].rows, total(&w.rt.state)),
        (8, "=SUM(B2:B7)".into())
    );
    assert_eq!(p.tables[1].sheet.input(A2), "=Revenue::B8");
    assert_eq!(own(&w.rt.state), "=SUM(Revenue::C2:C7,Summary::C2:C5)");
    assert_eq!(p.tables[0].sheet.input(A5), "Events");
    w.rt.update(|s, tx| s.act("undo", tx));
    assert_eq!(w.rt.state.project().tables[0].rows, 6);
}

#[test]
fn headers_and_footers_are_saved_and_undone_and_charts_leave_totals_out() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.update(|s, tx| {
        s.project_mut().active = (0, A2);
        s.act("footer", tx);
        s.act("header-col", tx);
    });
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    let set = |s: &Canvas| {
        (
            s.project().tables[0].header_col,
            s.project().tables[0].footer,
        )
    };
    assert_eq!(set(&w.rt.state), (true, true));
    let all = Rect::new(Pos::new(0, 0), Pos::new(1, 5));
    let shown = |s: &Canvas| charts::plotted(s.project(), 0, all);
    assert_eq!(shown(&w.rt.state), [1, 2, 3, 4]);
    let mut copy = w.rt.state.project().tables[0].clone();
    assert!(copy.same(&w.rt.state.project().tables[0]));
    copy.footer = false;
    assert!(!copy.same(&w.rt.state.project().tables[0]));
    for id in ["header-col", "undo"] {
        w.rt.frame(FRAME);
        w.rt.update(|s, tx| s.act(id, tx));
    }
    assert_eq!(set(&w.rt.state), (true, true));
}

#[test]
fn an_empty_footer_moves_up_with_the_grip_but_never_onto_a_filled_row() {
    let mut s = closed();
    let p = s.project_mut();
    for (row, input) in ["", "", "9"].into_iter().enumerate() {
        let at = |col| Pos::new(col, 3 + row as u32);
        (0..p.tables[0].cols).for_each(|col| p.tables[0].sheet.enter(at(col), ""));
        p.tables[0].sheet.enter(at(0), input);
    }
    p.tables[1]
        .sheet
        .clear(Rect::new(Pos::new(0, 0), Pos::new(9, 9)));
    p.recalculate();
    assert_eq!(p.minimum_size(0).1, 6);
    p.tables[0].sheet.enter(Pos::new(0, 5), "");
    assert_eq!(p.minimum_size(0).1, 4);
    p.tables[0].footer = false;
    assert_eq!(p.minimum_size(0).1, 3);
}

fn preview_rect(w: &Window, table: usize) -> [f32; 4] {
    w.rt.presented(&format!("table-{table}-footer-preview"))
        .unwrap()
        .0
}

#[test]
fn polish_footer_preview_matches_tall_footers_and_frozen_headers() {
    for zoom in [0.5, 2.0] {
        let mut w = Window::open();
        w.rt.set_system_screen_reader(true);
        w.rt.set_viewport((2300.0, 1800.0), 2.0);
        w.rt.click("table-0-B2");
        w.run("footer");
        w.rt.update(|s, tx| {
            let t = &mut s.project_mut().tables[0];
            t.freeze_row = true;
            t.freeze_col = true;
            t.heights.insert(5, 72.0);
            t.hidden_rows.insert(3);
            t.sheet.restyle(Rect::new(B2, Pos::new(3, 4)), |style| {
                style.size = Some(24);
                style.wrap = true;
            });
            s.project_mut().recalculate();
            s.zoom_at(zoom, [24.0; 2], tx);
        });
        w.rt.frame(FRAME);
        let (x, y) = w.at("table-0-add-row");
        w.rt.pointer_down(x, y);
        w.rt.pointer_move(x, y + 68.0 * zoom);
        w.rt.frame(FRAME);
        let preview = preview_rect(&w, 0);
        let t = &w.rt.state.project().tables[0];
        assert_eq!(t.rows, 8);
        assert_eq!(t.sheet.input(Pos::new(1, 5)), "=SUM(B2:B5)");
        assert!(w.rt.accessibility_tree().nodes.iter().any(|(_, node)| {
            node.label()
                .is_some_and(|text| text.contains("Footer row will move to row 8"))
        }));
        w.rt.pointer_up(x, y + 68.0 * zoom);
        w.rt.frame(FRAME);
        assert!(w.rt.find("table-0-footer-preview").is_none());
        let footer = w.rt.presented("table-0-B8").unwrap().0;
        assert!(
            (preview[1] - footer[1]).abs() < 1.0,
            "{zoom}: {preview:?}, {footer:?}"
        );
        assert_eq!(
            w.rt.state.project().tables[0].sheet.input(Pos::new(1, 7)),
            "=SUM(B2:B7)"
        );
        w.shortcut('z');
        assert_eq!(w.rt.state.project().tables[0].rows, 6);
    }
}

#[test]
fn polish_footer_preview_filters_blanks_and_speaks_each_position_once() {
    let mut w = Window::open();
    w.rt.set_system_screen_reader(true);
    w.rt.click("table-0-B2");
    w.run("footer");
    w.menu("table-0-col-0", "filter:0:1");
    w.rt.take_announcements();
    let (x, y) = w.at("table-0-add-row");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x, y + 68.0);
    w.rt.frame(FRAME);
    let before = preview_rect(&w, 0);
    let said = w.rt.take_announcements();
    assert_eq!(
        said.iter()
            .filter(|(text, _)| text.contains("Footer row will move to row 8"))
            .count(),
        1
    );
    w.rt.pointer_move(x, y + 70.0);
    w.rt.frame(FRAME);
    assert!(w.rt.take_announcements().is_empty());
    w.rt.wheel_event(WheelEvent::new(0.0, -40.0).precise(true).at(x, y + 70.0));
    w.rt.frame(FRAME);
    let after = preview_rect(&w, 0);
    assert!((after[1] - before[1] + 40.0).abs() < 1.0);
    w.rt.pointer_up(x, y + 70.0);
    w.rt.frame(FRAME);
    let footer = w.rt.presented("table-0-B8").unwrap().0;
    assert!((after[1] - footer[1]).abs() < 1.0);
    assert_eq!(
        w.rt.state.project().tables[0]
            .visible_rows()
            .collect::<Vec<_>>(),
        [0, 1, 7]
    );
}

#[test]
fn polish_footer_preview_scroll_reveals_the_marker_and_escape_restores_everything() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.set_system_screen_reader(true);
    w.rt.set_viewport((1000.0, 500.0), 2.0);
    w.run("new");
    w.keys("Short\n");
    w.rt.update(|s, _| {
        let t = &mut s.project_mut().tables[0];
        (t.cols, t.rows, t.footer) = (1, 3, true);
        t.position.set([24.0; 2]);
        for (row, input) in ["Amount", "$4", "=SUM(A2:A2)"].into_iter().enumerate() {
            t.sheet.enter(Pos::new(0, row as u32), input);
        }
        t.sheet.restyle(Rect::cell(Pos::new(0, 1)), |style| {
            style.size = Some(36);
            style.wrap = true;
        });
        s.project_mut().recalculate();
    });
    w.rt.frame(FRAME);
    w.rt.click("table-0-A2");
    let (x, y) = w.at("table-0-add-row");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x, y + 68.0);
    w.rt.frame(FRAME);
    let visible = |w: &Window| {
        w.rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("table-0-footer-preview"))
            .map_or(0.0, |e| e.visible[3])
    };
    let before = visible(&w);
    w.rt.wheel_event(WheelEvent::new(0.0, -80.0).precise(true).at(x, y + 68.0));
    w.rt.frame(FRAME);
    assert!(visible(&w) > before + 10.0);
    w.rt.take_announcements();
    w.press(Key::Escape);
    w.rt.pointer_up(x, y + 68.0);
    w.rt.frame(1.0);
    assert!(w.rt.find("table-0-footer-preview").is_none());
    assert_eq!(
        w.rt.take_announcements()
            .iter()
            .filter(|(text, _)| text == "Resize canceled. Footer row is row 3.")
            .count(),
        1
    );
    let t = &w.rt.state.project().tables[0];
    assert_eq!(t.rows, 3);
    assert_eq!(t.sheet.input(Pos::new(0, 2)), "=SUM(A2:A2)");
    drop(w);
    assert_eq!(file.open().rt.state.project().tables[0].rows, 3);
}

#[test]
fn polish_footer_preview_corrects_voiceover_when_the_drag_returns_to_its_start() {
    let mut w = Window::open();
    w.rt.set_system_screen_reader(true);
    w.rt.click("table-0-B2");
    w.run("footer");
    let (x, y) = w.at("table-0-add-row");
    w.rt.take_announcements();
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x, y + 18.0);
    w.rt.frame(FRAME);
    assert!(
        w.rt.take_announcements()
            .iter()
            .any(|(text, _)| text.contains("row 7"))
    );
    w.rt.pointer_move(x, y + 16.0);
    w.rt.frame(FRAME);
    assert!(w.rt.find("table-0-footer-preview").is_none());
    assert_eq!(
        w.rt.take_announcements()
            .iter()
            .filter(|(text, _)| text == "Footer row stays in row 6.")
            .count(),
        1
    );
    w.rt.pointer_up(x, y + 16.0);
    w.rt.frame(FRAME);
    assert!(w.rt.take_announcements().is_empty());
    assert_eq!(w.rt.state.project().tables[0].rows, 6);
}

#[test]
fn polish_footer_preview_dismisses_a_refused_paste_notice() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.run("footer");
    w.rt.frame(0.6);
    w.drag(w.at("table-0-B2"), w.at("table-0-B3"));
    w.shortcut('x');
    w.rt.click("table-0-B5");
    w.shortcut('v');
    assert!(w.rt.state.notice.is_some());
    let (x, y) = w.at("table-0-add-row");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x, y + 18.0);
    w.rt.frame(FRAME);
    assert!(w.rt.state.notice.is_none());
    assert!(w.rt.find("table-0-footer-preview").is_some());
    w.press(Key::Escape);
    w.rt.pointer_up(x, y + 18.0);
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().tables[0].rows, 6);
}

#[test]
fn inserted_column_totals_keep_formats_skip_occupied_cells_and_save_as_one_step() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.set_system_screen_reader(true);
    w.rt.update(|s, _| {
        s.project_mut().tables[0]
            .sheet
            .enter(Pos::new(1, 5), "$100");
        s.project_mut().tables[0]
            .sheet
            .enter(Pos::new(2, 5), "$200");
        s.project_mut().tables[0]
            .sheet
            .restyle(Rect::new(Pos::new(2, 1), Pos::new(2, 4)), |style| {
                style.decimals = Some(0)
            })
    });
    w.drag(w.at("table-0-B2"), w.at("table-0-C5"));
    w.tool("total-sum");
    let p = w.rt.state.project();
    assert_eq!(p.tables[0].rows, 7);
    assert_eq!(p.range().to_string(), "B7:C7");
    assert_eq!(p.tables[0].sheet.input(Pos::new(1, 5)), "$100");
    for (col, formula, shown) in [
        (1, "=SUM(B2:B5)", "$12,000.00"),
        (2, "=SUM(C2:C5)", "$5,200"),
    ] {
        assert_eq!(p.tables[0].sheet.input(Pos::new(col, 6)), formula);
        assert_eq!(p.results.display(0, Pos::new(col, 6)), shown);
    }
    assert!(w.rt.state.editing.is_none());
    let spoken = w.rt.take_announcements();
    assert!(spoken.iter().any(|(text, _)| text.contains("B7:C7")));
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[0].rows, 6);
    assert_eq!(w.table(0).sheet.input(Pos::new(1, 6)), "");
    let mut redo = KeyEvent::from(Key::Command('z'));
    redo.mods = Mods::CMD | Mods::SHIFT;
    w.rt.key(redo);
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().tables[0].rows, 7);
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    let p = w.rt.state.project();
    assert_eq!(p.range().to_string(), "B7:C7");
    assert_eq!(p.results.display(0, Pos::new(1, 6)), "$12,000.00");
}

#[test]
fn empty_selected_cells_infer_each_column_for_all_totals_and_the_sum_shortcut() {
    for (id, function, value) in [
        ("total-sum", "SUM", 60.0),
        ("total-average", "AVERAGE", 20.0),
        ("total-min", "MIN", 10.0),
        ("total-max", "MAX", 30.0),
        ("total-count", "COUNT", 3.0),
    ] {
        let mut w = Window::open();
        w.rt.click("add-table");
        w.rt.click("table-2-B2");
        w.rt.update(|_, tx| tx.copy("$10\t2\n$20\t4\n$30\t6"));
        w.shortcut('v');
        w.rt.click("table-2-B1");
        w.keys("999\n");
        w.drag(w.at("table-2-B5"), w.at("table-2-C5"));
        if id == "total-sum" {
            let mut key = KeyEvent::from(Key::Command('t'));
            key.mods = Mods::CMD | Mods::SHIFT;
            w.rt.key(key);
            w.rt.frame(FRAME);
        } else {
            w.choose(id);
        }
        let p = w.rt.state.project();
        assert_eq!(
            p.tables[2].sheet.input(Pos::new(1, 4)),
            format!("={function}(B2:B4)")
        );
        assert_eq!(p.results.value(2, Pos::new(1, 4)), Value::Num(value));
        assert_eq!(p.range().to_string(), "B5:C5");
        assert!(w.rt.state.editing.is_none());
        assert_eq!(p.tables[2].total_row(&p.results, 2), Some(4));
        if id == "total-count" {
            assert_eq!(p.results.display(2, Pos::new(1, 4)), "3");
        }
        w.shortcut('z');
        w.rt.click("table-2-B3");
        w.press(Key::Backspace);
        w.rt.click("table-2-B5");
        w.shortcut('k');
        w.keys("total: sum\n");
        assert_eq!(w.table(2).sheet.input(Pos::new(1, 4)), "=SUM(B4)");
    }
}

#[test]
fn row_totals_grow_to_the_right_and_single_empty_cells_find_the_left_run() {
    for empty in [false, true] {
        let mut w = Window::open();
        w.rt.click("add-table");
        w.rt.click("table-2-B2");
        w.rt.update(|_, tx| tx.copy("1\t2\t3"));
        w.shortcut('v');
        if empty {
            w.rt.click("table-2-add-column");
            w.rt.click("table-2-E1");
            w.keys("900\n");
            w.rt.click("table-2-E2");
        } else {
            w.rt.click("table-2-A2");
            w.drag(w.at("table-2-B2"), w.at("table-2-D2"));
        }
        assert_eq!(
            w.rt.state.project().range().to_string(),
            if empty { "E2" } else { "B2:D2" }
        );
        w.tool("total-sum");
        let p = w.rt.state.project();
        assert_eq!((p.tables[2].cols, p.tables[2].rows), (5, 6));
        assert_eq!(p.tables[2].sheet.input(Pos::new(4, 1)), "=SUM(B2:D2)");
        assert_eq!(p.results.value(2, Pos::new(4, 1)), Value::Num(6.0));
        assert_eq!(p.range().to_string(), "E2");
        assert!(w.rt.state.editing.is_none());
        w.rt.click("table-2-add-column");
        w.rt.update(|s, _| {
            s.project_mut().tables[2].hidden_cols.insert(5);
        });
        w.drag(w.at("table-2-B2"), w.at("table-2-D2"));
        w.tool("total-sum");
        let p = w.rt.state.project();
        assert_eq!(p.tables[2].sheet.input(Pos::new(4, 1)), "=SUM(B2:D2)");
        assert_eq!(p.tables[2].sheet.input(Pos::new(6, 1)), "=SUM(B2:D2)");
        assert_eq!(p.range().to_string(), "G2");
    }
}

#[test]
fn totals_use_empty_footers_and_refuse_full_footers_and_table_limits() {
    let mut w = Window::open();
    w.rt.click("table-0-A1");
    w.choose("total-sum");
    assert!(w.rt.state.notice.unwrap().contains("Select numbers"));
    w.rt.click("table-0-B2");
    w.choose("footer");
    w.rt.click("table-0-B6");
    w.press(Key::Backspace);
    w.drag(w.at("table-0-B2"), w.at("table-0-C5"));
    w.tool("total-average");
    assert!(w.rt.state.notice.unwrap().contains("cell already"));
    assert_eq!(w.table(0).sheet.input(Pos::new(1, 5)), "");
    w.rt.click("table-0-C6");
    w.press(Key::Backspace);
    w.drag(w.at("table-0-B2"), w.at("table-0-C6"));
    w.tool("total-average");
    let p = w.rt.state.project();
    assert_eq!(p.tables[0].rows, 6);
    assert_eq!(p.range().to_string(), "B6:C6");
    assert_eq!(p.tables[0].sheet.input(Pos::new(1, 5)), "=AVERAGE(B2:B5)");
    w.shortcut('z');
    assert_eq!(w.table(0).sheet.input(Pos::new(1, 5)), "");
    for columns in [false, true] {
        let mut w = Window::open();
        w.rt.update(|s, _| {
            let p = s.project_mut();
            if columns {
                p.tables[0].cols = layout::MAX_TABLE_COLS;
                p.far = Some(Pos::new(layout::MAX_TABLE_COLS - 1, 1));
            } else {
                p.tables[0].rows = layout::MAX_TABLE_ROWS;
                p.tables[0]
                    .sheet
                    .enter(Pos::new(1, layout::MAX_TABLE_ROWS - 1), "1");
                p.far = Some(Pos::new(1, layout::MAX_TABLE_ROWS - 1));
            }
            p.active = (0, B2);
            p.recalculate();
        });
        w.rt.frame(FRAME);
        w.choose("total-sum");
        assert!(w.rt.state.notice.unwrap().contains("no room"));
        assert_eq!(w.table(0).sheet.input(B2), "$4800");
    }
}

#[test]
fn totals_reuse_closing_cells_and_preserve_edits_and_safe_selections() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("=1+2");
    w.command('t', true);
    for id in "total-sum total-average total-min total-max total-count".split_whitespace() {
        w.choose(id);
    }
    assert_eq!(w.rt.state.input.text, "=1+2");
    assert!(w.rt.state.editing.is_some());
    w.press(Key::Escape);
    w.rt.click("table-0-col-1");
    w.command('t', true);
    let p = w.rt.state.project();
    assert_eq!(p.range().to_string(), "B6");
    assert_eq!(p.results.value(0, Pos::new(1, 5)), Value::Num(12000.0));
    w.rt.click("table-0-add-row");
    w.rt.click("table-0-B7");
    w.choose("total-sum");
    assert_eq!(w.rt.state.project().range().to_string(), "B6");
    let message = &w.rt.state.said.as_ref().unwrap().message;
    assert!(message.contains("same totals"));
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[0].rows, 6);
    w.with_table(
        "N",
        &[
            ["K", "A", "Gap", "B"],
            ["x", "1", "x", "2"],
            ["x", "3", "x", "4"],
            ["", "", "9", ""],
        ],
    );
    w.choose("footer");
    w.go(2, 0, 0);
    w.drag(w.at("table-2-B2"), w.at("table-2-D3"));
    w.tool("total-sum");
    w.press(Key::Backspace);
    assert_eq!(w.table(2).sheet.input(Pos::new(2, 3)), "9");
    w.rt.update(|s, _| {
        let t = &mut s.project_mut().tables[2];
        t.sheet.enter(Pos::new(2, 3), "");
        t.sheet.set_note(Pos::new(2, 3), Some("Keep this note"));
    });
    w.drag(w.at("table-2-B2"), w.at("table-2-D3"));
    w.tool("total-sum");
    w.press(Key::Backspace);
    assert_eq!(
        w.table(2).sheet.note(Pos::new(2, 3)),
        Some("Keep this note")
    );
}
#[test]
fn totals_find_runs_across_hidden_rows_columns_and_filters() {
    for mode in 0..3 {
        let mut w = Window::open();
        w.with_table(
            "N",
            &[
                ["K", "N", "N", ""],
                ["10", "10", "30", ""],
                ["no", "20", "", ""],
                ["10", "30", "", ""],
                ["", "", "", ""],
            ],
        );
        w.rt.update(|s, _| {
            let p = s.project_mut();
            match mode {
                0 => p.tables[2].hidden_rows.extend([0, 2]),
                1 => {
                    p.tables[2].filter = Some(
                        serde_json::from_str(r#"{"columns":[[0,{"Without":["no"]}]]}"#).unwrap(),
                    )
                }
                _ => p.tables[2].hidden_cols.extend([1]),
            }
            p.recalculate();
        });
        let (col, row) = if mode == 2 { (3, 1) } else { (1, 4) };
        w.go(2, col, row);
        w.choose("total-average");
        let p = w.rt.state.project();
        assert_eq!(p.results.value(2, p.active.1), Value::Num(20.0));
        if mode < 2 {
            assert_eq!(p.tables[2].total_row(&p.results, 2), Some(4));
        }
    }
}
#[test]
fn a_single_vertical_footer_total_stretches_and_hidden_footers_are_not_full() {
    let mut w = Window::open();
    w.with_table("N", &[["K", "N"], ["x", "10"], ["", ""]]);
    w.choose("footer");
    w.go(2, 1, 2);
    w.choose("total-sum");
    w.choose("row-below");
    w.go(2, 1, 2);
    w.keys("20\n");
    assert_eq!(w.table(2).sheet.input(Pos::new(1, 3)), "=SUM(B2:B3)");
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[2].sheet.enter(Pos::new(1, 3), "");
        p.tables[2].hidden_rows.insert(3);
        p.recalculate();
    });
    w.drag(w.at("table-2-B2"), w.at("table-2-B3"));
    w.choose("total-average");
    assert!(w.rt.state.notice.unwrap().contains("Show the closing row"));
}
#[test]
fn totals_of_control_cells_use_a_plain_number_format() {
    for id in ["rating", "checkbox"] {
        let mut w = Window::open();
        w.rt.click("add-table");
        w.go(2, 0, 1);
        w.choose(id);
        w.keys(if id == "checkbox" { "TRUE\n" } else { "3\n" });
        w.choose("total-sum");
        if id == "checkbox" {
            assert!(w.rt.state.notice.unwrap().contains("Select numbers"));
            assert_eq!(w.table(2).sheet.input(Pos::new(0, 2)), "");
            continue;
        }
        let style = w.table(2).sheet.style(Pos::new(0, 2));
        assert_eq!(style.format, Format::Number);
    }
}

#[test]
fn totals_leave_hidden_rows_out() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].hidden_rows.insert(2);
        p.recalculate();
    });
    w.rt.frame(FRAME);
    w.drag(w.at("table-0-B2"), w.at("table-0-B4"));
    w.tool("total-sum");
    let p = w.rt.state.project();
    assert_eq!(p.tables[0].sheet.input(Pos::new(1, 6)), "");
    assert!(w.rt.state.notice.unwrap().contains("already"));
}

#[test]
fn totals_below_runs_are_put_below_all_data_not_into_a_gap() {
    let mut w = Window::open();
    let i = w.with_table(
        "Amounts",
        &[
            ["Kind", "Amount"],
            ["Tea", "10"],
            ["Coffee", "20"],
            ["", ""],
            ["Milk", "30"],
        ],
    );
    w.go(i, 1, 3);
    w.choose("total-sum");
    let p = w.rt.state.project();
    assert_eq!(p.tables[i].sheet.input(Pos::new(1, 3)), "");
    assert_eq!(p.tables[i].sheet.input(Pos::new(1, 5)), "=SUM(B2:B3)");
}

#[test]
fn totals_ignore_hidden_filled_cells_when_finding_empty_selected_targets() {
    let mut w = Window::open();
    let i = w.with_table(
        "Amounts",
        &[
            ["Kind", "Amount", "Hidden", "Other"],
            ["Tea", "10", "99", "1"],
            ["Coffee", "20", "99", "2"],
            ["", "", "99", ""],
        ],
    );
    w.rt.update(|s, _| _ = s.project_mut().tables[i].hidden_cols.insert(2));
    w.go(i, 1, 3);
    w.drag(
        w.at(&format!("table-{i}-B4")),
        w.at(&format!("table-{i}-D4")),
    );
    w.choose("total-sum");
    let p = w.rt.state.project();
    assert_eq!(p.tables[i].sheet.input(Pos::new(1, 4)), "=SUM(B2:B3)");
    assert_eq!(p.tables[i].sheet.input(Pos::new(3, 4)), "=SUM(D2:D3)");
}

#[test]
fn totals_refuse_results_that_a_filter_would_hide() {
    let mut w = Window::open();
    let i = w.with_table(
        "Amounts",
        &[
            ["Kind", "Amount"],
            ["Tea", "10"],
            ["Coffee", "10"],
            ["", ""],
        ],
    );
    let keep = filters::Keep::Values(["10".into(), "".into()].into());
    w.rt.update(|s, _| s.project_mut().keep_rows(i, 1, Some(keep)));
    w.go(i, 1, 3);
    w.choose("total-sum");
    assert!(w.rt.state.notice.unwrap().contains("filter"));
    assert_eq!(w.table(i).sheet.input(Pos::new(1, 3)), "");
}

#[test]
fn totals_of_whole_columns_stay_above_the_result_and_work_with_nonblank_filters() {
    for filtered in [false, true] {
        let mut w = Window::open();
        let data = [
            ["Kind", "Amount"],
            ["Tea", "10"],
            ["Coffee", "20"],
            ["", ""],
        ];
        let i = w.with_table("Amounts", &data[..if filtered { 3 } else { 4 }]);
        if filtered {
            let keep = filters::Keep::Rule(rules::Test::Filled, vec![]);
            w.rt.update(|s, _| s.project_mut().keep_rows(i, 1, Some(keep)));
        }
        w.go(i, 1, 1);
        w.shortcut('a');
        w.command('t', true);
        let p = w.rt.state.project();
        assert_eq!(
            p.tables[i].sheet.input(Pos::new(1, 3)),
            if filtered {
                "=SUBTOTAL(109,B2:B3)"
            } else {
                "=SUM(B2:B3)"
            }
        );
        assert_eq!(p.results.value(i, Pos::new(1, 3)), Value::Num(30.0));
        assert!(p.tables[i].row_visible(3));
        assert_eq!(p.tables[i].rows, 4);
    }
}

#[test]
fn totals_from_the_toolbar_leave_a_cell_draft_and_its_focus_untouched() {
    let mut w = Window::open();
    w.go(0, 1, 1);
    w.keys("12");
    w.tool("total-sum");
    assert_eq!(w.rt.state.input.text, "12");
    assert!(w.rt.state.editing.is_some());
    w.keys("3\n");
    assert_eq!(w.table(0).sheet.input(B2), "123");
}
