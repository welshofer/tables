//! AppleScript, with a dictionary like the one of Apple Numbers: assets/Tables.sdef. What a script
//! sends comes as JSON from macos-auth/src/applescript.m and is answered on the next turn of the
//! loop. Changes go through the tools that agents have, or do the same as those, so they keep to
//! the same rules, and each is one step to undo. macOS asks which apps may send anything, so what
//! agents may do on this Mac doesn't matter here.

mod changes;
mod compare;
mod export;
mod finder;
mod making;
mod properties;
mod scripts;
mod setting;
mod values;

use super::{Canvas, locks};
use crate::mcp;
use finder::{Finder, Found, ITEM};
use rune::{AppHandle, Tx};
pub(super) use scripts::Asked;
use serde::Deserialize;
use serde_json::{Map, Value as Json, json};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, mpsc};
use tables_macos_auth::applescript as native;

/// Who made a change, for the footer, for Undo and for the list of changes.
pub(super) const WHO: &str = "AppleScript";

/// The events it takes, by class and ID. The dictionary has them all, apart from the first three,
/// which AppleScript knows by itself.
pub(super) const EVENTS: [&str; 17] = [
    GET,
    SET,
    PRINT,
    COUNT,
    EXISTS,
    MAKE,
    DELETE,
    REMOVE,
    CLEAR,
    SORT,
    ROW_ABOVE,
    ROW_BELOW,
    COLUMN_BEFORE,
    COLUMN_AFTER,
    EXPORT,
    DO_JAVASCRIPT,
    RUN_SAVED_SCRIPT,
];
const GET: &str = "coregetd";
const SET: &str = "coresetd";
const PRINT: &str = "aevtpdoc";
const COUNT: &str = "corecnte";
const EXISTS: &str = "coredoex";
const MAKE: &str = "corecrel";
const DELETE: &str = "coredelo";
const REMOVE: &str = "NmTbDLT ";
const CLEAR: &str = "NmTbCLR ";
const SORT: &str = "NmTbSORT";
const ROW_ABOVE: &str = "NMTbARab";
const ROW_BELOW: &str = "NMTbARaf";
const COLUMN_BEFORE: &str = "NMTbACbf";
const COLUMN_AFTER: &str = "NMTbACaf";
const EXPORT: &str = "Nmstexpo";
const DO_JAVASCRIPT: &str = "TbCvDoJS";
const RUN_SAVED_SCRIPT: &str = "TbCvRunS";

/// The numbers that AppleScript has for what goes wrong.
mod number {
    pub const CANCELED: i32 = -128;
    pub const NO_SUCH_FILE: i32 = -43;
    /// Something is in use. It can work a moment later.
    pub const BUSY: i32 = -47;
    pub const NO_PERMISSION: i32 = -54;
    pub const WRONG_TYPE: i32 = -1700;
    pub const NOT_UNDERSTOOD: i32 = -1708;
    pub const PARAMETER_MISSING: i32 = -1715;
    pub const NO_SUCH_INDEX: i32 = -1719;
    pub const NO_SUCH_OBJECT: i32 = -1728;
    pub const FAILED: i32 = -10_000;
    /// It is locked, follows another table, or can only be read.
    pub const NOT_ALLOWED: i32 = -10_006;
}

/// Why something can’t be done.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Failure {
    pub(super) number: i32,
    pub(super) message: String,
}

impl Failure {
    fn new(number: i32, message: impl Into<String>) -> Self {
        let message = message.into();
        Self { number, message }
    }

    fn missing(message: impl Into<String>) -> Self {
        Self::new(number::NO_SUCH_OBJECT, message)
    }
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        let number = match message == locks::LOCKED {
            true => number::NOT_ALLOWED,
            false => number::FAILED,
        };
        Self { number, message }
    }
}

impl From<&str> for Failure {
    fn from(message: &str) -> Self {
        message.to_owned().into()
    }
}

type Result<T> = std::result::Result<T, Failure>;

/// What a script gets back, if there is anything to say.
pub(super) type Answer = Result<Option<Json>>;

#[derive(Deserialize)]
struct Event {
    event: String,
    given: Map<String, Json>,
}

impl Event {
    /// What it is about.
    fn direct(&self) -> &Json {
        self.get("----")
    }

    fn get(&self, key: &str) -> &Json {
        self.given.get(key).unwrap_or(&Json::Null)
    }

    fn finder<'a>(&self, s: &'a Canvas) -> Finder<'a> {
        let ignored = self.get("cons").as_array();
        let ignores = |list: &Vec<Json>| list.iter().any(|what| word(what) == "case");
        let case = ignored.is_some_and(|list| !ignores(list));
        Finder { s, case }
    }
}

