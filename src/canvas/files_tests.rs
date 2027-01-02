use super::*;

const POLISH_BUDGET: &str = "Category\tBudget\tActual\tDifference\nRent\t$1200\t$1250\t=B2-C2\nFood\t$450\t$480\t=B3-C3\nTransport\t$100\t$90\t=B4-C4\nTotal\t=SUM(B2:B4)\t=SUM(C2:C4)\t=B5-C5";

fn polish_budget() -> Window {
    let mut w = Window::open();
    w.run("new");
    w.run("rename-canvas");
    w.keys("Monthly Budget\n");
    w.rt.click("table-0-A1");
    w.rt.update(|_, tx| tx.copy(POLISH_BUDGET));
    w.shortcut('v');
    w.rt.click("table-0-C2");
    w.keys("$1300\n");
    w.rt.click("table-0-title");
    w.tool("add-chart");
    w
}

#[test]
fn polish_first_minutes_budget_shares_an_editable_copy_and_an_excel_workbook() {
    let folder = Folder::new();
    let mut w = polish_budget();
    let p = w.rt.state.project();
    assert_eq!(p.results.display(0, Pos::new(2, 4)), "$1,870.00");
    assert_eq!(p.results.display(0, Pos::new(3, 4)), "-$120.00");
    assert_eq!(p.charts[0].range.max.row, 3);
    w.rt.click("share");
    let menu =
        w.rt.popup_menu()
            .cloned()
            .or_else(|| w.rt.state.menu.as_ref().map(|m| m.menu().clone()))
            .unwrap();
    assert_eq!(
        menu.find("export-excel").unwrap().title(),
        "Excel Workbook…"
    );
    w.pick("export-canvas");
    let canvas = folder.0.join("Budget.tablescanvas");
    w.rt.resolve_file_dialog(Some(canvas.clone())).unwrap();
    w.rt.frame(FRAME);
    let copy = persistence::document::read(&std::fs::read(canvas).unwrap()).unwrap();
    assert_eq!(copy.name, "Monthly Budget");
    assert_eq!(copy.charts.len(), 1);
    assert_eq!(copy.chart_title(0), "Monthly Budget");
    assert_eq!(copy.tables[0].sheet.input(Pos::new(2, 1)), "$1300");
    w.rt.click("share");
    w.pick("export-excel");
    let excel = folder.0.join("Budget.xlsx");
    w.rt.resolve_file_dialog(Some(excel.clone())).unwrap();
    w.rt.frame(FRAME);
    assert!(said(&w).contains("Included 1 editable column chart."));
    let chart = excel_chart(&std::fs::read(&excel).unwrap(), 1, 4);
    assert_eq!(chart.first("title").unwrap().text(), "Monthly Budget");
    w.run("open");
    w.rt.resolve_file_dialog_files(Some(vec![excel])).unwrap();
    w.rt.frame(FRAME);
    w.wait_excel();
    assert_eq!(
        w.rt.state.project().results.value(0, Pos::new(2, 4)),
        Value::Num(1870.0)
    );
    assert_eq!(
        w.rt.state.project().results.value(0, Pos::new(3, 4)),
        Value::Num(-120.0)
    );
}

fn excel_chart(bytes: &[u8], sheet: usize, columns: u32) -> xml::Element {
    let parts = zipped::read(bytes).unwrap();
    let linked = |owner: &str, at: &xml::Element, kind: &str| {
        let links = xlsx_parts::relationships(&parts, owner).unwrap();
        let (ty, target) = &links[at.attr("r:id").unwrap()];
        assert!(ty.ends_with(&format!("/{kind}")));
        assert!(!target.is_empty());
        target.clone()
    };
    let worksheet = format!("xl/worksheets/sheet{sheet}.xml");
    let root = xlsx_parts::part(&parts, &worksheet, "worksheet").unwrap();
    let drawing = linked(&worksheet, root.first("drawing").unwrap(), "drawing");
    let shapes = xlsx_parts::part(&parts, &drawing, "wsDr").unwrap();
    assert_eq!(shapes.children.len(), 1);
    let anchor = shapes.first("oneCellAnchor").unwrap();
    let from = anchor.first("from").unwrap();
    assert!(from.first("col").unwrap().text().parse::<u32>().unwrap() > columns);
    let frame = anchor.first("graphicFrame").unwrap();
    let chart = ["graphic", "graphicData", "chart"]
        .into_iter()
        .fold(frame, |e, tag| e.first(tag).unwrap());
    let path = linked(&drawing, chart, "chart");
    let types = xlsx_parts::part(&parts, "[Content_Types].xml", "Types").unwrap();
    for (part, suffix) in [(&drawing, ".drawing+xml"), (&path, ".chart+xml")] {
        let name = format!("/{part}");
        assert!(types.all("Override").any(|e| {
            e.attr("PartName") == Some(&name)
                && e.attr("ContentType").is_some_and(|ty| ty.ends_with(suffix))
        }));
    }
    let space = xlsx_parts::part(&parts, &path, "chartSpace").unwrap();
    assert!(space.first("externalData").is_none());
    let chart = space.first("chart").unwrap();
    let title = chart.first("title").unwrap().text();
    let info = frame
        .first("nvGraphicFramePr")
        .unwrap()
        .first("cNvPr")
        .unwrap();
    assert_eq!(info.attr("name"), Some(title.as_str()));
    assert!(info.attr("descr").is_some_and(|alt| alt.contains(&title)));
    chart.clone()
}

#[test]
fn excel_budget_chart_links_headings_categories_and_draft_values_without_the_footer() {
    let (mut w, folder) = (Window::open(), Folder::new());
    w.choose("new-template");
    w.rt.click("template-0");
    w.rt.click("table-0-C3");
    w.keys("925");
    w.choose("export-excel");
    let path = folder.0.join("Budget.xlsx");
    w.rt.resolve_file_dialog(Some(path.clone())).unwrap();
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.input.text, "925");
    assert_eq!(w.reads(0, "C3"), "325");
    let bytes = std::fs::read(path).unwrap();
    let chart = excel_chart(&bytes, 1, 4);
    assert_eq!(chart.first("title").unwrap().text(), "Spending");
    let drawing = &excel_parts(&bytes)["xl/drawings/drawing1.xml"];
    assert!(drawing.contains("categories in A2:A5 and values in B2:C5"));
    let plot = chart.first("plotArea").unwrap();
    let bars = plot.first("barChart").unwrap();
    assert_eq!(bars.first("barDir").unwrap().attr("val"), Some("col"));
    assert_eq!(
        bars.first("grouping").unwrap().attr("val"),
        Some("clustered")
    );
    let series: Vec<_> = bars.all("ser").collect();
    assert_eq!(series.len(), 2);
    for (i, col, name, amounts) in [
        (0, "B", "Planned", ["1200", "350", "180", "150"]),
        (1, "C", "Actual", ["1200", "925", "160", "185"]),
    ] {
        let check = |tag: &str, kind: &str, reference: &str, values: &[&str]| {
            let part = series[i].first(tag).unwrap();
            let data = part.first(&format!("{kind}Ref")).unwrap();
            assert_eq!(
                data.first("f").unwrap().text(),
                format!("'Budget'!{reference}")
            );
            let cache = data.first(&format!("{kind}Cache")).unwrap();
            let count = cache.first("ptCount").unwrap().attr("val").unwrap();
            assert_eq!(count, values.len().to_string());
            assert_eq!(cache.all("pt").count(), values.len());
            for (j, pt) in cache.all("pt").enumerate() {
                assert_eq!(pt.attr("idx").unwrap(), j.to_string());
                assert_eq!(pt.first("v").unwrap().text(), values[j]);
            }
        };
        check("tx", "str", &format!("${col}$1"), &[name]);
        check(
            "cat",
            "str",
            "$A$2:$A$5",
            &["Rent", "Groceries", "Transport", "Fun"],
        );
        check("val", "num", &format!("${col}$2:${col}$5"), &amounts);
    }
    assert!(said(&w).contains("Included 1 editable column chart."));
    assert!(!said(&w).contains("aren’t included"));
    let (p, report) = xlsx_read::read(&bytes, "Budget").unwrap();
    assert_eq!(report.saved, 0);
    assert_eq!(p.results.value(0, Pos::new(2, 5)), Value::num(2470.0));
}

#[test]
fn excel_category_charts_keep_their_kind_and_live_template_ranges() {
    let folder = Folder::new();
    for (template, sheet, columns, kind, label, source, rows) in [
        ("template-3", 1, 3, "barChart", "bar", "Week", 7),
        ("template-6", 2, 2, "areaChart", "area", "Balance", 6),
        ("template-0", 1, 4, "lineChart", "line", "Budget", 4),
    ] {
        let mut w = Window::open();
        w.choose("new-template");
        w.rt.click(template);
        if label == "line" {
            w.rt.click("chart-0-title");
            if !w.rt.state.inspector {
                w.rt.click("inspector-toggle");
            }
            w.reveal_control("chart-type-line");
            w.rt.click("chart-type-line");
        }
        w.rt.click("share");
        w.pick("export-excel");
        let path = folder.0.join(format!("{label}.xlsx"));
        w.rt.resolve_file_dialog(Some(path.clone())).unwrap();
        w.rt.frame(FRAME);
        let bytes = std::fs::read(path).unwrap();
        assert!(
            said(&w).contains(&format!("Included 1 editable {label} chart.")),
            "{}",
            said(&w)
        );
        let chart = excel_chart(&bytes, sheet, columns);
        let plot = chart.first("plotArea").unwrap();
        let graph = plot.first(kind).unwrap();
        let series = graph.first("ser").unwrap();
        let last = rows + 1;
        assert!(
            series
                .text()
                .contains(&format!("'{source}'!$A$2:$A${last}"))
        );
        assert!(
            series
                .text()
                .contains(&format!("'{source}'!$B$2:$B${last}"))
        );
        let values = series.first("val").unwrap().first("numRef").unwrap();
        let points = values.first("numCache").unwrap();
        assert_eq!(points.all("pt").count(), rows);
        let (p, _) = xlsx_read::read(&bytes, source).unwrap();
        for (i, point) in points.all("pt").enumerate() {
            let n = point.first("v").unwrap().text().parse::<f64>().unwrap();
            assert_eq!(
                p.results.value(sheet - 1, Pos::new(1, i as u32 + 1)),
                Value::num(n)
            );
        }
        let alt = &excel_parts(&bytes)[&format!("xl/drawings/drawing{sheet}.xml")];
        assert!(alt.contains(&format!("{label} chart with categories")));
        if label == "bar" {
            assert_eq!(graph.first("barDir").unwrap().attr("val"), Some("bar"));
            let axis = plot.first("catAx").unwrap();
            assert_eq!(axis.first("axPos").unwrap().attr("val"), Some("l"));
            let scale = axis.first("scaling").unwrap();
            assert_eq!(
                scale.first("orientation").unwrap().attr("val"),
                Some("maxMin")
            );
        } else {
            assert!(series.first("invertIfNegative").is_none());
            assert_eq!(series.first("marker").is_some(), label == "line");
        }
    }
}

#[test]
fn excel_radial_charts_link_only_the_series_visible_after_stepping() {
    let folder = Folder::new();
    for (kind, tag) in [("pie", "pieChart"), ("donut", "doughnutChart")] {
        let mut w = Window::open();
        w.rt.click("table-0-title");
        w.choose(&format!("add-chart-{kind}"));
        w.choose("inspector");
        w.rt.update(|s, _| s.project_mut().charts[0].legend = false);
        w.rt.click("chart-0-next");
        w.rt.frame(FRAME);
        assert!(w.rt.find("chart-0-slice-C2").is_some());
        w.rt.click("share");
        w.pick("export-excel");
        let path = folder.0.join(format!("{kind}.xlsx"));
        w.rt.resolve_file_dialog(Some(path.clone())).unwrap();
        w.rt.frame(FRAME);
        assert!(said(&w).contains(&format!("1 editable {kind} chart")));
        let bytes = std::fs::read(path).unwrap();
        let chart = excel_chart(&bytes, 1, 4);
        assert!(chart.first("legend").is_some());
        let plot = chart.first("plotArea").unwrap();
        assert!(plot.first("catAx").is_none() && plot.first("valAx").is_none());
        let graph = plot.first(tag).unwrap();
        assert!(graph.first("grouping").is_none());
        assert_eq!(graph.first("holeSize").is_some(), kind == "donut");
        assert_eq!(graph.all("ser").count(), 1);
        let series = graph.first("ser").unwrap();
        assert_eq!(series.all("dPt").count(), 4);
        for (part, ty, address) in [
            ("tx", "strRef", "$C$1"),
            ("cat", "strRef", "$A$2:$A$5"),
            ("val", "numRef", "$C$2:$C$5"),
        ] {
            let linked = series.first(part).unwrap().first(ty).unwrap();
            assert_eq!(
                linked.first("f").unwrap().text(),
                format!("'Revenue'!{address}")
            );
        }
        let cache = series.first("val").unwrap().first("numRef").unwrap();
        let points = cache.first("numCache").unwrap().all("pt");
        assert!(
            points
                .map(xml::Element::text)
                .eq(["1900", "1650", "1100", "550"])
        );
        let drawing = &excel_parts(&bytes)["xl/drawings/drawing1.xml"];
        assert!(drawing.contains("categories in A2:A5 and values in C2:C5"));
    }
}

#[test]
fn excel_omits_radial_charts_when_slices_do_not_match_source_rows() {
    let mut w = Window::open();
    let mut rows = vec![["Label", "Amount"]];
    rows.extend([["Category", "5"]; 9]);
    let i = w.with_table("Slices", &rows);
    let p = w.rt.state.project_mut();
    let mut chart = charts::Chart::new(i, charts::default_range(&p.tables[i]), [0.0; 2]);
    chart.kind = charts::ChartKind::Donut;
    p.charts.push(chart);
    let included = |p: &Project| {
        let (bytes, _) = xlsx::workbook(p).unwrap();
        excel_parts(&bytes).contains_key(&format!("xl/charts/chart{}.xml", i + 1))
    };
    assert!(!included(p), "Other is not a single source cell");
    p.charts[0].range.max.row = 8;
    assert!(included(p));
    for bad in ["0", "-1", "", "1/1/2026", "=1/0"] {
        p.tables[i].sheet.enter(B3, bad);
        p.recalculate();
        assert!(!included(p), "{bad}");
    }
    p.tables[i].sheet.enter(B3, "5");
    p.tables[i].hidden_rows.insert(B3.row);
    p.recalculate();
    assert!(!included(p));
}

#[test]
fn excel_charts_use_their_own_sheet_names_and_count_only_omitted_objects() {
    let mut w = Window::open();
    let i = w.with_table(
        "Pat's A&B/Q1",
        &[["Item", "Price"], ["A & B", "10"], ["Other", "-4"]],
    );
    let p = w.rt.state.project_mut();
    let mut c = charts::Chart::new(i, charts::default_range(&p.tables[i]), [0.0; 2]);
    c.kind = charts::ChartKind::Pie;
    p.charts.push(c);
    let mut c = charts::Chart::new(i, charts::default_range(&p.tables[i]), [0.0; 2]);
    c.title = Some("A < B & C".into());
    p.charts.push(c.clone());
    p.charts.push(c);
    p.charts.push(charts::Chart::new(
        0,
        charts::default_range(&p.tables[0]),
        [0.0; 2],
    ));
    let (bytes, notice, report) = xlsx::export(p, false).unwrap();
    assert!(
        notice.contains("Included 2 editable column charts."),
        "{notice}"
    );
    assert!(notice.contains("Left out 2 other canvas objects."));
    assert_eq!(report.details(), "Canvas objects not included: 2.");
    let first = excel_chart(&bytes, 1, 4);
    assert!(first.text().contains("'Revenue'!$B$2:$B$5"));
    let other = excel_chart(&bytes, i + 1, 2);
    assert_eq!(other.first("title").unwrap().text(), "A < B & C");
    assert!(other.text().contains("'Pat''s A&B-Q1'!$B$2:$B$3"));
    assert!(other.text().contains("A & B"));
    let parts = excel_parts(&bytes);
    assert!(!parts["xl/worksheets/sheet2.xml"].contains("<drawing"));
    assert!(!parts.contains_key("xl/worksheets/_rels/sheet2.xml.rels"));
    p.charts[1].kind = charts::ChartKind::Line;
    let (bytes, notice, _) = xlsx::export(p, false).unwrap();
    assert!(notice.contains("Included 2 editable charts. Left out 2 other canvas objects."));
    let other = excel_chart(&bytes, i + 1, 2);
    assert!(
        other
            .first("plotArea")
            .unwrap()
            .first("lineChart")
            .is_some()
    );
    assert!(other.text().contains("'Pat''s A&B-Q1'!$B$2:$B$3"));
}

#[test]
fn excel_never_turns_a_partial_or_unlinked_chart_into_a_different_chart() {
    let mut w = Window::open();
    w.choose("new-template");
    w.rt.click("template-0");
    let p = w.rt.state.project_mut();
    let original = p.charts[0].clone();
    for case in ["hidden", "gap", "mixed", "unlinked", "stacked", "missing"] {
        p.charts[0] = original.clone();
        p.tables[0].hidden_rows.clear();
        p.tables[0].sheet.enter(B3, "350");
        match case {
            "hidden" => {
                p.tables[0].hidden_rows.insert(2);
            }
            "gap" => p.tables[0].sheet.enter(B3, ""),
            "mixed" => {
                p.charts[0].line_series.insert(1);
            }
            "unlinked" => p.charts[0].unlink(),
            "stacked" => p.charts[0].stacked = true,
            "missing" => p.tables[0].sheet.enter(B3, "=1/0"),
            _ => unreachable!(),
        }
        p.recalculate();
        let (bytes, notice, report) = xlsx::export(p, false).unwrap();
        assert!(
            notice.contains("Charts and text boxes aren’t included."),
            "{case}"
        );
        assert_eq!(
            report.details(),
            "Canvas objects not included: 1.",
            "{case}"
        );
        let parts = excel_parts(&bytes);
        assert!(
            !parts
                .keys()
                .any(|k| k.starts_with("xl/charts/") || k.starts_with("xl/drawings/"))
        );
        let sheet = &parts["xl/worksheets/sheet1.xml"];
        assert!(!sheet.contains("<drawing"));
        assert!(sheet.contains("Groceries"));
        assert_eq!(notice.contains("includes hidden data"), case == "hidden");
    }
}

#[test]
fn excel_share_warns_about_hidden_data_on_other_tables_without_removing_it() {
    let (mut w, folder) = (Window::open(), Folder::new());
    let i = w.with_table("Orders", &[["Item", "Cost"], ["Tea", "40"], ["Milk", "8"]]);
    let share = |w: &mut Window, expected: &str| {
        w.rt.key(rune::KeyEvent {
            key: Key::Command('e'),
            mods: Mods::CMD | Mods::SHIFT,
        });
        w.rt.frame(FRAME);
        let menu =
            w.rt.popup_menu()
                .or_else(|| w.rt.state.menu.as_ref().map(|m| m.menu()));
        assert_eq!(
            menu.unwrap().find("export-excel").unwrap().title(),
            expected
        );
    };
    let warn = "Excel Workbook (Includes Hidden Data)…";
    let plain = "Excel Workbook (Tables Only)…";
    w.rt.update(|s, _| {
        let values = ["Tea".into(), "Milk".into()].into();
        s.project_mut()
            .keep_rows(i, 0, Some(filters::Keep::Values(values)));
    });
    w.go(i, 0, 1);
    share(&mut w, plain);
    w.dismiss_popup();
    w.keys("Coffee");
    share(&mut w, warn);
    w.dismiss_popup();
    assert_eq!(w.reads(i, "A2"), "Tea");
    assert!(w.rt.state.project().tables[i].row_visible(1));
    assert_eq!(w.rt.state.input.text, "Coffee");
    w.press(Key::Escape);
    w.choose("filter-clear");
    w.go(0, 1, 1);
    share(&mut w, plain);
    w.rt.update(|s, _| {
        s.project_mut().tables[i].hidden_cols.insert(1);
    });
    w.pick("export-excel");
    assert!(w.rt.resolve_file_dialog(None).is_err());
    w.keys("57");
    share(&mut w, warn);
    w.dismiss_popup();
    assert_eq!(w.rt.state.input.text, "57");
    w.press(Key::Escape);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[i].hidden_cols.clear();
        p.tables[i].hidden_rows.insert(1);
    });
    share(&mut w, warn);
    w.dismiss_popup();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[i].hidden_rows.clear();
        p.keep_rows(i, 0, Some(filters::Keep::only("Milk".into())));
    });
    share(&mut w, warn);
    w.pick("export-excel");
    let path = folder.0.join("Orders.xlsx");
    w.rt.resolve_file_dialog(Some(path.clone())).unwrap();
    w.rt.frame(FRAME);
    assert!(said(&w).contains("includes hidden data"));
    let parts = excel_parts(&std::fs::read(path).unwrap());
    assert!(excel_cell(&parts["xl/worksheets/sheet3.xml"], 'A', 2).contains("Tea"));
    w.go(i, 0, 2);
    w.choose("filter-clear");
    w.choose("add-category");
    w.choose("collapse-groups");
    w.go(0, 1, 1);
    share(&mut w, warn);
    w.dismiss_popup();
    w.go(i, 0, 0);
    w.choose("expand-groups");
    share(&mut w, plain);
    w.dismiss_popup();
}

#[test]
fn polish_first_minutes_share_is_searchable_and_keeps_a_cancelled_cell_draft() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("5100");
    w.rt.click("share");
    assert!(w.rt.state.editing.is_some());
    assert_eq!(w.rt.state.input.text, "5100");
    w.dismiss_popup();
    w.keys("0\n");
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "51000");
    w.shortcut('k');
    w.keys("share a copy\n");
    assert!(w.rt.popup_menu().is_some() || w.rt.state.menu.is_some());
    w.dismiss_popup();
    w.rt.set_full_keyboard_access(false);
    w.rt.click("table-0-B2");
    w.keys("7200");
    w.rt.key(rune::KeyEvent {
        key: Key::Command('e'),
        mods: Mods::CMD | Mods::SHIFT,
    });
    w.rt.frame(FRAME);
    assert!(w.rt.popup_menu().is_some() || w.rt.state.menu.is_some());
    assert_eq!(w.rt.state.input.text, "7200");
    assert!(w.rt.state.editing.is_some());
    w.dismiss_popup();
    w.keys("1\n");
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "72001");
    w.rt.update(|_, tx| tx.focus("arrange", true));
    w.press(Key::Right);
    w.rt.update(|_, tx| assert_eq!(tx.focused(), Some("share")));
    assert_eq!(
        w.rt.elements()
            .iter()
            .find(|e| e.key.as_deref() == Some("share"))
            .unwrap()
            .accessible_name
            .as_deref(),
        Some("Share a Copy")
    );
    w.press(Key::Enter);
    assert!(w.rt.popup_menu().is_some() || w.rt.state.menu.is_some());
    w.dismiss_popup();
}

#[test]
fn polish_first_minutes_keyboard_share_cancellation_returns_to_a_cell_draft() {
    for mounted in [false, true] {
        let mut w = if mounted {
            Window::headings()
        } else {
            Window::open()
        };
        w.rt.set_full_keyboard_access(false);
        w.rt.click("table-0-B2");
        w.keys("130");
        w.rt.key(rune::KeyEvent {
            key: Key::Function(5),
            mods: Mods::CTRL,
        });
        w.rt.frame(FRAME);
        for _ in 0..20 {
            if w.rt
                .elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("share") && e.focused)
            {
                break;
            }
            w.press(Key::Right);
        }
        w.rt.update(|_, tx| assert_eq!(tx.focused(), Some("share")));
        w.press(Key::Enter);
        assert!(w.rt.state.editing.is_some());
        w.dismiss_popup();
        w.keys("0\n");
        assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "1300");
    }
}

