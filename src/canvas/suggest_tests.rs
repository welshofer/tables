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
fn probabilities_have_dotted_completion_and_accessible_examples() {
    let mut w = Window::open();
    w.rt.click("table-1-D5");
    w.keys("=BETA.I");
    assert!(w.listed());
    assert!(w.rt.accessibility_tree().nodes.iter().any(|(_, n)| {
        n.label()
            .is_some_and(|s| s.contains("BETA.INV") && s.contains("For example"))
    }));
    w.press(Key::Tab);
    assert_eq!(w.formula(), "=BETA.INV(");
    w.keys("0.5,2,2\n");
    let crate::engine::Value::Num(p) = w.rt.state.project().results.value(1, D5) else {
        panic!("not a beta quantile");
    };
    assert!((p - 0.5).abs() < 1e-12);
}

#[test]
fn distributions_chi_f_complete_dotted_names_with_accessible_examples() {
    let mut w = Window::open();
    w.rt.click("table-1-D5");
    w.keys("=CHISQ.D");
    assert!(w.listed());
    let tree = w.rt.accessibility_tree();
    assert!(tree.nodes.iter().any(|(_, n)| {
        n.label()
            .is_some_and(|s| s.contains("CHISQ.DIST") && s.contains("For example"))
    }));
    w.press(Key::Tab);
    assert_eq!(w.formula(), "=CHISQ.DIST(");
    w.keys("2,2,TRUE\n");
    let crate::engine::Value::Num(p) = w.rt.state.project().results.value(1, D5) else {
        panic!("not a probability");
    };
    assert!((p - 0.6321205588285577).abs() < 1e-12);
    let mut w = Window::open();
    w.rt.click("table-1-D5");
    w.keys("=F.D");
    w.rt.click("functions");
    w.keys("\n1,1,1,TRUE\n");
    let crate::engine::Value::Num(p) = w.rt.state.project().results.value(1, D5) else {
        panic!("not a probability");
    };
    assert!((p - 0.5).abs() < 1e-12);
}

#[test]
fn everyday_math_is_completed_with_an_accessible_example() {
    let mut w = Window::open();
    w.rt.click("table-1-D5");
    w.keys("=COMBINA");
    assert!(w.listed());
    assert!(
        w.rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, n)| n.label().is_some_and(|s| s.contains("five flavors")))
    );
    w.press(Key::Tab);
    w.keys("5,3\n");
    assert_eq!(
        w.rt.state.project().results.value(1, D5),
        crate::engine::Value::Num(35.0)
    );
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
fn polish_formula_dotted_names_are_offered_and_complete_norm_dist() {
    let mut w = Window::open();
    w.rt.set_system_screen_reader(true);
    w.rt.click("table-0-B2");
    w.keys("=NORM.");
    assert!(w.listed());
    assert!(w.rt.accessibility_tree().nodes.iter().any(|(_, node)| {
        node.label()
            .is_some_and(|label| label.starts_with("NORM.DIST."))
    }));
    w.keys("D");
    w.press(Key::Tab);
    assert_eq!(w.formula(), "=NORM.DIST(");
    w.keys("0,0,1,TRUE)\n");
    let p = w.rt.state.project();
    assert_eq!(p.tables[0].sheet.input(B2), "=NORM.DIST(0,0,1,TRUE)");
    assert!((p.results.value(0, B2).as_num().unwrap() - 0.5).abs() < 1e-12);
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
}

