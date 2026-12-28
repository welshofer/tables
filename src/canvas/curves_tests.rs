use super::charts::Chart;
use super::persistence_tests::Workspace;
use super::*;

impl Window {
    fn plot(&self) -> &Chart {
        self.rt.state.project().charts.last().unwrap()
    }
    fn functions(&self) -> String {
        self.plot()
            .plot
            .as_ref()
            .unwrap()
            .functions
            .iter()
            .map(|f| f.text.as_str())
            .collect::<Vec<_>>()
            .join(" | ")
    }
    fn has_spoken(&mut self, expected: &str) -> bool {
        let tree = self.rt.accessibility_tree();
        tree.nodes
            .iter()
            .any(|(_, node)| node.label() == Some(expected))
    }
}

#[test]
fn a_function_is_plotted_edited_saved_and_undone() {
    let file = Workspace::new();
    let mut w = file.open();
    w.act("add-plot");
    w.keys("x^2 - 4");
    assert!(w.has_spoken("Function plot, y = x^2 - 4"));
    w.keys("\n");
    w.press(Key::Enter);
    w.press(Key::Backspace);
    w.keys("ln(");
    w.press(Key::Escape);
    assert_eq!(w.functions(), "x^2 - 4");
    w.rt.set_system_screen_reader(true);
    w.rt.click("function-0");
    w.rt.take_announcements();
    w.keys("sinus(x)\n");
    let why = crate::engine::curve::Math::read("sinus(x)").unwrap_err();
    assert!(w.has_spoken(&format!("Function: sinus(x). {why}")));
    assert!(
        w.rt.take_announcements()
            .iter()
            .any(|(text, _)| text == &why)
    );
    w.shortcut('z');
    assert_eq!(w.functions(), "x^2 - 4");
    let id = w.plot().id.to_string();
    let args = serde_json::json!({"chart": id, "kind": "Bar"});
    assert!(w.agent("change_chart", args).is_err());
    let args = serde_json::json!({"table": "Revenue", "kind": "Function"});
    assert!(w.agent("create_chart", args).is_err());
    w.shortcut('d');
    assert_eq!(w.rt.state.project().charts.len(), 2);
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(file.open().functions(), "x^2 - 4");
    let mut saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap();
    saved["projects"][0]["charts"][1]["plot"] = serde_json::json!({});
    std::fs::write(file.path(), saved.to_string()).unwrap();
    assert_eq!(file.open().functions(), "");
}

#[test]
fn an_unfinished_function_is_kept_whatever_comes_next() {
    let mut w = Window::open();
    w.act("add-plot");
    w.keys("x^2");
    w.act("inspector");
    assert_eq!(w.functions(), "x^2");
    w.press(Key::Backspace);
    assert_eq!(w.rt.state.project().charts.len(), 0);
    w.shortcut('z');
    w.rt.click("chart-0");
    w.press(Key::Enter);
    w.keys("4x");
    let tables = w.rt.state.project().tables.len();
    w.rt.update(|s, _| s.project().pan_to([0.0; 2]));
    w.rt.frame(FRAME);
    let (x, y) = w.at("table-0-title");
    w.drag((x, y), (x + 60.0, y + 40.0));
    assert_eq!(w.functions(), "4x");
    w.press(Key::Backspace);
    assert_eq!(w.rt.state.project().tables.len(), tables - 1);
    assert_eq!(w.functions(), "4x");
}

#[test]
fn a_plot_can_be_named_from_the_keyboard() {
    let mut w = Window::open();
    w.act("add-plot");
    w.keys("x^2");
    w.press(Key::Function(6));
    assert!(w.rt.state.wording.is_none());
    let before = w.plot().position.get()[0];
    w.press(Key::Right);
    assert!(w.plot().position.get()[0] > before);
    w.press(Key::Function(6));
    for _ in 0..40 {
        w.press(Key::Tab);
        let focused = w.rt.elements().into_iter().find(|el| el.focused);
        if focused.is_some_and(|el| el.key.as_deref() == Some("chart-title-edit")) {
            break;
        }
    }
    w.keys(" ");
    assert_eq!(w.rt.state.title.text, "y = x^2");
    w.keys("Wave\n");
    assert_eq!(w.plot().title.as_deref(), Some("Wave"));
}

fn add_function(w: &mut Window, text: &str) {
    w.rt.click("function-add");
    w.rt.frame(FRAME);
    w.keys(text);
}

