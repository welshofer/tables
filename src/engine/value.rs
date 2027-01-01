//! Cell values, what typed text means, and how values are written out.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::date;
use super::pattern::{self, Pattern};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    Div0,
    Value,
    Ref,
    Name,
    Num,
    NA,
    Circular,
    Parse,
    Array,
    Limit,
    Callback,
    Spill,
}

impl ErrorKind {
    pub const ALL: [Self; 8] = [
        Self::Div0,
        Self::Value,
        Self::Ref,
        Self::Name,
        Self::Num,
        Self::NA,
        Self::Circular,
        Self::Parse,
    ];

    pub fn text(self) -> &'static str {
        match self {
            Self::Div0 => "#DIV/0!",
            Self::Value => "#VALUE!",
            Self::Ref => "#REF!",
            Self::Name => "#NAME?",
            Self::Num => "#NUM!",
            Self::NA => "#N/A",
            Self::Circular => "#CIRC!",
            Self::Parse => "#ERROR!",
            Self::Array => "#VALUE!",
            Self::Limit => "#NUM!",
            Self::Callback => "#VALUE!",
            Self::Spill => "#SPILL!",
        }
    }

    pub fn explain(self) -> &'static str {
        match self {
            Self::Div0 => "This formula divides by zero.",
            Self::Value => "A value in this formula is the wrong type.",
            Self::Ref => "This formula refers to a cell that no longer exists.",
            Self::Name => "This formula uses a name Tables doesn’t know.",
            Self::Num => "This formula’s result isn’t a valid number.",
            Self::NA => "No match was found.",
            Self::Circular => "This formula refers to itself.",
            Self::Parse => "This formula isn’t complete.",
            Self::Array => "This result needs several cells.",
            Self::Limit => "This formula needs too much calculation.",
            Self::Callback => "This callback can’t use a named range with this function.",
            Self::Spill => "This result needs more room.",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Empty,
    Num(f64),
    Text(Arc<str>),
    Bool(bool),
    Err(ErrorKind),
    /// Numbers drawn as a small line.
    Spark(Arc<[f64]>),
}

impl Value {
    pub fn text(s: impl Into<Arc<str>>) -> Self {
        Self::Text(s.into())
    }

    pub fn num(n: f64) -> Self {
        if n.is_finite() {
            Self::Num(n)
        } else {
            Self::Err(ErrorKind::Num)
        }
    }

    pub fn as_num(&self) -> Result<f64, ErrorKind> {
        match self {
            Self::Empty => Ok(0.0),
            Self::Num(n) => Ok(*n),
            Self::Bool(b) => Ok(f64::from(u8::from(*b))),
            Self::Err(e) => Err(*e),
            Self::Text(s) => match parse_literal(s).0 {
                Self::Num(n) => Ok(n),
                _ => Err(ErrorKind::Value),
            },
            Self::Spark(_) => Err(ErrorKind::Value),
        }
    }

    pub fn as_bool(&self) -> Result<bool, ErrorKind> {
        match self {
            Self::Empty => Ok(false),
            Self::Num(n) => Ok(*n != 0.0),
            Self::Bool(b) => Ok(*b),
            Self::Err(e) => Err(*e),
            Self::Text(s) if s.eq_ignore_ascii_case("true") => Ok(true),
            Self::Text(s) if s.eq_ignore_ascii_case("false") => Ok(false),
            Self::Text(_) | Self::Spark(_) => Err(ErrorKind::Value),
        }
    }

    pub fn as_text(&self) -> Result<Arc<str>, ErrorKind> {
        match self {
            Self::Empty => Ok("".into()),
            Self::Num(n) => Ok(general(*n, 15).into()),
            Self::Bool(b) => Ok(if *b { "TRUE" } else { "FALSE" }.into()),
            Self::Text(s) => Ok(s.clone()),
            Self::Spark(ns) => Ok(blocks(ns).into()),
            Self::Err(e) => Err(*e),
        }
    }

