use super::rules::{Rule, Test};
use super::*;

#[test]
fn heatmap_view_follows_the_column_without_editing_or_exporting_the_colors() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.go(0, 1, 1);
    let clipboard = rune::clipboard::memory();
    w.rt.use_clipboard(&clipboard);
    w.shortcut('c');
    let copied = clipboard.text().unwrap();
    let pages = |w: &Window| {
        printing::pages(w.rt.state.project(), &rune::PrintOptions::new(), true).unwrap()
    };
    let printed = pages(&w);
    let before = xlsx::workbook(w.rt.state.project()).unwrap();
    let undo = w.rt.state.history.last();
    let runs = w.rt.state.project().results.runs;
    let pixels = |w: &mut Window| {
        w.rt.frame(1.0);
        w.rt.capture_subtree_pixels("table-0-B2")
            .unwrap()
            .rgba()
            .to_vec()
    };
    let original = pixels(&mut w);
    w.choose("heatmap-blue");
    assert!(pixels(&mut w) != original);
    assert_eq!(w.rt.state.checked("heatmap-blue"), Some(true));
    let tree = w.rt.accessibility_tree();
    let marked = |key: &str, level: &str| {
        tree.nodes.iter().any(|(_, n)| {
            n.author_id() == Some(key) && n.label().is_some_and(|s| s.contains(level))
        })
    };
    assert!(marked("table-0-B2", "heatmap level 5 of 5"));
    assert!(marked("table-0-B4", "heatmap level 2 of 5"));
    assert!(marked("table-0-B5", "heatmap level 1 of 5"));
    for key in ["table-0-B1", "table-0-C2", "table-0-B6", "table-1-B2"] {
        assert!(!marked(key, "heatmap"));
    }
    assert_eq!(w.rt.state.project().results.runs, runs);
    assert_eq!(w.rt.state.history.last(), undo);
    assert!(xlsx::workbook(w.rt.state.project()).unwrap() == before);
    assert_eq!(pages(&w), printed);
    w.shortcut('c');
    assert_eq!(clipboard.text().unwrap(), copied);
    w.rt.click("heatmap-legend");
    assert!(pixels(&mut w) == original);
    w.shortcut('k');
    w.keys("heatmap teal\n");
    assert_eq!(w.rt.state.checked("heatmap-teal"), Some(true));
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
    drop(w);
    assert!(file.open().rt.find("heatmap-legend").is_none());
}

#[test]
fn heatmap_selection_recomputes_with_edits_hiding_and_ties() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[0];
        t.footer = true;
        for (r, n) in ["300", "0", "5", "=B3*2", "10", "500"]
            .into_iter()
            .enumerate()
        {
            t.sheet.enter(Pos::new(1, r as u32), n);
        }
        p.recalculate();
        p.active = (0, B2);
        p.far = Some(Pos::new(1, 3));
    });
    w.rt.frame(FRAME);
    w.choose("heatmap-orange-blue");
    let levels = |w: &Window| {
        let p = w.rt.state.project();
        let scale = w.rt.state.heatmap.scale(p, true).unwrap();
        [1, 2, 3, 4].map(|r| {
            let at = Pos::new(1, r);
            scale.shade(at, &p.results.value(0, at)).map(|pair| pair.0)
        })
    };
    assert_eq!(levels(&w), [Some(1), Some(3), Some(5), None]);
    w.go(0, 1, 2);
    w.keys("10\n");
    assert_eq!(levels(&w), [Some(1), Some(3), Some(5), Some(3)]);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.active = (0, B2);
        p.tables[0].hidden_rows.insert(3);
    });
    assert_eq!(levels(&w)[1], Some(5));
    w.rt.update(|s, _| s.write("10"));
    assert_eq!(levels(&w)[0], Some(3));
    w.rt.update(|s, _| s.project_mut().tables[0].hidden_rows.clear());
    assert_eq!(levels(&w)[0], Some(1));
}

