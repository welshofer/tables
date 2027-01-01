use super::hidden_tests::pos;
use super::*;
use rune::A11yAuditOptions;
use rune::a11y::Action;

impl Window {
    fn listened() -> Self {
        let mut w = Self::open();
        w.rt.set_system_screen_reader(true);
        w.rt.click("table-0-B2");
        w
    }

    /// The name of what VoiceOver is at: what has the keyboard, or the row that a field with a
    /// list names.
    fn at_now(&mut self) -> String {
        self.rt.frame(FRAME);
        let tree = self.rt.accessibility_tree();
        let named = |id| {
            tree.nodes
                .iter()
                .find(|(n, _)| *n == id)
                .map(|(_, node)| node)
        };
        let at = named(tree.focus).unwrap();
        let at = at.active_descendant().and_then(named).unwrap_or(at);
        at.label().unwrap_or_default().into()
    }

    /// What VoiceOver was told since the last call.
    fn told(&mut self) -> String {
        self.rt.frame(FRAME);
        let told = self.rt.take_announcements().into_iter();
        told.map(|(said, _)| said + ";").collect()
    }

    fn shifted(&mut self, key: Key) {
        let mut event = KeyEvent::from(key);
        event.mods.shift = true;
        self.rt.key(event);
        self.rt.frame(FRAME);
    }

    fn speak_press(&mut self, key: &str) -> String {
        assert!(self.rt.accessibility_action(key, Action::Click, None));
        self.at_now()
    }
}

#[test]
fn mixed_objects_voiceover_selects_at_overview_zoom_and_tab_leaves_the_group() {
    use rune::a11y::ActionData;
    for shape in [false, true] {
        let mut w = Window::listened();
        if shape {
            w.act("shape-rectangle");
        } else {
            w.rt.click("table-0-title");
        }
        w.act("fit");
        w.rt.update(|s, _| {
            let p = s.project_mut();
            p.zoom = 0.2;
            p.pan_to([layout::EDGE / p.zoom; 2]);
        });
        w.rt.frame(FRAME);
        let tree = w.rt.accessibility_tree();
        let mut nodes = tree.nodes.iter();
        let node = nodes.find(|(_, n)| n.author_id() == Some("table-1"));
        let actions = node.unwrap().1.custom_actions();
        let title = "Add to Selection";
        let action = actions.iter().find(|a| a.description == title).unwrap().id;
        let data = Some(ActionData::CustomAction(action));
        assert!(w.rt.accessibility_action("table-1", Action::CustomAction, data));
        assert!(w.told().contains("2 "));
        let positions = |w: &Window| {
            let p = w.rt.state.project();
            let at = p.tables[0].position.get();
            let other = p.charts.first().map_or(at, |c| c.position.get());
            [p.tables[1].position.get(), other]
        };
        let before = positions(&w);
        let from = w.at("table-1");
        w.drag(from, (from.0 + 20.0, from.1));
        let moved = positions(&w);
        assert_eq!(moved, before.map(|[x, y]| [x + 100.0, y]));
        assert_eq!(w.rt.state.project().zoom, 0.2);
        w.press(Key::Tab);
        assert!(w.rt.state.project().mixed.is_empty());
        assert_eq!(w.rt.state.project().selected, [0]);
        w.press(Key::Right);
        assert_eq!(positions(&w)[0], moved[0]);
        if shape {
            assert_eq!(positions(&w)[1], moved[1]);
        }
    }
}

#[test]
fn voiceover_goes_to_what_is_selected_and_can_press_it() {
    let mut w = Window::listened();
    assert_eq!(w.at_now(), "B2, $4,800.00");
    w.press(Key::Right);
    w.press(Key::Right);
    assert_eq!(w.at_now(), "D2, $2,900.00, formula");
    assert_eq!(w.told(), "");
    w.shifted(Key::Down);
    assert_eq!(w.told(), "D2:D3, 2 cells selected;");
    // A field that has the keyboard has VoiceOver too. Find says what it found.
    w.shortcut('f');
    assert_eq!(w.at_now(), "Find on This Canvas");
    w.keys("events");
    w.press(Key::Enter);
    assert!(w.told().contains("Revenue, A5, Events"));
    w.press(Key::Escape);
    assert_eq!(w.at_now(), "A5, Events");
    // A press does what a click does.
    assert_eq!(w.speak_press("table-1-C3"), "C3, $5,500.00");
    assert_eq!(w.speak_press("table-0-col-1"), "B1, Sales");
    assert_eq!(w.told(), "B1:B6, 6 cells selected;");
    assert_eq!(w.speak_press("table-0-corner"), "A1, Channel");
    assert_eq!(w.told(), "A1:D6, 24 cells selected;");
    assert_eq!(w.speak_press("table-1-title"), "Table Summary, 4 × 6");
    assert_eq!(w.rt.state.project().selected, [1]);
    w.speak_press("table-0-A2");
    w.run("add-chart");
    assert_eq!(w.at_now(), "Column chart, Revenue");
    w.speak_press("table-0-A2");
    assert_eq!(w.speak_press("chart-0"), "Column chart, Revenue");
    // Pressing the cell it is at edits it, and suggestions are where VoiceOver goes next.
    w.speak_press("table-0-A2");
    assert_eq!(w.speak_press("table-0-A2"), "Edit Cell");
    w.press(Key::Escape);
    w.keys("=AVERAGEI");
    assert!(w.at_now().starts_with("AVERAGEIF. "));
    w.press(Key::Down);
    assert!(w.at_now().starts_with("AVERAGEIFS. "));
    // While a formula is typed, a press puts the cell into it.
    w.press(Key::Escape);
    w.press(Key::Escape);
    w.keys("=1+");
    assert_eq!(w.speak_press("table-1-C3"), "Edit Cell");
    assert_eq!(w.rt.state.input.text, "=1+Summary::C3");
    // Nobody listening, nothing said.
    w.press(Key::Escape);
    w.press(Key::Escape);
    w.rt.set_system_screen_reader(false);
    w.shifted(Key::Down);
    assert_eq!(w.told(), "");
}