    /// Spreadsheet order: numbers, then text (ignoring case), then booleans. An empty cell
    /// compares as the other side's zero.
    pub fn compare(&self, other: &Self) -> Ordering {
        let rank = |v: &Self| match v {
            Self::Num(_) => 0,
            Self::Text(_) => 1,
            Self::Bool(_) => 2,
            Self::Spark(_) => 3,
            Self::Err(_) => 4,
            Self::Empty => 5,
        };
        match (self, other) {
            (Self::Num(a), Self::Num(b)) => {
                // 0.1 + 0.2 equals 0.3 to someone reading a table.
                if (a - b).abs() <= a.abs().max(b.abs()) * 1e-15 {
                    Ordering::Equal
                } else {
                    a.total_cmp(b)
                }
            }
            (Self::Text(a), Self::Text(b)) => a.to_lowercase().cmp(&b.to_lowercase()),
            (Self::Bool(a), Self::Bool(b)) => a.cmp(b),
            (Self::Empty, Self::Empty) => Ordering::Equal,
            (Self::Empty, Self::Num(_)) => Self::Num(0.0).compare(other),
            (Self::Empty, Self::Text(_)) => Self::text("").compare(other),
            (Self::Empty, Self::Bool(_)) => Self::Bool(false).compare(other),
            (_, Self::Empty) => other.compare(self).reverse(),
            _ => rank(self).cmp(&rank(other)),
        }
    }
}

/// How a number is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Format {
    #[default]
    Auto,
    Number,
    Currency,
    Percent,
    Date,
    Text,
    /// As a pattern of its own says.
    Custom(Pattern),
    /// True and false as a box to click.
    Checkbox,
    /// A number from 0 to 5 as stars.
    Rating,
    /// Text chosen from a list, one choice a line.
    Menu(Pattern),
}

impl Format {
    /// The common format this is a variety of.
    pub fn kind(self) -> Self {
        match self {
            Self::Custom(pattern) => pattern.kind(),
            format => format,
        }
    }

    pub(crate) fn is_general(self) -> bool {
        matches!(self, Self::Custom(p) if p.text().eq_ignore_ascii_case("General"))
    }

    /// The sign or letters of its currency, or nothing.
    pub fn currency(self) -> String {
        match self {
            Self::Currency => "$".into(),
            Self::Custom(own) if self.kind() == Self::Currency => {
                let (before, after) = own.around();
                (before + &after).trim().into()
            }
            _ => String::new(),
        }
    }
}

/// Escape strings that would otherwise change type when read back as cell input.
pub fn literal_text(s: &str) -> String {
    if s.starts_with(['=', '\''])
        || mixed_fraction(s).is_some()
        || !matches!(parse_literal(s).0, Value::Text(_))
    {
        format!("'{s}")
    } else {
        s.to_string()
    }
}

/// What to type so that a cell shows exactly this. 007 becomes text.
pub fn as_shown(text: &str) -> String {
    let (value, format) = parse_literal(text);
    let same = !text.starts_with(['=', '\''])
        && mixed_fraction(text).is_none()
        && display(&value, format, None) == text;
    if same {
        text.into()
    } else {
        format!("'{text}")
    }
}

/// What a cell holds while someone edits it: what was typed, but `Jan 5, 2026`, `7:08 PM` and `12%`
/// where only their number is there, as in cells from Google Sheets.
pub fn editable(input: &str, format: Format) -> Cow<'_, str> {
    let (Value::Num(n), Format::Auto) = parse_literal(input) else {
        return input.into();
    };
    let text = match format {
        Format::Percent => Some(format!("{}%", general(n * 100.0, 15))),
        Format::Date => date::typed(n, ""),
        Format::Custom(own) if own.kind() == Format::Percent => {
            Some(format!("{}%", general(n * 100.0, 15)))
        }
        Format::Custom(own) if own.kind() == Format::Date => date::typed(n, own.text()),
        _ => None,
    };
    // Less than half a second is left out, and stays as long as nobody changes the text.
    let same = |text: &String| match parse_literal(text).0 {
        Value::Num(back) => (back - n).abs() < 6e-6,
        _ => false,
    };
    text.filter(same).map_or(input.into(), Cow::Owned)
}