#[test]
fn several_functions_keep_their_colors_errors_undo_and_saved_text() {
    let file = Workspace::new();
    let mut w = file.open();
    w.act("add-plot");
    w.keys("\n");
    add_function(&mut w, "cos(x)\n");
    assert_eq!(w.functions(), "sin(x) | cos(x)");
    add_function(&mut w, "sinus(x)\n");
    assert!(w.has_spoken("sin(x)") && w.has_spoken("cos(x)"));
    let why = crate::engine::curve::Math::read("sinus(x)").unwrap_err();
    assert!(w.has_spoken(&format!("Function 3: sinus(x). {why}")));
    w.rt.click("function-remove-1");
    assert_eq!(w.functions(), "sin(x) | sinus(x)");
    w.shortcut('z');
    assert_eq!(w.functions(), "sin(x) | cos(x) | sinus(x)");
    for text in ["\n", "2x\x1b"] {
        add_function(&mut w, text);
        assert_eq!(w.functions(), "sin(x) | cos(x) | sinus(x)");
    }
    for text in ["x\n", "x^2\n", "x^3\n"] {
        add_function(&mut w, text);
    }
    assert!(
        !w.rt
            .elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("function-add"))
    );
    w.rt.frame(1.0);
    drop(w);
    assert_eq!(
        file.open().functions(),
        "sin(x) | cos(x) | sinus(x) | x | x^2 | x^3"
    );
}

#[test]
fn removing_or_emptying_rows_settles_the_function_being_typed() {
    let mut w = Window::open();
    w.act("add-plot");
    w.keys("\n");
    add_function(&mut w, "x^2");
    w.rt.click("function-remove-0");
    assert_eq!(w.functions(), "x^2");
    w.shortcut('z');
    assert_eq!(w.functions(), "sin(x) | x^2");
    add_function(&mut w, "3x");
    w.rt.click("function-0");
    w.press(Key::Backspace);
    w.rt.click("function-1");
    w.keys("x^3");
    w.rt.click("function-remove-0");
    assert_eq!(w.functions(), "3x");
    w.shortcut('z');
    assert_eq!(w.functions(), "x^3 | 3x");
}

#[test]
fn another_function_can_be_added_entirely_from_the_keyboard() {
    let mut w = Window::open();
    w.act("add-plot");
    w.keys("\n");
    w.press(Key::Function(6));
    for _ in 0..40 {
        w.press(Key::Tab);
        if w.rt
            .elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some("function-add"))
        {
            break;
        }
    }
    w.keys(" ");
    w.keys("cos(x)\n");
    assert_eq!(w.functions(), "sin(x) | cos(x)");
    w.rt.click("function-remove-0");
    w.rt.click("function-0");
    w.press(Key::Backspace);
    w.press(Key::Enter);
    w.rt.click("chart-title-edit");
    w.press(Key::Enter);
    assert_eq!(w.plot().title, None);
}

#[test]
fn opening_a_multi_function_plot_never_guesses_which_expression_to_replace() {
    for pending in [false, true] {
        let mut w = Window::open();
        w.act("add-plot");
        w.keys("\n");
        add_function(&mut w, if pending { "cos(x)" } else { "cos(x)\n" });
        if pending {
            w.rt.click("chart-edit");
        } else {
            w.act("fit");
            let (x, middle) = w.at("chart-0");
            let y = middle + (66.0 + 260.0 * 0.12 / 2.24 - 170.0) * w.rt.state.project().zoom;
            for _ in 0..2 {
                w.rt.pointer_move(x, y);
                w.rt.pointer_down(x, y);
                w.rt.pointer_up(x, y);
                w.rt.frame(FRAME);
            }
        }
        assert!(
            w.rt.state.wording.is_none(),
            "Never select sine after opening the visible cosine."
        );
        w.keys("cos(2x)\n");
        assert_eq!(w.functions(), "sin(x) | cos(x)");
        w.rt.click("function-1");
        w.keys("cos(2x)\n");
        assert_eq!(w.functions(), "sin(x) | cos(2x)");
    }
}

fn plot_axes(w: &mut Window) -> [String; 4] {
    let tree = w.rt.accessibility_tree();
    [
        "x axis begins at ",
        "x axis ends at ",
        "y axis begins at ",
        "y axis ends at ",
    ]
    .map(|prefix| {
        tree.nodes
            .iter()
            .find_map(|(_, node)| node.label()?.strip_prefix(prefix))
            .unwrap()
            .to_owned()
    })
}

#[test]
fn plot_axes_accept_math_numbers_tab_undo_reset_and_reopening() {
    let file = Workspace::new();
    let mut w = file.open();
    w.act("add-plot");
    w.keys("\n");
    w.rt.click("plot-end-0");
    w.keys("0");
    w.press(Key::Tab);
    w.keys("2pi");
    w.press(Key::Tab);
    w.keys("-2\n");
    assert_eq!(plot_axes(&mut w), ["0", "6.28319", "-2", "automatic"]);
    w.shortcut('z');
    assert_eq!(plot_axes(&mut w)[2], "automatic");
    w.rt.click("plot-end-0");
    w.keys("20\n");
    assert_eq!(plot_axes(&mut w)[..2], ["20", "26.2832"]);
    w.rt.frame(1.0);
    drop(w);
    let mut w = file.open();
    w.rt.update(|s, tx| s.select_chart(0, tx));
    w.rt.frame(FRAME);
    assert_eq!(plot_axes(&mut w)[..2], ["20", "26.2832"]);
    w.rt.click("plot-axes-reset");
    assert_eq!(plot_axes(&mut w), ["-10", "10", "automatic", "automatic"]);
    w.shortcut('z');
    assert_eq!(plot_axes(&mut w)[..2], ["20", "26.2832"]);
}