#[test]
fn heatmap_keeps_matching_highlights_and_never_finishes_a_draft() {
    let mut w = Window::open();
    w.go(0, 1, 1);
    w.rt.update(|s, _| {
        let t = &mut s.project_mut().tables[0];
        t.sheet
            .restyle(Rect::cell(B2), |s| s.fill = Some(Tint::Red));
        t.rules.push(Rule {
            area: [1, 1, 1, 4],
            test: Test::More,
            values: vec!["4000".into()],
            fill: Some(Tint::Red),
            color: None,
            bold: false,
        });
    });
    w.choose("heatmap-purple-green");
    let tree = w.rt.accessibility_tree();
    let shown = |key: &str| {
        tree.nodes
            .iter()
            .find(|(_, n)| n.author_id() == Some(key))
            .unwrap()
            .1
            .label()
            .unwrap()
            .contains("heatmap")
    };
    assert!(!shown("table-0-B2"));
    assert!(shown("table-0-B3"));
    w.keys("123");
    assert!(!w.enabled("heatmap-blue"));
    assert!(w.rt.find("heatmap-legend").is_none());
    w.rt.update(|s, tx| s.act("heatmap-off", tx));
    assert_eq!(w.rt.state.input.text, "123");
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
    w.press(Key::Escape);
    assert!(w.rt.find("heatmap-legend").is_some());
}

impl Window {
    fn rules(&self) -> &[Rule] {
        &self.rt.state.project().tables[0].rules
    }

    /// The fill a cell of the first table gets.
    fn fill(&self, at: Pos) -> Option<Tint> {
        let p = self.rt.state.project();
        let mut style = p.tables[0].sheet.style(at);
        let (value, shown) = (p.results.value(0, at), p.results.display(0, at));
        p.tables[0].highlighter(&p.results, 0)(at, &value, &shown, &mut style);
        style.fill
    }
}

fn relative_dates(s: &mut Canvas) {
    let p = s.project_mut();
    let t = &mut p.tables[0];
    t.sheet.clear(Rect::new(Pos::new(0, 0), Pos::new(3, 5)));
    t.footer = true;
    for (row, input) in [
        "Due",
        "2024-02-29",
        "2024-02-28",
        "2024-03-01",
        "2024-02-29 23:59:59",
        "Total",
    ]
    .into_iter()
    .enumerate()
    {
        t.sheet.enter(Pos::new(0, row as u32), input);
    }
    p.recalculate();
}

#[test]
fn tb6a_today_filters_and_highlights_save_undo_and_roll_over_at_midnight() {
    let _clock = rules::dates::Clock::at(crate::engine::date::serial(2024, 2, 29));
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.update(|s, _| relative_dates(s));
    w.rt.click("table-0-A2");
    w.rt.update(|s, tx| s.act("filter-more", tx));
    w.rt.click("filter-test");
    w.pick("Today");
    w.rt.update(|_, tx| assert_eq!(tx.focused(), Some("filter-add")));
    w.press(Key::Enter);
    let t = &w.rt.state.project().tables[0];
    assert_eq!(t.visible_rows().collect::<Vec<_>>(), vec![0, 1, 4, 5]);
    w.rt.update(|s, tx| {
        let p = s.project_mut();
        p.active = (0, Pos::new(0, 1));
        p.far = Some(Pos::new(0, 4));
        s.act("highlight", tx);
    });
    w.rt.click("rule-test");
    w.pick("Today");
    w.press(Key::Enter);
    assert_eq!(w.fill(Pos::new(0, 1)), Some(Tint::Red));
    assert_eq!(w.fill(Pos::new(0, 4)), Some(Tint::Red));
    assert_eq!(w.fill(Pos::new(0, 2)), None);
    w.shortcut('z');
    assert!(w.rules().is_empty());
    w.rt.update(|s, tx| s.undo(true, tx));
    w.rt.update(|s, tx| {
        tx.blur();
        s.act("highlight", tx);
    });
    w.rt.update(|_, tx| assert_eq!(tx.focused(), Some("rule-add")));
    w.press(Key::Enter);
    assert_eq!(w.rules().len(), 2);
    w.shortcut('z');
    w.rt.update(|s, tx| s.act("filter-more", tx));
    w.rt.frame(FRAME);
    w.rt.update(|_, tx| assert_eq!(tx.focused(), Some("filter-add")));
    w.press(Key::Escape);
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    assert_eq!(w.rules()[0].test, Test::Today);
    let _next = rules::dates::Clock::at(crate::engine::date::serial(2024, 3, 1));
    w.rt.frame(65.0);
    let t = &w.rt.state.project().tables[0];
    assert_eq!(t.visible_rows().collect::<Vec<_>>(), vec![0, 3, 5]);
    assert_eq!(w.fill(Pos::new(0, 3)), Some(Tint::Red));
    assert_eq!(w.fill(Pos::new(0, 1)), None);
}