/// What typed text means: `$1,200` is a number shown as currency, `12%` is 0.12 as a percentage.
pub fn parse_literal(input: &str) -> (Value, Format) {
    let s = input.trim();
    if s.is_empty() {
        return (
            if input.is_empty() {
                Value::Empty
            } else {
                Value::text(input)
            },
            Format::Auto,
        );
    }
    if let Some(text) = input.strip_prefix('\'') {
        return (Value::text(text), Format::Auto);
    }
    if s.eq_ignore_ascii_case("true") || s.eq_ignore_ascii_case("false") {
        return (Value::Bool(s.eq_ignore_ascii_case("true")), Format::Auto);
    }
    let (neg, rest) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let (currency, rest) = match rest.strip_prefix('$') {
        Some(rest) => (true, rest),
        None => (false, rest),
    };
    let (neg, rest) = match rest.strip_prefix('-') {
        Some(rest) if currency && !neg => (true, rest),
        _ => (neg, rest),
    };
    let (percent, digits) = match rest.strip_suffix('%') {
        Some(d) if !currency => (true, d.trim_end()),
        _ => (false, rest),
    };
    if let Some(n) = parse_number(digits) {
        let n = if neg { -n } else { n };
        let n = if percent { n / 100.0 } else { n };
        let format = match (currency, percent) {
            (true, _) => Format::Currency,
            (_, true) => Format::Percent,
            _ if digits.contains(',') => Format::Number,
            _ => Format::Auto,
        };
        return (Value::Num(n), format);
    }
    if let Some(serial) = date::parse(s) {
        return (Value::Num(serial), Format::Date);
    }
    if s.starts_with(|c: char| c.is_ascii_digit())
        && let Some((time, own)) = date::clock(s)
    {
        return (Value::Num(time), Format::Custom(Pattern::new(own)));
    }
    if let Some((day, time)) = date::timestamp(s) {
        return (Value::Num(day + time), Format::Date);
    }
    // `€1,200`, `-£5` or `12.50 €`.
    let signs = "€£¥₹₩₽₺₪₫₴₦₱฿";
    let ahead = rest.chars().next().filter(|c| signs.contains(*c));
    let behind = rest.chars().next_back().filter(|c| signs.contains(*c));
    if let Some(sign) = ahead.or(behind)
        && let Some(n) = parse_number(rest.trim_matches(sign).trim())
        && rest.matches(sign).count() == 1
    {
        let cents = if "¥₩₫".contains(sign) { "" } else { ".00" };
        let own = match ahead {
            Some(_) => format!("\"{sign}\"#,##0{cents}"),
            None => format!("#,##0{cents} \"{sign}\""),
        };
        let n = if neg { -n } else { n };
        return (Value::Num(n), Format::Custom(Pattern::new(&own)));
    }
    (Value::text(input), Format::Auto)
}

/// Only new entries are recognized, so old text keeps its type when recalculated.
pub(crate) fn mixed_fraction(s: &str) -> Option<(f64, Format)> {
    if s.contains(['\n', '\r']) {
        return None;
    }
    let s = s.trim();
    let (neg, s) = s
        .strip_prefix('-')
        .map_or((false, s.strip_prefix('+').unwrap_or(s)), |s| (true, s));
    let (whole, part) = s.split_once([' ', '\t'])?;
    let (over, under) = part.trim().split_once('/')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if ![whole, over, under].into_iter().all(digits) {
        return None;
    }
    let [whole, over, below] = [whole, over, under].map(|s| s.parse::<f64>().ok());
    let (whole, over, below) = (whole?, over?, below?);
    let n = whole + over / below;
    if below <= 0.0 || over >= below || ![whole, over, below, n].into_iter().all(f64::is_finite) {
        return None;
    }
    let marks = "?".repeat(under.len().clamp(1, 3));
    Some((
        if neg { -n } else { n },
        Format::Custom(Pattern::new(&format!("# {marks}/{marks}"))),
    ))
}

/// A plain or comma-grouped decimal. `1,2` and `inf` are not numbers.
fn parse_number(s: &str) -> Option<f64> {
    if !s.starts_with(|c: char| c.is_ascii_digit() || c == '.')
        || !s
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b',' | b'e' | b'E' | b'+' | b'-'))
    {
        return None;
    }
    let n: f64 = if s.contains(',') {
        let whole = s.split('.').next()?;
        let mut groups = whole.split(',');
        let first = groups.next()?;
        if first.is_empty() || first.len() > 3 || groups.any(|g| g.len() != 3) {
            return None;
        }
        s.replace(',', "").parse().ok()?
    } else {
        s.parse().ok()?
    };
    n.is_finite().then_some(n)
}

