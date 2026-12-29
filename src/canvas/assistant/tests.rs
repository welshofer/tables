//! The conversation from start to end. The answers are written the way each service sends them.

use super::facts::{Fact, Found, Kind};
use super::*;
use crate::canvas::tests::Window;
use crate::engine::{Format, Pos, Tint};
use rune::Key;

fn talking(p: Provider) -> Window {
    let mut w = Window::open();
    w.rt.update(|s, tx| {
        s.show_assistant(tx);
        s.assistant.preferences.provider = p;
        s.assistant.setup = None;
        s.assistant.access = Access::Here(Arc::new(service::Key::new("key".into())));
    });
    w.rt.frame(0.1);
    w
}

/// An answer in the words of a service: something said, and tools to use.
fn answer(p: Provider, said: &str, calls: &[(&str, Json)]) -> Json {
    let some = !said.is_empty();
    let calls = calls.iter().enumerate();
    match p {
        Provider::OpenAI => {
            let mut out = vec![
                json!({"type": "reasoning", "id": "rs_1", "summary": [], "encrypted_content": "gAAAA"}),
            ];
            out.extend(some.then(|| json!({"type": "message", "id": "msg_1", "role": "assistant", "status": "completed",
                "content": [{"type": "output_text", "text": said, "annotations": [], "logprobs": []}]})));
            out.extend(calls.map(|(i, (name, args))| json!({"type": "function_call", "id": format!("fc_{i}"),
                "call_id": format!("call_{i}"), "name": name, "arguments": args.to_string(), "status": "completed"})));
            json!({"id": "resp_1", "object": "response", "status": "completed", "output": out, "usage": {
                "input_tokens": 12_000, "input_tokens_details": {"cached_tokens": 10_000, "cache_write_tokens": 0},
                "output_tokens": 500, "output_tokens_details": {"reasoning_tokens": 200}, "total_tokens": 12_500}})
        }
        Provider::Claude => {
            let mut out = vec![json!({"type": "thinking", "thinking": "", "signature": "EqQB"})];
            out.extend(some.then(|| json!({"type": "text", "text": said})));
            let stop = if calls.len() > 0 {
                "tool_use"
            } else {
                "end_turn"
            };
            out.extend(calls.map(|(i, (name, args))| {
                json!({"type": "tool_use", "id": format!("call_{i}"),
                "name": name, "input": args})
            }));
            json!({"id": "msg_1", "type": "message", "role": "assistant", "content": out, "stop_reason": stop,
                "usage": {"input_tokens": 2_000, "cache_read_input_tokens": 10_000,
                    "cache_creation_input_tokens": 0, "output_tokens": 500}})
        }
        Provider::Gemini => {
            let mut out = vec![json!({"type": "thought", "signature": "CiQB"})];
            out.extend(some.then(
                || json!({"type": "model_output", "content": [{"type": "text", "text": said}]}),
            ));
            let status = if calls.len() > 0 {
                "requires_action"
            } else {
                "completed"
            };
            out.extend(calls.map(|(i, (name, args))| {
                json!({"type": "function_call", "id": format!("call_{i}"),
                "name": name, "arguments": args})
            }));
            json!({"id": "int_1", "status": status, "steps": out, "usage": {"total_input_tokens": 12_000,
                "total_cached_tokens": 10_000, "total_output_tokens": 300, "total_thought_tokens": 200}})
        }
    }
}

impl Window {
    fn say_to_assistant(&mut self, text: &str) {
        self.rt.update(|s, tx| s.ask_assistant(text.into(), tx));
        self.rt.frame(0.1);
    }

    fn hear(&mut self, reply: Json) {
        self.rt.update(|s, tx| {
            let run = s.assistant.work.as_ref().expect("a question").run;
            let came = s.assistant.provider().read(&reply);
            s.assistant_answered(run, came, tx);
        });
        self.rt.frame(0.1);
    }

