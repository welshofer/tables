use super::*;
use rune::MenuItem;

fn flatten(items: &[MenuItem<Canvas>]) -> Vec<MenuItem<Canvas>> {
    let one = |item: &MenuItem<Canvas>| match item.children() {
        Some(children) => flatten(children),
        None => vec![item.clone()],
    };
    items
        .iter()
        .filter(|i| !i.is_separator())
        .flat_map(one)
        .collect()
}

impl Window {
    // From the menu bar as it is now. A dimmed item can't be chosen.
    fn item(&self, id: &str) -> MenuItem<Canvas> {
        let mut items = flatten(&self.rt.state.menu_items()).into_iter();
        items.find(|i| i.item_id() == id).unwrap()
    }

    fn choose(&mut self, id: &str) {
        let item = self.item(id);
        assert!(item.is_enabled(), "{id} is dimmed");
        self.rt.update(|s, tx| {
            assert!(item.invoke(s, tx));
        });
        self.rt.frame(FRAME);
    }

    fn enabled(&self, id: &str) -> bool {
        self.rt.state.available(id)
    }

    // One of each kind of selection, freshly opened.
    fn selecting(what: &str) -> Self {
        let mut w = Self::open();
        match what {
            "cells" => w.drag(w.at("table-0-B2"), w.at("table-0-C3")),
            "tables" => {
                w.rt.click("add-table");
                w.rt.frame(FRAME);
                w.shortcut('a');
                w.shortcut('a');
            }
            "chart" => {
                w.rt.click("add-chart");
                w.rt.frame(FRAME);
            }
            _ => unreachable!(),
        }
        w
    }
}

#[test]
fn every_menu_command_works_somewhere_and_none_is_a_dead_end() {
    let mut missed = std::collections::BTreeSet::new();
    for item in flatten(&Canvas::new().menu_items()) {
        assert!(missed.insert(item.item_id().to_owned()), "listed twice");
    }
    for what in ["cells", "tables", "chart"] {
        for id in missed.clone() {
            let mut w = Window::selecting(what);
            // Help opens a browser and Google Sheets a dialog.
            if w.enabled(&id) && !["help", "google"].contains(&id.as_str()) {
                // An unknown command panics in a debug build.
                w.choose(&id);
                let notice = w.rt.state.notice;
                assert!(notice.is_none() || id == "paste-values", "{id}: {notice:?}");
                missed.remove(&id);
            }
        }
    }
    let missed: Vec<_> = missed.iter().map(String::as_str).collect();
    let linked = [
        "google",
        "google-add",
        "google-compare",
        "google-live-both",
        "google-live-off",
        "google-live-updates",
        "google-update",
        "google-visit",
    ];
    let expected = [
        &["filter-clear"][..],
        &linked,
        &["help", "paste-style", "show-cols", "show-rows"],
    ]
    .concat();
    assert_eq!(missed, expected);
}

#[test]
fn menu_commands_do_what_their_buttons_do() {
    let mut w = Window::selecting("cells");
    w.choose("bold");
    assert!(w.rt.state.project().tables[0].sheet.style(B2).bold);
    w.choose("row-below");
    assert_eq!(w.rt.state.project().tables[0].rows, 8);
    w.choose("gridlines");
    assert!(!w.rt.state.project().tables[0].gridlines);
    assert!(w.rt.state.project().tables[1].gridlines);
    w.choose("add-chart-pie");
    assert_eq!(w.rt.state.project().charts[0].kind, charts::ChartKind::Pie);
    w.choose("delete");
    assert!(w.rt.state.project().charts.is_empty());

    let mut w = Window::selecting("tables");
    w.choose("align-top");
    w.choose("header");
    let tables = &w.rt.state.project().tables;
    assert!(tables.iter().all(|t| !t.sheet.header));
    let tops: Vec<_> = tables.iter().map(|t| t.position.get()[1]).collect();
    assert_eq!(tops, [tops[0]; 3]);
    w.choose("duplicate-canvas");
    assert_eq!(w.rt.state.projects.len(), 2);
    w.choose("delete-canvas");
    assert_eq!(
        (w.rt.state.projects.len(), w.rt.state.deleted.len()),
        (1, 1)
    );
}

#[test]
fn commands_dim_and_check_with_the_selection() {
    let state = |w: &Window, ids: &[&str]| ids.iter().map(|id| w.enabled(id)).collect::<Vec<_>>();
    let ids = ["bold", "row-above", "align-left", "duplicate", "add-chart"];
    let cells = Window::selecting("cells");
    assert_eq!(state(&cells, &ids), [true, true, false, false, true]);
    let tables = Window::selecting("tables");
    assert_eq!(state(&tables, &ids), [false, false, true, true, false]);
    let chart = Window::selecting("chart");
    assert_eq!(state(&chart, &ids), [false, false, false, true, false]);

    let mut w = cells;
    assert_eq!(w.item("bold").checked_state(), Some(false));
    assert_eq!(w.item("currency").checked_state(), Some(true));
    assert_eq!(w.item("delete-rows").title(), "Delete 2 Rows");
    assert_eq!(w.item("sidebar").title(), "Hide Sidebar");
    w.choose("bold");
    w.choose("sidebar");
    assert_eq!(w.item("bold").checked_state(), Some(true));
    assert_eq!(w.item("sidebar").title(), "Show Sidebar");
    assert!(!w.item("align-left").is_enabled());
}

#[test]
fn a_command_keeps_the_cell_or_name_being_typed_first() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("77");
    w.choose("row-above");
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(1, 2)),
        "77"
    );
    w.rt.click("table-0-rename");
    w.keys("Takings");
    assert!(w.enabled("add-table"));
    w.choose("add-table");
    assert_eq!(w.rt.state.project().tables[0].name, "Takings");
    // Finding moves to another cell, so the draft has to be in its own first.
    w.rt.click("table-0-B3");
    w.keys("88");
    w.choose("find");
    w.keys("1900\n\x1b");
    w.rt.click("table-0-D2");
    let input = |c, r| w.rt.state.project().tables[0].sheet.input(Pos::new(c, r));
    assert_eq!((input(1, 2), input(2, 2)), ("88", "$1900"));
    // While something is on top, commands wait.
    w.choose("quick");
    assert!(w.rt.state.quick.is_some() && !w.enabled("add-table"));
}

#[test]
fn option_shortcuts_add_rows_and_columns_and_show_the_inspector() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    let mut ev: rune::KeyEvent = Key::Command('i').into();
    (ev.mods.alt, ev.mods.cmd) = (true, true);
    w.rt.key(ev);
    w.rt.frame(FRAME);
    assert!(w.rt.state.inspector && !w.rt.state.project().style().italic);
    let mut at = |key: Key| {
        let mut ev: rune::KeyEvent = key.into();
        ev.mods.alt = true;
        w.rt.key(ev);
        w.rt.frame(FRAME);
        let t = &w.rt.state.project().tables[0];
        (t.cols, t.rows, t.sheet.input(Pos::new(2, 2)).to_owned())
    };
    assert_eq!(at(Key::Up), (4, 7, "$1900".into()));
    assert_eq!(at(Key::Left), (5, 7, "$4800".into()));
    assert_eq!(at(Key::Right).0, 6);
    assert_eq!(at(Key::Down).1, 8);
}
