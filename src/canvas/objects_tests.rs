use super::*;
use crate::engine::HAlign;

const D2: Pos = Pos::new(3, 1);

impl Window {
    fn names(&self) -> Vec<&str> {
        let p = self.rt.state.project();
        p.tables.iter().map(|t| t.name.as_str()).collect()
    }

    fn nth(&self, i: usize) -> &Table {
        &self.rt.state.project().tables[i]
    }
}

#[test]
fn deleting_a_table_breaks_only_what_read_it_and_undo_restores_everything() {
    let mut w = Window::open();
    for title in ["table-0-title", "table-1-title"] {
        w.rt.click(title);
        w.rt.click("add-chart");
        w.rt.frame(FRAME);
    }
    let shown = |w: &Window, i| w.rt.state.project().results.display(i, B2);
    w.rt.click("table-0-title");
    w.press(Key::Backspace);
    assert_eq!(w.names(), ["Summary"]);
    assert_eq!(w.nth(0).sheet.input(B2), TOTAL);
    assert_eq!(shown(&w, 0), "#REF!");
    let charts = &w.rt.state.project().charts;
    assert!(charts[0].unlinked);
    assert_eq!((charts[1].table, charts[1].unlinked), (0, false));
    w.shortcut('z');
    assert_eq!(w.names(), ["Revenue", "Summary"]);
    assert_eq!(shown(&w, 1), "$12,000.00");
    let charts = &w.rt.state.project().charts;
    assert_eq!((charts[0].table, charts[0].unlinked), (0, false));
    assert_eq!((charts[1].table, charts[1].unlinked), (1, false));
}

#[test]
fn a_deletion_says_what_it_left_without_an_answer_until_someone_moves_on() {
    let said = |w: &Window| w.rt.state.said.as_ref().map(|said| said.message.clone());
    let mut w = Window::open();
    w.rt.click("table-0-title");
    w.rt.click("add-chart");
    w.rt.frame(FRAME);
    w.rt.click("table-0-title");
    w.press(Key::Backspace);
    let message = "Deleted “Revenue”. 4 formulas and 1 chart still used it.";
    assert_eq!(said(&w).as_deref(), Some(message));
    // Going back and forward says which way the table went.
    w.shortcut('z');
    assert_eq!(said(&w).as_deref(), Some("Brought back “Revenue”."));
    w.rt.update(|s, tx| s.undo(true, tx));
    assert_eq!(said(&w).as_deref(), Some("Removed “Revenue”."));
    w.rt.frame(9.0);
    assert_eq!(said(&w), None);
    w.shortcut('z');

    // Moving on is enough, without waiting.
    w.rt.click("table-1-title");
    w.press(Key::Backspace);
    assert_eq!(said(&w).as_deref(), Some("Deleted “Summary”."));
    w.rt.click("table-0-B2");
    w.rt.frame(FRAME);
    assert_eq!(said(&w), None);
    w.keys("5\n");
    w.shortcut('z');
    assert_eq!(said(&w).as_deref(), Some("Undid a change to “Revenue”."));
    w.drag(w.at("table-0-B4"), w.at("table-0-C5"));
    assert!(w.rt.find("selection-totals").is_some());
    w.shortcut('b');
    w.shortcut('z');
    assert!(said(&w).is_some());
    assert!(w.rt.find("selection-totals").is_none());
    w.keys("7\x1b");
    assert_eq!(said(&w), None);

    // Cut tables are on the clipboard, not gone.
    w.rt.click("table-0-title");
    w.shortcut('x');
    assert_eq!((w.names(), said(&w)), (vec!["Table1"], None));
}

#[test]
fn deleting_every_table_leaves_a_blank_one_that_can_be_saved() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-title");
    w.shortcut('a');
    w.press(Key::Delete);
    assert_eq!(w.names(), ["Table1"]);
    assert!(w.nth(0).sheet.cells().is_empty());
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    assert_eq!(w.names(), ["Table1"]);
    w.rt.click("table-0-B2");
    w.keys("4\n");
    assert_eq!(w.nth(0).sheet.input(B2), "4");
}

#[test]
fn copied_tables_keep_formulas_and_styles_and_take_a_free_name_anywhere() {
    let mut w = Window::open();
    w.rt.click("table-0-title");
    w.shortcut('c');
    w.shortcut('v');
    assert_eq!(w.names(), ["Revenue", "Summary", "Revenue copy"]);
    assert_eq!(w.rt.state.project().selected, [2]);
    let at = |w: &Window, i: usize| w.nth(i).position.get();
    let [x, y] = at(&w, 0);
    assert_eq!(at(&w, 2), [x + 24.0, y + 24.0]);
    w.shortcut('v');
    assert_eq!(w.names()[3], "Revenue copy 2");
    assert_eq!(at(&w, 3), [x + 48.0, y + 48.0]);
    let ids: std::collections::HashSet<_> =
        w.rt.state.project().tables.iter().map(|t| t.id).collect();
    assert_eq!(ids.len(), 4);

    w.rt.click("new-canvas");
    w.keys("Copy\n");
    w.rt.click("table-0-title");
    w.shortcut('v');
    assert_eq!(w.names(), ["Table1", "Revenue"]);
    let t = w.nth(1);
    assert_eq!(t.sheet.input(D2), "=B2-C2");
    assert_eq!(t.sheet.style(Pos::new(1, 0)).align, Some(HAlign::Right));
    assert_eq!(w.rt.state.project().results.display(1, D2), "$2,900.00");
    // Copying cells afterwards makes a paste about cells again.
    w.rt.click("table-1-B2");
    w.shortcut('c');
    w.rt.click("table-0-B2");
    w.shortcut('v');
    assert_eq!(w.nth(0).sheet.input(B2), "$4800");
    assert_eq!(w.names().len(), 2);
}

