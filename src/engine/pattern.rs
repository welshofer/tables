//! The patterns that `TEXT`, and cells with a format of their own, write numbers by: `0.00`, `#,##0`, `$`, `%`, `0.0E+00`, `(000) 000-0000`,
//! `# ?/?`, up to three of them for positive, negative and zero, and those for dates and times.

use std::cell::RefCell;
use std::collections::HashSet;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::date;
use super::value::{Format, Value, display, grouped, round_half_up};

/// A cell's own pattern. A canvas uses only a handful, so each is kept until the app quits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Pattern(&'static str);

impl Pattern {
    pub fn new(pat: &str) -> Self {
        thread_local!(static KNOWN: RefCell<HashSet<&'static str>> = RefCell::default());
        KNOWN.with_borrow_mut(|known| {
            let kept = known.get(pat).copied().unwrap_or_else(|| {
                let kept: &'static str = Box::leak(pat.into());
                known.insert(kept);
                kept
            });
            Self(kept)
        })
    }

    pub fn text(self) -> &'static str {
        self.0
    }

    pub fn fraction(self) -> bool {
        let first = signs(sections(self.0)[0]);
        first
            .windows(2)
            .any(|pair| place(&pair[0]) && pair[1] == ('/', false))
    }

    pub fn scientific(self) -> bool {
        signs(sections(self.0)[0])
            .windows(2)
            .any(|pair| matches!(pair, [('E' | 'e', false), ('+' | '-', false)]))
    }

    /// The common format that this one is a variety of.
    pub fn kind(self) -> Format {
        let first = signs(meaningful_section(self.0));
        let has = |signs: &str| first.iter().any(|&(c, plain)| !plain && signs.contains(c));
        // "CHF " or " kr".
        let named = |(before, after): &(String, String)| {
            let code = [before.trim(), after.trim()].concat();
            let letters = code.bytes().all(|b| b.is_ascii_uppercase());
            (code.len() == 3 && letters) || ["kr", "zł", "Kč", "Ft", "R"].contains(&&*code)
        };
        let money = |c: char| {
            "$\u{a2}\u{a3}\u{a4}\u{a5}\u{e3f}".contains(c) || ('\u{20a0}'..='\u{20cf}').contains(&c)
        };
        if dated(&first) {
            Format::Date
        } else if has("%") {
            Format::Percent
        } else if first.iter().any(|s| money(s.0)) || named(&self.around()) {
            Format::Currency
        } else {
            Format::Number
        }
    }

    /// What it writes before and after a number.
    pub fn around(self) -> (String, String) {
        let first = signs(sections(self.0)[0]);
        let digit = |&(c, plain): &Sign| !plain && "0#?.,".contains(c);
        let start = first.iter().position(digit).unwrap_or(first.len());
        let end = first.iter().rposition(digit).map_or(start, |i| i + 1);
        let shown = |signs: &[Sign]| signs.iter().map(|s| s.0).collect::<String>();
        (shown(&first[..start]), shown(&first[end..]))
    }

    /// The same with this many decimals. A date has none.
    pub fn with_decimals(self, places: u8) -> Self {
        if self.0.eq_ignore_ascii_case("General") {
            return Self::new("0").with_decimals(places);
        }
        if self.kind() == Format::Date
            || self.fraction()
            || super::numeral::Numeral::parse(self.0).is_some()
        {
            return self;
        }
        let zeros = "0".repeat(places.into());
        let mut out = String::new();
        let mut quoted = false;
        let mut chars = self.0.chars().peekable();
        // Whether this section still waits for its decimals.
        let mut waits = true;
        while let Some(c) = chars.next() {
            out.push(c);
            match c {
                '"' => quoted = !quoted,
                _ if quoted => {}
                '\\' | '_' | '*' => out.extend(chars.next()),
                '[' => out.extend(chars.by_ref().take_while(|c| *c != ']').chain([']'])),
                ';' => waits = true,
                '.' if waits && !chars.peek().is_some_and(|c| "0#?".contains(*c)) => {}
                '0' | '#' | '?' | '.' if waits => {
                    let whole = |c: &char| "0#?,".contains(*c);
                    // A comma at the end of the digits scales them and stays behind the decimals.
                    let mut commas = 0;
                    if c == '.' {
                        // .00 has no place before its decimals.
                        out.pop();
                        out.extend((places == 0).then_some('0'));
                    } else {
                        while let Some(c) = chars.next_if(whole) {
                            commas = if c == ',' { commas + 1 } else { 0 };
                            out.push(c);
                        }
                        out.truncate(out.len() - commas);
                    }
                    if c == '.' || chars.next_if_eq(&'.').is_some() {
                        while chars.next_if(|c| "0#?".contains(*c)).is_some() {}
                    }
                    if places > 0 {
                        out.push('.');
                        out.push_str(&zeros);
                    }
                    out.extend(std::iter::repeat_n(',', commas));
                    waits = false;
                }
                _ => {}
            }
        }
        Self::new(&out)
    }