#[test]
fn cells_and_headings_say_what_they_are() {
    let mut s = Canvas::new();
    let p = s.project_mut();
    let sheet = &mut p.tables[0].sheet;
    for (at, input, format) in [
        ("A2", "TRUE", Format::Checkbox),
        ("A3", "FALSE", Format::Checkbox),
        ("A4", "4", Format::Rating),
    ] {
        sheet.enter(pos(at), input);
        sheet.restyle(Rect::cell(pos(at)), |style| style.format = format);
    }
    sheet.enter(pos("A5"), "");
    sheet.set_note(pos("A5"), Some("Ask Anna"));
    sheet.enter(pos("B2"), "=SPARK(-2,5,1)");
    sheet.enter(pos("B3"), "=SPARK(7)");
    sheet.enter(pos("B4"), "=SPARK(A5)");
    sheet.enter(pos("C1"), "");
    p.recalculate();
    for (at, name) in [
        ("A2", "A2, checked"),
        ("A3", "A3, not checked"),
        ("A4", "A4, 4 of 5 stars"),
        ("A5", "A5, empty, has a note"),
        ("B2", "B2, sparkline, starts at -2, ends at 1, formula"),
        ("B3", "B3, sparkline, one value: 7, formula"),
        ("B4", "B4, sparkline, no numbers, formula"),
    ] {
        let value = p.results.value(0, pos(at));
        assert_eq!(p.cell_name(0, pos(at), &value), name);
    }
    assert_eq!(p.column_name(0, 1), "Column B, Sales");
    assert_eq!(p.column_name(0, 2), "Column C");
}

/// Rune's audit: everything has a name and is reached by the keyboard, names contain what is
/// shown, and nothing is smaller than 24 points.
#[test]
fn nothing_is_nameless_out_of_reach_or_too_small() {
    let mut allowed = A11yAuditOptions::new()
        // A sample of the color that the name says, a symbol, and marks in headings, which have
        // to stay free. The Table menu does the same.
        .allow_key("text-default")
        .allow_key("functions")
        .allow_key("table-0-hidden-row-1")
        .allow_key("table-0-hidden-column-1");
    for tint in Tint::ALL {
        allowed = allowed.allow_key(format!("text-{tint:?}"));
    }
    let states = "none find-replace quick function note sort-more highlight inspector add-chart-line add-chart-pie add-text hide-cols hide-rows checkbox choices add-table =SU";
    for state in states.split(' ') {
        let mut w = Window::listened();
        match state {
            "none" => {}
            "=SU" => w.keys(state),
            command => w.run(command),
        }
        for _ in 0..3 {
            w.rt.frame(0.5);
        }
        assert_eq!(w.rt.a11y_audit_with(&allowed), [], "{state}");
    }
}

/// VoiceOver would stop at everything that only a pointer can drag, and could do nothing there.
#[test]
fn voiceover_stops_only_where_there_is_something_to_do_or_read() {
    let mut w = Window::listened();
    let seen = |w: &mut Window| {
        w.rt.frame(FRAME);
        w.rt.accessibility_json().to_string()
    };
    let handles = [
        "Resize ",
        "Move Selected Cells",
        "Menu for Row 1\",\"role\":\"group",
        "\"Fill\"",
    ];
    let all = seen(&mut w);
    assert!(handles.iter().all(|handle| !all.contains(handle)));
    w.run("add-chart");
    let all = seen(&mut w);
    for handle in handles.iter().chain(&["chart-0-grid-"]) {
        let at = all.find(handle);
        assert!(
            at.is_none(),
            "{}",
            &all[at.unwrap().saturating_sub(80)..][..200]
        );
    }
    // The same colors belong to something, and only what stays on is a switch.
    w.rt.click("table-0-B2");
    w.rt.update(|s, _| s.inspector = true);
    w.rt.frame(FRAME);
    let tree = w.rt.accessibility_tree();
    let node = |key: &str| {
        tree.nodes
            .iter()
            .find(|(_, n)| n.author_id() == Some(key))
            .unwrap()
    };
    let within = |name: &str, key: &str| {
        let (id, _) = node(key);
        tree.nodes.iter().any(|(_, group)| {
            let rows = |at: &rune::a11y::Node| at.children().to_vec();
            let inside = |row| {
                tree.nodes
                    .iter()
                    .any(|(n, at)| *n == row && at.children().contains(id))
            };
            group.label() == Some(name)
                && (rows(group).contains(id) || rows(group).into_iter().any(inside))
        })
    };
    assert!(within("Text Color", "text-Red") && within("Cell Fill", "fill-Red"));
    let switch = |key: &str| node(key).1.toggled().is_some();
    assert!(switch("underline") && !switch("copy-style") && !switch("more-decimals"));
}
