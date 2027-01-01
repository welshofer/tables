#[cfg(unix)]
#[path = "agent_tests.rs"]
mod agent_tests;
#[cfg(target_os = "macos")]
#[path = "applescript_tests.rs"]
mod applescript_tests;
#[path = "arrange_tests.rs"]
mod arrange_tests;
#[cfg(unix)]
#[path = "categories_tests.rs"]
mod categories_tests;
#[path = "chart_tests.rs"]
mod chart_tests;
#[path = "continued_tests.rs"]
mod continued_tests;
#[path = "controls_tests.rs"]
mod controls_tests;
#[path = "curves_tests.rs"]
mod curves_tests;
#[path = "edge_tests.rs"]
mod edge_tests;
#[path = "files_tests.rs"]
mod files_tests;
#[path = "fill_tests.rs"]
mod fill_tests;
#[path = "filter_tests.rs"]
mod filter_tests;
#[path = "find_tests.rs"]
mod find_tests;
#[path = "footer_tests.rs"]
mod footer_tests;
#[path = "formula_tests.rs"]
mod formula_tests;
#[path = "gather_tests.rs"]
mod gather_tests;
#[path = "google_tests.rs"]
mod google_tests;
#[path = "hidden_tests.rs"]
mod hidden_tests;
#[path = "history_tests.rs"]
mod history_tests;
#[path = "identity_tests.rs"]
mod identity_tests;
#[path = "images_tests.rs"]
mod images_tests;
#[path = "keys_tests.rs"]
mod keys_tests;
#[path = "menus_tests.rs"]
mod menus_tests;
#[path = "merges_tests.rs"]
mod merges_tests;
#[path = "notes_tests.rs"]
mod notes_tests;
#[path = "objects_tests.rs"]
mod objects_tests;
#[path = "persistence_tests.rs"]
mod persistence_tests;
#[path = "pivot_calculated_tests.rs"]
mod pivot_calculated_tests;
#[path = "pivot_chart_tests.rs"]
mod pivot_chart_tests;
#[path = "pivot_data_tests.rs"]
mod pivot_data_tests;
#[path = "pivot_drag_tests.rs"]
mod pivot_drag_tests;
#[path = "pivot_drill_tests.rs"]
mod pivot_drill_tests;
#[path = "pivot_idea_tests.rs"]
mod pivot_idea_tests;
#[path = "pivot_plain_tests.rs"]
mod pivot_plain_tests;
#[path = "pivot_subtotal_tests.rs"]
mod pivot_subtotal_tests;
#[cfg(unix)]
#[path = "pivot_tests.rs"]
mod pivot_tests;
#[path = "project_tests.rs"]
mod project_tests;
#[path = "rows_tests.rs"]
mod rows_tests;
#[path = "rules_tests.rs"]
mod rules_tests;
#[path = "sandbox_tests.rs"]
mod sandbox_tests;
#[path = "several_tests.rs"]
mod several_tests;
#[path = "spoken_tests.rs"]
mod spoken_tests;
#[path = "suggest_tests.rs"]
mod suggest_tests;
#[path = "templates_tests.rs"]
mod templates_tests;
#[path = "words_tests.rs"]
mod words_tests;
#[path = "zoom_tests.rs"]
mod zoom_tests;

use super::*;
use rune::{Env, Key, Runtime, WheelEvent};

const B2: Pos = Pos::new(1, 1);
const D5: Pos = Pos::new(3, 4);
const TOTAL: &str = "=SUM(Revenue::B2:B5)";
const FRAME: f64 = 1.0 / 60.0;

pub(super) struct Window {
    pub(super) rt: Runtime<Canvas>,
}

impl Window {
    fn hold_mods(&mut self, mods: Mods) {
        self.rt.physical_key_input_with_modifier(
            rune::PhysicalInput::Modifiers(mods),
            None,
            None,
            None,
        );
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        if self.rt.state.storage.is_some() {
            self.rt.update(|s, tx| s.leave(tx));
        }
    }
}

#[test]
fn handles_keep_starting_row_boundaries() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[0];
        t.sheet.clear(Rect::new(Pos::new(3, 0), Pos::new(3, 5)));
        t.sheet.restyle(Rect::cell(Pos::new(3, 5)), |st| {
            st.wrap = true;
            st.size = Some(48);
        });
        p.recalculate();
    });
    w.rt.frame(FRAME);
    let (x, y) = w.at("table-0-resize");
    w.rt.pointer_down(x, y);
    for dx in [-104.0, -110.0] {
        w.rt.pointer_move(x + dx, y);
        w.rt.frame(FRAME);
        assert_eq!(w.rt.state.project().tables[0].rows, 6);
    }
    w.rt.pointer_up(x - 110.0, y);
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().tables[0].cols, 3);
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[0].cols, 4);
}

#[test]
fn handles_and_column_commands_copy_shared_formats() {
    for command in ["click", "drag", "before", "after"] {
        let mut w = Window::open();
        w.rt.click("table-0-B2");
        w.rt.update(|s, _| {
            let t = &mut s.project_mut().tables[0];
            t.header_col = true;
            t.footer = true;
            for (row, format) in [(1, Format::Currency), (2, Format::Checkbox)] {
                t.sheet
                    .restyle(Rect::new(Pos::new(1, row), Pos::new(3, row)), |st| {
                        st.format = format;
                        st.fill = Some(Tint::Purple);
                        st.bold = true;
                        st.align = Some(HAlign::Right);
                    });
            }
            for (col, tint) in [(1, Tint::Blue), (2, Tint::Orange), (3, Tint::Green)] {
                for row in [0, 5] {
                    t.sheet
                        .restyle(Rect::cell(Pos::new(col, row)), |st| st.fill = Some(tint));
                }
            }
        });
        w.rt.frame(FRAME);
        match command {
            "click" => w.rt.click("table-0-add-column"),
            "drag" => {
                let (x, y) = w.at("table-0-add-column");
                w.drag((x, y), (x + 104.0, y));
            }
            "before" => w.menu("table-0-col-1", "col-left"),
            _ => w.menu("table-0-col-3", "col-right"),
        }
        w.rt.frame(FRAME);
        let t = &w.rt.state.project().tables[0];
        let col = if command == "before" { 1 } else { 4 };
        for row in [1, 2] {
            let style = t.sheet.style(Pos::new(col, row));
            assert_eq!(style, t.sheet.style(Pos::new(2, row)));
        }
        for row in [0, 5] {
            assert_eq!(t.sheet.style(Pos::new(col, row)).fill, None);
        }
        w.shortcut('z');
        assert_eq!(w.rt.state.project().tables[0].cols, 4);
    }
}

#[test]
fn handles_follow_pinned_headings() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].freeze_col = true;
        p.tables[0].freeze_row = true;
        p.pan_to([-70.0, -100.0]);
    });
    w.rt.frame(FRAME);
    assert!((w.at("table-0-add-column").1 - w.at("table-0-col-3").1 - 0.5).abs() < 0.01);
    assert!((w.at("table-0-add-row").0 - w.at("table-0-row-2").0 - 0.5).abs() < 0.01);
    w.rt.click("table-0-add-column");
    w.rt.click("table-0-add-row");
    let t = &w.rt.state.project().tables[0];
    assert_eq!((t.cols, t.rows), (5, 7));
}

#[test]
fn handles_do_nothing_while_another_one_is_dragged() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-B2");
    let (x, y) = w.at("table-0-add-row");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x, y + 34.0);
    w.rt.frame(FRAME);
    w.rt.update(|_, tx| tx.focus("table-0-add-column", true));
    w.press(Key::Enter);
    w.press(Key::Escape);
    w.rt.pointer_up(x, y + 34.0);
    w.rt.frame(1.0);
    let t = &w.rt.state.project().tables[0];
    assert_eq!((t.cols, t.rows), (4, 6));
    assert!(t.sheet.cells().keys().all(|at| at.col < 4 && at.row < 6));
    drop(w);
    assert_eq!(file.open().rt.state.project().tables[0].cols, 4);
}

#[test]
fn handles_keep_blank_noted_cells() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.rt.update(|s, _| {
        s.project_mut().tables[2]
            .sheet
            .set_note(Pos::new(3, 5), Some("Keep this note."))
    });
    w.rt.frame(FRAME);
    let (x, y) = w.at("table-2-resize");
    w.drag((x, y), (x - 500.0, y - 300.0));
    let t = &w.rt.state.project().tables[2];
    assert_eq!((t.cols, t.rows), (4, 6));
    assert_eq!(t.sheet.note(Pos::new(3, 5)), Some("Keep this note."));
}

