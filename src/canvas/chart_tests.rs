use super::*;

#[test]
fn fb1_dates_are_not_automatic_chart_amounts() {
    for kind in ["column", "bar", "line", "area", "pie", "donut"] {
        let mut w = Window::open();
        let i = w.with_table(
            "Orders",
            &[
                ["Item", "When", "Amount"],
                ["First", "1/1/2026", "10"],
                ["Second", "1/2/2026", "30"],
            ],
        );
        w.go(i, 0, 0);
        w.act(&if kind == "column" {
            "add-chart".to_owned()
        } else {
            format!("add-chart-{kind}")
        });
        let mark = match kind {
            "pie" | "donut" => "slice",
            "line" | "area" => "point",
            _ => "bar",
        };
        assert!(
            w.rt.find(&format!("chart-0-{mark}-B2")).is_none(),
            "{kind} plotted the date as an amount"
        );
        assert!(w.rt.find(&format!("chart-0-{mark}-C2")).is_some(), "{kind}");
        if matches!(kind, "pie" | "donut") {
            assert!(chart_says(&w, "First · 10 · 25%"), "{kind}");
            assert!(chart_says(&w, "Second · 30 · 75%"), "{kind}");
        } else {
            assert!(
                scatter_ticks(&w, "chart-0-tick-")
                    .iter()
                    .all(|tick| !tick.contains('K')),
                "{kind} scaled the axis to date serials"
            );
        }
    }
}

#[test]
fn fb1_clocks_and_durations_yield_to_amounts_but_stay_without_them() {
    for inputs in [
        ["9:30 AM", "10:30 AM"],
        ["26:05", "27:05"],
        ["1/1/2026 9:30 AM", "1/2/2026 10:30 AM"],
    ] {
        let mut w = Window::open();
        let i = w.with_table(
            "Times",
            &[
                ["Item", "When", "Amount"],
                ["First", inputs[0], "10"],
                ["Second", inputs[1], "30"],
            ],
        );
        w.go(i, 0, 0);
        w.act("add-chart");
        assert!(w.rt.find("chart-0-bar-B2").is_none(), "{inputs:?}");
        assert!(w.rt.find("chart-0-bar-C2").is_some());
        w.rt.update(|s, _| {
            s.project_mut().tables[i].hidden_cols.insert(2);
        });
        w.rt.frame(FRAME);
        assert!(w.rt.find("chart-0-bar-B2").is_some(), "{inputs:?}");
        assert!(w.rt.find("chart-0-bar-C2").is_none());
    }
}

#[test]
fn fb1_dates_remain_categories_explicit_values_and_scatter_axes() {
    use rune::a11y::Action;
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    let i = w.with_table(
        "Dates",
        &[["When", "Amount"], ["1/1/2026", "10"], ["1/2/2026", "30"]],
    );
    w.go(i, 0, 0);
    w.act("add-chart-pie");
    assert!(chart_says(&w, "Jan 1, 2026 · 10 · 25%"));
    assert!(w.rt.find("chart-series-0").is_some());
    assert!(w.rt.accessibility_action("chart-series-0", Action::Click, None));
    w.rt.frame(FRAME);
    assert!(w.rt.find("chart-0-slice-A2").is_some());
    assert_eq!(w.rt.state.project().charts[0].series, Some(0));
    w.shortcut('z');
    assert!(w.rt.find("chart-0-slice-B2").is_some());
    w.act("redo");
    assert!(w.rt.find("chart-0-slice-A2").is_some());
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let mut w = file.open();
    assert_eq!(w.rt.state.project().charts[0].series, Some(0));
    assert!(w.rt.find("chart-0-slice-A2").is_some());
    w.rt.click("chart-0");
    w.rt.update(|_, tx| tx.focus("chart-type-scatter", true));
    w.rt.frame(FRAME);
    w.press(Key::Text(" ".into()));
    assert_eq!(w.rt.state.project().charts[0].kind, ChartKind::Scatter);
    assert!(w.rt.find("chart-0-point-B2").is_some());
    assert!(
        scatter_ticks(&w, "chart-0-x-tick-")
            .iter()
            .any(|tick| tick.contains("2026"))
    );
}

#[test]
fn fb1_leading_dates_label_duration_charts_instead_of_hiding_hours() {
    for kind in ["add-chart", "add-chart-pie"] {
        let mut w = Window::open();
        let i = w.with_table(
            "Hours",
            &[
                ["When", "Hours"],
                ["1/1/2026", "2:00"],
                ["1/2/2026", "6:00"],
            ],
        );
        w.go(i, 0, 0);
        w.act(kind);
        let mark = if kind == "add-chart" { "bar" } else { "slice" };
        assert!(w.rt.find(&format!("chart-0-{mark}-A2")).is_none());
        assert!(w.rt.find(&format!("chart-0-{mark}-B2")).is_some());
        if kind == "add-chart-pie" {
            assert!(chart_says(&w, "25%") && chart_says(&w, "75%"));
            w.rt.update(|s, _| {
                let p = s.project_mut();
                p.tables[i].sheet.enter(Pos::new(0, 2), "TBD");
                p.recalculate();
            });
            w.rt.frame(FRAME);
            assert!(chart_says(&w, "TBD"));
        }
    }
}

#[test]
fn polish_numbers_chart_axes_use_compact_large_and_small_labels() {
    for (largest, marker) in [
        (1e6_f64, "K"),
        (999_500.0, "M"),
        (1e9, "B"),
        (1e15, "E"),
        (1e-10, "E-"),
    ] {
        let mut w = Window::open();
        w.rt.set_system_screen_reader(true);
        let first = largest.to_string();
        let second = (largest / 2.0).to_string();
        let i = w.with_table(
            "Amounts",
            &[["Kind", "Amount"], ["First", &first], ["Second", &second]],
        );
        w.go(i, 0, 0);
        w.act("add-chart");
        let tree = w.rt.accessibility_tree();
        let labels: Vec<_> = tree
            .nodes
            .iter()
            .filter_map(|(_, node)| {
                node.author_id()
                    .filter(|id| id.starts_with("chart-0-tick-"))
                    .and_then(|_| node.label())
                    .map(str::to_owned)
            })
            .collect();
        assert!(
            labels.iter().any(|label| label.contains(marker)),
            "{largest}: {labels:?}"
        );
        assert!(
            labels.iter().all(|label| label.len() <= 8),
            "{largest}: {labels:?}"
        );
    }
}
use charts::ChartKind;
use std::collections::HashSet;

fn scatter_data(w: &mut Window, rows: &[[&str; 4]]) {
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[0];
        let range = Rect::new(Pos::new(0, 0), Pos::new(3, 5));
        t.sheet.clear(range);
        t.sheet.restyle(range, |style| *style = Style::default());
        for (r, row) in rows.iter().enumerate() {
            for (c, input) in row.iter().enumerate() {
                t.sheet.enter(Pos::new(c as u32, r as u32), input);
            }
        }
        p.recalculate();
    });
    w.rt.frame(FRAME);
}

fn scatter_ticks(w: &Window, key: &str) -> Vec<String> {
    w.rt.elements()
        .into_iter()
        .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with(key)))
        .map(|e| e.text.unwrap_or_default())
        .collect()
}

fn chart_bound(w: &mut Window, side: &str, value: &str) {
    w.rt.click("chart-value-steps");
    w.pick(side);
    w.keys(&format!("{value}\n"));
}

fn series_type(w: &mut Window, column: u32, kind: &str) {
    let key = format!("chart-series-kind-{column}");
    w.reveal_control(&key);
    w.rt.click(&key);
    w.pick(kind);
}

#[test]
fn chart_combined_series_group_columns_and_leave_line_gaps() {
    let mut w = Window::open();
    scatter_data(
        &mut w,
        &[
            ["Day", "Sales", "Costs", "Returns"],
            ["Mon", "10", "4", "1"],
            ["Tue", "20", "", "2"],
            ["Wed", "30", "12", "3"],
        ],
    );
    w.rt.click("table-0-title");
    w.tool("add-chart");
    chart_bound(&mut w, "minimum", "0");
    chart_bound(&mut w, "maximum", "40");
    w.rt.click("chart-stacked");
    w.rt.frame(FRAME);
    assert!(w.rt.state.project().charts[0].stacked);
    series_type(&mut w, 2, "line");
    assert!(!w.rt.state.project().charts[0].stacked);
    assert!(w.rt.find("chart-0-bar-C2").is_none());
    assert!(w.rt.find("chart-0-point-C3").is_none());
    let point = w.at("chart-0-point-C2").0;
    assert!(w.at("chart-0-bar-B2").0 < point && point < w.at("chart-0-bar-D2").0);
    assert!(w.rt.find("chart-0-lines").is_some());
    w.shortcut('z');
    assert!(
        w.rt.state.project().charts[0].stacked
            && w.rt.state.project().charts[0].line_series.is_empty()
    );
    w.rt.update(|s, tx| s.act("redo", tx));
    w.rt.frame(FRAME);
    assert!(w.rt.find("chart-0-point-C2").is_some());
    w.reveal_control("chart-type-bar");
    w.rt.click("chart-type-bar");
    w.rt.frame(FRAME);
    w.rt.click("chart-stacked");
    w.rt.frame(FRAME);
    assert!(w.rt.state.project().charts[0].stacked);
    w.rt.click("chart-type-column");
    w.rt.frame(FRAME);
    assert!(!w.rt.state.project().charts[0].stacked);
    assert!(w.rt.find("chart-0-point-C2").is_some());
}

#[test]
fn chart_combined_series_keyboard_voiceover_copy_undo_and_reopen() {
    use rune::a11y::Action;
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.tool("add-chart");
    w.rt.update(|_, tx| tx.focus("chart-series-kind-1", true));
    w.rt.frame(FRAME);
    w.press(Key::Enter);
    w.pick("line");
    assert!(w.rt.accessibility_action("chart-series-kind-2", Action::Click, None));
    w.rt.frame(FRAME);
    w.pick("line");
    w.shortcut('z');
    assert_eq!(
        w.rt.state.project().charts[0]
            .line_series
            .iter()
            .copied()
            .collect::<Vec<_>>(),
        [1]
    );
    w.shortcut('d');
    assert!(
        w.rt.state
            .project()
            .charts
            .iter()
            .all(|c| c.line_series.contains(&1))
    );
    w.shortcut('z');
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let w = file.open();
    assert!(w.rt.state.project().charts[0].line_series.contains(&1));
    drop(w);
    let mut saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap();
    saved["version"] = (persistence::VERSION - 1).into();
    saved["projects"][0]["charts"][0]
        .as_object_mut()
        .unwrap()
        .remove("line_series");
    std::fs::write(file.path(), serde_json::to_vec(&saved).unwrap()).unwrap();
    assert!(
        file.open().rt.state.project().charts[0]
            .line_series
            .is_empty()
    );
}

#[test]
fn chart_combined_series_follow_columns_and_reset_for_another_table() {
    let mut w = Window::open();
    w.rt.click("table-0-title");
    w.tool("add-chart");
    series_type(&mut w, 1, "line");
    w.rt.click("table-0-col-1");
    w.rt.frame(FRAME);
    w.menu("table-0-col-1", "col-left");
    assert!(w.rt.state.project().charts[0].line_series.contains(&2));
    w.rt.click("table-0-col-2");
    w.rt.frame(FRAME);
    w.rt.update(|s, tx| s.act("move-cols-right", tx));
    w.rt.frame(FRAME);
    assert!(w.rt.state.project().charts[0].line_series.contains(&3));
    w.shortcut('z');
    w.rt.click("table-0-col-2");
    w.rt.frame(FRAME);
    w.menu("table-0-col-2", "delete-cols");
    assert!(w.rt.state.project().charts[0].line_series.is_empty());
    w.shortcut('z');
    w.rt.click("chart-0");
    w.rt.frame(FRAME);
    w.rt.click("chart-edit");
    w.rt.frame(FRAME);
    w.drag(w.at("table-1-A1"), w.at("table-1-C3"));
    assert!(w.rt.find("chart-0-point-C2").is_none() && w.rt.find("chart-0-bar-C2").is_some());
    w.press(Key::Enter);
    assert_eq!(w.rt.state.project().charts[0].table, 1);
    assert!(w.rt.state.project().charts[0].line_series.is_empty());
}

#[test]
fn chart_combined_series_refuse_drag_stale_and_locked_choices() {
    use rune::a11y::Action;
    let mut w = Window::open();
    w.tool("add-chart");
    let (x, y) = w.at("chart-0-title");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x + 20.0, y + 20.0);
    w.rt.frame(FRAME);
    assert!(w.rt.accessibility_action("chart-series-kind-1", Action::Click, None));
    w.rt.frame(FRAME);
    assert!(w.rt.resolve_popup(Some("line")).is_err());
    w.press(Key::Escape);
    w.rt.pointer_up(x + 20.0, y + 20.0);
    w.rt.click("chart-series-kind-1");
    w.rt.update(|s, _| s.project_mut().charts[0].id = uuid::Uuid::new_v4());
    w.pick("line");
    assert!(w.rt.state.project().charts[0].line_series.is_empty());
    assert!(w.rt.state.notice.unwrap().contains("series changed"));
    w.rt.click("chart-series-kind-1");
    w.rt.update(|s, _| s.project_mut().charts[0].locked = true);
    w.pick("line");
    assert!(w.rt.state.project().charts[0].line_series.is_empty());
}

#[test]
fn chart_combined_series_paint_points_above_columns() {
    for bounded in [false, true] {
        let mut w = Window::open();
        w.drag(w.at("table-0-C1"), w.at("table-0-D5"));
        w.tool("add-chart");
        if bounded {
            chart_bound(&mut w, "minimum", "0");
            chart_bound(&mut w, "maximum", "5000");
        }
        series_type(&mut w, 2, "line");
        let elements = w.rt.elements();
        let index = |key: &str| {
            elements
                .iter()
                .position(|e| e.key.as_deref() == Some(key))
                .unwrap()
        };
        assert!(index("chart-0-bar-D2") < index("chart-0-lines"));
        assert!(index("chart-0-lines") < index("chart-0-point-C2"));
    }
}

#[test]
fn chart_combined_series_match_trend_categories_with_blank_rows() {
    let mut w = Window::open();
    w.drag(w.at("table-0-A1"), w.at("table-0-C5"));
    w.tool("add-chart");
    series_type(&mut w, 2, "line");
    w.menu("table-0-row-1", "row-below");
    w.rt.click("chart-0");
    w.rt.frame(FRAME);
    show_trend(&mut w, true);
    let elements = w.rt.elements();
    let equation = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("chart-trend-details-1"))
        .unwrap()
        .text
        .as_deref()
        .unwrap();
    assert!(equation.starts_with("y = -800x + 5600"), "{equation}");
    assert!(chart_says(&w, equation));
}

fn show_trend(w: &mut Window, details: bool) {
    w.reveal_control("chart-trend");
    w.rt.click("chart-trend");
    w.rt.frame(FRAME);
    if details {
        w.reveal_control("chart-trend-details");
        w.rt.click("chart-trend-details");
        w.rt.frame(FRAME);
    }
}

#[test]
fn chart_linear_trends_fit_each_kind_and_clip_without_moving_marks() {
    for kind in ["column", "line", "scatter"] {
        let mut w = Window::open();
        scatter_data(
            &mut w,
            &[
                ["X", "Orders", "", ""],
                ["1", "3", "", ""],
                ["2", "5", "", ""],
                ["3", "7", "", ""],
            ],
        );
        w.rt.click("table-0-title");
        w.tool("add-chart");
        w.rt.click(&format!("chart-type-{kind}"));
        chart_bound(&mut w, "minimum", "0");
        chart_bound(&mut w, "maximum", "10");
        let key = format!(
            "chart-0-{}-B3",
            if kind == "column" { "bar" } else { "point" }
        );
        let mark = w.at(&key);
        show_trend(&mut w, true);
        assert_eq!(w.at(&key), mark);
        assert!(chart_says(&w, "y = 2x + 1; R² = 1"));
        let elements = w.rt.elements();
        let trend = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("chart-0-trend-1"))
            .unwrap();
        let plot = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("chart-0-trend-plot"))
            .unwrap();
        for axis in 0..2 {
            assert!(trend.visible[axis] >= plot.rect[axis] - 0.5);
            assert!(
                trend.visible[axis] + trend.visible[axis + 2]
                    <= plot.rect[axis] + plot.rect[axis + 2] + 0.5,
                "{kind}: {:?} within {:?}",
                trend.visible,
                plot.rect
            );
        }
    }
}