#[test]
fn polish_first_minutes_share_explains_an_unfinished_chart_name() {
    let mut w = polish_budget();
    w.rt.click("chart-title-edit");
    w.keys("April Budget");
    w.rt.click("share");
    assert_eq!(
        w.rt.state.notice,
        Some("Finish renaming with Return or Escape before sharing a copy.")
    );
    assert!(w.rt.state.renaming.is_some());
    assert!(w.rt.popup_menu().is_none() && w.rt.state.menu.is_none());
    w.keys("\n");
    assert_eq!(w.rt.state.project().chart_title(0), "April Budget");
    w.rt.click("share");
    assert!(w.rt.popup_menu().is_some() || w.rt.state.menu.is_some());
    w.dismiss_popup();
}

#[test]
fn polish_first_minutes_share_checks_current_canvas_and_chart_preview() {
    let mut w = polish_budget();
    w.rt.click("share");
    w.rt.update(|s, _| s.current = 0);
    w.pick("export-excel");
    assert_eq!(
        w.rt.state.notice,
        Some("The canvas or table changed. Open Share again.")
    );
    assert!(w.rt.resolve_file_dialog(None).is_err());
    w.rt.update(|s, _| s.current = 1);
    w.rt.click("share");
    w.rt.update(|s, _| {
        s.chart_data = Some((0, s.project().charts[0].range));
    });
    w.pick("export-excel");
    assert!(
        w.rt.state
            .notice
            .unwrap()
            .contains("Finish editing chart data")
    );
    assert!(w.rt.resolve_file_dialog(None).is_err());

    let mut w = polish_budget();
    w.rt.click("chart-edit");
    let before = w.rt.state.chart_data;
    w.rt.click("share");
    assert!(
        w.rt.state
            .notice
            .unwrap()
            .contains("Finish editing chart data")
    );
    assert_eq!(w.rt.state.chart_data, before);
    assert!(w.rt.popup_menu().is_none() && w.rt.state.menu.is_none());
    w.press(Key::Escape);

    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.rt.click("share");
    w.rt.update(|s, _| s.project_mut().selected = vec![1]);
    w.pick("export");
    assert_eq!(
        w.rt.state.notice,
        Some("The canvas or table changed. Open Share again.")
    );
    assert!(w.rt.resolve_file_dialog(None).is_err());
}

#[test]
fn polish_first_minutes_unnamed_table_charts_use_the_canvas_name() {
    let mut w = polish_budget();
    let shown = |w: &Window| {
        w.rt.elements()
            .iter()
            .find(|e| e.key.as_deref() == Some("chart-0-title"))
            .unwrap()
            .text
            .clone()
            .unwrap()
    };
    assert_eq!(shown(&w), "Monthly Budget");
    assert_eq!(w.rt.state.project().chart_title(0), "Monthly Budget");
    assert_eq!(charts::title(&w.rt.state, 0), "Monthly Budget");
    w.rt.update(|s, _| s.project_mut().rename_table(0, "Expenses".into()));
    w.rt.frame(FRAME);
    assert_eq!(charts::title(&w.rt.state, 0), "Expenses");
    assert_eq!(shown(&w), "Expenses");
    w.rt.update(|s, _| s.project_mut().charts[0].title = Some("April".into()));
    w.rt.update(|s, _| s.project_mut().name = "Another Budget".into());
    w.rt.frame(FRAME);
    assert_eq!(charts::title(&w.rt.state, 0), "April");
    assert_eq!(shown(&w), "April");
}

#[test]
fn polish_first_minutes_empty_external_paste_preserves_budget_but_blank_copy_works() {
    for mode in 0..3 {
        let paste = |w: &mut Window| {
            match mode {
                0 => w.shortcut('v'),
                1 => w.menu("table-0-B2", "paste"),
                _ => w.rt.update(|s, tx| s.paste("", tx)),
            }
            w.rt.frame(FRAME);
        };
        let mut w = Window::open();
        w.rt.set_system_screen_reader(true);
        w.rt.click("table-0-B2");
        w.rt.update(|_, tx| tx.copy(""));
        w.rt.take_announcements();
        paste(&mut w);
        assert_eq!(w.rt.state.notice, Some("There’s no text to paste."));
        assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
        assert_eq!(
            w.rt.take_announcements()
                .iter()
                .filter(|a| a.0 == "There’s no text to paste.")
                .count(),
            1
        );
        w.rt.click("table-1-D6");
        w.press(Key::Backspace);
        w.shortcut('c');
        w.rt.click("table-0-B2");
        paste(&mut w);
        assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "");
        w.shortcut('z');
        assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
        w.rt.click("table-1-D6");
        w.shortcut('c');
        w.rt.click("table-0-B2");
        w.rt.update(|_, tx| tx.copy(""));
        paste(&mut w);
        assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
        assert_eq!(w.rt.state.notice, Some("There’s no text to paste."));
        w.rt.update(|_, tx| tx.copy("$4900"));
        w.shortcut('v');
        assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4900");
    }
}

#[test]
fn polish_mac_panels_settings_align_and_default_done_keeps_a_draft() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("130");
    w.shortcut(',');
    let (r, _) = w.rt.presented("settings-panel").unwrap();
    assert!((r[0] + r[2] / 2.0 - 665.0).abs() < 0.5 && (r[1] + r[3] / 2.0 - 370.0).abs() < 0.5);
    let all = w.rt.elements();
    let end = |name| {
        let e = all
            .iter()
            .rev()
            .find(|e| e.text.as_deref() == Some(name))
            .unwrap();
        e.rect[0] + e.rect[2]
    };
    assert!((end("Appearance") - end("Currency")).abs() < 0.5);
    w.rt.update(|_, tx| tx.focus("settings-cancel", true));
    w.press(Key::Enter);
    assert!(w.rt.state.settings.panel.is_none());
    w.keys("0\n");
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "1300");
}

#[test]
fn polish_mac_panels_inspector_popups_share_the_currency_field_background() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    let active = w.rt.state.project().active;
    w.press(Key::Function(6));
    let mut colors = vec![];
    for key in ["format-style", "data-format", "cell-borders"] {
        w.rt.update(|_, tx| tx.scroll_key_to(key, 0.0));
        w.rt.frame(FRAME);
        let (width, height, pixels) = w.rt.capture_subtree_pixels(key).unwrap().to_rgba().unwrap();
        let at = ((height / 2) * width + width - 3) as usize * 4;
        colors.push(pixels[at..at + 4].to_vec());
    }
    assert!(colors.iter().all(|c| c == &colors[0]));
    w.press(Key::Escape);
    assert_eq!(w.rt.state.project().active, active);
}

#[test]
fn formula_view_keeps_copy_agent_reads_and_csv_exports_unchanged() {
    let (mut w, folder) = (Window::open(), Folder::new());
    let clipboard = rune::clipboard::memory();
    w.rt.use_clipboard(&clipboard);
    w.go(0, 3, 1);
    w.shortcut('c');
    let copied = clipboard.text().unwrap();
    let before = w
        .agent(
            "read_table",
            serde_json::json!({
                "table": "Revenue", "range": "A1:D6"
            }),
        )
        .unwrap();
    let mut exports = vec![];
    for show in [false, true] {
        if show {
            w.rt.update(|s, tx| s.act("show-formulas", tx));
        }
        w.rt.update(|s, tx| s.act("export", tx));
        w.rt.frame(FRAME);
        let path = folder.file(if show { "formulas.csv" } else { "values.csv" }, "");
        w.rt.resolve_file_dialog(Some(path.clone())).unwrap();
        w.rt.frame(FRAME);
        exports.push(std::fs::read_to_string(path).unwrap());
    }
    assert!(w.rt.state.show_formulas);
    assert_eq!(exports[0], exports[1]);
    assert!(!exports[1].contains("=B2-C2"));
    w.shortcut('c');
    assert_eq!(clipboard.text().unwrap(), copied);
    let after = w
        .agent(
            "read_table",
            serde_json::json!({
                "table": "Revenue", "range": "A1:D6"
            }),
        )
        .unwrap();
    assert_eq!(before, after);
}
use crate::engine::Value;
use std::path::PathBuf;

const B3: Pos = Pos::new(1, 2);

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("tables-files-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, text).unwrap();
        path
    }

    fn excel(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, include_bytes!("../../tests/fixtures/open-1900.xlsx")).unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        _ = std::fs::remove_dir_all(&self.0);
    }
}

fn said(w: &Window) -> &str {
    w.rt.state.said.as_ref().map_or("", |said| &said.message)
}

impl Window {
    pub(super) fn wait_excel(&mut self) {
        use std::time::{Duration, Instant};
        let until = Instant::now() + Duration::from_secs(10);
        while self.rt.state.excel.reading() {
            assert!(Instant::now() < until, "Excel import never finished");
            std::thread::sleep(Duration::from_millis(1));
            self.rt.frame(FRAME);
        }
    }
}

#[cfg(unix)]
#[test]
fn settings_save_on_this_mac_and_apply_only_to_new_tables_and_amounts() {
    let folder = Folder::new();
    let path = folder.0.join("prefs.json");
    let mut w = Window {
        rt: build().headless_runtime((1330.0, 740.0), Env::new(false, 2.0)),
    };
    w.rt.frame(FRAME);
    w.rt.update(|s, _| s.settings = settings::State::load(rune::prefs::Prefs::at(&path), true));
    let before =
        w.rt.capture_subtree_pixels("toolbar")
            .unwrap()
            .to_rgba()
            .unwrap()
            .2;
    w.shortcut(',');
    for (key, value) in [("settings-cols", "3"), ("settings-rows", "8")] {
        w.rt.click(key);
        w.shortcut('a');
        w.keys(value);
    }
    for key in [
        "settings-header",
        "settings-complete",
        "settings-euro",
        "settings-dark",
        "settings-save",
    ] {
        w.rt.click(key);
    }
    assert!(w.rt.state.settings.panel.is_none() && !w.rt.state.autocompleting);
    assert!(
        w.rt.capture_subtree_pixels("toolbar")
            .unwrap()
            .to_rgba()
            .unwrap()
            .2
            != before
    );
    let stored = settings::State::load(rune::prefs::Prefs::at(&path), true);
    assert_eq!(
        (
            stored.values.cols,
            stored.values.rows,
            stored.values.header,
            stored.values.complete
        ),
        (3, 8, false, false)
    );
    w.rt.click("add-table");
    let t = &w.rt.state.project().tables[2];
    assert_eq!((t.cols, t.rows, t.sheet.header), (3, 8, false));
    assert_eq!(w.rt.state.project().tables[0].rows, 6);
    w.rt.click("table-2-A1");
    w.keys("12\n");
    w.rt.click("table-2-A1");
    w.choose("currency");
    assert_eq!(
        w.rt.state.project().results.display(2, Pos::new(0, 0)),
        "€12.00"
    );
    w.rt.update(|s, tx| {
        _ = agent::call(
            s,
            "create_table",
            serde_json::json!({"name":"Agent","rows":[]}),
            None,
            tx,
        )
        .unwrap();
    });
    w.rt.frame(FRAME);
    let t = &w.rt.state.project().tables[3];
    assert_eq!((t.cols, t.rows, t.sheet.header), (3, 8, false));
    w.choose("autocomplete");
    assert!(
        settings::State::load(rune::prefs::Prefs::at(path), false)
            .values
            .complete
    );
}

#[test]
fn settings_keep_explicit_dollars_separate_from_the_default_currency() {
    let mut w = Window::open();
    w.choose("settings");
    w.rt.click("settings-euro");
    w.rt.click("settings-save");
    w.rt.click("table-0-B2");
    w.keys("12\n");
    w.rt.click("table-0-B2");
    w.choose("usd");
    assert_eq!(w.rt.state.project().results.display(0, B2), "$12.00");
    assert_eq!(w.rt.state.checked("usd"), Some(true));
    w.choose("currency");
    assert_eq!(w.rt.state.project().results.display(0, B2), "€12.00");
    assert_eq!(w.rt.state.checked("usd"), Some(false));
    assert_eq!(w.rt.state.checked("currency"), Some(true));
}

#[test]
fn settings_native_appearance_does_not_pin_a_window_override() {
    let app = build();
    let handle = app.handle();
    let mut w = Window {
        rt: app.headless_runtime((1330.0, 740.0), Env::new(false, 2.0)),
    };
    w.rt.update(|s, _| s.menus.handle = Some(handle.clone()));
    w.rt.frame(FRAME);
    for (key, scheme) in [
        ("settings-dark", rune::ColorScheme::Dark),
        ("settings-system", rune::ColorScheme::System),
    ] {
        w.choose("settings");
        w.rt.click(key);
        w.rt.click("settings-save");
        assert_eq!(handle.shared.core.take_color_scheme(), Some(scheme));
        assert_eq!(w.rt.host.window_color_scheme, None);
    }
}

#[test]
fn settings_apply_to_replacements_after_deleting_all_tables_or_canvases() {
    for command in ["delete-tables", "delete-canvas"] {
        let mut w = Window::open();
        w.rt.update(|s, _| {
            let v = &mut s.settings.values;
            (v.cols, v.rows, v.header) = (3, 8, false);
        });
        if command == "delete-tables" {
            w.rt.click("table-0-title");
            w.shortcut('a');
            w.press(Key::Backspace);
        } else {
            w.choose(command);
        }
        let t = &w.rt.state.project().tables[0];
        assert_eq!((t.cols, t.rows, t.sheet.header), (3, 8, false), "{command}");
        assert_eq!(w.rt.state.project().tables.len(), 1);
    }
}

#[test]
fn settings_leave_cell_name_and_caption_drafts_and_focus_untouched() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("12");
    w.shortcut(',');
    assert!(w.rt.state.settings.panel.is_some());
    w.press(Key::Escape);
    w.keys("3\n");
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "123");
    for key in ["rename-canvas", "table-0-rename"] {
        let mut w = Window::open();
        w.rt.click(key);
        w.keys("Sales");
        w.choose("settings");
        w.press(Key::Escape);
        w.keys("2026\n");
        let p = w.rt.state.project();
        assert_eq!(
            [&p.name, &p.tables[0].name][usize::from(key != "rename-canvas")],
            "Sales2026"
        );
    }
    let mut w = Window::open();
    w.rt.click("table-0-title");
    w.choose("show-caption");
    w.choose("edit-caption");
    w.keys("Sales");
    w.choose("settings");
    w.press(Key::Escape);
    w.press(Key::Backspace);
    w.press(Key::Enter);
    assert_eq!(w.rt.state.project().tables[0].caption, "Sale");
    assert_eq!(w.rt.state.project().tables.len(), 2);
}

#[test]
fn settings_refuse_invalid_dimensions_without_saving_or_changing_defaults() {
    let (mut w, folder) = (Window::open(), Folder::new());
    let path = folder.0.join("prefs.json");
    w.rt.update(|s, _| s.settings = settings::State::load(rune::prefs::Prefs::at(&path), true));
    w.choose("settings");
    for (key, value) in [("settings-cols", "0"), ("settings-rows", "2001")] {
        w.rt.click(key);
        w.shortcut('a');
        w.keys(value);
    }
    w.rt.click("settings-save");
    assert!(w.rt.state.settings.panel.is_some());
    assert!(w.rt.state.notice.unwrap().contains("New tables"));
    assert!(!path.exists());
    w.rt.click("settings-cancel");
    w.rt.click("add-table");
    assert_eq!(
        (
            w.rt.state.project().tables[2].cols,
            w.rt.state.project().tables[2].rows
        ),
        (4, 6)
    );
}

#[test]
fn settings_fit_small_windows_and_work_without_full_keyboard_access() {
    for dark in [false, true] {
        for size in [(740.0, 440.0), (1000.0, 640.0), (1330.0, 740.0)] {
            let mut w = Window {
                rt: build().headless_runtime(size, Env::new(dark, 2.0)),
            };
            w.rt.frame(FRAME);
            w.rt.set_full_keyboard_access(false);
            w.shortcut(',');
            let (r, _) = w.rt.presented("settings-panel").unwrap();
            assert!(r[0] >= 0.0 && r[0] + r[2] <= size.0 && r[1] + r[3] <= size.1);
            w.press(Key::Tab);
            w.press(Key::Enter);
            w.press(Key::Escape);
            assert!(w.rt.state.settings.panel.is_none());
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn printing_exports_an_openable_light_pdf_and_cancel_preserves_the_canvas() {
    let (mut w, folder) = (Window::open(), Folder::new());
    w.rt.click("table-0-B2");
    w.keys("12");
    w.choose("export-pdf");
    w.rt.click("pdf-go");
    let path = folder.0.join("Sales.pdf");
    w.rt.resolve_file_dialog(Some(path.clone())).unwrap();
    w.rt.frame(FRAME);
    let bytes = std::fs::read(path).unwrap();
    let pdf = rune::PdfPreview::open(bytes.into()).unwrap();
    assert_eq!(pdf.page_count(), 1);
    let image = pdf.rasterize(0, 792).unwrap();
    assert!(image.rgba.chunks_exact(4).any(|p| p[..3] != [255; 3]));
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "12");
    w.choose("export-pdf");
    w.rt.click("pdf-go");
    w.rt.resolve_file_dialog(None).unwrap();
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().tables.len(), 2);
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "12");
}

#[cfg(target_os = "macos")]
#[test]
fn printing_pages_keep_rows_whole_repeat_headings_and_leave_hidden_cells_out() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[0];
        t.rows = 90;
        for row in 0..90 {
            t.sheet.enter(Pos::new(0, row), &format!("Row {row}"));
        }
        t.sheet.enter(Pos::new(1, 1), "Never Print This");
        t.hidden_rows.insert(3);
        t.hidden_cols.insert(1);
        let t = &mut p.tables[1];
        t.rows = 60;
        t.heights.extend((0..60).map(|row| (row, 51.0)));
        for row in 0..60 {
            t.sheet.enter(Pos::new(0, row), &format!("Other {row}"));
        }
        p.recalculate();
    });
    let options = rune::PrintOptions::new();
    let plan = printing::pages(w.rt.state.project(), &options, true).unwrap();
    let pages = plan["pages"].as_array().unwrap();
    assert!(pages.len() > 1);
    let words = |part: &str| {
        pages
            .iter()
            .flat_map(move |p| p[part].as_array().unwrap())
            .map(|op| op["text"].as_str().unwrap())
            .collect::<Vec<_>>()
    };
    assert!(!words("body").contains(&"Row 3"));
    assert!(!words("body").contains(&"Never Print This"));
    assert_eq!(
        words("body")
            .iter()
            .filter(|&&word| word == "Row 89")
            .count(),
        1
    );
    assert_eq!(
        words("header")
            .iter()
            .filter(|&&word| word == "Row 0")
            .count(),
        pages.len() - 1
    );
    for page in pages {
        let clip = page["clip"].as_array().unwrap();
        let (top, bottom) = (
            clip[1].as_f64().unwrap(),
            clip[1].as_f64().unwrap() + clip[3].as_f64().unwrap(),
        );
        for op in page["body"].as_array().unwrap() {
            let r = op["r"].as_array().unwrap();
            assert!(r[1].as_f64().unwrap() >= top - 0.01);
            assert!(r[1].as_f64().unwrap() + r[3].as_f64().unwrap() <= bottom + 0.01);
        }
    }
    let p = w.rt.state.project_mut();
    p.tables[0].cols = 100;
    p.tables[0].rows = 2000;
    assert!(
        printing::pages(p, &options, false)
            .unwrap_err()
            .contains("too many pages")
    );
}

#[cfg(target_os = "macos")]
#[test]
fn printing_never_opens_a_native_dialog_offscreen_or_silently_omits_charts() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("12");
    w.shortcut('p');
    w.rt.click("pdf-go");
    assert!(w.rt.state.notice.unwrap().contains("Export"));
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "12");
    w.rt.click("table-0-B2");
    w.tool("add-chart");
    let plan = printing::pages(w.rt.state.project(), &rune::PrintOptions::new(), true).unwrap();
    assert!(plan["pages"].as_array().unwrap().iter().any(|p| {
        p["body"]
            .as_array()
            .unwrap()
            .iter()
            .any(|op| op["rgba"].is_string())
    }));
    assert_eq!(w.rt.state.project().charts.len(), 1);
}

#[cfg(target_os = "macos")]
#[test]
fn printing_captures_every_chart_kind_offscreen_with_the_current_values() {
    for id in [
        "add-chart",
        "add-chart-bar",
        "add-chart-line",
        "add-chart-area",
        "add-chart-scatter",
        "add-chart-pie",
        "add-chart-donut",
    ] {
        let mut w = Window::open();
        w.rt.click("table-0-B2");
        w.tool(id);
        let p = w.rt.state.project();
        let image = printing::chart_pixels(p, &p.charts[0]).unwrap();
        let (width, height, rgba) = image.to_rgba().unwrap();
        assert!(width > 400 && height > 200);
        assert!(rgba.chunks_exact(4).any(|p| p[0].abs_diff(p[1]) > 20));
        let plan = printing::pages(p, &rune::PrintOptions::new(), true).unwrap();
        let bytes = tables_macos_auth::pdf::render(&plan.to_string()).unwrap();
        let preview = rune::PdfPreview::open(bytes.into()).unwrap();
        assert!(preview.page_count() > 0);
        assert!(
            preview
                .rasterize(0, 792)
                .unwrap()
                .rgba
                .chunks_exact(4)
                .any(|p| p[0].abs_diff(p[1]) > 20)
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn printing_options_work_by_keyboard_and_export_the_chosen_paper_and_scale() {
    let (mut w, folder) = (Window::open(), Folder::new());
    w.rt.set_full_keyboard_access(false);
    w.choose("export-pdf");
    assert!(w.rt.state.printing.is_some() && !w.rt.state.available("add-table"));
    for choose in [true, false, true, false, true, false, true] {
        w.press(Key::Tab);
        if choose {
            w.press(Key::Enter);
        }
    }
    let path = folder.0.join("Landscape.pdf");
    w.rt.resolve_file_dialog(Some(path.clone())).unwrap();
    w.rt.frame(FRAME);
    let pdf = rune::PdfPreview::open(std::fs::read(path).unwrap().into()).unwrap();
    assert!(pdf.page_count() > 1);
    let image = pdf.rasterize(0, 1000).unwrap();
    let ratio = image.width as f32 / image.height as f32;
    assert!((1.40..1.43).contains(&ratio));
}

#[cfg(target_os = "macos")]
#[test]
fn printing_options_cancel_and_refuse_a_canvas_changed_while_open() {
    let mut w = Window::open();
    let canvas = w.rt.state.project().id;
    w.choose("export-pdf");
    w.press(Key::Escape);
    assert!(w.rt.state.printing.is_none());
    assert_eq!(w.rt.state.project().id, canvas);
    w.choose("export-pdf");
    w.rt.update(|s, _| {
        s.projects.push(Project::new(
            "Elsewhere".into(),
            vec![Table::new("Other", Sheet::default())],
        ));
        s.current = s.projects.len() - 1;
    });
    w.rt.click("pdf-go");
    assert!(w.rt.state.notice.unwrap().contains("canvas changed"));
    assert!(w.rt.resolve_file_dialog(None).is_err());
}

#[cfg(target_os = "macos")]
#[test]
fn printing_requires_finishing_a_visible_chart_data_preview() {
    let mut w = Window::open();
    w.drag(w.at("table-0-B2"), w.at("table-0-B4"));
    w.tool("add-chart");
    w.rt.click("chart-edit");
    w.drag(w.at("table-1-A1"), w.at("table-1-B3"));
    assert!(w.rt.state.chart_data.is_some());
    w.choose("export-pdf");
    assert!(w.rt.state.printing.is_none());
    assert!(w.rt.state.notice.unwrap().contains("Done"));
    assert_eq!(w.rt.state.project().charts[0].table, 0);
    w.rt.click("chart-cancel");
    w.choose("export-pdf");
    assert!(w.rt.state.printing.is_some());
}

#[cfg(target_os = "macos")]
#[test]
fn printing_actual_size_keeps_text_overflow_on_the_next_horizontal_page() {
    let mut w = Window::open();
    let delivery = "Deliver to the loading dock, not the front office";
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables.truncate(1);
        p.order = vec![0];
        p.active = (0, Pos::new(0, 0));
        p.selected.clear();
        let t = &mut p.tables[0];
        t.cols = 7;
        t.rows = 2;
        t.sheet = Sheet::default();
        t.sheet.header = true;
        t.sheet.enter(Pos::new(0, 0), "Delivery");
        t.sheet.enter(Pos::new(3, 1), delivery);
        p.recalculate();
    });
    let plan = printing::pages(w.rt.state.project(), &rune::PrintOptions::new(), false).unwrap();
    assert_eq!(plan["pages"].as_array().unwrap().len(), 2);
    let op = plan["pages"][1]["body"]
        .as_array()
        .unwrap()
        .iter()
        .find(|op| op["text"] == delivery)
        .expect("The continued delivery text is missing");
    let y = op["r"][1].as_f64().unwrap() as usize + 5;
    let bytes = tables_macos_auth::pdf::render(&plan.to_string()).unwrap();
    let image = rune::PdfPreview::open(bytes.into())
        .unwrap()
        .rasterize(1, 792)
        .unwrap();
    assert!((y..y + 20).any(|y| (52..140).any(|x| {
        let at = (y * image.width as usize + x) * 4;
        image.rgba[at..at + 3].iter().all(|c| *c < 100)
    })));
}

#[cfg(target_os = "macos")]
#[test]
fn printing_options_fit_three_widths_in_light_and_dark() {
    for dark in [false, true] {
        for size in [(740.0, 440.0), (1000.0, 640.0), (1330.0, 740.0)] {
            let mut w = Window {
                rt: build().headless_runtime(size, Env::new(dark, 2.0)),
            };
            w.rt.frame(FRAME);
            w.choose("export-pdf");
            let (r, _) = w.rt.presented("print-options").unwrap();
            assert!(r[0] >= 0.0 && r[0] + r[2] <= size.0 && r[1] + r[3] <= size.1);
            w.press(Key::Escape);
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn printing_keeps_crossed_out_entries_visible_in_the_pdf() {
    let mut w = Window::open();
    let picture = |w: &Window| {
        let plan = printing::pages(w.rt.state.project(), &rune::PrintOptions::new(), true).unwrap();
        let bytes = tables_macos_auth::pdf::render(&plan.to_string()).unwrap();
        rune::PdfPreview::open(bytes.into())
            .unwrap()
            .rasterize(0, 792)
            .unwrap()
            .rgba
    };
    let before = picture(&w);
    w.rt.click("table-0-A2");
    w.choose("strike");
    assert!(
        w.rt.state.project().tables[0]
            .sheet
            .style(Pos::new(0, 1))
            .strike
    );
    assert!(picture(&w) != before, "The PDF lost the strikethrough");
}

#[cfg(target_os = "macos")]
#[test]
fn printing_keeps_moved_lists_the_same_size_and_does_not_add_empty_pages() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables.truncate(1);
        p.order = vec![0];
        p.active = (0, Pos::new(0, 0));
        p.selected.clear();
        p.tables[0].rows = 18;
        p.tables[0].position.set([0.0, 0.0]);
        p.recalculate();
    });
    let options = rune::PrintOptions::new();
    let before = printing::pages(w.rt.state.project(), &options, true).unwrap();
    w.rt.update(|s, _| _ = s.project().tables[0].position.set([100.0, 100.0]));
    let after = printing::pages(w.rt.state.project(), &options, true).unwrap();
    assert_eq!(before["pages"].as_array().unwrap().len(), 1);
    assert!(after == before, "Moving the list changed its print layout");
}

#[cfg(target_os = "macos")]
#[test]
fn printing_evenly_distributed_rows_remain_on_the_first_page() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        s.project_mut().tables[0].heights.insert(1, 38.0);
    });
    w.drag(w.at("table-0-row-0"), w.at("table-0-row-5"));
    w.choose("even-rows");
    let plan = printing::pages(w.rt.state.project(), &rune::PrintOptions::new(), true).unwrap();
    let pages = plan["pages"].as_array().unwrap();
    assert_eq!(pages.len(), 1);
    assert!(
        pages[0]["body"]
            .as_array()
            .unwrap()
            .iter()
            .any(|op| op["text"] == "Online")
    );
}