#[test]
fn edge_handles_click_preview_shrink_and_undo_at_every_zoom() {
    for zoom in [0.5, 1.0, 2.0] {
        let mut w = Window::open();
        w.rt.set_viewport((2300.0, 1500.0), 2.0);
        w.rt.click("table-0-B2");
        w.rt.update(|s, tx| {
            s.project().tables[1].position.set([1500.0, 0.0]);
            s.zoom_at(zoom, [layout::EDGE; 2], tx);
        });
        w.rt.frame(FRAME);
        let size = |w: &Window| {
            let t = &w.rt.state.project().tables[0];
            (t.cols, t.rows)
        };
        for (key, click, grown, delta) in [
            ("table-0-add-column", (5, 6), (6, 6), [208.0, 68.0]),
            ("table-0-add-row", (4, 7), (4, 8), [208.0, 68.0]),
        ] {
            w.rt.click(key);
            w.rt.frame(FRAME);
            assert_eq!(size(&w), click, "{key}, {zoom}");
            w.shortcut('z');
            assert_eq!(size(&w), (4, 6));
            let (x, y) = w.at(key);
            let (dx, dy) = (delta[0] * zoom, delta[1] * zoom);
            w.rt.pointer_move(x, y);
            w.rt.pointer_down(x, y);
            w.rt.frame(FRAME);
            w.rt.pointer_move(x + dx, y + dy);
            w.rt.frame(FRAME);
            assert_eq!(size(&w), grown, "live preview: {key}, {zoom}");
            assert_eq!(w.rt.state.resizing, Some(0));
            w.rt.pointer_up(x + dx, y + dy);
            w.rt.frame(FRAME);
            assert_eq!(size(&w), grown);
            w.shortcut('z');
            assert_eq!(size(&w), (4, 6), "one undo: {key}, {zoom}");
            let mut redo = KeyEvent::from(Key::Command('z'));
            redo.mods = Mods::CMD | Mods::SHIFT;
            w.rt.key(redo);
            w.rt.frame(FRAME);
            assert_eq!(size(&w), grown);
            let (x, y) = w.at(key);
            w.drag((x, y), (x - 1000.0 * zoom, y - 500.0 * zoom));
            assert_eq!(size(&w), (4, 6), "occupied cells stop shrinking");
            w.shortcut('z');
            assert_eq!(size(&w), grown);
            w.shortcut('z');
            assert_eq!(size(&w), (4, 6));
        }
        let all = w.rt.elements();
        let rect = |key: &str| {
            all.iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap()
                .rect
        };
        let [cx, cy, cw, ch] = rect("table-0-add-column");
        let [rx, ry, rw, rh] = rect("table-0-add-row");
        let [tx, ty, tw, th] = rect("table-0");
        assert!(cx >= tx + tw && cy >= ty && cy + ch < ty + th);
        assert!(ry >= ty + th && rx >= tx && rx + rw < tx + tw);
        assert_eq!([cw, ch, rw, rh], [24.0 * zoom; 4]);
    }
}

#[test]
fn edge_handles_keep_footer_styles_filters_hidden_rows_and_saved_edits() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-B2");
    w.run("footer");
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[0];
        t.sheet
            .restyle(Rect::new(B2, Pos::new(1, 4)), |style| style.italic = true);
        t.hidden_rows.insert(3);
        t.hidden_cols.insert(2);
        p.recalculate();
    });
    w.menu("table-0-col-0", "filter:0:1");
    let (x, y) = w.at("table-0-add-row");
    w.drag((x, y), (x + 90.0, y + 68.0));
    let t = &w.rt.state.project().tables[0];
    assert_eq!((t.cols, t.rows), (4, 8));
    assert_eq!(t.sheet.input(Pos::new(1, 7)), "=SUM(B2:B7)");
    assert!(t.is_footer(7) && t.sheet.style(Pos::new(1, 5)).italic);
    assert_eq!((&t.hidden_rows, &t.hidden_cols), (&[3].into(), &[2].into()));
    assert_eq!(t.visible_rows().collect::<Vec<_>>(), [0, 1, 7]);
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[0].rows, 6);
    w.rt.click("table-0-add-row");
    w.rt.click("table-0-add-column");
    w.rt.frame(FRAME);
    let before = w.rt.state.project().tables[0].clone();
    let (x, y) = w.at("table-0-add-row");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x, y + 102.0);
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().tables[0].rows, 10);
    w.press(Key::Escape);
    w.rt.pointer_up(x, y + 102.0);
    w.rt.frame(FRAME);
    assert!(w.rt.state.project().tables[0].same(&before));
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    let t = &w.rt.state.project().tables[0];
    assert_eq!((t.cols, t.rows), (5, 7));
    assert_eq!(t.sheet.input(Pos::new(1, 6)), "=SUM(B2:B6)");
    assert!(t.is_footer(6) && t.sheet.style(Pos::new(1, 5)).italic);
    assert_eq!(t.visible_rows().collect::<Vec<_>>(), [0, 1, 6]);
    assert_eq!((&t.hidden_rows, &t.hidden_cols), (&[3].into(), &[2].into()));
}

#[test]
fn edge_handles_follow_hover_selection_keyboard_and_voiceover_but_not_pivots() {
    use rune::a11y::Action;
    let mut w = Window::open();
    let opacity = |w: &Window, key: &str| {
        w.rt.elements()
            .iter()
            .find(|e| e.key.as_deref() == Some(&format!("{key}-mark")))
            .unwrap()
            .opacity
    };
    for handle in ["resize", "add-row", "add-column"] {
        assert_eq!(opacity(&w, &format!("table-0-{handle}")), 0.0);
        assert_eq!(opacity(&w, &format!("table-1-{handle}")), 1.0);
    }
    let (x, y) = w.at("table-0-A2");
    w.rt.pointer_move(x, y);
    w.rt.frame(FRAME);
    for handle in ["resize", "add-row", "add-column"] {
        assert_eq!(opacity(&w, &format!("table-0-{handle}")), 1.0);
    }
    w.rt.pointer_move(500.0, 600.0);
    w.rt.frame(FRAME);
    assert_eq!(opacity(&w, "table-0-add-row"), 0.0);
    w.rt.click("table-0-title");
    w.rt.pointer_move(500.0, 600.0);
    w.rt.frame(FRAME);
    assert_eq!(opacity(&w, "table-0-add-row"), 1.0);
    assert_eq!(opacity(&w, "table-1-resize"), 0.0);
    w.rt.click("table-0-B2");
    for (key, label) in [
        ("table-0-add-column", "Add Column"),
        ("table-0-add-row", "Add Row"),
    ] {
        let all = w.rt.elements();
        let e = all.iter().find(|e| e.key.as_deref() == Some(key)).unwrap();
        assert_eq!(e.accessible_name.as_deref(), Some(label));
        assert!(e.help.as_ref().unwrap().contains("or drag to add several"));
        assert!(w.rt.accessibility_action(key, Action::Click, None));
        w.rt.frame(FRAME);
    }
    assert_eq!(
        (
            w.rt.state.project().tables[0].cols,
            w.rt.state.project().tables[0].rows
        ),
        (5, 7)
    );
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[0].rows, 6);
    w.rt.update(|_, tx| tx.focus("table-0-add-row", true));
    w.press(Key::Enter);
    assert_eq!(w.rt.state.project().tables[0].rows, 7);
    w.press(Key::Text(" ".into()));
    assert_eq!(w.rt.state.project().tables[0].rows, 8);
    w.rt.click("table-0-title");
    w.run("add-pivot");
    for handle in ["resize", "add-row", "add-column"] {
        assert!(w.rt.find(&format!("table-2-{handle}")).is_none());
    }
}

impl Window {
    pub(super) fn open() -> Self {
        let mut rt = build().headless_runtime((1330.0, 740.0), Env::new(false, 2.0));
        rt.use_clipboard(&rune::clipboard::memory());
        rt.frame(FRAME);
        Self { rt }
    }

    fn at(&self, key: &str) -> (f32, f32) {
        self.rt.find(key).unwrap_or_else(|| panic!("missing {key}"))
    }

    /// Moves everything far from the corner of the canvas. It looks the same, with room all around.
    fn inland(&mut self) {
        self.rt.update(|s, _| {
            let p = s.project();
            let tables = p.tables.iter().map(|t| &t.position);
            for at in tables.chain(p.charts.iter().map(|c| &c.position)) {
                at.set(at.get().map(|v| v + 5000.0));
            }
            p.pan_to(p.pan.get().map(|v| v - 5000.0));
        });
        self.rt.frame(FRAME);
    }

    fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        let rt = &mut self.rt;
        rt.pointer_move(from.0, from.1);
        rt.pointer_down(from.0, from.1);
        rt.frame(FRAME);
        for i in 1..=4 {
            let t = i as f32 / 4.0;
            rt.pointer_move(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
            rt.frame(FRAME);
        }
        rt.pointer_up(to.0, to.1);
        rt.frame(FRAME);
    }