#[test]
fn tb6a_last_days_validates_whole_days_and_includes_the_entire_last_day() {
    let _clock = rules::dates::Clock::at(crate::engine::date::serial(2024, 2, 29));
    let mut w = Window::open();
    w.rt.update(|s, _| relative_dates(s));
    w.rt.click("table-0-A2");
    w.rt.update(|s, tx| s.act("filter-more", tx));
    w.rt.click("filter-test");
    w.pick("In the Last Days");
    w.keys("0\n");
    assert!(w.rt.state.notice.is_some());
    assert!(w.rt.state.project().tables[0].filter.is_none());
    w.shortcut('a');
    w.keys("2\n");
    assert_eq!(
        w.rt.state.project().tables[0]
            .visible_rows()
            .collect::<Vec<_>>(),
        vec![0, 1, 2, 4, 5]
    );
    assert!(
        w.rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, n)| n.label() == Some("Show Rows: Days"))
    );
    w.rt.update(|s, tx| s.act("filter-more", tx));
    w.rt.click("filter-value-0");
    w.shortcut('a');
    w.keys("1\n");
    let _next = rules::dates::Clock::at(crate::engine::date::serial(2024, 3, 1));
    w.rt.frame(65.0);
    assert_eq!(
        w.rt.state.project().tables[0]
            .visible_rows()
            .collect::<Vec<_>>(),
        vec![0, 3, 5]
    );
}

#[test]
fn tb6b_review_header_columns_do_not_compete_with_sales() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[0];
        t.sheet.clear(Rect::new(Pos::new(0, 0), Pos::new(3, 5)));
        t.header_col = true;
        for (row, year, amount) in [(1, "2024", "10"), (2, "2025", "20")] {
            t.sheet.enter(Pos::new(0, row), year);
            t.sheet.enter(Pos::new(1, row), amount);
        }
        p.recalculate();
        p.active = (0, Pos::new(0, 1));
        p.far = Some(Pos::new(1, 2));
    });
    w.rt.update(|s, tx| s.act("highlight", tx));
    w.rt.click("rule-test");
    w.pick("Top Values");
    w.keys("1\n");
    assert_eq!(w.fill(Pos::new(1, 2)), Some(Tint::Red));
    assert_eq!(w.fill(Pos::new(0, 2)), None);
}

#[test]
fn tb6a_exact_text_matches_leading_zeroes_in_filters_and_highlights() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[0];
        t.footer = true;
        for (row, value) in ["Code", "'005", "5", "'00", "50", "Total"]
            .into_iter()
            .enumerate()
        {
            t.sheet.enter(Pos::new(0, row as u32), value);
        }
        p.recalculate();
    });
    w.rt.click("table-0-A2");
    w.rt.update(|s, tx| s.act("filter-more", tx));
    w.rt.click("filter-test");
    w.pick("Matches Exactly");
    w.keys("005\n");
    assert_eq!(
        w.rt.state.project().tables[0]
            .visible_rows()
            .collect::<Vec<_>>(),
        vec![0, 1, 5]
    );
    w.rt.update(|s, tx| s.act("highlight", tx));
    w.rt.click("rule-test");
    w.pick("Matches Exactly");
    w.keys("005\n");
    assert_eq!(w.fill(Pos::new(0, 1)), Some(Tint::Red));
    assert_eq!(w.fill(Pos::new(0, 2)), None);
    w.rt.update(|s, tx| {
        let p = s.project_mut();
        for (row, value) in [(1, "'Ab005"), (2, "'AB005"), (3, "'Ab005 ")] {
            p.tables[0].sheet.enter(Pos::new(0, row), value);
        }
        p.clear_filter(0);
        p.recalculate();
        p.active = (0, Pos::new(0, 1));
        s.act("filter-more", tx);
    });
    w.rt.click("filter-test");
    w.pick("Matches Exactly");
    for (typed, row) in [("Ab005", 1), ("Ab005 ", 3)] {
        w.rt.click("filter-value-0");
        w.shortcut('a');
        w.keys(&format!("{typed}\n"));
        assert_eq!(
            w.rt.state.project().tables[0]
                .visible_rows()
                .collect::<Vec<_>>(),
            vec![0, row, 5]
        );
    }
}