#[cfg(target_os = "macos")]
#[test]
fn printing_monthly_reports_do_not_start_with_a_title_only_page() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        for t in &mut p.tables {
            t.rows = 33;
            for row in 6..33 {
                t.sheet.enter(Pos::new(0, row), &format!("Month {row}"));
            }
        }
        p.tables[0].heights.insert(32, 51.0);
        p.active = (0, Pos::new(0, 0));
        p.selected.clear();
        p.recalculate();
    });
    w.shortcut('a');
    w.choose("even-rows");
    let plan = printing::pages(w.rt.state.project(), &rune::PrintOptions::new(), true).unwrap();
    let pages = plan["pages"].as_array().unwrap();
    assert_eq!(pages.len(), 1);
    assert!(
        pages[0]["body"]
            .as_array()
            .unwrap()
            .iter()
            .any(|op| op["text"] == "Online")
    );
}

#[cfg(target_os = "macos")]
#[test]
fn printing_fits_numeric_pop_up_choices_like_other_amounts() {
    let mut w = Window::open();
    w.rt.click("table-0-A2");
    w.keys("$125000\n");
    w.rt.click("table-0-A2");
    w.choose("choices");
    w.rt.update(|s, _| s.project_mut().tables[0].sheet.set_width(0, 64.0));
    let plan = printing::pages(w.rt.state.project(), &rune::PrintOptions::new(), true).unwrap();
    assert!(
        plan["pages"][0]["body"]
            .as_array()
            .unwrap()
            .iter()
            .any(|op| op["text"] == "###")
    );
}

#[cfg(target_os = "macos")]
#[test]
fn printing_preserves_overflowing_delivery_words_and_never_loses_numeric_digits() {
    let mut w = Window::open();
    let delivery = "Deliver to the loading dock, not the front office";
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables.truncate(1);
        p.order = vec![0];
        p.active = (0, Pos::new(0, 0));
        p.selected.clear();
        let mut sheet = Sheet::default();
        sheet.header = true;
        sheet.enter(Pos::new(0, 0), "Delivery");
        sheet.enter(Pos::new(0, 1), delivery);
        p.tables[0].sheet = sheet;
        p.tables[0].rows = 2;
        p.recalculate();
    });
    let options = rune::PrintOptions::new();
    let plan = printing::pages(w.rt.state.project(), &options, true).unwrap();
    let op = plan["pages"][0]["body"]
        .as_array()
        .unwrap()
        .iter()
        .find(|op| op["text"] == delivery)
        .unwrap();
    let r = op["r"].as_array().unwrap();
    let area = op["text_r"].as_array().unwrap_or(r);
    assert!(area[2].as_f64().unwrap() > 200.0);
    let bytes = tables_macos_auth::pdf::render(&plan.to_string()).unwrap();
    let pdf = rune::PdfPreview::open(bytes.into()).unwrap();
    let image = pdf.rasterize(0, 792).unwrap();
    let (x, y) = (
        r[0].as_f64().unwrap() as usize + 108,
        r[1].as_f64().unwrap() as usize + 5,
    );
    assert!((y..y + 20).any(|y| (x..x + 80).any(|x| {
        let at = (y * image.width as usize + x) * 4;
        image.rgba[at..at + 3].iter().all(|c| *c < 100)
    })));
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].sheet.enter(Pos::new(0, 1), "$123456789.50");
        p.recalculate();
    });
    let plan = printing::pages(w.rt.state.project(), &options, true).unwrap();
    assert!(
        plan["pages"][0]["body"]
            .as_array()
            .unwrap()
            .iter()
            .any(|op| op["text"] == "###")
    );
}

#[test]
fn canvas_file_export_open_preserves_objects_and_creates_independent_ids() {
    let (file, folder) = (persistence_tests::Workspace::new(), Folder::new());
    let mut w = file.open();
    w.rt.update(|s, _| {
        google_tests::linked(s.project_mut());
    });
    w.drag(w.at("table-0-B2"), w.at("table-0-D5"));
    w.run("add-chart");
    w.run("add-text");
    w.keys("A note about the data\x1b");
    w.rt.click("table-0-B2");
    w.run("add-pivot");
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.zoom = 1.5;
        p.pan_to([20.0, 30.0]);
        let t = &mut p.tables[0];
        t.position.set([40.0, 60.0]);
        t.caption = "Quarterly sales".into();
        t.show_caption = true;
        t.sheet.set_note(B2, Some("Ask Ada"));
        t.sheet.set_width(1, 180.0);
        t.heights.insert(1, 45.0);
        t.hidden_rows.insert(3);
        t.freeze_col = true;
        t.sheet.restyle(Rect::cell(B2), |st| {
            st.bold = true;
            st.fill = Some(Tint::Green);
            st.format = Format::Menu(crate::engine::pattern::Pattern::new("3200\n5000"));
        });
        t.rules.push(
            serde_json::from_str(
                r#"{"area":[1,1,1,4],"test":"More","values":["100"],"fill":"Red"}"#,
            )
            .unwrap(),
        );
        p.recalculate();
    });
    let original = w.rt.state.project().id;
    let view = (
        w.rt.state.project().zoom,
        w.rt.state.project().pan.get(),
        w.rt.state.project().tables[0].position.get(),
    );
    let ids: Vec<_> =
        w.rt.state
            .project()
            .tables
            .iter()
            .map(|t| t.id)
            .chain(w.rt.state.project().charts.iter().map(|c| c.id))
            .collect();
    let path = folder.file("Portfolio.tablescanvas", "Old file");
    w.rt.set_system_screen_reader(true);
    w.shortcut('k');
    w.keys("export as canvas\n");
    w.rt.resolve_file_dialog(Some(path.clone())).unwrap();
    w.rt.frame(FRAME);
    assert_eq!(said(&w), "Exported Portfolio.tablescanvas.");
    let bytes = std::fs::read(&path).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert!(json["canvas"]["google"].is_null());
    let raw = String::from_utf8(bytes.clone()).unwrap();
    assert!(
        !raw.contains(&original.to_string()) && ids.iter().all(|id| !raw.contains(&id.to_string()))
    );
    w.run("open");
    w.rt.resolve_file_dialog_files(Some(vec![path.clone()]))
        .unwrap();
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    let imported = p.id;
    assert_ne!(imported, original);
    assert_eq!((p.tables.len(), p.charts.len()), (3, 2));
    assert!(p.google.is_none() && p.tables.iter().all(|t| t.sheet_id.is_none()));
    assert_eq!((p.zoom, p.pan.get(), p.tables[0].position.get()), view);
    let t = &p.tables[0];
    assert_eq!(t.caption, "Quarterly sales");
    assert_eq!(t.sheet.cell(B2).unwrap().note.as_deref(), Some("Ask Ada"));
    assert_eq!(t.sheet.width(1), 180.0);
    assert!(t.hidden_rows.contains(&3) && t.freeze_col && t.sheet.style(B2).bold);
    assert_eq!(t.rules.len(), 1);
    assert_eq!(p.tables[2].pivot.as_ref().unwrap().source, t.id);
    assert!(w.rt.state.projects[0].google.is_some());
    w.shortcut('z');
    assert_eq!(w.rt.state.project().id, original);
    w.rt.update(|s, tx| s.undo(true, tx));
    assert_eq!(w.rt.state.project().id, imported);
    w.rt.frame(1.0);
    w.wait_save();
    w.rt.frame(1.0);
    w.wait_save();
    assert!(w.rt.state.settled(), "unfinished imported state");
    assert!(
        !w.rt.state.save_status().2,
        "{:?}",
        w.rt.state.save_status()
    );
    drop(w);
    let w = file.open();
    assert_eq!(w.rt.state.project().id, imported);
    assert_eq!(
        w.rt.state.project().tables[0]
            .sheet
            .cell(B2)
            .unwrap()
            .note
            .as_deref(),
        Some("Ask Ada")
    );
    assert_eq!(std::fs::read(path).unwrap(), bytes);
}

#[test]
fn canvas_file_drop_and_system_open_preserve_layout_and_values() {
    let (mut w, folder) = (Window::open(), Folder::new());
    w.rt.click("table-0-B2");
    let expected = w.rt.state.project().results.value(0, B2);
    let bytes = persistence::document::write(w.rt.state.project()).unwrap();
    let path = folder.0.join("Snapshot.TABLESCANVAS");
    std::fs::write(&path, bytes).unwrap();
    let (x, y) = w.at("canvas");
    w.rt.drop_files(vec![path.clone()], Some((x, y)));
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.projects.len(), 2);
    let hook = build().on_open_files.unwrap();
    w.rt.update(|s, tx| hook(s, &[path], tx));
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.projects.len(), 3);
    assert_eq!(w.rt.state.project().results.value(0, B2), expected);
    w.rt.update(|s, _| {
        s.project_mut().tables[0].sheet.enter(B2, "4000");
        s.project_mut().recalculate();
    });
    assert_eq!(w.rt.state.projects[0].results.value(0, B2), expected);
}

#[test]
fn canvas_file_system_launch_before_first_frame_preserves_layout_and_undo() {
    let folder = Folder::new();
    let mut t = Table::new("Table", Sheet::default());
    t.position.set([40.0, 60.0]);
    t.sheet.enter(B2, "5");
    let bytes = persistence::document::write(&Project::new("Source".into(), vec![t])).unwrap();
    let path = folder.0.join("Source.tablescanvas");
    std::fs::write(&path, bytes).unwrap();
    let mut rt = build().headless_runtime((1330.0, 740.0), Env::new(false, 2.0));
    let hook = build().on_open_files.unwrap();
    rt.update(|s, tx| hook(s, &[path], tx));
    rt.frame(FRAME);
    assert_eq!(rt.state.project().tables[0].position.get(), [40.0, 60.0]);
    let mut w = Window { rt };
    w.shortcut('z');
    assert_eq!(w.rt.state.projects.len(), 1);
}

#[test]
fn excel_export_keeps_the_focused_draft_through_cancel_failure_and_success() {
    for place in [Place::Cell, Place::Bar] {
        let (mut w, folder) = (Window::open(), Folder::new());
        let i = w.with_table(
            "Costs",
            &[["Item", "Cost", "Double"], ["Tea", "40", "=B2*2"]],
        );
        w.go(i, 1, 1);
        w.keys("50");
        if place == Place::Bar {
            w.rt.click("formula");
        }
        let history = |s: &Canvas| (s.history.can_undo(), s.history.can_redo());
        let before = history(&w.rt.state);
        let path = folder.file("Costs.xlsx", "Original");
        for target in [
            None,
            Some(folder.0.join("missing/Costs.xlsx")),
            Some(path.clone()),
        ] {
            if place == Place::Bar {
                w.rt.click("share");
                w.pick("export-excel");
            } else {
                w.choose("export-excel");
            }
            let saving = target.as_ref() == Some(&path);
            w.rt.resolve_file_dialog(target).unwrap();
            w.rt.frame(FRAME);
            assert_eq!(w.rt.state.editing, Some(place));
            w.rt.update(|_, tx| assert_eq!(tx.focused(), Some(place.key())));
            assert_eq!(w.rt.state.input.text, "50");
            assert_eq!(w.reads(i, "B2 C2"), "40|=B2*2");
            assert_eq!(history(&w.rt.state), before);
            if !saving {
                assert_eq!(std::fs::read_to_string(&path).unwrap(), "Original");
            }
        }
        let bytes = std::fs::read(path).unwrap();
        let (p, _) = xlsx_read::read(&bytes, "Copy").unwrap();
        assert_eq!(p.results.value(i, B2), Value::num(50.0));
        assert_eq!(p.results.value(i, Pos::new(2, 1)), Value::num(100.0));
        w.keys("0\n");
        assert_eq!(w.reads(i, "B2"), "500");
        w.shortcut('z');
        assert_eq!(w.reads(i, "B2"), "40");
    }
}

#[test]
fn excel_export_applies_the_draft_before_a_date_filter_moves_the_selection() {
    let _today = rules::dates::Clock::at(crate::engine::date::serial(2024, 2, 29));
    let (mut w, folder) = (Window::open(), Folder::new());
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].sheet.enter(Pos::new(0, 1), "2024-02-29");
        p.tables[0].sheet.enter(Pos::new(0, 2), "2024-03-01");
        p.recalculate();
        p.keep_rows(0, 0, Some(filters::Keep::Rule(rules::Test::Today, vec![])));
    });
    w.rt.click("table-0-B2");
    w.keys("50");
    let _tomorrow = rules::dates::Clock::at(crate::engine::date::serial(2024, 3, 1));
    w.rt.frame(65.0);
    let path = folder.0.join("Today.xlsx");
    w.choose("export-excel");
    w.rt.resolve_file_dialog(Some(path.clone())).unwrap();
    w.rt.frame(FRAME);
    let parts = excel_parts(&std::fs::read(path).unwrap());
    let sheet = &parts["xl/worksheets/sheet1.xml"];
    assert!(excel_cell(sheet, 'B', 1).contains("Sales"));
    assert!(excel_cell(sheet, 'B', 2).contains("<v>50</v>"));
    assert_eq!(w.reads(0, "B1 B2"), "Sales|$4800");
    assert_eq!(w.rt.state.project().active, (0, B2));
    assert_eq!(w.rt.state.input.text, "50");
}

#[test]
fn excel_export_from_quick_actions_still_finishes_typing() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("50");
    w.shortcut('k');
    w.keys("export to excel\n");
    w.rt.resolve_file_dialog(None).unwrap();
    w.rt.frame(FRAME);
    assert!(w.rt.state.editing.is_none());
    assert_eq!(w.reads(0, "B2"), "50");
}

#[test]
fn canvas_file_export_snapshot_keeps_live_drafts_on_cancel_failure_and_success() {
    let (mut w, folder) = (Window::open(), Folder::new());
    w.rt.click("table-0-B2");
    w.keys("5000");
    let before = w.rt.state.project().tables[0].sheet.input(B2).to_owned();
    let undo = w.rt.state.history.can_undo();
    w.run("export-canvas");
    w.rt.resolve_file_dialog(None).unwrap();
    w.rt.frame(FRAME);
    assert!(w.rt.state.editing.is_some());
    assert_eq!(w.rt.state.input.text, "5000");
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), before);
    assert_eq!(w.rt.state.history.can_undo(), undo);
    w.run("export-canvas");
    w.rt.resolve_file_dialog(Some(folder.0.join("missing/Source.tablescanvas")))
        .unwrap();
    w.rt.frame(FRAME);
    assert!(w.rt.state.editing.is_some());
    assert_eq!(w.rt.state.input.text, "5000");
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), before);
    let path = folder.0.join("Source.tablescanvas");
    w.run("export-canvas");
    w.rt.resolve_file_dialog(Some(path.clone())).unwrap();
    w.rt.frame(FRAME);
    assert!(w.rt.state.editing.is_some());
    assert_eq!(w.rt.state.input.text, "5000");
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), before);
    assert_eq!(w.rt.state.history.can_undo(), undo);
    let saved = std::fs::read(&path).unwrap();
    let p = persistence::document::read(&saved).unwrap();
    assert_eq!(p.results.value(0, B2), Value::num(5000.0));
    w.keys("\x1b");
    w.run("note");
    w.keys("A draft note");
    w.run("export-canvas");
    assert_eq!(
        w.rt.state.notice,
        Some("Finish editing before exporting the canvas.")
    );
    assert!(w.rt.state.noting.is_some());
    assert_eq!(std::fs::read(path).unwrap(), saved);
}

#[test]
fn canvas_file_rejects_missing_and_self_referencing_pivot_sources() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.run("add-pivot");
    let bytes = persistence::document::write(w.rt.state.project()).unwrap();
    for self_reference in [false, true] {
        let mut json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        json["canvas"]["tables"][2]["pivot"]["source"] = if self_reference {
            json["canvas"]["tables"][2]["id"].clone()
        } else {
            Uuid::new_v4().to_string().into()
        };
        assert!(persistence::document::read(&serde_json::to_vec(&json).unwrap()).is_err());
    }
}

#[test]
fn canvas_file_snapshot_continues_number_formats_and_formulas_like_normal_entry() {
    let (mut w, folder) = (Window::open(), Folder::new());
    let i = w.with_table(
        "Discounts",
        &[
            ["Item", "Discount", "Double"],
            ["Tea", "10%", "=B2*2"],
            ["Coffee", "20%", "=B3*2"],
            ["", "", ""],
        ],
    );
    let at = Pos::new(1, 3);
    w.go(i, at.col, at.row);
    w.keys("5");
    let path = folder.0.join("Discounts.tablescanvas");
    w.run("export-canvas");
    w.rt.resolve_file_dialog(Some(path.clone())).unwrap();
    w.rt.frame(FRAME);
    let p = persistence::document::read(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(p.results.value(i, at), Value::num(0.05));
    assert_eq!(p.tables[i].sheet.input(Pos::new(2, 3)), "=B4*2");
    assert_eq!(p.results.value(i, Pos::new(2, 3)), Value::num(0.1));
    assert!(w.rt.state.editing.is_some());
    assert_eq!(w.rt.state.project().tables[i].sheet.input(at), "");
    w.keys("\n");
    assert_eq!(
        w.rt.state.project().results.value(i, at),
        p.results.value(i, at)
    );
}

#[test]
fn canvas_file_export_refuses_chart_data_and_name_drafts_without_losing_them() {
    for editor in ["chart-data", "rename-table", "rename-chart"] {
        let mut w = Window::open();
        w.drag(w.at("table-0-B2"), w.at("table-0-B4"));
        w.tool("add-chart");
        w.rt.frame(FRAME);
        if editor == "chart-data" {
            w.rt.click("chart-edit");
            w.rt.frame(FRAME);
            w.drag(w.at("table-1-A1"), w.at("table-1-B3"));
        } else {
            w.menu(
                if editor == "rename-table" {
                    "table-0-title"
                } else {
                    "chart-0-title"
                },
                editor,
            );
            w.keys("Draft");
        }
        let (data, rename) = (w.rt.state.chart_data, w.rt.state.renaming);
        w.run("export-canvas");
        assert_eq!(
            w.rt.state.notice,
            Some("Finish editing before exporting the canvas.")
        );
        assert!((w.rt.state.chart_data, w.rt.state.renaming) == (data, rename));
        if editor != "chart-data" {
            assert_eq!(w.rt.state.title.text, "Draft");
        }
    }
}

#[test]
fn canvas_file_cancel_failure_and_damaged_or_newer_documents_change_nothing() {
    let (mut w, folder) = (Window::open(), Folder::new());
    let path = folder.file("Snapshot.tablescanvas", "Keep this");
    w.run("export-canvas");
    w.rt.resolve_file_dialog(None).unwrap();
    w.rt.frame(FRAME);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "Keep this");
    w.run("export-canvas");
    w.rt.resolve_file_dialog(Some(folder.0.join("missing/file.tablescanvas")))
        .unwrap();
    w.rt.frame(FRAME);
    assert_eq!(
        w.rt.state.notice,
        Some("Couldn’t save the file. Check the destination.")
    );
    let bytes = persistence::document::write(w.rt.state.project()).unwrap();
    let mut json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    json["version"] = (persistence::VERSION + 1).into();
    assert!(persistence::document::read(&serde_json::to_vec(&json).unwrap()).is_err());
    json["version"] = (persistence::VERSION - 1).into();
    assert!(persistence::document::read(&serde_json::to_vec(&json).unwrap()).is_ok());
    json["version"] = persistence::VERSION.into();
    json["canvas"]["tables"][0]["cols"] = 0.into();
    assert!(persistence::document::read(&serde_json::to_vec(&json).unwrap()).is_err());
    w.rt.click("table-0-B2");
    w.keys("Unfinished");
    let before = w.rt.state.project().tables[0].sheet.input(B2).to_owned();
    w.run("open");
    w.rt.resolve_file_dialog_files(Some(vec![path])).unwrap();
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.projects.len(), 1);
    assert!(w.rt.state.editing.is_some());
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), before);
    let large = folder.file("Large.tablescanvas", "");
    std::fs::File::options()
        .write(true)
        .open(&large)
        .unwrap()
        .set_len((512 << 20) + 1)
        .unwrap();
    w.rt.update(|s, tx| s.receive_files(&[large], None, tx));
    assert!(said(&w).ends_with("Canvas files must be smaller than 512 MB."));
}