    pub(super) fn press(&mut self, key: Key) {
        self.rt.key(key.into());
        self.rt.frame(FRAME);
    }

    pub(super) fn shortcut(&mut self, c: char) {
        let mut ev = rune::KeyEvent::from(Key::Command(c));
        ev.mods.cmd = true;
        self.rt.key(ev);
        self.rt.frame(FRAME);
        // A paste arrives with the next frame.
        self.rt.frame(FRAME);
    }

    pub(super) fn keys(&mut self, text: &str) {
        for c in text.chars() {
            let key = match c {
                '\n' => Key::Enter,
                '\x1b' => Key::Escape,
                _ => Key::Text(c.to_string()),
            };
            self.rt.key(key.into());
            self.rt.frame(FRAME);
        }
    }
}

#[test]
fn moving_a_table_and_panning_keep_cell_hits_in_step() {
    let mut w = Window::open();
    w.inland();
    let (x, y) = w.at("table-0-title");
    let (a, b) = w.at("table-0-B2");
    let (c, d) = w.at("table-1-B2");
    w.drag((x, y), (x + 24.0, y + 40.0));
    assert_eq!(w.at("table-0-B2"), (a + 24.0, b + 40.0));
    assert_eq!(w.at("table-1-B2"), (c, d));

    w.drag((240.0, 520.0), (260.0, 552.0));
    assert_eq!(w.at("table-0-B2"), (a + 44.0, b + 72.0));
    assert_eq!(w.at("table-1-B2"), (c + 20.0, d + 32.0));

    let mut wheel = WheelEvent::new(-12.0, -16.0).precise(true);
    (wheel.x, wheel.y) = w.at("table-0-B2");
    w.rt.pointer_move(wheel.x, wheel.y);
    w.rt.wheel_event(wheel);
    w.rt.frame(FRAME);
    assert_eq!(w.at("table-0-B2"), (a + 32.0, b + 56.0));
    assert_eq!(w.at("table-1-B2"), (c + 8.0, d + 16.0));

    assert_eq!(w.rt.state.project().results.display(1, B2), "$12,000.00");
    w.rt.click("table-0-B2");
    w.keys("5000\n");
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "5000");
    assert_eq!(w.rt.state.project().tables[1].sheet.input(B2), TOTAL);
    assert_eq!(w.rt.state.project().results.display(1, B2), "$12,200.00");
}

#[test]
fn large_tables_render_the_viewport_and_keep_offscreen_edits() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    let p = w.rt.state.project_mut();
    let t = &mut p.tables[0];
    t.cols = layout::MAX_TABLE_COLS;
    t.rows = layout::MAX_TABLE_ROWS;
    t.sheet.set_width(25, 240.0);
    let last = Pos::new(t.cols - 1, t.rows - 1);
    let dx = t.x(last.col) - t.x(1);
    let dy = (last.row - 1) as f32 * view::CELL_H;
    p.recalculate();
    w.tool("reset");
    w.rt.frame(FRAME);
    let key = format!("table-0-{last}");
    let center = w.at("table-0-B2");
    assert!(w.rt.find(&key).is_none());
    let pan = |w: &mut Window, dx, dy| {
        let mut ev = WheelEvent::new(dx, dy).precise(true);
        (ev.x, ev.y) = center;
        w.rt.pointer_move(ev.x, ev.y);
        w.rt.wheel_event(ev);
        w.rt.frame(FRAME);
    };
    pan(&mut w, -dx, -dy);
    assert_eq!(w.at(&key), center);
    assert!(w.rt.find("table-0-B2").is_none());
    assert!(w.rt.find("table-0-empty-filter").is_none());
    w.rt.click(&key);
    w.keys("4");
    pan(&mut w, dx, dy);
    w.keys("2\n");
    w.rt.frame(1.0);
    drop(w);

    let w = file.open();
    assert_eq!(w.rt.state.project().tables[0].sheet.input(last), "42");
    // Return moves on from the cell, which brings it back into view.
    assert!(w.rt.find(&key).is_some());
}

#[test]
fn windowed_grid_keeps_frozen_headers_and_filtered_row_addresses() {
    let mut w = Window::open();
    let p = w.rt.state.project_mut();
    p.active = (0, B2);
    let t = &mut p.tables[0];
    t.rows = 500;
    t.cols = 50;
    t.freeze_row = true;
    t.freeze_col = true;
    p.recalculate();
    p.filter_command("filter:0:blank");
    w.tool("reset");
    w.rt.frame(FRAME);
    let center = w.at("table-0-D10");
    let t = &w.rt.state.project().tables[0];
    let mut ev = WheelEvent::new(
        t.x(3) - t.x(32),
        (t.row_slot(9) as f32 - t.row_slot(400) as f32) * view::CELL_H,
    )
    .precise(true);
    (ev.x, ev.y) = center;
    w.rt.pointer_move(ev.x, ev.y);
    w.rt.wheel_event(ev);
    w.rt.frame(FRAME);
    assert_eq!(w.at("table-0-AG401"), center);
    assert_eq!(w.at("table-0-A401").1, center.1);
    assert_eq!(w.at("table-0-AG1").0, center.0);
    w.rt.click("table-0-AG401");
    assert_eq!(w.rt.state.project().active, (0, Pos::new(32, 400)));
}

#[test]
fn dragging_a_large_table_draws_newly_visible_cells_before_release() {
    let mut w = Window::open();
    let p = w.rt.state.project_mut();
    p.tables[0].rows = 500;
    p.recalculate();
    w.tool("reset");
    w.inland();
    let before = w.at("table-0-B2");
    let (x, y) = w.at("table-0-title");
    assert!(w.rt.find("table-0-B102").is_none());
    w.rt.pointer_move(x, y);
    w.rt.pointer_down(x, y);
    w.rt.frame(FRAME);
    let target = y - 100.0 * view::CELL_H;
    w.rt.pointer_move(x, target);
    w.rt.frame(FRAME);
    assert_eq!(w.at("table-0-B102"), before);
    w.rt.pointer_up(x, target);
    w.rt.frame(FRAME);
    w.rt.click("table-0-B102");
    assert_eq!(w.rt.state.project().active, (0, Pos::new(1, 101)));
}

#[test]
fn picking_a_range_in_another_table_keeps_the_formula_in_its_original_cell() {
    let mut w = Window::open();
    let revenue = w.rt.state.project().tables[0].sheet.clone();
    w.rt.click("table-1-D5");
    w.keys("=SUM(");
    w.drag(w.at("table-0-B2"), w.at("table-0-B5"));
    w.keys(")\n");
    assert_eq!(w.rt.state.project().tables[1].sheet.input(D5), TOTAL);
    assert_eq!(w.rt.state.project().results.display(1, D5), "$12,000.00");
    assert_eq!(w.rt.state.project().tables[0].sheet, revenue);
}

#[test]
fn escape_preserves_the_formula_and_its_source() {
    let mut w = Window::open();
    w.rt.click("table-1-B2");
    w.keys("42\x1b");
    w.rt.click("table-0-B2");
    assert_eq!(w.rt.state.project().tables[1].sheet.input(B2), TOTAL);
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
}

#[test]
fn panning_during_a_formula_keeps_the_editor_and_reset_preserves_edits() {
    let mut w = Window::open();
    let original = w.at("table-0-B2");
    w.rt.click("table-1-D5");
    w.keys("=");
    w.drag((240.0, 520.0), (330.0, 490.0));
    w.rt.click("table-0-B2");
    w.keys("*2\n");
    assert_eq!(
        w.rt.state.project().tables[1].sheet.input(D5),
        "=Revenue::B2*2"
    );
    w.tool("reset");
    w.rt.frame(FRAME);
    assert_eq!(w.at("table-0-B2"), original);
    assert_eq!(w.rt.state.project().results.display(1, D5), "$9,600.00");
}

#[test]
fn overlapping_tables_route_clicks_to_the_front_table() {
    let mut w = Window::open();
    let from = w.at("table-0-title");
    let (x, y) = w.at("table-1-title");
    w.drag(from, (x - 220.0, y));
    w.act("bring-front");
    let overlap = w.at("table-1-B2");
    w.drag(overlap, overlap);
    w.keys("test\n");
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(3, 1)),
        "test"
    );
    assert_eq!(w.rt.state.project().tables[1].sheet.input(B2), TOTAL);
}