#[test]
fn chart_linear_trends_omit_missing_filtered_and_equal_x_pairs() {
    let mut w = Window::open();
    scatter_data(
        &mut w,
        &[
            ["X", "Orders", "", ""],
            ["1", "1", "", ""],
            ["2", "", "", ""],
            ["3", "5", "", ""],
            ["4", "7", "", ""],
        ],
    );
    w.rt.click("table-0-title");
    w.tool("add-chart");
    w.rt.click("chart-type-scatter");
    show_trend(&mut w, true);
    assert!(chart_says(&w, "y = 2x − 1; R² = 1"));
    w.menu("table-0-col-0", "filter:0:3");
    assert!(w.rt.find("chart-0-trend-1").is_none());
    w.rt.click("table-0-clear-filter");
    w.rt.frame(FRAME);
    assert!(chart_says(&w, "y = 2x − 1; R² = 1"));
    scatter_data(
        &mut w,
        &[
            ["X", "Orders", "", ""],
            ["1", "4", "", ""],
            ["2", "4", "", ""],
            ["3", "4", "", ""],
        ],
    );
    assert!(w.rt.find("chart-0-trend-1").is_some());
    assert!(chart_says(&w, "y = 0x + 4; R² = not available"));
    scatter_data(
        &mut w,
        &[
            ["X", "Orders", "", ""],
            ["1", "3", "", ""],
            ["1", "5", "", ""],
            ["1", "7", "", ""],
        ],
    );
    assert!(w.rt.find("chart-0-trend-1").is_none());
}

#[test]
fn chart_linear_trends_keyboard_voiceover_copy_undo_and_reopen() {
    use rune::a11y::Action;
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.tool("add-chart");
    w.reveal_control("chart-trend");
    w.rt.update(|_, tx| tx.focus("chart-trend", true));
    w.rt.frame(FRAME);
    w.press(Key::Text(" ".into()));
    assert!(w.rt.state.project().charts[0].trend);
    w.reveal_control("chart-trend-details");
    assert!(w.rt.accessibility_action("chart-trend-details", Action::Click, None));
    w.rt.frame(FRAME);
    assert!(w.rt.state.project().charts[0].trend_details);
    w.shortcut('z');
    assert!(w.rt.state.project().charts[0].trend && !w.rt.state.project().charts[0].trend_details);
    w.shortcut('d');
    assert!(w.rt.state.project().charts.iter().all(|c| c.trend));
    w.shortcut('z');
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let w = file.open();
    assert!(w.rt.state.project().charts[0].trend);
    drop(w);
    let mut saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap();
    saved["version"] = (persistence::VERSION - 1).into();
    let chart = saved["projects"][0]["charts"][0].as_object_mut().unwrap();
    chart.remove("trend");
    chart.remove("trend_details");
    std::fs::write(file.path(), serde_json::to_vec(&saved).unwrap()).unwrap();
    assert!(!file.open().rt.state.project().charts[0].trend);
}

#[test]
fn chart_linear_trends_guard_drags_data_edits_and_stacked_columns() {
    use rune::a11y::Action;
    let mut w = Window::open();
    w.tool("add-chart");
    w.reveal_control("chart-trend");
    let (x, y) = w.at("chart-0-title");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x + 20.0, y + 20.0);
    w.rt.frame(FRAME);
    assert!(w.rt.accessibility_action("chart-trend", Action::Click, None));
    w.rt.frame(FRAME);
    assert!(!w.rt.state.project().charts[0].trend);
    w.press(Key::Escape);
    w.rt.pointer_up(x + 20.0, y + 20.0);
    w.rt.click("chart-edit");
    w.rt.frame(FRAME);
    let tree = w.rt.accessibility_tree();
    assert!(
        tree.nodes
            .iter()
            .find(|(_, n)| n.author_id() == Some("chart-trend"))
            .unwrap()
            .1
            .is_disabled()
    );
    w.rt.click("chart-inspector-apply");
    w.rt.frame(FRAME);
    show_trend(&mut w, false);
    w.reveal_control("chart-stacked");
    w.rt.click("chart-stacked");
    w.rt.frame(FRAME);
    assert!(w.rt.find("chart-0-trend-1").is_none());
    let tree = w.rt.accessibility_tree();
    assert!(
        tree.nodes
            .iter()
            .find(|(_, n)| n.author_id() == Some("chart-trend"))
            .unwrap()
            .1
            .is_disabled()
    );
    w.reveal_control("chart-type-line");
    w.rt.click("chart-type-line");
    w.rt.frame(FRAME);
    assert!(w.rt.find("chart-0-trend-1").is_some());
}

#[test]
fn chart_linear_trends_timestamp_equations_predict_the_observations() {
    for (a, b, first, last) in [
        ("1/5/2026 09:00", "1/5/2026 09:07", "3", "5"),
        ("1767603600", "1767605400", "0.01%", "0.02%"),
        ("1767603600", "1767603660", "0.01%", "0.75%"),
        ("1767603600", "1767603660", "0.75%", "0.01%"),
    ] {
        let mut w = Window::open();
        scatter_data(
            &mut w,
            &[
                ["Time", "Orders", "", ""],
                [a, first, "", ""],
                [b, last, "", ""],
            ],
        );
        w.rt.click("table-0-title");
        w.tool("add-chart");
        w.rt.click("chart-type-scatter");
        show_trend(&mut w, true);
        let elements = w.rt.elements();
        let equation = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("chart-trend-details-1"))
            .unwrap()
            .text
            .as_deref()
            .unwrap();
        let parts: Vec<_> = equation
            .split(';')
            .next()
            .unwrap()
            .split_ascii_whitespace()
            .collect();
        assert_eq!(parts[5], "(x");
        let start: f64 = parts[2].parse().unwrap();
        let slope: f64 = parts[4].parse().unwrap();
        let slope = if parts[3] == "−" { -slope } else { slope };
        let offset: f64 = parts[7].trim_end_matches(')').parse().unwrap();
        let offset = if parts[6] == "+" { -offset } else { offset };
        for row in 1..=2 {
            let crate::engine::Value::Num(x) =
                w.rt.state.project().results.value(0, Pos::new(0, row))
            else {
                panic!("timestamp")
            };
            let crate::engine::Value::Num(expected) =
                w.rt.state.project().results.value(0, Pos::new(1, row))
            else {
                panic!("measurement")
            };
            assert!(
                (start + slope * (x - offset) - expected).abs()
                    < (expected.abs() * 1e-6).max(1e-12),
                "{equation}"
            );
        }
    }
}

fn legend_place(w: &mut Window, position: &str) {
    w.reveal_control("chart-legend-place");
    w.rt.click("chart-legend-place");
    w.pick(position);
}

#[test]
fn chart_legend_places_reserve_room_for_each_kind_and_titles() {
    for kind in ["column", "bar", "line", "area", "scatter"] {
        let mut w = Window::open();
        scatter_data(
            &mut w,
            &[
                ["X", "Orders", "", ""],
                ["1", "10", "", ""],
                ["2", "50", "", ""],
                ["3", "90", "", ""],
            ],
        );
        if kind == "bar" {
            scatter_data(
                &mut w,
                &[
                    ["X", "Orders", "", ""],
                    ["1", "$10,000", "", ""],
                    ["2", "$13,000", "", ""],
                    ["3", "$17,000", "", ""],
                ],
            );
        }
        w.rt.click("table-0-title");
        w.tool("add-chart");
        w.rt.click(&format!("chart-type-{kind}"));
        chart_bound(&mut w, "minimum", "0");
        chart_bound(
            &mut w,
            "maximum",
            if kind == "bar" { "20000" } else { "100" },
        );
        chart_bound(&mut w, "x-title", "Day");
        chart_bound(&mut w, "y-title", "Orders");
        if kind == "bar" {
            w.rt.click("chart-values");
            w.rt.frame(FRAME);
            assert!(w.rt.state.project().charts[0].values);
        }
        for size in [charts::MIN_SIZE, charts::SIZE] {
            w.rt.update(|s, _| s.project_mut().charts[0].size = size);
            w.rt.frame(FRAME);
            for position in ["Bottom", "Right"] {
                legend_place(&mut w, position);
                let elements = w.rt.elements();
                let rect = |key: &str| {
                    elements
                        .iter()
                        .find(|e| e.key.as_deref() == Some(key))
                        .unwrap()
                        .rect
                };
                let plot = rect("chart-0-plot");
                let legend = rect("chart-0-legend-1");
                if position == "Bottom" {
                    assert!(legend[1] > plot[1] + plot[3], "{kind}");
                    let title = rect("chart-0-x-title");
                    assert!(title[1] + title[3] <= legend[1], "{kind}");
                } else {
                    assert!(legend[0] > plot[0] + plot[2], "{kind}");
                    for label in elements.iter().filter(|e| {
                        e.key
                            .as_deref()
                            .is_some_and(|key| key.starts_with("chart-0-value-"))
                    }) {
                        assert!(label.rect[0] + label.rect[2] <= legend[0], "{kind}");
                    }
                }
                let card = rect("chart-0");
                assert!(legend[0] + legend[2] <= card[0] + card[2] + 0.1);
                assert!(legend[1] + legend[3] <= card[1] + card[3] + 0.1);
                assert!(w.rt.find("chart-0-y-title").is_some());
            }
        }
        legend_place(&mut w, "none");
        assert!(w.rt.find("chart-0-legend-1").is_none());
    }
}

#[test]
fn chart_legend_places_keyboard_voiceover_copy_undo_and_reopen() {
    use rune::a11y::Action;
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.tool("add-chart");
    w.reveal_control("chart-legend-place");
    w.rt.update(|_, tx| tx.focus("chart-legend-place", true));
    w.rt.frame(FRAME);
    w.press(Key::Enter);
    w.pick("Right");
    assert!(w.rt.accessibility_action("chart-legend-place", Action::Click, None));
    w.rt.frame(FRAME);
    w.pick("Bottom");
    w.shortcut('z');
    assert_eq!(
        w.rt.state.project().charts[0].legend_position,
        charts::legend::Position::Right
    );
    w.shortcut('d');
    assert!(
        w.rt.state
            .project()
            .charts
            .iter()
            .all(|c| c.legend_position == charts::legend::Position::Right)
    );
    w.shortcut('z');
    legend_place(&mut w, "none");
    w.rt.click("chart-legend");
    w.rt.frame(FRAME);
    assert!(w.rt.state.project().charts[0].legend);
    assert_eq!(
        w.rt.state.project().charts[0].legend_position,
        charts::legend::Position::Right
    );
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let w = file.open();
    assert_eq!(
        w.rt.state.project().charts[0].legend_position,
        charts::legend::Position::Right
    );
    drop(w);
    let mut saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap();
    saved["version"] = (persistence::VERSION - 1).into();
    saved["projects"][0]["charts"][0]
        .as_object_mut()
        .unwrap()
        .remove("legend_position");
    std::fs::write(file.path(), serde_json::to_vec(&saved).unwrap()).unwrap();
    assert_eq!(
        file.open().rt.state.project().charts[0].legend_position,
        charts::legend::Position::Top
    );
}

#[test]
fn chart_legend_places_keep_automatic_ticks_and_date_x_axes() {
    for kind in ["column", "bar", "scatter"] {
        let mut w = Window::open();
        scatter_data(
            &mut w,
            &[
                ["Date", "Orders", "", ""],
                ["1/1/2026", "10", "", ""],
                ["1/3/2026", "50", "", ""],
                ["1/7/2026", "90", "", ""],
            ],
        );
        w.rt.click("table-0-title");
        w.tool("add-chart");
        w.rt.click(&format!("chart-type-{kind}"));
        w.rt.update(|s, _| s.project_mut().charts[0].size = [600.0, 400.0]);
        w.rt.frame(FRAME);
        let y = scatter_ticks(&w, "chart-0-tick-");
        let x = scatter_ticks(&w, "chart-0-x-tick-");
        for position in ["Bottom", "Right", "Top"] {
            legend_place(&mut w, position);
            assert_eq!(scatter_ticks(&w, "chart-0-tick-"), y, "{kind}");
            assert_eq!(scatter_ticks(&w, "chart-0-x-tick-"), x, "{kind}");
        }
    }
}

#[test]
fn chart_legend_places_refuse_a_drag_and_a_replaced_chart() {
    use rune::a11y::Action;
    let mut w = Window::open();
    w.tool("add-chart");
    w.reveal_control("chart-legend-place");
    let (x, y) = w.at("chart-0-title");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x + 20.0, y + 20.0);
    w.rt.frame(FRAME);
    assert!(w.rt.accessibility_action("chart-legend-place", Action::Click, None));
    w.rt.frame(FRAME);
    assert!(w.rt.resolve_popup(Some("Right")).is_err());
    w.press(Key::Escape);
    w.rt.pointer_up(x + 20.0, y + 20.0);
    w.rt.click("chart-legend-place");
    w.rt.update(|s, _| s.project_mut().charts[0].id = uuid::Uuid::new_v4());
    w.pick("Right");
    assert_eq!(
        w.rt.state.project().charts[0].legend_position,
        charts::legend::Position::Top
    );
    assert!(w.rt.state.notice.unwrap().contains("chart changed"));
}

#[test]
fn chart_legend_places_disable_during_data_edits() {
    let mut w = Window::open();
    w.tool("add-chart");
    w.rt.click("chart-edit");
    w.rt.frame(FRAME);
    assert!(w.rt.state.chart_data.is_some());
    let tree = w.rt.accessibility_tree();
    let node = &tree
        .nodes
        .iter()
        .find(|(_, n)| n.author_id() == Some("chart-legend-place"))
        .unwrap()
        .1;
    assert!(node.is_disabled());
    assert!(node.description().unwrap_or("").contains("Finish editing"));
    w.rt.click("chart-inspector-apply");
    w.rt.frame(FRAME);
    legend_place(&mut w, "Right");
    assert_eq!(
        w.rt.state.project().charts[0].legend_position,
        charts::legend::Position::Right
    );
}

#[test]
fn chart_series_colors_choose_each_kind_and_reset_automatic() {
    for kind in ["column", "bar", "line", "area", "scatter"] {
        let mut w = Window::open();
        scatter_data(
            &mut w,
            &[
                ["X", "Orders", "Returns", ""],
                ["1", "10", "2", ""],
                ["2", "20", "4", ""],
                ["3", "30", "6", ""],
            ],
        );
        w.rt.click("table-0-title");
        w.tool("add-chart");
        w.rt.click(&format!("chart-type-{kind}"));
        let ticks = scatter_ticks(&w, "chart-0-tick-");
        w.rt.click("chart-0-color-1");
        w.pick("Green");
        assert!(chart_says(&w, "Color for Orders") && chart_says(&w, ": Green"));
        let chart = &w.rt.state.project().charts[0];
        let p = w.rt.state.project();
        for dark in [false, true] {
            let theme = crate::theme::theme(dark, false);
            assert_eq!(
                chart.color(&theme, p, chart.table, chart.range, 1),
                theme.ink(Tint::Green)
            );
            assert_eq!(
                chart.color(&theme, p, chart.table, chart.range, 2),
                theme.reference(2)
            );
        }
        assert_eq!(scatter_ticks(&w, "chart-0-tick-"), ticks);
        w.rt.click("chart-color-1");
        w.pick("automatic");
        assert!(w.rt.state.project().charts[0].colors.is_empty());
        w.shortcut('z');
        assert_eq!(
            w.rt.state.project().charts[0].colors.get(&1),
            Some(&Tint::Green)
        );
    }
}

