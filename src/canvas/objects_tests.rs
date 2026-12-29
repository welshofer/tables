use super::*;
use crate::engine::{HAlign, Value};
use std::{cell::RefCell, rc::Rc};

fn object_key(w: &mut Window, command: char) {
    let mut key = KeyEvent::from(Key::Command(command));
    key.mods = Mods {
        logo: true,
        ..Mods::CMD
    };
    w.rt.key(key);
    w.rt.frame(FRAME);
    w.rt.frame(FRAME);
}

#[test]
fn fc4a_single_objects_copy_cut_and_paste_here_and_on_another_canvas() {
    let mut failed = Vec::new();
    for command in ["add-chart", "add-text", "shape-oval", "add-plot"] {
        for cut in [false, true] {
            for other in [false, true] {
                let mut w = Window::open();
                let clip = rune::clipboard::memory();
                w.rt.use_clipboard(&clip);
                w.rt.click("table-0-B2");
                w.choose(command);
                if w.rt.state.wording.is_some() {
                    w.press(Key::Escape);
                }
                let before = w.rt.state.project().charts[0].clone();
                w.rt.update(|_, tx| tx.copy("Old clipboard"));
                object_key(&mut w, if cut { 'x' } else { 'c' });
                if clip.text().is_some_and(|t| t.as_str() == "Old clipboard")
                    || w.rt.state.project().charts.len() != usize::from(!cut)
                {
                    failed.push((command, cut, other));
                    continue;
                }
                if cut {
                    w.shortcut('z');
                    assert_eq!(w.rt.state.project().charts[0].id, before.id);
                    w.choose("redo");
                    assert!(w.rt.state.project().charts.is_empty());
                }
                if other {
                    w.shortcut('n');
                    w.keys("Destination\n");
                }
                object_key(&mut w, 'v');
                let p = w.rt.state.project();
                let pasted = p.charts.last().unwrap();
                assert_eq!(p.charts.len(), if other || cut { 1 } else { 2 });
                assert_ne!(pasted.id, before.id);
                assert_eq!(
                    (pasted.kind, &pasted.title, &pasted.shape),
                    (before.kind, &before.title, &before.shape)
                );
                assert_eq!(
                    pasted.plot.as_ref().map(|p| p.title()),
                    before.plot.as_ref().map(|p| p.title())
                );
                if command == "add-chart" {
                    assert_eq!(pasted.unlinked, other);
                    if !other {
                        assert_eq!(pasted.range, before.range);
                        assert_eq!(pasted.table, before.table);
                    }
                }
                w.shortcut('z');
                assert_eq!(
                    w.rt.state.project().charts.len(),
                    if other || cut { 0 } else { 1 }
                );
                w.choose("redo");
                assert_eq!(
                    w.rt.state.project().charts.len(),
                    if other || cut { 1 } else { 2 }
                );
            }
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}

#[test]
fn fc4a_copy_and_cut_wait_for_chart_data_to_be_kept_or_canceled() {
    for cut in [false, true] {
        let mut w = Window::open();
        let clip = rune::clipboard::memory();
        w.rt.use_clipboard(&clip);
        w.drag(w.at("table-0-B2"), w.at("table-0-B4"));
        w.choose("add-chart");
        let before = w.rt.state.project().charts[0].clone();
        w.rt.update(|_, tx| tx.copy("Keep this clipboard"));
        w.rt.click("chart-edit");
        w.drag(w.at("table-1-A1"), w.at("table-1-B3"));
        let draft = w.rt.state.chart_data;
        object_key(&mut w, if cut { 'x' } else { 'c' });
        assert_eq!(clip.text().unwrap().as_str(), "Keep this clipboard");
        assert_eq!(w.rt.state.chart_data, draft);
        assert_eq!(w.rt.state.project().charts.len(), 1);
        let c = &w.rt.state.project().charts[0];
        assert_eq!(
            (c.id, c.table, c.range),
            (before.id, before.table, before.range)
        );
        assert!(w.rt.state.notice.unwrap().contains("Edit Data"));
        w.rt.click("chart-apply");
        object_key(&mut w, 'c');
        assert!(w.rt.state.notice.is_none());
        object_key(&mut w, 'v');
        let p = w.rt.state.project();
        assert_eq!(p.charts.len(), 2);
        assert_eq!(p.charts[1].table, 1);
        assert_eq!(p.charts[1].range.to_string(), "A1:B3");
        assert!(!p.charts[1].unlinked);
    }
}

#[test]
fn fc4a_structural_undo_does_not_revalidate_a_chart_source() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.choose("add-chart");
    object_key(&mut w, 'c');
    w.rt.click("jump-table-0");
    w.rt.click("table-0-B2");
    w.choose("col-right");
    w.shortcut('z');
    object_key(&mut w, 'v');
    assert!(w.rt.state.project().charts[1].unlinked);
}

#[test]
fn fc4a_cross_canvas_undo_keeps_a_single_charts_original_source() {
    for cut in [false, true] {
        for earlier_structure in [false, true] {
            let mut w = Window::open();
            w.shortcut('n');
            w.keys("Destination\n");
            w.rt.click("project-0");
            w.rt.click("table-0-B2");
            if earlier_structure {
                w.choose("col-right");
                w.shortcut('z');
            }
            w.choose("add-chart");
            let before = w.rt.state.project().charts[0].clone();
            object_key(&mut w, if cut { 'x' } else { 'c' });
            w.rt.click("project-1");
            if !cut {
                object_key(&mut w, 'v');
            }
            w.shortcut('z');
            if cut {
                w.rt.click("project-1");
                w.choose("redo");
            }
            w.rt.click("project-0");
            object_key(&mut w, 'v');
            let p = w.rt.state.project();
            let pasted = p.charts.last().unwrap();
            assert!(!pasted.unlinked, "{cut} {earlier_structure}");
            assert_eq!((pasted.table, pasted.range), (before.table, before.range));
            assert_ne!(pasted.id, before.id);
        }
    }
}

#[test]
fn fc4a_copying_selected_words_does_not_paste_the_cached_text_box() {
    for (selected, cut) in [(true, false), (true, true), (false, false)] {
        let mut w = Window::open();
        w.choose("add-text");
        w.keys("Heading");
        w.press(Key::Escape);
        object_key(&mut w, 'c');
        object_key(&mut w, 'v');
        w.press(Key::Enter);
        if selected {
            w.shortcut('a');
        } else {
            w.rt.update(|s, _| {
                let text = &mut s.wording.as_mut().unwrap().text;
                text.set_caret(text.text.len());
            });
        }
        object_key(&mut w, if cut { 'x' } else { 'c' });
        w.press(Key::Escape);
        w.rt.click("jump-table-0");
        w.rt.click("table-0-B2");
        object_key(&mut w, 'v');
        assert_eq!(
            w.rt.state.project().charts.len(),
            if selected { 2 } else { 3 }
        );
        if selected {
            assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "Heading");
        }
    }
}

