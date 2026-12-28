//! The app as a person uses it: real keys and pointer events against a window with no screen.

use rune::prefs::Prefs;
use rune::{Env, GesturePhase, Key, KeyEvent, Mods, Runtime, WheelEvent};

use crate::app::App;
use crate::engine::Pos;
use crate::store::{self, Doc};

struct Window {
    rt: Runtime<App>,
}

fn pos(name: &str) -> Pos {
    let split = name.find(|c: char| c.is_ascii_digit()).unwrap();
    let col = name[..split]
        .bytes()
        .fold(0, |n, b| n * 26 + u32::from(b - b'A') + 1)
        - 1;
    Pos::new(col, name[split..].parse::<u32>().unwrap() - 1)
}

impl Window {
    fn open() -> Self {
        let app = crate::build(|| App::with(Prefs::memory()));
        let mut rt = app.headless_runtime((1180.0, 760.0), Env::new(false, 2.0));
        rt.use_clipboard(&rune::clipboard::memory());
        let mut w = Self { rt };
        w.frames(3);
        w
    }

    /// A window on a new, empty table.
    fn blank() -> Self {
        let mut w = Self::open();
        w.click("new");
        w
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn click(&mut self, key: &str) {
        self.rt.click(key);
        self.frames(2);
    }

    /// The middle of a cell in the window, whether or not it holds anything.
    fn at(&self, name: &str) -> (f32, f32) {
        let p = pos(name);
        let app = &self.rt.state;
        let [vx, vy, ..] = app.viewport;
        let [sx, sy] = app.doc().scroll.get();
        let left: f32 = (0..p.col).map(|c| app.sheet().width(c)).sum();
        let x = vx + crate::grid::GUTTER + left + app.sheet().width(p.col) / 2.0 - sx;
        (
            x,
            vy + crate::grid::HEAD_H + (p.row as f32 + 0.5) * crate::grid::ROW_H - sy,
        )
    }

    fn click_cell(&mut self, name: &str) {
        self.drag(self.at(name), self.at(name));
    }

    fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        self.rt.pointer_move(from.0, from.1);
        self.rt.pointer_down(from.0, from.1);
        self.frames(1);
        if from != to {
            for i in 1..=4 {
                let t = i as f32 / 4.0;
                self.rt
                    .pointer_move(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
                self.frames(1);
            }
        }
        self.rt.pointer_up(to.0, to.1);
        // Long enough that the next press isn't a double click.
        self.frames(40);
    }

    /// A trackpad scroll over an element: fingers land, move by each step, and lift, then the
    /// system coasts. Browsers send only the movement.
    fn trackpad(&mut self, key: &str, steps: &[(f32, f32)], phases: bool) {
        let (x, y) = self.rt.find(key).unwrap();
        self.rt.pointer_move(x, y);
        let send = |w: &mut Self, dx, dy, phase, momentum| {
            let mut ev = WheelEvent::new(dx, dy);
            ev = ev.phase(phase).momentum(momentum).precise(true);
            (ev.x, ev.y) = (x, y);
            w.rt.wheel_event(ev);
            w.frames(1);
        };
        if phases {
            send(self, 0.0, 0.0, GesturePhase::Began, false);
        }
        for (dx, dy) in steps {
            send(self, *dx, *dy, GesturePhase::Moved, false);
        }
        if phases {
            send(self, 0.0, 0.0, GesturePhase::Ended, false);
            let (dx, dy) = *steps.last().unwrap();
            send(self, 0.0, 0.0, GesturePhase::Began, true);
            send(self, dx, dy, GesturePhase::Moved, true);
            send(self, 0.0, 0.0, GesturePhase::Ended, true);
        }
        self.frames(40);
    }

    fn press(&mut self, key: Key, mods: Mods) {
        let mut event = KeyEvent::from(key);
        event.mods = mods;
        self.rt.key(event);
        self.frames(1);
    }

    fn cmd(&mut self, c: char) {
        self.press(Key::Command(c), Mods::CMD);
    }

    /// Types text a character at a time; `\n` is Return and `\t` is Tab.
    fn keys(&mut self, text: &str) {
        for c in text.chars() {
            match c {
                '\n' => self.press(Key::Enter, Mods::NONE),
                '\t' => self.press(Key::Tab, Mods::NONE),
                _ => self.press(Key::Text(c.to_string()), Mods::NONE),
            }
        }
    }

    /// A call from a local agent.
    #[cfg(unix)]
    fn agent(&mut self, tool: &str, args: serde_json::Value) -> Result<serde_json::Value, String> {
        let mut reply = Err("not run".into());
        self.rt
            .update(|app, tx| reply = crate::agent::call(app, tool, args, tx));
        self.frames(1);
        reply
    }

    fn input(&self, name: &str) -> &str {
        self.rt.state.sheet().input(pos(name))
    }

    fn clipboard(&mut self) -> String {
        let text = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
        let target = text.clone();
        self.rt.update(|_, tx| {
            tx.read_clipboard(move |_: &mut App, content, _| {
                *target.borrow_mut() = content.text().to_string();
            });
        });
        self.frames(2);
        text.take()
    }

    fn shown(&self, name: &str) -> String {
        self.rt.state.calc.display(self.rt.state.sheet(), pos(name))
    }

    fn selected(&self) -> String {
        self.rt.state.sel().rect().to_string()
    }
}

#[test]
fn quick_actions_filter_and_dispatch_without_editing_the_grid_on_a_miss() {
    let mut w = Window::blank();
    w.rt.set_viewport((720.0, 420.0), 2.0);
    w.frames(5);
    w.keys("keep this");
    w.cmd('k');
    w.keys("nothing here\n");
    assert!(w.rt.find("quick-empty").is_some());
    assert_eq!(w.input("A1"), "keep this");
    w.press(Key::Escape, Mods::NONE);
    assert!(w.rt.state.popover.is_none());
    w.cmd('k');
    w.keys("select");
    w.press(Key::Down, Mods::NONE);
    w.keys("\n");
    assert_eq!(w.selected(), "A1:Z1");
    w.cmd('k');
    w.keys("sky rows");
    w.click("quick-bands-blue");
    assert_eq!(w.rt.state.sheet().bands, Some(crate::engine::Tint::Blue));
    w.cmd('z');
    assert!(w.rt.state.sheet().bands.is_none());
    w.cmd('k');
    w.keys("go cell\nB12\n");
    assert_eq!(w.selected(), "B12");
    w.press(
        Key::Command('k'),
        Mods {
            shift: true,
            ..Mods::CMD
        },
    );
    assert!(w.rt.state.chart_open);
}

#[test]
fn templates_make_fresh_tables_without_replacing_customized_examples() {
    let mut w = Window::open();
    w.rt.set_viewport((720.0, 420.0), 2.0);
    w.frames(4);
    w.click_cell("B2");
    w.keys("42");
    w.press(
        Key::Command('n'),
        Mods {
            shift: true,
            ..Mods::CMD
        },
    );
    w.frames(10);
    for template in &crate::samples::TEMPLATES {
        let (x, y) = w.rt.find(&format!("template-{}", template.id)).unwrap();
        assert!(x < 720.0 && (52.0..420.0).contains(&y));
    }
    w.click("template-budget");
    assert_ne!(w.rt.state.doc().id, "budget");
    assert_eq!(w.shown("B2"), "$2,400.00");
    assert_eq!(w.input("D2"), "=B2-C2");
    w.click("table-budget");
    assert_eq!(w.shown("B2"), "$42.00");
    let count = w.rt.state.docs.len();
    w.rt.update(|s, tx| {
        s.command("templates", tx);
    });
    w.frames(3);
    w.press(Key::Escape, Mods::NONE);
    assert!(w.rt.state.popover.is_none());
    assert_eq!(w.rt.state.docs.len(), count);
    w.rt.update(|s, tx| {
        s.command("templates", tx);
    });
    w.frames(4);
    w.press(Key::Delete, Mods::NONE);
    assert_eq!(w.shown("B2"), "$42.00");
    w.press(Key::Right, Mods::NONE);
    w.press(Key::Enter, Mods::NONE);
    assert_eq!(w.rt.state.doc().title, "Lisbon in April");
    w.cmd('n');
    assert!(w.rt.state.sheet().cells().is_empty());
}

#[test]
fn a_table_fills_in_from_the_keyboard_alone() {
    let mut w = Window::blank();
    w.keys("Item\tCost\nTea\t$4.50\nCake\t$6\nTotal\t=sum(b2:b3\n");
    assert_eq!(w.input("B4"), "=SUM(B2:B3)");
    assert_eq!(w.shown("B4"), "$10.50");
    // Return went back to the column the row began in.
    assert_eq!(w.selected(), "A5");
}

#[test]
#[cfg(target_os = "macos")]
fn google_sheet_import_refuses_an_invalid_link_without_losing_edits() {
    let mut w = Window::blank();
    w.keys("draft");
    let id = w.rt.state.doc().id.clone();
    w.rt.update(|s, tx| {
        s.command("google", tx);
    });
    w.frames(3);
    w.click("google-url");
    w.keys("not a link\n");
    assert!(w.rt.elements().iter().any(|e| {
        e.key.as_deref() == Some("google-info")
            && e.label.as_deref().is_some_and(|l| l.contains("docs.google.com"))
    }));
    w.click("google-cancel");
    assert!(w.rt.find("google-url").is_none());
    assert_eq!(w.rt.state.doc().id, id);
    assert_eq!(w.input("A1"), "draft");
}

#[test]
fn shrinking_the_grid_keeps_a_distant_draft_on_screen() {
    let mut w = Window::blank();
    w.click_cell("H22");
    w.keys("part");
    let visible = |w: &Window| {
        let [x, y, width, height] = w.rt.state.viewport;
        let editor = w.rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("editor"))
            .unwrap()
            .rect;
        assert!(editor[0] >= x && editor[0] + editor[2] <= x + width);
        assert!(editor[1] >= y && editor[1] + editor[3] <= y + height);
        width
    };
    let initial = visible(&w);
    w.cmd('+');
    w.cmd('+');
    w.frames(10);
    let zoomed = visible(&w);
    assert!(zoomed < initial);
    w.click("chart");
    w.frames(30);
    assert!(visible(&w) < zoomed);
    w.keys(" two\n");
    assert_eq!(w.input("H22"), "part two");
    assert_eq!(w.rt.state.doc().undo.len(), 1);
}

