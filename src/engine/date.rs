//! Dates as spreadsheet serial numbers: whole days since 30 December 1899, time as the fraction.

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const MONTHS_LONG: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// Serial of the Unix epoch.
pub const UNIX_EPOCH: f64 = 25_569.0;

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's `days_from_civil`).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The serial of a date. Months and days past their end roll over, as `DATE` allows.
pub fn serial(y: i64, m: i64, d: i64) -> f64 {
    let y = y + (m - 1).div_euclid(12);
    let m = (m - 1).rem_euclid(12) + 1;
    (days_from_civil(y, m, 1) + d - 1) as f64 + UNIX_EPOCH
}

/// `(year, month, day)` of a serial, or `None` outside years 1 to 9999.
pub fn civil(serial: f64) -> Option<(i64, i64, i64)> {
    if !(-693_593.0..2_958_466.0).contains(&serial) {
        return None;
    }
    let z = serial.floor() as i64 - UNIX_EPOCH as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    Some((yoe + era * 400 + i64::from(m <= 2), m, d))
}

pub fn days_in_month(y: i64, m: i64) -> i64 {
    (serial(y, m + 1, 1) - serial(y, m, 1)) as i64
}

/// 0 is Sunday.
pub fn weekday(serial: f64) -> i64 {
    (serial.floor() as i64 - 1).rem_euclid(7)
}

pub fn month_name(m: i64) -> &'static str {
    MONTHS[(m - 1) as usize]
}

fn valid(y: i64, m: i64, d: i64) -> Option<f64> {
    ((1..=9999).contains(&y) && (1..=12).contains(&m) && d >= 1 && d <= days_in_month(y, m))
        .then(|| serial(y, m, d))
}

/// Reads `2026-12-21`, `12/21/2026`, `12/21/26`, `Dec 21, 2026`, and `21 Dec 2026`.
pub fn parse(s: &str) -> Option<f64> {
    let num = |p: &str| {
        (!p.is_empty() && p.len() <= 4 && p.bytes().all(|b| b.is_ascii_digit()))
            .then(|| p.parse::<i64>().ok())?
    };
    let split =
        |sep: char| -> Option<[&str; 3]> { s.split(sep).collect::<Vec<_>>().try_into().ok() };
    if let Some([y, m, d]) = split('-')
        && y.len() == 4
    {
        return valid(num(y)?, num(m)?, num(d)?);
    }
    if let Some([m, d, y]) = split('/') {
        let year = match y.len() {
            4 => num(y)?,
            2 => num(y).map(|y| if y < 50 { 2000 + y } else { 1900 + y })?,
            _ => return None,
        };
        return valid(year, num(m)?, num(d)?);
    }
    let words: [&str; 3] = s
        .split([' ', ','])
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .try_into()
        .ok()?;
    let month = |w: &str| {
        (0..12)
            .find(|&i| w.eq_ignore_ascii_case(MONTHS[i]) || w.eq_ignore_ascii_case(MONTHS_LONG[i]))
            .map(|i| i as i64 + 1)
    };
    if words[2].len() != 4 {
        return None;
    }
    let y = num(words[2])?;
    match (month(words[0]), month(words[1])) {
        (Some(m), None) => valid(y, m, num(words[1])?),
        (None, Some(m)) => valid(y, m, num(words[0])?),
        _ => None,
    }
}

/// `9:30`, `9:30 PM` or `21:30:15.5` as a share of a day.
pub fn time(text: &str) -> Option<f64> {
    let text = text.trim().to_ascii_uppercase();
    let half = text.strip_suffix("AM").map(|s| (s, 0.0));
    let half = half.or_else(|| text.strip_suffix("PM").map(|s| (s, 12.0)));
    let clock = half.map_or(&*text, |(s, _)| s).trim_end();
    let mut parts = clock.split(':').enumerate().map(|(i, p)| {
        // Only seconds have decimals.
        let (whole, part) = p.split_once('.').filter(|_| i == 2).unwrap_or((p, "0"));
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        (whole.len() <= 2 && digits(whole) && digits(part)).then(|| p.parse::<f64>().ok())?
    });
    let (mut h, m, s) = (
        parts.next()??,
        parts.next()??,
        parts.next().unwrap_or(Some(0.0))?,
    );
    if parts.next().is_some() || m >= 60.0 || s >= 60.0 || h >= 24.0 {
        return None;
    }
    if let Some((_, later)) = half {
        if !(1.0..=12.0).contains(&h) {
            return None;
        }
        h = h % 12.0 + later;
    }
    Some((h * 3600.0 + m * 60.0 + s) / 86_400.0)
}