#[test]
fn fc4a_a_locked_text_box_copies_but_does_not_cut_and_its_paste_reopens() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    let clip = rune::clipboard::memory();
    w.rt.use_clipboard(&clip);
    w.choose("add-text");
    w.keys("Copied words");
    w.press(Key::Escape);
    w.choose("lock");
    let old = w.rt.state.project().charts[0].id;
    object_key(&mut w, 'c');
    let text = clip.text().unwrap();
    object_key(&mut w, 'x');
    assert_eq!(w.rt.state.project().charts.len(), 1);
    assert_eq!(clip.text().unwrap(), text);
    w.shortcut('n');
    w.keys("Destination\n");
    object_key(&mut w, 'v');
    assert_ne!(w.rt.state.project().charts[0].id, old);
    drop(w);
    let w = file.open();
    assert_eq!(
        w.rt.state.project().charts[0].title.as_deref(),
        Some("Copied words")
    );
    assert!(w.rt.state.project().charts[0].locked);
}

#[test]
fn fc4a_a_single_object_clipboard_does_not_block_empty_row_preview() {
    let mut w = Window::open();
    let i = w.with_table("Rows", &[["Name"], ["One"], [""]]);
    w.choose("shape-oval");
    object_key(&mut w, 'c');
    w.rt.click(&format!("jump-table-{i}"));
    w.rt.click(&format!("table-{i}-A2"));
    w.choose("empty-rows");
    assert!(w.rt.state.duplicates.is_some());
}

pub(super) fn html_clipboard(w: &mut Window) -> rune::clipboard::ClipboardContent {
    let result = Rc::new(RefCell::new(None));
    let read = result.clone();
    w.rt.update(|_, tx| {
        tx.read_clipboard(move |_: &mut Canvas, content, _| {
            *read.borrow_mut() = Some(content.clone())
        });
    });
    w.rt.frame(FRAME);
    w.rt.frame(FRAME);
    result.borrow_mut().take().unwrap()
}

#[test]
fn html_copy_cells_keep_plain_text_display_formats_and_escaped_text() {
    let mut w = Window::open();
    let a2 = Pos::new(0, 1);
    let value = "<b>& \"é\"\nLine";
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].sheet.enter(a2, value);
        p.tables[0].sheet.set_note(a2, Some("Private note."));
        p.tables[0].sheet.restyle(Rect::cell(a2), |style| {
            style.bold = true;
            style.italic = true;
            style.underline = true;
            style.fill = Some(Tint::Black);
            style.color = Some(Tint::White);
            style.align = Some(crate::engine::sheet::HAlign::Center);
            style.size = Some(16);
        });
        p.tables[0].sheet.enter(B2, "1234.5");
        p.tables[0].sheet.restyle(Rect::cell(B2), |style| {
            style.format = Format::Currency;
            style.decimals = Some(2);
        });
        p.recalculate();
    });
    w.rt.frame(FRAME);
    w.drag(w.at("table-0-A2"), w.at("table-0-B2"));
    w.shortcut('c');
    let content = html_clipboard(&mut w);
    assert!(content.text().contains("<b>&") && content.text().contains("$1,234.50"));
    let html = content.html().unwrap();
    assert!(html.contains("&lt;b&gt;&amp; &quot;é&quot;<br>Line"));
    assert!(html.contains("font-weight:700") && html.contains("font-style:italic"));
    assert!(html.contains("background-color:#000000") && html.contains("color:#ffffff"));
    assert!(html.contains("text-align:center") && html.contains("font-size:16pt"));
    assert!(html.contains("$1,234.50") && !html.contains("Private note."));
    w.rt.click("table-0-A4");
    w.shortcut('v');
    let p = w.rt.state.project();
    assert_eq!(p.results.value(0, Pos::new(0, 3)), Value::text(value));
    assert_eq!(
        p.tables[0].sheet.note(Pos::new(0, 3)),
        Some("Private note.")
    );
    assert!(p.tables[0].sheet.style(Pos::new(0, 3)).bold);
    w.shortcut('z');
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(0, 3)),
        "Wholesale"
    );
}

#[test]
fn html_copy_whole_tables_excludes_hidden_data_and_preserves_cut_tables() {
    let mut w = Window::open();
    w.rt.update(|s, tx| {
        let p = s.project_mut();
        p.tables[0].hidden_rows.insert(2);
        p.tables[0].hidden_cols.insert(2);
        p.selected = vec![0];
        p.recalculate();
        tx.blur();
    });
    w.shortcut('c');
    let content = html_clipboard(&mut w);
    let html = content.html().unwrap();
    assert_eq!(html.matches("<tr>").count(), 5);
    assert!(html.contains("<th") && html.contains("Channel") && html.contains("Total"));
    assert!(!html.contains("Retail") && !html.contains(">Costs<"));
    assert!(!html.contains("=SUM") && !content.text().contains("Retail"));
    w.rt.update(|s, tx| {
        s.project_mut().selected = vec![1];
        tx.blur();
    });
    w.shortcut('x');
    assert_eq!(w.rt.state.project().tables.len(), 1);
    assert!(html_clipboard(&mut w).html().is_some());
    w.shortcut('v');
    assert_eq!(w.rt.state.project().tables.len(), 2);
    assert!(
        w.rt.state.project().tables[1]
            .sheet
            .input(B2)
            .contains("SUM")
    );
}

#[test]
fn html_copy_blank_cells_and_multiple_tables_keep_their_structure() {
    let mut w = Window::open();
    let a2 = Pos::new(0, 1);
    w.rt.update(|s, _| {
        s.project_mut().tables[0].sheet.enter(a2, "");
        s.project_mut().tables[0]
            .sheet
            .restyle(Rect::cell(a2), |style| style.bold = true);
        s.project_mut().recalculate();
    });
    w.rt.frame(FRAME);
    w.rt.click("table-0-A2");
    w.shortcut('c');
    let content = html_clipboard(&mut w);
    assert!(content.text().is_empty());
    let html = content.html().unwrap();
    assert_eq!(html.matches("<td").count(), 1);
    assert!(html.contains("</td>") && html.contains("font-weight:700"));
    w.rt.update(|s, tx| {
        s.project_mut().selected = vec![0, 1];
        tx.blur();
    });
    w.shortcut('c');
    let content = html_clipboard(&mut w);
    assert_eq!(content.html().unwrap().matches("<table").count(), 2);
    assert!(content.text().contains("\n\n") && w.rt.state.table_clip.is_some());
}

const D2: Pos = Pos::new(3, 1);

fn object_counts(w: &Window) -> (usize, usize) {
    let p = w.rt.state.project();
    (p.tables.len(), p.charts.len())
}

#[test]
fn mixed_clipboard_duplicates_every_kind_preserves_sources_order_and_reopens() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-title");
    w.act("add-chart");
    w.act("add-text");
    w.keys("Heading\x1b");
    w.act("shape-oval");
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.select_objects(p.layer_order());
    });
    let order = w.rt.state.project().layer_order();
    let at = w.rt.state.project().tables[0].position.get();
    w.shortcut('d');
    let p = w.rt.state.project();
    assert_eq!(object_counts(&w), (4, 6));
    assert_eq!(p.charts[3].table, 2);
    assert_eq!(p.tables[2].position.get(), at.map(|v| v + 24.0));
    assert_eq!(p.charts[4].title.as_deref(), Some("Heading"));
    assert!(p.tables[3].sheet.input(B2).contains("Revenue copy"));
    let selected = p.object_selection();
    assert_eq!(&p.layer_order()[5..], selected);
    w.shortcut('z');
    assert_eq!(object_counts(&w), (2, 3));
    assert_eq!(w.rt.state.project().layer_order(), order);
    w.act("redo");
    drop(w);
    let w = file.open();
    assert_eq!(object_counts(&w), (4, 6));
}