#[test]
fn polish_formula_arguments_stay_visible_with_nested_suggestions() {
    let mut w = Window::open();
    w.rt.set_system_screen_reader(true);
    w.rt.click("table-0-B2");
    w.keys("=IF(TRUE,SU");
    assert!(w.listed() && w.rt.find("signature").is_some());
    // VoiceOver reads one line instead of its parts.
    let current = |w: &mut Window, argument: &str| {
        let tree = w.rt.accessibility_tree();
        let about = |node: &rune::a11y::Node| {
            let id = node.author_id().unwrap_or_default();
            id.starts_with("signature") && !id.ends_with("panel")
        };
        let lines: Vec<_> = tree.nodes.iter().filter(|(_, node)| about(node)).collect();
        let line = lines[0].1.label().unwrap();
        lines.len() == 1 && line.contains(&format!(". Current argument: {argument}. "))
    };
    assert!(current(&mut w, "if_true"));
    w.press(Key::Tab);
    w.keys("NORM.D");
    assert!(w.listed() && current(&mut w, "range"));
    w.press(Key::Tab);
    w.keys("0,0,1,TRUE");
    assert!(current(&mut w, "cumulative"));
    w.keys(")");
    assert!(current(&mut w, "range"));
    w.keys(")");
    assert!(current(&mut w, "if_true"));
    w.keys(",0)\n");
    assert!((w.rt.state.project().results.value(0, B2).as_num().unwrap() - 0.5).abs() < 1e-12);
}

#[test]
fn polish_formula_dots_do_not_offer_names_inside_text_numbers_or_a_word() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    for input in ["=\"NORM.", "=1.23", "=Revenue::NORM.", "=NORM..D"] {
        w.keys(input);
        assert!(!w.listed(), "{input}");
        while w.rt.state.editing.is_some() {
            w.press(Key::Escape);
        }
    }
    w.keys("=NORM.DIST(0,0,1,TRUE)");
    w.rt.click("cell-input");
    w.press(Key::Home);
    for _ in 0..5 {
        w.press(Key::Right);
    }
    assert!(
        !w.listed(),
        "The dot and remaining letters belong to this word."
    );
    w.press(Key::Escape);
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
}

