use super::hidden_tests::pos;
use super::*;
use rune::a11y::Action;

fn area(range: &str) -> Rect {
    let (a, b) = range.split_once(':').unwrap_or((range, range));
    Rect::new(pos(a), pos(b))
}

impl Window {
    /// Selects cells of a table from one corner to the other.
    fn mark(&mut self, i: usize, range: &str) {
        let r = area(range);
        let ends = [r.min, r.max].map(|at| self.table(i).holder(at));
        let [from, to] = ends.map(|at| self.at(&format!("table-{i}-{at}")));
        // Two clicks in a row would begin to edit.
        self.rt.frame(1.0);
        self.drag(from, to);
    }

    fn merge(&mut self, i: usize, range: &str) {
        self.mark(i, range);
        self.choose("merge-cells");
        assert_eq!(self.rt.state.notice, None, "{range}");
    }

    /// The merged cells of a table.
    fn merged(&self, i: usize) -> String {
        let areas: Vec<_> = self.table(i).merges.iter().map(|r| r.to_string()).collect();
        areas.join(" ")
    }

    fn typed(&self, i: usize, at: &str) -> String {
        self.table(i).sheet.input(pos(at)).to_owned()
    }

    fn showing(&self, i: usize, at: &str) -> String {
        self.rt.state.project().results.display(i, pos(at))
    }

    fn said(&self) -> &str {
        self.rt.state.said.as_ref().map_or("", |said| &said.message)
    }

    fn selection(&self) -> String {
        self.rt.state.project().range().to_string()
    }

    fn chord(&mut self, key: Key, mods: Mods) {
        let mut ev = KeyEvent::from(key);
        ev.mods = mods;
        self.rt.key(ev);
        self.rt.frame(FRAME);
    }
}

#[test]
fn cells_become_one_with_all_their_text_and_come_apart_again() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.mark(0, "A2:B3");
    w.run("bold");
    w.mark(0, "B3");
    w.rt.update(|s, tx| s.restyle(|style| style.fill = Some(Tint::Blue), tx));
    w.mark(0, "A2:B3");
    w.choose("merge-cells");
    assert_eq!(w.said(), "Merged A2:B3. The texts of 4 cells were joined.");
    assert_eq!(w.typed(0, "A2"), "Online $4,800.00\nRetail $3,200.00");
    assert!(w.table(0).sheet.style(pos("A2")).bold);
    for at in ["B2", "A3", "B3"] {
        let cell = w.table(0).sheet.cell(pos(at));
        assert!(cell.is_none_or(merges::is_free), "{at} is empty");
    }
    // What reads the cells sees blanks, but for the first.
    assert_eq!(w.showing(0, "B6"), "$4,000.00");
    assert_eq!(
        (w.merged(0), w.selection()),
        ("A2:B3".into(), "A2:B3".into())
    );

    w.shortcut('z');
    assert_eq!(
        (w.merged(0), w.showing(0, "B6")),
        ("".into(), "$12,000.00".into())
    );
    assert_eq!(w.typed(0, "B3"), "$3200");
    w.chord(Key::Command('z'), Mods::CMD | Mods::SHIFT);
    assert_eq!(w.merged(0), "A2:B3");
    w.rt.frame(1.0);
    drop(w);

    let mut w = file.open();
    assert_eq!(w.merged(0), "A2:B3");
    w.mark(0, "A2");
    w.run("italic");
    w.choose("unmerge-cells");
    assert_eq!(w.said(), "Unmerged A2:B3. Its content is in A2.");
    assert_eq!((w.merged(0), w.selection()), ("".into(), "A2:B3".into()));
    assert_eq!(w.typed(0, "A2"), "Online $4,800.00\nRetail $3,200.00");
    // The others look as they did, with what someone changed since.
    let looks = ["A2", "B2", "B3"].map(|at| {
        let look = w.table(0).sheet.style(pos(at));
        (look.bold, look.italic, look.fill)
    });
    let blue = Some(Tint::Blue);
    assert_eq!(looks, [None, None, blue].map(|fill| (true, true, fill)));
    assert_eq!(w.typed(0, "B3"), "");
    w.shortcut('z');
    assert_eq!(w.merged(0), "A2:B3");
}

#[test]
fn the_only_content_keeps_its_format_and_formulas_follow_it() {
    let mut w = Window::open();
    w.mark(0, "A5:B6");
    w.press(Key::Backspace);
    w.rt.click("table-0-B6");
    w.keys("=SUM(C2:C5)\n");
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].sheet.set_note(pos("A5"), Some("All of it"));
        p.tables[1].sheet.enter(pos("C2"), "=Revenue::B6*2");
        p.recalculate();
    });
    w.merge(0, "A5:B6");
    assert_eq!(w.said(), "Merged A5:B6. The content of B6 is in A5 now.");
    assert_eq!(
        (w.typed(0, "A5"), w.showing(0, "A5")),
        ("=SUM(C2:C5)".into(), "$5,200.00".into())
    );
    assert_eq!(w.table(0).sheet.note(pos("A5")), Some("All of it"));
    assert_eq!(
        (w.typed(1, "C2"), w.typed(0, "D6")),
        ("=Revenue::A5*2".into(), "=A5-C6".into())
    );
    assert_eq!(w.showing(1, "C2"), "$10,400.00");
}

#[test]
fn cells_that_cannot_be_one_say_why() {
    let mut w = Window::open();
    let refused = |w: &mut Window, why: &str| {
        w.choose("merge-cells");
        let said = w.rt.state.notice.unwrap_or_default();
        assert!(said.starts_with(why), "{said:?} instead of {why:?}");
        assert_eq!(w.merged(0), "");
    };
    w.mark(0, "A1:B2");
    refused(
        &mut w,
        "Header cells, footer cells and body cells can’t be merged",
    );
    w.rt.click("table-0-col-1");
    refused(&mut w, "Whole rows and columns can’t be merged.");
    w.rt.click("table-0-row-2");
    refused(&mut w, "Whole rows and columns can’t be merged.");
    w.rt.click("table-0-B2");
    w.run("header-col");
    w.run("footer");
    for range in ["A2:B2", "B5:B6"] {
        w.mark(0, range);
        refused(
            &mut w,
            "Header cells, footer cells and body cells can’t be merged",
        );
    }
    w.menu("table-0-row-2", "hide-rows");
    w.mark(0, "B2:B4");
    refused(&mut w, "Show the rows and columns between these cells");
    w.run("show-rows");
    w.rt.click("table-0-B2");
    assert!(!w.enabled("merge-cells") && !w.enabled("unmerge-cells"));
    w.run("merge-cells");
    assert!(w.rt.state.notice.unwrap().starts_with("Select two or more"));
    w.mark(0, "B2:B4");
    w.run("lock");
    w.run("merge-cells");
    assert_eq!(
        (w.rt.state.notice, w.merged(0)),
        (Some(locks::LOCKED), "".into())
    );
}