#[test]
fn mixed_clipboard_cross_canvas_paste_keeps_copied_sources_and_unlinks_missing_ones() {
    for cells in [false, true] {
        let mut w = Window::open();
        let clipboard = rune::clipboard::memory();
        w.rt.use_clipboard(&clipboard);
        w.rt.click("table-0-title");
        w.act("add-chart");
        w.act("shape-rectangle");
        w.rt.update(|s, _| {
            let p = s.project_mut();
            p.select_objects(
                p.charts
                    .iter()
                    .map(|c| layers::Layer::Chart(c.id))
                    .collect(),
            );
        });
        w.rt.click("canvas-search");
        w.keys("Query");
        w.shortcut('a');
        w.shortcut('c');
        w.act("delete");
        assert_eq!(w.rt.state.project().charts.len(), 2);
        assert_eq!(clipboard.text().unwrap().as_str(), "Query");
        w.rt.click("clear-search");
        w.press(Key::Tab);
        w.shortcut('c');
        assert!(clipboard.text().unwrap().contains("Revenue"));
        w.shortcut('n');
        w.keys("Destination\n");
        w.shortcut('v');
        let p = w.rt.state.project();
        assert_eq!((p.charts.len(), p.object_selection().len()), (2, 2));
        assert!(p.charts[0].unlinked);
        assert!(p.charts[1].shape.is_some());
        w.rt.click("project-0");
        w.rt.update(|s, _| {
            let p = s.project_mut();
            let mut all = p.layer_order();
            all.retain(|l| *l != layers::Layer::Table(p.tables[1].id));
            p.select_objects(all);
        });
        w.shortcut('c');
        w.rt.click("project-1");
        let source = w.rt.state.project().tables.len();
        w.shortcut('v');
        let p = w.rt.state.project();
        assert_eq!(p.charts[2].table, source);
        assert!(!p.charts[2].unlinked);
        w.shortcut('z');
        assert_eq!(w.rt.state.project().charts.len(), 2);
        w.rt.click("project-0");
        let rows = ["Quarter", "Q1", "Q2", "Q3", "Q4"].map(|q| [q, "10"]);
        let source = w.with_table("Quarters", &rows);
        w.go(source, 0, 1);
        w.rt.update(|s, _| {
            let p = s.project_mut();
            p.charts[0].table = source;
            p.charts[0].range = Rect::new(Pos::new(0, 1), Pos::new(1, 3));
            p.charts[0].whole = [false; 2];
            p.select_objects(
                p.charts
                    .iter()
                    .map(|c| layers::Layer::Chart(c.id))
                    .collect(),
            );
        });
        w.shortcut('c');
        let key = |part| format!("table-{source}-{part}");
        if cells {
            w.drag(w.at(&key("A2")), w.at(&key("B4")));
            let from = w.at(&key("move-cells-top"));
            w.drag(from, w.at(&key("A3")));
        } else {
            w.drag(w.at(&key("row-1")), w.at(&key("row-3")));
            w.act("move-rows-down");
        }
        w.shortcut('v');
        assert!(w.rt.state.project().charts[2].unlinked);
        let before = object_counts(&w);
        w.rt.paste("A\tB\n1\t2");
        w.rt.frame(FRAME);
        w.press(Key::Delete);
        assert_eq!(object_counts(&w), before);
    }
}

#[test]
fn mixed_clipboard_cut_delete_lock_undo_and_pivots_are_atomic() {
    let mut w = Window::open();
    let clipboard = rune::clipboard::memory();
    w.rt.use_clipboard(&clipboard);
    w.rt.update(|_, tx| tx.copy("Keep this clipboard."));
    w.rt.click("table-0-title");
    w.act("add-chart");
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.select_objects(vec![
            layers::Layer::Table(p.tables[0].id),
            layers::Layer::Chart(p.charts[0].id),
        ]);
        p.tables[0].locked = true;
    });
    w.shortcut('x');
    w.press(Key::Delete);
    assert_eq!(object_counts(&w), (2, 1));
    assert_eq!(clipboard.text().unwrap().as_str(), "Keep this clipboard.");
    w.rt.update(|s, _| s.project_mut().tables[0].locked = false);
    let mut strike: KeyEvent = Key::Command('x').into();
    strike.mods.shift = true;
    strike.mods.cmd = true;
    w.rt.key(strike);
    assert_eq!(object_counts(&w), (2, 1));
    assert_eq!(clipboard.text().unwrap().as_str(), "Keep this clipboard.");
    w.shortcut('x');
    assert_eq!(object_counts(&w), (1, 0));
    w.shortcut('z');
    w.shortcut('v');
    assert_eq!(object_counts(&w), (3, 2));
    assert_eq!(w.rt.state.project().charts[1].table, 2);
    w.shortcut('z');
    w.act("delete");
    assert_eq!(object_counts(&w), (1, 0));
    w.shortcut('z');
    w.rt.click("table-0-title");
    w.act("add-pivot");
    w.act("add-chart");
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.select_objects(vec![
            layers::Layer::Chart(p.charts[0].id),
            layers::Layer::Chart(p.charts[1].id),
        ]);
    });
    w.shortcut('d');
    assert!(!w.rt.state.project().charts[3].unlinked);
    w.shortcut('z');
    w.shortcut('c');
    w.act("fit");
    w.rt.click("table-2-title");
    w.act("plain-table");
    w.shortcut('v');
    assert!(w.rt.state.project().charts[3].unlinked);
    w.shortcut('z');
    w.shortcut('z');
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.select_objects(vec![
            layers::Layer::Chart(p.charts[1].id),
            layers::Layer::Table(p.tables[2].id),
        ]);
    });
    w.shortcut('x');
    assert_eq!(object_counts(&w), (3, 2));
    w.shortcut('d');
    assert_eq!(object_counts(&w), (3, 2));
    w.shortcut('k');
    w.keys("Delete\n");
    assert_eq!(object_counts(&w), (2, 1));
}

#[test]
fn tables_from_cells_review_inferred_totals_keep_visible_amounts() {
    let mut w = Window::open();
    w.go(0, 1, 5);
    w.rt.update(|s, _| {
        s.project_mut().tables[0].hidden_rows.insert(2);
    });
    w.act("delete");
    w.act("total-sum");
    assert!(!w.rt.state.project().tables[0].footer);
    w.go(0, 0, 0);
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(1, 5)));
    w.act("table-from-selection");
    assert_eq!(
        w.rt.state.project().results.value(2, Pos::new(1, 4)),
        Value::Num(8800.0)
    );
}

#[test]
fn tables_from_cells_review_keep_every_visible_footer_amount() {
    let mut w = Window::open();
    w.go(0, 1, 5);
    w.act("footer");
    w.rt.update(|s, _| {
        s.project_mut().tables[0].hidden_rows.insert(2);
    });
    w.act("delete");
    w.act("total-sum");
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(1, 5)),
        "=SUM(B2:B2,B4:B5)"
    );
    w.go(0, 0, 0);
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(1, 5)));
    w.act("table-from-selection");
    assert_eq!(
        w.rt.state.project().results.value(2, Pos::new(1, 4)),
        Value::Num(8800.0)
    );
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].sheet.enter(Pos::new(1, 0), "2026");
        p.recalculate();
    });
    w.go(0, 0, 0);
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(1, 5)));
    w.act("table-from-selection");
    assert_eq!(
        w.rt.state.project().results.value(3, Pos::new(1, 4)),
        Value::Num(8800.0)
    );
}