#[test]
fn excel_regions_open_as_tables_and_undo_and_reopen_together() {
    let (file, folder) = (persistence_tests::Workspace::new(), Folder::new());
    let mut source = Table::new("North", Sheet::default());
    (source.cols, source.rows) = (3, 4);
    source.sheet.header = false;
    source.sheet.enter(Pos::new(0, 0), "3");
    source.sheet.enter(Pos::new(0, 1), "First");
    source.sheet.enter(Pos::new(2, 3), "=$A$1*2");
    let bytes = xlsx::workbook(&Project::new("North".into(), vec![source]))
        .unwrap()
        .0;
    let path = folder.0.join("North.xlsx");
    std::fs::write(&path, bytes).unwrap();
    let mut w = file.open();
    w.run("open");
    w.rt.resolve_file_dialog_files(Some(vec![path])).unwrap();
    w.rt.frame(FRAME);
    w.wait_excel();
    assert_eq!(w.rt.state.project().tables.len(), 2);
    assert_eq!(
        w.rt.state.project().results.value(1, Pos::new(0, 0)),
        Value::num(6.0)
    );
    w.shortcut('z');
    assert_eq!(w.rt.state.projects.len(), 1);
    w.rt.update(|s, tx| s.undo(true, tx));
    w.rt.frame(1.0);
    w.wait_save();
    drop(w);
    let w = file.open();
    assert_eq!(w.rt.state.project().tables.len(), 2);
    assert_eq!(
        w.rt.state.project().results.value(1, Pos::new(0, 0)),
        Value::num(6.0)
    );
}

#[test]
fn excel_layout_survives_edit_export_reopen_and_panning() {
    let (mut w, folder) = (Window::open(), Folder::new());
    let mut table = Table::new("Orders", Sheet::default());
    table.sheet.header = false;
    (table.cols, table.rows) = (3, 5);
    table.gridlines = false;
    table.freeze_row = true;
    table.freeze_col = true;
    table.heights.insert(1, 42.0);
    for (row, entries) in [
        ["Item", "Cost", "Count"],
        ["Tea", "40", "2"],
        ["Coffee\nbeans", "12", "4"],
        ["Milk", "8", "1"],
        ["Total", "=SUM(B2:B4)", "=SUM(C2:C4)"],
    ]
    .into_iter()
    .enumerate()
    {
        for (col, entry) in entries.into_iter().enumerate() {
            table.sheet.enter(Pos::new(col as u32, row as u32), entry);
        }
    }
    let bytes = xlsx::workbook(&Project::new("Orders".into(), vec![table]))
        .unwrap()
        .0;
    let path = folder.0.join("Orders.xlsx");
    std::fs::write(&path, bytes).unwrap();
    let open = |w: &mut Window| {
        w.run("open");
        w.rt.resolve_file_dialog_files(Some(vec![path.clone()]))
            .unwrap();
        w.rt.frame(FRAME);
        w.wait_excel();
        let t = &w.rt.state.project().tables[0];
        assert!(t.freeze_row && t.freeze_col && !t.gridlines);
        assert_eq!(t.heights, [(1, 42.0)].into());
        assert!(!t.sheet.header && !t.header_col);
    };
    open(&mut w);
    w.rt.click("table-0-B2");
    w.keys("50\n");
    w.run("export-excel");
    w.rt.resolve_file_dialog(Some(path.clone())).unwrap();
    w.rt.frame(FRAME);
    open(&mut w);
    let p = w.rt.state.project();
    let total = Pos::new(1, 4);
    assert!(p.tables[0].sheet.input(total).starts_with('='));
    assert_eq!(p.results.value(0, total), Value::num(70.0));
    let pan = |w: &mut Window, by: f32| {
        w.rt.update(|s, tx| {
            s.project().pan_to([-by, -view::TITLE - by]);
            tx.instant();
        });
        w.rt.frame(FRAME);
    };
    pan(&mut w, 10.0);
    let pinned = w.at("table-0-A1");
    let (x, y) = w.at("table-0-C4");
    pan(&mut w, 20.0);
    assert_eq!(w.at("table-0-A1"), pinned);
    assert_eq!(w.at("table-0-C4"), (x - 10.0, y - 10.0));
    w.rt.click("table-0-C4");
    assert_eq!(w.rt.state.project().active, (0, Pos::new(2, 3)));
    let p = w.rt.state.project_mut();
    let fitted = p.tables[0].height(2);
    assert!(fitted > view::CELL_H);
    for r in [1, 2] {
        p.tables[0].sheet.enter(Pos::new(0, r), "One\nTwo\nThree");
    }
    p.recalculate();
    assert_eq!(p.tables[0].height(1), 42.0);
    assert!(p.tables[0].height(2) > fitted);
}

#[test]
fn excel_looks_open_text_styles_theme_indexed_colors_and_alignment() {
    let (mut w, folder) = (Window::open(), Folder::new());
    let mut parts = zipped::read(include_bytes!("../../tests/fixtures/open-1900.xlsx")).unwrap();
    let old = String::from_utf8(parts.remove("xl/styles.xml").unwrap()).unwrap();
    let styled = old.replace("<fonts count=\"1\">","<fonts count=\"2\">")
        .replace("</fonts>","<font><b/><i/><u/><sz val=\"20\"/><color theme=\"1\"/></font></fonts>")
        .replace("<fills count=\"2\">","<fills count=\"3\">")
        .replace("</fills>","<fill><patternFill patternType=\"solid\"><fgColor indexed=\"9\"/></patternFill></fill></fills>")
        .replace("<xf numFmtId=\"10\"/>","<xf numFmtId=\"10\" fontId=\"1\" fillId=\"2\"><alignment horizontal=\"center\" vertical=\"top\" wrapText=\"1\"/></xf>");
    parts.insert("xl/styles.xml".into(), styled.into_bytes());
    let bytes = xlsx::zip(
        parts
            .into_iter()
            .map(|(p, v)| (p, String::from_utf8(v).unwrap()))
            .collect(),
    )
    .unwrap();
    let path = folder.0.join("Styled.xlsx");
    std::fs::write(&path, bytes).unwrap();
    w.run("open");
    w.rt.resolve_file_dialog_files(Some(vec![path])).unwrap();
    w.rt.frame(FRAME);
    w.wait_excel();
    let p = w.rt.state.project();
    let style = p.tables[0].sheet.style(B2);
    assert!(style.bold && style.italic && style.underline && style.wrap);
    assert_eq!(
        (style.size, style.color, style.fill),
        (Some(20), Some(Tint::Black), Some(Tint::White))
    );
    assert_eq!(
        (style.align, style.valign),
        (Some(HAlign::Center), Some(crate::engine::VAlign::Top))
    );
    assert_eq!(p.results.value(0, B2), Value::num(0.125));
    assert_eq!(style.format.kind(), Format::Percent);
}

#[test]
fn excel_open_keyboard_adds_a_canvas_in_one_step_and_reopens_it() {
    let (file, folder) = (persistence_tests::Workspace::new(), Folder::new());
    let mut w = file.open();
    w.rt.click("table-0-B2");
    w.keys("4000");
    let old = w.rt.state.project().id;
    w.shortcut('o');
    w.rt.resolve_file_dialog_files(Some(vec![folder.excel("Orders.xlsx")]))
        .unwrap();
    w.rt.frame(FRAME);
    w.wait_excel();
    let p = w.rt.state.project();
    let id = p.id;
    assert_ne!(id, old);
    assert_eq!(
        (w.rt.state.projects.len(), p.name.as_str(), p.tables.len()),
        (2, "Orders", 2)
    );
    assert!(p.google.is_none() && p.tables.iter().all(|t| t.sheet_id.is_none()));
    assert_eq!(p.results.value(1, Pos::new(0, 0)), Value::num(8.25));
    assert_eq!(said(&w), "Opened Orders. 1 formula uses its saved value.");
    w.shortcut('z');
    assert_eq!(
        (w.rt.state.projects.len(), w.rt.state.project().id),
        (1, old)
    );
    assert_eq!(
        w.rt.state.project().results.value(0, B2),
        Value::num(4000.0)
    );
    w.rt.update(|s, tx| s.undo(true, tx));
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().id, id);
    w.rt.frame(1.0);
    w.wait_save();
    drop(w);
    let w = file.open();
    assert_eq!(w.rt.state.project().id, id);
    assert_eq!(
        w.rt.state.project().results.value(1, Pos::new(1, 0)),
        Value::text("007")
    );
}

#[test]
fn excel_open_quick_actions_and_drop_use_the_same_path() {
    let (mut w, folder) = (Window::open(), Folder::new());
    w.rt.click("table-0-B2");
    w.rt.set_system_screen_reader(true);
    w.shortcut('k');
    w.keys("open\n");
    w.rt.resolve_file_dialog_files(Some(vec![folder.excel("Orders.xlsx")]))
        .unwrap();
    w.rt.frame(FRAME);
    w.wait_excel();
    let message = "Opened Orders. 1 formula uses its saved value.";
    assert!(w.rt.take_announcements().iter().any(|(s, _)| s == message));
    w.rt.click("notice-details");
    w.rt.frame(FRAME);
    assert!(w.rt.accessibility_tree().nodes.iter().any(|(_, node)| {
        node.label().is_some_and(|label| {
            label.starts_with(message) && label.contains("'Data & costs'!A3: unsupported formula")
        })
    }));
    w.press(Key::Escape);
    let (x, y) = w.at("canvas");
    w.rt.drop_files(vec![folder.excel("Orders.XLSX")], Some((x, y)));
    w.rt.frame(FRAME);
    w.wait_excel();
    assert_eq!(
        (
            w.rt.state.projects.len(),
            w.rt.state.project().name.as_str()
        ),
        (3, "Orders (2)")
    );
    assert!(!w.rt.state.dropping);
    w.shortcut('z');
    assert_eq!(w.rt.state.projects.len(), 2);
    assert_eq!(w.rt.state.projects[0].tables.len(), 2);
}

#[test]
fn excel_open_cancel_bad_and_oversized_files_leave_the_workspace_alone() {
    let (mut w, folder) = (Window::open(), Folder::new());
    w.rt.click("table-0-B2");
    w.keys("Unfinished");
    let original = w.rt.state.project().tables[0].sheet.input(B2).to_owned();
    let undo = w.rt.state.history.can_undo();
    w.run("open");
    w.rt.resolve_file_dialog_files(None).unwrap();
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.input.text, "Unfinished");
    assert!(w.rt.state.editing.is_some());
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), original);
    assert_eq!(w.rt.state.history.can_undo(), undo);
    assert_eq!(w.rt.state.projects.len(), 1);
    w.run("open");
    w.rt.resolve_file_dialog_files(Some(vec![folder.file("Broken.xlsx", "broken")]))
        .unwrap();
    w.rt.frame(FRAME);
    w.wait_excel();
    assert_eq!(w.rt.state.projects.len(), 1);
    assert_eq!(w.rt.state.input.text, "Unfinished");
    assert!(w.rt.state.editing.is_some());
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), original);
    assert_eq!(w.rt.state.history.can_undo(), undo);
    assert!(said(&w).starts_with("Couldn’t open Broken.xlsx."));
    let big = folder.file("Large.xlsx", "");
    std::fs::File::options()
        .write(true)
        .open(&big)
        .unwrap()
        .set_len((64 << 20) + 1)
        .unwrap();
    w.rt.update(|s, tx| s.receive_files(&[big], None, tx));
    w.wait_excel();
    assert!(said(&w).ends_with("Excel workbooks must be smaller than 64 MB."));
    let paths = [folder.excel("One.xlsx"), folder.excel("Two.xlsx")];
    w.rt.update(|s, tx| s.receive_files(&paths, None, tx));
    assert_eq!(
        w.rt.state.notice,
        Some("Open one Excel workbook at a time.")
    );
    assert_eq!(w.rt.state.projects.len(), 1);
    let retry = folder.file("Retry.xlsx", "");
    std::fs::File::options()
        .write(true)
        .open(&retry)
        .unwrap()
        .set_len((64 << 20) + 1)
        .unwrap();
    w.rt.update(|s, tx| s.receive_files(&[retry], None, tx));
    w.wait_excel();
    assert_eq!(w.rt.state.notice, None);
    assert!(said(&w).ends_with("Excel workbooks must be smaller than 64 MB."));
    let mixed = [
        folder.file("More.csv", "Name,Cost\nTea,5"),
        folder.file("Bad.xlsx", "broken"),
    ];
    w.rt.update(|s, tx| s.receive_files(&mixed, None, tx));
    assert_eq!(
        w.rt.state.notice,
        Some("Open CSV files and Excel workbooks separately.")
    );
    assert_eq!(w.rt.state.projects.len(), 1);
}

fn generated_book(rows: &str) -> Vec<u8> {
    let table = Table::new("Orders", Sheet::default());
    let p = Project::new("Orders".into(), vec![table]);
    let mut parts = excel_parts(&xlsx::workbook(&p).unwrap().0);
    parts.insert(
        "xl/worksheets/sheet1.xml".into(),
        format!("<worksheet><sheetData>{rows}</sheetData></worksheet>"),
    );
    xlsx::zip(parts.into_iter().collect()).unwrap()
}

fn annotated_book(notes: &str, mode: &str) -> Vec<u8> {
    let bytes = generated_book(
        r#"<row r="1"><c r="A1"><v>7</v></c><c r="B1"><f>1+2</f><v>4</v></c></row>"#,
    );
    let mut parts = excel_parts(&bytes);
    parts.insert(
        "xl/worksheets/_rels/sheet1.xml.rels".into(),
        format!(
            r#"<Relationships><Relationship Id="note" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments" TargetMode="{mode}" Target="../comments/notes.xml"/></Relationships>"#
        ),
    );
    parts.insert(
        "xl/comments/notes.xml".into(),
        format!("<comments><commentList>{notes}</commentList></comments>"),
    );
    xlsx::zip(parts.into_iter().collect()).unwrap()
}

#[test]
fn excel_warns_about_skipped_drawings_but_not_note_boxes() {
    let (mut w, folder) = (Window::open(), Folder::new());
    let book = annotated_book(
        r#"<comment ref="A1"><text><t>Check</t></text></comment>"#,
        "Internal",
    );
    let with = |drawing: &str| {
        let mut parts = excel_parts(&book);
        let sheet = parts.get_mut("xl/worksheets/sheet1.xml").unwrap();
        *sheet = sheet.replace(
            "</worksheet>",
            &format!(r#"{drawing}<legacyDrawing r:id="notes"/></worksheet>"#),
        );
        xlsx::zip(parts.into_iter().collect()).unwrap()
    };
    let (_, report) = xlsx_read::read(&with(""), "Notes").unwrap();
    assert!(!report.details().contains("Drawings"));
    let bytes = with(r#"<drawing r:id="missing"/>"#);
    let path = folder.0.join("Review.xlsx");
    std::fs::write(&path, &bytes).unwrap();
    w.rt.set_system_screen_reader(true);
    w.rt.update(|s, tx| s.open_documents(std::slice::from_ref(&path), tx));
    w.wait_excel();
    let message = said(&w).to_owned();
    assert!(message.contains("1 formula uses its saved value."));
    assert!(message.contains("Skipped drawings on 1 worksheet."));
    assert!(w.rt.take_announcements().iter().any(|(m, _)| *m == message));
    let detail = &w.rt.state.notices.recent[0];
    assert!(detail.contains("Keep the original workbook") && detail.contains("B1"));
    assert_eq!(w.table(0).sheet.note(Pos::new(0, 0)), Some("Check"));
    w.shortcut('z');
    assert_eq!(w.rt.state.projects.len(), 1);
    assert_eq!(std::fs::read(path).unwrap(), bytes);
}

#[test]
fn excel_notes_stay_editable_on_values_and_blank_regions_without_being_shared() {
    let bytes = annotated_book(
        r#"<comment ref="B1"><text><r><t>Inspect &amp; </t></r><r><t>confirm_x000A_today</t></r></text></comment>
           <comment ref="D3"><text><t>=literal</t></text></comment>"#,
        "Internal",
    );
    let (mut w, folder) = (Window::open(), Folder::new());
    let path = folder.0.join("Notes.xlsx");
    std::fs::write(&path, &bytes).unwrap();
    w.rt.update(|s, tx| s.open_documents(std::slice::from_ref(&path), tx));
    w.wait_excel();
    let p = w.rt.state.project();
    assert_eq!(p.tables.len(), 2);
    assert_eq!(p.tables[0].sheet.input(Pos::new(1, 0)), "4");
    assert_eq!(p.tables[1].sheet.note(Pos::new(0, 0)), Some("=literal"));
    assert_eq!(p.results.value(1, Pos::new(0, 0)), Value::Empty);
    w.go(0, 1, 0);
    w.choose("note");
    assert_eq!(
        w.rt.state.noting.as_ref().unwrap().text.text,
        "Inspect & confirm\ntoday"
    );
    w.keys("!");
    w.rt.click("note-done");
    let p = w.rt.state.project();
    let copy = persistence::document::write_with(p, &w.rt.state.images)
        .unwrap()
        .0;
    let restored = persistence::document::read(&copy).unwrap();
    let at = Pos::new(1, 0);
    assert_eq!(
        restored.tables[0].sheet.note(at),
        Some("Inspect & confirm\ntoday!")
    );
    let (export, message) = xlsx::workbook(p).unwrap();
    assert!(message.contains("Notes aren’t included."));
    assert!(
        !excel_parts(&export)
            .values()
            .any(|v| v.contains("Inspect") || v.contains("=literal"))
    );
    w.shortcut('z');
    assert_eq!(
        w.rt.state.project().tables[0].sheet.note(at),
        Some("Inspect & confirm\ntoday")
    );
    assert_eq!(std::fs::read(path).unwrap(), bytes);
}

#[test]
fn excel_with_notes_is_explicit_and_round_trips_beside_a_chart() {
    let (mut w, folder) = (Window::open(), Folder::new());
    let blank = Pos::new(2, 2);
    let special = "  Check <Q1> & _x0041_\nNext line  ";
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].sheet.set_note(B2, Some(special));
        p.tables[0].sheet.set_note(D5, Some("=literal"));
        p.tables[1].sheet.enter(blank, "");
        p.tables[1].sheet.set_note(blank, Some("Internal only"));
        p.tables[1].hidden_rows.insert(blank.row);
        p.charts.push(charts::Chart::new(
            0,
            charts::default_range(&p.tables[0]),
            [0.0; 2],
        ));
        p.recalculate();
    });
    w.go(0, 1, 1);
    w.keys("5150");
    let path = folder.file("Copy.xlsx", "Original");
    w.choose("export-excel-notes");
    w.rt.resolve_file_dialog(None).unwrap();
    w.rt.frame(FRAME);
    assert_eq!(std::fs::read(&path).unwrap(), b"Original");
    w.choose("export-excel-notes");
    w.rt.resolve_file_dialog(Some(path.clone())).unwrap();
    w.rt.frame(FRAME);
    assert!(said(&w).contains("Included 3 cell notes."), "{}", said(&w));
    assert!(said(&w).contains("hidden data"));
    assert!(!said(&w).contains("Internal only"));
    assert_eq!(w.rt.state.input.text, "5150");
    assert_eq!(w.reads(0, "B2"), "$4800");
    let bytes = std::fs::read(&path).unwrap();
    let chart = excel_chart(&bytes, 1, 4);
    assert!(chart.text().contains("'Revenue'!$B$2:$B$5"));
    let parts = zipped::read(&bytes).unwrap();
    for (id, coords) in [(1, &[(1, 1), (4, 3)][..]), (2, &[(2, 2)][..])] {
        let sheet = format!("xl/worksheets/sheet{id}.xml");
        let root = xlsx_parts::part(&parts, &sheet, "worksheet").unwrap();
        let rels = xlsx_parts::relationships(&parts, &sheet).unwrap();
        let link = root.first("legacyDrawing").unwrap().attr("r:id").unwrap();
        let (ty, path) = &rels[link];
        assert!(ty.ends_with("/vmlDrawing"));
        let shapes = xlsx_parts::part(&parts, path, "xml").unwrap();
        let positions: Vec<_> = shapes
            .all("shape")
            .map(|shape| {
                let data = shape.first("ClientData").unwrap();
                assert_eq!(data.attr("ObjectType"), Some("Note"));
                let n = |tag| data.first(tag).unwrap().text().parse::<u32>().unwrap();
                (n("Row"), n("Column"))
            })
            .collect();
        assert_eq!(positions, coords);
    }
    let (restored, _) = xlsx_read::read(&bytes, "Copy").unwrap();
    assert_eq!(restored.tables[0].sheet.note(B2), Some(special));
    assert_eq!(restored.results.value(0, B2), Value::Num(5150.0));
    assert_eq!(restored.tables[0].sheet.note(D5), Some("=literal"));
    assert_eq!(restored.tables[0].sheet.input(D5), "=B5-C5");
    assert_eq!(restored.tables[1].sheet.note(blank), Some("Internal only"));
    assert_eq!(restored.results.value(1, blank), Value::Empty);
    w.rt.click("share");
    w.pick("export-excel");
    w.rt.resolve_file_dialog(Some(path.clone())).unwrap();
    w.rt.frame(FRAME);
    let copy = std::fs::read(path).unwrap();
    assert!(said(&w).contains("Notes aren’t included."));
    assert!(excel_parts(&copy).iter().all(|(path, xml)| {
        !path.ends_with(".vml") && !xml.contains("comments") && !xml.contains("Internal only")
    }));
    excel_chart(&copy, 1, 4);
}

#[test]
fn excel_with_notes_refuses_an_overlong_note_without_affecting_ordinary_export() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        s.project_mut().tables[0]
            .sheet
            .set_note(B2, Some(&"a".repeat(32_768)));
    });
    w.shortcut('k');
    w.keys("excel with all notes\n");
    assert!(w.rt.state.notice.unwrap().contains("note is too long"));
    assert!(w.rt.resolve_file_dialog(None).is_err());
    assert!(xlsx::workbook(w.rt.state.project()).is_ok());
}

#[test]
fn excel_notes_ignore_external_parts_and_refuse_ambiguous_or_oversized_targets() {
    let note = r#"<comment ref="A1"><text><t>Private</t></text></comment>"#;
    let (p, _) = xlsx_read::read(&annotated_book(note, "External"), "Notes").unwrap();
    assert_eq!(p.tables[0].sheet.note(Pos::new(0, 0)), None);
    for invalid in [
        note.repeat(2),
        note.replace("A1", "A2001"),
        note.replace("A1", "bad"),
    ] {
        assert!(xlsx_read::prepare(&annotated_book(&invalid, "Internal")).is_err());
    }
}

#[test]
fn excel_open_waits_for_an_explicit_switch_after_typing_or_moving() {
    let (mut w, folder) = (Window::open(), Folder::new());
    let first = w.rt.state.project().id;
    let release = w.rt.state.excel.pause();
    w.shortcut('o');
    w.rt.resolve_file_dialog_files(Some(vec![folder.excel("Orders.xlsx")]))
        .unwrap();
    w.rt.frame(FRAME);
    assert!(w.rt.find("cancel-excel").is_some());
    w.rt.click("table-0-B2");
    w.keys("4567");
    release.send(()).unwrap();
    w.wait_excel();
    assert_eq!(w.rt.state.project().id, first);
    assert_eq!(w.rt.state.input.text, "4567");
    w.rt.update(|_, tx| assert_eq!(tx.focused(), Some("cell-input")));
    w.rt.click("cancel-excel");
    w.keys("8\n");
    assert_eq!(w.reads(0, "B2"), "45678");
    assert_eq!(w.rt.state.projects.len(), 1);

    let release = w.rt.state.excel.pause();
    let here = w.at("canvas");
    w.rt.drop_files(vec![folder.excel("Orders.xlsx")], Some(here));
    w.rt.frame(FRAME);
    assert!(w.rt.state.excel.reading());
    w.press(Key::Right);
    let at = w.rt.state.project().active;
    release.send(()).unwrap();
    w.wait_excel();
    assert_eq!(w.rt.state.project().active, at);
    assert_eq!(w.rt.state.project().id, first);
    w.rt.click("open-excel");
    assert_eq!(w.rt.state.project().name, "Orders");
    let p = w.rt.state.project();
    assert_eq!(p.results.value(1, Pos::new(0, 0)), Value::num(8.25));
    w.shortcut('z');
    assert_eq!(w.rt.state.project().id, first);
    assert_eq!(w.rt.state.project().active, at);
    assert_eq!(w.reads(0, "B2"), "45678");
}

