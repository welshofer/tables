use super::keys_tests::focused;
use super::*;
use crate::engine::sheet::DEFAULT_COL_WIDTH;
use rune::{GesturePhase, MagnifyEvent, Mods};

fn half_size() -> Window {
    let mut w = Window::open();
    w.inland();
    let (x, y) = w.at("canvas");
    w.rt.magnify_event(MagnifyEvent::new(-0.5).at(x, y));
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().zoom, 0.5);
    w
}

#[test]
fn fc5_overview_keys_belong_to_the_visible_card_not_unseen_cells() {
    let mut failed = Vec::new();
    for key in [
        Key::Backspace,
        Key::Delete,
        Key::Text("9".into()),
        Key::Enter,
    ] {
        let mut w = Window::open();
        w.rt.click("table-0-B2");
        let before = google::Snapshot::capture(w.rt.state.project());
        let (x, y) = w.at("canvas");
        w.rt.magnify_event(MagnifyEvent::new(-0.8).at(x, y));
        w.rt.frame(FRAME);
        let focused = focused(&w);
        let delete = w.item("delete").is_enabled();
        w.press(key.clone());
        let p = w.rt.state.project();
        let opens = key == Key::Enter;
        if focused.as_deref() != Some("table-0")
            || delete
            || google::Snapshot::capture(p) != before
            || w.rt.state.is_typing()
            || (opens && (p.zoom < layout::GRID_ZOOM || w.rt.find("table-0-A1").is_none()))
        {
            failed.push(format!(
                "{key:?}: {focused:?}, delete {delete}, zoom {}",
                p.zoom
            ));
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}

#[test]
fn fc5_typing_reveals_the_selected_cell_after_scrolling_away() {
    let mut failed = Vec::new();
    for zoom in [0.5, 1.0, 2.0] {
        for frozen in [false, true] {
            let mut w = Window::open();
            w.rt.click("table-0-B2");
            w.rt.update(|s, _| {
                let p = s.project_mut();
                let t = &mut p.tables[0];
                (t.cols, t.rows) = (40, 500);
                (t.freeze_col, t.freeze_row) = (frozen, frozen);
                p.recalculate();
            });
            let (x, y) = w.at("canvas");
            w.rt.magnify_event(MagnifyEvent::new(zoom - 1.0).at(x, y));
            w.rt.frame(FRAME);
            w.rt.pointer_move(x, y);
            w.rt.wheel_event(WheelEvent::new(-900.0, -800.0).precise(true).at(x, y));
            w.rt.frame(FRAME);
            let pan = w.rt.state.project().pan.get();
            w.keys("7");
            let all = w.rt.elements();
            let canvas = all
                .iter()
                .find(|e| e.key.as_deref() == Some("canvas"))
                .unwrap()
                .rect;
            let editor = all
                .iter()
                .find(|e| e.key.as_deref() == Some(Place::Cell.key()));
            let visible = editor.is_some_and(|e| {
                (0..2).all(|axis| {
                    e.rect[axis] >= canvas[axis]
                        && e.rect[axis] + e.rect[axis + 2] <= canvas[axis] + canvas[axis + 2]
                })
            });
            if !visible || pan == w.rt.state.project().pan.get() {
                failed.push((zoom, frozen));
                continue;
            }
            w.keys("8\n");
            assert_eq!(w.rt.state.project().active.0, 0);
            assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "78");
            w.shortcut('z');
            assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}

#[test]
fn fc5_returning_from_overview_gives_typing_back_to_the_cells() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    let (x, y) = w.at("canvas");
    w.rt.magnify_event(MagnifyEvent::new(-0.8).at(x, y));
    w.rt.frame(FRAME);
    w.shortcut('0');
    w.keys("7\n");
    assert_eq!(w.rt.state.project().zoom, 1.0);
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "7");
}

#[test]
fn fc5_overview_tab_visits_tables_and_charts_instead_of_the_toolbar() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.choose("add-chart");
    w.rt.frame(0.6);
    w.rt.click("table-0-B2");
    let (x, y) = w.at("canvas");
    w.rt.magnify_event(MagnifyEvent::new(-0.8).at(x, y));
    w.rt.frame(FRAME);
    assert!(w.rt.state.project().cells_selected());
    for key in ["table-1", "chart-0", "table-0"] {
        w.press(Key::Tab);
        assert_eq!(focused(&w).as_deref(), Some(key));
    }
}