#[test]
fn tables_from_cells_review_default_rows_transpose_and_grow_automatically() {
    let mut w = Window::open();
    w.go(0, 0, 1);
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(0, 2)));
    w.act("table-from-selection");
    w.act("transpose-table");
    assert_eq!(
        (
            w.rt.state.project().tables[2].cols,
            w.rt.state.project().tables[2].rows
        ),
        (2, 1)
    );
    w.go(2, 0, 0);
    w.act("wrap");
    let name = w.rt.state.project().tables[2].name.clone();
    w.agent("write_cells", serde_json::json!({
        "table": name, "start": "A1", "rows": [["More words to make this row grow. ".repeat(12)]]
    })).unwrap();
    assert!(w.rt.state.project().tables[2].height(0) > view::CELL_H);
}

#[test]
fn tables_from_cells_copy_formulas_look_notes_clipboard_and_undo() {
    let mut w = Window::open();
    let clipboard = rune::clipboard::memory();
    w.rt.use_clipboard(&clipboard);
    w.rt.set_system_screen_reader(true);
    w.go(0, 0, 4);
    w.shortcut('x');
    let copied = clipboard.text().unwrap();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[0];
        t.sheet.set_width(1, 130.0);
        t.heights.insert(1, 50.0);
        let mut cell = t.sheet.cell(B2).cloned().unwrap();
        cell.note = Some("Receipt".into());
        t.sheet.put(B2, cell);
        t.rules.push(rules::Rule {
            area: [1, 3, 1, 3],
            test: rules::Test::More,
            values: vec!["0".into()],
            fill: Some(Tint::Green),
            color: None,
            bold: false,
        });
        p.recalculate();
    });
    w.go(0, 1, 1);
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(3, 3)));
    let before = w.rt.state.project().tables[0].clone();
    w.shortcut('k');
    w.keys("new table from selection\n");
    let p = w.rt.state.project();
    let t = &p.tables[2];
    assert_eq!((t.cols, t.rows, t.sheet.header), (3, 3, false));
    assert_eq!(t.sheet.input(Pos::new(2, 0)), "=A1-B1");
    assert_eq!(p.results.value(2, Pos::new(2, 0)), Value::Num(2900.0));
    assert_eq!(t.sheet.note(Pos::new(0, 0)), Some("Receipt"));
    assert_eq!(t.sheet.style(Pos::new(0, 0)).fill, Some(Tint::Green));
    assert_eq!((t.sheet.width(0), t.height(0)), (130.0, 50.0));
    assert!(before.same(&p.tables[0]));
    assert_eq!(clipboard.text().unwrap(), copied);
    assert!(w.rt.state.cut_from(0));
    assert!(
        w.rt.take_announcements()
            .iter()
            .any(|(text, _)| text.contains("from 9 cells"))
    );
    w.go(2, 0, 0);
    w.shortcut('v');
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(0, 4)),
        ""
    );
    assert_eq!(
        w.rt.state.project().tables[2].sheet.input(Pos::new(0, 0)),
        "Events"
    );
    w.shortcut('z');
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables.len(), 2);
    assert!(before.same(&w.rt.state.project().tables[0]));
}

#[test]
fn tables_from_cells_keep_visible_headers_footers_and_reopen() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.go(0, 0, 0);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[0];
        (t.footer, t.header_col, t.freeze_row, t.freeze_col, t.locked) =
            (true, true, true, true, true);
        t.hidden_rows.insert(2);
        p.far = Some(Pos::new(1, 5));
        p.refresh();
    });
    w.act("table-from-selection");
    let id = w.rt.state.project().tables[2].id;
    let t = &w.rt.state.project().tables[2];
    assert_eq!(
        (t.cols, t.rows, t.sheet.header, t.footer, t.header_col),
        (2, 5, true, true, true)
    );
    assert!(t.freeze_row && t.freeze_col && !t.locked && t.hidden_rows.is_empty());
    assert_eq!(t.sheet.input(Pos::new(0, 2)), "Wholesale");
    assert_eq!(
        w.rt.state.project().results.value(2, Pos::new(1, 4)),
        Value::Num(8800.0)
    );
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables.len(), 2);
    w.act("redo");
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    let t = &w.rt.state.project().tables[2];
    assert_eq!(t.id, id);
    assert_eq!(
        (t.cols, t.rows, t.sheet.header, t.footer),
        (2, 5, true, true)
    );
}

#[test]
fn tables_from_cells_drag_previews_scrolls_and_preserves_clicks_and_cancel() {
    for zoom in [0.5, 1.0, 2.0] {
        let mut w = Window::open();
        w.go(0, 1, 1);
        w.rt.update(|s, _| {
            let p = s.project_mut();
            p.zoom = zoom;
            p.pan_to([12.0 / zoom; 2]);
            p.far = Some(Pos::new(2, 2));
            (p.tables[0].freeze_row, p.tables[0].freeze_col) = (true, true);
        });
        w.rt.frame(FRAME);
        let (x, y) = w.at("table-0-move-cells-top");
        w.rt.pointer_down(x, y);
        w.rt.frame(FRAME);
        w.rt.pointer_move(x, 560.0);
        w.rt.frame(FRAME);
        if zoom == 2.0 {
            w.rt.wheel_event(WheelEvent::new(0.0, -450.0).precise(true).at(x, 560.0));
            w.rt.frame(FRAME);
        }
        assert!(w.rt.find("selection-table-preview").is_some(), "{zoom}");
        let at = w.rt.state.carried_table().unwrap().0;
        w.rt.pointer_up(x, 560.0);
        w.rt.frame(FRAME);
        assert_eq!(w.rt.state.project().tables[2].position.get(), at);
        assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
    }
    let mut w = Window::open();
    w.go(0, 1, 1);
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(2, 2)));
    w.rt.frame(FRAME);
    w.rt.click("table-0-move-cells-top");
    assert_eq!(w.rt.state.project().tables.len(), 2);
    let (x, y) = w.at("table-0-move-cells-top");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x, 560.0);
    w.rt.frame(FRAME);
    w.press(Key::Escape);
    w.rt.pointer_up(x, 560.0);
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().tables.len(), 2);
}

#[test]
fn tables_from_cells_respect_hidden_columns_drafts_and_canvas_limits() {
    let mut w = Window::open();
    w.go(0, 1, 1);
    w.keys("Draft");
    w.act("table-from-selection");
    assert_eq!(w.rt.state.input.text, "Draft");
    assert!(w.rt.state.editing.is_some());
    w.press(Key::Escape);
    w.go(0, 0, 0);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].hidden_cols.insert(1);
        p.far = Some(Pos::new(2, 3));
    });
    w.act("table-from-selection");
    assert_eq!(w.rt.state.project().tables[2].cols, 2);
    assert_eq!(w.rt.state.project().tables[2].sheet.input(B2), "$1900");
    w.shortcut('z');
    w.act("show-cols");
    w.rt.update(|s, _| {
        let p = s.project_mut();
        for n in 0..7 {
            let mut t = Table::new(&format!("Limit {n}"), Sheet::default());
            (t.cols, t.rows) = (99, 1);
            p.put_tables(vec![t]).unwrap();
        }
        p.recalculate();
    });
    w.go(0, 1, 1);
    w.rt.update(|s, _| s.project_mut().far = Some(Pos::new(2, 2)));
    assert!(!w.rt.state.available("table-from-selection"));
    w.act("table-from-selection");
    assert_eq!(w.rt.state.project().tables.len(), 9);
}