#[test]
fn tb6a_midnight_waits_for_an_order_edit_to_finish_or_cancel() {
    for commit in [true, false] {
        let _clock = rules::dates::Clock::at(crate::engine::date::serial(2024, 2, 29));
        let mut w = Window::open();
        w.rt.update(|s, _| relative_dates(s));
        w.rt.click("table-0-A2");
        w.rt.update(|s, tx| s.act("filter-more", tx));
        w.rt.click("filter-test");
        w.pick("Today");
        w.rt.click("filter-add");
        w.rt.update(|s, tx| {
            s.project_mut().active = (0, B2);
            s.begin(Place::Cell, None, tx);
        });
        w.keys("Updated Order");
        let _next = rules::dates::Clock::at(crate::engine::date::serial(2024, 3, 1));
        w.rt.frame(65.0);
        w.press(if commit { Key::Enter } else { Key::Escape });
        w.rt.frame(1.1);
        let t = &w.rt.state.project().tables[0];
        assert_eq!(t.sheet.input(B2), if commit { "Updated Order" } else { "" });
        assert_eq!(t.sheet.input(Pos::new(1, 0)), "");
        assert_eq!(t.visible_rows().collect::<Vec<_>>(), vec![0, 3, 5]);
    }
}

#[test]
fn tb6b_highlighting_uses_body_ranks_and_reuses_unchanged_statistics() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].footer = true;
        for (row, value) in [(1, "10"), (2, "20"), (3, "20"), (4, "30")] {
            p.tables[0].sheet.enter(Pos::new(1, row), value);
        }
        p.recalculate();
        p.active = (0, Pos::new(1, 0));
        p.far = Some(Pos::new(1, 5));
    });
    w.rt.update(|s, tx| s.act("highlight", tx));
    w.rt.click("rule-test");
    w.pick("Top Values");
    w.keys("1\n");
    assert_eq!(w.fill(Pos::new(1, 4)), Some(Tint::Red));
    assert_eq!(w.fill(B2), None);
    assert_eq!(w.fill(Pos::new(1, 5)), None);
    rules::population::BUILDS.with(|n| n.set(0));
    for _ in 0..5 {
        w.rt.frame(FRAME);
        _ = w.fill(B2);
    }
    assert_eq!(rules::population::BUILDS.with(|n| n.get()), 0);
    w.rt.click("table-0-B2");
    w.keys("100\n");
    assert_eq!(w.fill(B2), Some(Tint::Red));
    w.shortcut('z');
    assert_eq!(w.fill(B2), None);
    drop(w);
    assert_eq!(file.open().fill(Pos::new(1, 4)), Some(Tint::Red));
}

#[test]
fn a_rule_made_in_the_inspector_colors_cells_and_follows_its_rows() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.drag(w.at("table-0-B2"), w.at("table-0-B5"));
    w.rt.update(|s, tx| s.act("highlight", tx));
    w.rt.frame(FRAME);
    w.keys("lots\n");
    assert!(w.rt.state.notice.is_some() && w.rules().is_empty());
    w.shortcut('a');
    w.keys("$3,000\n");
    assert_eq!(w.rules().len(), 1);
    let sales = |row| Pos::new(1, row);
    assert_eq!(w.fill(sales(1)), Some(Tint::Red));
    assert_eq!(w.fill(sales(3)), None);
    // It looks at the value, whatever is typed later, and only at its own cells.
    w.rt.click("table-0-B4");
    w.keys("9000\n");
    assert_eq!(
        (w.fill(sales(3)), w.fill(sales(5))),
        (Some(Tint::Red), None)
    );

    w.rt.update(|s, tx| {
        let p = s.project_mut();
        (p.active, p.far) = ((0, Pos::new(0, 1)), None);
        s.command("row-above", tx);
    });
    assert_eq!(
        (w.fill(sales(1)), w.fill(sales(2))),
        (None, Some(Tint::Red))
    );
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    assert_eq!(w.fill(sales(2)), Some(Tint::Red));
    w.rt.update(|s, tx| {
        let p = s.project_mut();
        (p.active, p.far) = ((0, Pos::new(0, 2)), Some(Pos::new(0, 5)));
        s.command("delete-rows", tx);
    });
    assert!(w.rules().is_empty());
    w.rt.frame(FRAME);
    w.rt.update(|s, tx| s.act("undo", tx));
    assert_eq!(w.rules().len(), 1);
}

