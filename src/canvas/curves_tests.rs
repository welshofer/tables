use super::charts::Chart;
use super::persistence_tests::Workspace;
use super::*;

impl Window {
    fn plot(&self) -> &Chart {
        self.rt.state.project().charts.last().unwrap()
    }
    fn functions(&self) -> String {
        self.plot().plot.as_ref().unwrap().functions[0].text.clone()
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