#[test]
fn mixed_objects_shift_click_move_and_keyboard_keep_relative_positions_and_undo() {
    let mut w = Window::open();
    w.act("shape-rectangle");
    w.act("fit");
    w.rt.click("table-0-title");
    w.hold_mods(Mods::SHIFT);
    w.rt.click("chart-0");
    w.hold_mods(Mods::default());
    assert_eq!(w.rt.state.project().object_selection().len(), 2);
    let positions = |w: &Window| {
        let p = w.rt.state.project();
        [p.tables[0].position.get(), p.charts[0].position.get()]
    };
    let p = w.rt.state.project();
    let before = positions(&w);
    let by = [40.0 / p.zoom, 20.0 / p.zoom];
    let from = w.at("chart-0");
    let to = (from.0 + 40.0, from.1 + 20.0);
    w.drag(from, to);
    assert_eq!(positions(&w), before.map(|[x, y]| [x + by[0], y + by[1]]));
    w.shortcut('z');
    assert_eq!(positions(&w), before);
    w.press(Key::Right);
    assert_eq!(positions(&w), before.map(|[x, y]| [x + 1.0, y]));
    let mut key: rune::KeyEvent = Key::Right.into();
    key.mods = Mods::SHIFT;
    w.rt.key(key);
    w.rt.frame(FRAME);
    assert_eq!(positions(&w), before.map(|[x, y]| [x + 11.0, y]));
}

#[test]
fn mixed_objects_shift_selects_all_kinds_and_locked_objects_stop_the_move() {
    let mut w = Window::open();
    w.act("shape-oval");
    w.act("add-text");
    w.keys("Note\x1b");
    w.act("fit");
    w.rt.click("table-0-title");
    w.act("add-chart");
    w.act("fit");
    w.rt.click("table-0-title");
    w.hold_mods(Mods::SHIFT);
    for key in ["table-1-title", "chart-0", "chart-1", "chart-2"] {
        w.rt.click(key);
    }
    w.hold_mods(Mods::default());
    assert_eq!(w.rt.state.project().object_selection().len(), 5);
    w.rt.update(|s, _| s.project_mut().tables[0].locked = true);
    let places = |w: &Window| {
        let p = w.rt.state.project();
        p.object_selection()
            .into_iter()
            .filter_map(|l| p.object_box(l))
            .collect::<Vec<_>>()
    };
    let before = places(&w);
    w.press(Key::Right);
    let mut key: rune::KeyEvent = Key::Right.into();
    key.mods = Mods::ALT;
    w.rt.key(key);
    let from = w.at("chart-0");
    w.drag(from, (from.0 + 40.0, from.1 + 20.0));
    assert_eq!(places(&w), before);
    assert_eq!(w.rt.state.notice, Some(locks::LOCKED));
}

#[test]
fn mixed_objects_cancel_preserves_cells_and_chart_previews_do_not_change_targets() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    let mut key: KeyEvent = Key::Right.into();
    key.mods = Mods::SHIFT;
    w.rt.key(key);
    w.rt.frame(FRAME);
    let far = w.rt.state.project().far;
    w.hold_mods(Mods::SHIFT);
    let (x, y) = w.at("table-1-title");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x + 20.0, y);
    w.rt.frame(FRAME);
    w.press(Key::Escape);
    assert_eq!(w.rt.state.project().far, far);
    assert!(w.rt.state.project().selected.is_empty());
    w.hold_mods(Mods::default());
    w.act("add-chart");
    w.act("fit");
    w.rt.click("table-0-title");
    w.act("add-chart");
    w.act("fit");
    w.rt.click("chart-0-title");
    w.rt.click("chart-edit");
    let before = w.rt.state.project().charts[1].clone();
    w.hold_mods(Mods::SHIFT);
    w.rt.click("chart-1-title");
    assert!(w.rt.state.chart_data.is_none());
    w.rt.update(|s, tx| s.apply_chart(tx));
    let c = &w.rt.state.project().charts[1];
    assert_eq!((c.table, c.range), (before.table, before.range));
}

#[test]
fn chart_object_locks_keep_geometry_and_data_but_allow_undo_and_duplicate() {
    let mut w = Window::open();
    w.act("add-chart");
    let sidebar = format!("jump-chart-{}", w.rt.state.project().charts[0].id);
    w.menu(&sidebar, "lock");
    w.shortcut('z');
    assert!(!w.rt.state.project().charts[0].locked);
    w.act("redo");
    w.shortcut('d');
    assert!(w.rt.state.project().charts[1].locked);
    w.shortcut('z');
    let before = w.rt.state.project().charts[0].clone();
    let from = w.at("chart-0");
    w.drag(from, (from.0 + 70.0, from.1 + 70.0));
    w.press(Key::Right);
    w.act("delete");
    w.rt.update(|s, tx| s.edit_chart(tx));
    assert!(before.same(&w.rt.state.project().charts[0]));
    assert!(w.rt.state.chart_data.is_none());
    assert!(w.rt.find("chart-0-lock").is_some());
    assert!(w.rt.find("chart-0-resize-se").is_none());
    w.rt.click("unlock-object");
    w.press(Key::Right);
    assert!(!before.same(&w.rt.state.project().charts[0]));
}

#[test]
fn chart_object_locks_protect_text_with_inspector_focus_and_unlock_for_typing() {
    let mut w = Window::open();
    w.act("add-text");
    w.keys("Heading\x1b");
    w.shortcut('l');
    w.press(Key::Function(6));
    w.shortcut('b');
    assert!(!w.rt.state.project().charts[0].style.bold);
    w.press(Key::Escape);
    w.press(Key::Enter);
    w.keys("wrong");
    w.act("delete");
    assert_eq!(
        w.rt.state.project().charts[0].title.as_deref(),
        Some("Heading")
    );
    assert!(w.rt.state.wording.is_none());
    w.rt.click("unlock-object");
    w.press(Key::Enter);
    w.keys("New heading\x1b");
    assert_eq!(
        w.rt.state.project().charts[0].title.as_deref(),
        Some("New heading")
    );
}