#[test]
fn a_merged_cell_is_one_for_the_pointer_and_for_the_keyboard() {
    let mut w = Window::open();
    let size = |w: &Window, key: &str| {
        let all = w.rt.elements();
        let e = all.iter().find(|e| e.key.as_deref() == Some(key));
        e.unwrap_or_else(|| panic!("missing {key}")).rect
    };
    let [first, last] = ["table-0-B2", "table-0-C3"].map(|key| size(&w, key));
    let (x, y) = w.at("table-0-C3");
    w.merge(0, "B2:C3");
    // It is drawn once, over all of them.
    let all = [
        first[0],
        first[1],
        last[0] + last[2] - first[0],
        last[1] + last[3] - first[1],
    ];
    assert_eq!(size(&w, "table-0-B2"), all);
    assert!(
        ["C2", "B3", "C3"]
            .iter()
            .all(|at| w.rt.find(&format!("table-0-{at}")).is_none())
    );
    // A click anywhere in it selects it.
    w.rt.click("table-0-D6");
    w.rt.pointer_down(x, y);
    w.rt.pointer_up(x, y);
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    assert_eq!(
        (p.active, p.far, p.address()),
        ((0, pos("B2")), None, "B2".into())
    );
    // A selection takes in all of it, whichever part it reaches.
    w.drag(w.at("table-0-A3"), (first[0] + 9.0, y));
    assert_eq!(w.selection(), "A2:C3");
    w.drag(w.at("table-0-B5"), (x, y));
    assert_eq!(w.selection(), "B2:C5");
    // Keys go past it, and on in the row or column where they came in.
    let step = |w: &mut Window, key: Key, to: &str| {
        w.press(key.clone());
        assert_eq!(w.rt.state.project().active.1, pos(to), "{key:?}");
    };
    w.rt.click("table-0-A3");
    step(&mut w, Key::Right, "B2");
    step(&mut w, Key::Right, "D3");
    step(&mut w, Key::Left, "B2");
    step(&mut w, Key::Down, "C4");
    step(&mut w, Key::Up, "B2");
    step(&mut w, Key::Up, "C1");
    w.rt.click("table-0-A2");
    for to in ["B2", "D2", "A3", "B2", "D3", "A4", "B4"] {
        step(&mut w, Key::Tab, to);
    }
    w.rt.click("table-0-B4");
    w.chord(Key::Up, Mods::SHIFT);
    assert_eq!(w.selection(), "B2:C4");
    w.chord(Key::Up, Mods::SHIFT);
    assert_eq!(w.selection(), "B1:C4");
    w.chord(Key::Down, Mods::SHIFT);
    w.chord(Key::Down, Mods::SHIFT);
    assert_eq!(w.selection(), "B4");
    // Typing goes into the first cell, and Return leaves it below.
    w.rt.click("table-0-B2");
    w.keys("Both");
    let field = size(&w, Place::Cell.key());
    assert!(
        field[2] > all[2] - 25.0 && field[3] > all[3] - 5.0,
        "{field:?} in {all:?}"
    );
    w.keys("\n");
    assert_eq!(
        (w.typed(0, "B2"), w.typed(0, "C3")),
        ("Both".into(), "".into())
    );
    assert_eq!(w.rt.state.project().active.1, pos("B4"));
    // In a formula it is its first cell.
    w.rt.click("table-0-D6");
    w.keys("=");
    w.rt.pointer_down(x, y);
    w.rt.pointer_up(x, y);
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.input.text, "=B2");
}

#[test]
fn voiceover_hears_how_far_a_merged_cell_goes() {
    let mut w = Window::open();
    w.merge(0, "A2:B3");
    let name = |w: &Window, key: &str| {
        let all = w.rt.elements();
        let e = all.iter().find(|e| e.key.as_deref() == Some(key));
        e.unwrap().accessible_name.clone().unwrap()
    };
    let said = name(&w, "table-0-A2");
    assert_eq!(
        said,
        "A2, Online $4,800.00\nRetail $3,200.00, merged through B3"
    );
    w.rt.click("table-1-B2");
    assert!(w.rt.accessibility_action("table-0-A2", Action::Click, None));
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().active, (0, pos("A2")));
}

#[test]
fn copies_take_merged_cells_along_and_replace_only_whole_ones() {
    let mut w = Window::open();
    let clipboard = rune::clipboard::memory();
    w.rt.use_clipboard(&clipboard);
    w.merge(0, "A2:B2");
    w.merge(0, "C3:C4");
    // Other apps get the text once, and as one cell where they know that.
    w.mark(0, "A2:C4");
    w.shortcut('c');
    let text = clipboard.text().unwrap();
    let first = "Online $4,800.00\t\t$1,900.00\nRetail\t$3,200.00\t\"$1,650.00\n$1,100.00\"\n";
    assert_eq!(text.as_str(), format!("{first}Wholesale\t$2,400.00\t"));
    let content = objects_tests::html_clipboard(&mut w);
    let html = content.html().unwrap();
    assert!(html.contains(" colspan=\"2\">Online $4,800.00<") && html.contains(" rowspan=\"2\">"));
    assert_eq!(html.matches("<td").count(), 7);
    w.mark(1, "A4:A4");
    w.shortcut('v');
    assert_eq!(
        (w.merged(1), w.selection()),
        ("A4:B4 C5:C6".into(), "A4:C6".into())
    );
    assert_eq!(
        (w.typed(1, "A4"), w.typed(1, "B4")),
        ("Online $4,800.00".into(), "".into())
    );
    w.shortcut('z');
    assert_eq!(
        (w.merged(1), w.typed(1, "B4").as_str()),
        ("".into(), "=AVERAGE(Revenue::B2:B5)")
    );

    // Over a part of one nothing happens, over all of it they take its place.
    let refused = |w: &mut Window| {
        assert_eq!(w.rt.state.notice.take(), Some(merges::PART));
        assert_eq!(w.merged(0), "A2:B2 C3:C4");
    };
    w.mark(0, "A5:B6");
    w.shortcut('c');
    w.mark(0, "A2:A2");
    w.shortcut('v');
    assert_eq!(
        (w.merged(0), w.typed(0, "A2")),
        ("C3:C4".into(), "Events".into())
    );
    w.shortcut('z');
    w.mark(0, "B4:B4");
    w.shortcut('v');
    refused(&mut w);
    // One cell goes into it as it is, and so does its text from elsewhere.
    w.mark(0, "D5:D5");
    w.shortcut('c');
    w.mark(0, "C3:C3");
    w.shortcut('v');
    assert_eq!(
        (w.merged(0), w.typed(0, "C3")),
        ("A2:B2 C3:C4".into(), "=A3-B3".into())
    );
    w.rt.update(|s, tx| s.paste("two\nlines", tx));
    assert_eq!(
        (w.merged(0), w.typed(0, "C4")),
        ("A2:B2".into(), "lines".into())
    );
    w.shortcut('z');
    w.rt.update(|s, tx| s.paste("one", tx));
    w.rt.frame(FRAME);
    assert_eq!(
        (w.merged(0), w.typed(0, "C3")),
        ("A2:B2 C3:C4".into(), "one".into())
    );
}

