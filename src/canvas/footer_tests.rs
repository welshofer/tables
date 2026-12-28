use super::*;

const A2: Pos = Pos::new(0, 1);
const A5: Pos = Pos::new(0, 4);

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