/// The shortest reading of `n` in at most `digits` significant digits, hiding binary rounding
/// noise such as `0.30000000000000004`. Cell readings keep whole numbers through 16 digits.
pub fn general(n: f64, digits: usize) -> String {
    if n == 0.0 {
        return "0".into();
    }
    if digits >= 10 && n.fract() == 0.0 && n.abs() < 1e16 {
        return format!("{n:.0}");
    }
    let exp = n.abs().log10().floor() as i32;
    if !(-7..15).contains(&exp) {
        return scientific(n, digits);
    }

    let places = (digits as i32 - 1 - exp).clamp(0, 15) as usize;
    let s = format!("{n:.places$}");
    let s = if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.')
    } else {
        &s
    };
    if s == "-0" { "0".into() } else { s.into() }
}

/// The same compact exponent reading for a cell or chart.
pub fn scientific(n: f64, digits: usize) -> String {
    let s = format!("{n:.*e}", digits.clamp(1, 6) - 1);
    let (mantissa, exp) = s.split_once('e').unwrap_or((&s, "0"));
    let mantissa = if mantissa.contains('.') {
        mantissa.trim_end_matches('0').trim_end_matches('.')
    } else {
        mantissa
    };
    format!("{mantissa}E{exp}")
}

/// `n` with exactly `places` decimals and thousands separators. Halves round away from zero, as
/// spreadsheets do.
pub fn grouped(n: f64, places: usize) -> String {
    let s = format!("{:.places$}", round_half_up(n, places as i32).abs());
    let (whole, frac) = s.split_once('.').unwrap_or((&s, ""));
    let mut out = String::with_capacity(s.len() + whole.len() / 3 + 1);
    if n < 0.0 && s.bytes().any(|b| matches!(b, b'1'..=b'9')) {
        out.push('-');
    }
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if !frac.is_empty() {
        out.push('.');
        out.push_str(frac);
    }
    out
}

/// Rounds halves away from zero at `places` decimals, treating `1.005` as the decimal it was
/// typed as rather than the binary fraction just below it.
pub fn round_half_up(n: f64, places: i32) -> f64 {
    let scale = 10f64.powi(places.abs());
    let scaled = if places >= 0 { n * scale } else { n / scale };
    if !scaled.is_finite() || scaled.abs() >= 1e15 {
        return n;
    }
    let nudged = scaled + scaled.signum() * scaled.abs().max(1.0) * 1e-15 * 2.0;
    let r = nudged.round();
    if places >= 0 { r / scale } else { r * scale }
}

/// How high each number is between the lowest, 0, and the highest, 1. Equal numbers are halfway.
pub fn heights(ns: &[f64]) -> Vec<f64> {
    let lo = ns.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = ns.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    // Halved, since the distance between two numbers can be more than a number holds.
    let span = hi / 2.0 - lo / 2.0;
    ns.iter()
        .map(|n| {
            if span > 0.0 {
                (n / 2.0 - lo / 2.0) / span
            } else {
                0.5
            }
        })
        .collect()
}

/// A line of numbers where only text can go, such as a CSV file: `▁▃█`.
fn blocks(ns: &[f64]) -> String {
    const BLOCKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    (heights(ns).into_iter())
        .map(|h| BLOCKS[(h * 7.0).round() as usize])
        .collect()
}