#[test]
fn sparkline_tracks_edits_inside_a_merged_cell_and_yields_to_formula_text() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[0];
        let across = Rect::new(B2, Pos::new(2, 1));
        t.sheet.clear(across);
        t.merge(across);
        t.heights.insert(1, 58.0);
        t.sheet.enter(B2, "=SPARK(-5,0,B3)");
        t.sheet.enter(Pos::new(1, 2), "5");
        t.sheet
            .restyle(Rect::cell(B2), |style| style.color = Some(Tint::Blue));
        p.recalculate();
    });
    w.rt.frame(1.0);
    let key = "table-0-B2-spark";
    let bounds = w.rt.presented(key).unwrap().0;
    assert!(bounds[2] > 180.0 && bounds[3] > 50.0);
    let end = |w: &mut Window| {
        let (width, height, rgba) = w.rt.capture_subtree_pixels(key).unwrap().to_rgba().unwrap();
        let mut dots = Vec::new();
        for (i, pixel) in rgba.chunks_exact(4).enumerate() {
            let x = i as u32 % width;
            if pixel[3] > 150 && pixel[2] > 150 && pixel[0] < 100 {
                assert!(x > 0 && x + 1 < width);
                if x > width * 9 / 10 {
                    dots.push((i as u32 / width) as f32 / height as f32);
                }
            }
        }
        assert!(!dots.is_empty());
        dots.iter().sum::<f32>() / dots.len() as f32
    };
    assert!(end(&mut w) < 0.3);
    w.rt.click("table-0-B3");
    w.keys("-10\n");
    w.rt.frame(1.0);
    assert!(end(&mut w) > 0.7);
    w.rt.click("table-0-B2");
    assert_eq!(w.rt.state.project().active, (0, B2));
    w.choose("show-formulas");
    assert!(w.rt.find(key).is_none());
    w.choose("show-formulas");
    w.press(Key::Enter);
    assert!(w.rt.find(key).is_none());
    assert_eq!(w.rt.state.input.text, "=SPARK(-5,0,B3)");
    w.press(Key::Escape);
    assert!(w.rt.find(key).is_some());
}

#[test]
fn inline_and_bar_editors_keep_the_same_draft() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.rt.click("table-0-B2");
    w.keys("0");
    w.rt.click("formula");
    w.keys(".50\n");
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$48000.50");
    assert_eq!(w.rt.state.project().results.display(1, B2), "$55,200.50");
}

#[test]
fn a_new_table_accepts_input_and_grows_to_fit_another_row_and_column() {
    let mut w = Window::open();
    w.rt.click("add-table");
    assert_eq!(w.rt.state.project().active, (2, Pos::new(0, 0)));
    let table = &w.rt.state.project().tables[2];
    assert_eq!(table.name, "Table1");
    assert_eq!((table.cols, table.rows), (4, 6));
    w.keys("200\n");

    let (x, y) = w.at("table-2-resize");
    w.drag(
        (x, y),
        (
            x + crate::engine::sheet::DEFAULT_COL_WIDTH,
            y + view::CELL_H,
        ),
    );
    let table = &w.rt.state.project().tables[2];
    assert_eq!((table.cols, table.rows), (5, 7));
    w.rt.click("table-2-E7");
    w.keys("=Revenue::B2+A1\n");
    assert_eq!(
        w.rt.state.project().results.display(2, Pos::new(4, 6)),
        "$5,000.00"
    );
    w.rt.click("add-table");
    assert_eq!(w.rt.state.project().tables[3].name, "Table2");
}

#[test]
fn renaming_a_table_updates_existing_references_and_new_picks() {
    let mut w = Window::open();
    w.rt.click("table-0-title");
    w.rt.click("table-0-title");
    w.keys("Net sales\n");
    assert_eq!(w.rt.state.project().tables[0].name, "Net sales");
    assert_eq!(
        w.rt.state.project().tables[1].sheet.input(B2),
        "=SUM('Net sales'::B2:B5)"
    );
    assert_eq!(w.rt.state.project().results.display(1, B2), "$12,000.00");
    w.rt.click("table-0-B2");
    w.keys("5100\n");
    assert_eq!(w.rt.state.project().results.display(1, B2), "$12,300.00");

    w.rt.click("table-1-D5");
    w.keys("=");
    w.rt.click("table-0-B2");
    w.keys("\n");
    assert_eq!(
        w.rt.state.project().tables[1].sheet.input(D5),
        "='Net sales'::B2"
    );
    assert_eq!(w.rt.state.project().results.display(1, D5), "$5,100.00");
}

#[test]
fn cancelled_and_duplicate_names_leave_references_intact() {
    let mut w = Window::open();
    w.rt.click("table-0-rename");
    w.keys("Other\x1b");
    assert_eq!(w.rt.state.project().tables[0].name, "Revenue");

    w.rt.click("table-0-rename");
    w.keys("sUMMary\n");
    assert_eq!(w.rt.state.project().tables[0].name, "Revenue");
    assert_eq!(w.rt.state.project().tables[1].sheet.input(B2), TOTAL);
    assert_eq!(w.rt.state.project().results.display(1, B2), "$12,000.00");
    w.keys("  \n");
    assert_eq!(w.rt.state.project().tables[0].name, "Revenue");
    w.keys("Sales\n");
    assert_eq!(w.rt.state.project().tables[0].name, "Sales");
}

#[test]
fn repeated_renames_update_every_table_and_keep_recalculating() {
    let mut w = Window::open();
    let a1 = Pos::new(0, 0);
    w.rt.click("add-table");
    w.keys("=Revenue::B2+Summary::B2\n");
    w.rt.click("table-0-rename");
    w.keys("Bob's sales\n");
    assert_eq!(
        w.rt.state.project().tables[2].sheet.input(a1),
        "='Bob''s sales'::B2+Summary::B2"
    );
    assert_eq!(w.rt.state.project().results.display(2, a1), "$16,800.00");
    w.rt.click("table-0-rename");
    w.keys("A1\n");
    w.rt.click("table-0-B2");
    w.keys("5300\n");
    assert_eq!(
        w.rt.state.project().tables[1].sheet.input(B2),
        "=SUM(A1::B2:B5)"
    );
    assert_eq!(
        w.rt.state.project().tables[2].sheet.input(a1),
        "=A1::B2+Summary::B2"
    );
    assert_eq!(w.rt.state.project().results.display(2, a1), "$17,800.00");
}

#[test]
fn escape_restores_the_grid_and_formulas_after_a_resize() {
    let mut w = Window::open();
    let (x, y) = w.at("table-0-resize");
    w.rt.pointer_move(x, y);
    w.rt.pointer_down(x, y);
    w.rt.frame(FRAME);
    w.rt.pointer_move(
        x + crate::engine::sheet::DEFAULT_COL_WIDTH,
        y + view::CELL_H,
    );
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().tables[0].cols, 5);
    assert_eq!(w.rt.state.project().results.display(1, B2), "$12,000.00");
    w.keys("\x1b");
    w.rt.pointer_up(
        x + crate::engine::sheet::DEFAULT_COL_WIDTH,
        y + view::CELL_H,
    );
    w.rt.frame(FRAME);
    let t = &w.rt.state.project().tables[0];
    assert_eq!((t.cols, t.rows), (4, 6));
    assert_eq!(w.rt.state.resizing, None);
    assert_eq!(w.rt.state.project().results.display(1, B2), "$12,000.00");
}

#[test]
fn shrinking_keeps_occupied_and_referenced_cells_and_clamps_selection() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.rt.click("table-2-B2");
    w.keys("$100\n");
    w.rt.click("table-1-D5");
    w.keys("=Table1::C4+Table1::B2\n");
    w.rt.click("table-2-D6");
    let shrink = |w: &mut Window| {
        let (x, y) = w.at("table-2-resize");
        w.drag((x, y), (x - 330.0, y - 170.0));
        let t = &w.rt.state.project().tables[2];
        (t.cols, t.rows)
    };
    assert_eq!(shrink(&mut w), (3, 4));
    assert_eq!(w.rt.state.project().active, (2, Pos::new(2, 3)));
    assert_eq!(w.rt.state.project().results.display(1, D5), "$100.00");
    w.rt.click("table-1-D5");
    w.rt.key(Key::Backspace.into());
    w.rt.frame(FRAME);
    assert_eq!(shrink(&mut w), (2, 2));
    assert_eq!(w.rt.state.project().tables[2].sheet.input(B2), "$100");
    w.rt.click("table-2-B2");
    w.rt.key(Key::Backspace.into());
    w.rt.frame(FRAME);
    assert_eq!(shrink(&mut w), (1, 1));
}

impl Window {
    fn menu(&mut self, key: &str, action: &str) {
        let (x, y) = self.at(key);
        self.rt.secondary_down(x, y);
        self.rt.secondary_up(x, y);
        self.rt.frame(FRAME);
        self.pick(action);
    }