#[test]
fn chart_series_colors_keyboard_voiceover_copy_undo_and_reopen() {
    use rune::a11y::Action;
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.tool("add-chart");
    w.rt.update(|_, tx| tx.focus("chart-color-1", true));
    w.rt.frame(FRAME);
    w.press(Key::Enter);
    w.pick("Purple");
    assert!(w.rt.accessibility_action("chart-color-2", Action::Click, None));
    w.rt.frame(FRAME);
    w.pick("Teal");
    w.shortcut('z');
    assert_eq!(
        w.rt.state.project().charts[0].colors.get(&1),
        Some(&Tint::Purple)
    );
    assert!(!w.rt.state.project().charts[0].colors.contains_key(&2));
    w.shortcut('d');
    assert!(
        w.rt.state
            .project()
            .charts
            .iter()
            .all(|c| c.colors.get(&1) == Some(&Tint::Purple))
    );
    w.shortcut('z');
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let w = file.open();
    assert_eq!(
        w.rt.state.project().charts[0].colors.get(&1),
        Some(&Tint::Purple)
    );
    drop(w);
    let mut saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap();
    saved["version"] = (persistence::VERSION - 1).into();
    saved["projects"][0]["charts"][0]
        .as_object_mut()
        .unwrap()
        .remove("colors");
    std::fs::write(file.path(), serde_json::to_vec(&saved).unwrap()).unwrap();
    assert!(file.open().rt.state.project().charts[0].colors.is_empty());
}

#[test]
fn chart_series_colors_follow_columns_and_select_another_chart() {
    let mut w = Window::open();
    w.rt.click("table-0-title");
    w.tool("add-chart");
    w.rt.click("chart-color-1");
    w.pick("Pink");
    assert_eq!(
        w.rt.state.project().charts[0].colors.get(&1),
        Some(&Tint::Pink)
    );
    w.rt.click("table-0-title");
    w.rt.frame(FRAME);
    w.rt.click("table-0-col-1");
    w.rt.frame(FRAME);
    w.menu("table-0-col-1", "col-left");
    assert_eq!(
        w.rt.state.project().charts[0].colors.get(&2),
        Some(&Tint::Pink)
    );
    w.rt.click("table-0-col-2");
    w.rt.frame(FRAME);
    w.rt.update(|s, tx| s.act("move-cols-right", tx));
    w.rt.frame(FRAME);
    assert_eq!(
        w.rt.state.project().charts[0].colors.get(&3),
        Some(&Tint::Pink)
    );
    w.shortcut('z');
    w.rt.click("table-0-col-2");
    w.rt.frame(FRAME);
    w.menu("table-0-col-2", "delete-cols");
    assert!(w.rt.state.project().charts[0].colors.is_empty());
    w.shortcut('z');
    assert_eq!(
        w.rt.state.project().charts[0].colors.get(&2),
        Some(&Tint::Pink)
    );
    w.rt.click("table-0-title");
    w.tool("add-chart");
    w.rt.update(|_, tx| tx.scroll_key_to("chart-0-color-2", 0.0));
    w.rt.frame(FRAME);
    w.rt.click("chart-0-color-2");
    w.pick("Blue");
    assert_eq!(w.rt.state.project().chart, Some(0));
    assert_eq!(
        w.rt.state.project().charts[0].colors.get(&2),
        Some(&Tint::Blue)
    );
    assert!(w.rt.state.project().charts[1].colors.is_empty());
}

#[test]
fn chart_series_colors_refuse_a_drag_and_a_replaced_chart() {
    use rune::a11y::Action;
    let mut w = Window::open();
    w.tool("add-chart");
    let (x, y) = w.at("chart-0-title");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x + 20.0, y + 20.0);
    w.rt.frame(FRAME);
    assert!(w.rt.accessibility_action("chart-color-1", Action::Click, None));
    w.rt.frame(FRAME);
    assert!(w.rt.resolve_popup(Some("Red")).is_err());
    assert!(w.rt.state.project().charts[0].colors.is_empty());
    w.press(Key::Escape);
    w.rt.pointer_up(x + 20.0, y + 20.0);
    w.rt.click("chart-color-1");
    w.rt.update(|s, _| s.project_mut().charts[0].id = uuid::Uuid::new_v4());
    w.pick("Red");
    assert!(w.rt.state.project().charts[0].colors.is_empty());
    assert!(w.rt.state.notice.unwrap().contains("series changed"));
    let mut w = Window::open();
    w.rt.click("table-0-title");
    w.tool("add-pivot");
    let pivot = w.rt.state.project().active.0;
    assert!(w.rt.state.project().tables[pivot].pivot.is_some());
    w.rt.click(&format!("table-{pivot}-title"));
    w.tool("add-chart");
    assert!(w.rt.find("chart-color-1").is_none());
    assert!(w.rt.find("chart-0-color-1").is_none());
    assert!(
        w.rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("Series colors aren’t available for pivot charts."))
    );
}

#[test]
fn chart_series_colors_preview_another_table_without_old_colors() {
    let mut w = Window::open();
    w.rt.click("table-0-title");
    w.tool("add-chart");
    w.rt.click("chart-color-1");
    w.pick("Green");
    w.rt.click("chart-edit");
    w.rt.frame(FRAME);
    w.drag(w.at("table-1-A1"), w.at("table-1-B3"));
    let p = w.rt.state.project();
    let (_, range) = w.rt.state.chart_data.unwrap();
    assert_eq!(w.rt.state.chart_data.unwrap().0, 1);
    let t = crate::theme::theme(false, false);
    assert_eq!(p.charts[0].color(&t, p, 1, range, 1), t.reference(1));
    assert_eq!(
        charts::highlights(&w.rt.state, 1, &t)(B2),
        Some(t.reference(1))
    );
    assert!(w.rt.find("chart-0-color-1").is_none());
    w.press(Key::Enter);
    assert_eq!(w.rt.state.project().charts[0].table, 1);
    assert!(w.rt.state.project().charts[0].colors.is_empty());
}

#[test]
fn chart_axis_titles_show_for_each_kind_and_fit_small_cards() {
    for kind in ["column", "bar", "line", "area", "scatter"] {
        let mut w = Window::open();
        w.tool("add-chart");
        w.rt.click(&format!("chart-type-{kind}"));
        chart_bound(&mut w, "x-title", "Day");
        chart_bound(&mut w, "y-title", "Amount ($)");
        for size in [charts::MIN_SIZE, charts::SIZE, [600.0, 400.0]] {
            w.rt.update(|s, _| s.project_mut().charts[0].size = size);
            w.rt.frame(FRAME);
            let elements = w.rt.elements();
            for (axis, expected) in [("x", "Day"), ("y", "Amount ($)")] {
                let key = format!("chart-0-{axis}-title");
                let title = elements
                    .iter()
                    .find(|e| e.key.as_deref() == Some(&key))
                    .unwrap();
                assert_eq!(title.text.as_deref(), Some(expected));
                assert!(!title.text_cut, "{kind}: {axis}: {size:?}");
            }
        }
        assert!(chart_says(&w, "X Axis: Day") && chart_says(&w, "Y Axis: Amount ($)"));
    }
}

#[test]
fn chart_axis_titles_use_keyboard_voiceover_copy_undo_and_reopen() {
    use rune::a11y::Action;
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.tool("add-chart");
    w.rt.update(|_, tx| tx.focus("chart-value-steps", true));
    w.rt.frame(FRAME);
    w.press(Key::Enter);
    w.pick("x-title");
    w.keys("Channel\n");
    assert!(w.rt.accessibility_action("chart-value-steps", Action::Click, None));
    w.rt.frame(FRAME);
    w.pick("y-title");
    w.keys("Revenue\n");
    w.shortcut('z');
    assert_eq!(
        w.rt.state.project().charts[0].axis_titles,
        [Some("Channel".to_owned()), None]
    );
    chart_bound(&mut w, "y-title", "Revenue");
    w.shortcut('d');
    assert!(
        w.rt.state
            .project()
            .charts
            .iter()
            .all(|c| c.axis_titles == [Some("Channel".to_owned()), Some("Revenue".to_owned())])
    );
    w.shortcut('z');
    w.rt.click("chart-value-steps");
    w.pick("y-title");
    w.press(Key::Backspace);
    w.press(Key::Enter);
    assert!(w.rt.find("chart-0-y-title").is_none());
    w.shortcut('z');
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let w = file.open();
    assert_eq!(
        w.rt.state.project().charts[0].axis_titles,
        [Some("Channel".to_owned()), Some("Revenue".to_owned())]
    );
    drop(w);
    let mut saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap();
    saved["version"] = (persistence::VERSION - 1).into();
    saved["projects"][0]["charts"][0]
        .as_object_mut()
        .unwrap()
        .remove("axis_titles");
    std::fs::write(file.path(), serde_json::to_vec(&saved).unwrap()).unwrap();
    assert_eq!(
        file.open().rt.state.project().charts[0].axis_titles,
        [None, None]
    );
}

#[test]
fn chart_axis_titles_cancel_undo_escape_and_changed_chart_drafts() {
    use rune::a11y::{Action, ActionData};
    let mut w = Window::open();
    w.tool("add-chart");
    chart_bound(&mut w, "x-title", "Time");
    w.rt.click("chart-value-steps");
    w.pick("y-title");
    w.keys("Draft");
    w.shortcut('z');
    assert!(w.rt.state.renaming.is_some());
    assert!(w.rt.state.title.text.is_empty());
    assert!(w.rt.state.project().charts[0].axis_titles[1].is_none());
    w.press(Key::Escape);
    w.rt.click("chart-value-steps");
    w.pick("y-title");
    w.keys("Another");
    w.press(Key::Escape);
    assert!(w.rt.state.project().charts[0].axis_titles[1].is_none());
    for action in ["delete", "chart-delete", "context-menu", "voiceover-menu"] {
        chart_bound(&mut w, "y-title", "Month");
        w.rt.click("chart-value-steps");
        w.pick("y-title");
        w.keys("Da");
        if action == "delete" {
            w.rt.update(|s, tx| s.act("delete", tx));
            w.rt.frame(FRAME);
            assert!(w.rt.state.renaming.is_some());
            assert_eq!(w.rt.state.project().charts.len(), 1);
            w.press(Key::Escape);
            w.act("delete");
        } else if action == "context-menu" {
            w.menu("chart-0", "delete");
        } else if action == "voiceover-menu" {
            let tree = w.rt.accessibility_tree();
            let node = &tree
                .nodes
                .iter()
                .find(|(_, n)| n.author_id() == Some("chart-0"))
                .unwrap()
                .1;
            let menu = node
                .custom_actions()
                .iter()
                .find(|a| a.description == "Menu for Chart")
                .unwrap()
                .id;
            assert!(w.rt.accessibility_action(
                "chart-0",
                Action::CustomAction,
                Some(ActionData::CustomAction(menu))
            ));
            w.rt.frame(FRAME);
            w.pick("delete");
        } else {
            w.rt.click(action);
            w.rt.frame(FRAME);
        }
        assert!(w.rt.state.project().charts.is_empty());
        w.shortcut('z');
        assert_eq!(
            w.rt.state.project().charts[0].axis_titles[1],
            Some("Month".to_owned())
        );
    }
    w.rt.click("table-0-title");
    w.tool("add-chart");
    w.rt.update(|s, _| s.project_mut().chart = Some(0));
    w.rt.frame(FRAME);
    w.rt.click("chart-value-steps");
    w.pick("y-title");
    w.keys("Changed");
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.charts.remove(0);
        p.chart = Some(0);
    });
    w.rt.frame(FRAME);
    assert!(w.rt.state.renaming.is_none());
    assert_eq!(w.rt.state.project().charts[0].axis_titles, [None, None]);
}

#[test]
fn chart_axis_titles_keep_saved_object_layers_when_upgrading() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.tool("add-chart");
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let mut saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap();
    saved["version"] = (persistence::VERSION - 1).into();
    let layers = &mut saved["projects"][0]["stacking"];
    layers.as_array_mut().unwrap().reverse();
    let expected = layers.clone();
    std::fs::write(file.path(), serde_json::to_vec(&saved).unwrap()).unwrap();
    let mut w = file.open();
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap();
    assert_eq!(saved["projects"][0]["stacking"], expected);
}

#[test]
fn chart_axis_titles_keep_automatic_intervals_and_scatter_limits() {
    for (kind, size) in [
        ("column", charts::SIZE),
        ("bar", [480.0, 260.0]),
        ("scatter", [600.0, 400.0]),
        ("column", [424.0, 500.0]),
    ] {
        let mut w = Window::open();
        scatter_data(
            &mut w,
            &[
                ["X", "Amount", "", ""],
                ["1", "10", "", ""],
                ["2", "50", "", ""],
                ["3", "90", "", ""],
            ],
        );
        w.rt.click("table-0-title");
        w.tool("add-chart");
        w.rt.click(&format!("chart-type-{kind}"));
        w.rt.update(|s, _| s.project_mut().charts[0].size = size);
        w.rt.frame(FRAME);
        let y = scatter_ticks(&w, "chart-0-tick-");
        let x = scatter_ticks(&w, "chart-0-x-tick-");
        chart_bound(&mut w, "x-title", "Day");
        chart_bound(&mut w, "y-title", "Amount");
        assert_eq!(scatter_ticks(&w, "chart-0-tick-"), y, "{kind}");
        assert_eq!(scatter_ticks(&w, "chart-0-x-tick-"), x, "{kind}");
        chart_bound(&mut w, "x-title", " ");
        chart_bound(&mut w, "y-title", " ");
        scatter_data(
            &mut w,
            &[
                ["X", "Profit", "", ""],
                ["1", if size[1] == 500.0 { "-5" } else { "-10" }, "", ""],
                ["2", "30", "", ""],
                ["3", if size[1] == 500.0 { "95" } else { "70" }, "", ""],
            ],
        );
        let ticks = scatter_ticks(&w, "chart-0-tick-");
        chart_bound(&mut w, "x-title", "Day");
        assert_eq!(scatter_ticks(&w, "chart-0-tick-"), ticks, "{kind}");
    }
}

#[test]
fn chart_extended_bounds_clip_line_and_area_paths() {
    for kind in ["line", "area"] {
        let mut w = Window::open();
        scatter_data(
            &mut w,
            &[
                ["Day", "Amount", "", ""],
                ["Monday", "-20", "", ""],
                ["Tuesday", "5", "", ""],
                ["Wednesday", "40", "", ""],
            ],
        );
        w.rt.click("table-0-title");
        w.tool("add-chart");
        w.rt.click(&format!("chart-type-{kind}"));
        chart_bound(&mut w, "minimum", "0");
        chart_bound(&mut w, "maximum", "10");
        let elements = w.rt.elements();
        let plot = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("chart-0-plot"))
            .unwrap();
        let lines = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("chart-0-lines"))
            .unwrap();
        for axis in 0..2 {
            assert!(lines.visible[axis] >= plot.rect[axis] - 0.2);
            assert!(
                lines.visible[axis] + lines.visible[axis + 2]
                    <= plot.rect[axis] + plot.rect[axis + 2] + 0.2
            );
        }
        assert!(scatter_ticks(&w, "chart-0-tick-").contains(&"10".to_owned()));
        assert!(w.rt.find("chart-0-point-B3").is_some());
    }
}