#[test]
fn increased_contrast_strengthens_drawn_grid_rules_in_both_appearances() {
    let mut w = Window::blank();
    let sample = |w: &mut Window| {
        w.frames(20);
        let bounds = w.rt.elements().into_iter()
            .find(|e| e.key.as_deref() == Some("workspace")).unwrap().rect;
        let image = w.rt.capture_subtree_pixels("workspace").unwrap();
        let rgba = image.rgba();
        let (x, y) = w.at("D4");
        let x = ((x - bounds[0]) * 2.0) as usize;
        let y = ((y - bounds[1]) * 2.0) as usize;
        let at = |row| rgba[(row * image.size().0 as usize + x) * 4];
        let edge = y + crate::grid::ROW_H as usize;
        (edge - 3..=edge + 1).map(|r| at(y).abs_diff(at(r))).max().unwrap()
    };
    for dark in [false, true] {
        w.rt.set_system_dark(dark);
        w.rt.set_system_increased_contrast(false);
        let normal = sample(&mut w);
        let view = w.rt.state.viewport;
        w.rt.set_system_increased_contrast(true);
        let strong = sample(&mut w);
        assert!(strong > normal + 40, "{normal} vs {strong}");
        assert_eq!(w.rt.state.viewport, view);
        w.rt.set_system_increased_contrast(false);
        assert_eq!(sample(&mut w), normal);
    }
}

#[test]
#[cfg(target_os = "macos")]
fn mac_materials_follow_selection_visibility_and_transparency_preferences() {
    use rune::SystemMaterial::{Glass, Sidebar};
    let mut w = Window::open();
    let materials = |w: &Window| {
        w.rt.system_materials().iter().map(|m| m.material).collect::<Vec<_>>()
    };
    w.rt.set_system_reduced_transparency(false);
    w.rt.set_system_increased_contrast(false);
    w.frames(4);
    assert_eq!(materials(&w), [Sidebar]);
    w.drag(w.at("B2"), w.at("B5"));
    assert_eq!(materials(&w), [Sidebar, Glass]);
    let summary = w.rt.elements().into_iter().find(|e| e.key.as_deref() == Some("summary")).unwrap();
    let [_, y, _, height] = w.rt.state.viewport;
    assert!(summary.rect[1] >= y + height, "native glass must not overlap opaque cells");
    w.cmd('\\');
    w.frames(30);
    assert_eq!(materials(&w), [Glass]);
    w.rt.set_system_reduced_transparency(true);
    w.frames(4);
    assert!(materials(&w).is_empty());
    assert!(w.rt.find("summary").is_some());
    let pixels = w.rt.capture_subtree_pixels("summary").unwrap();
    let (width, height) = pixels.size();
    assert_eq!(pixels.rgba()[((height / 2 * width + 8) * 4 + 3) as usize], 255);
    w.rt.set_system_reduced_transparency(false);
    w.rt.set_system_increased_contrast(true);
    w.frames(4);
    assert!(materials(&w).is_empty());
    w.rt.set_system_increased_contrast(false);
    w.rt.set_viewport((720.0, 420.0), 2.0);
    w.frames(15);
    assert!(w.rt.find("summary").is_some());
    assert!(materials(&w).is_empty(), "compact overlay stays solid");
}

#[test]
fn workspace_zoom_scales_the_grid_without_committing_a_draft() {
    let mut w = Window::blank();
    w.keys("draft");
    w.cmd('+');
    w.frames(4);
    assert!((w.rt.zoom() - 1.1).abs() < 0.001);
    w.click("actual-size");
    w.keys("!\n");
    assert_eq!(w.input("A1"), "draft!");
    assert_eq!(w.rt.state.doc().undo.len(), 1);
    w.rt.set_viewport((720.0, 420.0), 2.0);
    for _ in 0..4 {
        w.cmd('=');
    }
    w.frames(10);
    assert!((w.rt.zoom() - 1.2).abs() < 0.001);
    assert!(w.rt.find("more").unwrap().0 < 600.0);
    w.click_cell("B2");
    assert_eq!(w.selected(), "B2");
    for _ in 0..6 {
        w.cmd('-');
    }
    w.frames(4);
    assert!((w.rt.zoom() - 0.8).abs() < 0.001);
    w.cmd('0');
    w.frames(4);
    assert_eq!(w.rt.zoom(), 1.0);
    assert_eq!(w.selected(), "B2");
}

#[test]
fn sheet_canvas_keeps_hits_aligned_at_both_window_sizes() {
    let mut w = Window::open();
    for (width, height) in [(1180.0, 760.0), (720.0, 420.0)] {
        w.rt.set_viewport((width, height), 2.0);
        w.frames(30);
        let [x, y, grid_w, grid_h] = w.rt.state.viewport;
        assert!(width - x - grid_w >= 8.0 && height - y - grid_h >= 8.0);
        w.click_cell("B3");
        assert_eq!(w.selected(), "B3");
        let (cx, cy) = w.rt.find("B3").unwrap();
        let (hit_x, hit_y) = w.at("B3");
        assert!((cx - hit_x).abs() < 1.0 && (cy - hit_y).abs() < 1.0);
    }
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn chart_export_is_complete_and_escapes_cell_text() {
    let mut w = Window::blank();
    w.rt.update(|s, tx| {
        s.command("export-chart", tx);
        assert!(s.grid_error.is_some());
        s.change(tx, |sheet| {
            sheet.enter(pos("A1"), "Cat & <tag>");
            sheet.enter(pos("B1"), "-$10");
            for row in 1..20 {
                sheet.enter(Pos::new(1, row), "$20");
            }
            sheet.enter(pos("A20"), "Last");
        });
        s.select(pos("A1"), pos("B20"));
    });
    w.frames(4);
    w.click("chart");
    w.click("chart-pin");
    w.click_cell("C2");
    let svg = w.rt.state.chart_svg().unwrap();
    assert!(svg.contains("Cat &amp; &lt;tag&gt;: -$10.00"));
    assert!(!svg.contains("<tag>"));
    assert!(svg.contains("Last: $20.00"));
    assert!(svg.contains("x=\"268.00\" y=\"14\" width=\"110.00\""));
    assert!(svg.contains("x=\"378.00\" y=\"14\" width=\"220.00\""));
    w.click("chart-line");
    let line = w.rt.state.chart_svg().unwrap();
    assert_eq!(line.matches("<circle ").count(), 20);
    assert!(line.contains("<polyline ") && line.contains("Last: $20.00"));
    assert_eq!(w.selected(), "C2");
}

#[test]
fn chart_pin_tracks_recalculation_not_the_next_selection() {
    let mut w = Window::blank();
    w.keys("5\n=A1*2\n");
    w.drag(w.at("A1"), w.at("A2"));
    w.click("chart");
    w.click("chart-pin");
    assert_eq!(w.selected(), "A1:A2");
    w.click_cell("A1");
    w.keys("8\n");
    let has = |w: &Window, label: &str| {
        w.rt.elements().iter().any(|e| e.label.as_deref() == Some(label))
    };
    assert!(has(&w, "A2: 16"));
    assert!(has(&w, "Pin Chart Range"));
    assert!(has(&w, "Bar chart of A1:A2"));
    w.cmd('z');
    assert!(has(&w, "A2: 10"));
    w.click("chart-pin");
    assert!(w.rt.find("chart-help").is_some());
    w.drag(w.at("A1"), w.at("A2"));
    w.click("chart-pin");
    w.click("close-chart");
    assert!(w.rt.state.chart_pin.is_none());
    w.click("chart");
    w.click("chart-pin");
    assert!(w.rt.state.chart_pin.is_some());
    w.click_cell("C3");
    w.click("chart-source");
    assert_eq!(w.selected(), "A1:A2");
    w.press(Key::Delete, Mods::NONE);
    assert!(w.rt.elements().iter().any(|e| {
        e.key.as_deref() == Some("chart-help")
            && e.label.as_deref().is_some_and(|s| s.contains("unpin"))
    }));
    w.click("table-budget");
    assert!(w.rt.state.chart_pin.is_none());
}

#[test]
fn chart_line_keeps_the_order_and_shape_of_the_series() {
    let mut w = Window::blank();
    w.keys("-10\t10\t0\n5\t5\t5\n");
    w.drag(w.at("A1"), w.at("C1"));
    w.click("chart");
    w.click("chart-line");
    w.frames(10);
    let [a, b, c] = [0, 1, 2].map(|i| w.rt.find(&format!("chart-dot-{i}")).unwrap());
    assert!(a.0 < b.0 && b.0 < c.0 && b.1 < c.1 && c.1 < a.1);
    assert!(w.rt.find("chart-bar-A1").is_none());
    let plot = w.rt.capture_subtree_pixels("chart-line-plot").unwrap().rgba();
    let (pixels, _) = plot.as_chunks::<4>();
    let green = pixels.iter().filter(|p| p[1] > p[0] && p[1] > p[2]);
    assert!(green.count() > 400, "the connecting stroke is visible");
    w.drag(w.at("A2"), w.at("C2"));
    let ys = [0, 1, 2].map(|i| w.rt.find(&format!("chart-dot-{i}")).unwrap().1);
    assert!(ys[0].is_finite() && ys[0] == ys[1] && ys[1] == ys[2]);
    w.click("chart-bars");
    assert!(w.rt.find("chart-bar-B2").is_some());
    assert_eq!(w.selected(), "A2:C2");
}

#[test]
fn chart_follows_the_selection_and_uses_displayed_values() {
    let mut w = Window::blank();
    w.keys("Item\tCost\nSales\t$12\nReturns\t=-B2/2\n");
    w.drag(w.at("A1"), w.at("B3"));
    let history = w.rt.state.doc().undo.len();
    w.click("chart");
    w.frames(30);
    let rect = |w: &Window, key: &str| {
        w.rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}"))
            .rect
    };
    let label = |w: &Window| {
        w.rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("chart-row-B3"))
            .and_then(|e| e.label)
            .unwrap()
    };
    assert_eq!(label(&w), "Returns: -$6.00");
    let (pos, neg) = (rect(&w, "chart-bar-B2"), rect(&w, "chart-bar-B3"));
    assert!(neg[2] > 0.0 && (pos[2] - 2.0 * neg[2]).abs() < 2.0);
    assert!((neg[0] + neg[2] - pos[0]).abs() < 1.0);
    assert!(pos[0] >= w.rt.state.viewport[0] + w.rt.state.viewport[2]);
    assert_eq!(w.rt.state.doc().undo.len(), history);

    w.click_cell("B2");
    w.keys("20\n");
    w.drag(w.at("A2"), w.at("B3"));
    assert_eq!(label(&w), "Returns: -$10.00");
    w.rt.set_viewport((720.0, 420.0), 2.0);
    w.frames(30);
    let panel = rect(&w, "chart-panel");
    let [_, y, width, height] = w.rt.state.viewport;
    assert!(width > 400.0 && height > 130.0 && y + height <= panel[1]);
    assert!(panel[1] + panel[3] <= 420.0);
    w.click("close-chart");
    assert!(w.rt.find("chart-panel").is_none());
    w.cmd('z');
    assert_eq!(w.shown("B2"), "$12.00");
}