#[test]
fn fc5_undo_and_redo_keep_overview_focus_with_the_restored_selection() {
    for toolbar in [false, true] {
        let mut w = Window::open();
        w.rt.click("table-0-B2");
        let (x, y) = w.at("canvas");
        w.rt.magnify_event(MagnifyEvent::new(-0.8).at(x, y));
        w.rt.frame(FRAME);
        w.press(Key::Tab);
        w.press(Key::Right);
        w.press(Key::Tab);
        if toolbar {
            let mut key = KeyEvent::from(Key::Function(5));
            key.mods.ctrl = true;
            w.rt.key(key);
            w.rt.frame(FRAME);
        }
        let expected = if toolbar {
            focused(&w)
        } else {
            Some("table-1".into())
        };
        w.shortcut('z');
        assert_eq!(w.rt.state.project().selected, [1]);
        assert_eq!(focused(&w), expected);
        w.choose("redo");
        assert_eq!(focused(&w), expected);
        if !toolbar {
            w.press(Key::Delete);
            assert_eq!(w.rt.state.project().tables.len(), 1);
            assert_eq!(w.rt.state.project().tables[0].name, "Revenue");
        }
    }
}

#[test]
fn pinch_keeps_the_cell_under_the_pointer_and_the_controls_at_full_size() {
    let mut w = Window::open();
    w.inland();
    let button = w.at("zoom-out");
    let (x, y) = w.at("table-0-B2");
    let next = w.at("table-0-C2").0;
    for (delta, zoom) in [(-0.5, 0.5), (3.0, 2.0), (9.0, MAX_ZOOM)] {
        w.rt.magnify_event(MagnifyEvent::new(delta).at(x, y));
        w.rt.frame(FRAME);
        assert_eq!(w.rt.state.project().zoom, zoom);
        assert_eq!(w.at("zoom-out"), button);
        assert_eq!(w.at("table-0-B2"), (x, y));
        assert_eq!(w.at("table-0-C2").0 - x, (next - x) * zoom);
    }
    w.rt.click("table-0-B2");
    assert_eq!(w.rt.state.project().active, (0, B2));
}

#[test]
fn scrolling_with_option_zooms_about_the_pointer_and_without_it_pans() {
    let mut w = Window::open();
    w.inland();
    let (x, y) = w.at("table-0-B2");
    let camera = |w: &Window| {
        let p = w.rt.state.project();
        (p.zoom, p.pan.get())
    };
    let scroll = |w: &mut Window, by: f32, mods: Mods| {
        w.rt.pointer_move(x, y);
        let ev = WheelEvent::new(0.0, by).precise(true).mods(mods);
        w.rt.wheel_event(ev.at(x, y));
        w.rt.frame(FRAME);
    };
    let start = camera(&w);
    for (by, zooms_in) in [(60.0, true), (-60.0, false), (-90.0, false), (80.0, true)] {
        let before = camera(&w).0;
        scroll(&mut w, by, Mods::ALT);
        assert_eq!(camera(&w).0 > before, zooms_in);
        let (a, b) = w.at("table-0-B2");
        assert!((a - x).abs() < 0.01 && (b - y).abs() < 0.01, "{a} {b}");
    }
    let back = camera(&w);
    assert_eq!(back.0, 1.0);
    assert!((0..2).all(|axis| (back.1[axis] - start.1[axis]).abs() < 0.01));
    for mods in [Mods::NONE, Mods::CMD, Mods::ALT | Mods::CMD] {
        scroll(&mut w, -10.0, mods);
    }
    let (a, b) = w.at("table-0-B2");
    assert!((a - x).abs() < 0.01 && (b - (y - 30.0)).abs() < 0.01);
    assert_eq!(camera(&w).0, 1.0);
}

