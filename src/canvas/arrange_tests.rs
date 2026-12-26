use super::*;
use rune::{Mods, PhysicalInput};

impl Window {
    fn modified_click(&mut self, key: &str, mods: Mods) {
        self.rt.physical_input(PhysicalInput::Modifiers(mods));
        self.rt.click(key);
        self.rt.physical_input(PhysicalInput::Modifiers(Mods::NONE));
        self.rt.frame(FRAME);
    }
}

#[test]
fn selected_tables_move_together_and_a_cell_click_resumes_editing() {
    let mut w = Window::open();
    w.inland();
    w.rt.click("table-0-title");
    w.modified_click("table-1-title", Mods::SHIFT);
    assert_eq!(w.rt.state.project().selected.len(), 2);

    let (x, y) = w.at("table-0-title");
    let (a, b) = w.at("table-0-B2");
    let (c, d) = w.at("table-1-B2");
    w.drag((x, y), (x + 16.0, y - 24.0));
    assert_eq!(w.at("table-0-B2"), (a + 16.0, b - 24.0));
    assert_eq!(w.at("table-1-B2"), (c + 16.0, d - 24.0));

    w.modified_click("table-1-title", Mods::CMD);
    assert_eq!(w.rt.state.project().selected, [0]);
    w.rt.click("table-0-B2");
    assert!(w.rt.state.project().selected.is_empty());
    assert_eq!(w.rt.state.project().active, (0, B2));
    w.keys("5000\n");
    assert_eq!(w.rt.state.project().results.display(1, B2), "$12,200.00");
}

#[test]
fn escape_restores_the_whole_group_and_double_click_still_renames() {
    let mut w = Window::open();
    w.rt.click("table-1-title");
    w.modified_click("table-0-title", Mods::CMD);
    let first = w.at("table-0-title");
    let (x, y) = w.at("table-1-title");
    w.rt.pointer_move(x, y);
    w.rt.pointer_down(x, y);
    w.rt.frame(FRAME);
    w.rt.pointer_move(x - 20.0, y + 30.0);
    w.rt.frame(FRAME);
    assert_ne!(w.at("table-0-title"), first);
    w.keys("\x1b");
    w.rt.pointer_up(x - 20.0, y + 30.0);
    w.rt.frame(FRAME);
    assert_eq!(w.at("table-0-title"), first);
    assert_eq!(w.at("table-1-title"), (x, y));

    w.rt.click("table-0-title");
    w.rt.click("table-0-title");
    w.keys("Sales\n");
    assert_eq!(w.rt.state.project().tables[0].name, "Sales");
    assert_eq!(
        w.rt.state.project().tables[1].sheet.input(B2),
        "=SUM(Sales::B2:B5)"
    );
}

#[test]
fn inspector_distributes_then_aligns_the_same_three_tables() {
    let mut w = Window::open();
    w.rt.click("add-table");
    w.rt.click("reset");
    // Place the third title a quarter of the way across, on its own row.
    let (left, _) = w.at("table-0-title");
    let (right, _) = w.at("table-1-title");
    let (x, y) = w.at("table-2-title");
    w.drag((x, y), (left + (right - left) / 4.0, y));
    w.rt.click("table-0-title");
    w.modified_click("table-1-title", Mods::SHIFT);
    w.modified_click("table-2-title", Mods::CMD);
    assert_eq!(w.rt.state.project().selected.len(), 3);

    w.rt.click("inspector-toggle");
    w.rt.click("distribute-horizontal");
    let positions = |w: &Window| [0, 2, 1].map(|i| w.rt.state.project().tables[i].position.get());
    let [[a, top], [b, lower], [c, _]] = positions(&w);
    assert!(a < b && b < c);
    assert!(((b - a) - (c - b)).abs() < 1.0);
    assert!(lower > top);
    w.rt.click("align-top");
    assert_eq!(positions(&w), [[a, top], [b, top], [c, top]]);
    assert_eq!(w.rt.state.project().results.display(1, B2), "$12,000.00");
}

#[test]
fn a_dragged_table_lines_up_with_others_unless_command_is_held() {
    let mut w = Window::open();
    w.rt.click("table-0-A1");
    let left = |w: &Window, i: usize| w.rt.state.project().tables[i].position.get();
    let ([x0, y0], [x1, y1]) = (left(&w, 0), left(&w, 1));
    // Down and to the left, until the left edges are four points apart.
    let (x, y) = w.at("table-1-title");
    let (dx, dy) = (x0 - x1 + 4.0, 330.0);
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x + dx, y + dy);
    w.rt.frame(FRAME);
    assert_eq!(left(&w, 1)[0], x0);
    assert!(!w.rt.state.guides.is_empty());
    // Command lets go of it at once, and the next movement without it snaps again.
    w.rt.update(|s, tx| s.modifiers(Mods::CMD, tx));
    assert_eq!(left(&w, 1)[0], x0 + 4.0);
    assert!(w.rt.state.guides.is_empty());
    w.rt.pointer_move(x + dx, y + dy + 1.0);
    w.rt.frame(FRAME);
    assert_eq!(left(&w, 1)[0], x0);
    w.rt.pointer_up(x + dx, y + dy);
    w.rt.frame(FRAME);
    assert!(w.rt.state.guides.is_empty());
    assert_eq!((left(&w, 0), left(&w, 1)[0]), ([x0, y0], x0));
    // It is one step to undo.
    w.shortcut('z');
    assert_eq!(left(&w, 1), [x1, y1]);
    // Lines that nothing had to move for go away with Command as well.
    let (x, y) = w.at("table-1-title");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x + 37.0, y);
    w.rt.frame(FRAME);
    let there = left(&w, 1);
    assert_eq!((there[1], w.rt.state.guides.is_empty()), (y0, false));
    w.rt.update(|s, tx| s.modifiers(Mods::CMD, tx));
    assert_eq!((left(&w, 1), w.rt.state.guides.is_empty()), (there, true));
    w.rt.pointer_up(x + 37.0, y);
    w.rt.frame(FRAME);
    w.shortcut('z');
    // With Command held it goes exactly where the pointer does.
    let (x, y) = w.at("table-1-title");
    w.rt.pointer_down(x, y);
    w.rt.physical_input(PhysicalInput::Modifiers(Mods::CMD));
    w.rt.pointer_move(x + dx, y + dy);
    w.rt.frame(FRAME);
    assert_eq!(left(&w, 1)[0], x0 + 4.0);
    assert!(w.rt.state.guides.is_empty());
}