#[test]
fn chart_preserves_the_editor_and_scrolled_grid() {
    let mut w = Window::blank();
    w.press(Key::Down, Mods::CMD);
    let cell = w.selected();
    w.keys("draft");
    w.frames(10);
    let offset = w.rt.state.doc().scroll.get();
    assert!(offset[1] > 1000.0);
    w.click("chart");
    w.frames(20);
    assert_eq!(w.rt.state.doc().scroll.get(), offset);
    w.keys(" one");
    w.click("close-chart");
    w.frames(20);
    assert_eq!(w.rt.state.doc().scroll.get(), offset);
    w.keys("!\n");
    assert_eq!(w.input(&cell), "draft one!");
    w.keys("discard");
    w.click("chart");
    w.press(Key::Escape, Mods::NONE);
    assert!(w.rt.state.editing.is_none());
    assert!(w.rt.state.chart_open);
    assert_eq!(w.input(&w.selected()), "");
}

#[test]
fn chart_handles_a_row_and_explains_unusable_selections() {
    let mut w = Window::blank();
    w.press(
        Key::Command('k'),
        Mods {
            shift: true,
            ..Mods::CMD
        },
    );
    w.frames(20);
    assert!(w.rt.find("chart-help").is_some());
    w.keys("0\t0\t=1/0\n");
    w.drag(w.at("A1"), w.at("B1"));
    assert!(w.rt.find("chart-row-A1").is_some());
    assert!(w.rt.find("chart-row-B1").is_some());
    w.drag(w.at("A1"), w.at("C1"));
    assert!(w.rt.find("chart-help").is_some());
    w.rt.update(|app, tx| {
        app.change(tx, |s| {
            for row in 0..65 {
                s.enter(Pos::new(0, row), "10");
            }
        });
        app.select(pos("A1"), pos("A65"));
    });
    w.frames(3);
    assert!(w.rt.find("chart-help").is_some());
    assert!(w.rt.find("chart-row-A1").is_none());
    w.press(Key::Escape, Mods::NONE);
    assert!(!w.rt.state.chart_open);
}

#[test]
fn return_completes_the_usual_function_first() {
    for (typed, name) in [("=su", "SUM"), ("=co", "COUNT"), ("=sub", "SUBSTITUTE")] {
        let mut w = Window::blank();
        w.keys(typed);
        w.keys("\n");
        assert_eq!(w.rt.state.input.text, format!("={name}("));
    }
}

#[test]
fn pressing_cells_while_writing_a_formula_names_them() {
    let mut w = Window::blank();
    w.keys("2\n3\n4\n=sum(");
    w.drag(w.at("A1"), w.at("A3"));
    w.keys(")*");
    w.click_cell("A2");
    // Another press replaces the reference just written.
    w.click_cell("A3");
    w.keys("\n");
    assert_eq!(
        (w.input("A4"), w.shown("A4").as_str()),
        ("=SUM(A1:A3)*A3", "36")
    );
    // With no formula waiting for a cell, a press finishes the entry and selects.
    w.keys("5");
    w.click_cell("C2");
    assert_eq!((w.input("A5"), w.selected().as_str()), ("5", "C2"));
}

#[test]
fn escape_and_undo_give_back_what_was_there() {
    let mut w = Window::blank();
    w.keys("one\n");
    w.click_cell("A1");
    w.keys("two");
    w.press(Key::Escape, Mods::NONE);
    assert!(w.rt.find("table-budget").is_some());
    assert_eq!(w.input("A1"), "one");
    w.keys("two\n");
    w.cmd('z');
    assert_eq!(w.input("A1"), "one");
    w.press(
        Key::Command('z'),
        Mods {
            shift: true,
            ..Mods::CMD
        },
    );
    assert_eq!(w.input("A1"), "two");
}

#[test]
fn a_copied_formula_follows_its_new_place_and_a_cut_one_does_not() {
    let mut w = Window::blank();
    w.keys("1\t10\t=A1+$B$1\n2\n");
    w.click_cell("C1");
    w.cmd('c');
    w.click_cell("C2");
    w.cmd('v');
    w.frames(2);
    assert_eq!((w.input("C2"), w.shown("C2").as_str()), ("=A2+$B$1", "12"));
    w.cmd('x');
    w.click_cell("E5");
    w.cmd('v');
    w.frames(2);
    assert_eq!((w.input("C2"), w.input("E5")), ("", "=A2+$B$1"));
}

#[test]
fn sparse_copy_keeps_only_occupied_cells_but_preserves_blank_fields() {
    let mut w = Window::blank();
    w.rt.update(|s, tx| {
        s.change(tx, |sheet| {
            sheet.enter(pos("C2"), "a\tb");
            sheet.enter(pos("B4"), "=2+3");
            sheet.restyle(crate::engine::Rect::cell(pos("D3")), |st| st.bold = true);
            sheet.enter(pos("Z5000"), "end");
        });
        s.select(pos("B2"), pos("Z5000"));
    });
    w.cmd('c');
    let clip = w.rt.state.clip.as_ref().unwrap();
    assert_eq!(clip.cells.len(), 4);
    assert_eq!(clip.destinations(clip.rect).count(), 4);
    assert_eq!(clip.results.len(), 1);
    assert_eq!(clip.text.lines().count(), 4999);
    assert!(clip.text.ends_with("\tend"));
    w.rt.update(|s, _| s.select(pos("B2"), pos("D5")));
    w.cmd('c');
    assert_eq!(
        w.rt.state.clip.as_ref().unwrap().text,
        "\t\"a\tb\"\t\n\t\t\n5\t\t\n\t\t"
    );
    w.click_cell("A7");
    w.cmd('v');
    w.frames(3);
    assert!(w.rt.state.sheet().style(pos("C8")).bold);
    assert_eq!(w.input("A9"), "=2+3");
}

#[test]
fn sparse_paste_replaces_gaps_across_tiles_and_preserves_value_only_styles() {
    let mut w = Window::blank();
    w.rt.update(|s, tx| {
        s.paste("5\t\n\t=A1+1", tx);
        s.change(tx, |sheet| {
            sheet.enter(pos("F4"), "old");
            sheet.restyle(crate::engine::Rect::cell(pos("F4")), |st| st.bold = true);
        });
    });
    assert_eq!(w.input("B2"), "=A1+1");
    assert_eq!(w.selected(), "A1:B2");
    w.cmd('c');
    w.drag(w.at("C4"), w.at("F7"));
    w.cmd('v');
    w.frames(3);
    assert_eq!(w.input("F4"), "");
    assert!(!w.rt.state.sheet().style(pos("F4")).bold);
    assert_eq!(w.input("F7"), "=E6+1");
    assert_eq!(w.shown("F7"), "6");
    w.cmd('z');
    assert_eq!(w.input("F4"), "old");
    w.rt.update(|s, tx| {
        s.command("paste-values", tx);
    });
    w.frames(3);
    assert_eq!(w.input("F4"), "");
    assert!(w.rt.state.sheet().style(pos("F4")).bold);
    assert_eq!(w.input("F7"), "6");
}