#[test]
fn polish_formula_suggestions_stack_above_arguments_at_two_hundred_percent() {
    let mut w = Window::open();
    w.rt.set_viewport((1000.0, 700.0), 2.0);
    w.rt.click("table-0-B2");
    w.rt.update(|s, tx| s.zoom_at(2.0, [24.0; 2], tx));
    w.rt.frame(FRAME);
    w.keys("=NORM.DIST(0,0,1,TR");
    let bottom = (0..7)
        .filter_map(|i| w.rt.presented(&format!("suggest-{i}")).map(|p| p.0))
        .map(|rect| rect[1] + rect[3])
        .fold(0.0, f32::max);
    let signature = w.rt.presented("signature").unwrap().0;
    let current = w.rt.presented("signature-arg-3").unwrap().0;
    assert!(signature[1] >= bottom, "{bottom}, {signature:?}");
    assert!(
        current[0] >= 0.0 && current[0] + current[2] <= 1000.0,
        "{current:?}"
    );
    assert!(
        current[1] >= 0.0 && current[1] + current[3] <= 700.0,
        "{current:?}"
    );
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
fn lambda_parameter_names_complete_inside_a_real_formula() {
    let mut w = Window::open();
    w.rt.click("table-0-B2");
    w.keys("=SUM(MAP(SEQUENCE(2),LAMBDA(amount,amo");
    assert!(w.listed());
    w.press(Key::Tab);
    assert!(w.formula().ends_with("amount"));
    w.keys("*2)))\n");
    assert_eq!(
        w.rt.state.project().results.value(0, B2),
        crate::engine::Value::Num(6.0)
    );
    w.shortcut('z');
    assert_eq!(w.rt.state.project().tables[0].sheet.input(B2), "$4800");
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

#[test]
fn fx6_apostrophe_sources_do_not_supply_completions() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        p.tables[0].sheet.enter(Pos::new(0, 1), "'Onsite");
        p.tables[0].sheet.enter(Pos::new(0, 3), "Online");
        p.recalculate();
    });
    w.rt.frame(FRAME);
    w.rt.click("table-0-A3");
    w.keys("On");
    assert_eq!(w.formula(), "Online");
    w.press(Key::Tab);
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(0, 2)),
        "Online"
    );
    w.shortcut('z');
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(0, 2)),
        "Retail"
    );
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(0, 1)),
        "'Onsite"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn fx6_canonical_accents_keep_the_typed_prefix_and_byte_selection() {
    for (source, typed, ending) in [
        ("e\u{301}clair", "é", "clair"),
        ("Éclair", "e\u{301}", "clair"),
        ("É😊clair", "e\u{301}😊", "clair"),
    ] {
        let mut w = Window::open();
        w.rt.update(|s, _| {
            s.project_mut().tables[0]
                .sheet
                .enter(Pos::new(0, 1), source);
            s.project_mut().recalculate();
        });
        w.rt.frame(FRAME);
        w.rt.click("table-0-A3");
        w.keys(typed);
        let expected = format!("{typed}{ending}");
        assert_eq!(w.formula(), expected, "{source}: {typed}");
        assert_eq!(w.rt.state.input.range(), (typed.len(), expected.len()));
        w.press(Key::Tab);
        assert_eq!(
            w.rt.state.project().tables[0].sheet.input(Pos::new(0, 2)),
            expected
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn fx6_distinct_accents_are_not_accepted_as_the_same_prefix() {
    for source in ["éclair", "e\u{301}clair"] {
        let mut w = Window::open();
        w.rt.update(|s, _| {
            s.project_mut().tables[0]
                .sheet
                .clear(Rect::new(Pos::new(0, 1), Pos::new(0, 5)));
            s.project_mut().tables[0]
                .sheet
                .enter(Pos::new(0, 1), source);
            s.project_mut().recalculate();
        });
        w.rt.frame(FRAME);
        w.rt.click("table-0-A3");
        w.keys("e");
        assert_eq!(w.formula(), "e", "{source}");
    }
}

#[test]
fn text_completion_accepts_replaces_declines_and_undoes_one_entry() {
    let mut w = Window::open();
    w.rt.set_system_screen_reader(true);
    w.rt.click("table-0-A3");
    w.keys("On");
    assert_eq!(w.formula(), "Online");
    assert_eq!(w.rt.state.input.range(), (2, 6));
    assert!(w.rt.take_announcements().iter().any(|(text, _)| {
        text.contains("Suggested “Online”.") && text.contains("Return or Tab")
    }));
    w.press(Key::Backspace);
    assert_eq!(w.formula(), "On");
    w.keys("site\n");
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(0, 2)),
        "Onsite"
    );
    w.shortcut('z');
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(0, 2)),
        "Retail"
    );
    w.keys("On");
    w.press(Key::Tab);
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(0, 2)),
        "Online"
    );
    w.rt.click("table-0-A4");
    w.keys("On");
    w.keys("ward\n");
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(0, 3)),
        "Onward"
    );
    w.rt.click("table-0-A5");
    w.keys("On");
    assert_eq!(w.formula(), "Onward");
    w.press(Key::Delete);
    w.press(Key::Backspace);
    assert_eq!(w.formula(), "O");
    w.keys("n\n");
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(0, 4)),
        "Onward"
    );
}

#[test]
fn text_completion_uses_only_visible_body_text_in_the_same_column() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[0];
        t.sheet.enter(Pos::new(0, 0), "Header");
        t.sheet.enter(Pos::new(0, 1), "Éclair");
        t.sheet.enter(Pos::new(0, 3), "École");
        t.sheet.enter(Pos::new(0, 4), "Hidden");
        t.sheet.enter(Pos::new(0, 5), "Footer");
        t.sheet.enter(Pos::new(1, 2), "Beside");
        t.sheet.enter(Pos::new(2, 1), "12345");
        t.sheet.enter(Pos::new(2, 3), "=\"Formula\"");
        t.hidden_rows.insert(4);
        t.footer = true;
        p.recalculate();
    });
    w.rt.frame(FRAME);
    w.rt.click("table-0-A3");
    w.keys("é");
    assert_eq!(w.formula(), "éclair");
    assert_eq!(w.rt.state.input.range(), (2, 7));
    w.press(Key::Escape);
    for typed in ["He", "Hi", "Fo", "Be", "=É", "12"] {
        w.keys(typed);
        assert_eq!(w.formula(), typed);
        w.press(Key::Escape);
    }
    w.rt.click("table-0-C3");
    for typed in ["12", "For"] {
        w.keys(typed);
        assert_eq!(w.formula(), typed);
        w.press(Key::Escape);
    }
    w.rt.click("table-0-A1");
    w.keys("É");
    assert_eq!(w.formula(), "É");
}

