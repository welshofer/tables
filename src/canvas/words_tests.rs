use super::*;
use charts::Chart;

fn words(w: &Window) -> &Chart {
    w.rt.state.project().charts.last().unwrap()
}

impl Window {
    fn act(&mut self, id: &str) {
        self.rt.update(|s, tx| s.act(id, tx));
        self.rt.frame(FRAME);
    }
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
