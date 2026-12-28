use super::persistence_tests::Workspace;
use super::pivot::How;
use super::*;
use serde_json::json;

fn pivot(w: &mut Window) -> usize {
    let i = w.with_table(
        "Sales",
        &[
            ["Kind", "Sales", "Cost"],
            ["A", "10", "100"],
            ["B", "20", "1"],
            ["C", "30", "10"],
        ],
    );
    w.act("add-pivot");
    i + 1
}

fn move_to(w: &mut Window, from: &str, to: &str, y: f32) {
    let start = w.at(from);
    let (x, dy) = w.at(to);
    w.drag(start, (x, dy + y));
}

#[test]
fn pivot_drag_moves_fields_between_all_four_parts_and_undoes_as_one_step() {
    let mut w = Window::open();
    let i = pivot(&mut w);
    let before = w.rt.state.project().tables[i].sheet.cells().clone();
    move_to(&mut w, "pivot-rows-0", "pivot-add-cols", 0.0);
    let p = w.rt.state.project().tables[i].pivot.as_ref().unwrap();
    assert!(p.rows.is_empty() && p.cols[0].col == 0);
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[i].sheet.cells(), &before);
    move_to(&mut w, "pivot-rows-0", "pivot-add-cols", 0.0);
    move_to(&mut w, "pivot-cols-0", "pivot-add-filter", 0.0);
    assert_eq!(
        w.rt.state.project().tables[i]
            .pivot
            .as_ref()
            .unwrap()
            .filter[0]
            .0,
        0
    );
    move_to(&mut w, "pivot-filter-0", "pivot-values-1", -8.0);
    assert_eq!(
        w.rt.state.project().tables[i]
            .pivot
            .as_ref()
            .unwrap()
            .values[1]
            .col,
        0
    );
    move_to(&mut w, "pivot-values-1", "pivot-add-rows", 0.0);
    assert_eq!(w.rt.state.project().tables[i].sheet.cells(), &before);
    w.choose_group("pivot-add-filter", "1");
    move_to(&mut w, "pivot-values-0", "pivot-add-filter", 0.0);
    assert_eq!(
        w.rt.state.project().tables[i]
            .pivot
            .as_ref()
            .unwrap()
            .values
            .len(),
        2
    );
    assert!(w.rt.state.notice.unwrap().contains("already"));
}

#[test]
fn pivot_drag_reorders_values_keeps_sorting_and_preserves_redo_on_a_noop() {
    let mut w = Window::open();
    let i = pivot(&mut w);
    w.choose_group("pivot-rows-0", "sort:0:true");
    let sorted = w.rt.state.project().tables[i].sheet.cells().clone();
    move_to(&mut w, "pivot-values-0", "pivot-values-1", 8.0);
    let p = w.rt.state.project();
    assert_eq!(p.tables[i].pivot.as_ref().unwrap().values[0].col, 2);
    assert_eq!(p.results.display(i, Pos::new(0, 1)), "C");
    w.shortcut('z');
    let (x, y) = w.at("pivot-values-0");
    w.drag((x, y), (x + 10.0, y));
    w.act("redo");
    assert_eq!(
        w.rt.state.project().tables[i]
            .pivot
            .as_ref()
            .unwrap()
            .values[0]
            .col,
        2
    );
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[i].sheet.cells(), &sorted);
}

#[test]
fn pivot_drag_cancels_blocks_undo_and_refuses_changed_fields() {
    let mut w = Window::open();
    let i = pivot(&mut w);
    let from = w.at("pivot-values-0");
    let to = w.at("pivot-add-filter");
    w.rt.pointer_down(from.0, from.1);
    w.rt.pointer_move(to.0, to.1);
    w.rt.frame(FRAME);
    assert!(w.rt.find("pivot-drop-line-filter-0").is_some());
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables.len(), i + 1);
    w.keys("\x1b");
    w.rt.pointer_up(to.0, to.1);
    w.rt.frame(FRAME);
    assert!(
        w.rt.state.project().tables[i]
            .pivot
            .as_ref()
            .unwrap()
            .filter
            .is_empty()
    );
    assert!(w.rt.accessibility_action("pivot-values-0", rune::a11y::Action::Click, None));
    w.rt.frame(FRAME);
    w.pick("to:filter");
    w.shortcut('z');
    let from = w.at("pivot-values-0");
    let to = w.at("pivot-add-filter");
    w.rt.pointer_down(from.0, from.1);
    w.rt.pointer_move(to.0, to.1);
    w.rt.frame(FRAME);
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[i].pivot.as_mut().unwrap().values[0].how = How::Average;
        p.recalculate();
    });
    w.rt.frame(FRAME);
    w.rt.pointer_up(to.0, to.1);
    w.rt.frame(FRAME);
    assert!(
        w.rt.state.project().tables[i]
            .pivot
            .as_ref()
            .unwrap()
            .filter
            .is_empty()
    );
    assert!(w.rt.state.notice.unwrap().contains("changed"));
}

