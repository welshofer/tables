use super::*;

fn rectangles(p: &Project) -> Vec<([f32; 2], [f32; 2])> {
    p.tables
        .iter()
        .map(|t| (t.position.get(), t.size()))
        .chain(p.charts.iter().map(|c| (c.position.get(), c.size)))
        .collect()
}

fn check_packing(p: &Project, viewport: [f32; 2]) {
    let all = rectangles(p);
    let edge = layout::EDGE;
    let mut first = [f32::INFINITY; 2];
    for (i, &(pos, size)) in all.iter().enumerate() {
        for axis in 0..2 {
            let screen = (pos[axis] + p.pan.get()[axis]) * p.zoom;
            first[axis] = first[axis].min(screen);
            assert!(screen + size[axis] * p.zoom <= viewport[axis] - edge + 0.01);
        }
        for &(other, extent) in &all[..i] {
            assert!(
                (0..2).any(|a| {
                    pos[a] + size[a] + 32.0 <= other[a] || other[a] + extent[a] + 32.0 <= pos[a]
                }),
                "objects overlap or lost their gutter: {all:?}"
            );
        }
    }
    // They begin in the corner of the canvas.
    assert!(first.iter().all(|v| (v - edge).abs() < 0.01), "{first:?}");
}

#[test]
fn gather_fits_a_dense_canvas_without_changing_data_or_stacking() {
    let mut w = Window::open();
    let p = w.rt.state.project_mut();
    for i in 2..22 {
        p.tables
            .push(Table::new(&format!("Tab {i}"), Sheet::default()));
        p.order.push(i);
    }
    // Mixed widths, a very tall tab, resized linked and unlinked charts.
    for (i, t) in p.tables.iter_mut().enumerate() {
        t.rows = if i == 1 {
            220
        } else {
            12 + (i as u32 * 23) % 60
        };
        t.cols = if i == 9 || i == 11 {
            30
        } else {
            4 + (i as u32 * 5) % 11
        };
        t.sheet.set_width(0, 162.5);
        t.position.set([0.0, i as f32 * 6000.0]);
    }
    let mut chart = charts::Chart::new(0, p.range(), [-300.0, 200.0]);
    chart.size = [720.0, 390.0];
    p.charts.push(chart.clone());
    chart.unlinked = true;
    p.charts.push(chart);
    p.order.reverse();
    p.recalculate();
    let before = google::Snapshot::capture(p);
    let stacking = p.order.clone();
    w.tool("gather");
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    check_packing(p, w.rt.state.viewport);
    let packed = rectangles(p);
    let [left, top, right, bottom] = p.bounds();
    let area = packed.iter().map(|(_, [w, h])| w * h).sum::<f32>();
    assert!(area / ((right - left) * (bottom - top)) > 0.65);
    assert!((right - left) > (bottom - top));
    assert_eq!(p.order, stacking);
    assert_eq!(google::Snapshot::capture(p), before);
    let camera = (p.zoom, p.pan.get());
    w.rt.click("zoom-actual");
    w.rt.frame(FRAME);
    w.tool("gather");
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    assert_eq!(rectangles(p), packed);
    assert_eq!((p.zoom, p.pan.get()), camera);
}

#[test]
fn wide_tables_gather_in_multiple_columns_in_a_narrow_window() {
    let mut rt = build().headless_runtime((740.0, 600.0), Env::new(false, 1.0));
    let p = rt.state.project_mut();
    for i in 2..10 {
        p.tables
            .push(Table::new(&format!("Tab {i}"), Sheet::default()));
        p.order.push(i);
    }
    for t in &mut p.tables {
        t.cols = 60;
    }
    p.recalculate();
    rt.frame(FRAME);
    rt.click("arrange");
    rt.frame(FRAME);
    rt.resolve_popup(Some("gather")).unwrap();
    rt.frame(FRAME);
    let p = rt.state.project();
    check_packing(p, rt.state.viewport);
    assert!(p.tables.iter().any(|t| t.position.get()[0] > 0.0));
    assert!(p.tables.iter().any(|t| t.position.get()[1] > 0.0));
    assert!(p.zoom < layout::GRID_ZOOM);
    rt.click("jump-table-1");
    rt.frame(FRAME);
    assert_eq!(rt.state.project().zoom, 1.0);
    let (x, y) = rt.find("table-1-A1").unwrap();
    assert!((sidebar::WIDTH..740.0).contains(&x) && (view::BAR..600.0).contains(&y));
}

#[test]
fn gather_groups_formula_neighbors_and_anchors_their_charts() {
    let mut w = Window::open();
    let p = w.rt.state.project_mut();
    let summary = p.tables.pop().unwrap();
    for i in 1..8 {
        p.tables
            .push(Table::new(&format!("Other {i}"), Sheet::default()));
        p.order.push(i + 1);
    }
    p.tables.push(summary);
    p.charts.push(charts::Chart::new(0, p.range(), [0.0, 0.0]));
    p.recalculate();
    w.tool("gather");
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    check_packing(p, w.rt.state.viewport);
    let [tw, th] = p.tables[0].size();
    let [x, y] = p.tables[0].position.get();
    for [a, b] in [p.tables[8].position.get(), p.charts[0].position.get()] {
        assert!(
            (a - x).abs() <= tw + 32.0 && (b - y).abs() <= th + 32.0,
            "{a}, {b}"
        );
    }
}

#[test]
fn gather_and_disclosures_survive_relaunch_per_canvas() {
    let workspace = persistence_tests::Workspace::new();
    let mut w = workspace.open();
    w.rt.click("project-disclosure-0");
    w.rt.click("new-canvas");
    w.keys("Second\n");
    for _ in 0..6 {
        w.rt.click("add-table");
        w.rt.frame(FRAME);
    }
    w.tool("gather");
    w.rt.frame(FRAME);
    let p = w.rt.state.project();
    let packed = rectangles(p);
    let camera = (p.zoom, p.pan.get());
    w.rt.frame(1.0);
    drop(w);
    let reopened = workspace.open();
    let s = &reopened.rt.state;
    assert!(!s.projects[0].tables_expanded);
    assert!(s.projects[1].tables_expanded);
    assert_eq!(s.current, 1);
    assert_eq!(rectangles(s.project()), packed);
    assert_eq!((s.project().zoom, s.project().pan.get()), camera);
}