#[test]
fn chart_extended_bounds_clip_scatter_points_and_keep_date_x_axes() {
    let mut w = Window::open();
    scatter_data(
        &mut w,
        &[
            ["Date", "Amount", "", ""],
            ["1/1/2026", "-20", "", ""],
            ["1/2/2026", "0", "", ""],
            ["1/5/2026", "10", "", ""],
            ["1/7/2026", "40", "", ""],
        ],
    );
    w.rt.click("table-0-title");
    w.tool("add-chart");
    w.rt.click("chart-type-scatter");
    w.rt.frame(FRAME);
    let dates = scatter_ticks(&w, "chart-0-x-tick-");
    let x = w.at("chart-0-point-B3").0;
    chart_bound(&mut w, "minimum", "0");
    chart_bound(&mut w, "maximum", "10");
    assert_eq!(scatter_ticks(&w, "chart-0-x-tick-"), dates);
    assert_eq!(w.at("chart-0-point-B3").0, x);
    assert!(w.rt.find("chart-0-point-B2").is_none());
    assert!(w.rt.find("chart-0-point-B5").is_none());
    let labels = scatter_ticks(&w, "chart-0-tick-");
    assert!(
        labels.contains(&"0".to_owned()) && labels.contains(&"10".to_owned()),
        "{labels:?}"
    );
    let elements = w.rt.elements();
    let plot = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("chart-0-plot"))
        .unwrap();
    let point = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("chart-0-point-B3"))
        .unwrap();
    assert!(point.visible[3] < point.rect[3]);
    assert!(point.visible[1] + point.visible[3] <= plot.rect[1] + plot.rect[3] + 0.2);
}

#[test]
fn chart_extended_bounds_keep_equal_and_filtered_scatter_values() {
    let mut w = Window::open();
    scatter_data(
        &mut w,
        &[
            ["X", "Count", "", ""],
            ["1", "4", "", ""],
            ["2", "4", "", ""],
            ["3", "4", "", ""],
        ],
    );
    w.rt.click("table-0-title");
    w.tool("add-chart");
    w.rt.click("chart-type-scatter");
    chart_bound(&mut w, "minimum", "0");
    for at in ["B2", "B3", "B4"] {
        assert!(w.rt.find(&format!("chart-0-point-{at}")).is_some(), "{at}");
    }
    w.menu("table-0-col-0", "filter:0:2");
    assert!(w.rt.find("chart-0-point-B2").is_none());
    assert!(w.rt.find("chart-0-point-B3").is_some());
    assert!(w.rt.find("chart-0-point-B4").is_none());
}

#[test]
fn chart_extended_bounds_keep_keyboard_voiceover_copy_undo_and_reopen() {
    use rune::a11y::Action;
    for kind in ["line", "area", "scatter"] {
        let file = persistence_tests::Workspace::new();
        let mut w = file.open();
        w.tool("add-chart");
        w.rt.click(&format!("chart-type-{kind}"));
        w.rt.update(|_, tx| tx.focus("chart-value-steps", true));
        w.rt.frame(FRAME);
        w.press(Key::Enter);
        w.pick("minimum");
        w.keys("0\n");
        assert!(w.rt.accessibility_action("chart-value-steps", Action::Click, None));
        w.rt.frame(FRAME);
        w.pick("maximum");
        w.keys("3000\n");
        assert_eq!(
            w.rt.state.project().charts[0].bounds,
            [Some(0.0), Some(3000.0)]
        );
        w.shortcut('z');
        assert_eq!(w.rt.state.project().charts[0].bounds, [Some(0.0), None]);
        chart_bound(&mut w, "maximum", "3000");
        w.shortcut('d');
        assert!(
            w.rt.state
                .project()
                .charts
                .iter()
                .all(|c| c.bounds == [Some(0.0), Some(3000.0)])
        );
        w.shortcut('z');
        w.rt.update(|s, tx| s.leave(tx));
        drop(w);
        let w = file.open();
        assert_eq!(
            w.rt.state.project().charts[0].bounds,
            [Some(0.0), Some(3000.0)]
        );
    }
}

#[test]
fn chart_value_bounds_clip_columns_and_bars_at_the_plot() {
    for kind in ["column", "bar"] {
        let mut w = Window::open();
        scatter_data(
            &mut w,
            &[
                ["Item", "Amount", "", ""],
                ["Small", "5", "", ""],
                ["Over", "40", "", ""],
                ["Below", "-20", "", ""],
            ],
        );
        w.rt.click("table-0-title");
        w.tool("add-chart");
        w.rt.click(&format!("chart-type-{kind}"));
        chart_bound(&mut w, "minimum", "0");
        chart_bound(&mut w, "maximum", "10");
        assert_eq!(
            w.rt.state.project().charts[0].bounds,
            [Some(0.0), Some(10.0)]
        );
        let elements = w.rt.elements();
        let plot = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("chart-0-plot"))
            .unwrap();
        let mark = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("chart-0-bar-B3"))
            .unwrap();
        for axis in 0..2 {
            assert!(mark.visible[axis] >= plot.rect[axis] - 0.2);
            assert!(
                mark.visible[axis] + mark.visible[axis + 2]
                    <= plot.rect[axis] + plot.rect[axis + 2] + 0.2
            );
        }
        assert!(
            mark.rect[if kind == "bar" { 2 } else { 3 }]
                > plot.rect[if kind == "bar" { 2 } else { 3 }]
        );
        assert!(scatter_ticks(&w, "chart-0-tick-").contains(&"10".to_owned()));
        w.rt.click("chart-values");
        w.rt.frame(FRAME);
        assert!(w.rt.find("chart-0-value-B3").is_none());
        assert!(w.rt.find("chart-0-value-B4").is_none());
        chart_bound(&mut w, "minimum", "5");
        assert!(w.rt.find("chart-0-baseline").is_none());
        chart_bound(&mut w, "minimum", "1");
        assert!(scatter_ticks(&w, "chart-0-tick-").contains(&"1".to_owned()));
        assert!(w.rt.find("chart-0-grid-0").is_some());
        scatter_data(
            &mut w,
            &[
                ["Day", "Production", "", ""],
                ["Monday", "10012", "", ""],
                ["Tuesday", "10028", "", ""],
                ["Wednesday", "10035", "", ""],
            ],
        );
        chart_bound(&mut w, "maximum", "10040");
        chart_bound(&mut w, "minimum", "10010");
        let labels = scatter_ticks(&w, "chart-0-tick-");
        assert!(
            labels.contains(&"10010".to_owned()) && labels.contains(&"10040".to_owned()),
            "{labels:?}"
        );
        assert_eq!(
            labels.len(),
            labels.iter().collect::<HashSet<_>>().len(),
            "{labels:?}"
        );
        assert!(
            labels.iter().all(|label| label
                .parse::<f64>()
                .is_ok_and(|n| (10010.0..=10040.0).contains(&n))),
            "{labels:?}"
        );
        assert!(scatter_ticks(&w, "chart-0-value-").contains(&"10012".to_owned()));
        scatter_data(
            &mut w,
            &[
                ["Day", "Uptime", "", ""],
                ["Monday", "95.5%", "", ""],
                ["Tuesday", "97.5%", "", ""],
                ["Wednesday", "99.5%", "", ""],
            ],
        );
        chart_bound(&mut w, "minimum", "Automatic");
        chart_bound(&mut w, "maximum", "99.99%");
        chart_bound(&mut w, "minimum", "95%");
        for steps in ["4", "5"] {
            w.rt.click("chart-value-steps");
            w.pick(steps);
            let labels = scatter_ticks(&w, "chart-0-tick-");
            assert!(labels.contains(&"99.99%".to_owned()), "{kind}: {labels:?}");
        }
    }
}

#[test]
fn chart_value_bounds_use_keyboard_voiceover_copy_undo_and_reopen() {
    use rune::a11y::Action;
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.tool("add-chart");
    w.rt.update(|_, tx| tx.focus("chart-value-steps", true));
    w.rt.frame(FRAME);
    w.press(Key::Enter);
    w.pick("minimum");
    w.keys("$1,000\n");
    assert!(w.rt.accessibility_action("chart-value-steps", Action::Click, None));
    w.rt.frame(FRAME);
    w.pick("maximum");
    w.keys("5000\n");
    assert_eq!(
        w.rt.state.project().charts[0].bounds,
        [Some(1000.0), Some(5000.0)]
    );
    w.shortcut('z');
    assert_eq!(w.rt.state.project().charts[0].bounds, [Some(1000.0), None]);
    w.rt.update(|s, tx| s.undo(true, tx));
    w.rt.frame(FRAME);
    w.shortcut('d');
    assert!(
        w.rt.state
            .project()
            .charts
            .iter()
            .all(|c| c.bounds == [Some(1000.0), Some(5000.0)])
    );
    w.shortcut('z');
    w.rt.click("chart-value-steps");
    w.pick("maximum");
    w.press(Key::Backspace);
    w.press(Key::Enter);
    assert_eq!(w.rt.state.project().charts[0].bounds, [Some(1000.0), None]);
    w.shortcut('z');
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let w = file.open();
    assert_eq!(
        w.rt.state.project().charts[0].bounds,
        [Some(1000.0), Some(5000.0)]
    );
    drop(w);
    let mut saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap();
    saved["version"] = (persistence::VERSION - 1).into();
    saved["projects"][0]["charts"][0]
        .as_object_mut()
        .unwrap()
        .remove("bounds");
    std::fs::write(file.path(), serde_json::to_vec(&saved).unwrap()).unwrap();
    assert_eq!(file.open().rt.state.project().charts[0].bounds, [None; 2]);
}

#[test]
fn chart_value_bounds_reject_bad_limits_and_cancel_stale_drafts() {
    let mut w = Window::open();
    w.tool("add-chart");
    chart_bound(&mut w, "maximum", "10");
    w.rt.click("chart-value-steps");
    w.pick("minimum");
    w.keys("12\n");
    assert!(w.rt.state.name_error().unwrap().contains("less than"));
    assert!(w.rt.take_announcements().iter().any(|(text, region)| text
        == "Minimum must be less than maximum."
        && *region == rune::LiveRegion::Assertive));
    assert_eq!(w.rt.state.project().charts[0].bounds, [None, Some(10.0)]);
    w.keys("2");
    w.shortcut('z');
    assert!(w.rt.state.renaming.is_some());
    assert_eq!(w.rt.state.project().charts[0].bounds, [None, Some(10.0)]);
    w.press(Key::Escape);
    w.rt.click("chart-value-steps");
    w.pick("minimum");
    w.keys("NaN\n");
    assert!(w.rt.state.name_error().unwrap().contains("Enter a number"));
    w.rt.update(|s, tx| s.act("undo", tx));
    w.rt.frame(FRAME);
    assert!(w.rt.state.renaming.is_some());
    assert_eq!(w.rt.state.project().charts[0].bounds, [None, Some(10.0)]);
    w.press(Key::Escape);
    w.rt.click("chart-value-steps");
    w.pick("minimum");
    w.keys("5");
    w.press(Key::Escape);
    w.rt.click("chart-value-steps");
    w.pick("maximum");
    w.keys("1.000,00\n");
    assert!(w.rt.state.name_error().unwrap().contains("period"));
    assert_eq!(w.rt.state.project().charts[0].bounds, [None, Some(10.0)]);
    w.press(Key::Escape);
    w.rt.click("table-0-title");
    w.tool("add-chart");
    w.rt.update(|s, _| s.project_mut().chart = Some(0));
    w.rt.frame(FRAME);
    w.rt.click("chart-value-steps");
    w.pick("minimum");
    w.keys("2");
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.charts.remove(0);
        p.chart = Some(0);
    });
    w.rt.frame(FRAME);
    assert!(w.rt.state.renaming.is_none());
    assert_eq!(w.rt.state.project().charts[0].bounds, [None; 2]);
    assert!(w.rt.state.notice.unwrap().contains("canceled"));
}

#[test]
fn chart_value_bounds_keep_automatic_stacked_area_component_labels() {
    let mut w = Window::open();
    scatter_data(
        &mut w,
        &[
            ["Day", "Before", "Change", ""],
            ["Monday", "10", "-4", ""],
            ["Tuesday", "10", "-4", ""],
        ],
    );
    w.rt.click("table-0-title");
    w.tool("add-chart");
    w.rt.click("chart-type-area");
    w.rt.click("chart-stacked");
    w.rt.click("chart-values");
    w.rt.update(|s, _| s.project_mut().charts[0].size = [600.0, 400.0]);
    w.rt.frame(FRAME);
    assert!(scatter_ticks(&w, "chart-0-value-").contains(&"-4".to_owned()));
}

#[test]
fn chart_axes_have_round_labels_that_fit_what_they_measure() {
    let labels = |rows: &[[&str; 4]], kind: &str| {
        let mut w = Window::open();
        scatter_data(&mut w, rows);
        w.rt.click("table-0-title");
        w.tool("add-chart");
        w.rt.click(&format!("chart-type-{kind}"));
        w.rt.frame(FRAME);
        scatter_ticks(&w, "chart-0-tick-")
    };
    let amounts = |a, b| {
        [
            ["Month", "Amount", "", ""],
            ["May", a, "", ""],
            ["June", b, "", ""],
        ]
    };
    for kind in ["column", "line", "area", "bar"] {
        let sales = labels(&amounts("$12000", "$4800"), kind);
        assert_eq!(sales, ["$3,000", "$6,000", "$9,000", "$12,000"], "{kind}");
    }
    let column = |a, b| labels(&amounts(a, b), "column");
    assert_eq!(
        column("$1.80", "$0.75"),
        ["$0.50", "$1.00", "$1.50", "$2.00"]
    );
    // Nobody hires half a person, and an hour has 60 minutes.
    assert_eq!(column("3", "2"), ["1", "2", "3"]);
    assert_eq!(column("11.6%", "4%"), ["3%", "6%", "9%", "12%"]);
    assert_eq!(
        column("1:55:00", "0:40:00"),
        ["0:30:00", "1:00:00", "1:30:00", "2:00:00"]
    );
    // A small loss is there to see, but takes no whole step.
    assert_eq!(
        column("$12000", "-$300"),
        ["$3,000", "$6,000", "$9,000", "$12,000"]
    );
    assert_eq!(column("112500", "0"), ["30K", "60K", "90K", "120K"]);
}

#[test]
fn chart_logarithmic_axes_space_equal_ratios_equally() {
    let mut w = Window::open();
    scatter_data(
        &mut w,
        &[
            ["Year", "Users", "", ""],
            ["1", "3", "", ""],
            ["10", "0", "", ""],
            ["100", "300", "", ""],
            ["1000", "30000", "", ""],
        ],
    );
    let rect = |w: &Window, key: &str| {
        let mut all = w.rt.elements().into_iter();
        all.find(|e| e.key.as_deref() == Some(key)).unwrap().rect
    };
    w.rt.click("table-0-title");
    w.tool("add-chart");
    for kind in ["column", "bar", "line", "area"] {
        w.rt.click(&format!("chart-type-{kind}"));
        if kind == "column" {
            w.rt.click("chart-value-steps");
            w.pick("log-y");
        }
        w.rt.frame(FRAME);
        // The names of the years aren't values, and 0 has no place on the axis.
        w.rt.update(|s, _| s.project_mut().charts[0].range.min.col = 1);
        w.rt.frame(FRAME);
        let labels = scatter_ticks(&w, "chart-0-tick-");
        assert_eq!(
            labels.first().map(|s| &**s),
            Some("1"),
            "{kind}: {labels:?}"
        );
        assert_eq!(
            labels.last().map(|s| &**s),
            Some("100K"),
            "{kind}: {labels:?}"
        );
        assert!(w.rt.find("chart-logarithmic-note").is_some(), "{kind}");
        let mark = if matches!(kind, "column" | "bar") {
            "bar"
        } else {
            "point"
        };
        assert!(w.rt.find(&format!("chart-0-{mark}-B3")).is_none(), "{kind}");
        let end = |cell: &str| {
            let r = rect(&w, &format!("chart-0-{mark}-{cell}"));
            match kind {
                "column" => r[1],
                "bar" => r[0] + r[2],
                _ => r[1] + r[3] / 2.0,
            }
        };
        let (a, b) = (end("B2") - end("B4"), end("B4") - end("B5"));
        assert!((a - b).abs() < 0.1 && a.abs() > 20.0, "{kind}: {a} {b}");
    }
    // Stacking and a logarithmic axis replace each other.
    w.rt.update(|s, _| {
        let chart = &mut s.project_mut().charts[0];
        assert_eq!(chart.logs(), [false, true]);
        chart.stacked = true;
        assert_eq!(chart.logs(), [false, false]);
        chart.set_logarithmic(1, true);
        assert!(!chart.stacked);
    });
}