    fn pick(&mut self, action: &str) {
        // The app doesn't show a menu with an empty or a repeated id at all.
        let other = || self.rt.state.menu.as_ref().map(|m| m.menu());
        let open = self.rt.popup_menu().or_else(other);
        let checked = open.map(|menu| menu.validate(&mut Default::default()));
        assert_eq!(checked, Some(Ok(())), "{action}");
        if self.rt.state.menu.is_none() {
            self.rt.resolve_popup(Some(action)).unwrap();
        } else {
            // Rune's fallback only mounts children once their parent is open.
            let popup = self.rt.state.menu.clone().unwrap();
            let mut level = popup.menu();
            let mut key = String::from("menu-sub");
            while let Some((i, child)) =
                level
                    .entries()
                    .iter()
                    .enumerate()
                    .find_map(|(i, e)| match e {
                        rune::PopupEntry::Submenu { menu, .. } if menu.find(action).is_some() => {
                            Some((i, menu))
                        }
                        _ => None,
                    })
            {
                key.push_str(&format!("-{i}"));
                self.rt.click(&key);
                self.rt.frame(FRAME);
                level = child;
            }
            self.rt.click(&format!("menu-item-{action}"));
        }
        self.rt.frame(FRAME);
    }

    fn tool(&mut self, action: &str) {
        self.rt.click(if matches!(action, "gather" | "reset") {
            "arrange"
        } else {
            "insert"
        });
        self.rt.frame(FRAME);
        self.pick(action);
    }
}

#[test]
fn window_chrome_drags_only_on_the_title_and_free_space() {
    let mut w = Window::open();
    for key in [
        "window-title",
        "window-drag",
        "bold",
        "add-table",
        "table-0-title",
    ] {
        let (x, y) = w.at(key);
        w.rt.pointer_move(x, y);
        w.rt.pointer_down(x, y);
        w.rt.pointer_move(x + 10.0, y);
        assert_eq!(
            w.rt.take_titlebar_action().is_some(),
            key.starts_with("window-"),
            "{key}"
        );
        w.rt.pointer_up(x + 10.0, y);
        w.rt.frame(FRAME);
    }
}

#[test]
fn the_canvas_name_stays_readable_beside_the_formatting_tools() {
    for width in [1000.0, 1100.0, 1207.0, 1330.0] {
        let mut rt = build().headless_runtime((width, 740.0), Env::new(false, 2.0));
        rt.frame(FRAME);
        assert!(rt.find("bold").is_some());
        let ([_, _, title, _], _) = rt.presented("window-title").unwrap();
        assert!(title > 105.0, "{title} at {width}");
    }
}

#[test]
fn row_column_and_range_selection_format_only_their_cells() {
    let mut w = Window::open();
    w.drag(w.at("table-0-col-1"), w.at("table-0-col-2"));
    assert_eq!(w.rt.state.project().range().to_string(), "B1:C6");
    w.rt.click("italic");
    w.rt.click("inspector-toggle");
    w.rt.click("fill-Purple");
    let sheet = &w.rt.state.project().tables[0].sheet;
    assert!(sheet.style(B2).italic);
    assert_eq!(sheet.style(Pos::new(2, 5)).fill, Some(Tint::Purple));
    assert_eq!(sheet.style(Pos::new(3, 5)).fill, None);

    w.rt.click("inspector-toggle");
    w.rt.frame(FRAME);
    w.drag(w.at("table-0-row-1"), w.at("table-0-row-3"));
    assert_eq!(w.rt.state.project().range().to_string(), "A2:D4");
    w.rt.click("center");
    assert_eq!(
        w.rt.state.project().tables[0].sheet.style(B2).align,
        Some(HAlign::Center)
    );
    assert_eq!(w.rt.state.project().tables[0].sheet.style(D5).align, None);

    w.drag(w.at("table-1-B2"), w.at("table-1-B3"));
    w.rt.click("format");
    w.pick("fewer-decimals");
    assert_eq!(w.rt.state.project().results.display(1, B2), "$12,000.0");
    assert_eq!(
        w.rt.state.project().results.display(1, Pos::new(1, 2)),
        "$5,200.0"
    );
    assert_eq!(w.rt.state.project().tables[1].sheet.input(B2), TOTAL);
    w.rt.click("table-0-corner");
    assert_eq!(w.rt.state.project().range().to_string(), "A1:D6");
}

#[test]
fn resized_columns_keep_selection_and_formula_picks_in_step() {
    let mut w = Window::open();
    let (x, y) = w.at("table-0-resize-col-0");
    let before = w.at("table-0-B2");
    w.drag((x, y), (x + 60.0, y));
    assert_eq!(w.at("table-0-B2").0, before.0 + 60.0);
    w.rt.click("table-1-D5");
    w.keys("=SUM(");
    w.drag(w.at("table-0-A2"), w.at("table-0-B5"));
    w.keys(")\n");
    assert_eq!(
        w.rt.state.project().tables[1].sheet.input(D5),
        "=SUM(Revenue::A2:B5)"
    );
    assert_eq!(w.rt.state.project().results.display(1, D5), "$12,000.00");
    w.rt.click("table-0-resize-col-0");
    w.rt.click("table-0-resize-col-0");
    assert!(w.at("table-0-B2").0 < before.0 + 60.0);
}

#[test]
fn grid_menu_honors_the_existing_range_and_targets_the_clicked_header() {
    let mut w = Window::open();
    w.drag(w.at("table-0-B2"), w.at("table-0-B3"));
    w.menu("table-0-B2", "copy");
    w.menu("table-1-A4", "paste");
    w.rt.frame(FRAME);
    assert_eq!(
        w.rt.state.project().results.display(1, Pos::new(0, 4)),
        "$3,200.00"
    );
    w.menu("table-1-A4", "clear-style");
    assert_eq!(
        w.rt.state.project().tables[1].sheet.style(Pos::new(0, 4)),
        Style::default()
    );
    w.menu("table-1-A4", "clear");
    assert_eq!(
        w.rt.state.project().tables[1].sheet.input(Pos::new(0, 4)),
        ""
    );
    w.menu("table-0-col-1", "col-left");
    assert_eq!(w.rt.state.project().tables[0].cols, 5);
    assert_eq!(
        w.rt.state.project().tables[1].sheet.input(B2),
        "=SUM(Revenue::C2:C5)"
    );
    w.menu("table-0-col-1", "delete-cols");
    assert_eq!(w.rt.state.project().tables[1].sheet.input(B2), TOTAL);
    w.menu("table-0-row-1", "row-above");
    assert_eq!(
        w.rt.state.project().tables[1].sheet.input(B2),
        "=SUM(Revenue::B3:B6)"
    );
    w.menu("table-0-row-1", "delete-rows");
    assert_eq!(w.rt.state.project().tables[1].sheet.input(B2), TOTAL);
    w.menu("table-0-col-1", "sort-up");
    assert_eq!(w.rt.state.project().results.display(0, B2), "$1,600.00");
    assert_eq!(w.rt.state.project().results.display(1, B2), "$12,000.00");
}

#[test]
fn quick_actions_find_a_cross_table_formula_and_add_a_linked_chart() {
    let mut w = Window::open();
    w.rt.click("table-1-D5");
    w.rt.key(Key::Command('k').into());
    w.rt.frame(FRAME);
    w.keys("find\nsum(revenue::\n");
    assert_eq!(w.rt.state.project().active, (1, B2));
    assert_eq!(w.rt.state.raw(), TOTAL);
    assert!(w.rt.find("find-count").is_some());
    w.keys("\x1b");
    w.rt.click("quick");
    w.rt.frame(FRAME);
    w.pick("quick");
    w.keys("add chart\n");
    let p = w.rt.state.project();
    assert_eq!(p.chart, Some(0));
    assert_eq!(p.charts[0].table, 1);
    assert!(w.rt.find("chart-inspector").is_some());
}

#[test]
fn find_reveals_an_offscreen_result_and_goes_on_from_another_table() {
    let mut w = Window::open();
    let p = w.rt.state.project_mut();
    p.tables[0].cols = 5;
    p.tables[0].rows = 220;
    p.tables[0].sheet.enter(Pos::new(0, 219), "Needle");
    p.recalculate();
    w.rt.frame(FRAME);
    w.rt.click("table-0-B2");
    assert!(w.rt.find("table-0-A220").is_none());
    w.rt.key(Key::Command('f').into());
    w.rt.frame(FRAME);
    w.keys("needle\n");
    assert_eq!(w.rt.state.project().active, (0, Pos::new(0, 219)));
    let (_, y) = w.at("table-0-A220");
    assert!((90.0..705.0).contains(&y));
    w.keys("\x1b");
    w.tool("reset");
    w.rt.frame(FRAME);
    w.rt.click("table-1-D5");
    w.rt.key(Key::Command('g').into());
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().active, (0, Pos::new(0, 219)));
}