#[test]
fn values_formats_and_transposed_cells_bring_merged_ones_too() {
    let mut w = Window::open();
    w.merge(0, "A2:B2");
    w.run("bold");
    w.mark(0, "A2:B3");
    w.shortcut('c');
    w.mark(1, "C2:C2");
    w.run("paste-values");
    w.rt.frame(FRAME);
    assert_eq!(
        (w.merged(1), w.typed(1, "C2")),
        ("C2:D2".into(), "Online $4,800.00".into())
    );
    assert!(!w.table(1).sheet.style(pos("C2")).bold && w.typed(1, "D2").is_empty());
    w.mark(1, "A4:A4");
    w.run("paste-transposed");
    w.rt.frame(FRAME);
    assert_eq!(
        (w.merged(1), w.typed(1, "B5")),
        ("A4:A5 C2:D2".into(), "$3200".into())
    );
    // Formats don't hide what is there.
    w.mark(1, "C5:C5");
    w.run("paste-formats");
    w.rt.frame(FRAME);
    assert!(
        w.rt.state
            .notice
            .unwrap()
            .starts_with("These formats would merge cells that have")
    );
    w.mark(1, "C5:D6");
    w.press(Key::Backspace);
    w.run("paste-formats");
    w.rt.frame(FRAME);
    assert_eq!(w.merged(1), "A4:A5 C2:D2 C5:D5");
    assert!(w.table(1).sheet.style(pos("C5")).bold);
}

#[test]
fn cut_and_carried_cells_stay_one() {
    let mut w = Window::open();
    w.merge(0, "A2:B3");
    w.rt.update(|s, _| {
        s.project_mut().tables[1]
            .sheet
            .enter(pos("D2"), "=Revenue::A2");
    });
    w.shortcut('x');
    w.mark(1, "A5:A5");
    w.shortcut('v');
    assert_eq!((w.merged(0), w.merged(1)), ("".into(), "A5:B6".into()));
    assert_eq!(
        (w.typed(0, "A2"), w.typed(1, "D2")),
        ("".into(), "=Revenue::A2".into())
    );
    // By its border it goes over a part of its own place, and formulas follow.
    let edge = |w: &Window, side: &str| w.at(&format!("table-1-move-cells-{side}"));
    let (x, y) = edge(&w, "top");
    w.drag((x, y), (x, y - 34.0));
    assert_eq!(
        (w.merged(1), w.selection()),
        ("A4:B5".into(), "A4:B5".into())
    );
    assert!(w.typed(1, "A4").starts_with("Online") && w.typed(1, "A5").is_empty());
    w.shortcut('z');
    assert_eq!(w.merged(1), "A5:B6");
    // A single cell that is dropped on it goes into it.
    w.mark(0, "D6:D6");
    w.drag(w.at("table-0-move-cells-left"), w.at("table-1-A5"));
    assert_eq!(
        (w.merged(1), w.typed(1, "A5")),
        ("A5:B6".into(), "=Revenue::B6-Revenue::C6".into())
    );
    // What is partly hidden can't move.
    w.menu("table-1-col-0", "hide-cols");
    w.mark(1, "B5:B5");
    assert_eq!(w.rt.state.project().active.1, pos("A5"));
    w.shortcut('x');
    assert!(w.rt.state.clip.is_none() && w.rt.state.notice.unwrap().starts_with("Show and select"));
}

#[test]
fn filling_repeats_merged_cells_and_continues_what_they_say() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.rt.frame(FRAME);
    w.mark(2, "A2:A2");
    w.keys("Q1\n");
    w.merge(2, "A2:B3");
    w.mark(2, "C2:C3");
    w.keys("1\n");
    w.keys("2\n");
    w.mark(2, "A2:C3");
    let (x, y) = w.at("table-2-fill");
    // Half of it doesn't fit, so it goes on for whole ones only.
    w.drag((x, y), (x, y + 34.0));
    assert_eq!(w.merged(2), "A2:B3");
    w.rt.click("table-2-add-row");
    w.rt.frame(FRAME);
    w.mark(2, "A2:C3");
    let (x, y) = w.at("table-2-fill");
    w.drag((x, y), (x, y + 4.0 * 34.0));
    assert_eq!(
        (w.merged(2), w.selection()),
        ("A2:B3 A4:B5 A6:B7".into(), "A2:C7".into())
    );
    assert_eq!(w.reads(2, "A4 A6 C4 C7 B4"), "Q2|Q3|3|6|");
    // One row fills the cells that are there, and a part of one stays as it is.
    w.mark(2, "D2:D2");
    w.keys("=C2\n");
    w.merge(2, "D3:D4");
    w.mark(2, "D2:D7");
    w.run("fill-down");
    assert_eq!(w.merged(2), "A2:B3 A4:B5 A6:B7 D3:D4");
    assert_eq!(w.reads(2, "D3 D4 D5"), "=C3||=C5");
    // To the side it is the same, but not over a part of another one.
    for now in ["A2:B3 A4:B5 A6:B7 D3:D4", "A2:B3 A4:B5 A6:B7 C2:D3"] {
        w.mark(2, "A2:A2");
        w.drag(w.at("table-2-fill"), w.at("table-2-D3"));
        assert_eq!(w.merged(2), now);
        w.mark(2, "D3:D3");
        w.choose("unmerge-cells");
    }
    assert_eq!(w.reads(2, "C2 C3 D3"), "Q2||");
    // A row has only the end of one, and doesn't repeat that.
    w.merge(0, "A2:A3");
    w.rt.click("table-0-row-2");
    w.rt.frame(FRAME);
    let (x, y) = w.at("table-0-fill");
    w.drag((x, y), (x, y + 3.0 * 34.0));
    assert_eq!(
        (w.merged(0), w.typed(0, "B6")),
        ("A2:A3".into(), "$3200".into())
    );
}

#[test]
fn rows_and_columns_that_come_and_go_change_a_merged_cell() {
    let mut w = Window::open();
    w.merge(0, "B2:C3");
    let text = w.typed(0, "B2");
    w.rt.update(|s, _| {
        s.project_mut().tables[1]
            .sheet
            .enter(pos("D2"), "=Revenue::B2");
    });
    let step = |w: &mut Window, heading: &str, id: &str, now: &str| {
        w.menu(heading, id);
        assert_eq!(w.merged(0), now, "{id} at {heading}");
        let holder = w
            .table(0)
            .merges
            .iter()
            .next()
            .map_or(pos("B2"), |area| area.min);
        assert_eq!(w.typed(0, &holder.to_string()), text);
        assert_eq!(w.typed(1, "D2"), format!("=Revenue::{holder}"));
    };
    // Between its cells it grows, beside them it moves.
    step(&mut w, "table-0-row-1", "row-below", "B2:C4");
    step(&mut w, "table-0-col-2", "col-left", "B2:D4");
    step(&mut w, "table-0-row-0", "row-below", "B3:D5");
    assert!(w.table(0).sheet.cell(pos("C3")).is_none());
    // Without its first row or column it has the content in the next.
    step(&mut w, "table-0-row-2", "delete-rows", "B3:D4");
    step(&mut w, "table-0-col-1", "delete-cols", "B3:C4");
    w.shortcut('z');
    assert_eq!(w.merged(0), "B3:D4");
    w.chord(Key::Command('z'), Mods::CMD | Mods::SHIFT);
    step(&mut w, "table-0-row-3", "delete-rows", "B3:C3");
    w.menu("table-0-col-2", "delete-cols");
    assert_eq!((w.merged(0), w.typed(0, "B3")), ("".into(), text));
}