    /// What was shown, one line for each entry.
    fn chat_lines(&self) -> Vec<String> {
        let chat = self.rt.state.assistant.chat.iter();
        chat.map(|entry| match entry {
            Entry::Asked(said) => format!("> {said}"),
            Entry::Said(said) => said.clone(),
            Entry::Did(step) if step.failed => format!("x {}", step.title),
            Entry::Did(step) => format!("- {}", step.title),
            Entry::Choice {
                question, taken, ..
            } => format!("? {question} {taken:?}"),
            Entry::Trouble(why) => format!("! {why}"),
        })
        .collect()
    }

    fn sent(&self) -> &[Json] {
        &self.rt.state.assistant.talk
    }

    fn at_work(&self) -> bool {
        self.rt.state.assistant.busy()
    }
}

#[test]
fn one_request_changes_the_canvas_and_is_one_step_in_undo() {
    for p in Provider::ALL {
        let mut w = talking(p);
        let before = w.rt.state.project().tables.len();
        w.say_to_assistant("Make a table with twice the sales");
        assert!(w.at_work());
        let asked = w.sent()[0].to_string();
        assert!(
            asked.contains("Make a table with twice the sales")
                && asked.contains("“Sales overview” is open, with these tables: “Revenue” (A1:D6)")
        );
        assert!(asked.contains("in the table “Summary”"), "{asked}");

        let first = answer(
            p,
            "I’ll look at it first.",
            &[("read_table", json!({"table": "Revenue"}))],
        );
        w.hear(first.clone());
        // What the model thought goes back as it came, and the result right after it.
        let whole = w.sent()[1..]
            .iter()
            .map(Json::to_string)
            .collect::<String>();
        for part in ["gAAAA", "EqQB", "CiQB"] {
            assert_eq!(
                whole.contains(part),
                first.to_string().contains(part),
                "{p:?} {part}"
            );
        }
        let result = w.sent().last().unwrap().to_string();
        assert!(
            result.contains("call_0") && result.contains("$4,800.00"),
            "{result}"
        );

        w.hear(answer(p, "", &[
            ("create_table", json!({"name": "Twice", "rows": [["Channel", "Sales"], ["Online", "=2*Revenue::B2"]], "header_row": true})),
            ("format_table", json!({"table": "Twice", "color": "Teal"})),
        ]));
        assert!(w.at_work());
        w.hear(answer(p, "Done: **$9,600.00** for Online.", &[]));
        assert!(!w.at_work());
        assert_eq!(
            w.chat_lines(),
            [
                "> Make a table with twice the sales",
                "I’ll look at it first.",
                "- Read “Revenue”",
                "- Added the table “Twice”",
                "- Formatted “Twice”",
                "Done: **$9,600.00** for Online.",
            ]
        );
        let made = w.rt.state.project().tables.last().unwrap();
        assert_eq!((made.name.as_str(), made.tint), ("Twice", Tint::Teal));
        assert_eq!(w.rt.state.project().tables.len(), before + 1);
        // 2,000 fresh, 10,000 repeated and 500 written tokens, three times.
        let spent = w.rt.state.assistant.spent;
        let cost = if p == Provider::Gemini {
            3.0 * 0.0075
        } else {
            3.0 * 0.01
        };
        assert!((spent - cost).abs() < 1e-9, "{p:?} {spent}");

        assert_eq!(
            w.rt.state.history.agent_title(false).unwrap(),
            "Undo Changes by Assistant"
        );
        w.rt.update(|s, tx| s.undo(false, tx));
        assert_eq!(w.rt.state.project().tables.len(), before);
        w.rt.update(|s, tx| s.undo(true, tx));
        assert_eq!(w.rt.state.project().tables.last().unwrap().tint, Tint::Teal);
    }
}

#[test]
fn what_someone_does_meanwhile_stays_a_step_of_its_own() {
    let mut w = talking(Provider::Claude);
    let write = |text: &str| {
        (
            "write_cells",
            json!({"table": "Revenue", "start": "A2", "rows": [[text]]}),
        )
    };
    w.say_to_assistant("Rename it");
    w.hear(answer(Provider::Claude, "", &[write("One")]));
    w.rt.update(|s, _| {
        s.project_mut().tables[1].name = "Mine".into();
        s.record();
    });
    w.hear(answer(
        Provider::Claude,
        "",
        &[write("Two"), write("Three")],
    ));
    w.hear(answer(Provider::Claude, "Done.", &[]));
    let state = |w: &Window| {
        let p = w.rt.state.project();
        (
            p.results.display(0, Pos::new(0, 1)).to_string(),
            p.tables[1].name.clone(),
        )
    };
    assert_eq!(state(&w), ("Three".into(), "Mine".into()));
    for left in [("One", "Mine"), ("One", "Summary"), ("Online", "Summary")] {
        w.rt.update(|s, tx| s.undo(false, tx));
        assert_eq!(state(&w), (left.0.into(), left.1.into()));
    }
}

