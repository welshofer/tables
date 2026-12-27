use super::rules::{Rule, Test};
use super::*;

impl Window {
    fn rules(&self) -> &[Rule] {
        &self.rt.state.project().tables[0].rules
    }

    /// The fill a cell of the first table gets.
    fn fill(&self, at: Pos) -> Option<Tint> {
        let p = self.rt.state.project();
        let mut style = p.tables[0].sheet.style(at);
        let (value, shown) = (p.results.value(0, at), p.results.display(0, at));
        p.tables[0].highlighter()(at, &value, &shown, &mut style);
        style.fill
    }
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