/// A date, a time, or both with a space between them.
pub fn moment(text: &str) -> Option<(f64, f64)> {
    let text = text.trim();
    if let Some(day) = parse(text) {
        return Some((day, 0.0));
    }
    if let Some(time) = time(text) {
        return Some((0.0, time));
    }
    timestamp(text)
}

pub(crate) fn timestamp(text: &str) -> Option<(f64, f64)> {
    let text = text.trim();
    // The time begins at the last space before its first colon.
    let (day, clock) = text.split_at(text[..text.find(':')?].rfind(' ')?);
    Some((parse(day.trim())?, time(clock)?))
}

/// A time as someone types it, with the pattern that shows it that way: `9:30 AM`, `21:30` or, for
/// a length of time, `26:05`. 1:2 is no time.
pub fn clock(text: &str) -> Option<(f64, &'static str)> {
    let text = &text.replace(".m.", "m");
    let digits = text.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let (half, digits) = (digits.len() < text.len(), digits.trim_end());
    let parts: Vec<&str> = digits.split(':').collect();
    let whole = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if parts[0].is_empty()
        || !parts.iter().all(|s| whole(s))
        || !parts[1..].iter().all(|s| s.len() == 2)
    {
        return None;
    }
    let long = parts.len() == 3;
    if half {
        let minutes = if parts.len() == 1 { ":00" } else { "" };
        let time = time(&format!("{digits}{minutes}{}", &text[digits.len()..]))?;
        return Some((time, if long { "h:mm:ss am/pm" } else { "h:mm am/pm" }));
    }
    if !(2..=3).contains(&parts.len()) || parts[0].len() > 4 {
        return None;
    }
    let n = |i: usize| parts.get(i).map_or(Some(0), |s| s.parse::<i64>().ok());
    let (h, m, s) = (n(0)?, n(1)?, n(2)?);
    let pattern = match (h > 23, parts[0].len() > 1, long) {
        (true, _, false) => "[h]:mm",
        (true, _, true) => "[h]:mm:ss",
        (_, true, false) => "hh:mm",
        (_, true, true) => "hh:mm:ss",
        (_, _, false) => "h:mm",
        (_, _, true) => "h:mm:ss",
    };
    (m < 60 && s < 60).then(|| ((h * 3600 + m * 60 + s) as f64 / 86_400.0, pattern))
}

/// Whether a pattern is about hours, minutes or seconds and not about a day.
pub fn hours_only(pat: &str) -> bool {
    let parts = parts(super::pattern::meaningful_section(pat));
    let has = |codes: &str| {
        let code = |p: &Part| match p {
            Part::Code(c, _) | Part::Whole(c, _) => codes.contains(*c),
            _ => false,
        };
        parts.iter().any(code)
    };
    !has("dy") && (has("hs") || parts.iter().any(|p| matches!(p, Part::Whole(..))))
}

/// How many months go by until a pattern that shows no day shows something else: one, or twelve
/// if it is only the year.
pub fn months_apart(pat: &str) -> Option<i64> {
    let parts = parts(super::pattern::meaningful_section(pat));
    let has = |codes: &str| {
        let code =
            |p: &Part| matches!(p, Part::Code(c, _) | Part::Whole(c, _) if codes.contains(*c));
        parts.iter().any(code)
    };
    match (has("m"), has("y")) {
        _ if has("dhs") => None,
        (true, _) => Some(1),
        (false, true) => Some(12),
        _ => None,
    }
}

/// Whether a pattern shows a length of time, such as `[h]:mm`.
pub fn elapsed(pat: &str) -> bool {
    parts(super::pattern::meaningful_section(pat))
        .iter()
        .any(|p| matches!(p, Part::Whole(..)))
}