#[test]
fn external_paste_values_keeps_identifiers_in_text_columns() {
    let mut w = Window::blank();
    w.drag(w.at("A1"), w.at("A3"));
    w.rt.update(|s, tx| {
        s.command("text", tx);
        tx.copy("007\t007\n2026-12-23\t=1+1\n'code\t12%".to_string());
    });
    w.frames(2);
    w.click_cell("A1");
    w.rt.update(|s, tx| {
        s.command("paste-values", tx);
    });
    w.frames(3);
    assert_eq!(w.shown("A1"), "007");
    assert_eq!(w.shown("A2"), "2026-12-23");
    assert_eq!(w.shown("A3"), "'code");
    assert_eq!(w.shown("B1"), "7");
    assert_eq!(w.shown("B2"), "=1+1");
    assert_eq!(w.shown("B3"), "0.12");
    w.cmd('z');
    assert_eq!((w.input("A1"), w.input("B3")), ("", ""));
}

#[test]
fn paste_values_freezes_formula_results_and_keeps_destination_style() {
    let mut w = Window::blank();
    w.keys("3\t=1/A1\t=\"=A1\"\n");
    w.drag(w.at("B1"), w.at("C1"));
    w.cmd('c');
    w.click_cell("A1");
    w.keys("4\n");
    w.click_cell("B3");
    w.cmd('b');
    w.press(
        Key::Command('v'),
        Mods {
            shift: true,
            ..Mods::CMD
        },
    );
    w.frames(3);
    assert_eq!(
        w.rt.state.calc.value(pos("B3")),
        crate::engine::Value::Num(1.0 / 3.0)
    );
    assert!(w.rt.state.sheet().style(pos("B3")).bold);
    assert_eq!(w.shown("C3"), "=A1");
    w.cmd('z');
    assert_eq!(w.input("B3"), "");
    w.click_cell("B4");
    w.cmd('v');
    w.frames(3);
    assert_eq!(w.input("B4"), "=1/A4");
    w.click_cell("B1");
    w.cmd('x');
    w.click_cell("B5");
    w.rt.update(|s, tx| {
        s.command("paste-values", tx);
    });
    w.frames(3);
    assert_eq!(w.input("B5"), "0.25");
    assert_eq!(w.input("B1"), "=1/A1");
}

#[test]
fn stale_cut_cannot_clear_newer_inputs() {
    let mut w = Window::blank();
    w.keys("tea\tcoffee\tmilk\n");
    w.drag(w.at("A1"), w.at("B1"));
    w.cmd('x');
    w.rt.update(|s, tx| s.change(tx, |sheet| sheet.enter(pos("B1"), "water")));
    let history = w.rt.state.doc().undo.len();
    w.click_cell("B1");
    w.cmd('v');
    w.frames(3);
    assert_eq!((w.input("A1"), w.input("B1"), w.input("C1")), ("tea", "water", "milk"));
    assert_eq!(w.rt.state.doc().undo.len(), history);
    assert!(w.rt.find("error").is_some());
    w.drag(w.at("A1"), w.at("B1"));
    w.cmd('x');
    w.click_cell("B1");
    w.cmd('v');
    w.frames(3);
    assert_eq!((w.input("A1"), w.input("B1"), w.input("C1")), ("", "tea", "water"));
}

#[test]
fn oversized_paste_is_atomic_and_preserves_a_cut_for_retry() {
    let mut w = Window::blank();
    w.keys("one\ttwo\n");
    w.rt.update(|s, tx| {
        s.change(tx, |sheet| sheet.enter(pos("ZZ100000"), "edge"));
        s.select(pos("A1"), pos("B1"));
    });
    w.cmd('x');
    let history = w.rt.state.doc().undo.len();
    w.rt.update(|s, tx| {
        s.select(pos("ZZ100000"), pos("ZZ100000"));
        s.paste("one\ttwo", tx);
    });
    w.frames(2);
    assert!(w.rt.find("error").is_some());
    assert_eq!(w.input("A1"), "one");
    assert_eq!(w.input("ZZ100000"), "edge");
    assert_eq!(w.rt.state.doc().undo.len(), history);
    w.rt.update(|s, tx| {
        s.select(pos("A3"), pos("A3"));
        s.paste("one\ttwo", tx);
    });
    assert_eq!((w.input("A1"), w.input("B3")), ("", "two"));
    w.rt.update(|s, tx| {
        s.select(pos("ZZ100000"), pos("ZZ100000"));
        s.paste("part\nlost", tx);
    });
    assert_eq!(w.input("ZZ100000"), "edge");
    assert_eq!(w.rt.state.doc().undo.len(), history + 1);
}

