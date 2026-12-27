use super::*;
use charts::Chart;

fn words(w: &Window) -> &Chart {
    w.rt.state.project().charts.last().unwrap()
}

impl Window {
    pub(super) fn act(&mut self, id: &str) {
        self.rt.update(|s, tx| s.act(id, tx));
        self.rt.frame(FRAME);
    }
}

#[test]
fn what_is_being_typed_ends_before_something_else_begins() {
    let mut w = Window::open();
    let tables = w.rt.state.project().tables.len();
    w.act("add-text");
    w.keys("Notes");
    w.rt.update(|s, _| s.project().pan_to([0.0; 2]));
    w.rt.frame(FRAME);
    // Moving a table selects that, and then the keys are about it.
    let (x, y) = w.at("table-0-title");
    w.drag((x, y), (x + 60.0, y + 40.0));
    assert_eq!(words(&w).title.as_deref(), Some("Notes"));
    w.press(Key::Backspace);
    assert_eq!(w.rt.state.project().tables.len(), tables - 1);
    assert_eq!(words(&w).title.as_deref(), Some("Notes"));
    w.act("undo");

    // A new canvas and the entry before it are two steps.
    w.rt.click("table-0-B2");
    w.keys("7");
    w.rt.update(|s, tx| s.new_project(tx));
    w.rt.frame(FRAME);
    w.press(Key::Escape);
    w.act("undo");
    assert_eq!(w.rt.state.projects.len(), 1);
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "7");

    // VoiceOver can remove a chart while its title is being typed.
    w.act("add-chart");
    let chart = w.rt.state.project().charts.len() - 1;
    w.rt.update(|s, tx| s.rename(Rename::Chart(chart), tx));
    w.keys("Costs");
    w.act("delete");
    w.press(Key::Escape);
    assert_eq!(w.rt.state.project().charts.len(), chart);
    w.act("undo");
    assert_eq!(words(&w).title.as_deref(), Some("Costs"));
}

#[test]
fn a_text_box_is_typed_moved_and_made_wider_like_everything_else() {
    let workspace = persistence_tests::Workspace::new();
    let mut w = workspace.open();
    w.rt.click("add-text");
    w.rt.frame(FRAME);
    // Backspace has nothing to delete yet, and what is typed doesn't reach the tables.
    w.press(Key::Backspace);
    w.keys("Costs are without tax. Paper went up in March and stays there until autumn.");
    assert!(w.rt.state.project().charts[0].title.is_none());
    w.rt.click("table-0-A5");
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    assert_eq!((p.charts.len(), p.cells_selected()), (1, true));
    assert!(words(&w).title.as_ref().unwrap().starts_with("Costs are"));
    assert_eq!(p.tables[0].sheet.input(Pos::new(0, 4)), "Events");

    // Its height follows from its width.
    let [width, high] = words(&w).size;
    w.rt.click("chart-0");
    w.rt.frame(FRAME);
    let (x, y) = w.at("chart-0-resize-e");
    w.drag((x, y), (x + 260.0, y));
    assert!(words(&w).size[0] > width + 200.0 && words(&w).size[1] < high);
    let (x, y) = w.at("chart-0-resize-w");
    w.drag((x, y), (x + 900.0, y));
    assert_eq!(words(&w).size[0], charts::words::LEAST);
    w.shortcut('z');
    w.shortcut('z');
    assert_eq!(words(&w).size, [width, high]);
    let before = words(&w).position.get();
    w.drag(w.at("chart-0"), (640.0, 560.0));
    assert_ne!(words(&w).position.get(), before);

    // Return goes on typing where all of it is selected. Escape keeps the new words.
    w.press(Key::Enter);
    w.keys("Net");
    w.press(Key::Escape);
    assert_eq!(words(&w).title.as_deref(), Some("Net"));
    assert!(words(&w).size[1] < high);
    w.shortcut('d');
    w.rt.frame(FRAME);
    assert_eq!(
        (
            w.rt.state.project().charts.len(),
            words(&w).title.as_deref()
        ),
        (2, Some("Net"))
    );

    // It stays when the last table goes.
    w.rt.update(|s, tx| {
        s.project_mut().chart = None;
        s.project_mut().selected = vec![0, 1];
        s.delete_tables(tx);
        s.leave(tx);
    });
    drop(w);
    let w = workspace.open();
    let p = w.rt.state.project();
    assert_eq!((p.tables.len(), p.charts.len()), (1, 2));
    assert_eq!(words(&w).title.as_deref(), Some("Net"));
}