#[test]
fn chart_object_locks_refuse_agents_and_nearby_growth_and_keep_source_preview() {
    use serde_json::json;
    let mut w = Window::open();
    w.act("add-chart");
    let original = w.rt.state.project().charts[0].range;
    w.rt.update(|s, tx| {
        s.edit_chart(tx);
        s.chart_data = Some((0, Rect::new(B2, Pos::new(2, 3))));
    });
    w.act("lock");
    let p = w.rt.state.project();
    assert_eq!(p.charts[0].range, Rect::new(B2, Pos::new(2, 3)));
    w.shortcut('z');
    assert_eq!(
        w.rt.state.project().charts[0].range,
        Rect::new(B2, Pos::new(2, 3))
    );
    assert!(!w.rt.state.project().charts[0].locked);
    w.shortcut('z');
    assert_eq!(w.rt.state.project().charts[0].range, original);
    w.act("redo");
    w.act("redo");
    let p = w.rt.state.project();
    let id = p.charts[0].id;
    assert_eq!(
        w.agent("change_chart", json!({"chart":id, "title":"Wrong"}))
            .unwrap_err(),
        locks::LOCKED
    );
    let description = w.agent("list_canvases", json!({})).unwrap();
    assert_eq!(description["canvases"][0]["objects"][0]["locked"], true);
    w.rt.update(|s, _| {
        let p = s.project();
        p.charts[0]
            .position
            .set([p.tables[0].size()[0] + layout::GAP, 0.0]);
    });
    w.rt.frame(FRAME);
    let before = w.rt.state.project().charts[0].position.get();
    w.rt.click("table-0-add-column");
    assert_eq!(w.rt.state.project().charts[0].position.get(), before);
    w.act("add-text");
    w.keys("Note\x1b");
    w.act("lock");
    let id = w.rt.state.project().charts[1].id;
    assert_eq!(
        w.agent("change_text", json!({"text_box":id, "text":"Wrong"}))
            .unwrap_err(),
        locks::LOCKED
    );
}

#[test]
fn object_locks_protect_table_edits_geometry_and_deletion_until_unlock() {
    let mut w = Window::open();
    w.menu("jump-table-0", "lock");
    let before = w.nth(0).clone();
    let from = w.at("table-0-title");
    w.drag(from, (from.0 + 60.0, from.1 + 60.0));
    w.rt.take_announcements();
    w.press(Key::Right);
    assert!(
        w.rt.take_announcements()
            .iter()
            .any(|(text, _)| text == locks::LOCKED)
    );
    w.act("delete");
    let from = w.at("table-0-resize");
    w.drag(from, (from.0 + 100.0, from.1 + 100.0));
    w.rt.click("table-0-B2");
    w.keys("wrong\n");
    w.act("bold");
    w.rt.paste("wrong");
    w.rt.frame(FRAME);
    assert!(before.same(w.nth(0)) && w.rt.state.project().tables.len() == 2);
    assert_eq!(w.rt.state.notice, Some(locks::LOCKED));
    w.shortcut('z');
    assert!(!w.nth(0).locked);
    w.rt.frame(1.0);
    w.rt.click("table-0-B2");
    w.keys("12\n");
    assert_eq!(w.nth(0).sheet.input(B2), "12");
}

#[test]
fn object_locks_protect_hidden_headings_and_extended_drags_from_nearby_growth() {
    let mut w = Window::open();
    let clipboard = rune::clipboard::memory();
    w.rt.use_clipboard(&clipboard);
    w.menu("table-0-col-2", "hide-cols");
    w.menu("jump-table-0", "lock");
    let before = w.nth(0).clone();
    w.rt.click("table-0-hidden-column-2");
    w.rt.click("table-0-row-1");
    w.drag(w.at("table-0-row-1"), w.at("table-0-row-3"));
    assert!(before.same(w.nth(0)));
    w.menu("table-0-col-1", "copy");
    assert!(clipboard.text().unwrap().contains("4,800"));
    w.menu("jump-table-0", "unlock");
    w.menu("jump-table-1", "lock");
    let before = [w.nth(0).position.get(), w.nth(1).position.get()];
    w.rt.physical_key_input_with_modifier(
        rune::PhysicalInput::Modifiers(Mods::SHIFT),
        None,
        None,
        None,
    );
    let from = w.at("table-0-title");
    w.drag(from, (from.0 + 60.0, from.1 + 60.0));
    w.rt.physical_key_input_with_modifier(
        rune::PhysicalInput::Modifiers(Mods::default()),
        None,
        None,
        None,
    );
    assert_eq!([w.nth(0).position.get(), w.nth(1).position.get()], before);
    w.rt.click("table-0-add-column");
    assert_eq!(w.nth(0).cols, 5);
    assert_eq!(w.nth(1).position.get(), before[1]);
}

#[test]
fn object_locks_refuse_agents_and_a_pending_cut_without_changing_cells() {
    use serde_json::json;
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.shortcut('x');
    w.shortcut('l');
    for (tool, args) in [
        (
            "write_cells",
            json!({"table":"Revenue", "start":"B2", "rows":[[7]]}),
        ),
        ("format_table", json!({"table":"Revenue", "name":"Changed"})),
        (
            "sort_table",
            json!({"table":"Revenue", "by":[{"column":"B"}]}),
        ),
        (
            "filter_table",
            json!({"table":"Revenue", "filters":[{"column":"A", "values":["Online"]}]}),
        ),
        (
            "edit_rows",
            json!({"table":"Revenue", "action":"delete", "range":"2:2"}),
        ),
    ] {
        assert_eq!(w.agent(tool, args).unwrap_err(), locks::LOCKED);
    }
    assert!(w.agent("read_table", json!({"table":"Revenue"})).is_ok());
    let destination = w.nth(1).sheet.input(D5).to_owned();
    w.rt.click("table-1-D5");
    w.shortcut('v');
    assert_eq!(w.nth(0).sheet.input(B2), "$4800");
    assert_eq!(w.nth(1).sheet.input(D5), destination);
    assert_eq!(w.rt.state.notice, Some(locks::LOCKED));
}

fn contacts(w: &mut Window) {
    w.agent(
        "create_table",
        serde_json::json!({
            "name": "Contacts", "rows": [["Item", "Count"], ["Tea", 2], ["Milk", 3]]
        }),
    )
    .unwrap();
    w.rt.update(|s, tx| s.jump_table(2, tx));
    w.rt.frame(FRAME);
}

#[test]
fn transpose_table_keeps_values_styles_notes_headers_and_a_saved_undo() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    contacts(&mut w);
    let id = w.nth(2).id;
    w.rt.update(|s, _| {
        let t = &mut s.project_mut().tables[2];
        t.sheet.header = true;
        t.freeze_row = true;
        t.show_caption = true;
        t.caption = "Receipts".into();
        let at = Pos::new(1, 2);
        t.sheet.restyle(Rect::cell(at), |style| {
            style.format = Format::Currency;
            style.bold = true;
            style.fill = Some(Tint::Purple);
        });
        t.sheet.set_note(at, Some("Keep this note."));
    });
    w.rt.frame(FRAME);
    w.shortcut('k');
    w.keys("transpose\n");
    let t = w.nth(2);
    assert_eq!((t.cols, t.rows, t.id), (3, 2, id));
    assert_eq!(t.sheet.input(Pos::new(1, 0)), "Tea");
    assert_eq!(t.sheet.input(Pos::new(0, 1)), "Count");
    assert_eq!(t.sheet.note(Pos::new(2, 1)), Some("Keep this note."));
    assert!(t.sheet.style(Pos::new(2, 1)).bold);
    assert_eq!(t.sheet.style(Pos::new(2, 1)).fill, Some(Tint::Purple));
    assert!(t.header_col && !t.sheet.header && t.freeze_col && !t.freeze_row);
    assert!(t.show_caption && t.caption == "Receipts");
    w.shortcut('z');
    assert_eq!((w.nth(2).cols, w.nth(2).rows), (2, 3));
    assert_eq!(w.nth(2).sheet.note(Pos::new(1, 2)), Some("Keep this note."));
    w.run("redo");
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    assert_eq!((w.nth(2).cols, w.nth(2).rows), (3, 2));
    assert_eq!(
        w.rt.state.project().results.display(2, Pos::new(2, 1)),
        "$3.00"
    );
}