#[test]
fn a_failed_tool_is_told_and_does_not_end_the_request() {
    let mut w = talking(Provider::OpenAI);
    w.say_to_assistant("Delete the third table");
    w.hear(answer(
        Provider::OpenAI,
        "",
        &[
            ("delete_objects", json!({"objects": ["Third"]})),
            ("no_such_tool", json!({})),
        ],
    ));
    let last = w
        .sent()
        .iter()
        .rev()
        .take(2)
        .map(Json::to_string)
        .collect::<String>();
    assert!(
        last.contains("There is no object") && last.contains("There is no tool"),
        "{last}"
    );
    assert_eq!(w.chat_lines()[1..], ["x Deleted objects", "x no such tool"]);
    assert!(w.at_work());
    w.hear(answer(Provider::OpenAI, "There is no third table.", &[]));
    assert!(!w.at_work() && !w.rt.state.history.can_undo());
}

#[test]
fn options_become_buttons_and_the_choice_goes_back() {
    let options = json!({"question": "Which chart?", "options": [
        {"title": "Column chart of Sales", "detail": "Compares the channels."}, {"title": "Donut of Sales"}]});
    for p in Provider::ALL {
        let mut w = talking(p);
        w.say_to_assistant("Suggest a chart");
        w.hear(answer(
            p,
            "",
            &[
                ("suggest", options.clone()),
                ("read_table", json!({"table": "Revenue"})),
            ],
        ));
        assert!(!w.at_work());
        w.rt.click("assistant-option-1-1");
        w.rt.frame(0.1);
        assert!(w.at_work());
        // Every call has its answer, also the one that came to nothing.
        let sent = w
            .sent()
            .iter()
            .skip(2)
            .map(Json::to_string)
            .collect::<String>();
        assert!(sent.contains("The person chose: Donut of Sales"), "{sent}");
        assert!(sent.contains("call_0") && sent.contains("call_1"));
        assert_eq!(w.chat_lines().last().unwrap(), "? Which chart? Some(1)");
        w.hear(answer(p, "Here it is.", &[]));
        // Words instead of a choice are an answer as well.
        w.say_to_assistant("Suggest another");
        w.hear(answer(p, "", &[("suggest", options.clone())]));
        w.say_to_assistant("A map of the world");
        let last = w.sent().last().unwrap().to_string();
        assert!(last.contains("They wrote: A map of the world"), "{last}");
    }
}

#[test]
fn stopping_answers_every_open_call_and_the_conversation_goes_on() {
    for p in Provider::ALL {
        let mut w = talking(p);
        w.say_to_assistant("What is the GDP of France?");
        let calls = [
            ("read_table", json!({"table": "Revenue"})),
            ("country_data", json!({"search": "gdp"})),
            ("app_help", json!({"question": "zoom"})),
        ];
        w.hear(answer(p, "", &calls));
        assert_eq!(w.chat_lines().last().unwrap(), "- Asking the World Bank");
        w.rt.click("assistant-stop");
        w.rt.frame(0.1);
        assert!(!w.at_work());
        let sent = w
            .sent()
            .iter()
            .skip(2)
            .map(Json::to_string)
            .collect::<String>();
        assert_eq!(sent.matches("The person stopped you.").count(), 2, "{sent}");
        for i in 0..3 {
            assert!(sent.contains(&format!("call_{i}")));
        }
        // What was found too late changes nothing.
        w.rt.update(|s, tx| s.assistant_found(1, Err("late".into()), tx));
        w.say_to_assistant("Never mind");
        assert!(w.at_work() && w.sent().last().unwrap().to_string().contains("Never mind"));
    }
}