#[test]
fn excel_cancel_replacement_and_close_discard_even_late_results() {
    let (mut w, folder) = (Window::open(), Folder::new());
    let original = w.rt.state.project().id;
    let start = |w: &mut Window, path| {
        w.rt.update(|s, tx| s.open_documents(&[path], tx));
        w.rt.frame(FRAME);
    };
    let gate = w.rt.state.excel.pause();
    start(&mut w, folder.excel("Cancelled.xlsx"));
    start(&mut w, folder.file("Unsupported.bin", ""));
    assert!(w.rt.state.excel.reading());
    w.press(Key::Escape);
    assert!(w.rt.find("cancel-excel").is_none());
    start(&mut w, folder.file("Broken.xlsx", "broken"));
    gate.send(()).unwrap();
    // The old failure has already reached its channel but hasn't been presented yet.
    let gate = w.rt.state.excel.pause();
    start(&mut w, folder.excel("Current.xlsx"));
    gate.send(()).unwrap();
    w.wait_excel();
    assert_eq!(w.rt.state.projects.len(), 2);
    assert_eq!(w.rt.state.project().name, "Current");
    let notices = &w.rt.state.notices.recent;
    assert!(!notices.iter().any(|s| s.contains("Broken")));
    w.shortcut('z');
    assert_eq!(w.rt.state.project().id, original);
    let gate = w.rt.state.excel.pause();
    start(&mut w, folder.excel("Closing.xlsx"));
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
    gate.send(()).unwrap();
    assert!(!w.rt.state.excel.reading());
    assert_eq!(w.rt.state.projects.len(), 1);
}

#[test]
fn excel_ready_on_the_same_turn_as_an_edit_never_takes_over_that_edit() {
    let (mut w, folder) = (Window::open(), Folder::new());
    w.rt.click("table-0-B2");
    let hold = w.rt.state.excel.pause();
    w.rt.update(|s, tx| s.open_documents(&[folder.excel("Orders.xlsx")], tx));
    hold.send(()).unwrap();
    let done = w.rt.state.excel.pause();
    w.rt.update(|s, _| s.write("5210"));
    w.rt.frame(FRAME);
    w.wait_excel();
    assert_eq!(w.rt.state.projects.len(), 1);
    assert!(w.rt.find("open-excel").is_some());
    w.rt.click("open-excel");
    assert_eq!(w.rt.state.project().name, "Orders");
    w.shortcut('z');
    assert_eq!(w.reads(0, "B2"), "5210");
    w.shortcut('z');
    assert_eq!(w.reads(0, "B2"), "$4800");
    done.send(()).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
fn excel_open_keeps_separate_finder_requests_queued_by_a_script_in_order() {
    let (mut w, folder) = (Window::open(), Folder::new());
    w.rt.update(|s, tx| {
        s.begin_script_step("Batch".into());
        for name in ["First.xlsx", "Second.xlsx"] {
            s.open_documents(&[folder.excel(name)], tx);
        }
        s.end_script_step(true, tx);
    });
    w.rt.frame(FRAME);
    w.wait_excel();
    assert_eq!(w.rt.state.projects.len(), 3);
    assert_eq!(w.rt.state.project().name, "Second");
    w.shortcut('z');
    assert_eq!(w.rt.state.project().name, "First");
    w.shortcut('z');
    assert_eq!(w.rt.state.projects.len(), 1);
}

#[test]
fn excel_calculate_copy_requires_consent_and_keeps_live_formulas_after_reopening() {
    let (file, folder) = (persistence_tests::Workspace::new(), Folder::new());
    let mut w = file.open();
    w.rt.set_viewport((740.0, 440.0), 2.0);
    w.rt.set_full_keyboard_access(false);
    w.rt.set_system_screen_reader(true);
    w.rt.frame(FRAME);
    let bytes = generated_book(
        r#"<row r="1"><c r="A1"><v>3</v></c><c r="B1"><v>12.5</v></c><c r="C1"><f>A1*B1</f></c></row>
           <row r="2"><c r="A2"><v>4</v></c><c r="B2"><v>5</v></c><c r="C2"><f>A2*B2</f><v/></c></row>
           <row r="3"><c r="A3"><f>SUM(A1:A2)</f></c><c r="C3"><f>SUM($C$1:C2)</f><v/></c></row>
           <row r="4"><c r="A4" t="inlineStr"><is><t>007</t></is></c><c r="C4"><f>(C3+2.5)/A3</f></c></row>"#,
    );
    assert!(xlsx_read::read(&bytes, "Orders").is_err());
    let path = folder.0.join("Orders.xlsx");
    std::fs::write(&path, &bytes).unwrap();
    let ask = |w: &mut Window| {
        w.shortcut('o');
        w.rt.resolve_file_dialog_files(Some(vec![path.clone()]))
            .unwrap();
        w.rt.frame(FRAME);
        w.wait_excel();
        assert!(w.rt.find("excel-calculate").is_some());
        assert_eq!(w.rt.state.projects.len(), 1);
        w.rt.update(|_, tx| assert_eq!(tx.focused(), Some("excel-cancel")));
    };
    let original = w.rt.state.project().id;
    w.rt.click("table-0-B2");
    w.keys("9876");
    let undo = w.rt.state.history.can_undo();
    ask(&mut w);
    assert!(w.rt.accessibility_tree().nodes.iter().any(|(_, node)| {
        node.label()
            .is_some_and(|s| s.contains("5 formulas without saved results"))
    }));
    w.press(Key::Escape);
    assert_eq!(w.rt.state.input.text, "9876");
    assert!(w.rt.state.editing.is_some());
    w.rt.update(|_, tx| assert_eq!(tx.focused(), Some("cell-input")));
    assert_eq!(w.rt.state.history.can_undo(), undo);
    assert_eq!(w.rt.state.project().id, original);
    w.press(Key::Escape);
    ask(&mut w);
    w.press(Key::Enter);
    assert!(w.rt.find("excel-calculate").is_none());
    assert_eq!(w.rt.state.projects.len(), 1);
    ask(&mut w);
    w.press(Key::Tab);
    w.press(Key::Enter);
    w.wait_excel();
    assert_eq!(w.rt.state.project().name, "Orders (Calculated)");
    assert!(said(&w).contains("calculated 5 formulas locally"));
    let detail = &w.rt.state.notices.recent[0];
    assert!(detail.contains("'Orders': A3, C1, C2, C3, C4") && !detail.contains("SUM("));
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    let p = w.rt.state.project();
    assert_eq!(p.results.value(0, Pos::new(2, 2)), Value::num(57.5));
    assert_eq!(p.results.value(0, Pos::new(2, 3)), Value::num(60.0 / 7.0));
    assert_eq!(p.results.value(0, Pos::new(0, 2)), Value::num(7.0));
    assert_eq!(p.results.value(0, Pos::new(0, 3)), Value::text("007"));
    assert_eq!(p.results.value(0, Pos::new(1, 2)), Value::Empty);
    w.shortcut('z');
    assert_eq!(w.rt.state.projects.len(), 1);
    w.rt.update(|s, tx| s.undo(true, tx));
    w.rt.frame(FRAME);
    w.rt.click("table-0-A1");
    w.keys("5\n");
    w.rt.frame(1.0);
    w.wait_save();
    drop(w);
    let w = file.open();
    let p = w.rt.state.project();
    assert_eq!(p.results.value(0, Pos::new(2, 2)), Value::num(82.5));
    assert_eq!(w.reads(0, "C3"), "=SUM($C$1:C2)");
    assert_eq!(std::fs::read(path).unwrap(), bytes);
}

#[test]
fn excel_calculate_copy_keeps_numeric_summaries_live_only_after_consent() {
    let (mut w, folder) = (Window::open(), Folder::new());
    let bytes = generated_book(
        r#"<row r="1"><c r="A1"><v>-2</v></c><c r="B1"><f>AVERAGE(A1:A3)</f></c>
            <c r="C1"><f>MIN(A1:A3,0)</f></c><c r="D1"><f>MAX(A1:A3)</f></c>
            <c r="E1"><f>MEDIAN(A1:A3)</f></c><c r="F1"><f>PRODUCT(A1:A3)</f></c>
            <c r="G1"><f>COUNT(A1:A3,10)</f></c><c r="H1"><f>MAX(B1,E1)-MIN(A1:A3)</f></c></row>
            <row r="2"><c r="A2"><v>4</v></c></row><row r="3"><c r="A3"><v>7</v></c></row>"#,
    );
    let path = folder.0.join("Scores.xlsx");
    std::fs::write(&path, &bytes).unwrap();
    w.rt.update(|s, tx| s.open_documents(std::slice::from_ref(&path), tx));
    w.wait_excel();
    assert_eq!(w.rt.state.projects.len(), 1);
    assert!(w.rt.state.notices.awaiting_calculation());
    w.rt.click("excel-calculate");
    w.wait_excel();
    let check = |w: &Window, expected: [f64; 7]| {
        let p = w.rt.state.project();
        for (i, n) in expected.into_iter().enumerate() {
            let at = Pos::new(i as u32 + 1, 0);
            assert!(p.tables[0].sheet.input(at).starts_with('='));
            assert_eq!(p.results.value(0, at), Value::num(n), "{at}");
        }
    };
    check(&w, [3., -2., 7., 4., -56., 4., 6.]);
    w.rt.click("table-0-A1");
    w.keys("10\n");
    check(&w, [7., 0., 10., 7., 280., 4., 3.]);
    assert_eq!(std::fs::read(path).unwrap(), bytes);
}

#[test]
fn excel_calculate_copy_rounds_live_amounts_only_after_approval() {
    let (mut w, folder) = (Window::open(), Folder::new());
    let bytes = generated_book(
        r#"<row r="1"><c r="A1"><v>-2.675</v></c><c r="B1"><v>3</v></c>
            <c r="C1"><f>ROUND(A1,2)</f></c><c r="D1"><f>ROUNDUP(A1,1)</f></c>
            <c r="E1"><f>ROUNDDOWN(A1,1)</f></c><c r="F1"><f>INT(A1)</f></c>
            <c r="G1"><f>TRUNC(A1)</f></c><c r="H1"><f>ABS(C1)</f></c>
            <c r="I1"><f>ROUND(ABS(A1)*B1,-1)</f></c><c r="J1"><f>SIGN(A1)</f></c>
            <c r="K1"><f>TRUNC(A1,+2)</f></c></row>"#,
    );
    assert!(xlsx_read::read(&bytes, "Amounts").is_err());
    let path = folder.0.join("Amounts.xlsx");
    std::fs::write(&path, &bytes).unwrap();
    for approve in [false, true] {
        w.rt.update(|s, tx| s.open_documents(std::slice::from_ref(&path), tx));
        w.wait_excel();
        assert_eq!(w.rt.state.projects.len(), 1);
        assert!(w.rt.state.notices.awaiting_calculation());
        if approve {
            w.rt.click("excel-calculate");
            w.wait_excel();
        } else {
            w.press(Key::Escape);
        }
    }
    let check = |p: &Project, amounts: [f64; 9]| {
        for (n, value) in amounts.into_iter().enumerate() {
            let at = Pos::new(n as u32 + 2, 0);
            assert!(p.tables[0].sheet.input(at).starts_with('='));
            assert_eq!(p.results.value(0, at), Value::num(value), "{at}");
        }
    };
    check(
        w.rt.state.project(),
        [-2.68, -2.7, -2.6, -3., -2., 2.68, 10., -1., -2.67],
    );
    w.go(0, 0, 0);
    w.keys("7.25\n");
    let edited = [7.25, 7.3, 7.2, 7., 7., 7.25, 20., 1., 7.25];
    check(w.rt.state.project(), edited);
    let (copy, _) = xlsx::workbook(w.rt.state.project()).unwrap();
    let (reopened, _) = xlsx_read::read(&copy, "Amounts").unwrap();
    check(&reopened, edited);
    assert_eq!(std::fs::read(path).unwrap(), bytes);
}

#[test]
fn excel_calculate_copy_keeps_quantity_times_price_ranges_live() {
    let (mut w, folder) = (Window::open(), Folder::new());
    let bytes = generated_book(
        r#"<row r="1"><c r="A1"><v>2</v></c><c r="B1"><v>3.5</v></c>
            <c r="C1"><f>SUMPRODUCT(A1:A2,$B$1:$B$2)</f></c></row>
            <row r="2"><c r="A2"><v>3</v></c><c r="B2"><v>4</v></c></row>"#,
    );
    assert!(xlsx_read::read(&bytes, "Invoice").is_err());
    let path = folder.0.join("Invoice.xlsx");
    std::fs::write(&path, &bytes).unwrap();
    w.rt.update(|s, tx| s.open_documents(std::slice::from_ref(&path), tx));
    w.wait_excel();
    assert_eq!(w.rt.state.projects.len(), 1);
    assert!(w.rt.state.notices.awaiting_calculation());
    w.rt.click("excel-calculate");
    w.wait_excel();
    let total = Pos::new(2, 0);
    assert_eq!(
        w.rt.state.project().results.value(0, total),
        Value::num(19.0)
    );
    w.go(0, 0, 0);
    w.keys("4\n");
    let (copy, _) = xlsx::workbook(w.rt.state.project()).unwrap();
    let (p, _) = xlsx_read::read(&copy, "Invoice").unwrap();
    assert_eq!(
        p.tables[0].sheet.input(total),
        "=SUMPRODUCT(A1:A2,$B$1:$B$2)"
    );
    assert_eq!(p.results.value(0, total), Value::num(26.0));
    assert_eq!(std::fs::read(path).unwrap(), bytes);
}

#[test]
fn excel_calculate_copy_does_not_coerce_text_booleans_dates_or_array_formulas() {
    for cell in [
        r#"<c r="A1" t="inlineStr"><is><t>007</t></is></c>"#,
        r#"<c r="A1" t="b"><v>1</v></c>"#,
        r#"<c r="A1" t="d"><v>2026-01-05</v></c>"#,
        r#"<c r="A1" t="e"><v>#N/A</v></c>"#,
        r#"<c r="A1"><f t="array" ref="A1">2+2</f><v>4</v></c>"#,
        r#"<c r="A1"><f t="shared" si="0">2+2</f></c>"#,
        r#"<c r="A1"><f>2+2</f><f>3+2</f></c>"#,
    ] {
        let bytes = generated_book(&format!(
            r#"<row r="1">{cell}<c r="B1"><f>SUM(A1,2)</f></c></row>"#
        ));
        assert!(xlsx_read::prepare(&bytes).is_err(), "{cell}");
    }
}

#[test]
fn excel_calculate_copy_rejects_ambiguous_chains_and_never_opens_partial_results() {
    let (folder, mut w) = (Folder::new(), Window::open());
    let path = folder.0.join("Missing.xlsx");
    let original = w.rt.state.project().id;
    let before = w.rt.state.history.can_undo();
    for (input, formula) in [
        ("", "SUM(A1:A2)"),
        ("", "AVERAGE(A1:A2)"),
        ("<v>4</v>", "COUNT(1/0,A1)"),
        ("<v>4</v>", "MIN(A1:A2*2)"),
        ("<v>4</v>", "PRODUCT(A1,UNKNOWN(A2))"),
        ("<v>4</v>", "SUMPRODUCT(A1:A2,A2:B2)"),
        ("<v>4</v>", "SUMPRODUCT(A1:A2,A1:A2*2)"),
        ("<v>4</v>", "SUMPRODUCT(A1:A2)"),
        ("<v>4</v>", "SUMPRODUCT(A:A,A:A)"),
        ("", "SUMPRODUCT(A1:A2,A1:A2)"),
        ("<v>4</v>", "MEDIAN(A:A)"),
        ("<v>4</v>", "MAX()"),
        ("<v>4</v>", "ROUND(A1)"),
        ("<v>4</v>", "ROUNDUP(A1,16)"),
        ("<v>4</v>", "ROUNDDOWN(A1,-16)"),
        ("<v>4</v>", "ROUND(A1,1.5)"),
        ("<v>4</v>", "ROUND(A1,A2)"),
        ("<v>4</v>", "TRUNC(A1,1+1)"),
        ("<v>4</v>", "ABS(A1:A2)"),
        ("<v>4</v>", "INT(A1,2)"),
        ("<v>4</v>", "SIGN()"),
        ("<v/>", "A1+1"),
        ("<f>MYSTERY(1)</f><v>7</v>", "A1+1"),
        ("<f>B1+1</f>", "A1*2"),
        ("<v>4</v>", "SUM(B1:B2)"),
        ("<v>4</v>", "SUM(A:A)"),
        ("<v>4</v>", "SUM(A1:A2*2)"),
        ("<v>4</v>", "Other!A1"),
        ("<v>4</v>", "'[Other.xlsx]Sheet'!A1"),
        ("<v>4</v>", "SUM(PriceList)"),
        ("<v>4</v>", "_xlfn.SUM(A1)"),
        ("<v>4</v>", "SUM(A1,)"),
        ("<v>4</v>", "IFERROR(MYSTERY(A1),0)"),
    ] {
        let bytes = generated_book(&format!(
            r#"<row r="1"><c r="A1">{input}</c><c r="B1"><f>{formula}</f></c></row>
               <row r="2"><c r="A2"><v>2</v></c><c r="B2"><f>A2+2</f></c></row>"#
        ));
        std::fs::write(&path, &bytes).unwrap();
        w.rt.update(|s, tx| s.open_documents(std::slice::from_ref(&path), tx));
        w.rt.frame(FRAME);
        w.wait_excel();
        assert!(w.rt.find("excel-calculate").is_none(), "{formula}");
        assert!(said(&w).contains("Excel first"), "{formula}");
        assert_eq!(w.rt.state.projects.len(), 1);
        assert_eq!(w.rt.state.project().id, original);
        assert_eq!(w.rt.state.history.can_undo(), before);
    }
}

#[test]
fn excel_calculate_copy_checks_results_and_uses_only_the_approved_snapshot() {
    let (folder, mut w) = (Folder::new(), Window::open());
    let path = folder.0.join("Generated.xlsx");
    let formula = |from: &str, calc: &str| {
        generated_book(&format!(
            r#"<row r="1"><c r="A1">{from}</c><c r="B1"><f>{calc}</f></c>
               <c r="C1"><f>MYSTERY()</f><v>18</v></c></row>"#
        ))
    };
    for (input, calc) in [
        ("<v>0</v>", "2/A1"),
        ("<v>0</v>", "ROUND(2/A1,2)"),
        ("<f>2+2</f><v>8</v>", "A1+1"),
    ] {
        std::fs::write(&path, formula(input, calc)).unwrap();
        w.rt.update(|s, tx| s.receive_files(std::slice::from_ref(&path), None, tx));
        w.rt.frame(FRAME);
        w.wait_excel();
        assert!(w.rt.state.notices.awaiting_calculation(), "{calc}");
        w.rt.click("excel-calculate");
        w.rt.frame(FRAME);
        w.wait_excel();
        assert_eq!(w.rt.state.projects.len(), 1);
        assert!(said(&w).starts_with("Couldn’t calculate a copy."));
    }
    std::fs::write(&path, formula("<f>2+2</f><v>4</v>", "SUM(A1, -1)")).unwrap();
    let (x, y) = w.at("canvas");
    w.rt.drop_files(vec![path.clone()], Some((x, y)));
    w.rt.frame(FRAME);
    w.wait_excel();
    std::fs::write(&path, b"Changed on disk").unwrap();
    w.rt.click("excel-calculate");
    w.rt.frame(FRAME);
    w.wait_excel();
    assert_eq!(
        w.rt.state.project().results.value(0, Pos::new(1, 0)),
        Value::num(3.0)
    );
    assert_eq!(w.reads(0, "C1"), "18");
    assert!(said(&w).contains("1 formula uses its saved value."));
    assert!(said(&w).contains("calculated 1 formula locally"));
    assert_eq!(std::fs::read(path).unwrap(), b"Changed on disk");
}

#[test]
fn chosen_files_become_tables_in_one_step_and_a_bad_one_is_named() {
    let (mut w, folder) = (Window::open(), Folder::new());
    w.rt.click("table-0-A1");
    w.rt.update(|s, tx| s.act("import", tx));
    w.rt.frame(FRAME);
    let costs = "Item,Cost,When\n\"Tea, green\",$4.50,1/5/2026\nMugs,\"$1,200\",9:30 AM\n";
    let files = vec![
        folder.file("Costs.csv", costs),
        folder.file("Broken.csv", "a,\"b\nc"),
        folder.file("revenue.tsv", "Shop\tSales\nParis\t12%\n"),
    ];
    w.rt.resolve_file_dialog_files(Some(files)).unwrap();
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    let names: Vec<_> = p.tables.iter().map(|t| &*t.name).collect();
    // A name that is taken gets a number of its own.
    assert_eq!(names, ["Revenue", "Summary", "Costs", "revenue copy"]);
    assert_eq!(
        (p.selected.clone(), p.tables[2].sheet.header),
        (vec![2, 3], true)
    );
    assert_eq!((p.tables[2].cols, p.tables[2].rows), (3, 3));
    let shown = |i, at| w.rt.state.project().results.display(i, at);
    assert_eq!(shown(2, Pos::new(0, 1)), "Tea, green");
    assert_eq!([shown(2, B2), shown(2, B3)], ["$4.50", "$1,200.00"]);
    assert_eq!(
        [shown(2, Pos::new(2, 1)), shown(2, Pos::new(2, 2))],
        ["Jan 5, 2026", "9:30 AM"]
    );
    assert_eq!(shown(3, B2), "12%");
    let message = "Couldn’t import Broken.csv. A quoted field is missing its closing quote.";
    assert_eq!(said(&w), message);
    // They don't cover anything.
    let area = |i: usize| (p.tables[i].position.get(), p.tables[i].size());
    let apart = |([ax, ay], [aw, ah]): ([f32; 2], [f32; 2]),
                 ([bx, by], [bw, bh]): ([f32; 2], [f32; 2])| {
        ax + aw <= bx || bx + bw <= ax || ay + ah <= by || by + bh <= ay
    };
    for (a, b) in [(0, 2), (1, 2), (0, 3), (1, 3), (2, 3)] {
        assert!(apart(area(a), area(b)), "{a} and {b}");
    }
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables.len(), 2);
}

#[test]
fn a_high_table_gets_room_for_all_of_its_lines() {
    let (mut w, folder) = (Window::open(), Folder::new());
    w.rt.click("table-0-A1");
    // The lines are there only once the formula is calculated.
    let tall = folder.file("tall.csv", "Notes\n\"=REPT(\"\"line\n\"\",20)\"\n");
    // There is room for two ordinary rows between the tables, and not for twenty lines.
    w.rt.update(|s, tx| {
        let p = s.project();
        let [x, y] = p.tables[0].position.get();
        let below = y + p.tables[0].size()[1] + 200.0;
        p.tables[1].position.set([x, below]);
        s.import_files(&[tall], None, tx);
    });
    let p = w.rt.state.project();
    let [x, y] = p.tables[2].position.get();
    let [width, height] = p.tables[2].size();
    assert!(height > 400.0);
    for t in &p.tables[..2] {
        let ([tx, ty], [tw, th]) = (t.position.get(), t.size());
        assert!(x + width <= tx || tx + tw <= x || y + height <= ty || ty + th <= y);
    }
}

