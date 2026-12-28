//! The corner where a canvas begins, a quarter of an inch before the first table.

use super::*;

#[test]
fn polish_numbers_wide_cells_show_all_digits_and_narrow_cells_do_not_cut_them() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.run("auto");
    w.rt.update(|s, _| s.project_mut().tables[0].sheet.set_width(1, 220.0));
    w.keys("9007199254740991\n");
    let check = |w: &Window| {
        let p = w.rt.state.project();
        let shown = p.results.display(0, B2);
        let value = p.results.value(0, B2);
        let style = p.tables[0].sheet.style(B2);
        (
            shown.clone(),
            overflow::fit(p, (0, B2), (&value, &shown), &style, &(0..4), None),
        )
    };
    assert_eq!(check(&w), ("9007199254740991".into(), overflow::Fit::Whole));
    w.rt.update(|s, _| s.project_mut().tables[0].sheet.set_width(1, 50.0));
    w.rt.frame(FRAME);
    let (shown, fit) = check(&w);
    assert_eq!(shown, "9007199254740991");
    assert!(matches!(fit, overflow::Fit::Short(_)));
}
use rune::MagnifyEvent;

const CORNER: [f32; 2] = [layout::EDGE; 2];

impl Window {
    /// How far the first and the topmost object are from the edges of the view, on screen.
    fn first(&self) -> [f32; 2] {
        let p = self.rt.state.project();
        let ([left, top, ..], [x, y]) = (p.bounds(), p.pan.get());
        [(left + x) * p.zoom, (top + y) * p.zoom]
    }

    fn wheel(&mut self, dx: f32, dy: f32) {
        let (x, y) = self.at("canvas");
        self.rt.pointer_move(x, y);
        let wheel = WheelEvent::new(dx, dy).precise(true).at(x, y);
        self.rt.wheel_event(wheel);
        self.rt.frame(FRAME);
    }

    fn place(&self, i: usize) -> [f32; 2] {
        self.rt.state.project().tables[i].position.get()
    }
}

fn near(a: [f32; 2], b: [f32; 2]) -> bool {
    (0..2).all(|axis| (a[axis] - b[axis]).abs() < 0.01)
}

#[test]
fn a_canvas_begins_a_quarter_inch_before_its_first_table_and_never_ends() {
    let mut w = Window::open();
    let all = w.rt.elements();
    let rect = |key: &str| {
        all.iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap()
            .rect
    };
    let (stage, title) = (rect("canvas"), rect("table-0-title"));
    assert_eq!([title[0] - stage[0], title[1] - stage[1]], [18.0, 18.0]);
    // Neither the wheel nor a drag goes further up or left.
    w.wheel(400.0, 300.0);
    assert_eq!(w.first(), CORNER);
    w.drag((700.0, 560.0), (900.0, 640.0));
    assert_eq!(w.first(), CORNER);
    // To the right and down there is no end, and the way back leads to the corner.
    w.wheel(-90_000.0, -70_000.0);
    assert_eq!(w.first(), [18.0 - 90_000.0, 18.0 - 70_000.0]);
    w.wheel(90_100.0, 100.0);
    assert!(near(w.first(), [18.0, 118.0 - 70_000.0]));
    w.wheel(100.0, 90_000.0);
    assert_eq!(w.first(), CORNER);
    // It looks the same at any zoom, however someone gets there.
    let (x, y) = w.at("canvas");
    for key in ["zoom-out", "zoom-out", "zoom-out", "zoom-in", "zoom-actual"] {
        w.rt.click(key);
        w.rt.frame(FRAME);
        assert!(near(w.first(), CORNER), "{key} {:?}", w.first());
    }
    for (delta, zoom) in [(-0.6, 0.4), (-0.9, 0.04)] {
        w.rt.magnify_event(MagnifyEvent::new(delta).at(x, y));
        w.rt.frame(FRAME);
        assert!((w.rt.state.project().zoom - zoom).abs() < 0.001);
        assert!(near(w.first(), CORNER));
    }
    w.rt.click("zoom-fit");
    w.rt.frame(FRAME);
    assert!(near(w.first(), CORNER));
    // A new canvas begins there as well.
    w.rt.click("new-canvas");
    w.keys("Second\n");
    assert_eq!(w.first(), CORNER);
}