#[test]
fn pivot_drag_saves_moves_and_keeps_the_keyboard_menu() {
    let file = Workspace::new();
    let mut w = file.open();
    let i = pivot(&mut w);
    w.choose_group("pivot-rows-0", "to:values");
    assert!(
        w.rt.state.project().tables[i]
            .pivot
            .as_ref()
            .unwrap()
            .rows
            .is_empty()
    );
    w.shortcut('z');
    move_to(&mut w, "pivot-values-0", "pivot-add-filter", 0.0);
    w.rt.frame(1.0);
    drop(w);
    let w = file.open();
    let p = w.rt.state.project().tables[i].pivot.as_ref().unwrap();
    assert_eq!(p.filter[0].0, 1);
    assert_eq!(p.values[0].col, 2);
}

#[test]
fn pivot_drag_inserting_values_preserves_sort_and_top_references() {
    let mut w = Window::open();
    let i = pivot(&mut w);
    w.agent("write_cells", json!({"table":"Sales","start":"A5","rows":[["D","40","20"],["E","50","30"],["F","60","40"]]})).unwrap();
    w.go(i, 0, 1);
    w.choose_group("pivot-rows-0", "sort:0:true");
    w.choose_group("pivot-rows-0", "top:0:false:5");
    w.choose_group("pivot-values-1", "to:filter");
    move_to(&mut w, "pivot-filter-0", "pivot-values-0", -8.0);
    let p = w.rt.state.project();
    assert_eq!(p.results.display(i, Pos::new(0, 1)), "F");
    let labels: Vec<_> = (1..p.tables[i].rows - 1)
        .map(|row| p.results.display(i, Pos::new(0, row)))
        .collect();
    assert!(labels.contains(&"B".into()) && !labels.contains(&"A".into()));
}

#[test]
fn pivot_drag_wheel_scrolling_updates_the_line_with_a_stationary_pointer() {
    let mut w = Window::open();
    let i = w.with_table(
        "Wide",
        &[
            [
                "Kind", "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L",
            ],
            [
                "First", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12",
            ],
            [
                "Second", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13",
            ],
        ],
    );
    w.act("add-pivot");
    let first = i + 1;
    for col in 4..=8 {
        w.choose_group("pivot-add-values", &col.to_string());
    }
    w.go(i, 0, 1);
    w.act("add-pivot");
    let i = i + 2;
    for col in 4..=12 {
        w.choose_group("pivot-add-values", &col.to_string());
    }
    w.go(first, 0, 1);
    w.go(i, 0, 1);
    let (x, y) = w.at("pivot-values-2");
    w.rt.wheel_event(WheelEvent::new(0.0, -256.0).precise(true).at(x, y));
    w.rt.frame(1.0);
    w.rt.frame(FRAME);
    let from = w.at("pivot-values-9");
    let (x, y) = w.at("pivot-grand-rows");
    w.rt.pointer_down(from.0, from.1);
    w.rt.pointer_move(x, y);
    w.rt.frame(FRAME);
    assert!(w.rt.elements().iter().all(|e| {
        !e.key
            .as_deref()
            .is_some_and(|key| key.starts_with("pivot-drop-line-"))
    }));
    w.rt.wheel_event(WheelEvent::new(0.0, 320.0).precise(true).at(x, y));
    w.rt.frame(1.0);
    assert!(w.rt.state.field_drag.is_some());
    w.rt.frame(FRAME);
    let slots = w.rt.elements();
    let (n, [_, top, _, _]) = slots
        .iter()
        .filter_map(|e| {
            let n = e
                .key
                .as_deref()?
                .strip_prefix("pivot-slot-values-")?
                .parse::<usize>()
                .ok()?;
            let [rx, ry, rw, rh] = e.rect;
            (x >= rx && x < rx + rw && y >= ry && y < ry + rh).then_some((n, e.rect))
        })
        .next()
        .unwrap();
    let at = n + usize::from(y - top >= 16.0);
    assert!(at > 3);
    assert!(n < 8);
    assert!(w.rt.find(&format!("pivot-drop-line-values-{at}")).is_some());
    w.rt.pointer_up(x, y);
    w.rt.frame(FRAME);
    assert_eq!(
        w.rt.state.project().tables[i]
            .pivot
            .as_ref()
            .unwrap()
            .values[at - usize::from(at > 9)]
        .col,
        10
    );
}