#[test]
fn dropped_files_land_where_they_are_dropped_and_others_are_refused() {
    let (mut w, folder) = (Window::open(), Folder::new());
    w.rt.click("table-0-A1");
    let (x, y) = w.at("canvas");
    let sales = folder.file("Sales.CSV", "Shop;Sales\nParis;5\n");
    w.rt.drop_files(vec![sales.clone(), sales], Some((x, y)));
    w.rt.frame(FRAME);
    let s = &w.rt.state;
    let p = s.project();
    let at = |i: usize| p.tables[i].position.get();
    let ([px, py], [width, height]) = (p.pan.get(), s.viewport);
    assert!(
        (at(2)[0] + px - width / 2.0).abs() < 1.0 && (at(2)[1] + py - height / 2.0).abs() < 1.0
    );
    assert_eq!(
        at(3),
        [at(2)[0] + p.tables[2].size()[0] + layout::GAP, at(2)[1]]
    );
    assert_eq!((p.results.display(2, B2), s.dropping), ("5".into(), false));

    w.rt.drop_files(vec![folder.file("photo.pdf", "")], Some((x, y)));
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().tables.len(), 4);
    assert!(said(&w).starts_with("Drop CSV"));
    let wide = (0..101)
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let gone = folder.0.join("gone.csv");
    for (file, why) in [
        (
            folder.file("wide.csv", &wide),
            "A table holds up to 100 columns and 2,000 rows.",
        ),
        (folder.file("empty.csv", " \n"), "There is nothing in it."),
        (
            folder.file("commas.csv", &"1,".repeat(1 << 20)),
            "A table holds up to 100 columns and 2,000 rows.",
        ),
        (
            gone,
            "Check that it is still there and that you may open it.",
        ),
    ] {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        w.rt.update(|s, tx| s.import_files(&[file], None, tx));
        assert_eq!(said(&w), format!("Couldn’t import {name}. {why}"));
    }
    assert_eq!(w.rt.state.project().tables.len(), 4);
}

#[test]
fn a_table_is_exported_as_it_is_shown() {
    let (mut w, folder) = (Window::open(), Folder::new());
    w.rt.click("table-0-A1");
    w.menu("table-0-col-0", "filter:0:2");
    w.rt.update(|s, tx| s.act("export", tx));
    w.rt.frame(FRAME);
    let path = folder.file("Revenue.csv", "What was there before");
    w.rt.resolve_file_dialog(Some(path.clone())).unwrap();
    w.rt.frame(FRAME);
    assert_eq!(said(&w), "Exported Revenue.csv.");
    let text = std::fs::read_to_string(&path).unwrap();
    let rows = "Channel,Sales,Costs,Profit\nRetail,\"$3,200.00\",\"$1,650.00\",\"$1,550.00\"";
    assert_eq!(text.replace("\r\n", "\n").trim_end(), rows);
    // Nothing else is left in the folder. If it can't be written, the old file stays as it was.
    assert_eq!(std::fs::read_dir(&folder.0).unwrap().count(), 1);
    let locked = folder.0.join("missing/Revenue.csv");
    w.rt.update(|s, tx| s.act("export", tx));
    w.rt.frame(FRAME);
    w.rt.resolve_file_dialog(Some(locked)).unwrap();
    w.rt.frame(FRAME);
    let notice = "Couldn’t save the file. Check the destination.";
    assert_eq!(w.rt.state.notice, Some(notice));
    // It comes back as the same values.
    w.rt.update(|s, tx| s.import_files(&[path], None, tx));
    assert_eq!(
        w.rt.state.project().results.value(2, B2),
        Value::num(3200.0)
    );
}

pub(super) fn excel_parts(bytes: &[u8]) -> BTreeMap<String, String> {
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let small = |at: usize| u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap()) as usize;
    let end = bytes.len() - 22;
    let mut at = word(end + 16) as usize;
    let mut parts = BTreeMap::new();
    for _ in 0..small(end + 10) {
        let local = word(at + 42) as usize;
        let len = small(at + 28);
        let name = &bytes[at + 46..at + 46 + len];
        let start = local + 30 + len + small(local + 28);
        let data = &bytes[start..start + word(at + 24) as usize];
        let mut crc = !0u32;
        for b in data {
            crc ^= u32::from(*b);
            for _ in 0..8 {
                crc = (crc >> 1) ^ ((crc & 1).wrapping_neg() & 0xedb88320);
            }
        }
        assert_eq!(!crc, word(at + 16));
        let name = String::from_utf8(name.to_vec()).unwrap();
        let data = String::from_utf8(data.to_vec()).unwrap();
        assert!(parts.insert(name, data).is_none());
        at += 46 + len + small(at + 30) + small(at + 32);
    }
    assert_eq!(at, end);
    parts
}

fn excel_cell(sheet: &str, col: char, row: usize) -> &str {
    let (_, cell) = sheet.split_once(&format!("<c r=\"{col}{row}\"")).unwrap();
    cell.split_once("</c>").unwrap().0
}

fn highlighted_workbook() -> Project {
    use rules::{Rule, Test};

    let mut t = Table::new("Sales", Sheet::default());
    (t.cols, t.rows) = (20, 2_000);
    t.sheet.header = false;
    let area = Rect::new(Pos::new(0, 0), Pos::new(t.cols - 1, t.rows - 1));
    for at in area.iter() {
        t.sheet.enter(at, "8");
    }
    t.sheet.enter(Pos::new(0, 0), "=25+25");
    t.sheet.enter(Pos::new(1, 0), "50");
    t.sheet.enter(Pos::new(0, 1), "100");
    t.hidden_rows.insert(1);
    t.rules = (1..=8)
        .map(|n| Rule {
            area: [0, area.max.col, 0, area.max.row],
            test: if n == 1 { Test::Top } else { Test::More },
            values: vec![n.to_string()],
            fill: Some(if n == 1 { Tint::Green } else { Tint::Blue }),
            color: None,
            bold: false,
        })
        .collect();
    let mut plain = Table::new("Other", Sheet::default());
    plain.sheet.enter(B2, "50");
    Project::new("Report".into(), vec![t, plain])
}

#[test]
fn excel_highlighting_prepares_rules_once_and_keeps_the_first_matching_colors() {
    let mut p = highlighted_workbook();
    rules::NUMBER_READS.with(|n| n.set(0));
    let (bytes, notice) = xlsx::workbook(&p).unwrap();
    assert!(notice.contains("Highlighting was exported as colors"));
    let actual = excel_parts(&bytes);
    assert!(
        excel_cell(&actual["xl/worksheets/sheet1.xml"], 'A', 1).contains("<f>25+25</f><v>50</v>")
    );
    let t = &mut p.tables[0];
    let reads = rules::NUMBER_READS.with(|n| n.replace(0));
    assert_eq!(reads, t.rules.len());
    // The largest visible values tie. The hidden 100 must not win the top-value rule.
    t.rules.clear();
    let all = Rect::new(Pos::new(0, 0), Pos::new(t.cols - 1, t.rows - 1));
    t.sheet.restyle(all, |s| s.fill = Some(Tint::Blue));
    let top = Rect::new(Pos::new(0, 0), Pos::new(1, 0));
    t.sheet.restyle(top, |s| s.fill = Some(Tint::Green));
    p.recalculate();
    p.results.displays.set(0);
    let expected = excel_parts(&xlsx::workbook(&p).unwrap().0);
    assert_eq!(p.results.displays.get(), 0);
    for part in [
        "xl/worksheets/sheet1.xml",
        "xl/worksheets/sheet2.xml",
        "xl/styles.xml",
    ] {
        assert!(actual[part] == expected[part], "{part}");
    }
}

#[test]
#[ignore = "release timing for Excel export"]
fn timing_excel_highlighting() {
    time_excel(&highlighted_workbook(), "40,000 cells with 8 rules");
}

fn sparse_workbook() -> Project {
    let mut t = Table::new("Sparse", Sheet::default());
    (t.cols, t.rows, t.sheet.header) = (100, 2_000, false);
    t.sheet.enter(Pos::new(0, 0), "Sales");
    t.sheet.enter(B2, "123");
    t.sheet.enter(Pos::new(99, 1999), "=COUNTBLANK(A1:A1999)");
    t.hidden_rows.insert(400);
    t.heights.insert(400, 60.0);
    t.sheet.set_width(23, 175.0);
    Project::new("Report".into(), vec![t])
}

#[test]
fn excel_sparse_exports_keep_full_extent_and_live_references_without_blank_records() {
    let (bytes, _) = xlsx::workbook(&sparse_workbook()).unwrap();
    assert!(bytes.len() < 256 * 1024, "{} bytes", bytes.len());
    let parts = excel_parts(&bytes);
    let sheet = &parts["xl/worksheets/sheet1.xml"];
    assert_eq!(sheet.matches("<c ").count(), 3);
    assert!(sheet.contains("<dimension ref=\"A1:CV2000\""));
    let (copy, _) = xlsx_read::read(&bytes, "Sparse").unwrap();
    let t = &copy.tables[0];
    assert_eq!((t.cols, t.rows), (100, 2000));
    assert!(t.hidden_rows.contains(&400));
    assert_eq!(t.heights[&400], 60.0);
    assert!((t.sheet.width(23) - 175.0).abs() < 0.01);
    assert_eq!(copy.results.value(0, B2), Value::Num(123.0));
    let last = Pos::new(99, 1999);
    assert_eq!(t.sheet.input(last), "=COUNTBLANK(A1:A1999)");
    assert_eq!(copy.results.value(0, last), Value::Num(1998.0));
}

#[test]
fn excel_sparse_output_keeps_implicit_styles_merged_cells_notes_and_spills() {
    let mut t = Table::new("Layout", Sheet::default());
    (t.cols, t.banded, t.footer) = (6, true, true);
    t.sheet.enter(B2, "=SEQUENCE(3)");
    t.sheet
        .restyle(Rect::cell(Pos::new(2, 1)), |s| s.format = Format::Percent);
    t.sheet.set_note(Pos::new(3, 1), Some("Comment"));
    t.merges.add(Rect::new(Pos::new(4, 1), Pos::new(5, 1)));
    t.rules.push(rules::Rule {
        area: [0, 0, 3, 3],
        test: rules::Test::Empty,
        values: vec![],
        fill: Some(Tint::Red),
        color: None,
        bold: false,
    });
    let p = Project::new("Report".into(), vec![t]);
    let (bytes, _, _) = xlsx::export(&p, true).unwrap();
    let parts = excel_parts(&bytes);
    let sheet = &parts["xl/worksheets/sheet1.xml"];
    for at in ["A1", "C2", "D2", "E2", "F2", "A3", "A4", "A6"] {
        assert!(sheet.contains(&format!("<c r=\"{at}\"")), "{at}");
    }
    assert!(excel_cell(sheet, 'B', 4).contains("<v>3</v>"));
    assert!(parts["xl/comments1.xml"].contains("Comment"));
    assert!(!sheet.contains("<c r=\"C4\""));
}

#[test]
#[ignore = "release timing for Excel export"]
fn timing_excel_sparse() {
    let p = sparse_workbook();
    let (bytes, _) = xlsx::workbook(&p).unwrap();
    let parts = zipped::read(&bytes).unwrap();
    let sheet = std::str::from_utf8(&parts["xl/worksheets/sheet1.xml"]).unwrap();
    eprintln!(
        "Sparse export: {} bytes, {} cells",
        bytes.len(),
        sheet.matches("<c ").count()
    );
    time_excel(&p, "3 of 200,000 cells");
}

#[test]
#[ignore = "release timing for Excel export"]
fn timing_excel_many_styles() {
    use crate::engine::pattern::Pattern;
    let mut t = Table::new("Styles", Sheet::default());
    (t.cols, t.rows, t.sheet.header, t.banded) = (64, 512, false, false);
    for row in 0..t.rows {
        let pattern = Pattern::new(&format!("\"unit{}\"0", row % 128));
        for col in 0..t.cols {
            let at = Pos::new(col, row);
            t.sheet.enter(at, "1");
            t.sheet.restyle(Rect::cell(at), |s| {
                s.size = Some(6 + col as u8);
                s.format = Format::Custom(pattern);
            });
        }
    }
    let p = Project::new("Report".into(), vec![t]);
    time_excel(&p, "32,768 cells with 8,192 styles");
}

fn time_excel(p: &Project, label: &str) {
    use sha2::{Digest, Sha256};
    let warm = xlsx::workbook(p).unwrap();
    let mut times = [0.0; 20];
    for ms in &mut times {
        let start = std::time::Instant::now();
        let book = xlsx::workbook(p).unwrap();
        *ms = start.elapsed().as_secs_f64() * 1_000.0;
        assert!(book == warm);
    }
    times.sort_by(f64::total_cmp);
    eprintln!(
        "Excel export, {label}: {times:?} ms, {:x}",
        Sha256::digest(&warm.0)
    );
}

#[test]
fn excel_paint_ids_are_shared_across_sheets_and_stable_between_exports() {
    use crate::engine::{NumericControl, NumericKind};
    let tables = ["First", "Second"].map(|name| {
        let mut t = Table::new(name, Sheet::default());
        (t.cols, t.rows, t.sheet.header) = (3, 1, false);
        for (col, min) in [(0, -0.0), (1, 0.0), (2, 0.0)] {
            let at = Pos::new(col, 0);
            t.sheet.enter(at, "10");
            t.sheet.restyle(Rect::cell(at), |s| {
                s.control = Some(NumericControl::new(NumericKind::Slider, [min, 20., 1.]).unwrap());
                s.bold = col == 2;
            });
        }
        t
    });
    let p = Project::new("Report".into(), tables.into());
    let bytes = xlsx::workbook(&p).unwrap().0;
    assert!(xlsx::workbook(&p).unwrap().0 == bytes);
    let parts = excel_parts(&bytes);
    assert!(parts["xl/styles.xml"].contains("<cellXfs count=\"3\">"));
    for i in [1, 2] {
        let sheet = &parts[&format!("xl/worksheets/sheet{i}.xml")];
        for (col, id) in [('A', 1), ('B', 1), ('C', 2)] {
            assert!(excel_cell(sheet, col, 1).contains(&format!("s=\"{id}\"")));
        }
    }
}

#[test]
fn excel_export_recent_notices_count_fallbacks_without_listing_contents() {
    let (mut w, folder) = (Window::open(), Folder::new());
    w.rt.update(|s, _| {
        let mut t = Table::new("Q1 / O'Brien", Sheet::default());
        t.rows = 8;
        t.sheet.enter(Pos::new(0, 0), "=SUM(1,2)");
        for row in 1..8 {
            t.sheet.enter(Pos::new(0, row), "=COUNTUNIQUE(\"private\")");
        }
        let p = s.project_mut();
        p.tables.push(t);
        p.recalculate();
    });
    w.choose("export-excel");
    w.rt.resolve_file_dialog(Some(folder.0.join("Report.xlsx")))
        .unwrap();
    w.rt.frame(FRAME);
    w.press(Key::Escape);
    w.shortcut('k');
    w.keys("Recent Notices\n");
    let tree = w.rt.accessibility_tree();
    let notice = tree
        .nodes
        .iter()
        .find(|(_, node)| node.author_id() == Some("notice-0"))
        .unwrap()
        .1
        .label()
        .unwrap();
    assert!(notice.contains("Formulas as values: 7 (not compatible with Excel: 7)."));
    assert_eq!(notice.matches("'Q1 - O''Brien'!A").count(), 5);
    assert!(notice.contains("'Q1 - O''Brien'!A2") && notice.contains("and 2 more."));
    assert!(
        !notice.contains("!A1") && !notice.contains("private") && !notice.contains("COUNTUNIQUE")
    );
}

#[test]
fn excel_export_preserves_cells_and_cancel_or_failure_writes_nothing() {
    use crate::engine::VAlign;
    let (mut w, folder) = (Window::open(), Folder::new());
    let path = folder.file("Budget.xlsx", "Keep this");
    w.run("export-excel");
    w.rt.resolve_file_dialog(None).unwrap();
    w.rt.frame(FRAME);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "Keep this");
    w.run("export-excel");
    w.rt.resolve_file_dialog(Some(folder.0.join("missing/Budget.xlsx")))
        .unwrap();
    w.rt.frame(FRAME);
    let failure = Some("Couldn’t save the file. Check the destination.");
    assert_eq!(w.rt.state.notice, failure);
    w.rt.update(|s, _| {
        let mut t = Table::new("Q1 / Sales", Sheet::default());
        (t.cols, t.rows) = (2, 10);
        (t.header_col, t.freeze_row, t.freeze_col, t.banded) = (true, true, true, true);
        t.sheet.set_width(1, 150.0);
        t.heights.insert(1, 42.0);
        t.hidden_cols.insert(1);
        t.hidden_rows.insert(3);
        let inputs = "TRUE|FALSE|1/5/2026|9:30 AM|  =x &<\"'\n\r\t\u{1}_x0001_\u{fffe}|'=literal|''quote|=1/0|=\"=cached\"";
        for (r, input) in inputs.split('|').enumerate() {
            t.sheet.enter(Pos::new(0, r as u32 + 1), input);
        }
        let inputs = "12.5%|=COUNTUNIQUE(A2:A3)|=Missing::A1|=LET(rate,2,rate)+rate|€5|007";
        for (r, input) in inputs.split('|').enumerate() {
            t.sheet.enter(Pos::new(1, r as u32 + 1), input);
        }
        t.sheet.restyle(Rect::cell(B2), |s| {
            (s.bold, s.italic, s.underline, s.strike, s.wrap) = (true, true, true, true, true);
            (s.color, s.fill) = (Some(Tint::White), Some(Tint::Green));
            (s.size, s.align, s.valign) = (Some(20), Some(HAlign::Right), Some(VAlign::Top));
            s.format = Format::Menu(crate::engine::pattern::Pattern::new("12.5%\n25%"));
            s.decimals = Some(2);
        });
        let date = Rect::cell(Pos::new(0, 3));
        t.sheet.restyle(date, |s| s.format = Format::Menu(crate::engine::pattern::Pattern::new("1/5/2026")));
        let rule = r#"{"area":[1,1,1,1],"test":"More","values":["0"],"fill":"Black"}"#;
        t.rules.push(serde_json::from_str(rule).unwrap());
        let plain = Rect::cell(Pos::new(1, 6));
        t.sheet.restyle(plain, |s| s.format = Format::Text);
        t.sheet.set_note(B2, Some("Ask Anna"));
        let p = s.project_mut();
        p.tables.push(t);
        p.recalculate();
    });
    w.run("add-pivot");
    w.run("add-chart");
    w.rt.set_system_screen_reader(true);
    w.shortcut('k');
    w.keys("export to excel\n");
    w.rt.resolve_file_dialog(Some(path.clone())).unwrap();
    w.rt.frame(FRAME);
    let message = "Exported 4 tables to Budget.xlsx. The workbook includes hidden data, even in filtered rows and collapsed groups. Charts and text boxes aren’t included. Notes aren’t included. Highlighting was exported as colors, not rules. Some formulas were exported as values. Some pop-up menus were exported as values.";
    assert_eq!(said(&w), message);
    assert!(w.rt.take_announcements().iter().any(|(s, _)| s == message));
    assert_eq!(std::fs::read_dir(&folder.0).unwrap().count(), 1);
    let parts = excel_parts(&std::fs::read(&path).unwrap());
    let summary = &parts["xl/worksheets/sheet2.xml"];
    assert!(summary.contains("<f>SUM(&apos;Revenue&apos;!B2:B5)</f><v>12000</v>"));
    assert!(!parts["xl/worksheets/sheet4.xml"].contains("<f>"));
    assert!(parts["xl/workbook.xml"].contains("name=\"Q1 - Sales\" sheetId=\"3\" r:id=\"rId3\""));
    let sheet = &parts["xl/worksheets/sheet3.xml"];
    let expected = r##"xSplit="1" ySplit="1" topLeftCell="B2"|ht="42"|width="20" customWidth="1" hidden="1"|customHeight="1" hidden="1"|t="b"><v>1|t="b"><v>0|<c r="A4"|<c r="B2"|<v>46027</v>|_x005F_x0001_|_x0001_|_xFFFE_|&#10;&#13;&#9;|t="inlineStr"><is><t xml:space="preserve">=literal|&apos;quote|t="e"><f>1/0</f><v>#DIV/0!|t="str"><f>&quot;=cached&quot;</f><v>=cached|t="n"><v>2</v>|t="e"><v>#REF!|xml:space="preserve">  =x &amp;&lt;&quot;&apos;"##;
    for fragment in expected.split('|') {
        assert!(sheet.contains(fragment), "{fragment}");
    }
    assert!(sheet.contains("t=\"e\"><v>#NAME?"));
    let style = &parts["xl/styles.xml"];
    let expected = r##"<b val="1"/><i val="1"/><strike val="1"/><u val="single"/>|<sz val="20"/>|FF000000|FFFFFFFF|FFDFECFF|numFmtId="10"|formatCode="h:mm am/pm"|formatCode="mmm d, yyyy"|formatCode="$#,##0.00"|formatCode="&quot;€&quot;#,##0.00"|numFmtId="49"|horizontal="right" vertical="top" wrapText="1""##;
    for fragment in expected.split('|') {
        assert!(style.contains(fragment), "{fragment}");
    }
}

#[test]
fn everyday_math_exports_compatible_functions_and_caches_unsupported_inverses() {
    let mut t = Table::new("Math", Sheet::default());
    t.sheet.enter(Pos::new(0, 0), "=ASEC(2)");
    t.sheet.enter(B2, "=COMBINA(5,3)");
    let p = Project::new("Math".into(), vec![t]);
    let sheets = xlsx::sheet_names(&p.tables);
    for (formula, expected) in [
        ("=COMBINA(5,3)", "_xlfn.COMBINA(5,3)"),
        ("=PERMUTATIONA(3,2)", "_xlfn.PERMUTATIONA(3,2)"),
        ("=SEC(0)", "_xlfn.SEC(0)"),
        ("=ACOT(1)", "_xlfn.ACOT(1)"),
        ("=FACTDOUBLE(5)", "FACTDOUBLE(5)"),
        (
            "=SERIESSUM(2,0,1,SEQUENCE(3))",
            "SERIESSUM(2,0,1,_xlfn.SEQUENCE(3))",
        ),
    ] {
        assert_eq!(
            xlsx::formula(formula, &p, 0, &sheets).as_deref(),
            Some(expected)
        );
    }
    for name in ["ASEC", "ASECH", "ACSC", "ACSCH"] {
        assert_eq!(xlsx::formula(&format!("={name}(2)"), &p, 0, &sheets), None);
    }
    assert_eq!(xlsx::formula("=SEC(RADIANS(90))", &p, 0, &sheets), None);
    assert_eq!(
        xlsx::formula("=SERIESSUM(10,0,1,A1:A3)", &p, 0, &sheets).as_deref(),
        Some("SERIESSUM(10,0,1,A1:A3)")
    );
    let (bytes, notice) = xlsx::workbook(&p).unwrap();
    let parts = excel_parts(&bytes);
    let cells = &parts["xl/worksheets/sheet1.xml"];
    assert!(!excel_cell(cells, 'A', 1).contains("<f>"));
    assert!(excel_cell(cells, 'B', 2).contains("<f>_xlfn.COMBINA(5,3)</f>"));
    assert!(notice.contains("Some formulas were exported as values"));
}

#[test]
fn durations_export_as_values_without_financial_duration_formulas() {
    let mut t = Table::new("Times", Sheet::default());
    t.sheet.enter(B2, "=DURATION(0,1,2)");
    let p = Project::new("Times".into(), vec![t]);
    let sheets = xlsx::sheet_names(&p.tables);
    for formula in ["=DURATION(0,1,2)", "=DUR2HOURS(B2)", "=STRIPDURATION(B2)"] {
        assert_eq!(xlsx::formula(formula, &p, 0, &sheets), None);
    }
    assert_eq!(
        xlsx::formula("=WORKDAY.INTL(46027,1,1,B2:B3)", &p, 0, &sheets).as_deref(),
        Some("WORKDAY.INTL(46027,1,1,B2:B3)")
    );
    let (bytes, notice) = xlsx::workbook(&p).unwrap();
    let parts = excel_parts(&bytes);
    assert!(!excel_cell(&parts["xl/worksheets/sheet1.xml"], 'B', 2).contains("<f>"));
    assert!(notice.contains("Some formulas were exported as values"));
}