#[test]
fn rows_and_columns_move_around_merged_cells_but_not_through_them() {
    let mut w = Window::open();
    w.merge(0, "A1:B1");
    w.merge(0, "B3:B4");
    let click = |w: &mut Window, key: &str| {
        w.rt.frame(1.0);
        w.rt.click(key);
        w.rt.frame(FRAME);
    };
    let title = "Channel Sales";
    // The first column of the title goes last in it, and the title stays first.
    click(&mut w, "table-0-col-0");
    assert_eq!(w.selection(), "A1:A6");
    w.run("move-cols-right");
    assert_eq!(
        (w.merged(0), w.typed(0, "A1")),
        ("A1:B1 A3:A4".into(), title.into())
    );
    assert_eq!(
        (w.selection(), w.typed(0, "B2")),
        ("B1:B6".into(), "Online".into())
    );
    for id in ["move-cols-right", "sort-up:1"] {
        w.rt.update(|s, tx| s.command(id, tx));
        w.rt.frame(FRAME);
        let why = w.rt.state.notice.take().unwrap();
        assert!(why.contains("Unmerge"), "{why}");
        assert_eq!(w.merged(0), "A1:B1 A3:A4");
    }
    click(&mut w, "table-0-row-2");
    w.run("move-rows-up");
    assert_eq!(w.rt.state.notice.take(), Some(merges::TORN));
    // Both of its rows together can go.
    click(&mut w, "table-0-D6");
    w.mark(0, "A3:D4");
    w.run("move-rows-up");
    assert_eq!(
        (w.merged(0), w.typed(0, "B4")),
        ("A1:B1 A2:A3".into(), "Online".into())
    );
}

#[test]
fn a_heading_chooses_its_row_or_column_without_the_rest_of_a_merged_cell() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.merge(0, "A1:D1");
    let title = w.typed(0, "A1");
    w.rt.click("table-0-col-1");
    assert_eq!(w.selection(), "B1:B6");
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    assert_eq!(w.selection(), "B1:B6");
    w.run("italic");
    let italic = |w: &Window, at: &str| w.table(0).sheet.style(pos(at)).italic;
    assert_eq!(
        ["A1", "B2", "C2"].map(|at| italic(&w, at)),
        [false, true, false]
    );
    w.press(Key::Backspace);
    assert_eq!(
        (w.typed(0, "A1"), w.typed(0, "B2")),
        (title.clone(), "".into())
    );
    w.run("delete-cols");
    assert_eq!(
        (w.merged(0), w.typed(0, "B2")),
        ("A1:C1".into(), "$1900".into())
    );
    assert_eq!(w.typed(0, "A1"), title);
}

#[test]
fn a_copy_of_a_table_and_one_on_its_side_have_the_merged_cells() {
    let mut w = Window::open();
    w.merge(0, "A2:B3");
    w.mark(0, "A1:C4");
    w.run("table-from-selection");
    assert_eq!(
        (w.merged(2), w.typed(2, "C2")),
        ("A2:B3".into(), "$1900".into())
    );
    w.shortcut('d');
    assert_eq!(w.merged(3), "A2:B3");
    let text = w.typed(3, "A2");
    w.run("transpose-table");
    assert_eq!((w.merged(3), w.typed(3, "B1")), ("B1:C2".into(), text));
}

#[test]
fn a_merged_cell_goes_on_beside_a_frozen_column() {
    let mut w = Window::open();
    w.merge(0, "A2:B3");
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].freeze_col = true;
        p.tables[0].position.set([0.0; 2]);
        p.pan.set([-40.0, 0.0]);
    });
    w.rt.frame(1.0);
    let place = |w: &Window, at: &str| w.rt.presented(&format!("table-0-{at}")).unwrap().0;
    let (first, rest) = (place(&w, "A2"), place(&w, "B2"));
    assert_eq!((rest[1], rest[3]), (first[1], first[3]));
    assert!(
        rest[0] < first[0] + first[2] && rest[2] > 20.0,
        "{first:?} {rest:?}"
    );
    w.rt.click("table-0-D5");
    let to = w.at("table-0-C4");
    w.drag((rest[0] + rest[2] - 8.0, rest[1] + 40.0), to);
    assert_eq!(w.selection(), "A2:C4");
}

#[test]
fn sorting_takes_merged_cells_of_a_row_along() {
    let mut w = Window::open();
    w.merge(0, "C3:D3");
    w.menu("table-0-col-1", "sort-up");
    assert_eq!(w.rt.state.notice, None);
    assert_eq!(
        (w.merged(0), w.typed(0, "A4")),
        ("C4:D4".into(), "Retail".into())
    );
    w.shortcut('z');
    assert_eq!(w.merged(0), "C3:D3");
    w.merge(0, "A4:A5");
    w.menu("table-0-col-1", "sort-up");
    let why = "Unmerge the cells that span several rows before sorting.";
    assert_eq!(
        (w.rt.state.notice, w.typed(0, "A3")),
        (Some(why), "Retail".into())
    );
}

#[test]
fn a_partly_hidden_merged_cell_still_shows_what_it_has() {
    let mut w = Window::open();
    let clipboard = rune::clipboard::memory();
    w.rt.use_clipboard(&clipboard);
    w.merge(0, "A2:B3");
    let text = "Online $4,800.00\nRetail $3,200.00";
    w.menu("table-0-col-0", "hide-cols");
    w.menu("table-0-row-1", "hide-rows");
    assert_eq!(
        (w.merged(0), w.rt.find("table-0-A2").is_some()),
        ("A2:B3".into(), true)
    );
    w.mark(0, "A2:C4");
    w.shortcut('c');
    let copied = clipboard.text().unwrap();
    let quoted = format!("\"{text}\"\t$1,650.00\n$2,400.00\t$1,100.00");
    assert_eq!(copied.as_str(), quoted);
    let csv = w.rt.state.project().table_text(0, ',');
    assert_eq!(csv.matches("Online").count(), 1);
    // It can be changed as before.
    w.mark(0, "A2:A2");
    w.keys("Both\n");
    assert_eq!(w.typed(0, "A2"), "Both");
    w.run("show-cols");
    w.run("show-rows");
    assert_eq!(
        (w.merged(0), w.showing(0, "A2")),
        ("A2:B3".into(), "Both".into())
    );
    // A filter that lets only its second row through does the same.
    w.menu("table-0-col-2", "filter:2:2");
    assert!(!w.table(0).row_visible(1) && w.table(0).row_visible(2));
    assert!(w.rt.find("table-0-A2").is_some());
}

