use super::*;

const LONG: &str = "Rent for the flat in Lisbon, paid by both of us on the first of each month";

impl Window {
    fn rows(&self) -> Vec<f32> {
        let t = &self.rt.state.project().tables[0];
        (0..t.rows).map(|r| t.height(r)).collect()
    }

    fn rect(&self, key: &str) -> [f32; 4] {
        self.rt.presented(&format!("table-0-{key}")).unwrap().0
    }
}

#[test]
fn a_row_follows_its_wrapped_text_until_someone_gives_it_a_height() {
    let mut w = Window::open();
    w.rt.click("table-0-A3");
    w.keys(&format!("{LONG}\n"));
    assert_eq!(w.rows(), [34.0; 6]);
    w.rt.click("table-0-A3");
    w.rt.update(|s, tx| s.act("wrap", tx));
    w.rt.frame(FRAME);
    let fitted = w.rows()[2];
    assert!(fitted > 100.0, "{fitted}");
    // Everything below moves down, and clicks land where cells are drawn.
    assert_eq!(w.rect("A4")[1], w.rect("A3")[1] + fitted);
    w.rt.click("table-0-B5");
    assert_eq!(w.rt.state.project().active, (0, Pos::new(1, 4)));
    w.drag(w.at("table-0-B2"), w.at("table-0-B4"));
    assert_eq!(w.rt.state.project().range().to_string(), "B2:B4");
    // A wider column needs fewer lines.
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].sheet.set_width(0, 300.0);
        p.recalculate();
    });
    assert!(w.rows()[2] < fitted);

    let (x, y) = w.at("table-0-resize-row-2");
    w.drag((x, y), (x, y + 30.0));
    let made = w.rows()[2];
    w.rt.update(|s, tx| {
        let p = s.project_mut();
        (p.active, p.far) = ((0, Pos::new(0, 1)), None);
        s.command("row-above", tx);
    });
    assert_eq!(w.rows()[3], made);
    w.rt.update(|s, tx| s.act("undo", tx));
    w.rt.frame(FRAME);
    let grip = w.at("table-0-resize-row-2");
    w.drag(grip, grip);
    w.drag(grip, grip);
    assert!(w.rt.state.project().tables[0].heights.is_empty());
}

#[test]
fn larger_text_makes_room_for_itself_and_lines_under_and_through_it_are_saved() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-A3");
    w.shortcut('u');
    let mut strike = rune::KeyEvent::from(Key::Command('x'));
    (strike.mods.cmd, strike.mods.shift) = (true, true);
    w.rt.key(strike);
    w.rt.update(|s, tx| s.act("size:28", tx));
    w.rt.frame(FRAME);
    let style = |w: &Window| w.rt.state.project().tables[0].sheet.style(Pos::new(0, 2));
    let now = style(&w);
    assert!(now.underline && now.strike && now.points() == 28);
    let high = w.rows()[2];
    assert!(high > 50.0 && w.rows()[1] == 34.0, "{high}");
    w.rt.update(|s, tx| s.act("size:13", tx));
    w.rt.frame(FRAME);
    assert_eq!((w.rows()[2], style(&w).size), (34.0, None));
    w.rt.update(|s, tx| s.act("bigger", tx));
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    let saved = w.rt.state.project().tables[0].sheet.style(Pos::new(0, 2));
    assert_eq!((saved.size, saved.strike), (Some(14), true));
    w.rt.update(|s, tx| s.act("clear-style", tx));
    assert_eq!(style(&w), Style::default());
}

#[test]
fn heights_are_saved_and_escape_puts_one_back() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.frame(FRAME);
    let (x, y) = w.at("table-0-resize-row-1");
    w.drag((x, y), (x, y + 26.0));
    w.drag((x, y + 26.0), (x, y - 500.0));
    assert_eq!(w.rows()[1], 20.0);
    let (x, y) = w.at("table-0-resize-row-1");
    w.rt.pointer_down(x, y);
    w.rt.pointer_move(x, y + 60.0);
    w.rt.frame(FRAME);
    assert_eq!(w.rows()[1], 80.0);
    w.press(Key::Escape);
    w.rt.pointer_up(x, y + 60.0);
    assert_eq!(w.rows()[1], 20.0);
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    assert_eq!(w.rows(), [34.0, 20.0, 34.0, 34.0, 34.0, 34.0]);
    w.rt.click("table-0-B2");
    w.rt.update(|s, tx| s.act("fit-rows", tx));
    assert_eq!(w.rows(), [34.0; 6]);
}

