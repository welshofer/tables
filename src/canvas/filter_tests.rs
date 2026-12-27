use super::*;
use crate::engine::Value;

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