#[test]
fn trouble_is_shown_and_can_be_tried_again_without_asking_twice() {
    let mut w = talking(Provider::OpenAI);
    w.say_to_assistant("Sum it up");
    w.rt.update(|s, tx| s.assistant_answered(1, Err("Couldn’t reach OpenAI.".into()), tx));
    w.rt.frame(0.1);
    assert_eq!(w.chat_lines(), ["> Sum it up", "! Couldn’t reach OpenAI."]);
    w.rt.click("assistant-again");
    w.rt.frame(0.1);
    assert!(w.at_work());
    assert_eq!((w.chat_lines().len(), w.sent().len()), (1, 1));
    // An answer that was cut off may end in the middle of a call, so none of it goes back.
    let mut cut = answer(
        Provider::OpenAI,
        "It is",
        &[("read_table", json!({"table": "Revenue"}))],
    );
    cut["status"] = json!("incomplete");
    w.hear(cut);
    assert!(!w.at_work());
    assert_eq!(w.sent().len(), 1);
    assert!(w.chat_lines().last().unwrap().contains("cut off"));
}

#[test]
fn only_what_a_service_understands_is_sent() {
    for p in Provider::ALL {
        let tools = own_tools(p);
        let names: Vec<_> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert!(
            names.iter().all(|name| !name.contains("script")),
            "{names:?}"
        );
        assert_eq!(names.contains(&"research"), p != Provider::Gemini);
        let question = Question {
            model: p.models()[0].id,
            system: "",
            tools: &tools,
            talk: &[],
            searches: None,
        };
        let body = p.body(&question);
        let sent = body["tools"].as_array().unwrap();
        assert_eq!(sent.len(), names.len());
        for tool in sent {
            let schema = [&tool["parameters"], &tool["input_schema"]]
                .into_iter()
                .find(|s| s.is_object())
                .unwrap();
            assert_eq!(schema["type"], "object");
            for key in ["oneOf", "anyOf", "allOf", "enum", "not"] {
                assert!(schema.get(key).is_none(), "{tool}");
            }
        }
        if p == Provider::Gemini {
            let all = body["tools"].to_string();
            for key in [
                "oneOf",
                "exclusiveMinimum",
                "additionalProperties",
                "maxLength",
            ] {
                assert!(!all.contains(key), "{key}");
            }
        }
        // Nothing stays with the service, except where a research needs it for a while.
        assert_eq!(
            body.get("store"),
            (p != Provider::Claude).then_some(&json!(false))
        );
    }
}