#[test]
fn zooming_out_and_in_again_always_leads_back() {
    // In the corner of the canvas, at its upper edge, and in the middle of it. Sooner or later,
    // the corner holds the canvas back each time.
    let mut w = Window::open();
    for start in [[layout::EDGE; 2], [-5000.0, layout::EDGE], [-900.0, -600.0]] {
        w.rt.update(|s, _| s.project().pan_to(start));
        w.rt.frame(FRAME);
        let back = |w: &Window, how: &str| {
            let p = w.rt.state.project();
            assert_eq!(p.zoom, 1.0, "{how}");
            let [x, y] = p.pan.get();
            let off = (x - start[0]).hypot(y - start[1]);
            assert!(off < 0.01, "{how}: {start:?} became {x} {y}");
        };
        for button in ["zoom-out", "zoom-in"] {
            for _ in 0..8 {
                w.rt.click(button);
            }
        }
        back(&w, "buttons");
        // Nobody holds a mouse quite still, or presses Option in time for every stroke. It also
        // slides a little with each of them. Far out, where the way back is long, even a jolt
        // doesn't matter.
        let mut tremble = [[0.0, 0.0], [1.5, -1.0], [-1.0, 1.5]].into_iter().cycle();
        let (mut slid, mut jolt) = (0.0, 0.0);
        let mut ev = WheelEvent::new(1.0, -60.0).mods(Mods::ALT);
        for far in [0.6, 0.3, 0.2, 0.1, 0.05, 0.05, 0.05, 0.05, 0.05] {
            slid += 2.0;
            for way in [-1.0, 1.0] {
                if way > 0.0 && far < 0.5 {
                    jolt = 7.0 - jolt;
                }
                if far < 0.25 {
                    // The fingers are already on their way before Option is down.
                    use GesturePhase::{Began, Moved};
                    for phase in [Began, Moved, Moved, Moved] {
                        let ev = WheelEvent::new(-9.0, -8.0).precise(true).phase(phase);
                        w.rt.wheel_event(ev.at(600.0 + slid + jolt, 450.0));
                        w.rt.frame(FRAME);
                    }
                }
                while match w.rt.state.project().zoom {
                    zoom if way < 0.0 => zoom > far,
                    zoom => zoom < 1.0,
                } {
                    let [x, y] = tremble.next().unwrap();
                    let at = [600.0 + slid + jolt + x, 450.0 + y];
                    w.rt.wheel_event(ev.precise(true).at(at[0], at[1]));
                    w.rt.frame(FRAME);
                    ev = WheelEvent::new(1.0, 60.0 * way).mods(Mods::ALT);
                }
                ev = WheelEvent::new(2.0, -3.0 * way);
            }
            back(&w, "scrolling");
        }
        let pinch = |w: &mut Window, by: f32, x: f32| {
            w.rt.magnify_event(MagnifyEvent::new(by).at(600.0 + slid + x, 450.0));
            w.rt.frame(FRAME);
            w.rt.state.project().pan.get()
        };
        for by in [-0.5, -0.5, 1.0, 1.0, -0.75, 3.0] {
            pinch(&mut w, by, 0.0);
        }
        back(&w, "pinching");
        // Close up, nothing shakes with the pointer either.
        let close = [0.0, 3.0].map(|x| {
            pinch(&mut w, -0.5, 0.0);
            pinch(&mut w, 9.0, x)
        });
        assert_eq!(close[0], close[1]);
        w.rt.click("zoom-actual");
        back(&w, "pinching and 100%");
    }
}

#[test]
fn a_mouse_that_slides_away_doesn_t_take_the_place_along() {
    let mut w = Window::open();
    for start in [[layout::EDGE; 2], [-5000.0, -4000.0]] {
        w.rt.update(|s, _| s.project().pan_to(start));
        w.rt.frame(FRAME);
        let mut x = 600.0;
        let mut zoom = |w: &mut Window, by: f32, slide: f32| {
            for _ in 0..2 {
                x += slide * 10.0;
                let ev = WheelEvent::new(0.0, by * 10.0)
                    .precise(true)
                    .mods(Mods::ALT);
                w.rt.wheel_event(ev.at(x, 450.0));
                w.rt.frame(FRAME);
            }
            w.rt.state.project().pan.get()
        };
        // Out, and then again and again a bit in and out, without ever getting back to 100%.
        zoom(&mut w, -15.0, 0.0);
        for _ in 0..6 {
            zoom(&mut w, 5.0, 0.2);
            zoom(&mut w, -5.0, 0.2);
        }
        assert_eq!(zoom(&mut w, 15.0, 0.0), start);
        // Someone who aims while it zooms gets there.
        zoom(&mut w, -15.0, 0.0);
        zoom(&mut w, 7.5, 5.0);
        assert_ne!(zoom(&mut w, 7.5, 0.0), start);
    }
}

