use super::*;

impl Window {
    fn three_canvases() -> Self {
        let mut w = Self::open();
        w.menu("project-0", "duplicate");
        w.menu("project-1", "duplicate");
        w
    }

    fn canvas_ids(&self) -> Vec<Uuid> {
        self.rt.state.projects.iter().map(|p| p.id).collect()
    }
}

#[test]
fn canvas_order_menus_and_keyboard_preserve_the_open_canvas_and_undo() {
    let mut w = Window::three_canvases();
    let ids = w.canvas_ids();
    w.menu("project-2", "move-up");
    assert_eq!(w.canvas_ids(), [ids[0], ids[2], ids[1]]);
    assert_eq!(w.rt.state.project().id, ids[2]);
    w.shortcut('z');
    assert_eq!(w.canvas_ids(), ids);
    w.act("redo");
    let key = format!("canvas-open-{}", ids[2]);
    w.rt.update(|_, tx| tx.focus(&key, false));
    w.rt.frame(FRAME);
    let mut event: rune::KeyEvent = Key::Function(10).into();
    event.mods.shift = true;
    w.rt.key(event);
    w.rt.frame(FRAME);
    w.pick("move-down");
    assert_eq!(w.canvas_ids(), ids);
    assert_eq!(w.rt.state.project().id, ids[2]);
    let tree = w.rt.accessibility_tree();
    let action = tree
        .nodes
        .iter()
        .find(|(_, n)| n.author_id() == Some(&key))
        .unwrap()
        .1
        .custom_actions()
        .iter()
        .find(|a| a.description == "Menu for Canvas")
        .unwrap()
        .id;
    assert!(w.rt.accessibility_action(
        &key,
        rune::a11y::Action::CustomAction,
        Some(rune::a11y::ActionData::CustomAction(action))
    ));
    w.rt.frame(FRAME);
    w.pick("move-up");
    assert_eq!(w.canvas_ids(), [ids[0], ids[2], ids[1]]);
}

#[test]
fn canvas_order_drag_moves_before_a_header_and_escape_cancels() {
    let mut w = Window::three_canvases();
    let ids = w.canvas_ids();
    w.rt.click("table-0-B2");
    w.keys("17");
    let from = w.at(&format!("canvas-open-{}", ids[2]));
    let to = w.at("project-0");
    w.drag(from, (to.0, to.1 - 18.0));
    assert_eq!(w.canvas_ids(), [ids[2], ids[0], ids[1]]);
    assert_eq!(w.rt.state.project().id, ids[2]);
    w.keys("5\n");
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "175");
    w.rt.click("table-0-B3");
    w.keys("4");
    let from = w.at(&format!("canvas-open-{}", ids[2]));
    let to = w.at("project-2");
    w.rt.pointer_down(from.0, from.1);
    w.rt.pointer_move(to.0, to.1 + 18.0);
    w.rt.frame(FRAME);
    w.press(Key::Escape);
    w.rt.pointer_up(to.0, to.1 + 18.0);
    w.rt.frame(FRAME);
    assert_eq!(w.canvas_ids(), [ids[2], ids[0], ids[1]]);
    assert!(!w.rt.state.pressing);
    w.keys("2\n");
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(1, 2)),
        "42"
    );
}

#[test]
fn canvas_order_search_moves_visible_matches_and_stale_menus_do_not_retarget() {
    let mut w = Window::three_canvases();
    let ids = w.canvas_ids();
    w.rt.update(|s, _| s.projects[1].name = "Hidden".into());
    w.rt.frame(FRAME);
    w.rt.click("canvas-search");
    w.keys("Sales");
    assert_eq!(w.rt.state.canvas_neighbors(ids[0]), [None, Some(ids[2])]);
    w.menu("project-2", "move-up");
    assert_eq!(w.canvas_ids(), [ids[2], ids[0], ids[1]]);
    w.shortcut('z');
    assert_eq!(w.canvas_ids(), ids);
    assert_eq!(w.rt.state.search.text, "Sales");
    w.act("redo");
    let at = w.at("project-0");
    w.rt.secondary_down(at.0, at.1);
    w.rt.secondary_up(at.0, at.1);
    w.rt.frame(FRAME);
    w.rt.update(|s, tx| s.canvas_action("delete", tx));
    w.rt.frame(FRAME);
    w.pick("move-down");
    assert_eq!(w.canvas_ids(), [ids[0], ids[1]]);
    assert_eq!(w.rt.state.notice, Some("That canvas isn’t there any more."));
}

#[test]
fn canvas_order_repeated_keyboard_moves_keep_the_collapsed_target() {
    let mut w = Window::three_canvases();
    w.menu("project-2", "duplicate");
    let ids = w.canvas_ids();
    w.rt.update(|s, tx| {
        for p in &mut s.projects {
            p.tables_expanded = false;
        }
        tx.focus(format!("canvas-open-{}", ids[2]), false);
    });
    w.rt.frame(FRAME);
    for n in 0..2 {
        let mut event: rune::KeyEvent = Key::Function(10).into();
        event.mods.shift = true;
        w.rt.key(event);
        w.rt.frame(FRAME);
        w.pick("move-up");
        if n == 0 {
            w.shortcut('z');
            w.act("redo");
        }
    }
    assert_eq!(w.canvas_ids(), [ids[2], ids[0], ids[1], ids[3]]);
}

