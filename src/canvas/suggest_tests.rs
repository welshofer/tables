use super::*;

impl Window {
    fn formula(&self) -> &str {
        &self.rt.state.input.text
    }

    fn listed(&self) -> bool {
        self.rt.find("suggestions").is_some()
    }
}

#[test]
fn a_function_is_finished_from_the_list_and_then_shows_its_arguments() {
    let mut w = Window::open();
    w.rt.click("table-1-B2");
    w.keys("=su");
    assert!(w.listed());
    w.press(Key::Down);
    w.press(Key::Up);
    w.keys("\n");
    assert_eq!((w.formula(), w.listed()), ("=SUM(", false));
    assert!(w.rt.find("signature").is_some());
    // A table's name comes with what a formula needs around it.
    w.keys("rev");
    w.press(Key::Tab);
    assert_eq!(w.formula(), "=SUM(Revenue::");
    w.keys("B2:B3\n");
    let p = w.rt.state.project();
    assert_eq!(p.tables[1].sheet.input(B2), "=SUM(Revenue::B2:B3)");
    assert_eq!(p.results.display(1, B2), "$8,000.00");
    assert_eq!(p.active, (1, Pos::new(1, 2)));

    w.keys("=co");
    w.rt.click("suggest-1");
    w.rt.frame(FRAME);
    assert_eq!(w.formula(), "=COUNTIF(");
    w.press(Key::Escape);
    assert_eq!(w.rt.state.editing, None);
}

#[test]
fn names_given_with_let_are_offered_and_keep_their_looks() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("=let(netPrice,B3,net");
    assert!(w.listed());
    w.press(Key::Tab);
    assert_eq!(w.formula(), "=let(netPrice,B3,netPrice");
    // It is all there, so Return ends the formula.
    assert!(!w.listed());
    w.keys("*2\n");
    let p = w.rt.state.project();
    assert_eq!(p.tables[0].sheet.input(B2), "=LET(netPrice,B3,netPrice*2)");
    assert_eq!(p.results.display(0, B2), "$6,400.00");
    // Between tables as well.
    w.rt.click("table-1-B2");
    w.keys("=let(all,revenue::b2:b3,sum(all))\n");
    let p = w.rt.state.project();
    let input = p.tables[1].sheet.input(B2);
    assert_eq!(input, "=LET(all,revenue::B2:B3,SUM(all))");
    assert_eq!(p.results.display(1, B2), "$9,600.00");
}

#[test]
fn escape_puts_the_list_away_before_it_cancels_the_edit() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("=ma\x1b");
    assert_eq!((w.formula(), w.listed()), ("=ma", false));
    w.keys("x");
    assert!(w.listed());
    w.keys("\x1b\x1b");
    assert_eq!(w.rt.state.editing, None);
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
}

#[test]
fn only_a_name_being_typed_in_a_formula_gets_suggestions() {
    let mut w = Window::open();
    w.rt.update(|s, _| s.project_mut().tables[1].name = "K1 sales".into());
    w.rt.click("table-0-B2");
    for (typed, list) in [
        ("su", false),
        ("=\"su", false),
        ("=A1:s", false),
        ("=k1", false),
        ("=k", true),
        ("=1su", false),
        ("=zz", false),
        ("=A1 + t", true),
        ("=Revenue::s", false),
        ("='12\" sales'::B2&\"(su", false),
        ("='12\" sales'::B2&su", true),
        ("='Food, su", false),
    ] {
        w.keys(typed);
        assert_eq!(w.listed(), list, "{typed}");
        while w.rt.state.editing.is_some() {
            w.press(Key::Escape);
        }
    }
    w.keys("=k");
    w.press(Key::Down);
    w.press(Key::Tab);
    assert_eq!(w.formula(), "='K1 sales'::");
}

#[test]
fn the_current_argument_is_the_one_at_the_caret() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("=IF('Net, sales'::A1>1,\"a,b\",SUM((B1+2),B2,");
    let argument = |s: &Canvas| s.call().map(|(f, at)| (f.name, at));
    assert_eq!(argument(&w.rt.state), Some(("SUM", 2)));
    w.keys("1)");
    assert_eq!(argument(&w.rt.state), Some(("IF", 2)));
    w.keys(")");
    assert_eq!(argument(&w.rt.state), None);
}

#[test]
fn arrow_keys_finish_what_was_typed_over_a_cell_and_move_the_caret_otherwise() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("5");
    w.press(Key::Right);
    let p = w.rt.state.project();
    assert_eq!(
        (p.active, p.tables[0].sheet.input(B2)),
        ((0, Pos::new(2, 1)), "5")
    );
    w.press(Key::Enter);
    w.press(Key::Left);
    assert!(w.rt.state.editing.is_some());
    w.press(Key::Escape);
    // A click into the text or the formula bar means editing it.
    w.keys("abc");
    w.rt.click("cell-input");
    w.press(Key::Left);
    w.keys("x");
    assert_eq!(w.formula(), "abxc");
    w.press(Key::Escape);
    w.keys("abc");
    w.rt.click("formula");
    w.press(Key::Right);
    assert!(w.rt.state.editing.is_some());
    w.press(Key::Escape);
    w.keys("=A1");
    w.press(Key::Left);
    w.keys("B");
    assert_eq!(w.formula(), "=AB1");
}

#[test]
fn a_cell_that_holds_plain_text_keeps_what_was_typed() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.rt.update(|s, tx| s.act("text", tx));
    w.keys("=sum(Revenue::b2\n");
    let p = w.rt.state.project();
    assert_eq!(p.tables[0].sheet.input(B2), "=sum(Revenue::b2");
}