#[test]
fn a_stroke_that_option_joins_a_moment_late_only_zooms() {
    use GesturePhase::{Began, Moved};
    // How often it pans before that, and what else there is.
    for (pans, other, stays) in [
        (6, "", true),
        (40, "", false),
        (6, "stroke", false),
        (6, "drag", false),
    ] {
        let mut w = Window::open();
        w.inland();
        let (x, y) = w.at("table-0-B2");
        let scroll = |w: &mut Window, by: f32, mods: Mods, phase: GesturePhase| {
            let ev = WheelEvent::new(by, by).precise(true).mods(mods);
            w.rt.wheel_event(ev.phase(phase).at(x, y));
            w.rt.frame(FRAME);
        };
        if other == "drag" {
            w.rt.pointer_move(900.0, 640.0);
            w.rt.pointer_down(900.0, 640.0);
        }
        scroll(&mut w, 0.0, Mods::NONE, Began);
        for _ in 0..pans {
            scroll(&mut w, -5.0, Mods::NONE, Moved);
        }
        assert_eq!(w.at("table-0-B2").0, x - 5.0 * pans as f32);
        if other == "stroke" {
            scroll(&mut w, 0.0, Mods::ALT, Began);
        }
        for _ in 0..3 {
            scroll(&mut w, -5.0, Mods::ALT, Moved);
        }
        let (now, _) = w.at("table-0-B2");
        assert_eq!((now - x).abs() < 0.01, stays, "{pans} {other} {now}");
    }
}

#[test]
fn after_anything_else_it_zooms_in_on_what_is_under_the_pointer() {
    type Act = fn(&mut Window, &mut (f32, f32));
    // At half size and in the overview.
    let acts: [(&str, f32, Act); 9] = [
        ("pointing elsewhere", 0.5, |_, at| at.0 += 20.0),
        ("a click", 0.5, |w, _| w.rt.click("table-1-C3")),
        ("scrolling", 0.5, |w, &mut (x, y)| {
            let ev = WheelEvent::new(-20.0, -30.0).precise(true);
            w.rt.wheel_event(ev.at(x, y));
        }),
        ("dragging the canvas", 0.5, |w, _| {
            w.drag((900.0, 640.0), (870.0, 610.0));
        }),
        ("zooming another canvas", 0.5, |w, &mut (x, y)| {
            w.menu("project-0", "duplicate");
            w.rt.update(|s, _| {
                s.project_mut().zoom = 1.0;
                s.project().pan_to([-60.0, -40.0]);
            });
            w.rt.magnify_event(MagnifyEvent::new(-0.5).at(x, y));
            w.rt.click("project-0");
        }),
        // These can leave the canvas just where it is, or show another part of it.
        ("resetting the layout", 0.5, |w, &mut (x, y)| {
            w.tool("reset");
            let ev = WheelEvent::new(-1.0, -2.0).precise(true);
            w.rt.wheel_event(ev.at(x, y));
        }),
        ("fitting", 0.5, |w, _| w.rt.click("zoom-fit")),
        ("a table in the sidebar", 0.5, |w, _| {
            w.rt.click("jump-table-0");
        }),
        ("a note", 0.2, |w, _| {
            w.rt.update(|s, tx| s.act("note", tx));
            w.rt.frame(FRAME);
            w.press(Key::Escape);
        }),
    ];
    for (name, far, act) in acts {
        let mut w = Window::open();
        let zoom = |w: &mut Window, zoom: f32, (x, y): (f32, f32)| {
            let by = zoom / w.rt.state.project().zoom - 1.0;
            w.rt.magnify_event(MagnifyEvent::new(by).at(x, y));
            w.rt.frame(FRAME);
        };
        let all = w.rt.elements();
        let stage = all.iter().find(|e| e.key.as_deref() == Some("canvas"));
        let [left, top, ..] = stage.unwrap().rect;
        // Over that cell once it is zoomed out. By then the corner holds the canvas back, so it
        // came from elsewhere.
        zoom(&mut w, 0.5, (left + layout::EDGE, top + layout::EDGE));
        let mut at = w.at("table-1-C3");
        w.rt.update(|s, _| {
            let p = s.project_mut();
            p.zoom = 1.0;
            p.pan_to([-60.0, -40.0]);
            // Going to the first table then changes nothing about what is selected.
            (p.active, p.order) = ((0, Pos::new(0, 0)), vec![1, 0]);
        });
        zoom(&mut w, far, at);
        let p = w.rt.state.project();
        let held = |v: f32| (v * p.zoom - layout::EDGE).abs() < 0.01;
        assert!(p.pan.get().into_iter().all(held), "{name}");
        act(&mut w, &mut at);
        w.rt.frame(FRAME);
        let spot = |w: &Window| {
            let p = w.rt.state.project();
            let [x, y] = p.logical([at.0 - left, at.1 - top]);
            [x - p.pan.get()[0], y - p.pan.get()[1]]
        };
        let before = spot(&w);
        zoom(&mut w, 2.0, at);
        let after = spot(&w);
        let off = (after[0] - before[0]).hypot(after[1] - before[1]);
        assert!(off < 0.01, "{name}: {before:?} became {after:?}");
    }
}