#[test]
fn transpose_table_refuses_formulas_and_chart_or_pivot_dependencies() {
    for problem in ["formula", "reference", "indirect", "chart", "pivot"] {
        let mut w = Window::open();
        contacts(&mut w);
        match problem {
            "formula" => {
                w.rt.click("table-2-A2");
                w.keys("=B2*2\n");
            }
            "reference" | "indirect" => {
                w.rt.update(|s, tx| s.jump_table(1, tx));
                w.rt.frame(FRAME);
                w.rt.click("table-1-B2");
                w.keys(if problem == "reference" {
                    "=SUM(Contacts::B2:B3)\n"
                } else {
                    "=INDIRECT(\"Contacts::B2\")\n"
                });
            }
            "chart" => w.run("add-chart"),
            _ => w.run("add-pivot"),
        }
        w.rt.update(|s, tx| s.jump_table(2, tx));
        w.rt.frame(FRAME);
        let before = w.nth(2).clone();
        w.run("transpose-table");
        assert!(w.rt.state.notice.is_some(), "{problem}");
        assert!(before.same(w.nth(2)), "{problem}");
    }
}

#[test]
fn transpose_table_refuses_unsupported_structure_and_preserves_a_pending_cut() {
    for problem in ["footer", "hidden", "height", "width", "limit", "cut"] {
        let mut w = Window::open();
        contacts(&mut w);
        w.rt.update(|s, _| {
            let t = &mut s.project_mut().tables[2];
            match problem {
                "footer" => t.footer = true,
                "hidden" => {
                    t.hidden_rows.insert(1);
                }

                "height" => {
                    t.heights.insert(1, 70.0);
                }
                "width" => t.sheet.set_width(0, 150.0),
                "limit" => t.rows = 101,
                _ => {}
            }
        });
        w.rt.frame(FRAME);
        if problem == "cut" {
            w.shortcut('x');
        }
        let before = w.nth(2).clone();
        w.run("transpose-table");
        assert!(w.rt.state.notice.is_some(), "{problem}");
        assert!(before.same(w.nth(2)), "{problem}");
        if problem == "cut" {
            assert!(w.rt.state.clip.is_some());
        }
    }
}

#[test]
fn transpose_table_keeps_another_tables_active_cell_and_reports_an_identity() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    contacts(&mut w);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.active = (1, D5);
        p.selected = vec![2];
    });
    w.run("transpose-table");
    assert_eq!(w.rt.state.project().active, (1, D5));
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(file.open().rt.state.project().active, (1, D5));
    let mut w = Window::open();
    w.agent(
        "create_table",
        serde_json::json!({"name": "Tiny", "rows": [["Only"]]}),
    )
    .unwrap();
    w.rt.update(|s, tx| {
        s.project_mut().tables[2].sheet.header = false;
        s.jump_table(2, tx);
    });
    w.rt.frame(FRAME);
    let before = w.nth(2).clone();
    w.run("transpose-table");
    assert!(before.same(w.nth(2)));
    assert_eq!(
        w.rt.state.said.as_ref().unwrap().message,
        "The table already has this arrangement."
    );
}

#[test]
fn transpose_table_ignores_an_unlinked_chart_placeholder() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    contacts(&mut w);
    w.rt.update(|s, tx| s.jump_table(0, tx));
    w.rt.frame(FRAME);
    w.run("add-chart");
    for _ in 0..2 {
        w.rt.update(|s, tx| s.jump_table(0, tx));
        w.rt.frame(FRAME);
        w.rt.click("table-0-title");
        w.press(Key::Delete);
    }
    assert!(w.rt.state.project().charts[0].unlinked);
    w.rt.update(|s, tx| s.jump_table(0, tx));
    w.rt.frame(FRAME);
    w.run("transpose-table");
    assert!(w.rt.state.notice.is_none());
    assert_eq!((w.nth(0).cols, w.nth(0).rows), (3, 2));
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    assert_eq!((w.nth(0).cols, w.nth(0).rows), (3, 2));
}

#[test]
fn transpose_table_keeps_the_active_cell_in_view_for_voiceover() {
    let mut w = Window::open();
    let rows: Vec<Vec<u32>> = (0..90)
        .map(|r| (0..12).map(|c| r * 12 + c).collect())
        .collect();
    w.agent(
        "create_table",
        serde_json::json!({"name": "Report", "rows": rows}),
    )
    .unwrap();
    w.rt.update(|s, tx| s.jump_table(2, tx));
    w.rt.frame(FRAME);
    w.rt.set_system_screen_reader(true);
    w.shortcut('k');
    w.keys("B90\n");
    assert!(w.rt.find("table-2-B90").is_some());
    w.shortcut('k');
    w.keys("transpose\n");
    assert_eq!(w.rt.state.project().active, (2, Pos::new(89, 1)));
    assert!(w.rt.find("table-2-CL2").is_some());
}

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
        w.tool("add-chart");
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
    w.tool("add-chart");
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
fn fx10_deletion_counts_dynamic_and_address_only_readers_once() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.set_system_screen_reader(true);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].sheet.enter(Pos::new(2, 1), "=B2*2");
        let t = &mut p.tables[1];
        t.sheet = Sheet::default();
        (t.cols, t.rows) = (3, 4);
        for (at, input) in [
            (Pos::new(0, 0), "=INDIRECT(\"Revenue::B2\")"),
            (Pos::new(0, 1), "=FORMULATEXT(Revenue::C2)"),
            (Pos::new(0, 2), "=FORMULATEXT(INDIRECT(\"Revenue::C2\"))"),
            (Pos::new(0, 3), "Revenue::B2"),
            (Pos::new(1, 0), "=INDIRECT(A4)"),
            (
                Pos::new(1, 1),
                "=SUM(Revenue::B2,INDIRECT(\"Revenue::B3\"))",
            ),
            (Pos::new(1, 2), "=IF(FALSE,INDIRECT(\"Revenue::B2\"),7)"),
            (Pos::new(2, 0), "Revenue::B2"),
            (Pos::new(2, 1), "=\"Revenue::B2\""),
            (Pos::new(2, 3), "=FORMULATEXT(C2)"),
        ] {
            t.sheet.enter(at, input);
        }
        t.sheet.restyle(Rect::cell(Pos::new(2, 2)), |style| {
            style.format = Format::Text;
        });
        t.sheet.enter(Pos::new(2, 2), "=INDIRECT(\"Revenue::B2\")");
        t.hidden_rows.insert(1);
        t.hidden_cols.insert(1);
        p.recalculate();
    });
    w.wait_save();
    drop(w);
    let mut w = file.open();
    w.rt.set_system_screen_reader(true);
    let before = w.rt.state.project().results.value(1, Pos::new(0, 2));
    assert_eq!(before, crate::engine::Value::text("=B2*2"));
    w.rt.click("table-0-title");
    w.press(Key::Backspace);
    assert_eq!(
        w.rt.state.said.as_ref().unwrap().message,
        "Deleted “Revenue”. 5 formulas still read it."
    );
    assert_eq!(
        w.rt.state.project().results.display(0, Pos::new(0, 2)),
        "#REF!"
    );
    assert_eq!(w.rt.state.project().results.display(0, Pos::new(1, 2)), "7");
    w.shortcut('z');
    assert_eq!(w.names(), ["Revenue", "Summary"]);
    assert_eq!(
        w.rt.state.project().results.value(1, Pos::new(0, 2)),
        before
    );
}