#[test]
fn invalid_plot_axes_keep_the_range_and_explain_each_way_out() {
    let mut w = Window::open();
    w.act("add-plot");
    w.keys("\n");
    w.rt.set_system_screen_reader(true);
    for (typed, next) in [
        ("2x\n", "chart-0"),
        ("wide", "table-0-B2"),
        ("1e200", "table-0-col-1"),
        ("2x", "table-0-title"),
    ] {
        w.rt.update(|s, tx| s.select_chart(0, tx));
        w.rt.state.said = None;
        w.rt.take_announcements();
        w.rt.click("plot-end-3");
        w.keys(typed);
        w.rt.update(|s, _| s.project().pan_to([0.0; 2]));
        w.rt.frame(FRAME);
        if next == "table-0-title" {
            let (x, y) = w.at(next);
            w.rt.pointer_down(x, y);
            w.rt.frame(FRAME);
            w.rt.pointer_up(x, y);
        } else {
            w.rt.click(next);
        }
        w.rt.frame(FRAME);
        let explanation = "such as 5 or 2pi";
        assert!(
            w.rt.state
                .said
                .as_ref()
                .unwrap()
                .message
                .contains(explanation)
        );
        assert!(
            w.rt.take_announcements()
                .iter()
                .any(|(text, _)| text.contains(explanation))
        );
        w.rt.update(|s, tx| s.select_chart(0, tx));
        w.rt.frame(FRAME);
        assert_eq!(plot_axes(&mut w)[3], "automatic");
    }
}

#[test]
fn plot_axes_keep_exact_drafts_and_repair_older_or_invalid_saved_ranges() {
    let file = Workspace::new();
    let mut w = file.open();
    w.act("add-plot");
    w.keys("\n");
    w.rt.click("plot-end-0");
    w.keys("1/3\n");
    let before = w.plot().plot.clone();
    w.rt.click("plot-end-0");
    w.keys("\n");
    assert_eq!(w.plot().plot, before);
    w.rt.frame(1.0);
    drop(w);
    let mut saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(file.path()).unwrap()).unwrap();
    saved["version"] = serde_json::json!(persistence::VERSION - 1);
    for axis in ["x", "y"] {
        saved["projects"][0]["charts"][0]["plot"]
            .as_object_mut()
            .unwrap()
            .remove(axis);
    }
    std::fs::write(file.path(), saved.to_string()).unwrap();
    let mut w = file.open();
    assert_eq!(plot_axes(&mut w), ["-10", "10", "automatic", "automatic"]);
    drop(w);
    saved["version"] = serde_json::json!(persistence::VERSION);
    for (x, y) in [
        (serde_json::json!([5, 1]), serde_json::json!([1e200, null])),
        (
            serde_json::json!([null, 10]),
            serde_json::json!(["broken", null]),
        ),
    ] {
        saved["projects"][0]["charts"][0]["plot"]["x"] = x;
        saved["projects"][0]["charts"][0]["plot"]["y"] = y;
        std::fs::write(file.path(), saved.to_string()).unwrap();
        let mut w = file.open();
        assert_eq!(w.functions(), "sin(x)");
        assert_eq!(plot_axes(&mut w), ["-10", "10", "automatic", "automatic"]);
    }
    let mut portable =
        serde_json::json!({"version": persistence::VERSION, "canvas": saved["projects"][0]});
    portable["canvas"]["charts"][0]["plot"]["y"] = serde_json::json!("broken");
    let opened = persistence::document::read(portable.to_string().as_bytes()).unwrap();
    assert_eq!(
        opened.charts[0].plot.as_ref().unwrap().functions[0].text,
        "sin(x)"
    );
}

#[test]
fn numbers_never_cover_the_function_curve() {
    for (function, hidden) in [
        ("sin(x)/x", vec!["chart-0-y-tick-1", "chart-0-y-tick-0.8"]),
        ("1/x", vec!["chart-0-x-tick--5"]),
        ("x^2-4", vec![]),
    ] {
        let mut w = Window::open();
        w.act("add-plot");
        w.keys(&format!("{function}\n"));
        let elements = w.rt.elements();
        let curve = elements
            .iter()
            .position(|e| e.key.as_deref() == Some("chart-0-curves"))
            .unwrap();
        for key in hidden {
            assert!(
                !elements.iter().any(|e| e.key.as_deref() == Some(key)),
                "{function}: {key}"
            );
        }
        for (n, element) in elements.iter().enumerate() {
            if element.key.as_ref().is_some_and(|key| {
                key.starts_with("chart-0-x-tick-") || key.starts_with("chart-0-y-tick-")
            }) {
                assert!(n < curve, "Numbers must be drawn before the curve.");
            }
        }

        if function == "x^2-4" {
            assert!(
                elements
                    .iter()
                    .any(|e| e.key.as_deref() == Some("chart-0-x-tick-5"))
            );
        }
    }
}