/// What to type for a serial that is shown with a pattern: `Jan 5, 2026`, `7:08 PM` or both.
pub fn typed(serial: f64, pat: &str) -> Option<String> {
    let parts = parts(super::pattern::meaningful_section(pat));
    let has = |want: fn(&Part) -> bool| parts.iter().any(want);
    let (time, whole) = (seconds(serial), elapsed(pat));
    let hours = has(|p| matches!(p, Part::Code('h', _)));
    let day = if whole || (serial < 1.0 && hours_only(pat)) {
        ""
    } else {
        "mmm d, yyyy"
    };
    let half = if whole || (hours && !has(|p| matches!(p, Part::Half(_)))) {
        ""
    } else {
        " am/pm"
    };
    let clock = match (time, time % 60) {
        (0, _) if !day.is_empty() => String::new(),
        (_, rest) => {
            let (hour, seconds) = (
                if whole { "[h]" } else { "h" },
                if rest == 0 { "" } else { ":ss" },
            );
            format!("{hour}:mm{seconds}{half}")
        }
    };
    (serial >= 0.0 || !day.is_empty()).then(|| pattern(serial, format!("{day} {clock}").trim()))?
}

/// The day, the seconds since midnight, and what is left of the next one in tenths, hundredths
/// and so on. A hair before midnight belongs to the day after.
fn split(serial: f64, places: u32) -> (f64, i64, i64) {
    let unit = 10i64.pow(places);
    let units = (serial.rem_euclid(1.0) * 86_400.0 * unit as f64).round() as i64;
    match units == 86_400 * unit {
        true => (serial.floor() + 1.0, 0, 0),
        false => (serial.floor(), units / unit, units % unit),
    }
}

/// Seconds since midnight. A time such as 2:30 PM can lie a hair before its second.
fn seconds(serial: f64) -> i64 {
    ((serial.rem_euclid(1.0) * 86_400.0 + 1e-3).floor() as i64).min(86_399)
}

/// `Dec 21, 2026`, with the time when the serial has one.
pub fn display(serial: f64) -> Option<String> {
    let time = if seconds(serial) < 60 {
        ""
    } else {
        " h:mm am/pm"
    };
    pattern(serial, &format!("mmm d, yyyy{time}"))
}

enum Part {
    /// So many of a letter: `yyyy`.
    Code(char, usize),
    /// `[h]`: all hours, not only those of the last day.
    Whole(char, usize),
    /// `.00` behind the seconds.
    Fraction(usize),
    /// `AM/PM`, or `A/P` for only the first letter.
    Half(bool),
    Text(char),
}

fn parts(pat: &str) -> Vec<Part> {
    let mut out = Vec::new();
    let mut rest = pat;
    while let Some(c) = rest.chars().next() {
        let lower = c.to_ascii_lowercase();
        let run = rest
            .chars()
            .take_while(|x| x.eq_ignore_ascii_case(&c))
            .count();
        let starts = |word: &str| {
            rest.get(..word.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(word))
        };
        let inside = rest
            .strip_prefix('[')
            .and_then(|s| s.split_once(']'))
            .map(|(code, _)| code);
        let whole = inside.filter(|code| {
            ["h", "hh", "m", "mm", "s", "ss"].contains(&&*code.to_ascii_lowercase())
        });
        let len = if c == ';' {
            // What follows is for text.
            break;
        } else if let Some(code) = whole {
            out.push(Part::Whole(
                code.as_bytes()[0].to_ascii_lowercase().into(),
                code.len(),
            ));
            code.len() + 2
        } else if let Some(code) = inside {
            // `[$-409]` is a country and `[Red]` a color.
            code.len() + 2
        } else if let Some((text, _)) = rest.strip_prefix('"').and_then(|s| s.split_once('"')) {
            out.extend(text.chars().map(Part::Text));
            text.len() + 2
        } else if let Some(next) = rest.strip_prefix('\\').and_then(|s| s.chars().next()) {
            out.push(Part::Text(next));
            1 + next.len_utf8()
        } else if starts("am/pm") || starts("a/p") {
            out.push(Part::Half(starts("a/p")));
            if starts("a/p") { 3 } else { 5 }
        } else if "ymdhs".contains(lower) {
            out.push(Part::Code(lower, run));
            run
        } else if starts(".0")
            && matches!(out.last(), Some(Part::Code('s', _) | Part::Whole('s', _)))
        {
            let zeros = rest[1..].bytes().take_while(|b| *b == b'0').count();
            out.push(Part::Fraction(zeros.min(6)));
            1 + zeros
        } else {
            out.push(Part::Text(c));
            c.len_utf8()
        };
        rest = &rest[len..];
    }
    out
}