#[test]
fn paste_values_freezes_a_cross_table_formula_and_keeps_the_destination_style() {
    let mut w = Window::open();
    w.menu("table-1-B2", "cut");
    w.rt.click("table-0-B2");
    w.keys("5000\n");
    w.rt.click("table-1-D5");
    w.rt.click("bold");
    let mut event = KeyEvent::from(Key::Command('v'));
    event.mods = rune::Mods {
        shift: true,
        ..rune::Mods::CMD
    };
    w.rt.key(event);
    w.rt.frame(FRAME);
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    assert_eq!(p.tables[1].sheet.input(B2), TOTAL);
    assert_eq!(p.results.display(1, B2), "$12,200.00");
    assert_eq!(p.tables[1].sheet.input(D5), "12000");
    assert!(p.tables[1].sheet.style(D5).bold);
}

#[test]
fn polish_clipboard_unrelated_edits_and_undo_keep_a_cut_ready() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-B2");
    w.shortcut('x');
    w.rt.click("table-0-C3");
    w.keys("1700\n");
    w.shortcut('z');
    w.rt.click("table-0-A5");
    w.run("row-below");
    w.shortcut('z');
    assert!(w.rt.find("table-0-copied-0-0").is_some());
    assert_eq!(w.input(0, 1, 1), "$4800");
    w.rt.click("table-1-D5");
    let before = w.input(1, 3, 4).to_owned();
    w.shortcut('v');
    assert_eq!(w.input(0, 1, 1), "");
    assert_eq!(w.input(1, 3, 4), "$4800");
    assert!(w.rt.find("table-0-copied-0-0").is_none());
    w.shortcut('z');
    assert_eq!(w.input(0, 1, 1), "$4800");
    assert_eq!(w.input(1, 3, 4), before);
    w.act("redo");
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
    drop(w);
    let w = file.open();
    assert_eq!(w.input(0, 1, 1), "");
    assert_eq!(w.input(1, 3, 4), "$4800");
}

#[test]
fn polish_clipboard_changed_sources_lose_the_outline_and_cannot_clear_cells() {
    for change in ["input", "style", "insert"] {
        let mut w = Window::open();
        w.rt.click("table-0-B2");
        w.shortcut('x');
        assert!(w.rt.find("table-0-copied-0-0").is_some());
        match change {
            "input" => w.keys("5100\n"),
            "style" => w.run("bold"),
            _ => w.run("row-above"),
        }
        assert!(w.rt.find("table-0-copied-0-0").is_none(), "{change}");
        w.shortcut('z');
        assert!(w.rt.find("table-0-copied-0-0").is_none(), "{change}");
        w.rt.click("table-1-D5");
        let before = w.input(1, 3, 4).to_owned();
        w.shortcut('v');
        assert!(
            w.rt.state
                .notice
                .unwrap()
                .starts_with("The cut cells changed")
        );
        assert_eq!(w.input(0, 1, 1), "$4800");
        assert_eq!(w.input(1, 3, 4), before);
    }
}

#[test]
fn polish_clipboard_source_identity_survives_unrelated_table_deletion_and_undo() {
    let mut w = Window::open();
    w.rt.click("table-1-A2");
    w.shortcut('x');
    w.menu("table-0-title", "delete-tables");
    assert_eq!(w.rt.state.project().tables[0].name, "Summary");
    assert!(w.rt.find("table-0-copied-0-0").is_some());
    w.shortcut('z');
    assert!(w.rt.find("table-1-copied-0-0").is_some());
    w.act("redo");
    assert!(w.rt.find("table-0-copied-0-0").is_some());
    w.rt.click("table-0-D5");
    w.shortcut('v');
    assert_eq!(w.input(0, 0, 1), "");
    assert_eq!(w.input(0, 3, 4), "Revenue");
    w.shortcut('z');
    assert_eq!(w.input(0, 0, 1), "Revenue");
}

#[test]
fn polish_clipboard_escape_keeps_focused_work_and_only_ends_the_copy() {
    for place in ["cell", "inspector", "toolbar", "find", "notice", "canvas"] {
        let mut w = Window::open();
        w.rt.set_system_screen_reader(true);
        w.rt.click("table-0-B2");
        w.shortcut(if place == "inspector" { 'c' } else { 'x' });
        match place {
            "cell" => {
                w.rt.click("table-0-C3");
                w.keys("1700");
            }
            "inspector" => {
                w.press(Key::Function(6));
                w.press(Key::Tab);
            }
            "toolbar" => w.rt.update(|_, tx| tx.focus("insert", true)),
            "find" => {
                w.shortcut('f');
                w.keys("Online");
            }
            "notice" => {
                w.run("copy-style");
                w.run("notices");
            }
            _ => w.shortcut('n'),
        }
        w.rt.frame(FRAME);
        let active = w.rt.state.project().active;
        let focused =
            w.rt.elements()
                .into_iter()
                .find(|e| e.focused)
                .and_then(|e| e.key);
        let _ = w.rt.take_announcements();
        w.press(Key::Escape);
        assert!(w.rt.state.clip.is_none(), "{place}");
        assert_eq!(w.rt.state.project().active, active, "{place}");
        let after =
            w.rt.elements()
                .into_iter()
                .find(|e| e.focused)
                .and_then(|e| e.key);
        assert_eq!(after, focused, "{place}");
        let said = w.rt.take_announcements();
        assert!(
            said.iter().any(|s| s.0
                == if place == "inspector" {
                    "Copy cancelled."
                } else {
                    "Cut cancelled."
                }),
            "{place}: {said:?}"
        );
        match place {
            "cell" => {
                assert!(w.rt.state.editing.is_some());
                assert_eq!(w.rt.state.input.text, "1700");
            }
            "find" => assert!(w.rt.state.find.visible),
            "notice" => assert!(w.rt.state.notices.panel.is_some()),
            _ => {}
        }
        assert_eq!(w.rt.state.projects[0].tables[0].sheet.input(B2), "$4800");
    }
}

#[test]
fn polish_clipboard_outline_stays_in_frozen_panes_at_half_and_double_zoom() {
    for zoom in [0.5, 2.0] {
        let mut w = Window::open();
        w.rt.update(|s, _| {
            let p = s.project_mut();
            p.tables[0].freeze_row = true;
            p.tables[0].freeze_col = true;
            p.active = (0, Pos::new(0, 0));
            p.far = Some(B2);
            p.zoom = zoom;
        });
        w.rt.frame(FRAME);
        w.shortcut('c');
        for part in ["0-0", "0-1", "1-0", "1-1"] {
            assert!(w.rt.presented(&format!("table-0-copied-{part}")).is_some());
        }
        w.press(Key::Escape);
        assert!(
            w.rt.elements()
                .iter()
                .all(|e| !e.key.as_ref().is_some_and(|k| k.contains("-copied-")))
        );
    }
}

#[test]
fn polish_clipboard_sort_and_its_history_cannot_move_same_looking_records() {
    for when in ["sort", "undo", "redo", "agent"] {
        let mut w = Window::open();
        if !matches!(when, "sort" | "agent") {
            w.menu("table-0-col-1", "sort-up");
        }
        if when == "redo" {
            w.shortcut('z');
        }
        w.rt.click("table-0-D2");
        w.shortcut('x');
        match when {
            "sort" => w.menu("table-0-col-1", "sort-up"),
            "undo" => w.shortcut('z'),
            "agent" => {
                w.agent(
                    "sort_table",
                    serde_json::json!({
                        "table": "Revenue", "by": [{"column": "B"}]
                    }),
                )
                .unwrap();
            }
            _ => w.act("redo"),
        }
        let source = [w.input(0, 3, 1).to_owned(), w.input(0, 3, 4).to_owned()];
        w.rt.click("table-1-D5");
        let target = w.input(1, 3, 4).to_owned();
        w.shortcut('v');
        assert!(
            w.rt.state
                .notice
                .is_some_and(|s| s.starts_with("The cut cells changed")),
            "{when}"
        );
        assert_eq!(
            [w.input(0, 3, 1), w.input(0, 3, 4)],
            source.each_ref().map(String::as_str)
        );
        assert_eq!(w.input(1, 3, 4), target);
    }
}

#[test]
fn polish_clipboard_selection_does_not_fill_the_outline_gaps() {
    for (key, many) in [('c', false), ('x', true)] {
        let mut w = Window::open();
        if many {
            w.drag(w.at("table-0-B2"), w.at("table-0-C3"));
        } else {
            w.rt.click("table-0-B2");
        }
        w.shortcut(key);
        let dash =
            w.rt.instances()
                .iter()
                .find(|q| q.kind() == Some(rune::render::Kind::Dashed))
                .unwrap();
        assert!(
            !w.rt.instances().iter().any(|q| {
                q.kind() == Some(rune::render::Kind::Rect)
                    && q.rect == dash.rect
                    && q.params[0] > 0.0
                    && q.border[3] > 0.0
            }),
            "A solid selection fills the clipboard outline’s gaps."
        );
    }
}

impl Window {
    fn paste_menu(&mut self, id: &str) {
        self.run(id);
        self.rt.frame(FRAME);
    }
}