#[test]
fn chart_logarithmic_scatter_axes_undo_refuse_zero_limits_and_reopen() {
    let file = super::persistence_tests::Workspace::new();
    let mut w = file.open();
    scatter_data(
        &mut w,
        &[
            ["Mass", "Energy", "", ""],
            ["0.5", "20", "", ""],
            ["50", "2000", "", ""],
            ["5000", "200000", "", ""],
        ],
    );
    w.rt.click("table-0-title");
    w.rt.update(|s, tx| s.act("add-chart-scatter", tx));
    w.rt.frame(FRAME);
    for axis in ["log-x", "log-y"] {
        w.rt.click("chart-value-steps");
        w.pick(axis);
    }
    w.rt.frame(FRAME);
    let center = |w: &Window, cell: &str| {
        let (x, y) = w.rt.find(&format!("chart-0-point-{cell}")).unwrap();
        [x, y]
    };
    // A power law is a straight line, and its trend line isn't one.
    let [a, b, c] = ["B2", "B3", "B4"].map(|cell| center(&w, cell));
    for axis in 0..2 {
        assert!(((b[axis] - a[axis]) - (c[axis] - b[axis])).abs() < 0.1);
    }
    let labels = scatter_ticks(&w, "chart-0-x-tick-");
    assert!(
        labels.contains(&"10".into()) && labels.contains(&"10K".into()),
        "{labels:?}"
    );
    w.rt.click("chart-value-steps");
    w.pick("minimum");
    w.keys("0\n");
    assert_eq!(w.rt.state.project().charts[0].bounds, [None; 2]);
    assert!(w.rt.state.renaming.is_some());
    w.press(Key::Escape);
    chart_bound(&mut w, "minimum", "15");
    assert_eq!(scatter_ticks(&w, "chart-0-tick-")[0], "15");
    w.shortcut('z');
    w.shortcut('z');
    assert_eq!(w.rt.state.project().charts[0].logs(), [true, false]);
    w.act("redo");
    assert_eq!(w.rt.state.project().charts[0].logs(), [true, true]);
    w.rt.frame(1.0);
    w.wait_save();
    drop(w);
    let w = file.open();
    assert_eq!(w.rt.state.project().charts[0].logarithmic, [true, true]);
}

#[test]
fn chart_value_steps_space_the_grid_without_moving_marks() {
    for kind in ["column", "bar", "line", "area", "scatter"] {
        let mut w = Window::open();
        scatter_data(
            &mut w,
            &[
                ["X", "Profit", "", ""],
                ["-1", "-4", "", ""],
                ["1", "4", "", ""],
            ],
        );
        w.rt.click("table-0-title");
        w.tool("add-chart");
        w.rt.click(&format!("chart-type-{kind}"));
        w.rt.frame(FRAME);
        let key = if matches!(kind, "column" | "bar") {
            "chart-0-bar-B2"
        } else {
            "chart-0-point-B2"
        };
        let before = w.at(key);
        let xlabels = scatter_ticks(&w, "chart-0-x-tick-");
        w.rt.click("chart-value-steps");
        w.pick("8");
        assert_eq!(w.rt.state.project().charts[0].steps, Some(8));
        let mut rules: Vec<_> =
            w.rt.elements()
                .iter()
                .filter(|e| {
                    e.key.as_deref().is_some_and(|key| {
                        key.starts_with("chart-0-grid-") || key == "chart-0-baseline"
                    })
                })
                .map(|e| e.rect[usize::from(kind != "bar")])
                .collect();
        rules.sort_by(f32::total_cmp);
        assert_eq!(rules.len(), 9, "{kind}: {rules:?}");
        let step = rules[1] - rules[0];
        assert!(
            rules.windows(2).all(|r| (r[1] - r[0] - step).abs() < 0.1),
            "{kind}: {rules:?}"
        );
        assert_eq!(w.at(key), before);
        assert_eq!(scatter_ticks(&w, "chart-0-x-tick-"), xlabels);
        if kind == "scatter" {
            scatter_data(
                &mut w,
                &[
                    ["X", "Profit", "", ""],
                    ["-1", "-200", "", ""],
                    ["1", "400", "", ""],
                ],
            );
            w.rt.click("chart-grid-lines");
            w.rt.frame(FRAME);
            assert_eq!(scatter_ticks(&w, "chart-0-tick-").len(), 9);
            assert!(w.rt.find("chart-0-baseline").is_some());
        }
    }
}

#[test]
fn chart_value_steps_work_with_keyboard_voiceover_copy_undo_and_reopen() {
    use rune::a11y::Action;
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.tool("add-chart");
    w.rt.click("chart-type-scatter");
    w.rt.frame(FRAME);
    w.rt.update(|_, tx| tx.focus("chart-value-steps", true));
    w.rt.frame(FRAME);
    w.press(Key::Enter);
    w.pick("8");
    assert_eq!(scatter_ticks(&w, "chart-0-tick-").len(), 9);
    w.shortcut('z');
    assert_eq!(w.rt.state.project().charts[0].steps, None);
    assert!(w.rt.accessibility_action("chart-value-steps", Action::Click, None));
    w.rt.frame(FRAME);
    w.pick("8");
    w.shortcut('d');
    assert!(
        w.rt.state
            .project()
            .charts
            .iter()
            .all(|c| c.steps == Some(8))
    );
    w.shortcut('z');
    w.rt.click("chart-value-steps");
    w.pick("auto");
    assert_eq!(w.rt.state.project().charts[0].steps, None);
    w.shortcut('z');
    assert_eq!(w.rt.state.project().charts[0].steps, Some(8));
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let w = file.open();
    assert_eq!(w.rt.state.project().charts[0].steps, Some(8));
    drop(w);
    let mut saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap();
    saved["version"] = (persistence::VERSION - 1).into();
    saved["projects"][0]["charts"][0]
        .as_object_mut()
        .unwrap()
        .remove("steps");
    std::fs::write(file.path(), serde_json::to_vec(&saved).unwrap()).unwrap();
    assert_eq!(file.open().rt.state.project().charts[0].steps, None);
}

#[test]
fn chart_value_steps_refuse_a_drag_and_a_replaced_chart() {
    use rune::a11y::Action;
    let mut w = Window::open();
    w.tool("add-chart");
    let (x, y) = w.at("chart-0-title");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x + 20.0, y + 20.0);
    w.rt.frame(FRAME);
    w.rt.accessibility_action("chart-value-steps", Action::Click, None);
    w.rt.frame(FRAME);
    assert!(w.rt.resolve_popup(Some("8")).is_err());
    assert_eq!(w.rt.state.project().charts[0].steps, None);
    w.press(Key::Escape);
    w.rt.pointer_up(x + 20.0, y + 20.0);
    w.rt.click("table-0-title");
    w.tool("add-chart");
    w.rt.update(|s, _| s.project_mut().chart = Some(0));
    w.rt.frame(FRAME);
    w.rt.click("chart-value-steps");
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.charts.remove(0);
        p.chart = Some(0);
    });
    w.pick("8");
    assert_eq!(w.rt.state.project().charts[0].steps, None);
    assert!(w.rt.state.notice.unwrap().contains("chart changed"));
}

#[test]
fn chart_currency_axes_group_thousands_and_keep_negative_signs() {
    for kind in ["column", "bar", "line", "area", "scatter"] {
        let mut w = Window::open();
        scatter_data(
            &mut w,
            &[
                ["X", "Amount", "", ""],
                [
                    if kind == "scatter" { "0" } else { "High" },
                    "$15000",
                    "",
                    "",
                ],
                [
                    if kind == "scatter" { "1" } else { "Low" },
                    "-$5000",
                    "",
                    "",
                ],
            ],
        );
        w.rt.click("table-0-title");
        w.tool("add-chart");
        w.rt.click(&format!("chart-type-{kind}"));
        w.rt.frame(FRAME);
        let labels = scatter_ticks(&w, "chart-0-tick-");
        assert!(labels.contains(&"$15,000".into()), "{kind}: {labels:?}");
        assert!(labels.contains(&"-$5,000".into()), "{kind}: {labels:?}");
        assert!(
            w.rt.elements()
                .iter()
                .filter(|e| e
                    .key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("chart-0-tick-")))
                .all(|e| !e.text_cut),
            "{kind}"
        );
    }
}

#[test]
fn chart_currency_axes_keep_nearby_balances_precise_and_visible() {
    for (low, middle, high, minimum, maximum) in [
        ("$123456", "$123456.50", "$123457", 123456.0, 123457.0),
        ("$1000000", "$1000010", "$1000030", 1000000.0, 1000030.0),
    ] {
        let mut w = Window::open();
        scatter_data(
            &mut w,
            &[
                ["X", "Balance", "", ""],
                ["0", low, "", ""],
                ["1", middle, "", ""],
                ["2", high, "", ""],
            ],
        );
        w.rt.click("table-0-title");
        w.tool("add-chart");
        w.rt.click("chart-type-scatter");
        for height in [charts::SIZE[1], 320.0] {
            w.rt.update(|s, _| s.project_mut().charts[0].size[1] = height);
            w.rt.frame(FRAME);
            let labels = scatter_ticks(&w, "chart-0-tick-");
            assert!(labels.len() >= 3, "{labels:?}");
            assert_eq!(
                labels.len(),
                labels.iter().collect::<HashSet<_>>().len(),
                "{labels:?}"
            );
            for label in &labels {
                let number = label.trim_start_matches('$').replace(',', "");
                let (number, factor) = match number.chars().last().unwrap() {
                    'K' => (&number[..number.len() - 1], 1e3),
                    'M' => (&number[..number.len() - 1], 1e6),
                    _ => (&*number, 1.0),
                };
                let value = number.parse::<f64>().unwrap() * factor;
                assert!(
                    value >= minimum - 1e-6 && value <= maximum + 1e-6,
                    "{labels:?}"
                );
            }
            assert!(
                labels.iter().any(|s| s.contains(',') || s.ends_with('M')),
                "{labels:?}"
            );
            assert!(
                w.rt.elements()
                    .iter()
                    .filter(|e| e
                        .key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("chart-0-tick-")))
                    .all(|e| !e.text_cut),
                "{labels:?}"
            );
        }
    }
}

#[test]
fn chart_currency_axes_fit_large_payments_and_custom_currency_refunds() {
    for kind in ["column", "bar", "scatter"] {
        let mut w = Window::open();
        scatter_data(
            &mut w,
            &[
                ["X", "Amount", "", ""],
                [
                    if kind == "scatter" { "0" } else { "Payment" },
                    "$1000000000",
                    "",
                    "",
                ],
                [
                    if kind == "scatter" { "1" } else { "Refund" },
                    "-$500000000",
                    "",
                    "",
                ],
            ],
        );
        w.rt.click("table-0-title");
        w.tool("add-chart");
        w.rt.click(&format!("chart-type-{kind}"));
        w.rt.frame(FRAME);
        let labels = scatter_ticks(&w, "chart-0-tick-");
        assert!(labels.iter().any(|s| s.ends_with('B')), "{labels:?}");
        assert!(labels.iter().any(|s| s.starts_with("-$")), "{labels:?}");
        if kind != "scatter" {
            assert!(labels.contains(&"$0.5B".into()), "{labels:?}");
        }
        scatter_data(
            &mut w,
            &[
                ["X", "Amount", "", ""],
                [
                    if kind == "scatter" { "0" } else { "Payment" },
                    "$123456.78",
                    "",
                    "",
                ],
                [
                    if kind == "scatter" { "1" } else { "Refund" },
                    "-$123456.78",
                    "",
                    "",
                ],
            ],
        );
        w.rt.update(|s, _| {
            s.project_mut().tables[0].sheet.restyle(
                Rect::new(Pos::new(1, 1), Pos::new(1, 2)),
                |style| {
                    style.format = Format::Custom(crate::engine::pattern::Pattern::new("€#,##0.00"))
                },
            );
            s.project_mut().recalculate();
        });
        w.rt.frame(FRAME);
        let labels: Vec<_> =
            w.rt.elements()
                .into_iter()
                .filter(|e| {
                    e.key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("chart-0-tick-"))
                })
                .collect();
        assert!(
            labels
                .iter()
                .any(|e| e.text.as_deref().is_some_and(|s| s.starts_with("-€"))),
            "{kind}"
        );
        assert!(labels.iter().all(|e| !e.text_cut), "{kind}: {labels:?}");
    }
}

#[test]
fn chart_currency_axes_do_not_change_dates_when_amounts_gain_cents() {
    let mut w = Window::open();
    scatter_data(
        &mut w,
        &[
            ["Date", "Balance", "", ""],
            ["1/1/2026", "$12000", "", ""],
            ["1/7/2026", "$15000", "", ""],
        ],
    );
    w.rt.click("table-0-title");
    w.tool("add-chart");
    w.rt.click("chart-type-scatter");
    w.rt.update(|s, _| s.project_mut().charts[0].size[0] = 450.0);
    w.rt.frame(FRAME);
    let dates = scatter_ticks(&w, "chart-0-x-tick-");
    let x = w.at("chart-0-point-B3").0;
    w.rt.click("table-0-B3");
    w.keys("15000.25\n");
    assert_eq!(scatter_ticks(&w, "chart-0-x-tick-"), dates);
    assert_eq!(w.at("chart-0-point-B3").0, x);
    assert!(
        scatter_ticks(&w, "chart-0-tick-")
            .iter()
            .any(|s| s.contains(','))
    );
    w.shortcut('z');
    assert_eq!(scatter_ticks(&w, "chart-0-x-tick-"), dates);
}

#[test]
fn chart_grid_lines_keep_labels_marks_and_keyboard_voiceover_access() {
    use rune::a11y::Action;
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-title");
    w.tool("add-chart");
    w.rt.click("chart-type-scatter");
    w.rt.frame(FRAME);
    let point = w.at("chart-0-point-C2");
    assert!(w.rt.find("chart-0-x-grid-0").is_some());
    w.rt.update(|_, tx| tx.focus("chart-grid-lines", true));
    w.press(Key::Text(" ".into()));
    assert!(!w.rt.state.project().charts[0].grid_lines);
    assert!(w.rt.find("chart-0-x-grid-0").is_none());
    assert!(w.rt.find("chart-0-x-baseline").is_some());
    assert!(w.rt.find("chart-0-tick-0").is_some());
    assert_eq!(w.at("chart-0-point-C2"), point);
    w.shortcut('z');
    assert!(w.rt.state.project().charts[0].grid_lines);
    assert!(w.rt.accessibility_action("chart-grid-lines", Action::Click, None));
    w.rt.frame(FRAME);
    assert!(!w.rt.state.project().charts[0].grid_lines);
    w.shortcut('d');
    assert!(
        w.rt.state
            .project()
            .charts
            .iter()
            .all(|chart| !chart.grid_lines)
    );
    w.shortcut('z');
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let w = file.open();
    assert!(!w.rt.state.project().charts[0].grid_lines);
    drop(w);
    let mut saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap();
    saved["version"] = (persistence::VERSION - 1).into();
    saved["projects"][0]["charts"][0]
        .as_object_mut()
        .unwrap()
        .remove("grid_lines");
    std::fs::write(file.path(), serde_json::to_vec(&saved).unwrap()).unwrap();
    assert!(file.open().rt.state.project().charts[0].grid_lines);
}