#[test]
fn fit_and_gather_show_everything_from_the_corner() {
    let mut w = Window::open();
    let set = |w: &mut Window, places: [[f32; 2]; 2]| {
        w.rt.update(|s, _| {
            for (t, at) in s.project().tables.iter().zip(places) {
                t.position.set(at);
            }
        });
        w.rt.click("zoom-fit");
        w.rt.frame(FRAME);
        w.rt.state.project().zoom
    };
    // Space that someone left in the corner stays in view as long as all fits.
    assert_eq!(set(&mut w, [[100.0, 90.0], [582.0, 90.0]]), 1.0);
    assert_eq!(w.first(), [118.0, 108.0]);
    // When it would make everything smaller, it is what goes out of view.
    assert_eq!(set(&mut w, [[3000.0, 100.0], [3482.0, 100.0]]), 1.0);
    assert_eq!(w.first(), [18.0, 118.0]);
    w.tool("gather");
    w.rt.frame(FRAME);
    assert_eq!((w.first(), w.place(0)), (CORNER, [0.0; 2]));
}

#[test]
fn tables_and_charts_stop_at_the_edges_of_the_canvas() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].position.set([30.0, 50.0]);
        p.tables[1].position.set([540.0, 90.0]);
        p.selected = vec![0, 1];
    });
    w.rt.frame(FRAME);
    let both = |w: &Window| [w.place(0), w.place(1)];
    // They stop together, and follow the pointer again from where it took hold of them.
    let (x, y) = w.at("table-1-title");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x - 300.0, y - 200.0);
    w.rt.frame(FRAME);
    assert_eq!(both(&w), [[0.0, 0.0], [510.0, 40.0]]);
    w.rt.physical_input(rune::PhysicalInput::Modifiers(rune::Mods::CMD));
    w.rt.pointer_move(x + 11.0, y - 20.0);
    w.rt.frame(FRAME);
    assert_eq!(both(&w), [[41.0, 30.0], [551.0, 70.0]]);
    w.rt.pointer_move(x - 300.0, y - 20.0);
    w.rt.pointer_up(x - 300.0, y - 20.0);
    w.rt.frame(FRAME);
    w.rt.physical_input(rune::PhysicalInput::Modifiers(rune::Mods::NONE));
    assert_eq!(both(&w), [[0.0, 30.0], [510.0, 70.0]]);
    // The arrow keys keep them together, too.
    let far = |w: &mut Window, key: Key| {
        let mut key = rune::KeyEvent::from(key);
        key.mods.shift = true;
        w.rt.key(key);
        w.rt.frame(FRAME);
    };
    w.press(Key::Left);
    for _ in 0..4 {
        far(&mut w, Key::Up);
    }
    assert_eq!(both(&w), [[0.0, 0.0], [510.0, 40.0]]);
    w.shortcut('z');
    assert_ne!(both(&w), [[0.0, 0.0], [510.0, 40.0]]);

    w.rt.click("table-0-title");
    w.tool("add-chart");
    w.rt.update(|s, _| _ = s.project().charts[0].position.set([133.7, 300.0]));
    w.rt.frame(FRAME);
    let chart = |w: &Window| {
        let chart = &w.rt.state.project().charts[0];
        (chart.position.get(), chart.size)
    };
    let [width, height] = charts::SIZE;
    // It grows as far as the edge, and its other side stays.
    let (x, y) = w.at("chart-0-resize-nw");
    w.drag((x, y), (x - 210.0, y - 40.0));
    let grown = [width + 133.7, height + 40.0];
    assert_eq!(chart(&w), ([0.0, 260.0], grown));
    let (x, y) = w.at("chart-0-title");
    w.drag((x, y), (x - 40.0, y - 5.0));
    assert_eq!(chart(&w), ([0.0, 255.0], grown));
    far(&mut w, Key::Left);
    assert_eq!(chart(&w), ([0.0, 255.0], grown));
}

#[test]
fn a_file_dropped_in_the_margin_becomes_a_table_at_the_edge() {
    let mut w = Window::open();
    let path = std::env::temp_dir().join(format!("edge-{}.csv", std::process::id()));
    std::fs::write(&path, "Shop,Sales\nParis,5\n").unwrap();
    let all = w.rt.elements();
    let stage = all.iter().find(|e| e.key.as_deref() == Some("canvas"));
    let [x, y, ..] = stage.unwrap().rect;
    w.rt.drop_files(vec![path.clone()], Some((x + 4.0, y + 6.0)));
    w.rt.frame(FRAME);
    std::fs::remove_file(path).unwrap();
    assert_eq!(w.place(2), [0.0; 2]);
}