#[test]
fn paste_special_transposed_uses_visible_cells_and_is_one_saved_undo_step() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].sheet.enter(Pos::new(3, 1), "11");
        p.tables[0].sheet.enter(Pos::new(3, 3), "22");
        for t in &mut p.tables {
            t.hidden_rows.insert(2);
            t.hidden_cols.insert(2);
        }
        p.tables[1].footer = true;
        p.recalculate();
    });
    w.rt.frame(FRAME);
    w.drag(w.at("table-0-B2"), w.at("table-0-D4"));
    w.shortcut('c');
    w.rt.click("table-1-B2");
    w.paste_menu("paste-transposed");
    let t = &w.rt.state.project().tables[1];
    for (at, input) in [
        (B2, "$4800"),
        (Pos::new(3, 1), "$2400"),
        (Pos::new(1, 3), "11"),
        (Pos::new(3, 3), "22"),
    ] {
        assert_eq!(t.sheet.input(at), input);
    }
    assert_eq!(t.sheet.input(Pos::new(2, 1)), "$11000");
    assert!(t.footer && t.sheet.header);
    assert!(
        w.rt.state
            .said
            .as_ref()
            .unwrap()
            .message
            .contains("4 cells")
    );
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[1].sheet.input(B2), TOTAL);
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(3, 1)),
        "11"
    );
    w.run("redo");
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(
        file.open().rt.state.project().tables[1]
            .sheet
            .input(Pos::new(3, 3)),
        "22"
    );
}

#[test]
fn paste_special_transposed_handles_quoted_tsv_and_missing_fields_from_the_keyboard() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.rt.update(|s, tx| {
        s.clip = None;
        s.project_mut().tables[2]
            .sheet
            .enter(Pos::new(1, 2), "Keep");
        tx.copy("\"A\tB\"\tC\nD");
    });
    w.rt.frame(FRAME);
    w.rt.click("table-2-A2");
    w.shortcut('k');
    w.keys("paste transposed\n");
    w.rt.frame(FRAME);
    let t = &w.rt.state.project().tables[2];
    for (at, input) in [
        (Pos::new(0, 1), "A\tB"),
        (B2, "D"),
        (Pos::new(0, 2), "C"),
        (Pos::new(1, 2), ""),
    ] {
        assert_eq!(t.sheet.input(at), input);
    }
    w.shortcut('z');
    assert_eq!(
        w.rt.state.project().tables[2].sheet.input(Pos::new(1, 2)),
        "Keep"
    );
    w.rt.update(|s, tx| {
        let p = s.project_mut();
        p.tables[2]
            .sheet
            .restyle(Rect::cell(Pos::new(0, 1)), |style| {
                style.format = Format::Percent
            });
        p.tables[2].sheet.enter(Pos::new(0, 1), "10%");
        p.active = (2, Pos::new(0, 1));
        p.far = None;
        p.recalculate();
        tx.copy("7\t0");
    });
    w.paste_menu("paste-transposed");
    assert_eq!(
        w.rt.state.project().results.value(2, Pos::new(0, 1)),
        crate::engine::Value::Num(7.0)
    );
    w.rt.update(|_, tx| tx.copy("1 3/4\t2"));
    w.paste_menu("paste-transposed");
    assert_eq!(w.rt.state.project().summary().sum, 3.75);
    assert_eq!(
        w.rt.state.project().results.display(2, Pos::new(0, 1)),
        "1 3/4"
    );
}

#[test]
fn paste_special_formats_keeps_values_formulas_notes_and_other_cells() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].sheet.restyle(Rect::cell(B2), |style| {
            style.format = Format::Percent;
            style.decimals = Some(2);
            style.bold = true;
            style.fill = Some(Tint::Teal);
        });
        p.tables[0].sheet.set_note(B2, Some("Don’t copy this."));
        p.tables[1].sheet.enter(B2, "=1+1");
        p.tables[1].sheet.set_note(B2, Some("Keep this note."));
        p.tables[1]
            .sheet
            .restyle(Rect::cell(Pos::new(2, 1)), |style| {
                style.format = Format::Text
            });
        p.tables[1].sheet.enter(Pos::new(2, 1), "00501");
        p.recalculate();
    });
    w.rt.frame(FRAME);
    w.rt.click("table-0-B2");
    w.shortcut('c');
    w.rt.click("table-1-B2");
    w.paste_menu("paste-formats");
    let p = w.rt.state.project();
    assert_eq!(p.tables[1].sheet.input(B2), "=1+1");
    assert_eq!(p.results.display(1, B2), "200.00%");
    assert_eq!(p.tables[1].sheet.note(B2), Some("Keep this note."));
    assert!(p.tables[1].sheet.style(B2).bold);
    w.shortcut('z');
    assert_eq!(
        w.rt.state.project().tables[1].sheet.style(B2).format,
        Format::Auto
    );
    w.rt.click("table-1-C2");
    w.paste_menu("paste-formats");
    assert_eq!(
        w.rt.state.project().results.value(1, Pos::new(2, 1)),
        crate::engine::Value::text("00501")
    );
    w.rt.click("add-table");
    w.rt.update(|s, _| {
        let t = &mut s.project_mut().tables[2];
        t.sheet.restyle(Rect::new(B2, Pos::new(1, 2)), |style| {
            style.format = Format::Currency
        });
    });
    w.rt.frame(FRAME);
    w.rt.click("table-2-A4");
    w.paste_menu("paste-formats");
    let t = &w.rt.state.project().tables[2];
    assert_eq!(t.sheet.input(Pos::new(0, 3)), "");
    assert_eq!(t.sheet.style(Pos::new(1, 3)).format, Format::Auto);
    w.paste_menu("paste-formats");
    assert_eq!(
        w.rt.state.said.as_ref().unwrap().message,
        "The pasted cells already match."
    );
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0]
            .sheet
            .restyle(Rect::cell(Pos::new(0, 1)), |style| {
                style.format = Format::Text
            });
        p.tables[1].sheet.enter(Pos::new(2, 1), "'00501");
        p.recalculate();
    });
    w.rt.frame(FRAME);
    w.rt.click("table-0-A2");
    w.shortcut('c');
    w.rt.click("table-1-C2");
    w.paste_menu("paste-formats");
    assert_eq!(
        w.rt.state.project().results.value(1, Pos::new(2, 1)),
        crate::engine::Value::text("00501")
    );
}

#[test]
fn paste_special_formats_copies_a_blank_template_cell() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].sheet.enter(B2, "");
        p.tables[0]
            .sheet
            .restyle(Rect::cell(B2), |style| style.format = Format::Percent);
        p.tables[1].sheet.enter(Pos::new(2, 1), "0.2");
        p.recalculate();
    });
    w.rt.frame(FRAME);
    w.rt.click("table-0-B2");
    w.shortcut('c');
    w.rt.click("table-1-C2");
    w.paste_menu("paste-formats");
    assert!(w.rt.state.notice.is_none());
    assert_eq!(
        w.rt.state.project().results.display(1, Pos::new(2, 1)),
        "20%"
    );
    assert_eq!(
        w.rt.state.project().tables[1].sheet.input(Pos::new(2, 1)),
        "0.2"
    );
}

#[test]
fn paste_special_formats_stays_inside_an_explicit_selection() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0]
            .sheet
            .restyle(Rect::new(B2, Pos::new(1, 3)), |style| {
                style.format = Format::Percent
            });
        p.recalculate();
    });
    w.rt.frame(FRAME);
    let before = w.rt.state.project().tables[1].sheet.style(Pos::new(2, 3));
    w.drag(w.at("table-0-B2"), w.at("table-0-B4"));
    w.shortcut('c');
    w.drag(w.at("table-1-C2"), w.at("table-1-C3"));
    w.paste_menu("paste-formats");
    let t = &w.rt.state.project().tables[1];
    assert_eq!(t.sheet.style(Pos::new(2, 1)).format, Format::Percent);
    assert_eq!(t.sheet.style(Pos::new(2, 2)).format, Format::Percent);
    assert_eq!(t.sheet.style(Pos::new(2, 3)), before);
    assert!(
        w.rt.state
            .said
            .as_ref()
            .unwrap()
            .message
            .contains("2 cells")
    );
}