#[test]
fn a_text_box_takes_styles_while_it_is_typed_and_keeps_them() {
    let workspace = persistence_tests::Workspace::new();
    let mut w = workspace.open();
    w.rt.click("inspector-toggle");
    w.rt.click("add-text");
    w.rt.frame(FRAME);
    let line = words(&w).size[1];
    // Neither a command nor a button in the inspector ends the typing.
    w.keys("Fair");
    w.shortcut('b');
    w.keys(" and");
    w.rt.click("bigger");
    w.rt.frame(FRAME);
    w.keys(" square");
    w.rt.click("words-fill-Yellow");
    w.rt.frame(FRAME);
    w.keys(".");
    assert!(w.rt.state.wording.is_some());
    w.press(Key::Escape);
    let style = words(&w).style;
    assert_eq!(words(&w).title.as_deref(), Some("Fair and square."));
    assert!(style.bold && style.points() > 20 && style.fill == Some(Tint::Yellow));
    assert!(words(&w).size[1] > line);
    // The tables have none of it, and each step can be taken back.
    let revenue = &w.rt.state.project().tables[0].sheet;
    assert!(!revenue.style(B2).bold && revenue.style(B2).fill.is_none());
    w.act("center");
    assert_eq!(words(&w).style.align, Some(HAlign::Center));
    w.shortcut('z');
    assert_eq!(words(&w).style, style);
    w.shortcut('z');
    assert_eq!((words(&w).title.as_deref(), words(&w).style), (None, style));
    w.act("redo");
    assert_eq!(words(&w).title.as_deref(), Some("Fair and square."));

    // One that is higher than any chart can be is saved as well, also while it is typed.
    let long = "Another line.\n".repeat(900);
    w.press(Key::Enter);
    w.rt.update(|s, tx| {
        s.wording.as_mut().unwrap().text = TextEdit::new(long.clone());
        s.leave(tx);
    });
    drop(w);
    let w = workspace.open();
    assert_eq!(
        (words(&w).title.as_ref(), words(&w).style),
        (Some(&long), style)
    );
    assert!(words(&w).size[1] > charts::MAX_SIZE[1]);
}

#[test]
fn what_is_typed_in_a_text_box_survives_buttons_and_deleting_it() {
    let mut w = Window::open();
    w.rt.click("inspector-toggle");
    w.rt.click("add-text");
    w.rt.frame(FRAME);
    w.keys("Fair");
    // These may take the keyboard away for a moment, but no key gets lost.
    let toggles = ["sidebar-toggle", "inspector-toggle", "inspector-toggle"];
    for button in toggles.iter().chain(&["zoom-in", "reset", "gather"]) {
        w.rt.click(button);
        w.rt.frame(FRAME);
        w.keys("!");
        let typed = &w.rt.state.wording.as_ref().unwrap().text.text;
        assert_eq!(typed, "Fair!", "{button}");
        w.rt.update(|_, tx| tx.blur());
        w.rt.frame(FRAME);
        w.press(Key::Backspace);
        assert_eq!(w.rt.state.project().charts.len(), 1, "{button}");
    }
    w.keys(" and square");
    w.rt.click("words-delete");
    w.rt.frame(FRAME);
    assert!(w.rt.state.project().charts.is_empty() && w.rt.state.wording.is_none());
    w.shortcut('z');
    assert_eq!(words(&w).title.as_deref(), Some("Fair and square"));

    // Adding one ends the choice of data for a chart.
    w.rt.click("table-0-title");
    w.rt.click("add-chart");
    w.rt.frame(FRAME);
    w.rt.click("chart-edit");
    w.rt.frame(FRAME);
    assert!(w.rt.state.chart_data.is_some());
    w.rt.click("add-text");
    w.rt.frame(FRAME);
    w.keys("Net");
    w.rt.click("table-0-B3");
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    assert!(p.cells_selected() && w.rt.state.chart_data.is_none());
    assert_eq!(words(&w).title.as_deref(), Some("Net"));
}

#[test]
fn a_style_goes_from_a_cell_to_others_and_to_a_text_box() {
    let mut w = Window::open();
    let alt = |w: &mut Window, c| {
        let mut ev = rune::KeyEvent::from(Key::Command(c));
        (ev.mods.cmd, ev.mods.alt) = (true, true);
        w.rt.key(ev);
        w.rt.frame(FRAME);
    };
    let style = |w: &Window, at| w.rt.state.project().tables[1].sheet.style(at);
    w.rt.click("table-0-B2");
    w.act("paste-style");
    assert!(w.rt.state.notice.is_some());
    for id in ["bold", "strike", "size:18", "center", "more-decimals"] {
        w.act(id);
    }
    alt(&mut w, 'c');
    // Every selected cell takes the look and keeps its value and number format.
    let before = style(&w, B2);
    w.drag(w.at("table-1-B2"), w.at("table-1-C4"));
    alt(&mut w, 'v');
    for at in [B2, Pos::new(2, 3)] {
        let style = style(&w, at);
        assert!(
            style.bold && style.strike && style.align == Some(HAlign::Center),
            "{at}"
        );
        assert_eq!((style.points(), style.format), (18, before.format));
        assert_eq!(style.decimals, before.decimals);
    }
    assert!(!style(&w, D5).bold);
    assert_eq!(w.rt.state.project().results.display(1, B2), "$12,000.00");
    w.shortcut('z');
    assert_eq!(style(&w, B2), before);

    // A text box takes it while someone is typing, and has one to give.
    w.rt.click("add-text");
    w.rt.frame(FRAME);
    w.keys("Total");
    alt(&mut w, 'v');
    w.keys("s");
    w.press(Key::Escape);
    assert_eq!(words(&w).title.as_deref(), Some("Totals"));
    assert!(words(&w).style.bold && words(&w).style.points() == 18);
    w.act("italic");
    w.act("copy-style");
    w.rt.click("table-1-D5");
    w.act("paste-style");
    assert!(style(&w, D5).italic && style(&w, D5).bold);

    // Tables give theirs to other tables, and to nothing else.
    w.rt.click("table-0-title");
    w.act("banded");
    w.act("copy-style");
    w.rt.click("table-1-A1");
    let cell = style(&w, Pos::new(0, 0));
    w.act("paste-style");
    assert_eq!(style(&w, Pos::new(0, 0)), cell);
    w.rt.click("table-1-title");
    w.act("paste-style");
    let p = w.rt.state.project();
    assert!(p.tables[1].banded && p.tables[1].tint == p.tables[0].tint);
    assert_eq!(p.tables[1].name, "Summary");
}