#[test]
fn buttons_never_zoom_about_what_the_inspector_covers() {
    let mut w = Window::open();
    w.inland();
    if !w.rt.state.inspector {
        w.rt.click("inspector-toggle");
    }
    w.rt.click("inspector-toggle");
    w.rt.frame(FRAME);
    let [width, height] = w.rt.state.viewport;
    w.rt.update(|s, tx| s.zoom_at(1.25, [width - 5.0, height / 2.0], tx));
    w.rt.click("inspector-toggle");
    w.rt.frame(FRAME);
    let [width, height] = w.rt.state.viewport.map(|v| v / 2.0);
    let middle = |w: &Window| {
        let p = w.rt.state.project();
        let ([x, y], [px, py]) = (p.logical([width, height]), p.pan.get());
        [x - px, y - py]
    };
    let before = middle(&w);
    w.rt.click("zoom-in");
    let after = middle(&w);
    let off = (after[0] - before[0]).hypot(after[1] - before[1]);
    assert!(off < 0.01, "{before:?} {after:?}");
}

#[test]
fn it_goes_on_about_a_pointer_that_moves_on() {
    // A little before it begins, farther later on, or a little again and again.
    for (first, steps, step, most) in [
        (0.0, 1, 3.0, 0.01),
        (0.01, 1, 9.0, 0.01),
        (0.01, 20, 3.0, 13.0),
    ] {
        let mut w = Window::open();
        w.inland();
        let (mut x, y) = w.at("table-0-B2");
        let zoom = |w: &mut Window, x: f32, by: f32| {
            w.rt.magnify_event(MagnifyEvent::new(by).at(x, y));
            w.rt.frame(FRAME);
        };
        for by in [0.5, -1.0 / 3.0, first] {
            zoom(&mut w, x, by);
        }
        for _ in 0..steps {
            x += step;
            zoom(&mut w, x, 0.1 * first);
        }
        // What is under the pointer now stays there.
        let [before, zoomed] = [1.0, 2.0].map(|by| {
            zoom(&mut w, x, by - 1.0);
            let p = w.rt.state.project();
            (w.at("table-0-B2").0 - x) / p.zoom
        });
        assert!((zoomed - before).abs() < most, "{before} {zoomed}");
    }
}

#[test]
fn what_is_dragged_stays_with_the_pointer_when_someone_scrolls_with_option() {
    let mut w = Window::open();
    w.inland();
    w.tool("add-chart");
    w.rt.click("table-0-B2");
    w.rt.frame(FRAME);
    let drag = |w: &mut Window, (x, y): (f32, f32)| {
        w.rt.frame(1.0);
        w.rt.pointer_move(x, y);
        w.rt.pointer_down(x, y);
        let (x, y) = (x + 30.0, y + 40.0);
        w.rt.pointer_move(x, y);
        w.rt.frame(FRAME);
        let ev = WheelEvent::new(0.0, 60.0).precise(true).mods(Mods::ALT);
        w.rt.wheel_event(ev.at(x, y));
        w.rt.frame(FRAME);
        w.rt.pointer_up(x, y);
        w.rt.frame(FRAME);
        w.rt.state.project().zoom
    };
    for key in [
        "table-1-title",
        "chart-0-title",
        "chart-0-resize-se",
        "table-0-resize",
        "table-0-resize-col-1",
        "table-0-fill",
    ] {
        let at = w.at(key);
        assert_eq!(drag(&mut w, at), 1.0, "{key}");
        w.shortcut('z');
        w.rt.click("table-0-B2");
    }
    // The canvas itself, too. Afterwards it zooms again.
    let (x, y) = w.at("table-0-B2");
    assert_eq!(drag(&mut w, (800.0, 560.0)), 1.0);
    assert_eq!(w.at("table-0-B2"), (x + 30.0, y + 40.0));
    let ev = WheelEvent::new(0.0, 60.0).precise(true).mods(Mods::ALT);
    w.rt.wheel_event(ev.at(x, y));
    w.rt.frame(FRAME);
    assert!(w.rt.state.project().zoom > 1.0);
}