#[test]
fn paste_special_refusals_keep_cuts_formulas_pivots_and_table_bounds() {
    let mut w = Window::open();
    w.rt.click("table-0-A2");
    w.run("text");
    w.shortcut('c');
    w.rt.click("table-1-B2");
    w.paste_menu("paste-formats");
    assert!(w.rt.state.notice.is_some());
    assert_eq!(w.rt.state.project().tables[1].sheet.input(B2), TOTAL);
    w.rt.click("table-0-B2");
    w.shortcut('x');
    w.rt.click("table-1-A4");
    w.paste_menu("paste-transposed");
    assert!(w.rt.state.notice.is_some() && w.rt.state.clip.is_some());
    w.paste_menu("paste-formats");
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
    w.rt.click("table-1-B2");
    w.shortcut('v');
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "");
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
    w.rt.click("table-0-D2");
    w.shortcut('c');
    w.rt.click("table-1-A4");
    w.paste_menu("paste-transposed");
    assert!(w.rt.state.notice.is_some());
    w.rt.update(|s, tx| {
        s.clip = None;
        let p = s.project_mut();
        p.tables[1].cols = 100;
        p.active = (1, Pos::new(99, 0));
        p.far = None;
        p.recalculate();
        tx.copy("1\n2");
    });
    w.paste_menu("paste-transposed");
    assert!(w.rt.state.notice.is_some());
    assert_eq!(
        w.rt.state.project().tables[1].sheet.input(Pos::new(99, 0)),
        ""
    );
    let mut w = Window::open();
    w.run("add-pivot");
    w.rt.update(|s, tx| s.jump_table(2, tx));
    w.rt.frame(FRAME);
    w.rt.click("table-2-A2");
    assert!(!w.rt.state.available("paste-transposed"));
    w.paste_menu("paste-transposed");
    assert!(w.rt.state.notice.is_some());
}

#[test]
fn fit_selected_columns_only_changes_the_selected_table_and_columns() {
    let mut w = Window::open();
    let other = w.rt.state.project().tables[1].sheet.clone();
    w.drag(w.at("table-0-B2"), w.at("table-0-C4"));
    w.menu("table-0-B2", "fit-columns");
    let tables = &w.rt.state.project().tables;
    assert_eq!(tables[1].sheet, other);
    let widths = tables[0].sheet.widths();
    assert_eq!(widths.keys().copied().collect::<Vec<_>>(), [1, 2]);
    assert_eq!(tables[0].sheet.input(B2), "$4800");
}

#[cfg(target_os = "macos")]
#[test]
fn mac_canvas_keeps_sheets_accessible_with_native_or_opaque_surfaces() {
    let mut w = Window::open();
    w.rt.set_system_reduced_transparency(false);
    w.rt.set_system_increased_contrast(false);
    w.rt.frame(FRAME);
    // Only the sidebar lets the desktop through. Pictures made in tests don’t show it.
    let materials: Vec<_> = w.rt.system_materials().iter().map(|m| m.material).collect();
    assert_eq!(materials, [rune::SystemMaterial::Sidebar]);
    w.rt.click("sidebar-toggle");
    w.rt.frame(1.0);
    assert!(w.rt.system_materials().is_empty());
    w.rt.click("sidebar-toggle");
    w.rt.frame(1.0);
    w.rt.set_system_reduced_transparency(true);
    w.rt.frame(FRAME);
    assert!(w.rt.system_materials().is_empty());
    w.rt.set_system_increased_contrast(true);
    w.rt.set_system_reduced_transparency(false);
    w.rt.frame(FRAME);
    assert!(w.rt.system_materials().is_empty());
    w.rt.click("google-settings");
    w.rt.frame(FRAME);
    assert!(w.rt.find("google-panel").is_some());
    assert!(w.rt.state.google.busy.is_none());
}

#[test]
fn table_styles_follow_whole_table_selection_and_the_panels_collapse_independently() {
    let mut w = Window::open();
    w.rt.click("table-0-title");
    w.rt.click("select-tables");
    w.rt.click("inspector-toggle");
    w.reveal_control("table-tint-Teal");
    w.rt.click("table-banded");
    w.rt.click("table-tint-Teal");
    assert!(
        w.rt.state
            .project()
            .tables
            .iter()
            .all(|t| t.banded && t.tint == Tint::Teal)
    );
    w.rt.click("sidebar-toggle");
    assert!(w.rt.find("new-canvas").is_none());
    assert!(w.rt.find("table-banded").is_some());
    w.rt.click("inspector-toggle");
    w.rt.click("sidebar-toggle");
    assert!(w.rt.find("table-banded").is_none());
    assert!(w.rt.find("new-canvas").is_some());
}

#[test]
fn narrow_window_keeps_the_toolbar_and_both_sidebars_usable() {
    let mut rt = build().headless_runtime((740.0, 440.0), Env::new(true, 2.0));
    rt.frame(FRAME);
    rt.click("inspector-toggle");
    rt.frame(FRAME);
    for key in [
        "new-canvas",
        "format",
        "bold",
        "add-table",
        "insert",
        "arrange",
        "quick",
        "inspector-toggle",
        "data-format",
    ] {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        assert!(
            (0.0..740.0).contains(&x) && (0.0..440.0).contains(&y),
            "{key} at {x} {y}"
        );
    }
    rt.click("sidebar-toggle");
    rt.frame(FRAME);
    assert!(rt.state.inspector && !rt.state.sidebar);
    rt.click("inspector-toggle");
    rt.frame(FRAME);
    assert!(!rt.state.inspector);
    rt.click("add-table");
    assert_eq!(rt.state.project().tables.len(), 3);
}

#[test]
fn range_totals_include_live_formulas_and_only_visible_rows() {
    let mut w = Window::open();
    w.drag(w.at("table-1-B2"), w.at("table-1-B3"));
    assert!(w.rt.find("selection-totals").is_some());
    let p = w.rt.state.project();
    let totals = p.results.summary(1, &p.tables[1], p.range());
    assert_eq!((totals.filled, totals.numbers, totals.sum), (2, 2, 17200.0));
    assert_eq!(totals.format, crate::engine::Format::Currency);
    w.rt.click("table-0-A1");
    w.rt.frame(FRAME);
    assert!(w.rt.find("selection-totals").is_none());
    let p = w.rt.state.project_mut();
    p.filter_command("filter:0:2");
    let totals = p
        .results
        .summary(0, &p.tables[0], Rect::new(B2, Pos::new(2, 4)));
    assert_eq!((totals.filled, totals.sum), (2, 4850.0));
    assert_eq!(p.results.display(1, B2), "$12,000.00");
}

#[test]
fn quick_actions_know_every_command_and_go_to_a_cell() {
    let mut w = Window::open();
    let quick = |w: &mut Window, typed: &str| {
        w.shortcut('k');
        w.keys(typed);
    };
    // Rows that a filter hides are nowhere to go to.
    w.menu("table-0-col-0", "filter:0:2");
    quick(&mut w, "Revenue::B2\n");
    assert!(w.rt.state.quick.is_some());
    w.press(Key::Escape);
    quick(&mut w, "Revenue::B2:C5\n");
    let p = w.rt.state.project();
    assert_eq!(
        (p.active, p.far),
        ((0, Pos::new(1, 2)), Some(Pos::new(2, 2)))
    );
    w.rt.click("table-0-clear-filter");
    quick(&mut w, "summary::d5\n");
    assert_eq!(w.rt.state.project().active, (1, Pos::new(3, 4)));
    quick(&mut w, "b2:c3\n");
    let p = w.rt.state.project();
    assert_eq!((p.active, p.range().to_string()), ((1, B2), "B2:C3".into()));
    // Beyond the table there is nothing to go to.
    quick(&mut w, "z900\n");
    assert_eq!(
        (w.rt.state.quick.is_some(), w.rt.state.project().active),
        (true, (1, B2))
    );
    w.press(Key::Escape);
    assert!(w.rt.state.quick.is_none());
    // What would be refused isn't offered. A row can't be sorted by itself.
    let offered = |w: &Window, id: &str| w.rt.state.actions().iter().any(|a| a.id == id);
    assert!(offered(&w, "delete-rows") && offered(&w, "sort-up"));
    w.rt.update(|s, _| s.project_mut().tables[1].rows = 8);
    quick(&mut w, "d8\n");
    assert!(!offered(&w, "sort-up"));
    w.shortcut('a');
    assert!(!offered(&w, "delete-rows") && offered(&w, "row-below"));
    quick(&mut w, "summary::b2\n");

    quick(&mut w, "size 20\n");
    assert_eq!(w.rt.state.project().tables[1].sheet.style(B2).points(), 20);
    quick(&mut w, "go revenue\n");
    assert_eq!(w.rt.state.project().active, (0, Pos::new(0, 0)));
    quick(&mut w, "chart: bar\n");
    assert_eq!(w.rt.state.project().charts[0].kind, charts::ChartKind::Bar);

    // Only what applies is offered, with its shortcut.
    quick(&mut w, "b2\n");
    let actions = w.rt.state.actions();
    let has = |id: &str| actions.iter().any(|a| a.id == id);
    assert!(has("undo") && !has("redo") && !has("distribute-vertical"));
    let find = |id: &str| actions.iter().find(|a| a.id == id).unwrap();
    assert_eq!(find("find-replace").keys, "⌥⌘F");
    assert_eq!(
        (&*find("add-chart-pie").title, find("add-chart-pie").menu),
        ("Add Chart: Pie", "Insert")
    );
}