#[test]
fn facts_become_a_table_with_their_sources_and_never_a_formula() {
    let mut w = talking(Provider::OpenAI);
    w.say_to_assistant("The highest mountains");
    let args = json!({"question": "The highest mountains", "columns": [], "table": "Peaks"});
    w.hear(answer(Provider::OpenAI, "", &[("research", args)]));
    let doubtful = Fact {
        value: json!(8516),
        note: Some("Not confirmed.".into()),
        doubtful: true,
    };
    let found = Found {
        title: "Found 7 of 8 values".into(),
        table: Some("Peaks".into()),
        columns: vec![
            ("Mountain".into(), Kind::Text),
            ("Height (m)".into(), Kind::Number),
            ("Ascents".into(), Kind::Percent),
            ("Prize".into(), Kind::Money("€".into())),
        ],
        rows: vec![
            vec![
                json!("=1+1").into(),
                json!(8849).into(),
                json!(12.5).into(),
                json!(1000).into(),
            ],
            vec![
                json!("1/2").into(),
                doubtful,
                json!(3).into(),
                Json::Null.into(),
            ],
        ],
        links: vec![Some("https://en.wikipedia.org/wiki/\"K2\"".into()), None],
        caption: "Researched today.".into(),
        about: "Where it comes from.".into(),
        reply: json!({"rows": 2}),
        canvas: None,
    };
    w.rt.update(|s, tx| s.assistant_found(1, Ok((found, provider::Usage::default())), tx));
    w.rt.frame(0.1);
    let p = w.rt.state.project();
    let i = p.tables.len() - 1;
    let t = &p.tables[i];
    let shown = |c: u32, r: u32| p.results.display(i, Pos::new(c, r)).to_string();
    let rows: Vec<Vec<_>> = (0..3)
        .map(|r| (0..5).map(|c| shown(c, r)).collect())
        .collect();
    assert_eq!(
        rows,
        [
            ["Mountain", "Height (m)", "Ascents", "Prize", "Source"],
            ["=1+1", "8,849", "12.5%", "€1,000", "en.wikipedia.org"],
            ["1/2", "8,516", "3.0%", "", ""],
        ]
    );
    let at = Pos::new(1, 2);
    assert_eq!(
        (t.sheet.style(at).color, t.sheet.note(at)),
        (Some(Tint::Orange), Some("Not confirmed."))
    );
    assert_eq!(t.sheet.style(Pos::new(1, 1)).format, Format::Number);
    assert_eq!(
        (t.show_caption, t.caption.as_str()),
        (true, "Researched today.")
    );
    assert_eq!(t.sheet.note(Pos::new(0, 0)), Some("Where it comes from."));
    assert!(t.sheet.style(Pos::new(0, 0)).bold);
    let told = w.sent().last().unwrap().to_string();
    assert!(told.contains("Peaks") && !told.contains("8849"), "{told}");
    assert_eq!(w.chat_lines()[1], "- Found 7 of 8 values");
    w.hear(answer(Provider::OpenAI, "Done.", &[]));
    w.rt.update(|s, tx| s.undo(false, tx));
    assert!(
        w.rt.state
            .project()
            .tables
            .iter()
            .all(|t| t.name != "Peaks")
    );
}

#[test]
fn the_field_sends_with_return_and_does_not_block_the_work() {
    let mut w = talking(Provider::Claude);
    w.rt.click("assistant-draft");
    w.keys("Hi");
    let mut line = rune::KeyEvent::from(Key::Enter);
    line.mods.shift = true;
    w.rt.key(line);
    w.keys("there");
    assert_eq!(w.rt.state.assistant.draft.text, "Hi\nthere");
    w.press(Key::Enter);
    assert_eq!(w.chat_lines(), ["> Hi\nthere"]);
    // The field still has the keyboard. That mustn’t keep the assistant from changing a cell.
    assert!(w.rt.state.assistant.draft.focused);
    w.hear(answer(
        Provider::Claude,
        "",
        &[(
            "write_cells",
            json!({"table": "Revenue", "start": "A2", "rows": [["Web"]]}),
        )],
    ));
    assert_eq!(
        w.chat_lines().last().unwrap(),
        "- Changed cells in “Revenue”"
    );
    w.keys("More");
    assert_eq!(w.rt.state.assistant.draft.text, "More");
    w.press(Key::Escape);
    assert!(!w.at_work());
}

#[test]
fn quick_actions_hand_over_what_is_no_command() {
    let mut w = talking(Provider::Claude);
    w.rt.update(|s, tx| s.toggle_assistant(tx));
    w.rt.frame(0.1);
    assert!(w.rt.find("assistant-draft").is_none());
    w.shortcut('k');
    w.keys("add a table of the top 100 gdp countries\n");
    assert_eq!(
        w.chat_lines(),
        ["> add a table of the top 100 gdp countries"]
    );
    assert!(w.at_work() && w.rt.find("assistant-draft").is_some());
    // A command stays what Return does.
    w.shortcut('k');
    w.keys("zoom in\n");
    assert!(w.rt.state.project().zoom > 1.0);
}