#[test]
fn formulas_read_a_partly_hidden_merged_cell_by_its_first_cell() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.rt.frame(FRAME);
    w.mark(2, "C5:C5");
    w.keys("10\n");
    w.mark(2, "D5:D5");
    w.keys("=C5*2\n");
    w.merge(2, "A2:B2");
    w.menu("table-2-col-0", "hide-cols");
    // What is dropped on it is in its first cell, which nobody sees.
    w.mark(2, "C5:C5");
    w.drag(w.at("table-2-move-cells-left"), w.at("table-2-A2"));
    assert_eq!(w.rt.state.notice, None);
    assert_eq!(w.reads(2, "A2 B2 C5 D5"), "10|||=A2*2");
    assert_eq!(w.showing(2, "D5"), "20");
    // A copy is as far from there as its formula is.
    w.run("show-cols");
    w.mark(2, "B3:B3");
    w.keys("=A3*2\n");
    w.merge(2, "B3:B4");
    w.menu("table-2-row-2", "hide-rows");
    w.mark(2, "B3:B3");
    w.shortcut('c');
    w.mark(2, "C6:C6");
    w.shortcut('v');
    assert_eq!(w.typed(2, "C6"), "=B6*2");
}

#[test]
fn keys_go_on_from_the_part_of_a_merged_cell_that_shows() {
    let mut w = Window::open();
    let at = |w: &Window| w.rt.state.project().active.1.to_string();
    w.merge(0, "A1:D1");
    w.menu("table-0-col-0", "hide-cols");
    w.rt.click("table-0-A1");
    w.press(Key::Down);
    assert_eq!(at(&w), "B2");
    w.rt.frame(1.0);
    w.rt.click("table-0-A1");
    w.keys("Title\n5\n");
    let read = w.reads(0, "A1 A2 B2");
    assert_eq!((read.as_str(), at(&w)), ("Title|Online|5", "B3".into()));
    w.run("show-cols");
    // The same across, where a filter leaves only the second of its rows.
    w.merge(0, "A2:A3");
    w.menu("table-0-col-1", "filter:1:2");
    assert!(!w.table(0).row_visible(1) && w.table(0).row_visible(2));
    for key in [Key::Right, Key::Tab] {
        w.rt.frame(1.0);
        w.rt.click("table-0-A2");
        w.press(key.clone());
        assert_eq!(at(&w), "B3", "{key:?}");
    }
    // Once it comes apart, the filter hides the cell with its content.
    w.rt.frame(1.0);
    w.rt.click("table-0-A2");
    w.choose("unmerge-cells");
    assert_eq!((w.merged(0), at(&w)), ("A1:D1".into(), "A1".into()));
}

#[test]
fn a_column_without_a_cell_of_its_own_is_looked_through_only_once() {
    let mut w = Window::open();
    let both = |row| Rect::new(Pos::new(2, row), Pos::new(3, row));
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].rows = 300;
        (0..300).for_each(|row| p.tables[0].merge(both(row)));
        p.recalculate();
    });
    w.rt.frame(FRAME);
    w.rt.click("table-0-col-3");
    w.rt.frame(FRAME);
    let before = merges::WALKS.get();
    for _ in 0..3 {
        w.rt.state.menu_items();
        w.rt.frame(FRAME);
    }
    let walks = merges::WALKS.get() - before;
    assert!(walks < 3, "{walks}");
    // It is another one as soon as there is one, or as that is hidden.
    let stands = |w: &Window| w.rt.state.project().cell().to_string();
    assert_eq!(stands(&w), "C1");
    for (row, hidden, now) in [(40, false, "D41"), (30, false, "D31"), (30, true, "D41")] {
        w.rt.update(|s, _| {
            let t = &mut s.project_mut().tables[0];
            match hidden {
                true => _ = t.hidden_rows.insert(row),
                false => t.unmerge(&[both(row)]),
            }
        });
        assert_eq!(stands(&w), now);
    }
}

#[test]
fn filled_and_pasted_cells_are_not_merged_across_a_header_or_footer() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.rt.frame(FRAME);
    w.mark(2, "B3:B3");
    w.keys("Q1\n");
    w.run("footer");
    w.merge(2, "B3:B4");
    let refused = |w: &mut Window| {
        assert_eq!(w.rt.state.notice.take(), Some(merges::MIXED));
        assert_eq!((w.merged(2), w.table(2).rows), ("B3:B4".into(), 6));
        w.rt.frame(1.0);
    };
    let (x, y) = w.at("table-2-fill");
    w.drag((x, y), (x, y + 2.0 * 34.0));
    refused(&mut w);
    w.mark(2, "B3:B3");
    w.shortcut('c');
    w.mark(2, "C1:C1");
    w.shortcut('v');
    refused(&mut w);
    w.rt.click("table-2-B3");
    let to = w.at("table-2-C1");
    w.drag(w.at("table-2-move-cells-top"), to);
    refused(&mut w);
    // Above the footer there will be room for it.
    w.mark(2, "C5:C5");
    w.shortcut('v');
    assert_eq!((w.rt.state.notice, w.table(2).rows), (None, 7));
    assert_eq!(w.merged(2), "B3:B4 C5:C6");
    // What begins in the footer makes another row the footer.
    w.mark(2, "D7:D7");
    let before = w.table(2).clone();
    w.shortcut('v');
    assert_eq!(w.rt.state.notice.take(), Some(merges::MIXED));
    assert!(w.table(2).same(&before));
    // A block without any row is none.
    assert!(before.replacing(&before.merges, [&[1], &[]], &[]) == Ok(before.merges.clone()));
}

#[test]
fn a_refused_paste_changes_nothing() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.rt.frame(FRAME);
    w.run("footer");
    w.merge(2, "B2:B3");
    w.shortcut('c');
    // Its second row would go below this one, into a new row above the footer.
    w.menu("table-2-row-4", "hide-rows");
    w.mark(2, "C4:C4");
    let before = w.table(2).clone();
    w.shortcut('v');
    let why = w.rt.state.notice.take().unwrap();
    assert!(why.starts_with("Show what is hidden"), "{why}");
    assert!(w.table(2).same(&before));
}