#[test]
fn textbetween_exports_the_calculated_field() {
    let mut t = Table::new("Orders", Sheet::default());
    t.sheet.enter(Pos::new(0, 0), "Order [Blue] ready");
    t.sheet.enter(B2, r#"=TEXTBETWEEN(A1,"[","]")"#);
    let p = Project::new("Orders".into(), vec![t]);
    assert_eq!(p.results.value(0, B2), Value::text("Blue"));
    let (bytes, notice) = xlsx::workbook(&p).unwrap();
    let parts = excel_parts(&bytes);
    assert!(!excel_cell(&parts["xl/worksheets/sheet1.xml"], 'B', 2).contains("<f>"));
    assert!(notice.contains("Some formulas were exported as values"));
    let (copy, _) = xlsx_read::read(&bytes, "Orders").unwrap();
    assert_eq!(copy.results.value(0, B2), Value::text("Blue"));
}

#[test]
fn regex_functions_export_values_not_different_excel_regex_formulas() {
    let mut t = Table::new("Orders", Sheet::default());
    t.sheet.enter(B2, r#"=REGEXEXTRACT("ID-42","ID-(\d+)")"#);
    let p = Project::new("Orders".into(), vec![t]);
    assert_eq!(p.results.value(0, B2), Value::text("42"));
    let names = xlsx::sheet_names(&p.tables);
    for formula in [
        r#"=REGEXMATCH("ID-42","ID-\d+")"#,
        r#"=REGEXEXTRACT("ID-42","ID-(\d+)")"#,
        r#"=REGEXREPLACE("ID-42","\d+","xx")"#,
    ] {
        assert_eq!(xlsx::formula(formula, &p, 0, &names), None);
    }
    let (bytes, notice) = xlsx::workbook(&p).unwrap();
    let parts = excel_parts(&bytes);
    assert!(!excel_cell(&parts["xl/worksheets/sheet1.xml"], 'B', 2).contains("<f>"));
    assert!(notice.contains("Some formulas were exported as values"));
}

#[test]
fn excel_sheet_names_and_formula_tokens_follow_excel_rules() {
    let titles = "Revenue|Q1 / Sales|revenue|'[ ]:*?/\\'||A very long sheet name that must be shortened|A VERY LONG SHEET NAME THAT MUST BE SHORTENED|Bob's Q1|😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀";
    let new = |n| Table::new(n, Sheet::default());
    let p = Project::new("Test".into(), titles.split('|').map(new).collect());
    let sheets = xlsx::sheet_names(&p.tables);
    let expected = "Revenue|Q1 - Sales|revenue 2|- ------|Table|A very long sheet name that mus|A VERY LONG SHEET NAME THAT M 2|Bob's Q1|😀😀😀😀😀😀😀😀😀😀😀😀😀😀😀";
    assert_eq!(sheets.join("|"), expected);
    let cases = "=sum(Revenue::$B$2:B5;B2)\tSUM('Revenue'!$B$2:B5,B2)\n\
        =\"Revenue::B2\"&'Q1 / Sales'::B2\t\"Revenue::B2\"&'Q1 - Sales'!B2\n\
        =pow(B2;2)×3\tPOWER(B2,2)*3\n\
        =LET(rate;2;LET(rate;rate+1;rate*B2))\t_xlfn.LET(_xlpm.rate,2,_xlfn.LET(_xlpm.rate,_xlpm.rate+1,_xlpm.rate*B2))\n\
        =SUM(Revenue::B:B)\tSUM('Revenue'!B1:B6)\n\
        =SUM('Bob''s Q1'::B2)\tSUM('Bob''s Q1'!B2)\n\
        =IFS(TRUE,1)+SWITCH(1,1,2)+XLOOKUP(A1,A2:A3,B2:B3)+LEN(TEXTJOIN(\"-\",TRUE,CONCAT(A1,B1)))\t_xlfn.IFS(TRUE,1)+_xlfn.SWITCH(1,1,2)+_xlfn.XLOOKUP(A1,A2:A3,B2:B3)+LEN(_xlfn.TEXTJOIN(\"-\",TRUE,_xlfn.CONCAT(A1,B1)))\n        =ROUND(2.6)\tROUND(2.6,0)\n=ROUNDUP(2.6)\tROUNDUP(2.6,0)\n=ROUNDDOWN(2.6)\tROUNDDOWN(2.6,0)\n=CEILING(2.6)\tCEILING(2.6,1)\n=FLOOR(2.6)\tFLOOR(2.6,1)\n=CONCATENATE(A2:A3)\t_xlfn.CONCAT(A2:A3)\n=SUM($B:$B)\tSUM($B$1:$B$6)\n=A2:A3+1\tA2:A3+1\n=SUM(INDEX(A1:B3,0,1))\tSUM(INDEX(A1:B3,0,1))\n=XMATCH(2,SEQUENCE(3))\t_xlfn.XMATCH(2,_xlfn.SEQUENCE(3))\n=TRUE()=FALSE()\tTRUE()=FALSE()";
    for line in cases.lines() {
        let (input, expected) = line.trim_start().split_once('\t').unwrap();
        let result = xlsx::formula(input, &p, 1, &sheets);
        assert_eq!(result.as_deref(), Some(expected), "{input}");
    }
    for input in r#"=Unknown(A1)|=Missing::A1|=COUNTUNIQUE(A1:A3)|=SUM(A1,tax)|=A1+|=SEARCH("?",A2)|=COUNT(TRUE,"1")|=SQRT(A2:A3)|=ROUND()|=ROUND(1,2,3)|=IFS(TRUE,1,FALSE)|=XMATCH(1,A1:A3,0,2)|=LAMBDA(x,x*2)(5)|=SUM(MAP(A1:A3,LAMBDA(x,x*2)))|=SUM(XMATCH(SEQUENCE(3),A2:A4))"#.split('|') {
        assert_eq!(xlsx::formula(input, &p, 1, &sheets), None, "{input}");
    }
    let formula = |input: &str| xlsx::formula(input, &p, 1, &sheets);
    let sum = |n| format!("=SUM({})", vec!["1"; n].join(","));
    assert!(formula(&sum(255)).is_some() && formula(&sum(256)).is_none());
    let long = format!(
        "=CONCAT(\"{}\",{})",
        "x".repeat(5200),
        vec!["IFS(TRUE,1)"; 200].join(",")
    );
    assert!(long.len() < 8192 && formula(&long).is_none());
}

#[test]
fn dynamic_references_export_as_values_without_rewriting_address_text() {
    let mut t = Table::new("Revenue", Sheet::default());
    t.sheet.enter(B2, "12");
    t.sheet.enter(Pos::new(2, 1), "=INDIRECT(\"Revenue::B2\")");
    let p = Project::new("Test".into(), vec![t]);
    let parts = excel_parts(&xlsx::workbook(&p).unwrap().0);
    let cell = excel_cell(&parts["xl/worksheets/sheet1.xml"], 'C', 2);
    assert!(!cell.contains("<f>"));
    assert!(cell.contains("12</v>"));
}

#[test]
fn fx7_hidden_zero_durations_keep_all_hours_in_editing_and_excel() {
    let pattern = crate::engine::pattern::Pattern::new(r#"[=0]"";[h]:mm"#);
    let mut t = Table::new("Hours", Sheet::default());
    t.sheet.enter(Pos::new(0, 0), "1.5");
    t.sheet.restyle(Rect::cell(Pos::new(0, 0)), |style| {
        style.format = Format::Custom(pattern)
    });
    assert_eq!(
        crate::engine::value::editable("1.5", Format::Custom(pattern)),
        "36:00"
    );
    let p = Project::new("Test".into(), vec![t]);
    let parts = excel_parts(&xlsx::workbook(&p).unwrap().0);
    assert!(excel_cell(&parts["xl/worksheets/sheet1.xml"], 'A', 1).contains("1.5</v>"));
}

#[test]
fn ordinary_excel_functions_remain_formulas_in_the_workbook() {
    let formulas = r#"=COUNTIF(A1:A4,2)|=SUMIF(A1:A4,2,B1:B4)|=SUMIFS(B1:B4,A1:A4,2)|=AVERAGEIF(A1:A4,2,B1:B4)|=AVERAGEIFS(B1:B4,A1:A4,2)|=VLOOKUP(2,A1:B4,2,FALSE)|=HLOOKUP(10,A1:C2,2,FALSE)|=LOOKUP(2,A1:A4,B1:B4)|=MATCH(2,A1:A4,0)|=MEDIAN(A1:A4)|=MODE(A1:A4)|=INT(2.6)|=TRIM(" a  b ")|=VALUE("2")|=TEXT(1.25,"0.00")|=MROUND(7,2)|=DATEVALUE("2026-01-05")|=DATEDIF(46027,46057,"D")|=YEARFRAC(46027,46392,3)|=IRR(C1:C4)|=RATE(12,-100,1000)|=CONVERT(1,"m","ft")|=MAXIFS(B1:B4,A1:A4,2)|=MINIFS(B1:B4,A1:A4,2)|=SEARCH("a","cat")|=COUNT(1+1)|=INDEX(A1:A4,2)"#;
    let mut t = Table::new("Ordinary", Sheet::default());
    (t.cols, t.rows) = (6, 200);
    let data = "1|10|-100\n2|20|50\n2|30|60\n4|40|10\n?|cat|0\n||\n1/5/2026||\n6:00 PM||\n0||\n=SUM(A1:A4)||\n=COUNTUNIQUE(C1:C4)||\n=sum(A1:A4)||\n=A13||\n=\"\"|10|\nPaid|20|\n450|10|\n'0450|20|\nPaid|10|\n|20|";
    for (r, row) in data.lines().enumerate() {
        for (c, input) in row.split('|').enumerate() {
            t.sheet.enter(Pos::new(c as u32, r as u32), input);
        }
    }
    let live = r#"=SUMIFS(B1:B4,A1:A4,2,C1:C4,50)|=COUNTIFS(A1:A4,2,C1:C4,50)|=AVERAGEIFS(B1:B4,A1:A4,2,C1:C4,50)|=MAXIFS(B1:B4,A1:A4,2,C1:C4,50)|=MINIFS(B1:B4,A1:A4,2,C1:C4,50)|=LET(items,B1:B4,SUM(items))|=NETWORKDAYS(46027,46057,B1:B4)|=SUM(LET(items,B1:B4,items))|=XLOOKUP(2,A1:A4,B1:B4,"",0,-1)|=XMATCH(2,A1:A4,0,-1)|=TIMEVALUE("6:00 PM")|=FORMULATEXT(A10)|=COUNTIFS(A1:A4,"",C1:C4,60)|=IFERROR(INDEX(B1:B4,MATCH(99,A1:A4,0)),0)|=FORMULATEXT(A10:A11)|=COUNTIF(A14:A15,"*")|=COUNTIF(A14:A15,"")|=COUNTIFS(A14:A15,"")|=SUMIF(A14:A15,"",B14:B15)|=SUMIFS(B14:B15,A14:A15,"")|=COUNTIF(A16:A17,">100")|=SUMIF(A18:A200,"",B18:B200)|=MONTH(A7)|=IF(ISBLANK(A6),"",MONTH(A6))|=IF(ISBLANK(A6),"",TEXT(A6,"mmmm"))|=TEXT(A6,"0.00")|=TEXT(A6,"h:mm")|=TEXT(A7,"mmmm")|=TEXT(A6,"dddd")|=TEXT(A6,"mmm d;;")|=TEXT(A6,"ddd h:mm")|=TEXT(A6,"""Day:"" dddd")|=COUNTIF(A1:A200,"")|=COUNTIFS(A1:A200,"")|=XLOOKUP(2,A1:A4,B1:C4)|=INDEX(A1:B4,A9,1)|=LET(items,B1:B4,items)+1|=IFERROR(INDEX(A1:B1,,2),0)|=TRUE()"#;
    let values = r#"=SEARCH(A5,B5)|=DATEVALUE(A7)|=COUNTIFS(A1:A4,A6)|=CEILING(2.6,-2)|=FLOOR(-2.6,-2)|=LET(needle,A5,SEARCH(needle,B5))|=hIsToRy::B2|=IFERROR(hIsToRy::B2,42)|=A13|=TIMEVALUE(A8)|=IFERROR(SUMIFS(B1:B5,A1:A4,2),0)|=FORMULATEXT(A11)|=FORMULATEXT(A12)|=COUNTIF(A1:A200,"=")|=COUNTIF(A14:A15,"<>")|=COUNTIF(A14:A15,"=")|=FORMULATEXT(A13)|=SUMIF(A16:A17,450,B16:B17)|=COUNTIF(A16:A17,450)|=MONTH(A6)|=YEAR(A9)|=DAY(A6)|=TEXT(A6,"mmmm")|=IF(TRUE,"",MONTH(A6,A9))|=IF(TRUE,"",MONTH(A1:A4))|=TEXT(A6,"mmm hh:mm")"#;
    let cases: Vec<_> = formulas
        .split('|')
        .chain(live.split('|'))
        .map(|s| (s, !s.starts_with("=FORMULATEXT(")))
        .chain(values.split('|').map(|s| (s, false)))
        .collect();
    for (r, (input, _)) in cases.iter().enumerate() {
        t.sheet.enter(Pos::new(3, r as u32), input);
    }

    let mut broken = Table::new("hIsToRy", Sheet::default());
    broken.failed = true;
    broken.sheet.enter(Pos::new(0, 0), "Pivot unavailable");
    broken.sheet.enter(B2, "=NA()");
    let mut p = Project::new("Test".into(), vec![t, broken]);
    let (bytes, notice) = xlsx::workbook(&p).unwrap();
    let parts = excel_parts(&bytes);
    assert!(parts["xl/workbook.xml"].contains("name=\"hIsToRy 2\""));
    let sheet = &parts["xl/worksheets/sheet1.xml"];
    assert!(notice.contains("Some formulas were exported as values"));
    let mut missed = vec![];
    for (r, (input, live)) in cases.iter().enumerate() {
        let cell = excel_cell(sheet, 'D', r + 1);
        if cell.contains("<f") != *live {
            missed.push(*input);
        }
    }
    for case in "=DATEVALUE(A7)\t46027|=IFERROR(hIsToRy::B2,42)\t42|=TEXT(A6,\"mmmm\")\tDecember|=A13\t#VALUE!".split('|') {
        let (input, value) = case.split_once('\t').unwrap();
        let r = cases.iter().position(|(f, _)| *f == input).unwrap();
        assert!(excel_cell(sheet, 'D', r + 1).contains(value), "{input}");
    }
    assert!(!parts["xl/worksheets/sheet2.xml"].contains("#N/A"));
    p.tables.pop();
    p.tables[0]
        .sheet
        .enter(Pos::new(0, 199), r#"=SUMIF(E1:E4,"",B1:B4)"#);
    p.recalculate();
    let parts = excel_parts(&xlsx::workbook(&p).unwrap().0);
    let cell = excel_cell(&parts["xl/worksheets/sheet1.xml"], 'A', 200);
    let clipped_total = cell.contains("<f>") || !cell.contains("0</v>");
    assert!(
        missed.is_empty() && !clipped_total,
        "{missed:?}; clipped total: {clipped_total}"
    );
}

/// What a workbook has in the first table, once `formula` is in B2.
#[cfg(test)]
fn excel_with(formula: &str) -> (Project, BTreeMap<String, String>) {
    let mut t = Table::new("List", Sheet::default());
    (t.cols, t.rows) = (4, 12);
    t.sheet.header = false;
    for (r, row) in ["3|x|10", "1|y|20", "3||30", "2|z|"].iter().enumerate() {
        for (c, input) in ["A", "C", "D"].iter().zip(row.split('|')) {
            let c = u32::from(c.as_bytes()[0] - b'A');
            t.sheet.enter(Pos::new(c, r as u32), input);
        }
    }
    t.sheet.enter(B2, formula);
    let p = Project::new("Lists".into(), vec![t]);
    let parts = excel_parts(&xlsx::workbook(&p).unwrap().0);
    (p, parts)
}

#[test]
fn excel_results_that_fill_cells_stay_formulas_that_fill_them() {
    for (input, written, area, last) in [
        ("=SORT(A1:A4)", "_xlfn._xlws.SORT(A1:A4)", "B2:B5", "3"),
        (
            "=SORT(A1:A4,1,FALSE)",
            "_xlfn._xlws.SORT(A1:A4,1,-1)",
            "B2:B5",
            "1",
        ),
        ("=UNIQUE(A1:A4)", "_xlfn.UNIQUE(A1:A4)", "B2:B4", "2"),
        (
            "=FILTER(C1:C4,A1:A4<3)",
            "_xlfn._xlws.FILTER(C1:C4,A1:A4&lt;3)",
            "B2:B3",
            "z",
        ),
        (
            "=SEQUENCE(3)*A1:A3",
            "_xlfn.SEQUENCE(3)*A1:A3",
            "B2:B4",
            "9",
        ),
        (
            "=LET(top,A1:A3,top*2)",
            "_xlfn.LET(_xlpm.top,A1:A3,_xlpm.top*2)",
            "B2:B4",
            "6",
        ),
        ("=INDEX(C1:D2,0,2)", "INDEX(C1:D2,0,2)", "B2:B3", "20"),
        // Signs only matter where two texts differ.
        (
            "=SORT(C1:C2&\"+\"&D1:D2)",
            "_xlfn._xlws.SORT(C1:C2&amp;&quot;+&quot;&amp;D1:D2)",
            "B2:B3",
            "y+20",
        ),
        (
            "=SORT(VSTACK(\"Newark\",\"New York\"))",
            "_xlfn._xlws.SORT(_xlfn.VSTACK(&quot;Newark&quot;,&quot;New York&quot;))",
            "B2:B3",
            "Newark",
        ),
        // One result of several cells.
        ("=SUM(A1:A3*D1:D3)", "SUM(A1:A3*D1:D3)", "B2", "140"),
        (
            "=SUMPRODUCT((A1:A4=3)*D1:D4)",
            "SUMPRODUCT((A1:A4=3)*D1:D4)",
            "B2",
            "40",
        ),
        (
            "=SUM(FILTER(D1:D4,A1:A4<3))",
            "SUM(_xlfn._xlws.FILTER(D1:D4,A1:A4&lt;3))",
            "B2",
            "20",
        ),
        (
            "=ROWS(TAKE(A1:A4,-2))",
            "ROWS(_xlfn.TAKE(A1:A4,-2))",
            "B2",
            "2",
        ),
        // These refer to cells, as a range does.
        (
            "=COUNTIF(INDEX(C1:D4,0,2),\">5\")",
            "COUNTIF(INDEX(C1:D4,0,2),&quot;&gt;5&quot;)",
            "B2",
            "3",
        ),
        (
            "=COUNTIF(IF(TRUE,A1:A4),3)",
            "COUNTIF(IF(TRUE,A1:A4),3)",
            "B2",
            "2",
        ),
        (
            "=AVERAGE(INDEX(C1:D4,0,2))",
            "AVERAGE(INDEX(C1:D4,0,2))",
            "B2",
            "20",
        ),
        ("=SUM(INDEX(C1:D4,2,))", "SUM(INDEX(C1:D4,2,))", "B2", "20"),
    ] {
        let (p, parts) = excel_with(input);
        let sheet = &parts["xl/worksheets/sheet1.xml"];
        let cell = excel_cell(sheet, 'B', 2);
        let formula = format!("<f t=\"array\" ref=\"{area}\">{written}</f>");
        assert!(
            cell.contains(&formula) && cell.contains(" cm=\"1\""),
            "{input}: {cell}"
        );
        let end = p.results.area(0, B2).max;
        let filled = excel_cell(sheet, (b'A' + end.col as u8) as char, end.row as usize + 1);
        assert!(
            filled.contains(&format!("<v>{last}</v>")),
            "{input}: {filled}"
        );
        assert!(filled.contains("<f") == (end == B2) && !filled.contains("inlineStr"));
        // The mark needs its explanation, or Excel shows the formula for one cell only.
        assert!(parts["xl/metadata.xml"].contains("fDynamic=\"1\""));
        assert!(parts["xl/_rels/workbook.xml.rels"].contains("Target=\"metadata.xml\""));
        assert!(parts["[Content_Types].xml"].contains("/xl/metadata.xml"));
    }
    let (_, parts) = excel_with("=SUM(A1:A4)");
    assert!(excel_cell(&parts["xl/worksheets/sheet1.xml"], 'B', 2).contains("<f>SUM(A1:A4)</f>"));
    assert!(!parts.contains_key("xl/metadata.xml"));
}

#[test]
fn excel_gets_values_for_lists_that_it_would_refuse_or_fill_differently() {
    for (input, value) in [
        // Cells are needed here. Excel would call the file damaged.
        ("=COUNTIF(SORT(A1:A4),3)", "2"),
        ("=SUMIF(A1:A4*1,3,D1:D4)", "40"),
        ("=COUNTBLANK(UNIQUE(A1:A4))", "0"),
        ("=RANK(3,A1:A4*1)", "1"),
        ("=COUNTIF(IFERROR(A1:A4,0),3)", "2"),
        ("=SUMIF(IFNA(A1:A4,0),3,D1:D4)", "40"),
        ("=LET(r,IFERROR(A1:A4,0),COUNTIF(r,3))", "2"),
        ("=COUNTIF(CHOOSE(1,IFNA(A1:A4,0),A1:A4),3)", "2"),
        // Excel puts signs and spaces elsewhere.
        ("=SORT(VSTACK(\"ann.lee\",\"ann+news\"))", "ann+news"),
        ("=SORT(VSTACK(\"Room1\",\"Room 2\"))", "Room 2"),
        // It has more rows than the table here.
        ("=SEQUENCE(20)", "#VALUE!"),
        // Without what it needs.
        ("=SORT()", "#VALUE!"),
        // Blank cells would be zeros.
        ("=UNIQUE(C1:C4)", "x"),
        ("=COUNTA(UNIQUE(C1:C4))", "3"),
        // Excel has no such form, or combines lists of different sizes.
        ("=SORT(A1:A4,D1:D4,TRUE)", "3"),
        ("=A1:A4+A1:B1", "#VALUE!"),
        ("=FILTER(A1:A4,A1:A4>9)", "#N/A"),
    ] {
        let (_, parts) = excel_with(input);
        let cell = excel_cell(&parts["xl/worksheets/sheet1.xml"], 'B', 2);
        assert!(
            !cell.contains("<f") && cell.contains(value),
            "{input}: {cell}"
        );
        assert!(!parts.contains_key("xl/metadata.xml"));
    }
    // What is in the way stays in the way. Excel only knows its older errors in files.
    let (mut p, _) = excel_with("=SEQUENCE(3)");
    p.tables[0].sheet.enter(Pos::new(1, 2), "taken");
    p.recalculate();
    let parts = excel_parts(&xlsx::workbook(&p).unwrap().0);
    let sheet = &parts["xl/worksheets/sheet1.xml"];
    let cell = excel_cell(sheet, 'B', 2);
    assert!(
        cell.contains("ref=\"B2\"") && cell.contains("<v>#VALUE!</v>"),
        "{cell}"
    );
    assert!(excel_cell(sheet, 'B', 3).contains("taken"));
}

#[test]
fn excel_names_every_function_as_excel_does() {
    // Newer functions have a mark in files, and older ones must not.
    let old = "ABS|NETWORKDAYS.INTL|WORKDAY.INTL|SUMIFS|IFERROR|HYPGEOMDIST";
    let new = "TEXTSPLIT|HSTACK|VSTACK|TOCOL|TOROW|WRAPROWS|WRAPCOLS|TAKE|DROP|CHOOSECOLS|CHOOSEROWS|EXPAND|SORTBY|UNIQUE|SEQUENCE|XLOOKUP|TEXTBEFORE|TEXTAFTER|NORM.S.DIST|CEILING.MATH|IFS";
    let name = |name: &str| super::super::xlsx_formulas::function(name).unwrap();
    assert!(old.split('|').all(|n| name(n) == n));
    assert!(new.split('|').all(|n| name(n) == format!("_xlfn.{n}")));
    assert!(
        ["SORT", "FILTER"]
            .iter()
            .all(|n| name(n) == format!("_xlfn._xlws.{n}"))
    );
}

#[test]
fn excel_files_with_results_that_fill_cells_open_as_they_were() {
    for input in [
        "=SORT(A1:A4)",
        "=UNIQUE(A1:A4)",
        "=FILTER(C1:C4,A1:A4<3)",
        "=DROP(A1:A4,1)",
        "=LET(top,A1:A3,top*2)",
        "=SUM(A1:A3*D1:D3)",
        "=IF(TRUE(),A1:A3)",
    ] {
        let (before, _) = excel_with(input);
        let (p, skipped) = xlsx_read::read(&xlsx::workbook(&before).unwrap().0, "Again").unwrap();
        assert_eq!((skipped.saved, p.tables[0].sheet.input(B2)), (0, input));
        assert_eq!(p.results.area(0, B2), before.results.area(0, B2), "{input}");
        for at in before.results.area(0, B2).iter() {
            assert_eq!(
                p.results.value(0, at),
                before.results.value(0, at),
                "{input} {at}"
            );
            assert!(at == B2 || p.tables[0].sheet.input(at).is_empty());
        }
    }
    // Saved values that don't fit the formula win, and all of them stay.
    let (before, _) = excel_with("=SORT(A1:A4)");
    let mut parts = zipped::read(&xlsx::workbook(&before).unwrap().0).unwrap();
    let sheet = parts.get_mut("xl/worksheets/sheet1.xml").unwrap();
    let text = String::from_utf8(sheet.clone()).unwrap();
    let at = text.find("<c r=\"B4\"").unwrap();
    let changed = text[at..].replacen("<v>3</v>", "<v>7</v>", 1);
    *sheet = (text[..at].to_owned() + &changed).into_bytes();
    let parts = parts
        .into_iter()
        .map(|(name, part)| (name, String::from_utf8(part).unwrap()));
    let (p, skipped) = xlsx_read::read(&xlsx::zip(parts.collect()).unwrap(), "Again").unwrap();
    let inputs = |r| p.tables[0].sheet.input(Pos::new(1, r)).to_owned();
    assert_eq!(
        (skipped.saved, [1, 2, 3, 4].map(inputs)),
        (1, ["1", "2", "7", "3"].map(String::from))
    );
}

#[test]
fn what_uses_a_list_that_only_excel_calculates_stays_a_formula() {
    let (mut p, _) = excel_with("=SORT(A1:A4)");
    for r in 0..4 {
        let formula = format!("=SUMIF(A1:A4,B{},D1:D4)", r + 2);
        p.tables[0].sheet.enter(Pos::new(0, r + 6), &formula);
    }
    p.recalculate();
    let bytes = xlsx::workbook(&p).unwrap().0;
    let read = |old: &str, new: &str| {
        let parts = excel_parts(&bytes).into_iter().map(|(name, part)| {
            assert!(name != "xl/worksheets/sheet1.xml" || part.contains(old));
            let part = part.replacen(old, new, 1);
            (name, part)
        });
        let (p, skipped) = xlsx_read::read(&xlsx::zip(parts.collect()).unwrap(), "Again").unwrap();
        let t = &p.tables[0];
        let inputs = |col: u32, rows: std::ops::Range<u32>| {
            let inputs = rows.map(|r| t.sheet.input(Pos::new(col, r)).to_owned());
            inputs.collect::<Vec<_>>().join(" ")
        };
        let sums: Vec<_> = (6..10)
            .map(|r| p.results.display(0, Pos::new(0, r)))
            .collect();
        let merged = t.merges.iter().count();
        (
            skipped.saved,
            inputs(1, 1..5),
            inputs(0, 6..10),
            sums.join(" "),
            merged,
        )
    };
    let kept = "=SUMIF(A1:A4,B2,D1:D4) =SUMIF(A1:A4,B3,D1:D4) =SUMIF(A1:A4,B4,D1:D4) =SUMIF(A1:A4,B5,D1:D4)";
    let expected = |merged| {
        let [list, kept, sums] = ["1 2 3 3", kept, "20 0 40 40"].map(String::from);
        (1, list, kept, sums, merged)
    };
    assert_eq!(read("SORT(A1:A4)", "SORT(Sales[Region])"), expected(0));
    // A damaged file can say that a result fills all of the sheet.
    assert_eq!(read("ref=\"B2:B5\"", "ref=\"A1:XFD1048576\""), expected(0));
    // What it leaves behind never hides under merged cells.
    let merge = "</sheetData><mergeCells count=\"1\"><mergeCell ref=\"B4:B5\"/></mergeCells>";
    assert_eq!(read("</sheetData>", merge), expected(0));
}

#[test]
fn excel_menu_round_trip_keeps_blank_choices_and_dependent_counts_live() {
    let (mut w, folder) = (Window::open(), Folder::new());
    let i = w.with_table(
        "Tasks",
        &[
            ["Item", "Status", "Finished"],
            ["Tea", "Open", "=COUNTIF(B2:B5,\"Done\")"],
            ["Milk", "Pending", ""],
            ["Sugar", "", ""],
            ["Cake", "Done", ""],
        ],
    );
    w.go(i, 1, 1);
    w.drag(w.at("table-2-B2"), w.at("table-2-B5"));
    w.choose("choices");
    w.go(i, 1, 1);
    w.press(Key::Text(" ".into()));
    w.pick("Done");
    let path = folder.0.join("Tasks.xlsx");
    w.choose("export-excel");
    w.rt.resolve_file_dialog(Some(path.clone())).unwrap();
    w.rt.frame(FRAME);
    assert!(!said(&w).contains("pop-up"));
    let parts = excel_parts(&std::fs::read(&path).unwrap());
    let sheet = &parts["xl/worksheets/sheet3.xml"];
    assert!(sheet.contains("<dataValidations count=\"1\">"));
    assert!(sheet.contains("showErrorMessage=\"0\" sqref=\"B2:B5\""));
    assert!(sheet.contains("<formula1>\"Open,Pending,Done\"</formula1>"));
    w.choose("open");
    w.rt.resolve_file_dialog_files(Some(vec![path])).unwrap();
    w.rt.frame(FRAME);
    w.wait_excel();
    let p = w.rt.state.project();
    let count = Pos::new(2, 1);
    assert_eq!(p.results.value(i, count), Value::num(2.0));
    assert_eq!(p.results.value(i, Pos::new(1, 3)), Value::Empty);
    w.go(i, 1, 1);
    w.press(Key::Text(" ".into()));
    w.pick("Pending");
    assert_eq!(
        w.rt.state.project().results.value(i, count),
        Value::num(1.0)
    );
    w.go(i, 1, 3);
    w.keys("Other\n");
    assert_eq!(w.reads(i, "B4"), "Other");
}

#[test]
fn excel_menus_do_not_split_commas_retype_values_or_truncate_lists() {
    use crate::engine::pattern::Pattern;
    let mut t = Table::new("Pending", Sheet::default());
    let long = "x".repeat(254);
    let exact = "x".repeat(253);
    for (r, list) in ["A,B\nC", "007\n008", "1/5/2026\nToday", &long, &exact]
        .into_iter()
        .enumerate()
    {
        let at = Pos::new(0, r as u32);
        t.sheet.enter(at, "Test");
        t.sheet.restyle(Rect::cell(at), |s| {
            s.format = Format::Menu(Pattern::new(list))
        });
    }
    let (bytes, notice) = xlsx::workbook(&Project::new("Lists".into(), vec![t])).unwrap();
    assert!(notice.contains("pop-up menus"));
    let parts = excel_parts(&bytes);
    let sheet = &parts["xl/worksheets/sheet1.xml"];
    assert!(sheet.contains("<dataValidations count=\"1\">"));
    assert!(sheet.contains(&format!("sqref=\"A5\"><formula1>\"{exact}\"</formula1>")));
    assert_eq!(sheet.matches(">Test</t>").count(), 5);
}

#[test]
fn excel_borders_keep_the_latest_edge_and_reopen_for_editing() {
    use crate::engine::borders::Line;
    let (mut w, folder) = (Window::open(), Folder::new());
    w.rt.click("table-0-B2");
    w.choose("border:right");
    w.choose("border:line:Thick");
    w.choose("border:color:Blue");
    w.rt.click("table-0-C2");
    w.choose("border:left");
    w.choose("border:line:Dashed");
    for key in ["table-0-B6", "table-0-C6"] {
        w.rt.click(key);
        w.choose("border:top");
    }
    let (bytes, notice) = xlsx::workbook(w.rt.state.project()).unwrap();
    assert!(!notice.contains("borders"));
    let parts = excel_parts(&bytes);
    let styles = &parts["xl/styles.xml"];
    assert!(styles.contains("applyBorder=\"1\""));
    assert!(styles.contains("<right style=\"thick\"><color rgb=\"FF0A62D0\"/>"));
    assert_eq!(styles.matches("<top style=\"dashed\"").count(), 1);
    let path = folder.0.join("Invoice.xlsx");
    std::fs::write(&path, bytes).unwrap();
    w.run("open");
    w.rt.resolve_file_dialog_files(Some(vec![path])).unwrap();
    w.rt.frame(FRAME);
    w.wait_excel();
    let edge = |w: &Window| {
        let t = &w.rt.state.project().tables[0];
        borders::resolved(t, B2, &borders::neighbors(t))[1].unwrap()
    };
    assert_eq!((edge(&w).line, edge(&w).color), (Line::Thick, Tint::Blue));
    let t = &w.rt.state.project().tables[0];
    assert_eq!(
        t.sheet.style(Pos::new(1, 5)).borders[0].unwrap().line,
        Line::Dashed
    );
    assert_eq!(t.sheet.input(Pos::new(1, 5)), "=SUM(B2:B5)");
    w.rt.click("table-0-C2");
    w.choose("border:none");
    let (cleared, _) = xlsx::workbook(w.rt.state.project()).unwrap();
    let (again, _) = xlsx_read::read(&cleared, "Back").unwrap();
    let t = &again.tables[0];
    assert!(borders::resolved(t, B2, &borders::neighbors(t))[1].is_none());
    w.shortcut('z');
    assert_eq!(edge(&w).line, Line::Thick);
}

#[test]
fn excel_borders_keep_a_line_on_a_row_filled_by_another_cell() {
    use crate::engine::borders::{Border, Line};
    let mut t = Table::new("Cities", Sheet::default());
    (t.cols, t.rows) = (1, 2);
    t.sheet.header = false;
    t.sheet
        .enter(Pos::new(0, 0), "=SORT(VSTACK(\"Newark\",\"New York\"))");
    let at = Pos::new(0, 1);
    t.sheet.restyle(Rect::cell(at), |s| {
        s.borders[2] = Some(Border {
            line: Line::Thin,
            color: Tint::Gray,
            order: 1,
        });
    });
    let p = Project::new("Cities".into(), vec![t]);
    let bytes = xlsx::workbook(&p).unwrap().0;
    let (q, report) = xlsx_read::read(&bytes, "Back").unwrap();
    assert!(report.details().is_empty());
    assert_eq!(q.results.value(0, at), p.results.value(0, at));
    assert!(q.tables[0].sheet.input(at).is_empty());
    assert_eq!(
        q.tables[0].sheet.style(at).borders[2].unwrap().line,
        Line::Thin
    );
}

#[test]
fn excel_borders_leave_separators_empty_and_report_hidden_and_merged_cells() {
    use crate::engine::borders::{Border, Line};
    let mut t = Table::new("Invoice", Sheet::default());
    (t.cols, t.rows) = (4, 4);
    t.sheet.header = false;
    t.sheet.enter(Pos::new(0, 0), "Paper");
    t.sheet.enter(Pos::new(2, 0), "Tax");
    t.sheet.enter(Pos::new(0, 1), "Hidden");
    t.sheet.enter(Pos::new(2, 3), "Total");
    t.merge(Rect::new(Pos::new(2, 3), Pos::new(3, 3)));
    t.hidden_rows.insert(1);
    let border = Border {
        line: Line::Thin,
        color: Tint::Gray,
        order: 1,
    };
    for at in [
        Pos::new(0, 0),
        Pos::new(1, 0),
        Pos::new(0, 1),
        Pos::new(2, 3),
    ] {
        t.sheet
            .restyle(Rect::cell(at), |s| s.borders[1] = Some(border));
    }
    let p = Project::new("Invoice".into(), vec![t]);
    let (bytes, notice) = xlsx::workbook(&p).unwrap();
    assert!(notice.contains("hidden or merged cells"));
    let (q, report) = xlsx_read::read(&bytes, "Back").unwrap();
    assert!(report.details().contains("empty lines"));
    assert_eq!(q.tables.len(), 3);
    assert_eq!(q.tables[0].cols, 1);
    assert!(q.tables[0].sheet.style(Pos::new(0, 0)).borders[1].is_some());
}

#[test]
fn excel_export_warns_when_escaped_worksheet_xml_will_not_reopen() {
    let mut t = Table::new("Rates / Q1", Sheet::default());
    (t.cols, t.rows) = (1, 420);
    let cell = crate::engine::Cell {
        input: "&".repeat(8192).into(),
        ..Default::default()
    };
    for row in 0..t.rows {
        t.sheet.put(Pos::new(0, row), cell.clone());
    }
    let mut p = Project::new("Rates".into(), vec![t]);
    let (bytes, notice) = xlsx::workbook(&p).unwrap();
    assert!(bytes.len() < zipped::MAX_BYTES);
    assert!(notice.contains("Rates - Q1") && notice.contains("16 MiB"));
    assert_eq!(notice.matches("can’t reopen").count(), 1);
    assert!(zipped::read(&bytes).is_err());
    assert_eq!(p.tables[0].sheet.input(Pos::new(0, 419)), &*cell.input);
    p.tables[0]
        .sheet
        .clear(Rect::new(Pos::new(0, 1), Pos::new(0, 419)));
    p.recalculate();
    let (bytes, notice) = xlsx::workbook(&p).unwrap();
    assert!(notice.is_empty());
    let (copy, _) = xlsx_read::read(&bytes, "Rates").unwrap();
    assert_eq!(copy.tables[0].sheet.input(Pos::new(0, 0)), &*cell.input);
}

#[test]
fn excel_shared_style_records_and_row_height_limits_prevent_repaired_files() {
    use crate::engine::pattern::Pattern;
    let mut t = Table::new("Limits", Sheet::default());
    (t.cols, t.rows) = (20, 11);
    for i in 0..200 {
        let at = Pos::new(i % 20, i / 20);
        t.sheet.enter(at, "1");
        let format = Format::Custom(Pattern::new(&format!("\"unit{i}\"0")));
        t.sheet.restyle(Rect::cell(at), |s| s.format = format);
    }
    t.heights.insert(0, 409.0);
    let mut p = Project::new("Test".into(), vec![t]);
    let parts = excel_parts(&xlsx::workbook(&p).unwrap().0);
    let styles = &parts["xl/styles.xml"];
    assert!(styles.contains("numFmts count=\"200\""));
    assert!(styles.contains("fonts count=\"1\"") && styles.contains("fills count=\"3\""));
    p.tables[0].heights.insert(0, 410.0);
    assert!(xlsx::workbook(&p).err().is_some_and(|e| e.contains("409")));
    p.tables[0].heights.clear();
    let at = Pos::new(0, 10);
    p.tables[0].sheet.enter(at, "1");
    let extra = Format::Custom(Pattern::new("\"extra\"0"));
    p.tables[0]
        .sheet
        .restyle(Rect::cell(at), |s| s.format = extra);
    p.recalculate();
    assert!(xlsx::workbook(&p).err().is_some_and(|e| e.contains("200")));
}

#[test]
fn excel_number_formats_preserve_small_values_empty_currency_and_minute_precision() {
    let mut t = Table::new("Amounts", Sheet::default());
    t.sheet.enter(Pos::new(0, 0), "1E-8");
    t.sheet
        .restyle(Rect::cell(Pos::new(0, 0)), |s| s.format = Format::Number);
    t.sheet
        .restyle(Rect::new(Pos::new(1, 0), Pos::new(1, 2)), |s| {
            s.format = Format::Currency
        });
    t.sheet.enter(B2, "12.34");
    t.sheet
        .restyle(Rect::cell(Pos::new(1, 2)), |s| s.decimals = Some(0));
    t.sheet.enter(Pos::new(2, 0), "1/1/1970 00:01");
    t.sheet
        .restyle(Rect::cell(Pos::new(2, 0)), |s| s.format = Format::Date);
    let p = Project::new("Test".into(), vec![t]);
    let parts = excel_parts(&xlsx::workbook(&p).unwrap().0);
    let (sheet, styles) = (&parts["xl/worksheets/sheet1.xml"], &parts["xl/styles.xml"]);
    let format = |col, row| {
        let c = excel_cell(sheet, col, row);
        let i = c
            .split_once("s=\"")
            .unwrap()
            .1
            .split_once('"')
            .unwrap()
            .0
            .parse::<usize>()
            .unwrap();
        let xf = styles
            .split_once("<cellXfs ")
            .unwrap()
            .1
            .split("<xf ")
            .nth(i + 1)
            .unwrap();
        xf.split_once("numFmtId=\"")
            .unwrap()
            .1
            .split_once('"')
            .unwrap()
            .0
    };
    assert_eq!(format('A', 1), "0");
    assert_eq!(format('B', 1), format('B', 2));
    assert_ne!(format('B', 1), format('B', 3));
    assert!(styles.contains("formatCode=\"$#,##0.00\""));
    assert!(styles.contains("formatCode=\"mmm d, yyyy h:mm am/pm\""));
}

#[test]
fn excel_font_and_fill_limits_are_checked_across_the_workbook() {
    let mut t = Table::new("Fonts", Sheet::default());
    (t.cols, t.rows, t.sheet.header) = (20, 27, false);
    for i in 0..512 {
        let at = Pos::new(i % 20, i / 20);
        t.sheet.enter(at, "1");
        t.sheet.restyle(Rect::cell(at), |s| {
            (s.bold, s.italic, s.underline, s.strike) =
                (i & 1 != 0, i & 2 != 0, i & 4 != 0, i & 8 != 0);
            s.size = Some(6 + (i / 16) as u8);
        });
    }
    let mut p = Project::new("Test".into(), vec![t]);
    assert!(xlsx::workbook(&p).is_ok());
    let at = Pos::new(12, 25);
    p.tables[0].sheet.enter(at, "1");
    p.tables[0]
        .sheet
        .restyle(Rect::cell(at), |s| s.size = Some(38));
    p.recalculate();
    assert!(xlsx::workbook(&p).err().is_some_and(|e| e.contains("512")));
    let mut t = Table::new("Fills", Sheet::default());
    (t.cols, t.rows) = (20, 20);
    let colors = Tint::shades()
        .chain(Tint::ALL)
        .chain([Tint::Black, Tint::White])
        .take(254);
    for (i, tint) in colors.enumerate() {
        t.sheet
            .restyle(Rect::cell(Pos::new(i as u32 % 20, i as u32 / 20)), |s| {
                s.fill = Some(tint)
            });
    }
    let mut p = Project::new("Test".into(), vec![t]);
    assert!(xlsx::workbook(&p).is_ok());
    (p.tables[0].banded, p.tables[0].footer) = (true, true);
    p.tables.extend(Tint::ALL.map(|tint| {
        let mut t = Table::new("Colors", Sheet::default());
        (t.tint, t.banded, t.footer) = (tint, true, true);
        t
    }));
    p.recalculate();
    assert!(xlsx::workbook(&p).err().is_some_and(|e| e.contains("256")));
}

#[cfg(target_os = "macos")]
#[test]
fn paper_shows_cells_and_shapes_as_the_canvas_does() {
    use crate::engine::VAlign;
    use crate::engine::borders::{Border, Line};
    use serde_json::{Value as Json, json};
    let mut w = Window::open();
    let rows = [
        ["Task", "Owner", "Done", "Stars"],
        ["Paint", "Ana", "TRUE", "4"],
        ["Tiles", "Ben", "FALSE", ""],
        ["Total", "", "", "=1/0"],
    ];
    let i = w.with_table("Kitchen", &rows);
    w.run("shape-oval");
    w.press(Key::Escape);
    w.run("add-text");
    w.keys("Note");
    w.press(Key::Escape);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[i];
        (t.footer, t.banded, t.gridlines) = (true, true, false);
        let mut look = |cells: [u32; 4], change: &dyn Fn(&mut Style)| {
            let [left, top, right, bottom] = cells;
            let r = Rect::new(Pos::new(left, top), Pos::new(right, bottom));
            t.sheet.restyle(r, change);
        };
        look([0, 1, 0, 1], &|s| {
            (s.fill, s.italic, s.valign) = (Some(Tint::Yellow), true, Some(VAlign::Top));
        });
        look([1, 1, 1, 1], &|s| {
            (s.color, s.underline) = (Some(Tint::Red), true)
        });
        look([2, 1, 2, 2], &|s| s.format = Format::Checkbox);
        look([3, 1, 3, 2], &|s| s.format = Format::Rating);
        look([0, 3, 3, 3], &|s| {
            let (line, color, order) = (Line::Thick, Tint::Blue, 1);
            s.borders[0] = Some(Border { line, color, order });
        });
        p.charts.last_mut().unwrap().style.fill = Some(Tint::Purple);
        p.recalculate();
    });
    let light = crate::theme::theme(false, false);
    let rgb = |color| json!(xlsx::rgb(color));
    let plan = printing::pages(w.rt.state.project(), &rune::PrintOptions::new(), true).unwrap();
    let ops = plan["pages"][0]["body"].as_array().unwrap();
    let own = |op: &&Json| op["table"] == i && !op["borders"].is_array();
    let cells: Vec<_> = ops.iter().filter(own).collect();
    let shown = |row: usize| {
        let row = cells[row * 4..row * 4 + 4].iter();
        row.map(|op| op["text"].as_str().unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(1), ["Paint", "Ana", "☑", "★★★★☆"]);
    assert_eq!(shown(2), ["Tiles", "Ben", "☐", "☆☆☆☆☆"]);
    let header = rgb(light.fill(w.rt.state.project().tables[i].tint));
    assert!(cells[0]["fill"] == header && cells[0]["line"].is_null());
    let paint = cells[4];
    assert_eq!(paint["fill"], rgb(light.fill(Tint::Yellow)));
    assert_eq!(
        (&paint["italic"], &paint["valign"]),
        (&json!(true), &json!(0.0))
    );
    let owner = cells[5];
    assert_eq!(owner["color"], rgb(light.ink(Tint::Red)));
    assert_eq!(
        (&owner["underline"], &owner["valign"]),
        (&json!(true), &json!(0.5))
    );
    assert_ne!(cells[8]["fill"], cells[5]["fill"], "stripes");
    assert_eq!(cells[15]["color"], rgb(light.danger));
    let lines: Vec<_> = ops.iter().filter(|op| op["borders"].is_array()).collect();
    // The same line, below the last task and above the total.
    assert_eq!(lines.len(), 8);
    assert!(lines[0]["borders"][2][2] == rgb(light.ink(Tint::Blue)));
    assert_eq!(lines[4]["borders"][0], lines[0]["borders"][2]);
    let title = ops.iter().find(|op| op["text"] == "Kitchen").unwrap();
    assert!(title["fill"].is_null());
    assert_eq!(ops.iter().filter(|op| op["rgba"].is_string()).count(), 1);
    let note = ops.iter().find(|op| op["text"] == "Note").unwrap();
    assert_eq!(note["fill"], rgb(light.fill(Tint::Purple)));
    // The colors get to the page.
    let bytes = tables_macos_auth::pdf::render(&plan.to_string()).unwrap();
    let pdf = rune::PdfPreview::open(bytes.into()).unwrap();
    let image = pdf.rasterize(0, 792).unwrap();
    let at = |op: &Json, dx: f64| {
        let [x, y, w, h] = [0, 1, 2, 3].map(|n| op["r"][n].as_f64().unwrap());
        let (x, y) = ((x + w * dx) as usize, (y + h * 0.8) as usize);
        let i = (y * image.width as usize + x) * 4;
        [0, 1, 2].map(|n| i32::from(image.rgba[i + n]))
    };
    let near = |a: [i32; 3], b: rune::Color| {
        let b = xlsx::rgb(b) as i32;
        let b = [b >> 16 & 255, b >> 8 & 255, b & 255];
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 12)
    };
    let seen = at(paint, 0.8);
    assert!(near(seen, light.fill(Tint::Yellow)), "{seen:?}");
    let oval = ops.iter().find(|op| op["rgba"].is_string()).unwrap();
    assert!(at(oval, 0.5) != [255; 3] && at(oval, 0.02) == [255; 3]);
}