#[test]
fn buttons_and_shortcuts_zoom_about_the_center_without_rearranging() {
    let mut w = Window::open();
    w.inland();
    // Elsewhere before that, but then someone went on.
    for by in [-0.5, 1.0] {
        w.rt.magnify_event(MagnifyEvent::new(by).at(300.0, 200.0));
        w.rt.frame(FRAME);
    }
    let ev = WheelEvent::new(-40.0, 25.0).precise(true);
    w.rt.wheel_event(ev.at(300.0, 200.0));
    w.rt.frame(FRAME);
    let (cx, cy) = w.at("canvas");
    let (x, y) = w.at("table-0-B2");
    for _ in 0..3 {
        w.rt.click("zoom-out");
        w.rt.frame(FRAME);
    }
    let (a, b) = w.at("table-0-B2");
    assert!((a - (cx + x) / 2.0).abs() < 0.01);
    assert!((b - (cy + y) / 2.0).abs() < 0.01);
    w.rt.click("zoom-in");
    assert_eq!(w.rt.state.project().zoom, 0.75);
    w.rt.click("zoom-actual");
    assert_eq!(w.rt.state.project().zoom, 1.0);
    for (key, zoom) in [('-', 0.9), ('+', 1.0), ('=', 1.1), ('0', 1.0)] {
        w.rt.key(Key::Command(key).into());
        w.rt.frame(FRAME);
        assert_eq!(w.rt.state.project().zoom, zoom);
    }
    let (a, b) = w.at("table-0-B2");
    assert!((a - x).abs() < 0.01 && (b - y).abs() < 0.01);
}

#[test]
fn fit_reveals_all_22_tables_and_a_chart_then_opens_the_clicked_table() {
    let mut w = Window::open();
    let p = w.rt.state.project_mut();
    for i in 2..22 {
        p.tables
            .push(Table::new(&format!("Tab {i}"), Sheet::default()));
        p.order.push(i);
    }
    for (i, t) in p.tables.iter_mut().enumerate() {
        t.rows = 40;
        t.position.set([0.0, i as f32 * 1500.0]);
    }
    p.charts
        .push(charts::Chart::new(0, p.range(), [600.0, 1000.0]));
    p.recalculate();
    let before = google::Snapshot::capture(p);
    w.rt.click("zoom-fit");
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    assert!(p.zoom < layout::GRID_ZOOM);
    assert_eq!(google::Snapshot::capture(p), before);
    let (cx, cy) = w.at("canvas");
    let [vw, vh] = w.rt.state.viewport;
    let (x, y) = w.at("chart-0");
    assert!(x > cx - vw / 2.0 && y > cy - vh / 2.0);
    for (i, t) in p.tables.iter().enumerate() {
        assert_eq!(t.position.get(), [0.0, i as f32 * 1500.0]);
        let (x, y) = w.at(&format!("table-{i}"));
        assert!((x - cx).abs() < vw / 2.0 && (y - cy).abs() < vh / 2.0);
    }
    // Each has its name beside it, up to the chart where that is next to it.
    let all = w.rt.elements();
    let rect =
        |part: &dyn Fn(&rune::ElementInfo) -> bool| all.iter().find(|e| part(e)).unwrap().rect;
    let chart = rect(&|e| e.key.as_deref() == Some("chart-0"));
    for (i, t) in p.tables.iter().enumerate() {
        let card = format!("table-{i}");
        let table = all
            .iter()
            .position(|e| e.key.as_ref() == Some(&card))
            .unwrap();
        let name = rect(&|e| e.parent == Some(table) && e.text.as_ref() == Some(&t.name));
        assert!(name[0] >= all[table].rect[0] + all[table].rect[2] && name[2] > 40.0);
        let above = name[1] + name[3] <= chart[1] || name[1] >= chart[1] + chart[3];
        assert!(above || name[0] + name[2] <= chart[0]);
        assert!(name[0] + name[2] <= cx + vw / 2.0);
    }
    assert!(w.rt.find("table-21-A1").is_none());
    w.rt.click("table-21");
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.project().zoom, 1.0);
    assert_eq!(w.rt.state.project().active, (21, Pos::new(0, 0)));
    w.rt.click("table-21-B2");
    assert_eq!(w.rt.state.project().active, (21, B2));
}