#[test]
fn nothing_leaves_a_merged_cell_partly_in_a_header_or_footer() {
    let mut w = Window::open();
    let refused = |w: &mut Window, i: usize, merged: &str, what: &str| {
        assert_eq!(w.rt.state.notice.take(), Some(merges::HALF), "{what}");
        assert_eq!(w.merged(i), merged, "{what}");
        w.rt.frame(1.0);
    };
    w.mark(0, "A1:A1");
    w.run("header-col");
    w.merge(0, "A1:B1");
    w.run("header");
    refused(&mut w, 0, "A1:B1", "a body cell again");
    w.menu("table-0-row-0", "row-above");
    refused(&mut w, 0, "A1:B1", "below a new header");
    w.mark(0, "C2:C2");
    w.run("footer");
    w.merge(0, "A6:B6");
    w.run("footer");
    refused(&mut w, 0, "A1:B1 A6:B6", "no footer any more");
    w.merge(0, "C2:C3");
    w.menu("table-0-row-0", "delete-rows");
    refused(&mut w, 0, "A1:B1 A6:B6 C2:C3", "in place of the header");
    w.mark(0, "D6:D6");
    w.rt.update(|s, tx| s.paste("1\n2", tx));
    refused(&mut w, 0, "A1:B1 A6:B6 C2:C3", "above a new footer");
    let t = w.table(0);
    assert!(t.sheet.header && t.header_col && t.footer && t.rows == 6);
    // By itself, a footer is a row like any other.
    w.mark(0, "A6:B6");
    w.run("table-from-selection");
    let t = w.table(2);
    assert_eq!((w.merged(2).as_str(), t.rows), ("A1:B1", 1));
    assert!(!t.header_col && !t.sheet.header);
    w.shortcut('z');

    // The switches in the inspector are the same.
    w.rt.click("add-table");
    w.rt.frame(FRAME);
    w.run("header-col");
    w.merge(2, "A1:C1");
    w.run("transpose-table");
    refused(&mut w, 2, "A1:C1", "on its side");
    w.rt.click("table-2-title");
    w.run("inspector");
    w.reveal_control("table-header");
    w.rt.click("table-header");
    refused(&mut w, 2, "A1:C1", "in the inspector");
    assert!(w.table(2).sheet.header && w.table(2).header_col);
    // An empty one gives way when the table gets smaller, and stays above the footer.
    w.mark(2, "C2:C2");
    w.run("footer");
    w.merge(2, "B3:C5");
    let (x, y) = w.at("table-2-resize");
    w.drag((x, y), (x, y - 34.0));
    let now = (w.table(2).rows, w.merged(2));
    assert_eq!(now, (5, "A1:C1 B3:C4".into()));
}

#[test]
fn a_library_opens_without_merged_cells_that_nobody_could_have_made() {
    use serde_json::{Value, json};
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.merge(0, "A2:A3");
    w.rt.frame(1.0);
    drop(w);
    let bytes = std::fs::read(file.path()).unwrap();
    let mut data: Value = serde_json::from_slice(&bytes).unwrap();
    let good = data["projects"][0]["tables"][0]["merges"].clone();
    assert_eq!(good, json!([[0, 1, 0, 2]]));
    // One cell, over another, beyond the table, over something that would be hidden, across the
    // header, and no area.
    data["projects"][0]["tables"][0]["merges"] = json!([
        [0, 1, 0, 2],
        [3, 3, 3, 3],
        [0, 2, 0, 3],
        [3, 4, 4, 5],
        [1, 3, 2, 3],
        [1, 0, 1, 1],
        "bad"
    ]);
    let w = persistence_tests::repaired(&file, data, "merged cells");
    assert_eq!(
        (w.merged(0), w.typed(0, "C4")),
        ("A2:A3".into(), "$1100".into())
    );
}

#[test]
fn many_merged_cells_open_without_going_through_all_of_them_for_each() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[0];
        t.rows = 400;
        for row in 6..400 {
            t.sheet.enter(Pos::new(0, row), "Both");
            t.merge(Rect::new(Pos::new(0, row), Pos::new(1, row)));
        }
        p.recalculate();
    });
    let (bytes, _) = xlsx::workbook(w.rt.state.project()).unwrap();
    let before = merges::WALKS.get();
    let (read, _) = xlsx_read::read(&bytes, "Many").unwrap();
    let walks = merges::WALKS.get() - before;
    assert_eq!(read.tables[0].merges.iter().count(), 394);
    assert!(walks < 60, "{walks}");
}

#[test]
fn titles_wider_than_their_data_do_not_keep_a_workbook_from_opening() {
    let days = |count: usize| {
        let mut w = Window::open();
        w.rt.update(|s, _| {
            let day = |n| {
                let mut t = Table::new(&format!("Day {n}"), Default::default());
                (t.cols, t.rows) = (8, 2);
                t.sheet.enter(pos("A1"), "All of the day");
                t.sheet.enter(pos("H2"), "7");
                t
            };
            *s.project_mut() = Project::new("Month".into(), (0..count).map(day).collect());
        });
        let (bytes, _) = xlsx::workbook(w.rt.state.project()).unwrap();
        let parts = files_tests::excel_parts(&bytes).into_iter();
        let parts = parts.map(|(name, text)| {
            let title = "</sheetData><mergeCells><mergeCell ref=\"A1:Z1\"/></mergeCells>";
            (name, text.replace("</sheetData>", title))
        });
        let bytes = xlsx::zip(parts.collect()).unwrap();
        let (read, _) = xlsx_read::read(&bytes, "Month").unwrap();
        let sizes = read.tables.iter().map(|t| {
            let title = t.merges.iter().next().unwrap();
            (t.cols, title.to_string())
        });
        sizes.collect::<Vec<_>>()
    };
    assert_eq!(days(2), vec![(26, "A1:Z1".to_owned()); 2]);
    assert_eq!(days(31), vec![(8, "A1:H1".to_owned()); 31]);
}

#[test]
fn excel_keeps_merged_cells_both_ways() {
    let mut w = Window::open();
    w.merge(0, "A1:D1");
    w.merge(0, "B4:C5");
    let p = w.rt.state.project();
    let (bytes, _) = xlsx::workbook(p).unwrap();
    let sheet = files_tests::excel_parts(&bytes)["xl/worksheets/sheet1.xml"].clone();
    let merges = "</sheetData><mergeCells count=\"2\"><mergeCell ref=\"A1:D1\"/><mergeCell ref=\"B4:C5\"/></mergeCells></worksheet>";
    assert!(sheet.ends_with(merges), "{sheet}");
    let (read, _) = xlsx_read::read(&bytes, "Back").unwrap();
    let areas = |t: &Table| t.merges.iter().map(|r| r.to_string()).collect::<Vec<_>>();
    assert_eq!(areas(&read.tables[0]), ["A1:D1", "B4:C5"]);
    assert_eq!(
        read.tables[0].sheet.input(pos("B4")),
        p.tables[0].sheet.input(pos("B4"))
    );

    // A title goes as far as its cell, and a file never hides anything here.
    let mut parts = files_tests::excel_parts(&bytes);
    let cell =
        |at: &str, text: &str| format!("<c r=\"{at}\" t=\"inlineStr\"><is><t>{text}</t></is></c>");
    let rows = format!(
        "<row r=\"1\">{}</row><row r=\"2\">{}{}</row><row r=\"3\">{}</row>",
        cell("A1", "Title"),
        cell("A2", "One"),
        cell("B2", "Two"),
        cell("A3", "Three")
    );
    let refs = ["A1:E1", "A2:B2", "A3:XFD3", "C2:D2", "nonsense"];
    let refs: String = refs
        .iter()
        .map(|r| format!("<mergeCell ref=\"{r}\"/>"))
        .collect();
    parts.insert("xl/worksheets/sheet1.xml".into(), format!(
        "<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData>{rows}</sheetData><mergeCells>{refs}</mergeCells></worksheet>"
    ));
    let bytes = xlsx::zip(parts.into_iter().collect()).unwrap();
    let (read, _) = xlsx_read::read(&bytes, "Odd").unwrap();
    let t = &read.tables[0];
    assert_eq!(
        (t.cols, areas(t)),
        (5, vec!["A1:E1".into(), "A3:E3".into(), "C2:D2".into()])
    );
    assert_eq!(t.sheet.input(pos("B2")), "Two");
}