/// The four letters that stand for a word of the dictionary, or nothing for other values.
fn word(value: &Json) -> &str {
    let words = ["type", "enum", "abso"].map(|kind| value.get(kind).and_then(Json::as_str));
    words.into_iter().flatten().next().unwrap_or_default()
}

/// Takes events for as long as the app runs.
pub(super) fn listen(app: AppHandle<Canvas>) {
    native::listen(&EVENTS, move |event, question| {
        let (send, reply) = mpsc::channel();
        let turn = Arc::new(AtomicBool::new(false));
        let (event, begun) = (event.to_owned(), turn.clone());
        app.update_if(move |s, tx| mcp::take(&begun) && take(s, &event, send, tx));
        std::thread::spawn(move || {
            let answer = mcp::wait(&reply, &turn, mcp::ANSWER).unwrap_or_else(|begun| match begun {
                false => Err(Failure::new(
                    number::BUSY,
                    "Tables Canvas is busy, perhaps with a dialog open. Nothing was changed. Try \
                     again later.",
                )),
                // Whoever asks decides how long a script may take.
                true => reply.recv().unwrap_or_else(|_| Err("It was interrupted.".into())),
            });
            question.answer(&reply_to(answer).to_string());
        });
    });
}

/// The parts of a reply, by the names that Apple events have for them.
fn reply_to(answer: Answer) -> Json {
    match answer {
        Ok(None) => json!({}),
        Ok(Some(value)) => json!({"----": value}),
        Err(Failure { number, message }) => json!({"errn": number, "errs": message}),
    }
}

/// Does what an event asks for and sends the answer, or leaves that to a script that has to run
/// first. Says whether something may look different now.
pub(super) fn take(s: &mut Canvas, event: &str, answer: mpsc::Sender<Answer>, tx: &mut Tx) -> bool {
    if s.excel.pending() || s.notices.awaiting_calculation() {
        let busy = Failure::new(number::BUSY, "Finish opening the workbook and try again.");
        let _ = answer.send(Err(busy));
        return false;
    }
    s.lay_out_early();
    for p in &mut s.projects {
        p.ensure_calculated();
    }
    let event: Event = match serde_json::from_str(event) {
        Ok(event) => event,
        Err(_) => {
            answer.send(Err("That couldn’t be understood.".into())).ok();
            return false;
        }
    };
    let result = match event.event.as_str() {
        GET => get(s, &event).map(Some),
        COUNT => count(s, &event).map(Some),
        EXISTS => exists(s, &event).map(Some),
        DO_JAVASCRIPT | RUN_SAVED_SCRIPT => match scripts::run(s, &event, answer.clone(), tx) {
            Ok(()) => return true,
            Err(why) => Err(why),
        },
        EXPORT => export::export(s, &event, tx),
        // AppKit would leave this without an answer, and the script waiting.
        PRINT => Err("Scripts can’t print. Export a PDF file instead.".into()),
        _ => {
            s.hold_rows(tx);
            changes::change(s, &event, tx)
        }
    };
    answer.send(result).ok();
    ![GET, COUNT, EXISTS].contains(&event.event.as_str())
}

fn get(s: &Canvas, event: &Event) -> Result<Json> {
    let finder = event.finder(s);
    Ok(finder.told(&finder.find(event.direct(), None)?))
}

fn count(s: &Canvas, event: &Event) -> Result<Json> {
    let finder = event.finder(s);
    let found = finder.find(event.direct(), None)?;
    let class = word(event.get("kocl"));
    let things = match (class, found) {
        (ITEM, Found::List(all)) => return Ok(json!(all.len())),
        (ITEM | "", found) => return Ok(json!(found.len())),
        (_, found) => found.things()?,
    };
    // “count (value of every cell of row 1)” asks for the values, one for each cell.
    if things.first().is_some_and(|of| properties::has(*of, class)) {
        return Ok(json!(things.len()));
    }
    let counts = things.into_iter().map(|of| finder.count(of, class));
    Ok(json!(counts.sum::<Result<usize>>()?))
}

fn exists(s: &Canvas, event: &Event) -> Result<Json> {
    match event.finder(s).find(event.direct(), None) {
        Ok(found) => Ok(json!(found.len() > 0)),
        Err(e) if [number::NO_SUCH_OBJECT, number::NO_SUCH_INDEX].contains(&e.number) => {
            Ok(json!(false))
        }
        Err(e) => Err(e),
    }
}