#[test]
fn names_in_the_overview_are_whole_when_it_opens_and_while_panning() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    let name = |w: &Window| {
        let all = w.rt.elements();
        let card = all.iter().position(|e| e.key.as_deref() == Some("table-1"));
        let name = all
            .iter()
            .find(|e| e.parent == card && e.text.as_deref() == Some("Summary"));
        name.map(|e| e.rect)
    };
    let (x, y) = w.at("canvas");
    w.rt.magnify_event(MagnifyEvent::new(-0.9).at(x, y));
    w.rt.frame(FRAME);
    let whole = name(&w);
    assert_eq!(whole.unwrap()[2], 160.0);
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    assert_eq!(name(&w), whole);

    // At the right edge of the window there is less room, until it comes further in.
    w.rt.update(|s, _| _ = s.project().tables[1].position.set([10_200.0, 0.0]));
    w.rt.frame(FRAME);
    assert_ne!(name(&w).map(|rect| rect[2]), Some(160.0));
    w.rt.frame(1.0);
    w.rt.pointer_move(x, y);
    w.rt.wheel_event(WheelEvent::new(-300.0, 0.0).precise(true).at(x, y));
    w.rt.frame(FRAME);
    assert_eq!(name(&w).map(|rect| rect[2]), Some(160.0));
    assert!(w.rt.live_only_warnings().is_empty());
}

#[test]
fn a_name_goes_beside_its_table_only_where_nothing_else_is() {
    let mut w = Window::open();
    w.tool("add-chart");
    let far = [0.0, 3000.0];
    for (places, beside) in [
        ([[0.0, 0.0], [3000.0, 0.0], far], 2),
        // A copy covers most of the first one.
        ([[0.0, 0.0], [24.0, 24.0], far], 1),
        // Both end at the same place.
        ([[0.0, 0.0], [0.0, 100.0], far], 0),
        // One begins where the other ends.
        ([[0.0, 0.0], [450.0, 0.0], far], 1),
        // The chart covers the end of the first one.
        ([[0.0, 0.0], [3000.0, 0.0], [400.0, 50.0]], 1),
    ] {
        for zoom in [0.07, 0.075, 0.08, 0.089, 0.1, 0.11] {
            w.rt.update(|s, _| {
                let p = s.project_mut();
                let tables = p.tables.iter().map(|t| &t.position);
                let all = tables.chain(p.charts.iter().map(|c| &c.position));
                all.zip(places)
                    .for_each(|(position, at)| _ = position.set(at));
                p.zoom = zoom;
                p.pan_to([0.0; 2]);
            });
            w.rt.frame(FRAME);
            let all = w.rt.elements();
            let at = |key: &str| {
                all.iter()
                    .position(|e| e.key.as_deref() == Some(key))
                    .unwrap()
            };
            let cards = ["table-0", "table-1", "chart-0"].map(at);
            let mut outside: Vec<_> = cards.map(|i| all[i].rect).into();
            for e in all.iter().filter(|e| e.text.is_some()) {
                let card = e.parent.filter(|i| cards[..2].contains(i));
                if card.is_some_and(|i| e.rect[0] >= all[i].rect[0] + all[i].rect[2]) {
                    outside.push(e.rect);
                }
            }
            assert_eq!(outside.len() - 3, beside, "{places:?} at {zoom}");
            for (i, a) in outside.iter().enumerate().skip(3) {
                let clear = |b: &[f32; 4]| {
                    (0..2).any(|axis| {
                        a[axis] + a[axis + 2] <= b[axis] || b[axis] + b[axis + 2] <= a[axis]
                    })
                };
                assert!(outside[..i].iter().all(clear), "{places:?} at {zoom}");
            }
        }
    }
}