#[test]
fn canvas_order_canceling_a_drag_preserves_caption_and_dimension_drafts() {
    let mut w = Window::three_canvases();
    let source = w.rt.state.project().id;
    w.act("show-caption");
    w.rt.update(|s, tx| s.begin_caption(s.project().tables[1].id, tx));
    w.rt.frame(FRAME);
    w.keys("Prefix");
    let cancel = |w: &mut Window| {
        let from = w.at(&format!("canvas-open-{source}"));
        let to = w.at("project-0");
        w.rt.pointer_down(from.0, from.1);
        w.rt.pointer_move(to.0, to.1 - 18.0);
        w.rt.frame(FRAME);
        w.press(Key::Escape);
        w.rt.pointer_up(to.0, to.1 - 18.0);
        w.rt.frame(FRAME);
    };
    cancel(&mut w);
    assert!(w.rt.state.captioning.is_some());
    w.keys(" more\n");
    assert_eq!(w.rt.state.project().tables[1].caption, "Prefix more");
    w.rt.click("table-0-col-1");
    w.act("inspector");
    w.reveal_control("column-width");
    w.rt.click("column-width");
    w.shortcut('a');
    w.keys("19");
    cancel(&mut w);
    assert!(w.rt.state.sizing.is_some());
    w.keys("0\n");
    assert_eq!(w.rt.state.project().tables[0].sheet.width(1), 190.0);
}

#[test]
fn new_canvases_can_be_named_and_renamed_from_the_sidebar() {
    let mut w = Window::open();
    w.rt.click("new-canvas");
    w.keys("Forecast\n");
    assert_eq!(w.rt.state.current, 1);
    assert_eq!(w.rt.state.project().name, "Forecast");
    assert_eq!(w.rt.state.project().tables.len(), 1);
    assert!(w.rt.state.project().tables[0].sheet.cells().is_empty());

    w.rt.click("rename-canvas");
    let duplicate = w.rt.state.projects[0].name.to_uppercase();
    w.keys(&format!("{duplicate}\n"));
    assert_eq!(w.rt.state.project().name, "Forecast");
    w.keys("Q2 budget\n");
    assert_eq!(w.rt.state.project().name, "Q2 budget");
    w.rt.click("rename-canvas");
    w.keys("Discard me\x1b");
    assert_eq!(w.rt.state.project().name, "Q2 budget");
    // A table selected by its title is the one the sidebar marks.
    let marked = |w: &Window| [0, 1].map(|i| w.rt.state.projects[0].marks_table(i));
    w.rt.click("project-0");
    w.rt.click("table-0-B2");
    assert_eq!(marked(&w), [true, false]);
    w.rt.click("table-1-title");
    assert_eq!(marked(&w), [false, true]);
    // A double-click renames too.
    w.rt.click("project-1");
    w.rt.click("project-1");
    w.keys("Q3 budget\n");
    assert_eq!(w.rt.state.project().name, "Q3 budget");
}

#[test]
fn search_finds_canvas_and_table_names_without_typing_into_cells() {
    let mut w = Window::open();
    w.rt.click("new-canvas");
    w.keys("Forecast\n");
    w.rt.click("table-0-B2");
    w.keys("42");
    w.rt.click("canvas-search");
    w.keys("FoRe");
    assert!(w.rt.find("project-0").is_none());
    assert!(w.rt.find("project-1").is_some());
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "42");

    w.rt.click("clear-search");
    assert!(w.rt.find("project-0").is_some());
    w.rt.click("canvas-search");
    w.keys("reVeNue");
    assert!(w.rt.find("project-1").is_none());
    w.keys("\n");
    assert_eq!(w.rt.state.current, 0);
    assert_eq!(w.rt.state.project().tables[1].sheet.input(B2), TOTAL);
}

#[test]
fn switching_commits_drafts_and_keeps_table_references_local_to_each_canvas() {
    let mut w = Window::open();
    let (x, y) = w.at("table-0-title");
    w.drag((x, y), (x + 14.0, y + 38.0));
    let moved = w.at("table-0-title");

    w.rt.click("new-canvas");
    w.keys("Forecast\n");
    w.rt.click("table-0-rename");
    w.keys("Revenue\n");
    w.rt.click("table-0-B2");
    w.keys("15\n");
    w.rt.click("add-table");
    w.keys("=Revenue::B2*2");
    w.rt.click("project-0");
    assert_eq!(w.at("table-0-title"), moved);
    assert_eq!(w.rt.state.project().selected, [0]);
    assert_eq!(w.rt.state.project().results.display(1, B2), "$12,000.00");

    w.rt.click("table-0-rename");
    w.keys("Net sales\n");
    w.rt.click("table-0-B2");
    w.keys("5000");
    w.rt.click("project-1");
    let forecast = w.rt.state.project();
    let a1 = Pos::new(0, 0);
    assert_eq!(forecast.active, (1, a1));
    assert_eq!(forecast.tables[0].name, "Revenue");
    assert_eq!(forecast.tables[1].sheet.input(a1), "=Revenue::B2*2");
    assert_eq!(forecast.results.display(1, a1), "30");

    w.rt.click("project-0");
    let original = w.rt.state.project();
    assert_eq!(original.active, (0, B2));
    assert_eq!(
        original.tables[1].sheet.input(B2),
        "=SUM('Net sales'::B2:B5)"
    );
    assert_eq!(original.results.display(1, B2), "$12,200.00");
}