#[test]
fn csv_selection_excludes_other_cells_and_keeps_quoted_display_values() {
    let mut w = Window::blank();
    w.rt.update(|s, tx| {
        s.paste("outside\t\"a,b\"\t=2+3\nhidden\t\t4", tx);
        s.select(pos("B1"), pos("C2"));
        s.command("copy-selection-csv", tx);
    });
    w.frames(2);
    assert_eq!(w.clipboard(), "\"a,b\",5\n,4");
    assert_eq!(w.selected(), "B1:C2");
    w.rt.update(|s, tx| {
        s.command("copy-csv", tx);
    });
    w.frames(2);
    assert_eq!(w.clipboard(), "outside,\"a,b\",5\nhidden,,4");
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn csv_import_refuses_partial_tables_and_keeps_quoted_fields() {
    let mut w = Window::blank();
    w.keys("original\n");
    let count = w.rt.state.docs.len();
    let path = std::path::Path::new("Trip.CSV");
    for bytes in [b"\xff".as_slice(), b"header\n\"incomplete", &vec![b','; 702]] {
        w.rt.update(|s, tx| s.import_bytes(path, bytes, tx));
        w.frames(2);
        assert!(w.rt.find("error").is_some());
        assert_eq!(w.rt.state.docs.len(), count);
        assert_eq!(w.input("A1"), "original");
    }
    w.rt.update(|s, tx| s.import_bytes(path, b"Place,Cost\r\n\"Portland, OR\",15", tx));
    w.frames(2);
    assert_eq!(w.rt.state.doc().title, "Trip");
    assert!(w.rt.state.sheet().header);
    assert_eq!((w.input("A2"), w.input("B2")), ("Portland, OR", "15"));
    assert!(w.rt.find("error").is_none());
}

#[test]
fn rows_from_another_app_paste_as_cells() {
    let mut w = Window::blank();
    w.click_cell("B2");
    w.rt.paste("Name\tPaid\r\nSam\t$12\r\n");
    w.frames(2);
    assert_eq!(
        (
            w.input("B2"),
            w.input("C2"),
            w.input("B3"),
            w.shown("C3").as_str()
        ),
        ("Name", "Paid", "Sam", "$12.00")
    );
    assert_eq!(w.selected(), "B2:C3");
}

#[test]
fn dragging_the_fill_handle_continues_a_series() {
    let mut w = Window::blank();
    w.keys("10\n20\n");
    w.drag(w.at("A1"), w.at("A2"));
    let handle = w.rt.find("fill-handle").unwrap();
    w.drag(handle, w.at("A5"));
    assert_eq!(
        (w.shown("A3"), w.shown("A5"), w.shown("A6")),
        ("30".into(), "50".into(), String::new())
    );
    assert_eq!(w.selected(), "A1:A5");
    w.cmd('z');
    assert_eq!((w.input("A2"), w.input("A3")), ("20", ""));
}

#[test]
fn the_fill_handle_on_a_kept_header_row_drags_from_below_the_header() {
    let mut w = Window::blank();
    w.keys("Monday\n");
    w.rt.update(|app, tx| {
        app.command("header", tx);
    });
    w.frames(2);
    w.click_cell("A1");
    // The lower part of the dot, which hangs below the header over row 2.
    let (x, y) = w.rt.find("fill-handle").unwrap();
    w.drag((x, y + 4.0), w.at("A3"));
    assert_eq!(
        (w.shown("A2"), w.shown("A3")),
        ("Tuesday".into(), "Wednesday".into())
    );
}

#[test]
fn selection_footer_stays_level_and_copies_the_visible_total() {
    let mut w = Window::open();
    let viewport = w.rt.state.viewport;
    assert!(w.rt.find("dimensions").is_some());
    w.drag(w.at("B2"), w.at("B3"));
    assert_eq!(w.rt.state.viewport, viewport);
    w.click("copy-stat-sum");
    assert_eq!(w.clipboard(), "$3,050.00");
    assert_eq!(w.selected(), "B2:B3");
    w.click_cell("A1");
    w.frames(10);
    assert_eq!(w.rt.state.viewport, viewport);
    w.rt.set_viewport((720.0, 420.0), 2.0);
    w.frames(10);
    assert!(w.rt.find("dimensions").is_none());
}

#[test]
fn copy_calculation_formats_extremes_without_adding_formulas() {
    let mut w = Window::blank();
    w.keys("-$4\t-$8\n2026-01-02\t2026-01-03\n");
    let before = w.rt.state.doc().undo.len();
    w.drag(w.at("A1"), w.at("B1"));
    for (command, expected) in [
        ("copy-stat-max", "-$4.00"),
        ("copy-stat-min", "-$8.00"),
        ("copy-stat-average", "-$6.00"),
        ("copy-stat-sum", "-$12.00"),
    ] {
        w.rt.update(|s, tx| assert!(s.command(command, tx)));
        w.frames(2);
        assert_eq!(w.clipboard(), expected);
        assert_eq!(w.selected(), "A1:B1");
    }
    w.drag(w.at("A2"), w.at("B2"));
    w.rt.update(|s, tx| {
        assert!(!s.command("copy-stat-sum", tx));
        assert!(s.command("copy-stat-min", tx));
    });
    w.frames(2);
    assert_eq!(w.clipboard(), "Jan 2, 2026");
    assert_eq!(w.rt.state.doc().undo.len(), before);
}

#[test]
fn insert_total_checks_every_target_before_writing() {
    let mut w = Window::blank();
    w.rt.update(|s, tx| {
        s.paste("1\t2\n3\t4\n\tnote", tx);
        s.select(pos("A1"), pos("B2"));
        let history = s.doc().undo.len();
        s.command("sum", tx);
        assert_eq!(s.doc().undo.len(), history);
        assert!(s.grid_error.is_some());
    });
    assert_eq!((w.input("A3"), w.input("B3")), ("", "note"));
    w.rt.update(|s, tx| {
        s.change(tx, |sheet| sheet.enter(pos("B3"), ""));
        s.command("sum", tx);
    });
    assert_eq!((w.shown("A3"), w.shown("B3")), ("4".into(), "6".into()));
    w.cmd('z');
    assert_eq!((w.input("A3"), w.input("B3")), ("", ""));
    w.rt.update(|s, tx| {
        s.select(pos("B3"), pos("B3"));
        s.command("text", tx);
        s.select(pos("A1"), pos("B2"));
        s.command("average", tx);
        assert!(s.grid_error.is_some());
        assert_eq!(s.sheet().input(pos("A3")), "");
        s.change(tx, |sheet| sheet.enter(pos("A100000"), "9"));
        s.select(pos("A99999"), pos("A100000"));
        s.command("sum", tx);
        assert!(s.grid_error.is_some());
        assert_eq!(s.sel().active, pos("A99999"));
    });
}

#[test]
fn fit_columns_uses_displayed_values_in_one_undo_step() {
    let mut w = Window::blank();
    w.keys("1\t=REPT(\"W\",24)\tleave me\n");
    w.drag(w.at("A1"), w.at("B1"));
    let before = w.rt.state.sheet().clone();
    w.rt.update(|s, tx| {
        assert!(s.command("fit-columns", tx));
    });
    w.frames(2);
    let sheet = w.rt.state.sheet();
    assert!(sheet.width(0) < before.width(0));
    assert!(sheet.width(1) > 240.0);
    assert_eq!(sheet.width(2), before.width(2));
    assert_eq!(w.selected(), "A1:B1");
    w.cmd('z');
    assert_eq!(w.rt.state.sheet(), &before);
}

#[test]
fn a_column_drags_wider_and_undoes_in_one_step() {
    let mut w = Window::blank();
    let before = w.rt.state.sheet().width(0);
    let (x, y) = w.rt.find("resize-0").unwrap();
    w.drag((x, y), (x + 60.0, y));
    assert_eq!(w.rt.state.sheet().width(0), before + 60.0);
    w.cmd('z');
    assert_eq!(w.rt.state.sheet().width(0), before);
}

#[test]
fn alternating_rows_follow_data_and_leave_individual_cells_alone() {
    let mut w = Window::blank();
    let plain = store::Saved::of(w.rt.state.doc()).json();
    assert!(store::Saved::parse(&plain).unwrap().sheet().bands.is_none());
    w.keys("Name\tCost\nTea\t1\nCake\t2\n");
    w.rt.update(|s, tx| {
        s.command("header", tx);
        s.command("bands-blue", tx);
    });
    w.frames(4);
    assert!(w.rt.find("band-0").is_some());
    assert!(w.rt.find("band-1").is_none());
    assert!(w.rt.find("band-3").is_none());
    let band = w.rt.capture_subtree_pixels("band-2").unwrap();
    let width = w.rt.state.sheet().width(0) + w.rt.state.sheet().width(1);
    assert_eq!(band.size().0, (2.0 * width) as u32);
    let rgba = band.rgba();
    let (pixels, _) = rgba.as_chunks::<4>();
    assert!(pixels.iter().any(|p| p[2] > p[0] && p[3] > 0));
    let saved = store::Saved::of(w.rt.state.doc()).json();
    let before = w.rt.state.sheet().clone();
    assert_eq!(store::Saved::parse(&saved).unwrap().sheet(), before);
    w.cmd('z');
    assert!(w.rt.find("band-2").is_none());
    assert_eq!(before.cells(), w.rt.state.sheet().cells());
}

#[test]
fn a_menu_command_and_a_colour_apply_to_the_whole_selection() {
    let mut w = Window::blank();
    w.keys("0.5\n0.25\n");
    w.drag(w.at("A1"), w.at("A2"));
    w.click("format");
    if rune::popup_menu_supported() {
        w.rt.resolve_popup(Some("percent")).unwrap();
    } else {
        w.click("menu-item-percent");
    }
    w.frames(2);
    assert_eq!((w.shown("A1"), w.shown("A2")), ("50%".into(), "25%".into()));
    w.click("fill-color");
    w.click("tint-Green");
    let fill = |n| w.rt.state.sheet().style(pos(n)).fill;
    assert_eq!(
        (fill("A1"), fill("A2"), fill("A3")),
        (
            Some(crate::engine::Tint::Green),
            Some(crate::engine::Tint::Green),
            None
        )
    );
}

#[test]
fn hovering_more_offers_tailwind_colours_that_save_by_name() {
    let mut w = Window::blank();
    w.keys("Sky\n");
    w.click_cell("A1");
    w.click("fill-color");
    assert!(w.rt.find("tint-Sky 400").is_none());
    let (x, y) = w.rt.find("more-colors").unwrap();
    w.rt.pointer_move(x, y);
    w.frames(2);
    w.click("tint-Sky 400");
    assert_eq!(w.rt.state.popover, None);
    let fill = w.rt.state.sheet().style(pos("A1")).fill.unwrap();
    assert_eq!(fill.fixed(), Some(0x00BCFF));

    let saved = store::Saved::of(w.rt.state.doc()).json();
    assert!(saved.contains(r#""fill":"Sky 400""#), "{saved}");
    let back = store::Saved::parse(&saved).unwrap().sheet();
    assert_eq!(back.style(pos("A1")).fill, Some(fill));
}

#[test]
fn selected_columns_sort_by_any_one_of_them() {
    let mut w = Window::blank();
    let rows = "Item\tCost\tTwice\tNote\n\
                Tent\t45\t=B2*2\tn1\n\
                Stove\t300\t=B3*2\tn2\n\
                Lamp\t120\t=B4*2\tn3\n\
                Total\t=SUM(B2:B4)\t\t";
    w.rt.update(|app, tx| {
        app.paste(rows, tx);
        app.command("header", tx);
    });
    let column = |w: &Window, c: &str| {
        (1..=5)
            .map(|r| w.shown(&format!("{c}{r}")))
            .collect::<Vec<_>>()
    };
    let sort = |w: &mut Window, id: &str| {
        w.click("more");
        w.rt.resolve_popup(Some(id)).unwrap();
        w.frames(2);
    };
    // Whole columns, starting the drag in A.
    let (a, c) = (w.rt.find("col-0").unwrap(), w.rt.find("col-2").unwrap());
    w.drag(a, c);
    sort(&mut w, "sort-down:1");
    assert_eq!(column(&w, "A"), ["Item", "Stove", "Lamp", "Tent", "Total"]);
    assert_eq!(column(&w, "B"), ["Cost", "300", "120", "45", "465"]);
    assert_eq!(column(&w, "C")[1..4], ["600", "240", "90"]);
    // What isn't selected stays.
    assert_eq!(column(&w, "D")[1..4], ["n1", "n2", "n3"]);

    w.drag(w.at("A2"), w.at("C4"));
    sort(&mut w, "sort-up:1");
    assert_eq!(column(&w, "A")[1..4], ["Tent", "Lamp", "Stove"]);
    w.cmd('z');
    assert_eq!(column(&w, "A")[1..4], ["Stove", "Lamp", "Tent"]);
}

#[test]
fn find_in_table_wraps_and_matches_formula_inputs_and_results() {
    let mut w = Window::blank();
    w.keys("Tea\tgreen TEA\ntea\t=2*3\n");
    w.cmd('f');
    w.keys("tea\n");
    assert_eq!(w.selected(), "A1");
    w.keys("\n");
    assert_eq!(w.selected(), "B1");
    w.click("find-next");
    assert_eq!(w.selected(), "A2");
    w.keys("\n");
    assert_eq!(w.selected(), "A1");
    w.click("find-prev");
    assert_eq!(w.selected(), "A2");
    w.press(Key::Escape, Mods::NONE);
    w.cmd('g');
    assert_eq!(w.selected(), "A1");
    assert!(w.rt.find("find-bar").is_none());
    w.keys("Tea time");
    assert!(w.rt.state.editing.is_some());
    w.cmd('g');
    assert_eq!(w.input("A1"), "Tea time");
    assert_eq!(w.selected(), "B1");
    w.press(
        Key::Command('g'),
        Mods {
            shift: true,
            ..Mods::CMD
        },
    );
    assert_eq!(w.selected(), "A1");
    for query in ["6", "2*3", "absent"] {
        w.press(Key::Escape, Mods::NONE);
        assert!(w.rt.find("find-bar").is_none());
        if query != "absent" {
            w.click_cell("A1");
        }
        w.cmd('f');
        w.keys(&format!("{query}\n"));
        assert_eq!(w.selected(), "B2");
    }
    assert!(w.rt.elements().iter().any(|e| e.label.as_deref() == Some("No matches")));
    w.press(Key::Escape, Mods::NONE);
    w.keys("9\n");
    assert_eq!(w.input("B2"), "9");
}

#[test]
fn go_to_cell_reveals_a_range_and_rejects_partial_addresses() {
    let mut w = Window::blank();
    w.keys("keep");
    w.cmd('l');
    w.keys("t150:V153\n");
    assert_eq!(w.input("A1"), "keep");
    assert_eq!(w.selected(), "T150:V153");
    let (x, y) = w.at("T150");
    let [left, top, width, height] = w.rt.state.viewport;
    assert!(x > left && x < left + width && y > top && y < top + height);
    w.click("cell-name");
    w.keys("A1+1\n");
    assert_eq!(w.selected(), "T150:V153");
    w.press(Key::Escape, Mods::NONE);
    w.cmd('l');
    w.keys("A500\n");
    assert_eq!(w.selected(), "T150:V153");
    w.press(Key::Escape, Mods::NONE);
    w.click("cell-name");
    w.keys("B:C\n");
    assert_eq!(w.selected(), "B1:C200");
    assert_eq!(w.rt.state.sheet().cells().len(), 1);
}

#[test]
fn select_data_and_expand_ranges_without_selecting_extra_blanks() {
    let mut w = Window::blank();
    w.rt.update(|s, tx| {
        s.command("select-data", tx);
        assert!(s.sel().rect().is_single());
        s.change(tx, |sheet| sheet.enter(pos("G77"), "end"));
        s.select(pos("D5"), pos("B3"));
        s.command("select-rows", tx);
    });
    assert_eq!(w.selected(), "A3:Z5");
    w.rt.update(|s, tx| {
        s.select(pos("D5"), pos("B3"));
        s.command("select-cols", tx);
    });
    assert_eq!(w.selected(), "B1:D200");
    w.press(Key::Command('a'), Mods { shift: true, ..Mods::CMD });
    assert_eq!(w.selected(), "A1:G77");
    w.cmd('a');
    assert_eq!(w.selected(), "A1:Z200");
    assert_eq!(w.rt.state.doc().undo.len(), 1);
}

#[test]
fn command_arrow_skips_empty_styled_rows_and_ends_a_tab_run() {
    let mut w = Window::blank();
    w.rt.update(|s, tx| {
        s.change(tx, |sheet| {
            sheet.enter(pos("B1"), "top");
            sheet.restyle(crate::engine::Rect::cell(pos("B50000")), |st| st.bold = true);
            sheet.enter(pos("B99998"), "first");
            sheet.enter(pos("B99999"), "=1+1");
            sheet.enter(pos("B100000"), "last");
        });
    });
    w.keys("\t");
    w.press(Key::Down, Mods::CMD);
    assert_eq!(w.selected(), "B99998");
    w.keys("edited\n");
    assert_eq!(w.selected(), "B99999");
    w.press(Key::Down, Mods::CMD);
    assert_eq!(w.selected(), "B100000");
    let extend = Mods { shift: true, ..Mods::CMD };
    w.press(Key::Up, extend);
    assert_eq!(w.selected(), "B99998:B100000");
    w.press(Key::Up, extend);
    assert_eq!(w.selected(), "B1:B100000");
}

#[test]
fn a_far_cell_is_scrolled_to_and_drawn() {
    let mut w = Window::blank();
    for _ in 0..3 {
        w.press(Key::Down, Mods::CMD);
    }
    w.keys("end");
    w.press(Key::Tab, Mods::NONE);
    w.frames(3);
    let name = Pos::new(0, w.rt.state.sel().active.row).to_string();
    assert_eq!(w.input(&name), "end");
    let (_, y) = w.rt.find(&name).expect("the cell is on screen");
    assert!((100.0..760.0).contains(&y), "drawn at {y}");
    // The wheel brings the top back.
    let (x, y) = (700.0, 400.0);
    w.rt.pointer_move(x, y);
    for _ in 0..40 {
        w.rt.wheel(x, y, 2000.0);
        w.frames(1);
    }
    w.frames(60);
    w.click_cell("B2");
    assert_eq!(w.selected(), "B2");
}

#[test]
#[cfg(target_os = "macos")]
fn close_and_quit_defer_when_a_draft_cannot_reach_disk() {
    let dir = std::env::temp_dir().join(format!("tables-close-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let blocked = dir.join("not-a-folder");
    std::fs::write(&blocked, "blocked").unwrap();
    let path = blocked.join("prefs.json");
    let mut w = Window::blank();
    w.rt.state.prefs = Prefs::at(&path);
    w.keys("stay open");
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Defer);
    w.frames(2);
    assert_eq!(w.input("A1"), "stay open");
    assert!(w.rt.find("save-warning").is_some());
    assert_eq!(w.rt.request_quit(rune::QuitReason::User), rune::QuitResponse::Defer);
    let id = w.rt.state.doc().id.clone();
    assert!(w.rt.state.is_unsaved(&id));
    std::fs::remove_file(&blocked).unwrap();
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
    let docs = store::load(&Prefs::at(path)).unwrap();
    assert_eq!(docs.iter().find(|d| d.id == id).unwrap().sheet.input(pos("A1")), "stay open");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn failed_autosave_keeps_edits_pending_until_a_real_disk_retry() {
    let dir = std::env::temp_dir().join(format!("tables-retry-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let blocked = dir.join("blocked");
    std::fs::write(&blocked, "not a directory").unwrap();
    let path = blocked.join("prefs.json");
    let mut w = Window::blank();
    w.rt.state.prefs = Prefs::at(&path);
    let id = w.rt.state.doc().id.clone();
    w.keys("draft\n");
    w.frames(60);
    assert!(w.rt.state.is_unsaved(&id));
    assert!(w.rt.find("save-warning").is_some());
    w.rt.update(|s, tx| s.delete_doc(&id, tx));
    assert_eq!(w.rt.state.doc().id, id);
    w.keys("latest\n");
    std::fs::remove_file(&blocked).unwrap();
    w.click("retry-save");
    assert!(w.rt.find("save-warning").is_none());
    assert!(!w.rt.state.is_unsaved(&id));
    let saved = store::load(&Prefs::at(&path)).unwrap();
    let doc = saved.iter().find(|d| d.id == id).unwrap();
    assert_eq!(doc.sheet.input(pos("A1")), "draft");
    assert_eq!(doc.sheet.input(pos("A2")), "latest");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reopening_remembers_the_last_table_and_window_preferences() {
    let mut w = Window::open();
    w.click("table-trip");
    w.cmd('\\');
    w.cmd('+');
    w.rt.update(crate::leave);
    let prefs = std::mem::replace(&mut w.rt.state.prefs, Prefs::memory());
    let mut app = App::with(prefs);
    assert_eq!(app.doc().id, "trip");
    assert!(!app.sidebar);
    assert_eq!(app.zoom, 110);
    store::Workspace { table: "gone".into(), sidebar: false, zoom: 90 }.save(&mut app.prefs);
    let mut app = App::with(app.prefs);
    assert_eq!(app.doc().id, "budget");
    assert_eq!(app.zoom, 90);
    store::Workspace { table: "trip".into(), sidebar: true, zoom: 0 }.save(&mut app.prefs);
    assert_eq!(App::with(app.prefs).zoom, 100);
}

#[test]
fn switching_tables_restores_both_scroll_axes() {
    let mut w = Window::blank();
    let id = w.rt.state.doc().id.clone();
    w.cmd('l');
    w.keys("U170\nback here\n");
    w.frames(5);
    let offset = w.rt.state.doc().scroll.get();
    assert!(offset[0] > 0.0 && offset[1] > 0.0);
    let point = w.rt.find("U170").unwrap();
    for other in ["table-budget", "new"] {
        w.click(other);
        w.frames(5);
        assert_eq!(w.rt.state.doc().scroll.get(), [0.0, 0.0]);
        w.click(&format!("table-{id}"));
        w.frames(5);
        assert_eq!(w.rt.state.doc().scroll.get(), offset);
        assert_eq!(w.rt.find("U170"), Some(point));
        assert_eq!(w.selected(), "U171");
    }
}

#[test]
fn switching_tables_keeps_an_unfinished_entry_and_its_undo() {
    let mut w = Window::blank();
    w.keys("draft");
    w.click("table-budget");
    assert_eq!(w.rt.state.doc().title, "Monthly Budget");
    let id = w.rt.state.docs[0].id.clone();
    w.click(&format!("table-{id}"));
    assert_eq!(w.input("A1"), "draft");
    w.cmd('z');
    assert_eq!(w.input("A1"), "");
}

#[test]
fn renaming_updates_the_list_and_search_finds_it_by_its_cells() {
    let mut w = Window::blank();
    w.keys("quokka\n");
    w.click("title");
    w.keys("Zoo\n");
    assert_eq!(w.rt.state.docs[0].title, "Zoo");
    w.click("search");
    w.keys("quok");
    let found: Vec<&str> = w.rt.state.listed().map(|d| d.title.as_str()).collect();
    assert_eq!(found, ["Zoo"]);
}

#[test]
fn clicking_the_name_selects_it_and_a_second_click_places_the_caret() {
    let mut w = Window::open();
    assert_eq!(w.rt.state.doc().title, "Monthly Budget");
    w.click("title");
    w.keys("Trip");
    assert_eq!(w.rt.state.title.text, "Trip");
    // Inside the name already being edited, a click puts the caret among its letters.
    w.click("title");
    w.keys("s\n");
    let title = &w.rt.state.doc().title;
    assert_eq!((title.len(), title.replacen('s', "", 1).as_str()), (5, "Trip"));
}

#[test]
fn a_long_name_gives_way_to_the_tools_in_the_narrowest_window() {
    let mut w = Window::open();
    w.click("find");
    assert!(w.rt.find("find-query").is_some());
    w.press(Key::Escape, Mods::NONE);
    w.click("title");
    w.keys("Kryptea Program and the Twelve Week Strength Plan\n");
    w.rt.set_viewport((720.0, 760.0), 2.0);
    w.frames(3);
    let rect = |key: &str| {
        let els = w.rt.elements();
        els.into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap().rect
    };
    let (name, format) = (rect("title"), rect("format"));
    assert!(name[0] + name[2] < format[0], "{name:?} runs under {format:?}");
    assert!(name[2] >= 80.0);
    assert!(w.rt.find("center").is_none());
    assert!(w.rt.find("more").unwrap().0 < 710.0);
    if rune::popup_menu_supported() {
        w.click("more");
        w.rt.resolve_popup(Some("center")).unwrap();
        w.frames(2);
        assert_eq!(w.rt.state.style().align, Some(crate::engine::HAlign::Center));
    }
    w.cmd('\\');
    w.frames(30);
    assert!(w.rt.find("center").is_some());
    w.click_cell("B2");
    assert_eq!(w.rt.state.shown_alignment(), Some(crate::engine::HAlign::Right));
    w.click("left");
    w.cmd('\\');
    w.frames(30);
    assert!(w.rt.find("left").is_none());
    assert_eq!(w.rt.state.shown_alignment(), Some(crate::engine::HAlign::Left));
}

#[test]
fn the_list_previews_what_formulas_in_the_first_column_show() {
    let mut w = Window::blank();
    w.keys("=C1\t\tBench press\n");
    let id = w.rt.state.docs[0].id.clone();
    let label = |w: &Window| {
        w.rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(&format!("table-{id}")))
            .and_then(|e| e.label)
            .unwrap()
    };
    assert_eq!(label(&w), "Untitled, Bench press");
    // Off screen, the table has no results of its own until it's opened.
    w.click("table-budget");
    assert_eq!(label(&w), "Untitled, Bench press");
    let change = |w: &mut Window, name: &str, input: &str| {
        w.rt.update(|s, tx| {
            let i = s.docs.iter().position(|d| d.id == id).unwrap();
            s.change_at(i, tx, |sheet| sheet.enter(pos(name), input));
        });
        w.frames(3);
    };
    change(&mut w, "C1", "Deadlift");
    assert_eq!(label(&w), "Untitled, Deadlift");
    change(&mut w, "A1", "=RAND()");
    let sampled = label(&w);
    assert!(sampled.strip_prefix("Untitled, ").unwrap().parse::<f64>().is_ok());
    w.click_cell("D3");
    assert_eq!(label(&w), sampled, "an unrelated selection resampled RAND");
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut doc = Doc::new(id.clone(), "Trip".into(), 123, Default::default());
        doc.sheet.enter(pos("A1"), "Porto");
        w.rt.update(|s, _| s.take(&id, store::Saved::of(&doc)));
        w.frames(3);
        assert_eq!(label(&w), "Trip, Porto");
    }
}

#[test]
fn a_saved_table_opens_as_it_was() {
    let mut prefs = Prefs::memory();
    let mut w = Window::open();
    w.click_cell("C3");
    w.keys("$500\n");
    let doc = w.rt.state.doc();
    store::save(&mut prefs, doc);
    store::save_ids(&mut prefs, std::slice::from_ref(doc));
    let back: Vec<Doc> = store::load(&prefs).unwrap();
    assert_eq!((back.len(), back[0].title.as_str()), (1, "Monthly Budget"));
    assert!(back[0].sheet == doc.sheet);
}

#[test]
fn a_long_swipe_deletes_and_undo_puts_the_table_back() {
    for phases in [true, false] {
        let mut w = Window::open();
        let ids =
            |w: &Window| -> Vec<String> { w.rt.state.docs.iter().map(|d| d.id.clone()).collect() };
        let before = ids(&w);
        // Past the buttons, but not far enough to delete, which Notes takes about 3/4 of the row.
        w.trackpad("row-of-trip", &[(-40.0, 2.0); 4], phases);
        assert!(w.rt.state.swipe.is_open("trip") && ids(&w) == before);
        assert!(w.rt.take_haptics().is_empty());
        // Further, and the open table goes, with the next one opening in its place. A trackpad
        // taps once as the swipe gets far enough.
        w.trackpad("row-of-budget", &[(-60.0, 0.0); 4], phases);
        assert_eq!(w.rt.take_haptics().len(), 1);
        assert_eq!(ids(&w), ["trip", "mortgage", "books"]);
        assert_eq!(w.rt.state.doc().id, "trip");
        assert!(!w.rt.state.swipe.is_open("trip"));
        w.cmd('z');
        assert_eq!(ids(&w), before);
        assert_eq!(w.rt.state.doc().title, "Monthly Budget");
        // A press on an uncovered Delete still deletes too.
        w.trackpad("row-of-books", &[(-30.0, 0.0); 4], phases);
        w.click("Delete-books");
        assert_eq!(ids(&w), ["budget", "trip", "mortgage"]);
    }
}

#[test]
fn recently_deleted_keeps_tables_to_recover_or_delete_for_good() {
    let mut w = Window::open();
    for id in ["trip", "books"] {
        w.trackpad(&format!("row-of-{id}"), &[(-30.0, 0.0); 4], true);
        w.click(&format!("Delete-{id}"));
    }
    // An edit after deleting is what Undo takes back first.
    w.click_cell("A1");
    w.keys("x\n");
    w.cmd('z');
    assert!(w.rt.state.docs.iter().all(|d| d.id != "trip"));

    w.click("recently-deleted");
    let listed =
        |w: &Window| -> Vec<String> { w.rt.state.listed().map(|d| d.id.clone()).collect() };
    assert_eq!(listed(&w), ["books", "trip"]);
    assert!(w.rt.find("table-budget").is_none());
    // Here a long swipe only uncovers, since deleting is for good.
    w.trackpad("row-of-trip", &[(-60.0, 0.0); 4], true);
    assert!(w.rt.state.swipe.is_open("trip") && listed(&w).len() == 2);
    w.click("Recover-trip");
    assert_eq!(listed(&w), ["books"]);
    w.press(Key::Escape, Mods::NONE);
    assert!(w.rt.find("table-budget").is_some());
    let ids: Vec<&str> = w.rt.state.docs.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(ids, ["budget", "trip", "mortgage"]);

    w.click("recently-deleted");
    w.trackpad("row-of-books", &[(-30.0, 0.0); 4], true);
    w.click("Delete-books");
    assert!(w.rt.state.deleted.is_empty() && !w.rt.state.showing_deleted);
    assert!(w.rt.find("recently-deleted").is_none());
    assert!(w.rt.state.prefs.get::<String>("table.books").is_none());
}

#[test]
fn a_deleted_table_is_kept_for_thirty_days() {
    let mut prefs = Prefs::memory();
    let now = 100 * store::KEEP_MS;
    let day = 86_400_000;
    let mut deleted = Vec::new();
    for (id, days) in [("old", 30), ("recent", 29)] {
        let doc = Doc::new(id.into(), id.into(), 0, Default::default());
        store::save(&mut prefs, &doc);
        deleted.push(store::Deleted {
            doc,
            at: now - days * day,
        });
    }
    store::save_deleted(&mut prefs, &deleted);
    let kept = store::load_deleted(&mut prefs, now);
    let kept: Vec<&str> = kept.iter().map(|d| d.doc.id.as_str()).collect();
    assert_eq!(kept, ["recent"]);
    assert!(prefs.get::<String>("table.old").is_none());
    assert_eq!(store::load_deleted(&mut prefs, now).len(), 1);
}

#[test]
fn a_small_swipe_a_scroll_or_a_press_leaves_the_list_closed() {
    let mut w = Window::open();
    w.trackpad("row-of-trip", &[(-3.0, 0.0); 5], true);
    assert!(!w.rt.state.swipe.is_open("trip"));
    w.trackpad("row-of-trip", &[(-20.0, -40.0); 5], true);
    assert!(!w.rt.state.swipe.is_open("trip"));
    w.trackpad("row-of-trip", &[(-30.0, 0.0); 4], true);
    // Pressing the uncovered row covers it again without opening the table.
    w.click("table-trip");
    assert!(!w.rt.state.swipe.is_open("trip"));
    assert_eq!(w.rt.state.doc().title, "Monthly Budget");
    // Swiping back closes it too.
    w.trackpad("row-of-trip", &[(-30.0, 0.0); 4], true);
    w.trackpad("row-of-trip", &[(30.0, 0.0); 4], true);
    assert!(!w.rt.state.swipe.is_open("trip"));
}

#[cfg(unix)]
mod agent {
    use serde_json::json;

    use super::*;

    #[test]
    fn durations_classic_agent_reads_background_bonds_as_unsupported() {
        let mut w = Window::blank();
        let active = w.rt.state.doc().id.clone();
        let made = w
            .agent(
                "create_table",
                json!({
                    "title": "Bonds", "header": false, "rows": [
                        ["=DURATION(B2,C2,5%,5%,1)"],
                        [null, "1/5/2026", "1/5/2027"],
                        ["=IFERROR(DURATION(B2,C2,5%,5%,1),0)"]
                    ]
                }),
            )
            .unwrap();
        let id = made["id"].clone();
        assert_eq!(w.rt.state.doc().id, active);
        let read = w
            .agent("read_table", json!({"table": id, "range": "A1:A3"}))
            .unwrap();
        assert_eq!(read["rows"][0][0], "#NAME?");
        assert_eq!(read["rows"][2][0], "0");
        assert_eq!(read["inputs"]["A1"], "=DURATION(B2,C2,5%,5%,1)");
        assert_eq!(w.rt.state.doc().id, active);
    }

    #[test]
    fn a_table_it_makes_waits_in_the_list_until_opened() {
        let mut w = Window::blank();
        w.keys("mine");
        let made = w
            .agent(
                "create_table",
                json!({"title": "Trip", "header": true, "rows": [
                    ["Item", "Each", "Count", "Total"],
                    ["Hotel", "$120", 3, "=b2*c2"],
                    ["Food", "$45.50", 4, "=b3*c3"],
                    ["Sum", null, null, "=sum(d2:d3"],
                ]}),
            )
            .unwrap();
        assert_eq!(made["results"]["D4"], "$542.00");
        // The person's half-typed cell is as they left it.
        assert_eq!(w.rt.state.input.text, "mine");
        assert_eq!(w.rt.state.docs[0].title, "Trip");
        assert_eq!(w.input("D4"), "");
        let id = &made["id"];
        assert!(w.agent("open_table", json!({"table": id})).is_err());

        w.press(Key::Enter, Mods::default());
        w.agent("open_table", json!({"table": id})).unwrap();
        assert_eq!(w.input("D4"), "=SUM(D2:D3)");
        let read = w
            .agent("read_table", json!({"table": id, "range": "B2:D2"}))
            .unwrap();
        assert_eq!(read["rows"], json!([["$120.00", "3", "$360.00"]]));
        assert_eq!(read["inputs"], json!({"B2": "$120", "D2": "=B2*C2"}));
    }

    #[test]
    fn its_edits_show_at_once_and_undo_one_call_at_a_time() {
        let mut w = Window::blank();
        let id = w.rt.state.doc().id.clone();
        w.agent("update_table", json!({"table": id, "title": "Live"}))
            .unwrap();
        w.agent(
            "write_cells",
            json!({"table": id, "start": "B2", "rows": [[1, true], [null, "=B2/0"]]}),
        )
        .unwrap();
        assert_eq!((w.shown("B2"), w.shown("C2")), ("1".into(), "TRUE".into()));
        assert_eq!(w.shown("C3"), "#DIV/0!");
        w.agent(
            "format_cells",
            json!({"table": id, "range": "B2:C2, D4", "fill": "Green", "bold": true}),
        )
        .unwrap();
        w.agent(
            "format_cells",
            json!({"table": id, "range": "B2", "fill": null}),
        )
        .unwrap();
        let style = |w: &Window, name| w.rt.state.sheet().style(pos(name));
        assert_eq!((style(&w, "B2").fill, style(&w, "B2").bold), (None, true));
        assert!(style(&w, "C2").fill.is_some());
        assert!(style(&w, "D4").bold && !style(&w, "C3").bold);

        w.cmd('z');
        w.cmd('z');
        assert!(!style(&w, "B2").bold && !style(&w, "D4").bold);
        w.cmd('z');
        assert_eq!(w.input("B2"), "");
        // A later save keeps the new name, which the title field must not put back.
        w.click("new");
        assert_eq!(w.rt.state.docs[1].title, "Live");
    }

    #[test]
    fn it_cannot_move_rows_under_a_cell_being_typed() {
        let mut w = Window::blank();
        let id = w.rt.state.doc().id.clone();
        w.agent(
            "update_table",
            json!({"table": id, "title": "Busy", "widths": {"B": 200}}),
        )
        .unwrap();
        assert_eq!(w.rt.state.sheet().width(1), 200.0);
        w.agent(
            "write_cells",
            json!({"table": id, "start": "A1", "rows": [[3], [1], [2], ["=SUM(A1:A3)"]]}),
        )
        .unwrap();
        w.click_cell("C1");
        w.keys("x");
        let insert = json!({"table": id, "at": "1", "count": 2});
        assert!(
            w.agent("insert_rows_or_columns", insert.clone())
                .unwrap_err()
                .contains("typing")
        );
        w.press(Key::Enter, Mods::default());
        assert_eq!(w.input("C1"), "x");

        w.agent("sort_rows", json!({"table": id, "column": "A"}))
            .unwrap();
        assert_eq!((w.input("A1"), w.input("A3")), ("1", "3"));
        assert_eq!(w.input("C3"), "x");
        w.agent("insert_rows_or_columns", insert).unwrap();
        assert_eq!(w.input("A6"), "=SUM(A3:A5)");
        w.agent("delete_rows_or_columns", json!({"table": id, "at": "B"}))
            .unwrap();
        assert_eq!(w.input("B5"), "x");
    }

    #[test]
    fn a_bad_call_says_what_is_wrong_and_changes_nothing() {
        let mut w = Window::blank();
        let id = w.rt.state.doc().id.clone();
        let before = w.rt.state.docs.len();
        for (tool, args, says) in [
            ("read_table", json!({"table": "Nope"}), "list_tables"),
            ("read_table", json!({"table": id, "range": "A1:"}), "range"),
            (
                "write_cells",
                json!({"table": id, "start": "ZZ99999", "rows": [["a"], ["b"], ["c"]]}),
                "past the last cell",
            ),
            (
                "format_cells",
                json!({"table": id, "range": "A2:ZZ100000", "bold": true}),
                "too many",
            ),
            (
                "format_cells",
                json!({"table": id, "range": "A1:J1000, A2001:J3000, A4001:J5000", "bold": true}),
                "too many",
            ),
            (
                "format_cells",
                json!({"table": id, "range": "A1, A3:", "bold": true}),
                "\"A3:\" isn’t a range",
            ),
            (
                "format_cells",
                json!({"table": id, "range": "A1", "colour": "Red"}),
                "colour",
            ),
            (
                "delete_rows_or_columns",
                json!({"table": id, "at": "0"}),
                "no row 0",
            ),
        ] {
            let error = w.agent(tool, args).unwrap_err();
            assert!(error.contains(says), "{tool}: {error}");
        }
        assert_eq!(w.rt.state.docs.len(), before);
        assert!(w.rt.state.sheet().cells().is_empty());
        assert!(w.rt.state.doc().undo.is_empty());
    }

    #[test]
    fn edits_to_a_table_off_screen_are_saved() {
        let dir = std::env::temp_dir().join(format!("tables-agent-{}", std::process::id()));
        let path = dir.join("prefs.json");
        let mut app = App::with(Prefs::at(&path));
        let (open, other) = (app.docs[0].id.clone(), app.docs[2].id.clone());
        let mut tx = rune::Tx::default();
        for (table, text) in [(&other, "theirs"), (&open, "ours")] {
            let args = json!({"table": table, "start": "H90", "rows": [[text]]});
            crate::agent::call(&mut app, "write_cells", args, &mut tx).unwrap();
        }
        assert_eq!(app.doc().id, open);
        app.save();
        let docs = store::load(&Prefs::at(&path)).unwrap();
        let input = |id: &str| {
            let doc = docs.iter().find(|d| d.id == id).unwrap();
            doc.sheet.input(pos("H90")).to_string()
        };
        assert_eq!(
            (input(&other), input(&open)),
            ("theirs".into(), "ours".into())
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[cfg(unix)]
#[test]
fn a_press_connects_an_installed_app_and_another_disconnects_it() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let home = std::env::temp_dir().join(format!("tables-connect-{}", std::process::id()));
    std::fs::remove_dir_all(&home).ok();
    let plist = |app: &str, id: &str| {
        let dir = home.join("Applications").join(app).join("Contents");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Info.plist"), format!("<string>{id}</string>")).unwrap();
    };
    plist("Claude.app", "com.anthropic.claudefordesktop");
    plist("ChatGPT.app", "com.openai.chat");

    // A linked settings file that only its owner can read.
    let (settings, kept) = (
        home.join("Library/Application Support/Claude/claude_desktop_config.json"),
        home.join("dotfiles.json"),
    );
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    std::fs::write(&kept, "{}").unwrap();
    std::fs::set_permissions(&kept, PermissionsExt::from_mode(0o600)).unwrap();
    symlink(&kept, &settings).unwrap();

    let mut w = Window::open();
    let apps = vec![home.join("Applications")];
    let connect = crate::connect::Connect::new(home.clone(), apps, "/Apps/Tables".into());
    w.rt.update(|app, _| app.connect = connect);
    w.rt.update(|app, tx| {
        app.command("agents", tx);
    });
    w.frames(3);
    assert!(
        w.rt.find("connect-ChatGPT").is_none(),
        "the older app has no servers"
    );

    w.click("connect-Claude");
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&kept).unwrap()).unwrap();
    assert_eq!(
        saved["mcpServers"][crate::connect::NAME],
        serde_json::json!({"command": "/Apps/Tables", "args": ["mcp"]})
    );
    assert!(settings.is_symlink());
    let mode = std::fs::metadata(&kept).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);

    w.frames(40);
    w.click("connect-Claude");
    assert!(!std::fs::read_to_string(&kept).unwrap().contains("Tables"));
    std::fs::remove_dir_all(&home).ok();
}