/// The value as its cell shows it.
pub fn display(v: &Value, format: Format, decimals: Option<u8>) -> String {
    let n = match v {
        Value::Empty => return String::new(),
        Value::Num(n) => *n,
        Value::Text(s) => return s.to_string(),
        Value::Bool(b) => return if *b { "TRUE" } else { "FALSE" }.into(),
        Value::Err(e) => return e.text().into(),
        Value::Spark(ns) => return blocks(ns),
    };
    let places = |default: usize| decimals.map_or(default, usize::from);
    match format {
        Format::Auto | Format::Text | Format::Checkbox | Format::Rating | Format::Menu(_) => {
            match decimals {
                Some(d) => {
                    let s = grouped(n, usize::from(d));
                    s.replace(',', "")
                }
                None => general(n, 10),
            }
        }
        // Typed `1,234.5` keeps its own decimals until the user picks a number of places.
        Format::Number => match decimals {
            Some(d) => grouped(n, usize::from(d)),
            None => {
                let g = general(n, 12);
                if g.contains('E') {
                    g
                } else {
                    grouped(n, g.split_once('.').map_or(0, |(_, f)| f.len().min(6)))
                }
            }
        },
        Format::Currency => {
            let s = grouped(n, places(2));
            match s.strip_prefix('-') {
                Some(s) => format!("-${s}"),
                None => format!("${s}"),
            }
        }
        Format::Percent => {
            let p = n * 100.0;
            match decimals {
                Some(d) => format!("{}%", grouped(p, usize::from(d))),
                None => {
                    let r = round_half_up(p, 2);
                    format!("{}%", general(r, 12))
                }
            }
        }
        Format::Date => date::display(n).unwrap_or_else(|| general(n, 10)),
        Format::Custom(own) => {
            let own = decimals.map_or(own, |places| own.with_decimals(places));
            pattern::text(n, own.text())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Calc, Pos, Sheet};

    #[test]
    fn scientific_and_fraction_input_is_numeric_without_changing_dates() {
        let at = Pos::new(0, 0);
        let mut sheet = Sheet::default();
        let mut calc = Calc::default();
        for (typed, expected) in [
            ("1 3/4", 1.75),
            ("-1 3/4", -1.75),
            ("-0 1/2", -0.5),
            ("+2 1/16", 2.0625),
            ("2 0/8", 2.0),
            ("1.5E3", 1500.0),
        ] {
            sheet.enter(at, typed);
            calc.run(&sheet, 0.0);
            assert_eq!(calc.value(at), Value::Num(expected), "{typed}");
        }
        for typed in [
            "3/4", "1 3/0", "1 4/3", "1 -3/4", "1 3/4/5", "1.5 3/4", "1\n3/4",
        ] {
            sheet.enter(at, typed);
            calc.run(&sheet, 0.0);
            assert_eq!(calc.value(at), Value::text(typed), "{typed}");
        }
        assert_eq!(parse_literal("'1 3/4").0, Value::text("1 3/4"));
        assert_eq!(parse_literal("1 3/4").0, Value::text("1 3/4"));
        assert_eq!(literal_text("1 3/4"), "'1 3/4");
        assert_eq!(as_shown("1 3/4"), "'1 3/4");
    }

    #[test]
    fn times_are_read_as_they_are_typed_and_other_text_is_left_alone() {
        let shown = |s: &str| {
            let (value, format) = parse_literal(s);
            (
                matches!(value, Value::Num(_)),
                display(&value, format, None),
            )
        };
        for (typed, text) in [
            ("9:30 AM", "9:30 AM"),
            ("9:30pm", "9:30 PM"),
            ("9 p.m.", "9:00 PM"),
            ("12:00 AM", "12:00 AM"),
            ("9:05", "9:05"),
            ("09:30", "09:30"),
            ("21:30:15", "21:30:15"),
            ("26:05", "26:05"),
            ("100:00:09", "100:00:09"),
            ("1/5/2026 7:08 PM", "Jan 5, 2026 7:08 PM"),
            ("Jan 5, 2026 19:08", "Jan 5, 2026 7:08 PM"),
        ] {
            assert_eq!(shown(typed), (true, text.into()), "{typed}");
        }
        for text in [
            "1:2",
            "9:60",
            "26:60",
            "13:00 PM",
            "0:30 AM",
            "9:30 XM",
            "9:30:15:20",
            ":30",
            "9:",
            "5 m",
            "AM",
            "7 to 9 AM",
            "Room 9:30",
            "1/5/2026 noon",
            "12345:00",
        ] {
            assert_eq!(shown(text), (false, text.into()));
        }
    }

    #[test]
    fn a_number_is_edited_as_the_date_time_or_percentage_it_stands_for() {
        let own = |pattern| Format::Custom(Pattern::new(pattern));
        for (input, format, text) in [
            ("46027", Format::Date, "Jan 5, 2026"),
            ("46027.5", own("m/d/yyyy"), "Jan 5, 2026 12:00 PM"),
            ("0.797222222222222", own("h:mm am/pm"), "7:08 PM"),
            ("0.797222222222222", own("hh:mm"), "19:08"),
            ("0.797337962962963", own("hh:mm:ss"), "19:08:10"),
            ("1.08680555555556", own("[h]:mm"), "26:05"),
            ("0", own("h:mm"), "0:00"),
            ("0.125", Format::Percent, "12.5%"),
            ("0.07", own("0.0%"), "7%"),
            // What someone typed stays, and so does what has no such name.
            ("1/5/2026", Format::Date, "1/5/2026"),
            ("-3", Format::Date, "Dec 27, 1899"),
            ("46027", Format::Number, "46027"),
            ("=A1", Format::Date, "=A1"),
            ("soon", Format::Date, "soon"),
        ] {
            assert_eq!(editable(input, format), text, "{input}");
        }
    }
}