    pub fn with_grouping(self, on: bool) -> Self {
        let mut out = String::new();
        let (mut quoted, mut waits) = (false, true);
        let mut chars = self.0.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '"' => {
                    quoted = !quoted;
                    out.push(c);
                }
                '\\' | '_' | '*' if !quoted => {
                    out.push(c);
                    out.extend(chars.next());
                }
                '[' if !quoted => {
                    out.push(c);
                    out.extend(chars.by_ref().take_while(|c| *c != ']').chain([']']));
                }
                ';' if !quoted => {
                    waits = true;
                    out.push(c);
                }
                '0' | '#' | '?' if !quoted && waits => {
                    let mut whole = c.to_string();
                    while let Some(c) = chars.next_if(|c| "0#?,".contains(*c)) {
                        whole.push(c);
                    }
                    let commas = whole.chars().rev().take_while(|c| *c == ',').count();
                    whole.truncate(whole.len() - commas);
                    let whole = whole.replace(',', "");
                    let whole = whole.trim_start_matches('#');
                    if on {
                        out.push_str("#,##");
                    }
                    out.push_str(if whole.is_empty() { "#" } else { whole });
                    out.extend(std::iter::repeat_n(',', commas));
                    waits = false;
                }
                _ => out.push(c),
            }
        }
        Self::new(&out)
    }
}

impl Serialize for Pattern {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(self.0)
    }
}

impl<'de> Deserialize<'de> for Pattern {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        String::deserialize(from).map(|s| Self::new(&s))
    }
}

/// A sign of the pattern, and whether it stands for itself.
type Sign = (char, bool);