#[test]
fn chart_grid_lines_do_not_change_during_a_drag() {
    use rune::a11y::Action;
    let mut w = Window::open();
    w.tool("add-chart");
    w.rt.frame(FRAME);
    let (x, y) = w.at("chart-0-title");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x + 20.0, y + 20.0);
    w.rt.frame(FRAME);
    w.rt.accessibility_action("chart-grid-lines", Action::Click, None);
    w.rt.frame(FRAME);
    assert!(w.rt.state.project().charts[0].grid_lines);
    w.press(Key::Escape);
    w.rt.pointer_up(x + 20.0, y + 20.0);
}

#[test]
fn chart_grid_lines_keep_zero_axes_and_geometry_for_each_kind() {
    for kind in ["column", "bar", "line", "area", "scatter"] {
        let mut w = Window::open();
        scatter_data(
            &mut w,
            &[
                ["X", "Profit", "", ""],
                ["-1", "-4", "", ""],
                ["1", "4", "", ""],
            ],
        );
        w.rt.click("table-0-title");
        w.tool("add-chart");
        w.rt.click(&format!("chart-type-{kind}"));
        w.rt.frame(FRAME);
        let key = match kind {
            "column" | "bar" => "chart-0-bar-B2",
            _ => "chart-0-point-B2",
        };
        let mark = w.at(key);
        let labels = scatter_ticks(&w, "chart-0-tick-");
        assert!(!labels.is_empty(), "{kind}");
        assert!(
            w.rt.elements().iter().any(|e| e
                .key
                .as_deref()
                .is_some_and(|k| k.starts_with("chart-0-grid-"))),
            "{kind}"
        );
        w.rt.click("chart-grid-lines");
        w.rt.frame(FRAME);
        assert!(w.rt.find("chart-0-baseline").is_some(), "{kind}");
        assert!(
            !w.rt.elements().iter().any(|e| e
                .key
                .as_deref()
                .is_some_and(|k| k.starts_with("chart-0-grid-"))),
            "{kind}"
        );
        if kind == "scatter" {
            assert!(w.rt.find("chart-0-x-baseline").is_some());
            assert!(w.rt.find("chart-0-x-grid-0").is_none());
        }
        assert_eq!(w.at(key), mark, "{kind}");
        assert_eq!(scatter_ticks(&w, "chart-0-tick-"), labels, "{kind}");
    }
}

fn chart_says(w: &Window, label: &str) -> bool {
    let tree = w.rt.accessibility_tree();
    tree.nodes
        .iter()
        .any(|(_, n)| n.label().is_some_and(|s| s.contains(label)))
}

#[test]
fn scatter_pairs_use_numeric_spacing_and_follow_edits() {
    let mut w = Window::open();
    scatter_data(
        &mut w,
        &[
            ["Label", "Distance", "Height", "Width"],
            ["One", "0", "5", "10"],
            ["Two", "1", "7", "11"],
            ["Three", "4", "9", "12"],
        ],
    );
    w.rt.click("table-0-title");
    w.tool("add-chart");
    w.rt.click("chart-type-scatter");
    w.rt.frame(FRAME);
    assert!(w.rt.find("chart-0-point-B2").is_none());
    let a = w.at("chart-0-point-C2");
    let b = w.at("chart-0-point-C3");
    let c = w.at("chart-0-point-C4");
    assert!(((c.0 - a.0) / (b.0 - a.0) - 4.0).abs() < 0.01);
    assert_eq!(a.0, w.at("chart-0-point-D2").0);
    assert!(a.1 > b.1 && b.1 > c.1);
    w.rt.click("table-0-B3");
    w.keys("2\n");
    assert!(w.at("chart-0-point-C3").0 > b.0);
}

#[test]
fn scatter_missing_pairs_and_visible_body_rows() {
    let mut w = Window::open();
    scatter_data(
        &mut w,
        &[
            ["X", "Low", "High", ""],
            ["0", "4", "8", ""],
            ["1", "=1/0", "9", ""],
            ["4", "8", "", ""],
            ["unknown", "10", "11", ""],
            ["9", "17", "18", ""],
        ],
    );
    w.rt.update(|s, _| s.project_mut().tables[0].footer = true);
    w.rt.click("table-0-title");
    w.rt.update(|s, tx| s.act("add-chart-scatter", tx));
    w.rt.frame(FRAME);
    for key in ["B3", "C4", "B5", "B6", "C6"] {
        assert!(
            w.rt.find(&format!("chart-0-point-{key}")).is_none(),
            "{key}"
        );
    }
    let a = w.at("chart-0-point-B2").0;
    let b = w.at("chart-0-point-C3").0;
    let c = w.at("chart-0-point-B4").0;
    assert!(((c - a) / (b - a) - 4.0).abs() < 0.01);
    w.menu("table-0-col-0", "filter:0:2");
    assert!(w.rt.find("chart-0-point-B2").is_none());
    assert!(w.rt.find("chart-0-point-C3").is_some());
    w.rt.click("table-0-clear-filter");
    w.rt.update(|s, _| {
        s.project_mut().tables[0].hidden_rows.insert(2);
        s.project_mut().tables[0].hidden_cols.insert(2);
    });
    w.rt.frame(FRAME);
    assert!(w.rt.find("chart-0-point-C2").is_none());
    assert!(w.rt.find("chart-0-point-B2").is_some());
    w.rt.update(|s, _| s.project_mut().tables[0].hidden_cols.clear());
    w.rt.frame(FRAME);
    w.drag(w.at("table-0-B6"), w.at("table-0-C6"));
    w.rt.update(|s, tx| s.act("add-chart-scatter", tx));
    w.rt.frame(FRAME);
    assert!(w.rt.find("chart-1-point-C6").is_none());
}

#[test]
fn scatter_dates_use_numeric_spacing_and_axis_specific_formats() {
    let mut w = Window::open();
    scatter_data(
        &mut w,
        &[
            ["Day", "Y", "", ""],
            ["1/1/2026", "4", "", ""],
            ["1/2/2026", "4", "", ""],
            ["1/5/2026", "4", "", ""],
        ],
    );
    w.rt.click("table-0-title");
    w.rt.update(|s, tx| s.act("add-chart-scatter", tx));
    w.rt.frame(FRAME);
    let [a, b, c] = ["B2", "B3", "B4"].map(|at| w.at(&format!("chart-0-point-{at}")).0);
    assert!(((c - a) / (b - a) - 4.0).abs() < 0.01);
    let labels = scatter_ticks(&w, "chart-0-x-tick-");
    assert!(labels.contains(&"Jan 2, 2026".into()) && labels.contains(&"Jan 4, 2026".into()));
    assert!(labels.iter().all(|s| !s.contains(':')));
    w.drag(w.at("table-0-A2"), w.at("table-0-A4"));
    w.rt.update(|s, tx| s.format("pattern:mmmm yyyy", tx));
    w.rt.frame(FRAME);
    assert_eq!(scatter_ticks(&w, "chart-0-x-tick-"), labels);
    w.rt.click("table-0-A2");
    w.rt.update(|s, tx| s.format("date", tx));
    w.rt.frame(FRAME);
    assert_eq!(scatter_ticks(&w, "chart-0-x-tick-"), labels);
    assert!(
        scatter_ticks(&w, "chart-0-x-tick-")
            .iter()
            .all(|s| !s.contains(':'))
    );
}

#[test]
fn fx7_imported_date_patterns_with_empty_zero_sections_keep_date_axes() {
    let mut w = Window::open();
    scatter_data(
        &mut w,
        &[
            ["Day", "Y", "", ""],
            ["1/1/2026", "4", "", ""],
            ["1/2/2026", "4", "", ""],
            ["1/5/2026", "4", "", ""],
        ],
    );
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0]
            .sheet
            .restyle(Rect::new(Pos::new(0, 1), Pos::new(0, 3)), |style| {
                style.format =
                    Format::Custom(crate::engine::pattern::Pattern::new(r#"[=0]"";yyyy-mm-dd"#));
            });
        p.recalculate();
    });
    w.rt.click("table-0-title");
    w.rt.update(|s, tx| s.act("add-chart-scatter", tx));
    w.rt.frame(FRAME);
    let labels = scatter_ticks(&w, "chart-0-x-tick-");
    assert!(labels.contains(&"Jan 2, 2026".into()) && labels.contains(&"Jan 4, 2026".into()));
}

#[test]
fn scatter_timestamps_keep_same_day_measurements_distinct() {
    for [start, end] in [
        ["1/5/2026 23:59:20", "1/6/2026 00:00:40"],
        ["1/5/2026 09:00", "1/5/2026 09:01"],
        ["1/5/2026 23:59:59", "1/6/2026 00:00"],
        ["1/5/2026 09:00", "1/6/2026 09:01"],
    ] {
        let mut w = Window::open();
        scatter_data(
            &mut w,
            &[
                ["Time", "Y", "", ""],
                [start, "5", "", ""],
                [end, "5", "", ""],
            ],
        );
        w.rt.click("table-0-title");
        w.rt.update(|s, tx| s.act("add-chart-scatter", tx));
        w.rt.frame(FRAME);
        if start == "1/5/2026 23:59:20" {
            w.rt.update(|s, _| s.project_mut().charts[0].size[0] = 480.0);
            w.rt.frame(FRAME);
        }
        let a = w.at("chart-0-point-B2");
        let b = w.at("chart-0-point-B3");
        assert!(b.0 - a.0 >= 7.0 && a.1 == b.1);
        let labels = scatter_ticks(&w, "chart-0-x-tick-");
        assert!(labels.len() > 1, "{start}: {labels:?}");
        assert_eq!(
            labels.len(),
            labels.iter().collect::<HashSet<_>>().len(),
            "{labels:?}"
        );
        assert!(end != "1/6/2026 09:01" || labels.iter().all(|s| !s.contains(':')));
        if start == "1/5/2026 09:00" {
            w.drag(w.at("table-0-A2"), w.at("table-0-A3"));
            w.rt.update(|s, tx| s.format("pattern:hh:mm", tx));
            w.rt.frame(FRAME);
            assert_eq!(scatter_ticks(&w, "chart-0-x-tick-"), labels);
        }
    }
}

#[test]
fn scatter_clocks_durations_midnight_and_imported_patterns() {
    for [start, end] in [
        ["9:59", "10:00"],
        ["06:00", "21:00"],
        ["26:05", "26:05:30"],
        ["HH:mm", "10:00"],
    ] {
        let mut w = Window::open();
        let imported = start == "HH:mm";
        let first = if imported { "9:59" } else { start };
        scatter_data(
            &mut w,
            &[
                ["Time", "Y", "", ""],
                [first, "5", "", ""],
                [end, "5", "", ""],
            ],
        );
        if imported {
            w.rt.update(|s, _| {
                s.project_mut().tables[0].sheet.restyle(
                    Rect::new(Pos::new(0, 1), Pos::new(0, 2)),
                    |style| {
                        style.format =
                            Format::Custom(crate::engine::pattern::Pattern::new("HH:mm"));
                    },
                );
                s.project_mut().recalculate();
            });
        }
        w.rt.click("table-0-title");
        w.rt.update(|s, tx| s.act("add-chart-scatter", tx));
        w.rt.frame(FRAME);
        for size in [charts::SIZE, charts::MIN_SIZE] {
            w.rt.update(|s, _| s.project_mut().charts[0].size = size);
            w.rt.frame(FRAME);
            let labels = scatter_ticks(&w, "chart-0-x-tick-");
            assert!(
                labels.len() > 1 && labels.iter().all(|s| s.contains(':')),
                "{start}: {labels:?}"
            );
            assert_eq!(
                labels.len(),
                labels.iter().collect::<HashSet<_>>().len(),
                "{labels:?}"
            );
            assert!(start != "06:00" || labels.iter().any(|s| s.starts_with("24:")));
            assert!(start != "26:05" || labels.iter().all(|s| s.starts_with("26:")));
        }
    }
    let mut w = Window::open();
    scatter_data(
        &mut w,
        &[
            ["Time", "Y", "", ""],
            ["22:30", "5", "", ""],
            ["", "5", "", ""],
            ["", "5", "", ""],
        ],
    );
    w.rt.click("table-0-A2");
    w.drag(w.at("table-0-fill"), w.at("table-0-A4"));
    w.rt.click("table-0-title");
    w.rt.update(|s, tx| s.act("add-chart-scatter", tx));
    w.rt.frame(FRAME);
    let labels = scatter_ticks(&w, "chart-0-x-tick-");
    assert!(labels.iter().any(|s| s.starts_with("24:")), "{labels:?}");
}

#[test]
fn scatter_mixed_clock_formats_keep_units_on_the_value_axis() {
    let mut w = Window::open();
    scatter_data(
        &mut w,
        &[
            ["X", "Time", "", ""],
            ["0", "9:59", "", ""],
            ["1", "10:00", "", ""],
        ],
    );
    w.rt.click("table-0-title");
    w.rt.update(|s, tx| s.act("add-chart-scatter", tx));
    w.rt.frame(FRAME);
    let labels = scatter_ticks(&w, "chart-0-tick-");
    assert!(labels.len() > 1 && labels.iter().all(|s| s.contains(':')));
    assert_eq!(labels.len(), labels.iter().collect::<HashSet<_>>().len());
    assert!(w.at("chart-0-point-B2").1 > w.at("chart-0-point-B3").1);
    w.drag(w.at("table-0-A2"), w.at("table-0-A3"));
    w.rt.update(|s, tx| s.format("pattern:0 hours", tx));
    w.rt.frame(FRAME);
    assert_eq!(scatter_ticks(&w, "chart-0-x-tick-"), ["0", "0.5", "1"]);
}

#[test]
fn scatter_date_time_sources_survive_reopen_and_follow_undo() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    scatter_data(
        &mut w,
        &[
            ["Time", "Y", "", ""],
            ["1/5/2026 09:00", "5", "", ""],
            ["1/5/2026 09:01", "5", "", ""],
            ["1/5/2026 09:03", "5", "", ""],
        ],
    );
    w.rt.click("table-0-title");
    w.rt.update(|s, tx| s.act("add-chart-scatter", tx));
    w.rt.frame(1.0);
    let before = w.at("chart-0-point-B3");
    drop(w);
    let mut w = file.open();
    assert_eq!(w.at("chart-0-point-B3"), before);
    w.rt.click("table-0-A3");
    w.keys("1/5/2026 09:02\n");
    assert!(w.at("chart-0-point-B3").0 > before.0);
    w.shortcut('z');
    assert_eq!(w.at("chart-0-point-B3"), before);
}

#[test]
fn scatter_keyboard_voiceover_and_drag_guard() {
    use rune::a11y::Action;
    let mut w = Window::open();
    w.rt.set_system_screen_reader(true);
    w.rt.click("table-0-B2");
    w.shortcut('k');
    w.keys("scatter\n");
    assert_eq!(w.rt.state.project().charts[0].kind, ChartKind::Scatter);
    w.rt.update(|_, tx| tx.focus("chart-type-line", true));
    w.press(Key::Text(" ".into()));
    assert_eq!(w.rt.state.project().charts[0].kind, ChartKind::Line);
    assert!(w.rt.accessibility_action("chart-type-scatter", Action::Click, None));
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().charts[0].kind, ChartKind::Scatter);
    assert!(chart_says(&w, "Scatter chart, Revenue"));
    assert!(chart_says(&w, "Sales: $4,800.00; Costs: $1,900.00"));
    w.rt.click("chart-type-line");
    let (x, y) = w.at("chart-0-title");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x + 20.0, y + 20.0);
    w.rt.frame(FRAME);
    w.rt.accessibility_action("chart-type-scatter", Action::Click, None);
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().charts[0].kind, ChartKind::Line);
    w.press(Key::Escape);
    w.rt.pointer_up(x + 20.0, y + 20.0);
    w.rt.click("chart-edit");
    let (x, y) = w.at("table-0-B2");
    let (u, v) = w.at("table-0-C3");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(u, v);
    w.rt.frame(FRAME);
    w.rt.accessibility_action("chart-type-scatter", Action::Click, None);
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().charts[0].kind, ChartKind::Line);
    w.rt.pointer_up(u, v);
}