#[test]
fn headers_resizing_and_new_rows_respect_merged_cells() {
    let mut w = Window::open();
    w.mark(0, "A1:A1");
    w.run("header");
    w.merge(0, "A1:B2");
    for id in ["header", "header-col"] {
        w.run(id);
        assert_eq!(w.rt.state.notice.take(), Some(merges::HALF), "{id}");
    }
    assert!(!w.table(0).sheet.header && !w.table(0).header_col);
    // A footer gets a row of its own.
    w.merge(0, "D5:D6");
    w.run("footer");
    assert_eq!((w.table(0).rows, w.merged(0)), (7, "A1:B2 D5:D6".into()));
    w.shortcut('z');
    // The table ends where a cell with something in it ends, and an empty one gives way.
    w.rt.click("table-0-add-row");
    w.rt.frame(FRAME);
    w.merge(0, "A7:C7");
    let (x, y) = w.at("table-0-resize");
    w.drag((x, y), (x - 500.0, y - 34.0));
    let t = w.table(0);
    assert_eq!((t.cols, t.rows, w.merged(0)), (4, 6, "A1:B2 D5:D6".into()));
    w.shortcut('z');
    assert_eq!(w.merged(0), "A1:B2 A7:C7 D5:D6");
}

#[test]
fn an_array_does_not_go_into_merged_cells() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.rt.frame(FRAME);
    w.merge(2, "A3:B4");
    w.mark(2, "A2:A2");
    w.keys("=SEQUENCE(3)\n");
    assert_eq!(
        (w.showing(2, "A2"), w.showing(2, "A3")),
        ("#SPILL!".into(), "".into())
    );
    w.mark(2, "A3:A3");
    w.choose("unmerge-cells");
    assert_eq!(
        (w.showing(2, "A2"), w.showing(2, "A4")),
        ("1".into(), "3".into())
    );
    w.mark(2, "A3:B4");
    w.choose("merge-cells");
    assert!(
        w.rt.state
            .notice
            .unwrap()
            .starts_with("An array formula fills some of these")
    );
}

#[test]
fn lines_go_around_a_merged_cell_and_long_text_stays_in_it() {
    let mut w = Window::open();
    w.mark(0, "B3:C4");
    w.run("border:all");
    w.run("merge-cells");
    let t = w.table(0);
    let around = borders::neighbors(t);
    let sides = |at: &str| borders::resolved(t, pos(at), &around).map(|line| line.is_some());
    assert_eq!(sides("B3"), [true, false, false, true]);
    assert_eq!(sides("C4"), [false, true, true, false]);
    assert_eq!((sides("D3")[3], sides("B5")[0]), (true, true));
    // An outline afterwards goes around all of it, too.
    w.run("border:none");
    w.run("border:outline");
    let t = w.table(0);
    let sides = |at: &str| borders::resolved(t, pos(at), &around).map(|line| line.is_some());
    assert_eq!(
        (sides("C3"), sides("B4")),
        ([true, true, false, false], [false, false, true, true])
    );

    // Text in one row wraps in the room of all its columns.
    let words =
        "Everything that was sold in the shops and online this year, without what came back";
    let height = |w: &Window, row: u32| w.table(0).height(row);
    w.mark(0, "A2:A2");
    w.keys(words);
    w.press(Key::Enter);
    w.mark(0, "A2:A2");
    w.run("wrap");
    let narrow = height(&w, 1);
    w.mark(0, "B2:D2");
    w.press(Key::Backspace);
    w.merge(0, "A2:D2");
    assert!(
        height(&w, 1) < narrow && height(&w, 1) > view::CELL_H,
        "{narrow}"
    );
    // Over several rows, it takes the room there is.
    w.shortcut('z');
    w.mark(0, "A3:A5");
    w.press(Key::Backspace);
    w.merge(0, "A2:A5");
    assert_eq!(height(&w, 1), view::CELL_H);
}

#[test]
fn totals_and_duplicates_see_a_merged_cell_as_one() {
    let mut w = Window::open();
    w.mark(0, "B4:B4");
    w.press(Key::Backspace);
    w.mark(0, "B6:B6");
    w.press(Key::Backspace);
    w.merge(0, "B3:B4");
    w.mark(0, "B6:B6");
    w.run("total-sum");
    assert_eq!(
        (w.typed(0, "B6"), w.showing(0, "B6")),
        ("=SUM(B2:B5)".into(), "$9,600.00".into())
    );
    // Rows that share a cell aren't deleted without a word.
    w.rt.update(|s, _| {
        let p = s.project_mut();
        for at in ["A3", "C3", "D3", "A4", "C4", "D4"] {
            p.tables[0].sheet.enter(pos(at), "Same");
        }
        p.tables[0].sheet.enter(pos("B3"), "");
        p.recalculate();
    });
    w.run("delete-duplicates");
    w.rt.frame(FRAME);
    let found = w.rt.elements();
    let found = found
        .iter()
        .find(|e| e.key.as_deref() == Some("duplicates-count"));
    let found = found.unwrap().accessible_name.clone().unwrap();
    assert!(found.starts_with("1 duplicate row found.") && found.contains("Unmerge the cells"));
    w.rt.click("duplicates-delete");
    w.rt.frame(FRAME);
    assert_eq!((w.table(0).rows, w.merged(0)), (6, "B3:B4".into()));
}

#[cfg(target_os = "macos")]
#[test]
fn a_page_shows_a_merged_cell_once_and_breaks_before_it() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[0];
        t.rows = 60;
        for row in (1..60).step_by(4) {
            t.sheet.enter(Pos::new(0, row), &format!("Group {row}"));
            t.merge(Rect::new(Pos::new(0, row), Pos::new(1, (row + 3).min(59))));
        }
        p.recalculate();
    });
    let plan = printing::pages(w.rt.state.project(), &rune::PrintOptions::new(), true).unwrap();
    let pages = plan["pages"].as_array().unwrap();
    assert!(pages.len() > 1);
    for page in pages {
        let (clip, body) = (&page["clip"], page["body"].as_array().unwrap());
        let end = clip[1].as_f64().unwrap() + clip[3].as_f64().unwrap() + 0.1;
        let groups = body
            .iter()
            .filter(|op| op["text"].as_str().unwrap().starts_with("Group"));
        for op in groups {
            let bottom = op["r"][1].as_f64().unwrap() + op["r"][3].as_f64().unwrap();
            assert!(bottom <= end, "{op}");
        }
    }
    let all = pages
        .iter()
        .flat_map(|page| page["body"].as_array().unwrap());
    let groups = all.filter(|op| op["text"].as_str().unwrap().starts_with("Group"));
    assert_eq!(groups.count(), 15);
}