#[test]
fn fx10_changed_indirect_selectors_and_undo_refresh_the_deletion_count() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].sheet.enter(Pos::new(2, 1), "=1");
        let t = &mut p.tables[1];
        t.sheet = Sheet::default();
        (t.cols, t.rows) = (3, 3);
        for (at, input) in [
            (Pos::new(0, 0), "Revenue::C2"),
            (Pos::new(0, 1), "=1"),
            (Pos::new(1, 0), "=FORMULATEXT(INDIRECT(A1))"),
            (Pos::new(2, 0), "=INDIRECT(A1)"),
        ] {
            t.sheet.enter(at, input);
        }
        p.recalculate();
    });
    w.rt.click("table-1-A1");
    w.keys("Summary::A2\n");
    w.rt.click("table-0-title");
    w.press(Key::Backspace);
    assert_eq!(
        w.rt.state.said.as_ref().unwrap().message,
        "Deleted “Revenue”."
    );
    w.shortcut('z');
    w.shortcut('z');
    assert_eq!(w.nth(1).sheet.input(Pos::new(0, 0)), "Revenue::C2");
    w.rt.frame(0.6);
    w.rt.click("table-0-title");
    w.press(Key::Backspace);
    assert_eq!(
        w.rt.state.said.as_ref().unwrap().message,
        "Deleted “Revenue”. 2 formulas still read it."
    );
}

#[test]
fn fx10_address_only_reads_do_not_become_circular_value_dependencies() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[1].sheet = Sheet::default();
        p.tables[1]
            .sheet
            .enter(B2, "=FORMULATEXT(INDIRECT(\"Revenue::C2\"))");
        p.tables[0]
            .sheet
            .enter(Pos::new(2, 1), "=FORMULATEXT(Summary::B2)");
        p.recalculate();
    });
    assert_eq!(
        w.rt.state.project().results.value(1, B2),
        crate::engine::Value::text("=FORMULATEXT(Summary::B2)")
    );
    w.rt.click("table-0-title");
    w.press(Key::Backspace);
    assert_eq!(
        w.rt.state.said.as_ref().unwrap().message,
        "Deleted “Revenue”. One formula still reads it."
    );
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
    w.tool("add-chart");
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

impl Window {
    fn layered() -> Self {
        let mut w = Self::open();
        w.act("add-chart");
        w.act("add-text");
        w.keys("Note\x1b");
        let p = w.rt.state.project();
        for table in &p.tables {
            table.position.set([100.0, 100.0]);
        }
        for chart in &p.charts {
            chart.position.set([100.0, 100.0]);
        }
        p.pan_to([layout::EDGE; 2]);
        w.rt.frame(FRAME);
        w
    }
}

#[test]
fn object_layers_front_back_change_hit_targets_and_undo() {
    let mut w = Window::layered();
    let point = w.at("chart-1");
    w.act("send-back");
    w.rt.pointer_down(point.0, point.1);
    w.rt.pointer_up(point.0, point.1);
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().chart, Some(0));
    w.rt.click("jump-table-0");
    w.act("bring-front");
    let point = w.at("table-0-title");
    w.rt.pointer_down(point.0, point.1);
    w.rt.pointer_up(point.0, point.1);
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().selected, [0]);
    w.shortcut('z');
    w.rt.pointer_down(point.0, point.1);
    w.rt.pointer_up(point.0, point.1);
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().chart, Some(0));
}

#[test]
fn object_layers_one_step_shortcut_and_table_group_menu_preserve_order() {
    use layers::Layer;
    let mut w = Window::layered();
    let p = w.rt.state.project();
    let (a, b, text) = (
        Layer::Table(p.tables[0].id),
        Layer::Table(p.tables[1].id),
        Layer::Chart(p.charts[1].id),
    );
    w.act("send-back");
    let mut key: rune::KeyEvent = Key::Command('f').into();
    key.mods.shift = true;
    key.mods.alt = true;
    w.rt.key(key);
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().layer_order()[..2], [a, text]);
    w.act("send-backward");
    w.rt.click("jump-table-0");
    w.shortcut('a');
    w.shortcut('a');
    w.menu("jump-table-0", "bring-front");
    let order = w.rt.state.project().layer_order();
    assert_eq!(order[order.len() - 2..], [a, b]);
    assert!(!w.rt.state.available("bring-front"));
    assert!(
        w.rt.state
            .project()
            .tables
            .iter()
            .all(|t| t.position.get() == [100.0, 100.0])
    );
    w.rt.click("jump-table-0");
    w.act("bring-front");
    w.shortcut('a');
    w.shortcut('a');
    w.shortcut('d');
    assert_eq!(w.rt.state.project().tables[2].name, "Summary copy");
    assert_eq!(w.rt.state.project().tables[3].name, "Revenue copy");
}

#[test]
fn object_layers_do_not_finish_typing_or_change_during_a_press() {
    let mut w = Window::layered();
    w.press(Key::Enter);
    w.keys("Draft");
    w.rt.click("arrange");
    w.pick("send-back");
    let text = layers::Layer::Chart(w.rt.state.project().charts[1].id);
    assert_eq!(w.rt.state.project().layer_order().first(), Some(&text));
    assert!(w.rt.state.wording.is_some());
    assert_eq!(
        w.rt.state.project().charts[1].title.as_deref(),
        Some("Note")
    );
    let mut key: rune::KeyEvent = Key::Command('f').into();
    key.mods.shift = true;
    w.rt.key(key);
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().layer_order().last(), Some(&text));
    assert!(w.rt.state.wording.is_some() && !w.rt.state.find.visible);
    let sidebar = format!("jump-chart-{}", w.rt.state.project().charts[1].id);
    w.menu(&sidebar, "send-back");
    assert!(w.rt.state.wording.is_some());
    w.keys(" more\x1b");
    assert_eq!(
        w.rt.state.project().charts[1].title.as_deref(),
        Some("Draft more")
    );
    let before = w.rt.state.project().layer_order();
    w.rt.update(|s, tx| {
        s.pressing = true;
        s.act("bring-front", tx);
        s.pressing = false;
    });
    assert_eq!(w.rt.state.project().layer_order(), before);
}

#[test]
fn object_layers_new_objects_stay_in_insertion_order() {
    use layers::Layer;
    let mut w = Window::open();
    w.act("add-chart");
    let chart = Layer::Chart(w.rt.state.project().charts[0].id);
    w.menu("jump-table-0", "duplicate");
    let p = w.rt.state.project();
    assert_eq!(p.layer_order()[2..], [chart, Layer::Table(p.tables[2].id)]);
    w.shortcut('c');
    w.shortcut('v');
    let p = w.rt.state.project();
    assert_eq!(p.layer_order().last(), Some(&Layer::Table(p.tables[3].id)));
    w.act("add-text");
    w.keys("New\x1b");
    let p = w.rt.state.project();
    assert_eq!(p.layer_order().last(), Some(&Layer::Chart(p.charts[1].id)));
}