#[test]
fn scatter_equal_extreme_numbers_and_a_source_without_pairs() {
    for [n, next] in [
        ["0", "0"],
        ["-0.0000000000000001"; 2],
        ["1.7976931348623157e308"; 2],
        ["5e-324"; 2],
        ["3.8", "=3.7+0.1"],
        ["-1.7e308", "0"],
        ["=2.8+0.86", "3.66000000000006"],
    ] {
        let mut w = Window::open();
        scatter_data(
            &mut w,
            &[["X", "Y", "", ""], [n, n, "", ""], [next, next, "", ""]],
        );
        w.rt.click("table-0-title");
        w.rt.update(|s, tx| s.act("add-chart-scatter", tx));
        w.rt.frame(FRAME);
        let (x, y) = w.at("chart-0-point-B2");
        let (left, top) = w.at("chart-0-resize-nw");
        let (right, bottom) = w.at("chart-0-resize-se");
        assert!(
            (left + 63.5..right - 23.5).contains(&x) && (top + 73.5..bottom - 37.5).contains(&y),
            "{n}"
        );
        for k in 0..32 {
            if let Some((x, _)) = w.rt.find(&format!("chart-0-x-grid-{k}")) {
                assert!(x >= left + 63.0 && x <= right - 23.0, "{n}: {x}");
            }
        }
        let labels = scatter_ticks(&w, "chart-0-x-tick-");
        assert_eq!(labels.len(), labels.iter().collect::<HashSet<_>>().len());
    }
    let mut w = Window::open();
    scatter_data(
        &mut w,
        &[["X", "Y", "", ""], ["1", "", "", ""], ["", "2", "", ""]],
    );
    w.rt.click("table-0-title");
    w.rt.update(|s, tx| s.act("add-chart-scatter", tx));
    w.rt.frame(FRAME);
    assert!(w.rt.find("chart-0-point-B3").is_none());
    assert!(chart_says(&w, "Choose two columns with paired numbers."));
}

#[test]
fn scatter_ticks_distinguish_nearby_measurements() {
    let mut w = Window::open();
    scatter_data(
        &mut w,
        &[
            ["Year", "Value", "", ""],
            ["2020", "1e-6", "", ""],
            ["2021", "1.000000001e-6", "", ""],
            ["2023", "1.000000001e-6", "", ""],
        ],
    );
    w.rt.click("table-0-title");
    w.rt.update(|s, tx| s.act("add-chart-scatter", tx));
    w.rt.frame(FRAME);
    for key in ["chart-0-x-tick-", "chart-0-tick-"] {
        let labels = scatter_ticks(&w, key);
        assert!(labels.len() > 1);
        assert_eq!(
            labels.len(),
            labels.iter().collect::<HashSet<_>>().len(),
            "{labels:?}"
        );
    }
}

#[test]
fn every_chart_edge_and_corner_anchors_the_opposite_side() {
    for (grip, offset, growth) in [
        ("n", [0., 16.], [0., -16.]),
        ("s", [0., 0.], [0., 16.]),
        ("w", [24., 0.], [-24., 0.]),
        ("e", [0., 0.], [24., 0.]),
        ("nw", [24., 16.], [-24., -16.]),
        ("ne", [0., 16.], [24., -16.]),
        ("sw", [24., 0.], [-24., 16.]),
        ("se", [0., 0.], [24., 16.]),
    ] {
        let mut w = Window::open();
        w.tool("add-chart");
        w.rt.frame(FRAME);
        let p = w.rt.state.project();
        let [x, y] = p.charts[0].position.get();
        let [width, height] = p.charts[0].size;
        let range = p.charts[0].range;
        let pan = p.pan.get();
        let (u, v) = w.at(&format!("chart-0-resize-{grip}"));
        w.drag((u, v), (u + 24., v + 16.));
        let p = w.rt.state.project();
        let chart = &p.charts[0];
        assert_eq!(
            chart.position.get(),
            [x + offset[0], y + offset[1]],
            "{grip}"
        );
        assert_eq!(
            chart.size,
            [width + growth[0], height + growth[1]],
            "{grip}"
        );
        assert_eq!(p.pan.get(), pan);
        assert_eq!(chart.range, range);
        assert_eq!(p.chart, Some(0));
        let (left, top) = w.at("chart-0-resize-nw");
        let (right, bottom) = w.at("chart-0-resize-se");
        assert_eq!([right - left, bottom - top], chart.size);
    }
}

#[test]
fn resize_reflows_live_and_escape_restores_geometry_after_clamping() {
    let mut w = Window::open();
    w.rt.click("table-0-title");
    w.tool("add-chart");
    w.rt.click("chart-type-line");
    w.inland();
    let nw = w.at("chart-0-resize-nw");
    let se = w.at("chart-0-resize-se");
    let point = w.at("chart-0-point-B2");
    let category = w.at("chart-0-category-1");
    let legend = w.at("chart-0-legend-1");
    w.rt.pointer_move(nw.0, nw.1);
    w.rt.pointer_down(nw.0, nw.1);
    w.rt.frame(FRAME);
    w.rt.pointer_move(nw.0 + 220.0, nw.1 + 160.0);
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().charts[0].size, charts::MIN_SIZE);
    assert_eq!(w.at("chart-0-resize-se"), se);
    assert_ne!(w.at("chart-0-point-B2"), point);
    assert_ne!(w.at("chart-0-category-1"), category);
    assert_ne!(w.at("chart-0-legend-1"), legend);
    w.rt.pointer_move(nw.0 - 50.0, nw.1 - 80.0);
    w.rt.frame(FRAME);
    assert_eq!(w.at("chart-0-resize-nw"), (nw.0 - 50.0, nw.1 - 80.0));
    assert_eq!(w.at("chart-0-resize-se"), se);
    w.keys("\x1b");
    w.rt.pointer_up(nw.0 - 50.0, nw.1 - 80.0);
    w.rt.frame(FRAME);
    assert_eq!(w.at("chart-0-resize-nw"), nw);
    assert_eq!(w.at("chart-0-resize-se"), se);
    assert_eq!(w.at("chart-0-point-B2"), point);
    assert_eq!(w.rt.state.project().chart, Some(0));
    assert!(w.rt.state.drag_origins.is_empty());
}

#[test]
fn dragging_an_unselected_chart_border_resizes_only_that_axis() {
    let mut w = Window::open();
    w.tool("add-chart");
    w.keys("\x1b");
    w.inland();
    assert!(w.rt.state.project().chart.is_none());
    let (x, y) = w.at("chart-0-resize-w");
    let right = w.at("chart-0-resize-e");
    w.drag((x + 2., y - 55.), (x - 58., y - 20.));
    assert_eq!(w.at("chart-0-resize-w"), (x - 60., y));
    assert_eq!(w.at("chart-0-resize-e"), right);
    assert_eq!(w.rt.state.project().chart, Some(0));
}

#[test]
fn chart_type_switches_in_place_and_preserves_the_full_source() {
    let mut w = Window::open();
    w.rt.click("table-0-title");
    w.tool("add-chart");
    w.inland();
    let (x, y) = w.at("chart-0-resize-nw");
    w.drag((x, y), (x - 80.0, y - 30.0));
    let position = w.rt.state.project().charts[0].position.get();
    let sales = w.at("chart-0-bar-B2");
    let title = w.at("chart-0-title");
    assert!(sales.0 < w.at("chart-0-bar-B3").0);

    w.rt.click("chart-type-bar");
    w.rt.frame(FRAME);
    let online = w.at("chart-0-bar-B2");
    let retail = w.at("chart-0-bar-B3");
    assert!(online.0 > retail.0 && online.1 < retail.1);
    w.rt.click("chart-type-line");
    w.rt.frame(FRAME);
    let online = w.at("chart-0-point-B2");
    let retail = w.at("chart-0-point-B3");
    assert!(online.0 < retail.0 && online.1 < retail.1);
    assert_eq!(online.0, w.at("chart-0-point-D2").0);

    w.rt.click("chart-type-pie");
    w.rt.frame(FRAME);
    assert!(w.rt.find("chart-0-slice-B2").is_some());
    assert!(w.rt.find("chart-0-total").is_none());
    w.rt.click("chart-series-2");
    w.rt.frame(FRAME);
    assert!(w.rt.find("chart-0-slice-C2").is_some());
    assert!(w.rt.find("chart-0-slice-B2").is_none());
    w.rt.click("chart-type-donut");
    w.rt.frame(FRAME);
    assert!(w.rt.find("chart-0-total").is_some());
    assert!(w.rt.find("chart-0-slice-C2").is_some());
    w.rt.click("chart-edit");
    w.rt.frame(FRAME);
    {
        let t = crate::theme::theme(false, false);
        let highlight = charts::highlights(&w.rt.state, 0, &t);
        let costs = highlight(Pos::new(2, 1));
        assert!(costs.is_some());
        assert_eq!(costs, highlight(Pos::new(0, 1)));
        assert_ne!(costs, highlight(Pos::new(2, 2)));
        assert!(highlight(B2).is_none());
    }
    w.rt.click("chart-cancel");
    w.rt.frame(FRAME);
    w.rt.click("chart-type-column");
    w.rt.frame(FRAME);
    // Edit Data can pan to reveal the source. Compare within the chart.
    let after = w.at("chart-0-bar-B2");
    let origin = w.at("chart-0-title");
    assert_eq!(
        (sales.0 - title.0, sales.1 - title.1),
        (after.0 - origin.0, after.1 - origin.1)
    );
    assert!(w.rt.find("chart-0-bar-D2").is_some());
    let p = w.rt.state.project();
    assert_eq!(p.charts.len(), 1);
    assert_eq!(p.charts[0].position.get(), position);
    assert_eq!(
        p.charts[0].size,
        [charts::SIZE[0] + 80., charts::SIZE[1] + 30.]
    );
    assert_eq!(p.charts[0].range.to_string(), "A1:D5");
    assert_eq!(p.tables[0].sheet.input(Pos::new(3, 1)), "=B2-C2");
}

#[test]
fn layout_and_new_objects_respect_a_resized_chart() {
    let mut w = Window::open();
    w.tool("add-chart");
    w.rt.frame(FRAME);
    let (x, y) = w.at("chart-0-resize-nw");
    w.drag((x, y), (x - 260.0, y - 80.0));
    let p = w.rt.state.project_mut();
    let [width, height] = p.charts[0].size;
    // Center the proposed object in the extra area gained by resizing.
    for table in &p.tables {
        table.position.set([0., -1000.]);
    }
    p.charts[0].position.set([0., 0.]);
    p.pan_to([-300., 0.]);
    let [x, y] = p.place_object([100., 100.], [800., 440.]);
    assert!(x >= width || y >= height || x + 100. <= 0. || y + 100. <= 0.);
    p.charts.push(p.charts[0].clone());
    p.arrange([3300., 900.]);
    let [a, b] = p.charts[0].position.get();
    let [c, d] = p.charts[1].position.get();
    assert_eq!(b, d);
    assert!(c >= a + width);
}

#[test]
fn chart_stepper_changes_the_plotted_series_without_the_inspector() {
    use rune::a11y::Action;
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        for (col, month) in [(1, "Jan"), (2, "Feb"), (3, "Mar")] {
            p.tables[0].sheet.enter(Pos::new(col, 0), month);
        }
        p.recalculate();
    });
    w.rt.click("table-0-title");
    w.choose("add-chart-donut");
    w.choose("inspector");
    assert!(!w.rt.state.inspector);
    assert!(chart_says(&w, "Next series: Feb"));
    let original = w.rt.state.project().charts[0].position.get();
    w.rt.click("chart-0-next");
    w.rt.frame(FRAME);
    assert!(w.rt.elements().iter().any(|e| {
        e.key.as_deref() == Some("chart-0-current-series") && e.text.as_deref() == Some("Feb")
    }));
    assert!(w.rt.find("chart-0-slice-C2").is_some());
    assert!(w.rt.find("chart-0-slice-B2").is_none());
    assert_eq!(w.rt.state.project().charts[0].position.get(), original);
    w.shortcut('z');
    assert!(w.rt.find("chart-0-slice-B2").is_some());
    let mut back = KeyEvent::from(Key::Text(" ".into()));
    back.mods.shift = true;
    w.rt.key(back);
    w.rt.frame(FRAME);
    assert!(w.rt.find("chart-0-slice-D2").is_some());
    w.press(Key::Text(" ".into()));
    assert!(w.rt.find("chart-0-slice-B2").is_some());
    w.press(Key::Text(" ".into()));
    assert!(w.rt.find("chart-0-slice-C2").is_some());
    w.press(Key::Right);
    assert_eq!(
        w.rt.state.project().charts[0].position.get()[0],
        original[0] + 1.0
    );
    w.rt.set_system_screen_reader(true);
    assert!(w.rt.accessibility_action("chart-0-previous", Action::Click, None));
    w.rt.frame(FRAME);
    assert!(w.rt.find("chart-0-slice-B2").is_some());
    assert!(
        w.rt.take_announcements()
            .iter()
            .any(|(text, _)| text == "Showing Jan")
    );
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].hidden_cols.insert(2);
        p.charts[0].size = charts::MIN_SIZE;
        p.recalculate();
    });
    w.rt.frame(FRAME);
    assert!(chart_says(&w, "Next series: Mar"));
    w.rt.update(|_, tx| tx.focus("chart-0-next", true));
    w.press(Key::Enter);
    assert!(w.rt.find("chart-0-slice-D2").is_some());
    w.press(Key::Left);
    assert_eq!(w.rt.state.project().charts[0].position.get(), original);
    w.press(Key::Escape);
    w.choose("inspector");
    assert!(w.rt.accessibility_tree().nodes.iter().any(|(_, node)| {
        node.author_id() == Some("chart-series-3")
            && node.toggled() == Some(rune::rune_a11y::Toggled::True)
    }));
    w.rt.click("chart-series-1");
    w.rt.frame(FRAME);
    assert!(chart_says(&w, "Next series: Mar"));
    w.rt.click("chart-0-next");
    w.rt.frame(1.0);
    w.wait_save();
    drop(w);
    let w = file.open();
    assert!(w.rt.find("chart-0-slice-D2").is_some());
    assert_eq!(w.reads(0, "D2"), "=B2-C2");
}

#[test]
fn chart_stepper_stays_out_of_locked_unselected_and_preview_charts() {
    let mut w = Window::open();
    w.rt.click("table-0-title");
    w.choose("add-chart-pie");
    let has = |w: &Window| w.rt.find("chart-0-series-stepper").is_some();
    assert!(has(&w));
    w.choose("lock");
    assert!(!has(&w));
    w.choose("unlock");
    w.rt.click("chart-edit");
    w.rt.frame(FRAME);
    assert!(!has(&w));
    w.rt.click("chart-cancel");
    w.rt.frame(FRAME);
    assert!(has(&w));
    w.rt.click("table-0-B2");
    assert!(!has(&w));
    w.rt.click("chart-0-title");
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].hidden_cols.extend([2, 3]);
        p.recalculate();
    });
    w.rt.frame(FRAME);
    assert!(!has(&w));
}