#[test]
fn text_completion_setting_is_saved_and_older_files_default_to_on() {
    let file = persistence_tests::Workspace::new();
    let mut w = file.open();
    w.rt.click("table-0-A3");
    w.rt.update(|s, tx| s.act("autocomplete", tx));
    w.keys("On");
    assert_eq!(w.formula(), "On");
    w.press(Key::Escape);
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    assert!(!w.rt.state.autocompleting);
    w.rt.click("table-0-A3");
    w.keys("On");
    assert_eq!(w.formula(), "On");
    w.press(Key::Escape);
    w.rt.update(|s, tx| s.act("autocomplete", tx));
    w.keys("On\n");
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(0, 2)),
        "Online"
    );
    w.rt.frame(1.0);
    drop(w);
    let mut old: serde_json::Value =
        serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap();
    old["version"] = (persistence::VERSION - 1).into();
    old.as_object_mut().unwrap().remove("autocompleting");
    std::fs::write(file.path(), serde_json::to_vec(&old).unwrap()).unwrap();
    assert!(file.open().rt.state.autocompleting);
}

#[test]
fn text_completion_keeps_its_offer_when_the_editor_moves() {
    for bar in [true, false] {
        let mut w = Window::open();
        w.rt.click("table-0-A3");
        w.keys("On");
        if bar {
            w.rt.click("formula");
        } else {
            w.rt.update(|s, tx| s.zoom_at(0.2, [layout::EDGE; 2], tx));
            w.rt.frame(FRAME);
        }
        assert_eq!(w.rt.state.editing, Some(Place::Bar));
        w.press(Key::Delete);
        assert_eq!(w.formula(), "On");
        w.press(Key::Enter);
        assert_eq!(
            w.rt.state.project().tables[0].sheet.input(Pos::new(0, 2)),
            "On"
        );
    }
}

#[test]
fn text_completion_skips_header_columns_and_recognized_totals() {
    let mut actual = vec![];
    for (cell, typed, heading) in [("A3", "On", true), ("A5", "To", false)] {
        let mut w = Window::open();
        w.rt.click(&format!("table-0-{cell}"));
        if heading {
            w.rt.update(|s, tx| s.act("header-col", tx));
        }
        w.keys(typed);
        actual.push(w.formula().to_owned());
    }
    assert_eq!(actual, ["On", "To"]);
}

#[test]
fn text_completion_measures_visible_distance() {
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[0];
        t.rows = 7;
        t.hidden_rows.extend([2, 3]);
        t.sheet.enter(Pos::new(0, 6), "Onsite");
        p.recalculate();
    });
    w.rt.frame(FRAME);
    w.rt.click("table-0-A5");
    w.keys("On");
    assert_eq!(w.formula(), "Online");
}

#[test]
fn text_completion_never_offers_for_an_apostrophe_including_inherited_text() {
    for plain in [false, true] {
        let mut w = Window::open();
        w.rt.click("table-0-A3");
        if plain {
            w.rt.update(|s, tx| s.act("text", tx));
        }
        w.keys("'On");
        assert_eq!(w.formula(), "'On");
        w.press(Key::Enter);
        assert_eq!(
            w.rt.state.project().tables[0].sheet.input(Pos::new(0, 2)),
            "'On"
        );
    }
    let mut w = Window::open();
    w.rt.update(|s, _| {
        let p = s.project_mut();
        let t = &mut p.tables[0];
        t.sheet
            .restyle(Rect::new(Pos::new(0, 1), Pos::new(0, 2)), |style| {
                style.format = Format::Text
            });
        t.sheet.enter(Pos::new(0, 1), "Thomas");
        t.sheet.enter(Pos::new(0, 2), "'t Hooft");
        t.sheet.enter(Pos::new(0, 3), "");
        p.recalculate();
    });
    w.rt.frame(FRAME);
    w.rt.click("table-0-A4");
    w.keys("'t");
    assert_eq!(w.formula(), "'t");
    w.press(Key::Enter);
    assert_eq!(
        w.rt.state.project().tables[0].sheet.input(Pos::new(0, 3)),
        "'t"
    );
}
