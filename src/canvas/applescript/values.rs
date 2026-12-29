//! What cells hold, as AppleScript knows it.

use super::{Failure, Result, number};
use crate::canvas::agent;
use crate::engine::{Format, Value, date};
use serde_json::{Value as Json, json};

/// AppleScript counts the seconds of a date from the first of January 1904.
const FIRST_DAY: f64 = 1_462.0;
const DAY: i64 = 86_400;

pub(super) fn missing() -> Json {
    json!({"type": "msng"})
}

pub(super) fn told(value: &Value, format: Format) -> Json {
    match value {
        Value::Empty => missing(),
        Value::Num(n) if format.kind() == Format::Date && has_day(*n, format) => {
            json!({"ldt ": ((n - FIRST_DAY) * DAY as f64).round() as i64})
        }
        value => agent::plain(value, format),
    }
}

/// Lengths of time and times of day are no dates. They are text, such as 26:05:00.
fn has_day(serial: f64, format: Format) -> bool {
    let shown = match format {
        Format::Custom(own) => own.text(),
        _ => "",
    };
    !date::elapsed(shown) && !(serial.floor() == 0.0 && date::hours_only(shown))
}

/// What a script puts into a cell, as someone would type it.
pub(super) fn given(value: &Json) -> Result<Json> {
    if let Some(seconds) = value.get("ldt ").and_then(Json::as_i64) {
        let day = seconds.div_euclid(DAY) as f64 + FIRST_DAY;
        let day = date::pattern(day, "yyyy-mm-dd").ok_or("Use a date from the year 1 to 9999.")?;
        return Ok(match seconds.rem_euclid(DAY) {
            0 => json!(day),
            s => json!(format!(
                "{day} {:02}:{:02}:{:02}",
                s / 3600,
                s / 60 % 60,
                s % 60
            )),
        });
    }
    if value.is_null() || *value == missing() {
        return Ok(json!(""));
    }
    match value.is_string() || value.is_number() || value.is_boolean() {
        true => Ok(value.clone()),
        false => Err(Failure::new(
            number::WRONG_TYPE,
            "A cell holds text, a number, a date, true or false.",
        )),
    }
}