#[cfg(target_os = "macos")]
#[test]
fn a_merged_cell_higher_than_a_page_goes_on_over_the_next() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[0];
        t.rows = 80;
        t.sheet.enter(pos("A7"), "Long");
        t.merge(area("A7:A80"));
        p.recalculate();
    });
    let plan = printing::pages(w.rt.state.project(), &rune::PrintOptions::new(), true).unwrap();
    let pages = plan["pages"].as_array().unwrap();
    assert!(pages.len() > 1);
    for page in pages {
        let body = page["body"].as_array().unwrap();
        assert_eq!(body.iter().filter(|op| op["text"] == "Long").count(), 1);
    }
}

#[cfg(unix)]
#[test]
fn agents_merge_with_the_same_rules() {
    use serde_json::json;
    let mut w = Window::open();
    let made = json!({"table": "Revenue", "range": "A2:B2"});
    let reply = w.agent("merge_cells", made).unwrap();
    assert_eq!(
        reply["message"],
        "Merged A2:B2. The texts of 2 cells were joined."
    );
    assert_eq!(reply["merged"], json!(["A2:B2"]));
    let read = w.agent("read_table", json!({"table": "Revenue"})).unwrap();
    assert!(agent_tests::as_described(&w, "read_table", &read));
    assert_eq!(
        (&read["merged"], &read["rows"][1][1]),
        (&json!(["A2:B2"]), &json!(""))
    );
    for (range, why) in [
        ("A1:A2", "Header cells"),
        ("C:C", "Whole rows and columns"),
        ("C3", "Select two or more"),
    ] {
        let refused = w.agent("merge_cells", json!({"table": "Revenue", "range": range}));
        assert!(refused.unwrap_err().starts_with(why), "{range}");
    }
    // Nothing is written where nobody would see it, but nothing can be.
    let write = |rows| json!({"table": "Revenue", "start": "A2", "rows": rows});
    let hidden = w
        .agent("write_cells", write(json!([["Web", 7]])))
        .unwrap_err();
    assert!(hidden.starts_with("B2 is a part of the merged cell A2:B2. Write to A2"));
    w.agent("write_cells", write(json!([["Web", ""]]))).unwrap();
    let bold = json!({"table": "Revenue", "range": "B2:B3", "bold": true});
    w.agent("format_cells", bold).unwrap();
    assert!(w.table(0).sheet.style(pos("A2")).bold);
    // What stays in it isn't said to be deleted, and a column chosen by its heading stays one.
    w.rt.click("table-1-col-1");
    let block = json!({"table": "Summary", "range": "A2:B3"});
    w.agent("merge_cells", block).unwrap();
    let text = w.typed(1, "A2");
    let row = json!({"table": "Summary", "range": "2:2", "action": "delete"});
    let reply = w.agent("edit_rows", row).unwrap();
    assert!(reply["deleted"]["A2"].is_null() && reply["deleted"]["C2"].is_object());
    assert_eq!((w.merged(1), w.typed(1, "A2")), ("A2:B2".into(), text));
    assert_eq!(w.selection(), "B1:B5");
    w.shortcut('z');
    w.shortcut('z');
    // All or nothing, and one step.
    let calls = json!({"calls": [
        {"tool": "merge_cells", "arguments": {"table": "Summary", "range": "C2:D3"}},
        {"tool": "merge_cells", "arguments": {"table": "Revenue", "range": "B2", "unmerge": true}}
    ]});
    w.agent("edit", calls).unwrap();
    assert_eq!((w.merged(0), w.merged(1)), ("".into(), "C2:D3".into()));
    w.shortcut('z');
    assert_eq!((w.merged(0), w.merged(1)), ("A2:B2".into(), "".into()));
}

#[cfg(target_os = "macos")]
#[test]
fn a_script_merges_cells_and_takes_them_apart() {
    let mut w = Window::open();
    let source = "const cells = canvas.table('Revenue').range('A2:B2').merge();\n\
        cells.values = cells.values;\n\
        print(cells.values);\n\
        canvas.table('Summary').range('A2:B3').merge().unmerge();";
    let printed = w.cli(&["run", "-"], Some(source)).unwrap();
    assert_eq!(printed, "[[\"Online $4,800.00\",null]]\n");
    assert_eq!((w.merged(0), w.merged(1)), ("A2:B2".into(), "".into()));
}

#[test]
fn grouped_rows_and_cells_over_several_rows_refuse_each_other() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.use_clipboard(&rune::clipboard::memory());
    let rows = [
        ["City", "Kind", "Note", "More"],
        ["Rome", "b", "Long note", ""],
        ["Oslo", "a", "", ""],
        ["Bonn", "b", "", ""],
    ];
    let i = w.with_table("Trips", &rows);
    // A merged cell in one row goes to its group with it.
    w.merge(i, "C2:D2");
    w.go(i, 1, 1);
    w.choose("add-category");
    assert_eq!(
        (w.merged(i), w.typed(i, "C3")),
        ("C3:D3".into(), "Long note".into())
    );
    let refused = "Rows go to their groups in this table";
    w.mark(i, "A2:A3");
    w.choose("merge-cells");
    assert!(w.rt.state.notice.unwrap().starts_with(refused));
    w.go(0, 0, 1);
    w.rt.state.project_mut().far = Some(pos("A3"));
    w.choose("merge-cells");
    assert_eq!(w.merged(0), "A2:A3");
    w.shortcut('c');
    w.go(i, 2, 3);
    w.shortcut('v');
    w.rt.frame(FRAME);
    assert!(w.rt.state.notice.unwrap().starts_with(refused));
    assert_eq!(w.merged(i), "C3:D3");
    // Without its categories it can have them, and then they don't come back.
    w.go(i, 0, 1);
    w.choose("categories");
    w.merge(i, "A2:A3");
    w.choose("categories");
    assert!(w.rt.state.notice.unwrap().starts_with("Unmerge the cells"));
    assert!(!w.table(i).categorized() && w.merged(i) == "A2:A3 C3:D3");
    drop(w);
    let saved = std::fs::read(file.path()).unwrap();
    let mut saved: serde_json::Value = serde_json::from_slice(&saved).unwrap();
    let off = saved.pointer_mut(&format!("/projects/0/tables/{i}/categories/off"));
    *off.unwrap() = false.into();
    std::fs::write(file.path(), saved.to_string()).unwrap();
    let w = file.open();
    assert!(w.table(i).categorized() && w.merged(i) == "C3:D3");
}