/// The patterns between semicolons as they were written.
fn sections(pat: &str) -> Vec<&str> {
    let (mut out, mut from) = (Vec::new(), 0);
    let (mut quoted, mut inside, mut skip) = (false, false, false);
    for (i, c) in pat.char_indices() {
        match c {
            _ if skip => skip = false,
            '"' if !inside => quoted = !quoted,
            _ if quoted => {}
            '[' | ']' => inside = c == '[',
            _ if inside => {}
            '\\' | '_' | '*' => skip = true,
            ';' => {
                out.push(&pat[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    out.push(&pat[from..]);
    out
}

/// The section that supplies the format kind when an earlier section shows nothing.
pub(crate) fn meaningful_section(pat: &str) -> &str {
    sections(pat)
        .into_iter()
        .find(|section| !signs(section).is_empty())
        .unwrap_or("")
}

/// One section without quotes, backslashes and brackets.
fn signs(section: &str) -> Vec<Sign> {
    let mut out = Vec::new();
    let mut quoted = false;
    let mut chars = section.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => quoted = !quoted,
            _ if quoted => out.push((c, true)),
            '\\' => out.extend(chars.next().map(|c| (c, true))),
            // `[$€-407]` is a currency with its country, `[Red]` a color.
            '[' => {
                let inside: String = chars.by_ref().take_while(|c| *c != ']').collect();
                let time = inside.chars().all(|c| "hmsHMS".contains(c));
                let currency = inside
                    .strip_prefix('$')
                    .map(|s| s.split('-').next().unwrap_or(s));
                match currency {
                    Some(currency) => out.extend(currency.chars().map(|c| (c, true))),
                    None if time => out.extend(inside.chars().map(|c| (c, false))),
                    None => {}
                }
            }
            // A space as wide as the next sign, or a sign that fills up the cell.
            '_' => out.extend(chars.next().map(|_| (' ', true))),
            '*' => _ = chars.next(),
            _ => out.push((c, false)),
        }
    }
    out
}

/// Whether a number meets the condition a section starts with, like `[<100]0.0`, if it has one.
fn meets(n: f64, section: &str) -> Option<bool> {
    let (inside, rest) = section.strip_prefix('[')?.split_once(']')?;
    let digits = inside.trim_start_matches(['<', '>', '=']);
    let Ok(than) = digits.trim().parse::<f64>() else {
        return meets(n, rest);
    };
    Some(match inside.strip_suffix(digits)? {
        "<" => n < than,
        "<=" => n <= than,
        ">" => n > than,
        ">=" => n >= than,
        "=" => n == than,
        "<>" => n != than,
        _ => return meets(n, rest),
    })
}

/// The section for a number. Without conditions they are for positive, negative and zero, and the
/// last one takes the rest.
fn choose(n: f64, all: &[&str]) -> Option<usize> {
    let last = all.len().min(3) - 1;
    (0..=last).find(|&i| match meets(n, all[i]) {
        Some(met) => met,
        None if i == last => true,
        None if i == 0 => n > 0.0 || (n == 0.0 && last == 1),
        None => n < 0.0,
    })
}

pub(crate) fn zero_section(pat: &str) -> &str {
    let all = sections(pat);
    choose(0.0, &all).map_or("", |i| all[i])
}

fn place(&(c, itself): &Sign) -> bool {
    !itself && matches!(c, '0' | '#' | '?')
}

/// Whether this is about dates and times. Their only digits are parts of a second, as in `ss.00`.
fn dated(signs: &[Sign]) -> bool {
    let code = |s: &Sign, codes: &str| !s.1 && codes.contains(s.0);
    let second = |i: usize| i > 0 && code(&signs[i - 1], "sS");
    let point = (0..signs.len()).find(|&i| signs[i] == ('.', false) && second(i));
    let whole = &signs[..point.unwrap_or(signs.len())];
    signs.iter().any(|s| code(s, "ymdhsYMDHS")) && !whole.iter().any(place)
}

fn shown(signs: &[Sign]) -> String {
    signs.iter().map(|s| s.0).collect()
}

/// Checks a pattern before it is used by the custom-format editor.
pub fn check(pat: &str) -> Result<(), &'static str> {
    if pat.trim().is_empty() {
        return Err("Enter a number format.");
    }
    if pat.chars().count() > 512 {
        return Err("Use 512 characters or fewer.");
    }
    if super::numeral::Numeral::parse(pat).is_some() {
        return Err("Choose Numeral System for bases.");
    }
    let (mut quoted, mut bracket, mut escaped) = (false, false, false);
    for c in pat.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        if c == '"' && !bracket {
            quoted = !quoted;
            continue;
        }
        if quoted {
            continue;
        }
        match c {
            '\\' | '_' | '*' if !bracket => escaped = true,
            '[' if !bracket => bracket = true,
            '[' => return Err("Remove the extra square bracket."),
            ']' if bracket => bracket = false,
            ']' => return Err("Remove the extra square bracket."),
            _ => {}
        }
    }
    if quoted {
        return Err("Close the quotation marks.");
    }
    if bracket {
        return Err("Close the square brackets.");
    }
    if escaped {
        return Err("Add a character after the escape.");
    }
    let all = sections(pat);
    if all.len() > 4 {
        return Err("Use at most four sections.");
    }
    for section in &all {
        let code = signs(section);
        if let Some(at) = code
            .windows(2)
            .position(|p| place(&p[0]) && p[1] == ('/', false))
        {
            if !code
                .get(at + 2)
                .is_some_and(|s| place(s) || s.0.is_ascii_digit())
            {
                return Err("Add a denominator after the slash.");
            }
            let below: String = code[at + 2..]
                .iter()
                .take_while(|s| !s.1 && s.0.is_ascii_digit())
                .map(|s| s.0)
                .collect();
            if !below.is_empty()
                && below
                    .parse::<f64>()
                    .is_ok_and(|n| n <= 0.0 || !n.is_finite())
            {
                return Err("Use a denominator above zero.");
            }
        }
        if let Some(at) = code
            .windows(2)
            .position(|p| matches!(p, [('E' | 'e', false), ('+' | '-', false)]))
            && !code.get(at + 2).is_some_and(place)
        {
            return Err("Add digits after E.");
        }
    }
    let data = all.iter().any(|section| {
        let code = signs(section);
        code.iter().any(place) || dated(&code) || code.contains(&('@', false))
    });
    if !data
        && !pat.contains('"')
        && !pat.to_lowercase().contains("general")
        && !all.iter().all(|section| section.is_empty())
    {
        return Err("Add a number or date placeholder.");
    }
    Ok(())
}

pub fn text(n: f64, pat: &str) -> String {
    if let Some(numeral) = super::numeral::Numeral::parse(pat) {
        return numeral.show(n);
    }
    let plain = |n| display(&Value::Num(n), Format::Auto, None);
    let all = sections(pat);
    let Some(i) = choose(n, &all) else {
        return plain(n);
    };
    let section = all[i];
    if section.is_empty() && all.len() > 1 {
        return String::new();
    }
    // A section only negative numbers get says so by itself.
    let others = [0.0, n.abs()].map(|n| choose(n, &all));
    let n = if n < 0.0 && !others.contains(&Some(i)) {
        -n
    } else {
        n
    };
    let signs = signs(section);
    if dated(&signs) {
        return date::pattern(n, section).unwrap_or_else(|| plain(n));
    }
    if signs.iter().any(place) {
        return number(n, &signs);
    }
    let general = signs.windows(7).position(|word| {
        let mut both = word.iter().zip("general".chars());
        both.all(|(s, c)| !s.1 && s.0.eq_ignore_ascii_case(&c))
    });
    let itself = signs.iter().position(|s| *s == ('@', false));
    let minus = if n < 0.0 { "-" } else { "" };
    match general.map(|i| (i, i + 7)).or(itself.map(|i| (i, i + 1))) {
        Some((from, to)) => {
            let (before, after) = (shown(&signs[..from]), shown(&signs[to..]));
            format!("{minus}{before}{}{after}", plain(n.abs()))
        }
        // `[Red]` says nothing about the number, `""` hides it.
        None if signs.is_empty() && !section.contains('"') && meets(n, section).is_none() => {
            plain(n)
        }
        None => shown(&signs),
    }
}

/// Fills the digits of a number into the places a pattern has for them. What stands between them
/// stays.
fn number(n: f64, signs: &[Sign]) -> String {
    let slash = signs.iter().position(|s| *s == ('/', false));
    if let Some(slash) = slash.filter(|i| *i > 0 && place(&signs[i - 1])) {
        return fraction(n, signs, slash);
    }
    let power = signs
        .windows(2)
        .position(|w| matches!(w, [('E' | 'e', false), ('+' | '-', false)]));
    let (main, rest) = signs.split_at(power.unwrap_or(signs.len()));
    let point = main.iter().position(|s| *s == ('.', false));
    let (whole, frac) = main.split_at(point.unwrap_or(main.len()));
    let count = |part: &[Sign]| part.iter().filter(|s| place(s)).count();
    let (wide, places) = (count(whole), count(frac));

    let comma = |s: &Sign| *s == (',', false);
    let ends = |part: &[Sign]| {
        let first = part.iter().position(place)?;
        Some((first, part.iter().rposition(place)?))
    };
    // Each comma behind the digits leaves out three of them, one between them groups them.
    let behind = |part: &[Sign]| {
        let rest = ends(part).map_or(&[][..], |(_, last)| &part[last + 1..]);
        rest.iter().take_while(|s| comma(s)).count()
    };
    let grouping = ends(whole).is_some_and(|(first, last)| whole[first..last].iter().any(comma));
    let hidden = |part: &[Sign], i: usize| {
        let known = ends(part).is_some_and(|(first, last)| i > first && i <= last + behind(part));
        known && comma(&part[i])
    };
    let percents = signs.iter().filter(|s| **s == ('%', false)).count();
    let thousands = behind(whole) + behind(frac);
    let mut size = n.abs() * 100f64.powi(percents as i32) / 1000f64.powi(thousands as i32);

    let mut exponent = 0;
    if power.is_some() {
        // Several places before the point keep the exponent a multiple of their number.
        let step = wide.max(1) as i32;
        let scaled = |e: i32| match e {
            1.. => size / 10f64.powi(e),
            _ => size * 10f64.powi(-e / 2) * 10f64.powi(-e - -e / 2),
        };
        let written = format!("{size:e}");
        let e = written.split_once('e').and_then(|(_, e)| e.parse().ok());
        exponent = e.unwrap_or(0i32).div_euclid(step) * step;
        if round_half_up(scaled(exponent), places as i32) >= 10f64.powi(step) {
            exponent += step;
        }
        size = scaled(exponent);
    }
    let digits = grouped(size, places).replace(',', "");
    let (before, after) = digits.split_once('.').unwrap_or((&digits, ""));
    let before = before.trim_start_matches('0');
    let zero = before.is_empty() && !after.contains(|c| c != '0');

    let mut out = String::new();
    // How many places are still to come.
    let mut left = wide;
    for (i, sign) in whole.iter().enumerate() {
        if place(sign) {
            // The first place takes all the digits that have no place of their own.
            let from = if left == wide {
                before.len().max(wide)
            } else {
                left
            };
            for at in (left..=from).rev() {
                match before.len().checked_sub(at).map(|i| &before[i..=i]) {
                    Some(digit) => out += digit,
                    None if at > left || sign.0 == '#' => continue,
                    None => out.push(if sign.0 == '0' { '0' } else { ' ' }),
                }
                if grouping && at > 1 && at % 3 == 1 {
                    out.push(',');
                }
            }
            left -= 1;
        } else if !hidden(whole, i) {
            out.push(sign.0);
        }
    }
    if wide == 0 {
        out += before;
    }
    // Zeros at the end are left out, unless a `0` behind them asks for its place.
    let zeros = frac.iter().filter(|s| place(s)).enumerate();
    let asked = zeros.filter(|(_, s)| s.0 == '0').last();
    let kept = after
        .trim_end_matches('0')
        .len()
        .max(asked.map_or(0, |(i, _)| i + 1));
    let hide_point = kept == 0
        && frac.iter().any(|s| *s == ('#', false))
        && !frac.iter().any(|s| *s == ('?', false));
    let mut at = 0;
    for (i, sign) in frac.iter().enumerate() {
        if place(sign) {
            match after.get(at..=at).filter(|_| at < kept) {
                Some(digit) => out += digit,
                None if sign.0 == '?' => out.push(' '),
                None => {}
            }
            at += 1;
        } else if !hidden(frac, i) && !(hide_point && *sign == ('.', false)) {
            out.push(sign.0);
        }
    }
    if let [_, mark, rest @ ..] = rest {
        let wide = rest.iter().take_while(|s| place(s)).count();
        let zeros = rest[..wide].iter().filter(|s| s.0 == '0').count();
        let mark = match exponent {
            ..0 => "-",
            _ if mark.0 == '+' => "+",
            _ => "",
        };
        out += &format!("E{mark}{:0>zeros$}{}", exponent.abs(), shown(&rest[wide..]));
    }
    let minus = if n < 0.0 && !zero { "-" } else { "" };
    format!("{minus}{out}")
}

/// `# ?/?` writes the nearest fraction with one digit below the line, `# ?/8` counts eighths.
fn fraction(n: f64, signs: &[Sign], slash: usize) -> String {
    let top = signs[..slash]
        .iter()
        .rposition(|s| !place(s))
        .map_or(0, |i| i + 1);
    let below = &signs[slash + 1..];
    let wide = below
        .iter()
        .take_while(|s| place(s) || s.0.is_ascii_digit())
        .count();
    let mixed = signs[..top].iter().rposition(place);
    let size = n.abs();
    let (mut whole, part) = match mixed {
        Some(_) => (size.trunc(), size.fract()),
        None => (0.0, size),
    };
    let (mut over, mut under) = match shown(&below[..wide]).parse::<f64>() {
        Ok(fixed) if fixed > 0.0 => {
            let units = size.fract() * fixed;
            // Removing the whole part can expose rounding in the original amount.
            let limit = if fixed == 10.0 { 1e13 } else { 1e12 };
            let noise = if size < limit {
                let ulp = size.next_up() - size;
                let allowance = if size < 1e6 { ulp } else { ulp * 0.5 };
                (allowance * fixed).max(5e-12)
            } else {
                0.0
            };
            let fraction = units.fract();
            let rounded = if fraction > 0.0 && fraction < 0.5 && 0.5 - fraction <= noise {
                units.ceil()
            } else {
                units.round()
            };
            let over = if mixed.is_some() {
                rounded
            } else {
                size.trunc() * fixed + rounded
            };
            (over, fixed)
        }
        _ => {
            let off = |under: f64| ((part * under).round() / under - part).abs();
            let mut best = 1.0;
            for under in 1..10u32.pow(wide.clamp(1, 3) as u32) {
                if off(under.into()) < off(best) - 1e-12 {
                    best = under.into();
                }
            }
            ((part * best).round(), best)
        }
    };
    if mixed.is_some() && over == under {
        (whole, over, under) = (whole + 1.0, 0.0, 1.0);
    }
    let minus = if n < 0.0 && whole + over > 0.0 {
        "-"
    } else {
        ""
    };
    let after = shown(&below[wide..]);
    let Some(last) = mixed else {
        return format!("{minus}{}{over}/{under}{after}", shown(&signs[..top]));
    };
    let first = signs.iter().position(place).unwrap_or(last);
    let before = shown(&signs[..first]);
    if over == 0.0 {
        return format!("{minus}{before}{whole}{after}");
    }
    let whole = match whole {
        0.0 if signs[last].0 != '0' => String::new(),
        _ => format!("{whole}{}", shown(&signs[last + 1..top])),
    };
    format!("{minus}{before}{whole}{over}/{under}{after}")
}

#[cfg(test)]
mod tests {
    use super::{Pattern, check, text};
    use crate::engine::Format;
    use crate::engine::date::serial;

    #[test]
    fn custom_number_formats_check_unfinished_and_invalid_patterns() {
        for (pat, message) in [
            ("", "Enter a number format."),
            ("0.00\"", "Close the quotation marks."),
            ("[h:mm", "Close the square brackets."),
            ("0.0\\", "Add a character after the escape."),
            ("0;0;0;@;0", "Use at most four sections."),
            ("# ?/0", "Use a denominator above zero."),
            ("# ?/", "Add a denominator after the slash."),
            ("0.00E+", "Add digits after E."),
        ] {
            assert_eq!(check(pat), Err(message), "{pat}");
        }
        for pat in [
            ";0.0;0",
            ";;;",
            "#,##0.00",
            "0.0%;(0.0%);\"none\"",
            "yyyy-mm-dd",
            "h:mm am/pm",
            "[h]:mm",
            "[<0](0.0);0.0",
            "0.00 \"kg\"",
        ] {
            assert!(check(pat).is_ok(), "{pat}");
        }
    }

    #[test]
    fn numeral_system_formats_show_places_signs_and_complements() {
        use crate::engine::numeral::Numeral;
        for (n, base, places, complement, expected) in [
            (5.0, 2, 0, false, "101"),
            (83.0, 8, 0, false, "123"),
            (10.0, 3, 0, false, "101"),
            (255.0, 16, 4, false, "00FF"),
            (35.0, 36, 0, false, "Z"),
            (16.0, 17, 0, false, "G"),
            (7.9, 2, 0, false, "1000"),
            (-10.0, 16, 4, false, "-000A"),
            (-1.0, 2, 8, true, "11111111"),
            (-1.0, 8, 3, true, "777"),
            (-2.0, 16, 4, true, "FFFE"),
            (-129.0, 2, 8, true, "101111111"),
            (-1.0, 8, 22, true, "7777777777777777777777"),
            (-0.0, 16, 2, true, "00"),
            (1e20, 16, 0, false, "###"),
        ] {
            let Format::Custom(pattern) = Numeral::new(base, places, complement).unwrap().format()
            else {
                unreachable!()
            };
            assert_eq!(text(n, pattern.text()), expected, "{n} in base {base}");
        }
    }

    #[test]
    fn fixed_fraction_styles_round_halves_and_keep_large_numerators() {
        for (n, pattern, expected) in [
            (0.15, "# ?/10", "2/10"),
            (1.15, "# ?/10", "1 2/10"),
            (16.15, "# ?/10", "16 2/10"),
            (-16.15, "# ?/10", "-16 2/10"),
            (2.005, "# ?/100", "2 1/100"),
            (1.99, "# ?/8", "2"),
            (5.999999999999995, "# ?/16", "6"),
            (-0.001, "# ?/100", "0"),
            (2e14, "?/2", "400000000000000/2"),
            (5e14 + 0.25, "?/2", "1000000000000001/2"),
            (5e14 + 0.25, "# ?/100", "500000000000000 25/100"),
            (5e14 + 0.125, "# ?/2", "500000000000000"),
            (1e10 + 0.005, "# ?/100", "10000000000 1/100"),
            (8e10 + 0.0049, "# ?/100", "80000000000"),
            (8e10 + 0.00499, "# ?/100", "80000000000"),
            (2.5e14 + 0.21875, "# ?/2", "250000000000000"),
            (10000.005, "?/100", "1000001/100"),
            (0.004999995, "# ?/100", "0"),
            (0.00499999995, "# ?/100", "0"),
            (8e10 + 0.08499, "# ?/100", "80000000000 8/100"),
        ] {
            assert_eq!(text(n, pattern), expected, "{n} {pattern}");
        }
    }

    #[test]
    fn numbers_follow_the_pattern_for_their_sign() {
        for (n, pat, expected) in [
            (-5.0, "0.00", "-5.00"),
            (-5.0, "0.00;(0.00)", "(5.00)"),
            (5.0, "0.00;(0.00)", "5.00"),
            (0.0, "0;-0;\"none\"", "none"),
            (
                -1234.5,
                "_($* #,##0.00_);_($* (#,##0.00);_($* \"-\"??_)",
                " $(1,234.50)",
            ),
            (5.0, "0 \"pcs\"", "5 pcs"),
            (5.0, "0 days", "5 days"),
            (5.0, "\\#0", "#5"),
            (1_234_567.0, "0.0,,\"M\"", "1.2M"),
            (0.256, "0.0%", "25.6%"),
            (12_345.0, "0.00E+00", "1.23E+04"),
            (-0.00012, "0.0E+0", "-1.2E-4"),
            (7.0, "General", "7"),
            (4.5, "[$€-407]#,##0.00", "€4.50"),
            (-3.5, "[Red]0.0\\ [$€-407]", "-3.5 €"),
            (0.0, "#", ""),
            (0.5, "#.##", ".5"),
            (10.0, "#,###", "10"),
            (5.25, ".00", "5.25"),
            (5.0, "0,000", "0,005"),
            (1_234_567.891, "#,##0.0#", "1,234,567.89"),
            (12.0, "??0.0?", " 12.0 "),
            (-0.001, "0.00", "0.00"),
            // An empty section hides the number, one without digits only shows its text.
            (0.0, "0;-0;", ""),
            (-5.0, "0;", ""),
            (0.0, "0;-0;-", "-"),
            (5.0, "General\" kg\"", "5 kg"),
            (-2.5, "@", "-2.5"),
            (-5.0, "[>=0]0;(0)", "(5)"),
            (-5.0, "0;[<0](0)", "(5)"),
            (5.0, "0;[<0](0)", "5"),
            (-5.0, "[<100]0.0;0", "-5.0"),
            (5.0, "0.00\" [>100]\"", "5.00 [>100]"),
            (0.0, "[=0]\"\";0", ""),
            (0.0, "[=0];0", ""),
            (-7.5, "[Red]", "-7.5"),
            // What stands between the digits stays there.
            (123_456_789.0, "000\\-00\\-0000", "123-45-6789"),
            (5_551_234_567.0, "(000) 000-0000", "(555) 123-4567"),
            (
                5_551_234.0,
                "[<=9999999]000-0000;(000) 000-0000",
                "555-1234",
            ),
            (
                5_551_234_567.0,
                "[<=9999999]000-0000;(000) 000-0000",
                "(555) 123-4567",
            ),
            // Several places before the point keep the exponent a multiple of them.
            (0.000_000_1, "##0.00#E+##", "100.00E-9"),
            (12_345.0, "##0.0E+0", "12.3E+3"),
            (999_999.0, "##0.0E+0", "1.0E+6"),
            (9.99, "0.0E-00", "1.0E01"),
            (5.25, "# ?/?", "5 1/4"),
            (-0.333_333, "# ?/?", "-1/3"),
            (2.99, "# ?/8", "3"),
            (1.5, "?/?", "3/2"),
            (3.141_592_65, "# ??/??", "3 14/99"),
            (3.141_592_65, "# ???/???", "3 16/113"),
        ] {
            assert_eq!(text(n, pat), expected, "{n} {pat}");
        }
    }

    #[test]
    fn a_pattern_knows_its_kind_and_takes_another_number_of_decimals() {
        use Format::{Currency, Date, Number, Percent};
        for (pat, kind, three, none) in [
            ("#,##0.00 \"€\"", Currency, "#,##0.000 \"€\"", "#,##0 \"€\""),
            (
                "[$€-407]#,##0",
                Currency,
                "[$€-407]#,##0.000",
                "[$€-407]#,##0",
            ),
            ("\"CHF \"0", Currency, "\"CHF \"0.000", "\"CHF \"0"),
            ("0.0#;(0.0#)", Number, "0.000;(0.000)", "0;(0)"),
            ("0.0,,\"M\"", Number, "0.000,,\"M\"", "0,,\"M\""),
            (".00", Number, ".000", "0"),
            ("mm:ss.00", Date, "mm:ss.00", "mm:ss.00"),
            ("#,##0.0%", Percent, "#,##0.000%", "#,##0%"),
            ("0.00E+00", Number, "0.000E+00", "0E+00"),
            ("yyyy-mm-dd", Date, "yyyy-mm-dd", "yyyy-mm-dd"),
            ("[h]:mm", Date, "[h]:mm", "[h]:mm"),
        ] {
            let own = Pattern::new(pat);
            assert_eq!(own.kind(), kind, "{pat}");
            assert_eq!(own.with_decimals(3).text(), three);
            assert_eq!(own.with_decimals(0).text(), none);
        }
        let around = |pat| Pattern::new(pat).around();
        assert_eq!(around("[$€-407] #,##0"), ("€ ".into(), String::new()));
        assert_eq!(around("0.0\" kr\""), (String::new(), " kr".into()));
        assert_eq!(text(-3.5, "[Red]0.0\\ [$€-407]"), "-3.5 €");
    }

    #[test]
    fn m_means_minutes_beside_hours_and_seconds() {
        let at = |h: f64, m: f64, s: f64| (h * 3600.0 + m * 60.0 + s) / 86_400.0;
        let day = serial(2026, 3, 9);
        for (n, pat, expected) in [
            (at(14.0, 30.0, 0.0), "h:mm AM/PM", "2:30 PM"),
            (at(0.0, 5.0, 0.0), "h:mm a/p", "12:05 A"),
            (at(14.0, 5.0, 9.0), "hh:mm:ss", "14:05:09"),
            (at(14.0, 5.0, 9.0), "mm:ss", "05:09"),
            (at(14.0, 5.0, 9.256), "h:mm:ss.00", "14:05:09.26"),
            (at(0.0, 0.0, 59.999), "[s].0 \"s\"", "60.0 s"),
            (
                day + 0.999_999_999,
                "d h:mm:ss.00 am/pm",
                "10 12:00:00.00 AM",
            ),
            (0.999_999_999, "[h]:mm:ss.0", "24:00:00.0"),
            (
                day + at(8.0, 7.0, 0.0),
                "yyyy-mm-dd hh:mm",
                "2026-03-09 08:07",
            ),
            (day, "m", "3"),
            (day, "d \"de\" mmmm yy", "9 de March 26"),
            (day, "ddd, mmm d", "Mon, Mar 9"),
            (day, "[$-409]m/d/yy;@", "3/9/26"),
            (day, "d.m.yyyy;;\"never\"", "9.3.2026"),
            (0.0, "d.m.yyyy;;\"never\"", "never"),
            (1.5, "[h]:mm", "36:00"),
            (-0.03125, "[h]:mm:ss", "-0:45:00"),
            (-1.5, "[h]:mm", "-36:00"),
            (-1e-9, "[h]:mm", "0:00"),
            (1.5 + at(0.0, 0.0, 7.0), "[m]:ss", "2160:07"),
        ] {
            assert_eq!(text(n, pat), expected, "{n} {pat}");
        }
    }
}