#[test]
fn the_first_rule_that_fits_wins_and_a_click_takes_one_away() {
    let mut w = Window::open();
    let rule = |test, value: &str, fill| Rule {
        area: [0, 3, 1, 5],
        test,
        values: vec![value.into()],
        fill: Some(fill),
        color: None,
        bold: true,
    };
    w.rt.update(|s, _| {
        s.project_mut().tables[0].rules = vec![
            rule(Test::Starts, "ret", Tint::Green),
            rule(Test::Contains, "e", Tint::Blue),
        ];
        (s.inspector, s.organizing) = (true, true);
    });
    w.rt.frame(FRAME);
    let channel = |row| Pos::new(0, row);
    assert_eq!(w.fill(channel(1)), Some(Tint::Blue));
    assert_eq!(w.fill(channel(2)), Some(Tint::Green));
    // Outside the rules' cells the inspector doesn't list them.
    w.rt.click("table-0-A1");
    assert!(w.rt.find("rule-0").is_none());
    w.rt.click("table-0-A3");
    let list = w.rt.find("rule-0").is_some() && w.rt.find("rule-1").is_some();
    assert!(list);
    // The field that gets the focus is brought into view, and the list with it.
    w.rt.update(|s, tx| s.act("highlight", tx));
    w.rt.frame(1.0);
    w.rt.click("rule-remove-0");
    assert_eq!(w.fill(channel(2)), Some(Tint::Blue));
}

#[test]
fn sp2_frames_prepare_numbers_once_and_skip_hidden_cells() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let t = &mut s.project_mut().tables[0];
        (t.cols, t.rows) = (100, 2_000);
        t.rules = (0..24)
            .map(|n| Rule {
                area: [0, 99, 0, 1_999],
                test: Test::More,
                values: vec![(100 + n).to_string()],
                fill: Some(Tint::Red),
                color: None,
                bold: false,
            })
            .collect();
        let rules = t.rules.clone();
        let p = s.project_mut();
        p.tables.truncate(1);
        p.charts.clear();
        for i in 1..50 {
            let mut other = Table::new(&format!("Hidden {i}"), Sheet::default());
            other.rules = rules.clone();
            other.position.set([10_000.0 + i as f32 * 1_000.0, 0.0]);
            p.tables.push(other);
        }
        p.order = (0..p.tables.len()).collect();
        p.recalculate();
    });
    w.rt.frame(FRAME);
    rules::NUMBER_READS.with(|count| count.set(0));
    w.rt.state.project().results.displays.set(0);
    w.rt.update(|s, tx| {
        s.project().pan_to([18.0, -40_000.0]);
        tx.instant();
    });
    w.rt.frame(FRAME);
    assert!(rules::NUMBER_READS.with(|count| count.get()) <= 96);
    assert!(w.rt.state.project().results.displays.get() < 1_000);
    assert!(w.rt.find("table-0-A1").is_none());
    assert!(w.rt.find("table-0-CV2000").is_none());
    assert!(w.rt.find("table-1-A1").is_none());
}

#[test]
#[ignore]
fn sp2_timing_scroll_large_tables() {
    for count in [1, 50] {
        let tables = (0..count)
            .map(|i| {
                let mut t = Table::new(&format!("Table {i}"), Sheet::default());
                (t.cols, t.rows) = if count == 1 { (100, 2_000) } else { (4, 6) };
                let cell = crate::engine::Cell {
                    input: "1".into(),
                    style: Style {
                        fill: Some(Tint::Blue),
                        ..Style::default()
                    },
                    note: Some("A note.".into()),
                };
                for col in 0..t.cols {
                    for row in 0..t.rows {
                        t.sheet.put(Pos::new(col, row), cell.clone());
                    }
                }
                t.rules = (0..24)
                    .map(|n| Rule {
                        area: [0, t.cols - 1, 0, t.rows - 1],
                        test: Test::More,
                        values: vec![(100 + n).to_string()],
                        fill: Some(Tint::Red),
                        color: None,
                        bold: false,
                    })
                    .collect();
                t
            })
            .collect();
        let s = Canvas::with_projects(vec![Project::new("Timing".into(), tables)]);
        let mut rt = build()
            .with_state(s)
            .headless_runtime((1330.0, 740.0), Env::new(false, 2.0));
        rt.frame(FRAME);
        let mut times = Vec::new();
        for n in 1..=5 {
            let start = std::time::Instant::now();
            rt.update(|s, tx| {
                s.project().pan_to([18.0, -(n as f32 * 100.0)]);
                tx.instant();
            });
            rt.frame(FRAME);
            times.push(start.elapsed().as_secs_f64() * 1_000.0);
        }
        times.sort_by(f64::total_cmp);
        eprintln!("SP-2: {count} tables, scroll + frame: {times:?} ms");
    }
}