#[test]
fn tables_copied_together_keep_reading_each_other_under_new_names() {
    let mut w = Window::open();
    w.rt.click("new-canvas");
    w.keys("Copy\n");
    w.rt.click("table-0-rename");
    w.keys("Revenue\n");
    w.rt.click("table-0-B2");
    w.keys("99\n");
    w.keys("5\n");
    w.rt.click("project-0");
    w.rt.click("table-0-title");
    w.shortcut('a');
    w.shortcut('c');
    w.rt.click("project-1");
    w.rt.click("table-0-title");
    w.shortcut('v');
    assert_eq!(w.names(), ["Revenue", "Revenue copy", "Summary"]);
    assert_eq!(w.nth(2).sheet.input(B2), "=SUM('Revenue copy'::B2:B5)");
    let shown = |w: &Window, i| w.rt.state.project().results.display(i, B2);
    assert_eq!(shown(&w, 2), "$12,000.00");
    // The names shift again when one copy takes the name another is leaving.
    w.shortcut('c');
    w.shortcut('v');
    assert_eq!(w.names()[3..], ["Revenue copy 2", "Summary copy"]);
    assert_eq!(w.nth(4).sheet.input(B2), "=SUM('Revenue copy 2'::B2:B5)");
    assert_eq!(w.nth(2).sheet.input(B2), "=SUM('Revenue copy'::B2:B5)");

    // Copying a total replaces the tables on the clipboard.
    w.drag(w.at("table-0-B2"), w.at("table-0-B3"));
    w.menu("table-0-B2", "copy-stat-count");
    w.rt.click("table-0-C2");
    w.shortcut('v');
    assert_eq!(w.names().len(), 5);
    assert_eq!(w.nth(0).sheet.input(Pos::new(2, 1)), "2");
}

#[test]
fn a_cut_table_returns_to_its_place_and_its_readers_recover() {
    let mut w = Window::open();
    let at = w.nth(0).position.get();
    w.menu("table-0-title", "cut");
    assert_eq!(w.names(), ["Summary"]);
    w.shortcut('v');
    assert_eq!(w.names(), ["Summary", "Revenue"]);
    assert_eq!(w.nth(1).position.get(), at);
    assert_eq!(w.rt.state.project().results.display(0, B2), "$12,000.00");
}

#[test]
fn rows_from_another_app_become_a_table_when_a_table_is_selected() {
    let (mut s, mut tx) = (Canvas::new(), Tx::default());
    s.viewport = [1000.0, 700.0];
    s.project_mut().selected = vec![0];
    s.paste("Item\tQty\r\nPens\t9\r\n", &mut tx);
    let p = s.project();
    let t = &p.tables[2];
    assert_eq!((t.name.as_str(), t.cols, t.rows), ("Table1", 2, 2));
    assert_eq!(t.sheet.input(B2), "9");
    assert_eq!(p.selected, [2]);

    // Nothing is added when it can't fit.
    let wide = vec!["1"; 101].join("\t");
    s.paste(&wide, &mut tx);
    assert_eq!(s.project().tables.len(), 3);
    assert!(s.notice.is_some());
}

#[test]
fn duplicate_and_arrow_keys_work_on_whole_tables_and_charts() {
    let mut w = Window::open();
    w.rt.click("table-1-title");
    w.shortcut('d');
    assert_eq!(w.names(), ["Revenue", "Summary", "Summary copy"]);
    // An unqualified formula reads its own table. A qualified one still reads the original.
    assert_eq!(w.nth(2).sheet.input(B2), TOTAL);
    let [x, y] = w.nth(2).position.get();
    w.press(Key::Right);
    let mut far: rune::KeyEvent = Key::Up.into();
    far.mods.shift = true;
    w.rt.key(far);
    w.rt.frame(FRAME);
    assert_eq!(w.nth(2).position.get(), [x + 1.0, y - 10.0]);

    w.rt.click("table-0-title");
    w.rt.click("add-chart");
    w.rt.frame(FRAME);
    w.rt.click("chart-type-scatter");
    w.rt.frame(FRAME);
    w.shortcut('d');
    let p = w.rt.state.project();
    assert_eq!((p.charts.len(), p.chart), (2, Some(1)));
    assert_ne!(p.charts[0].position.get(), p.charts[1].position.get());
    assert_eq!(p.charts[1].kind, charts::ChartKind::Scatter);
    w.shortcut('z');
    assert_eq!(w.rt.state.project().charts.len(), 1);
    w.rt.click("chart-type-column");
    w.rt.frame(FRAME);
    w.shortcut('z');
    assert_eq!(
        w.rt.state.project().charts[0].kind,
        charts::ChartKind::Scatter
    );
}
