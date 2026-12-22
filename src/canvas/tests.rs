use super::*;
use rune::{Env, Key, Runtime, WheelEvent};

const B2: Pos = Pos::new(1, 1);
const D5: Pos = Pos::new(3, 4);
const TOTAL: &str = "=SUM(Revenue::B2:B5)";
const FRAME: f64 = 1.0 / 60.0;

struct Window {
    rt: Runtime<Canvas>,
}

impl Window {
    fn open() -> Self {
        let mut rt = build().headless_runtime((1120.0, 680.0), Env::new(false, 2.0));
        rt.frame(FRAME);
        Self { rt }
    }

    fn at(&self, key: &str) -> (f32, f32) {
        self.rt.find(key).unwrap_or_else(|| panic!("missing {key}"))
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

    fn keys(&mut self, text: &str) {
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
    let (x, y) = w.at("Revenue-title");
    let (a, b) = w.at("Revenue-B2");
    let (c, d) = w.at("Summary-B2");
    w.drag((x, y), (x + 24.0, y + 40.0));
    assert_eq!(w.at("Revenue-B2"), (a + 24.0, b + 40.0));
    assert_eq!(w.at("Summary-B2"), (c, d));

    w.drag((50.0, 520.0), (70.0, 552.0));
    assert_eq!(w.at("Revenue-B2"), (a + 44.0, b + 72.0));
    assert_eq!(w.at("Summary-B2"), (c + 20.0, d + 32.0));

    let mut wheel = WheelEvent::new(-12.0, -16.0).precise(true);
    (wheel.x, wheel.y) = w.at("Revenue-B2");
    w.rt.pointer_move(wheel.x, wheel.y);
    w.rt.wheel_event(wheel);
    w.rt.frame(FRAME);
    assert_eq!(w.at("Revenue-B2"), (a + 32.0, b + 56.0));
    assert_eq!(w.at("Summary-B2"), (c + 8.0, d + 16.0));

    assert_eq!(w.rt.state.results.display(1, B2), "$12,000.00");
    w.rt.click("Revenue-B2");
    w.keys("5000\n");
    assert_eq!(w.rt.state.sheets[0].input(B2), "5000");
    assert_eq!(w.rt.state.sheets[1].input(B2), TOTAL);
    assert_eq!(w.rt.state.results.display(1, B2), "$12,200.00");
}

#[test]
fn picking_a_range_in_another_table_keeps_the_formula_in_its_original_cell() {
    let mut w = Window::open();
    let revenue = w.rt.state.sheets[0].clone();
    w.rt.click("Summary-D5");
    w.keys("=SUM(");
    w.drag(w.at("Revenue-B2"), w.at("Revenue-B5"));
    w.keys(")\n");
    assert_eq!(w.rt.state.sheets[1].input(D5), TOTAL);
    assert_eq!(w.rt.state.results.display(1, D5), "$12,000.00");
    assert_eq!(w.rt.state.sheets[0], revenue);
}

#[test]
fn escape_preserves_the_formula_and_its_source() {
    let mut w = Window::open();
    w.rt.click("Summary-B2");
    w.keys("42\x1b");
    w.rt.click("Revenue-B2");
    assert_eq!(w.rt.state.sheets[1].input(B2), TOTAL);
    assert_eq!(w.rt.state.sheets[0].input(B2), "$4800");
}

#[test]
fn panning_during_a_formula_keeps_the_editor_and_reset_preserves_edits() {
    let mut w = Window::open();
    let original = w.at("Revenue-B2");
    w.rt.click("Summary-D5");
    w.keys("=");
    w.drag((50.0, 520.0), (140.0, 490.0));
    w.rt.click("Revenue-B2");
    w.keys("*2\n");
    assert_eq!(w.rt.state.sheets[1].input(D5), "=Revenue::B2*2");
    w.rt.click("reset");
    w.rt.frame(FRAME);
    assert_eq!(w.at("Revenue-B2"), original);
    assert_eq!(w.rt.state.results.display(1, D5), "$9,600.00");
}

#[test]
fn overlapping_tables_route_clicks_to_the_front_table() {
    let mut w = Window::open();
    let from = w.at("Revenue-title");
    let (x, y) = w.at("Summary-title");
    w.drag(from, (x - 220.0, y));
    let overlap = w.at("Summary-B2");
    w.drag(overlap, overlap);
    w.keys("test\n");
    assert_eq!(w.rt.state.sheets[0].input(Pos::new(3, 1)), "test");
    assert_eq!(w.rt.state.sheets[1].input(B2), TOTAL);
}

#[test]
fn inline_and_bar_editors_keep_the_same_draft() {
    let mut w = Window::open();
    w.rt.click("Revenue-B2");
    w.rt.click("Revenue-B2");
    w.keys("0");
    w.rt.click("formula");
    w.keys(".50\n");
    assert_eq!(w.rt.state.sheets[0].input(B2), "$48000.50");
    assert_eq!(w.rt.state.results.display(1, B2), "$55,200.50");
}