#[test]
fn chart_slices_follow_visible_positive_values_and_series_tracks_insertions() {
    let mut w = Window::open();
    let p = w.rt.state.project_mut();
    p.tables[0].sheet.enter(B2, "-12");
    p.tables[0].sheet.enter(Pos::new(1, 2), "0");
    p.recalculate();
    w.rt.click("table-0-title");
    w.tool("add-chart");
    w.rt.frame(FRAME);
    w.rt.click("chart-type-pie");
    w.rt.frame(FRAME);
    assert!(w.rt.find("chart-0-positive-only").is_some());
    assert!(w.rt.find("chart-0-slice-B2").is_none());
    assert!(w.rt.find("chart-0-slice-B3").is_none());
    assert!(w.rt.find("chart-0-slice-B4").is_some());
    assert!(w.rt.find("chart-0-slice-B5").is_some());
    w.rt.click("chart-series-2");
    w.rt.frame(FRAME);
    w.menu("table-0-col-0", "filter:0:2");
    assert!(w.rt.find("chart-0-slice-C2").is_none());
    assert!(w.rt.find("chart-0-slice-C3").is_some());
    w.rt.click("table-0-clear-filter");
    w.rt.frame(FRAME);
    assert!(w.rt.find("chart-0-slice-C2").is_some());
    w.menu("table-0-col-1", "col-left");
    assert_eq!(w.rt.state.project().charts[0].series, Some(3));
    assert!(w.rt.find("chart-0-slice-D2").is_some());
    w.menu("table-0-col-3", "delete-cols");
    assert_eq!(w.rt.state.project().charts[0].series, None);
}

#[test]
fn chart_follows_data_and_moves_independently() {
    let mut w = Window::open();
    w.drag(w.at("table-0-A1"), w.at("table-0-C4"));
    w.tool("add-chart");
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    assert_eq!(p.chart, Some(0));
    assert_eq!(p.charts[0].range.to_string(), "A1:C4");
    let table_at = p.tables[0].position.get();
    let (x, y) = w.at("chart-0-title");
    w.drag((x, y), (x + 33.0, y - 20.0));
    assert_eq!(w.at("chart-0-title"), (x + 33.0, y - 20.0));
    assert_eq!(w.rt.state.project().tables[0].position.get(), table_at);
    let (_, y) = w.at("chart-0-bar-B3");
    w.rt.click("table-0-B3");
    w.keys("250\n");
    assert_eq!(w.rt.state.project().chart, None);
    assert!(w.at("chart-0-bar-B3").1 > y);
}

#[test]
fn chart_data_previews_and_applies_ranges_without_changing_cells() {
    let mut w = Window::open();
    w.drag(w.at("table-0-B2"), w.at("table-0-B4"));
    w.tool("add-chart");
    w.rt.frame(FRAME);
    w.rt.click("chart-edit");
    w.rt.frame(FRAME);
    let t = crate::theme::theme(false, false);
    assert!(charts::highlights(&w.rt.state, 0, &t)(B2).is_some());
    assert!(charts::highlights(&w.rt.state, 1, &t)(B2).is_none());
    w.drag(w.at("table-1-A1"), w.at("table-1-B3"));
    assert!(charts::highlights(&w.rt.state, 1, &t)(B2).is_some());
    assert!(charts::highlights(&w.rt.state, 0, &t)(B2).is_none());
    w.keys("\x1b");
    assert_eq!(w.rt.state.project().charts[0].range.to_string(), "B2:B4");
    assert_eq!(w.rt.state.chart_data, None);
    w.rt.click("chart-edit");
    w.rt.frame(FRAME);
    w.drag(w.at("table-1-A1"), w.at("table-1-B3"));
    w.rt.click("chart-apply");
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    assert_eq!(p.charts[0].table, 1);
    assert_eq!(p.charts[0].range.to_string(), "A1:B3");
    assert_eq!(p.tables[1].sheet.input(B2), TOTAL);
    w.rt.click("chart-delete");
    assert!(w.rt.state.project().charts.is_empty());
}

#[test]
fn chart_splices_track_the_same_cells_and_can_be_relinked() {
    let mut w = Window::open();
    w.drag(w.at("table-0-B2"), w.at("table-0-B4"));
    w.tool("add-chart");
    w.rt.frame(FRAME);
    w.rt.click("table-0-B2");
    w.rt.state.structure("row-above");
    assert_eq!(w.rt.state.project().charts[0].range.to_string(), "B3:B5");
    w.rt.state.structure("delete-cols");
    w.rt.frame(FRAME);
    assert!(w.rt.state.project().charts[0].unlinked);
    w.rt.click("chart-0");
    w.rt.frame(FRAME);
    w.rt.click("chart-edit");
    w.rt.frame(FRAME);
    w.drag(w.at("table-0-A1"), w.at("table-0-B4"));
    w.keys("\n");
    let chart = &w.rt.state.project().charts[0];
    assert!(!chart.unlinked);
    assert_eq!(chart.range.to_string(), "A1:B4");
}

#[test]
fn automatic_chart_uses_only_visible_body_rows_and_updates_formula_values() {
    let mut w = Window::open();
    w.rt.click("table-0-title");
    w.tool("add-chart");
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().charts[0].range.to_string(), "A1:D5");
    assert!(w.rt.find("chart-0-bar-B6").is_none());
    let (_, before) = w.at("chart-0-bar-D3");
    w.rt.click("table-0-C3");
    w.keys("4000\n");
    let (_, after) = w.at("chart-0-bar-D3");
    assert!(after > before);
    assert!(after > w.at("chart-0-bar-B3").1);

    w.menu("table-0-col-0", "filter:0:2");
    assert!(w.rt.find("chart-0-bar-D2").is_none());
    assert!(w.rt.find("chart-0-bar-D3").is_some());
    w.rt.click("table-0-clear-filter");
    w.rt.frame(FRAME);
    assert!(w.rt.find("chart-0-bar-D2").is_some());
}

#[test]
fn escape_cancels_chart_movement_and_delete_leaves_the_source_intact() {
    let mut w = Window::open();
    w.tool("add-chart");
    w.rt.frame(FRAME);
    let (x, y) = w.at("chart-0-bar-B2");
    w.rt.pointer_move(x, y);
    w.rt.pointer_down(x, y);
    w.rt.frame(FRAME);
    w.rt.pointer_move(x - 30.0, y - 45.0);
    w.rt.frame(FRAME);
    assert_ne!(w.at("chart-0-bar-B2"), (x, y));
    w.keys("\x1b");
    w.rt.pointer_up(x - 30.0, y - 45.0);
    w.rt.frame(FRAME);
    assert_eq!(w.at("chart-0-bar-B2"), (x, y));
    w.rt.key(Key::Right.into());
    w.rt.frame(FRAME);
    assert_eq!(w.at("chart-0-bar-B2"), (x + 1.0, y));
    w.rt.key(Key::Delete.into());
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    assert!(p.charts.is_empty());
    assert_eq!(p.tables[1].sheet.input(B2), TOTAL);
}

#[test]
fn escape_while_resizing_a_chart_puts_it_back_exactly_and_keeps_what_can_be_redone() {
    let mut w = Window::open();
    w.tool("add-chart");
    // At 75%, a point on screen isn't a whole one on the canvas.
    w.rt.click("zoom-out");
    w.rt.click("zoom-out");
    w.rt.frame(FRAME);
    let place = |w: &Window| {
        let chart = &w.rt.state.project().charts[0];
        (chart.position.get(), chart.size)
    };
    let moved = [31.0, 22.0].map(|by| {
        let (x, y) = w.at("chart-0-title");
        w.drag((x, y), (x + by, y + by));
        place(&w)
    });
    w.shortcut('z');
    assert_eq!(place(&w), moved[0]);
    // A click that moves a little is no change either.
    let (x, y) = w.at("chart-0-resize-nw");
    w.drag((x, y), (x + 2.0, y + 1.0));
    assert_eq!(place(&w), moved[0]);
    w.rt.frame(1.0);
    w.rt.pointer_move(x, y);
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x - 20.0, y - 10.0);
    w.rt.frame(FRAME);
    assert_ne!(place(&w), moved[0]);
    w.press(Key::Escape);
    w.rt.pointer_up(x - 20.0, y - 10.0);
    w.rt.frame(FRAME);
    assert_eq!(place(&w), moved[0]);
    w.rt.update(|s, tx| s.act("redo", tx));
    assert_eq!(place(&w), moved[1]);
}

#[test]
fn a_double_click_only_starts_typing_where_the_second_press_stays() {
    for (add, key) in [("add-chart", "chart-0-title"), ("add-text", "chart-0")] {
        let mut w = Window::open();
        w.tool(add);
        w.rt.frame(FRAME);
        w.press(Key::Escape);
        let place = |w: &Window| w.rt.state.project().charts[0].position.get();
        let typing = |w: &Window| w.rt.state.renaming.is_some() || w.rt.state.wording.is_some();
        let first = place(&w);
        let twice = |w: &mut Window, by: f32, escape: bool| {
            let (x, y) = w.at(key);
            w.rt.frame(1.0);
            w.rt.pointer_move(x, y);
            w.rt.pointer_down(x, y);
            w.rt.pointer_up(x, y);
            w.rt.pointer_down(x, y);
            w.rt.pointer_move(x + by, y + by);
            w.rt.frame(FRAME);
            assert_eq!(place(w), first.map(|v| v + by));
            if escape {
                w.press(Key::Escape);
            }
            w.rt.pointer_up(x + by, y + by);
            w.rt.frame(FRAME);
        };
        for by in [40.0, 0.0] {
            twice(&mut w, by, true);
            assert_eq!((place(&w), typing(&w)), (first, false), "{add}");
        }
        twice(&mut w, 40.0, false);
        assert_eq!(
            (place(&w), typing(&w)),
            (first.map(|v| v + 40.0), false),
            "{add}"
        );
        w.shortcut('z');
        assert_eq!(place(&w), first);
        twice(&mut w, 0.0, false);
        assert_eq!((place(&w), typing(&w)), (first, true), "{add}");
    }
}

#[test]
fn stacked_series_stand_on_each_other_and_hang_below_zero() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let sheet = &mut s.project_mut().tables[0].sheet;
        sheet.enter(Pos::new(2, 2), "-$1000");
        sheet.enter(Pos::new(2, 3), "");
        s.project_mut().recalculate();
    });
    w.rt.click("table-0-title");
    w.tool("add-chart");
    w.rt.frame(FRAME);
    let bars =
        |w: &Window, row: u32| ["B", "C", "D"].map(|col| w.at(&format!("chart-0-bar-{col}{row}")));
    let [b, c, d] = bars(&w, 2);
    assert!(b.0 < c.0 && c.0 < d.0);
    w.rt.click("chart-stacked");
    w.reveal_control("chart-values");
    w.rt.click("chart-values");
    w.rt.frame(FRAME);
    let [b, c, d] = bars(&w, 2);
    assert!((b.0 - c.0).abs() < 0.1 && (c.0 - d.0).abs() < 0.1);
    assert!(b.1 > c.1 && c.1 > d.1);
    let [b, c, d] = bars(&w, 3);
    assert!(c.1 > b.1 && b.1 > d.1);
    assert!(w.rt.find("chart-0-bar-C4").is_none() && w.rt.find("chart-0-value-B2").is_some());
    // An area goes on over a missing value, a line and a column don't.
    w.rt.click("chart-type-area");
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    let source = Rect::new(Pos::new(1, 1), Pos::new(2, 3));
    let spans = |kind, stacked| charts::spans(p, 0, source, kind, stacked).remove(1);
    use charts::ChartKind::{Area, Column};
    let of = |ends: [(f64, f64); 3]| ends.map(Some).to_vec();
    let area = of([(4800.0, 6700.0), (3200.0, 2200.0), (2400.0, 2400.0)]);
    assert_eq!(spans(Area, true), area);
    let columns = vec![Some((4800.0, 6700.0)), Some((0.0, -1000.0)), None];
    assert_eq!(spans(Column, true), columns);
    let alone = vec![Some((0.0, 1900.0)), Some((0.0, -1000.0)), None];
    assert_eq!(spans(Area, false), alone);
    w.rt.click("chart-legend");
    w.rt.frame(FRAME);
    assert!(w.rt.find("chart-0-legend-1").is_none());
}

#[test]
fn values_stay_on_the_card_and_never_cover_each_other() {
    let mut w = Window::open();
    let fill = |w: &mut Window, rows: &[[&str; 3]]| {
        w.rt.update(|s, _| {
            let sheet = &mut s.project_mut().tables[0].sheet;
            for (r, row) in (1..).zip(rows) {
                for (c, input) in (1..).zip(row) {
                    sheet.enter(Pos::new(c, r), input);
                }
            }
            s.project_mut().recalculate();
        });
        w.rt.frame(FRAME);
    };
    let blank = ["", "", ""];
    fill(
        &mut w,
        &[["$1234567", "", ""], ["$600000", "", ""], blank, blank],
    );
    w.rt.click("table-0-title");
    w.tool("add-chart");
    w.rt.frame(FRAME);
    w.rt.click("chart-values");
    w.rt.click("chart-type-bar");
    w.rt.frame(FRAME);
    // The longest bar has no room behind it, so its value goes inside.
    let (value, _) = w.at("chart-0-value-B2");
    let (right, _) = w.at("chart-0-resize-se");
    let (bar, _) = w.at("chart-0-bar-B2");
    assert!(value + 20.0 < right && value > bar);
    // In columns it stands on top, even of a very small one. A negative one has it below.
    fill(&mut w, &[["1", "", ""], ["1000", "", ""], ["-900", "", ""]]);
    w.rt.click("chart-type-column");
    w.rt.frame(FRAME);
    let above = ["B2", "B3", "B4"]
        .map(|at| w.at(&format!("chart-0-bar-{at}")).1 - w.at(&format!("chart-0-value-{at}")).1);
    assert!(
        above[0] > 5.0 && above[1] > 5.0 && above[2] < -5.0,
        "{above:?}"
    );

    // Two lines close to each other: one value above, the other below.
    fill(&mut w, &[["100", "101", ""], ["100", "101", ""], blank]);
    w.rt.click("chart-type-line");
    w.rt.frame(FRAME);
    let [b, c] = ["B2", "C2"].map(|at| w.at(&format!("chart-0-value-{at}")).1);
    assert!(b - c >= 13.0, "the lower value belongs below: {b} {c}");

    // Even three of the largest numbers stand on each other as equals.
    fill(&mut w, &[["1.7976931348623157e308"; 3], ["1e308"; 3]]);
    w.rt.click("chart-type-column");
    w.rt.click("chart-stacked");
    w.rt.frame(FRAME);
    let bars = ["B2", "C2", "D2"].map(|at| w.at(&format!("chart-0-bar-{at}")).1);
    assert!(((bars[0] - bars[1]) - (bars[1] - bars[2])).abs() < 0.1 && bars[0] > bars[1]);
}

#[test]
fn a_chart_can_have_a_title_of_its_own_and_goes_back_to_its_tables_name() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-title");
    w.tool("add-chart");
    w.rt.frame(FRAME);
    let title = |w: &Window| w.rt.state.project().chart_title(0).to_owned();
    assert_eq!(title(&w), "Revenue");
    let (x, y) = w.at("chart-0-title");
    for _ in 0..2 {
        w.rt.pointer_down(x, y);
        w.rt.pointer_up(x, y);
    }
    w.rt.frame(FRAME);
    w.keys("Sales by channel\n");
    assert_eq!(title(&w), "Sales by channel");
    w.shortcut('z');
    assert_eq!(title(&w), "Revenue");
    w.rt.click("chart-title-edit");
    w.keys("Channels\n");
    w.rt.click("chart-stacked");
    w.rt.click("chart-legend");
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let mut w = file.open();
    let chart = &w.rt.state.project().charts[0];
    assert_eq!(
        (chart.stacked, chart.legend, chart.values),
        (true, false, false)
    );
    assert_eq!(title(&w), "Channels");
    // Without a title it follows the table again.
    w.rt.click("chart-title-edit");
    w.shortcut('a');
    w.press(Key::Backspace);
    w.press(Key::Enter);
    assert_eq!(w.rt.state.project().charts[0].title, None);
    assert_eq!(title(&w), "Revenue");
}