#[test]
fn zoomed_out_grid_shows_distant_cells_and_keeps_frozen_headers() {
    let mut w = half_size();
    let p = w.rt.state.project_mut();
    let t = &mut p.tables[0];
    t.rows = 500;
    t.cols = 50;
    t.freeze_row = true;
    t.freeze_col = true;
    p.recalculate();
    w.tool("reset");
    w.rt.frame(FRAME);
    let (x, y) = w.at("table-0-S30");
    assert!(w.rt.find("table-0-S60").is_none());
    let wheel = WheelEvent::new(-DEFAULT_COL_WIDTH * 5.0, -view::CELL_H * 15.0)
        .precise(true)
        .at(x, y);
    w.rt.pointer_move(x, y);
    w.rt.wheel_event(wheel);
    w.rt.frame(FRAME);
    assert_eq!(w.at("table-0-AC60"), (x, y));
    assert_eq!(w.at("table-0-A60").1, y);
    assert_eq!(w.at("table-0-AC1").0, x);
    w.rt.click("table-0-AC60");
    assert_eq!(w.rt.state.project().active, (0, Pos::new(28, 59)));
}

#[test]
fn zooming_into_overview_preserves_an_uncommitted_edit() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("12");
    let (x, y) = w.at("canvas");
    w.rt.magnify_event(MagnifyEvent::new(-0.9).at(x, y));
    w.rt.frame(FRAME);
    assert_eq!(w.rt.state.editing, Some(Place::Bar));
    w.keys("34\n");
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "1234");
}

#[test]
fn pan_and_table_drag_follow_the_pointer_at_half_size() {
    let mut w = half_size();
    let (a, b) = w.at("table-0-B2");
    let (c, d) = w.at("table-1-B2");
    w.drag((240.0, 520.0), (260.0, 552.0));
    assert_eq!(w.at("table-0-B2"), (a + 20.0, b + 32.0));

    let wheel = WheelEvent::new(-12.0, -16.0).precise(true).at(a, b);
    w.rt.pointer_move(a, b);
    w.rt.wheel_event(wheel);
    w.rt.frame(FRAME);
    assert_eq!(w.at("table-0-B2"), (a + 8.0, b + 16.0));

    let (x, y) = w.at("table-0-title");
    w.drag((x, y), (x - 24.0, y + 40.0));
    assert_eq!(w.at("table-0-B2"), (a - 16.0, b + 56.0));
    assert_eq!(w.at("table-1-B2"), (c + 8.0, d + 16.0));
    w.drag(w.at("table-0-B2"), w.at("table-0-D5"));
    assert_eq!(w.rt.state.project().range(), Rect::new(B2, D5));
    w.rt.click("table-0-B2");
    w.keys("5000\n");
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "5000");
    assert_eq!(w.rt.state.project().results.display(1, B2), "$12,200.00");
}

#[test]
fn column_and_table_resize_use_logical_dimensions_at_half_size() {
    let mut w = half_size();
    let (x, y) = w.at("table-1-resize-col-0");
    let before = w.at("table-1-B2");
    w.drag((x, y), (x + 30.0, y));
    assert_eq!(w.at("table-1-B2"), (before.0 + 30.0, before.1));
    let (x, y) = w.at("table-1-resize");
    let end = (x + DEFAULT_COL_WIDTH / 2.0, y + view::CELL_H / 2.0);
    w.drag((x, y), end);
    assert_eq!(w.at("table-1-resize"), end);
    let t = &w.rt.state.project().tables[1];
    assert_eq!(t.sheet.width(0), DEFAULT_COL_WIDTH + 60.0);
    assert_eq!((t.cols, t.rows), (5, 7));
}

#[test]
fn chart_move_and_resize_follow_the_pointer_at_half_size() {
    let mut w = half_size();
    w.tool("add-chart");
    w.rt.frame(FRAME);
    let (x, y) = w.at("chart-0-title");
    w.drag((x, y), (x - 24.0, y - 24.0));
    assert_eq!(w.at("chart-0-title"), (x - 24.0, y - 24.0));
    let nw = w.at("chart-0-resize-nw");
    let (x, y) = w.at("chart-0-resize-se");
    let end = (x + 24.0, y + 16.0);
    w.drag((x, y), end);
    assert_eq!(w.at("chart-0-resize-nw"), nw);
    assert_eq!(w.at("chart-0-resize-se"), end);
    let [width, height] = charts::SIZE;
    assert_eq!(
        w.rt.state.project().charts[0].size,
        [width + 48.0, height + 32.0]
    );
}