#[test]
fn without_a_key_the_question_waits_in_the_field() {
    let mut w = Window::open();
    w.rt.update(|s, tx| s.ask_assistant("Make a budget".into(), tx));
    w.rt.frame(0.1);
    assert!(w.rt.find("assistant-key").is_some() && w.rt.find("assistant-draft").is_none());
    assert!(!w.at_work() && w.sent().is_empty());
    w.rt.click("assistant-service-gemini");
    w.rt.frame(0.1);
    assert_eq!(
        w.rt.state.assistant.setup.as_ref().unwrap().provider,
        Provider::Gemini
    );
    w.rt.update(|s, tx| {
        s.assistant_connected(
            Provider::Gemini,
            Err("Google didn’t accept this key.".into()),
            tx,
        )
    });
    assert!(
        w.rt.state
            .assistant
            .setup
            .as_ref()
            .unwrap()
            .trouble
            .is_some()
    );
    w.rt.update(|s, tx| {
        s.assistant_connected(Provider::Gemini, Ok(service::Key::new("k".into())), tx)
    });
    w.rt.frame(0.1);
    assert_eq!(w.rt.state.assistant.draft.text, "Make a budget");
    let kept: Preferences = w.rt.state.settings.assistant();
    assert_eq!(kept.provider, Provider::Gemini);
}

#[test]
fn everything_in_the_panel_has_a_name_and_is_reached_by_the_keyboard() {
    let choice = json!({"question": "Which chart?", "options": [{"title": "Columns"}, {"title": "Donut", "detail": "Shares."}]});
    for state in ["key", "ideas", "answer", "choice", "trouble", "busy"] {
        let mut w = talking(Provider::Claude);
        let mut hear = |said: &str, calls: &[(&str, Json)]| {
            w.say_to_assistant("Hello");
            w.hear(answer(Provider::Claude, said, calls));
        };
        match state {
            "key" => w.rt.update(|s, tx| s.assistant_settings(tx)),
            "answer" => hear(
                "It is **$12,000**. See [the source](https://example.org).\n\n- One\n- Two",
                &[],
            ),
            "choice" => hear("", &[("suggest", choice.clone())]),
            "trouble" => {
                w.say_to_assistant("Hello");
                w.rt.update(|s, tx| {
                    s.assistant_answered(1, Err("Anthropic didn’t accept this key.".into()), tx)
                });
            }
            "busy" => w.say_to_assistant("Hello"),
            _ => {}
        }
        for _ in 0..3 {
            w.rt.frame(0.5);
        }
        let inside = |key: &Option<String>| {
            key.as_deref()
                .is_some_and(|key| key.starts_with("assistant"))
        };
        let issues = w.rt.a11y_audit_with(&rune::A11yAuditOptions::new());
        let issues: Vec<_> = issues
            .into_iter()
            .filter(|issue| inside(&issue.key) || issue.key.is_none())
            .collect();
        assert_eq!(issues, [], "{state}");
    }
}

#[test]
fn another_model_hears_the_conversation_in_plain_words() {
    let mut w = talking(Provider::OpenAI);
    w.say_to_assistant("Rename the first channel");
    let write = json!({"table": "Revenue", "start": "A2", "rows": [["Web"]]});
    w.hear(answer(Provider::OpenAI, "", &[("write_cells", write)]));
    w.hear(answer(Provider::OpenAI, "It is called Web now.", &[]));
    let lines = w.chat_lines();
    w.rt.update(|s, tx| {
        s.assistant_settings(tx);
        s.assistant_choose(Provider::Gemini, tx);
        s.assistant_connected(Provider::Gemini, Ok(service::Key::new("k".into())), tx);
    });
    assert_eq!(w.chat_lines(), lines);
    let text = |item: &Json| (item["type"].clone(), item["content"][0]["text"].clone());
    let sent: Vec<_> = w.sent().iter().map(text).collect();
    assert_eq!(
        sent,
        [
            (json!("user_input"), json!("Rename the first channel")),
            (json!("model_output"), json!("It is called Web now.")),
            (
                json!("model_output"),
                json!("[I did this: Changed cells in “Revenue”.]")
            ),
        ]
    );
    // What a model refuses is out of the conversation, with everything that came of it.
    w.say_to_assistant("Something bad");
    w.hear(answer(
        Provider::Gemini,
        "",
        &[("read_table", json!({"table": "Revenue"}))],
    ));
    let mut no = answer(Provider::Gemini, "", &[]);
    no["status"] = json!("failed");
    w.hear(no);
    assert_eq!(w.sent().len(), 3);
    assert!(
        w.chat_lines()
            .last()
            .unwrap()
            .starts_with("! Gemini doesn’t want to")
    );
}
