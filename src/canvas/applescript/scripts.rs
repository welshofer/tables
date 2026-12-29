//! The app's own JavaScript, run from AppleScript. It takes its time in the background, and the
//! event is answered when it is done.

use super::finder::{Finder, Found, SCRIPT, Thing};
use super::{Answer, DO_JAVASCRIPT, Event, Failure, Result, WHO, changes, number, values};
use crate::canvas::{Canvas, scripts::Editor};
use rune::Tx;
use serde_json::{Value as Json, json};
use std::sync::mpsc::Sender;
use uuid::Uuid;

/// An event that waits for a script.
pub(in crate::canvas) struct Asked {
    answer: Sender<Answer>,
    /// Whether it asks what the script comes to, and not just what it prints.
    pub(in crate::canvas) result: bool,
}

pub(super) fn run(
    s: &mut Canvas,
    event: &Event,
    answer: Sender<Answer>,
    tx: &mut Tx,
) -> Result<()> {
    if s.scripts.running() || s.scripts.choice {
        return Err(Failure::new(
            number::BUSY,
            "Another script is running, or waits for Keep Changes or Undo Changes. Finish that \
             one first.",
        ));
    }
    changes::free(s, s.current, tx)?;
    let finder = event.finder(s);
    let args = arguments(finder.told(&finder.find(event.get("args"), None)?))?;
    let script = finder.find(event.direct(), None)?;
    let source = event.event == DO_JAVASCRIPT;
    if source {
        let Found::Data(Json::String(source)) = script else {
            let message = "Give the JavaScript as text.";
            return Err(Failure::new(number::WRONG_TYPE, message));
        };
        s.scripts.editor = Some(Editor::new(Uuid::new_v4(), WHO, &source));
    } else {
        let id = s.scripts.saved[saved(&finder, script)?].id;
        s.edit_script(id, tx);
    }
    s.scripts.agent_run = true;
    s.scripts.asked = Some(Asked {
        answer,
        result: source,
    });
    s.run_script_with_args(args, tx);
    if !s.scripts.running() {
        (s.scripts.asked, s.scripts.agent_run) = (None, false);
        return Err("The script couldn’t begin.".into());
    }
    s.scripts.agent_client = Some(WHO.into());
    Ok(())
}

/// What a script gets as `args`, which are always text.
fn arguments(given: Json) -> Result<Vec<String>> {
    let given = match given {
        Json::Array(given) => given,
        Json::Null => vec![],
        one => vec![one],
    };
    let args = given.into_iter().map(|arg| match arg {
        Json::String(text) => Ok(text),
        Json::Number(_) | Json::Bool(_) => Ok(arg.to_string()),
        _ => Err(Failure::new(
            number::WRONG_TYPE,
            "Give the arguments as text.",
        )),
    });
    args.collect()
}

/// The place in the list of a script, which is named or is the script itself.
fn saved(finder: &Finder, mut script: Found) -> Result<usize> {
    if let Found::Data(Json::String(name)) = &script {
        let named = json!({"want": {"type": SCRIPT}, "form": {"enum": "name"}, "seld": name});
        script = finder.find(&json!({"obj ": named}), None)?;
    }
    match script {
        Found::Thing(Thing::Script(k)) => Ok(k),
        _ => Err(Failure::missing("Give the name of a saved script.")),
    }
}

impl Asked {
    /// Answers with what the script comes to, or else with what it printed.
    pub(in crate::canvas) fn finish(
        self,
        result: &std::result::Result<Option<String>, (u32, String)>,
        printed: &str,
        undone: bool,
    ) {
        let answer = match result {
            Ok(Some(value)) => Ok(serde_json::from_str(value).ok().map(value_of)),
            Ok(None) => {
                let printed = printed.strip_suffix('\n').unwrap_or(printed);
                Ok((!printed.is_empty()).then(|| json!(printed)))
            }
            Err((_, why)) if why == STOPPED => return self.stopped(),
            Err((line, why)) => {
                let place = match line {
                    0 => String::new(),
                    line => format!(" in line {line}"),
                };
                let why = why.trim_end_matches('.');
                let undone = if undone {
                    " Its changes were undone."
                } else {
                    ""
                };
                Err(format!("The script stopped{place}: {why}.{undone}").into())
            }
        };
        self.answer.send(answer).ok();
    }

    /// Someone stopped it in the app.
    pub(in crate::canvas) fn stopped(self) {
        let stopped = Failure::new(number::CANCELED, STOPPED);
        self.answer.send(Err(stopped)).ok();
    }
}

/// What the app says about a script that someone stops.
const STOPPED: &str = "The script was stopped.";

/// JavaScript's objects are records, and what is nothing there is a missing value.
fn value_of(value: Json) -> Json {
    match value {
        Json::Null => values::missing(),
        Json::Array(items) => items.into_iter().map(value_of).collect(),
        Json::Object(fields) => {
            let fields = fields
                .into_iter()
                .flat_map(|(key, value)| [json!(key), value_of(value)]);
            match fields.collect::<Vec<_>>() {
                fields if fields.is_empty() => json!({"reco": {}}),
                fields => json!({"reco": {"usrf": fields}}),
            }
        }
        value => value,
    }
}