/// Formats with a `TEXT` pattern of dates and times: `yyyy`, `mmmm`, `mmm`, `m`, `dddd`, `ddd`,
/// `d`, `h`, `m` beside hours or seconds, `s`, `AM/PM` and `[h]`. Twice a letter pads with a zero.
pub fn pattern(serial: f64, pat: &str) -> Option<String> {
    if serial < 0.0 && elapsed(pat) {
        // Less than nothing: the same length of time with a minus, unless it rounds to nothing.
        let text = pattern(-serial, pat)?;
        let some = text.bytes().any(|b| matches!(b, b'1'..=b'9'));
        return Some(if some { format!("-{text}") } else { text });
    }
    let parts = parts(pat);
    let places = parts.iter().find_map(|p| match p {
        Part::Fraction(places) => Some(*places),
        _ => None,
    });
    let (serial, time, left) = match places {
        Some(places) => split(serial, places as u32),
        None => (serial, seconds(serial), 0),
    };
    let (y, m, d) = civil(serial)?;
    let half = parts.iter().any(|p| matches!(p, Part::Half(_)));
    let code = |i: Option<usize>, want: char| {
        let mut near = i.into_iter().filter_map(|i| parts.get(i));
        near.any(|p| matches!(p, Part::Code(c, _) | Part::Whole(c, _) if *c == want))
    };
    // The nearest code on either side tells minutes from months.
    let is_code = |p: &Part| matches!(p, Part::Code(..) | Part::Whole(..));
    let minutes = |i: usize| {
        let next = parts[i + 1..].iter().position(is_code).map(|n| i + 1 + n);
        code(parts[..i].iter().rposition(is_code), 'h') || code(next, 's')
    };
    let mut out = String::new();
    for (i, part) in parts.iter().enumerate() {
        let padded = |v: i64, n: usize| {
            if n == 1 {
                v.to_string()
            } else {
                format!("{v:02}")
            }
        };
        out += &match *part {
            Part::Text(c) => c.into(),
            Part::Fraction(places) => format!(".{left:0places$}"),
            Part::Half(short) => {
                let name = if time < 43_200 { "AM" } else { "PM" };
                name[..if short { 1 } else { 2 }].into()
            }
            Part::Whole(c, n) => {
                let all = serial.floor() as i64 * 86_400 + time;
                let unit = [('h', 3600), ('m', 60)].iter().find(|(code, _)| *code == c);
                padded(all / unit.map_or(1, |(_, seconds)| *seconds), n)
            }
            Part::Code('h', n) if half => padded((time / 3600 + 11) % 12 + 1, n),
            Part::Code('h', n) => padded(time / 3600, n),
            Part::Code('s', n) => padded(time % 60, n),
            Part::Code('m', n) if n < 3 && minutes(i) => padded(time / 60 % 60, n),
            Part::Code('m', n @ 1..=2) => padded(m, n),
            Part::Code('m', 3) => month_name(m).into(),
            Part::Code('m', _) => MONTHS_LONG[(m - 1) as usize].into(),
            Part::Code('y', 1..=2) => format!("{:02}", y.rem_euclid(100)),
            Part::Code('y', _) => format!("{y:04}"),
            Part::Code(_, n @ 1..=2) => padded(d, n),
            Part::Code(_, 3) => DAYS[weekday(serial) as usize][..3].into(),
            Part::Code(..) => DAYS[weekday(serial) as usize].into(),
        };
    }
    Some(out)
}