#[test]
fn what_is_selected_stays_in_view_when_the_inspector_takes_room() {
    let mut w = Window::open();
    // Nothing moves for what remains in view.
    w.rt.click("table-0-B2");
    w.rt.click("inspector-toggle");
    w.rt.frame(FRAME);
    assert_eq!(w.first(), CORNER);
    w.rt.click("inspector-toggle");
    w.rt.frame(FRAME);
    w.rt.click("table-1-D2");
    let y = w.at("table-1-D2").1;
    w.rt.click("inspector-toggle");
    w.rt.frame(FRAME);
    w.rt.frame(FRAME);
    let all = w.rt.elements();
    let rect = |key: &str| {
        all.iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap()
            .rect
    };
    let (stage, cell) = (rect("canvas"), rect("table-1-D2"));
    assert!(cell[0] + cell[2] + 15.0 <= stage[0] + stage[2]);
    assert_eq!(w.at("table-1-D2").1, y);
    // It stays where it is when the inspector goes away, and in a window of another size.
    let first = w.first();
    w.rt.click("inspector-toggle");
    w.rt.frame(FRAME);
    assert_eq!(w.first(), first);
    for size in [(800.0, 500.0), (1500.0, 900.0)] {
        w.rt.set_viewport(size, 2.0);
        w.rt.frame(FRAME);
        w.rt.frame(FRAME);
        assert_eq!(w.first(), first);
    }
}

#[test]
fn a_cell_or_table_opened_from_the_overview_begins_in_the_corner() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.rt.update(|s, _| s.project_mut().tables[0].cols = 20);
    w.rt.frame(FRAME);
    let (x, y) = w.at("canvas");
    for by in ["find", "note", "table"] {
        w.rt.magnify_event(MagnifyEvent::new(-0.9).at(x, y));
        w.rt.frame(FRAME);
        match by {
            "find" => {
                w.shortcut('f');
                w.keys("channel\n");
            }
            "note" => w.rt.update(|s, tx| s.act("note", tx)),
            // It is wider than the window.
            _ => w.rt.click("table-0"),
        };
        w.rt.frame(FRAME);
        assert_eq!(w.rt.state.project().zoom, 1.0);
        assert!(near(w.first(), CORNER), "{by} {:?}", w.first());
        // Scrolling goes on from there.
        w.press(Key::Escape);
        w.wheel(-3.0, -5.0);
        assert!(near(w.first(), [15.0, 13.0]), "{by} {:?}", w.first());
    }
}

#[test]
fn canvases_from_before_move_to_the_corner_once_and_still_show_the_same() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.tool("add-chart");
    w.menu("project-0", "duplicate");
    w.menu("project-1", "duplicate");
    w.menu("project-2", "delete");
    w.rt.frame(1.0);
    w.rt.update(|s, tx| s.leave(tx));
    drop(w);
    let read = || -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap()
    };
    let mut old = read();
    old["version"] = 5.into();
    // Two that went on up and to the left, and one with its corner in view: close to the left edge
    // of the window, and in the middle from top to bottom.
    for (canvas, camera) in [("projects", [4100, -600]), ("deleted", [4100, -600])] {
        let p = &mut old[canvas][0];
        p["pan"] = serde_json::json!(camera);
        p["tables"][0]["position"] = serde_json::json!([-4000, 700]);
        p["tables"][1]["position"] = serde_json::json!([300, -250]);
        p["charts"][0]["position"] = serde_json::json!([-4200, 900]);
    }
    let p = &mut old["projects"][1];
    p["pan"] = serde_json::json!([7, 172]);
    let before = old.to_string();
    std::fs::write(file.path(), &before).unwrap();

    let mut w = file.open();
    let kept = file.path().with_extension("v5.json");
    let s = &w.rt.state;
    for p in [&s.projects[0], &s.deleted[0]] {
        let tables = [0, 1].map(|i| p.tables[i].position.get());
        assert_eq!(tables, [[200.0, 950.0], [4500.0, 0.0]]);
        assert_eq!(p.charts[0].position.get(), [0.0, 1150.0]);
        assert_eq!(p.pan.get(), [-100.0, -850.0]);
    }
    assert_eq!(s.projects[1].pan.get(), CORNER);
    w.rt.frame(1.0);
    w.wait_save();
    w.rt.update(|s, tx| _ = s.complete_save(true, tx));
    assert_eq!(std::fs::read_to_string(kept).unwrap(), before);
    // From then on, space that someone leaves in the corner is theirs.
    w.rt.update(|s, _| {
        for t in &s.projects[0].tables {
            t.position.set([700.0, 800.0]);
        }
        s.projects[0].charts[0].position.set([700.0, 1200.0]);
        s.changed();
    });
    w.rt.frame(FRAME);
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    let p = &w.rt.state.projects[0];
    assert_eq!(p.tables[0].position.get(), [700.0, 800.0]);
    // Nor does a newer version of the file take it away.
    drop(w);
    let mut saved = read();
    saved["version"] = 6.into();
    std::fs::write(file.path(), saved.to_string()).unwrap();
    let w = file.open();
    let p = &w.rt.state.projects[0];
    assert_eq!(p.tables[0].position.get(), [700.0, 800.0]);
}