#[test]
fn a_height_follows_its_row_when_sorting_and_nonsense_in_a_file_is_put_right() {
    let mut s = Canvas::new();
    let p = s.project_mut();
    p.tables[0].heights = [(1, 100.0), (2, 50.0)].into();
    (p.active, p.far) = ((0, Pos::new(1, 1)), Some(Pos::new(1, 5)));
    let sales = |s: &Canvas, row| s.project().results.value(0, Pos::new(1, row));
    let (online, retail) = (sales(&s, 1), sales(&s, 2));
    s.command("sort-up", &mut Tx::default());
    let heights = |s: &Canvas| s.project().tables[0].heights.clone();
    let at = |s: &Canvas, value: &crate::engine::Value| {
        (0..6).find(|&row| sales(s, row) == *value).unwrap()
    };
    let moved = [(at(&s, &online), 100.0), (at(&s, &retail), 50.0)];
    assert_ne!(at(&s, &online), 1);
    assert_eq!(heights(&s), moved.into());

    let odd = [(0, -34.0), (1, 5_000.0), (2, 40.0), (9, 40.0)].into();
    assert_eq!(
        rows::sound(odd, 6),
        [(0, 20.0), (1, 1_000.0), (2, 40.0)].into()
    );

    // Also where only some columns hold anything.
    let t = &mut s.project_mut().tables[1];
    t.sheet = Sheet::default();
    t.sheet.enter(Pos::new(0, 1), "2");
    t.sheet.enter(Pos::new(0, 2), "1");
    t.heights = [(1, 100.0)].into();
    let p = s.project_mut();
    (p.active, p.far) = ((1, Pos::new(0, 1)), None);
    p.recalculate();
    s.command("sort-up", &mut Tx::default());
    let t = &s.project().tables[1];
    assert_eq!((t.sheet.input(Pos::new(0, 2)), t.height(2)), ("2", 100.0));

    // One low row ends where it is drawn.
    let t = &mut s.project_mut().tables[1];
    let bottom = t.size()[1] - t.y(t.rows);
    (t.rows, t.heights) = (1, [(0, 20.0)].into());
    assert_eq!(t.size()[1], bottom + 20.0);
}

#[test]
fn the_editor_grows_with_its_text_and_option_return_adds_a_line() {
    let mut w = Window::open();
    let editor = |w: &Window| w.rt.presented(Place::Cell.key()).unwrap().0;
    let option_return = |w: &mut Window| {
        let mut ev = rune::KeyEvent::from(Key::Enter);
        ev.mods.alt = true;
        w.rt.key(ev);
        w.rt.frame(FRAME);
    };
    w.rt.click("table-0-A3");
    w.keys("Rent");
    let [x, y, own, high] = editor(&w);
    let [left, top, wide, _] = w.rect("A3");
    assert!((x - left).abs() < 1.0 && (y - top).abs() < 1.0 && (own - wide).abs() < 1.0);
    // It stays over its cell while the table is dragged.
    let from = w.at("table-0-title");
    w.rt.pointer_down(from.0, from.1);
    w.rt.pointer_move(from.0 + 31.0, from.1 - 37.0);
    let ([x, y, ..], [left, top, ..]) = (editor(&w), w.rect("A3"));
    assert!(
        (x - left).abs() < 1.0 && (y - top).abs() < 1.0,
        "{x} {left} {y} {top}"
    );
    w.rt.pointer_up(from.0 + 31.0, from.1 - 37.0);
    w.rt.frame(FRAME);
    // Longer text gets room to the right, and then more lines.
    w.keys(" for the flat in Lisbon");
    let grown = editor(&w);
    assert!(grown[2] > own + 50.0 && grown[3] == high, "{grown:?}");
    w.keys(&format!(" and {LONG} and {LONG}"));
    assert!(editor(&w)[3] > high + 15.0);
    w.press(Key::Escape);

    w.keys("One");
    option_return(&mut w);
    w.keys("Two\n");
    let at = Pos::new(0, 2);
    let input = |w: &Window| w.rt.state.project().tables[0].sheet.input(at).to_owned();
    assert_eq!(input(&w), "One\nTwo");
    assert_eq!(w.rows()[2], 51.0);
    // It survives the formula bar, which has one line.
    w.rt.click("table-0-A3");
    w.rt.click("formula");
    w.press(Key::End);
    w.keys("!");
    option_return(&mut w);
    w.keys("Three\n");
    assert_eq!(input(&w).lines().count(), 3, "{:?}", input(&w));

    // A formula stays as small as its cell, so that others can be clicked.
    w.rt.click("table-0-A4");
    w.keys("=SUM(B2:B3)+SUM(B2:B3)+SUM(B2:B3)");
    assert_eq!(editor(&w)[2], own);
    option_return(&mut w);
    assert_eq!(w.rt.state.editing, None);
}
