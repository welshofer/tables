//! Reads the pages that facts come from, on this Mac, and looks whether the facts stand there.

use super::service;
use serde_json::Value as Json;
use std::io::Read;
use std::sync::LazyLock;
use ureq::Agent;

/// How far from the name of its row a value may stand, in letters.
const BEFORE: usize = 300;
const AFTER: usize = 700;
/// What stands at the top tells what the whole page is about.
const TOP: usize = 400;
const MOST: u64 = 8 * 1024 * 1024;

static HTTP: LazyLock<Agent> = LazyLock::new(|| service::http(5));

/// Whether a page may be opened for a check: one on the web, not something in someone's network.
pub(super) fn public(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.strip_suffix(":443").unwrap_or(host).to_lowercase();
    let end = host.rsplit('.').next().unwrap_or_default();
    host.contains('.')
        && !host.contains(['@', ':', '[', '%', '\\'])
        && !end.is_empty()
        && !end.bytes().all(|c| c.is_ascii_digit())
        && !matches!(
            end,
            "local" | "internal" | "lan" | "home" | "arpa" | "localhost" | "test"
        )
}

/// What a page says, or nothing if it can't be read.
pub(super) fn read(url: &str) -> Option<String> {
    if !public(url) {
        return None;
    }
    let direct = download(url).filter(|text| text.chars().count() > TOP);
    direct.or_else(|| tables_macos_auth::page::text(url, 20.0))
}

fn download(url: &str) -> Option<String> {
    let mut response = HTTP
        .get(url)
        .header(
            "user-agent",
            "TablesCanvas (Mac; checks a value on this page)",
        )
        .header(
            "accept",
            "text/html,application/pdf,text/plain,text/csv,application/json",
        )
        .config()
        .timeout_global(Some(std::time::Duration::from_secs(20)))
        .build()
        .call()
        .ok()?;
    if response.status().as_u16() != 200 {
        return None;
    }
    let kind = response.headers().get("content-type")?;
    let kind = kind.to_str().ok()?.to_lowercase();
    let mut bytes = vec![];
    let body = response.body_mut().as_reader();
    body.take(MOST).read_to_end(&mut bytes).ok()?;
    if kind.contains("pdf") {
        return tables_macos_auth::page::pdf(&bytes);
    }
    let text = String::from_utf8_lossy(&bytes);
    match kind {
        kind if kind.contains("html") => Some(words(&text)),
        kind if kind.starts_with("text/") || kind.contains("json") => Some(text.into_owned()),
        _ => None,
    }
}

/// The words of a page without its markup.
pub(super) fn words(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 3);
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        unescape(&rest[..at], &mut out);
        rest = &rest[at..];
        let tag = rest[1..].trim_start_matches('/');
        let name: String = tag
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_lowercase();
        // What isn't shown, up to where it ends.
        let hidden = matches!(
            name.as_str(),
            "script" | "style" | "noscript" | "template" | "svg"
        ) && !rest.starts_with("</");
        let end = match () {
            _ if rest.starts_with("<!--") => rest.find("-->").map(|i| i + 3),
            _ if hidden => {
                let close = format!("</{name}");
                let end = rest.char_indices().find(|(i, _)| {
                    rest[*i..]
                        .get(..close.len())
                        .is_some_and(|s| s.eq_ignore_ascii_case(&close))
                });
                end.and_then(|(i, _)| Some(i + rest[i..].find('>')? + 1))
            }
            _ => rest.find('>').map(|i| i + 1),
        };
        let Some(end) = end else {
            return out;
        };
        rest = &rest[end..];
        // Letters of one word can be marked up differently. Everything else stands apart.
        if !matches!(
            name.as_str(),
            "a" | "b"
                | "i"
                | "em"
                | "strong"
                | "span"
                | "font"
                | "u"
                | "mark"
                | "small"
                | "abbr"
                | "wbr"
        ) {
            out.push(' ');
        }
    }
    unescape(rest, &mut out);
    out
}

fn unescape(text: &str, out: &mut String) {
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest[..rest.floor_char_boundary(12)].find(';') else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..end];
        let code = name
            .strip_prefix('#')
            .and_then(|n| match n.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok(),
                None => n.parse().ok(),
            });
        let letter = code.and_then(char::from_u32).or(match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "rsquo" | "lsquo" => Some('\''),
            "nbsp" | "thinsp" | "ensp" | "emsp" => Some(' '),
            "minus" | "ndash" | "mdash" => Some('-'),
            _ => None,
        });
        match letter {
            Some(letter) => out.push(letter),
            None => out.push_str(&rest[..=end]),
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
}

/// The same words the same way: small letters, one kind of space, dash and quote.
pub(super) fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        let c = match c {
            '\u{2010}'..='\u{2015}' | '\u{2212}' => '-',
            '\u{2018}' | '\u{2019}' | '\u{02bc}' | '`' => '\'',
            '\u{201c}' | '\u{201d}' => '"',
            '\u{200b}'..='\u{200f}' | '\u{00ad}' | '\u{feff}' => continue,
            c if c.is_whitespace() => ' ',
            c => c,
        };
        if c == ' ' && out.ends_with(' ') {
            continue;
        }
        out.extend(c.to_lowercase());
    }
    out.trim().to_owned()
}

/// Every place where some words stand as whole words.
fn places<'a>(page: &'a str, words: &'a str) -> impl Iterator<Item = usize> + 'a {
    let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    page.match_indices(words).map(|(i, _)| i).filter(move |&i| {
        !words.is_empty()
            && edge(page[..i].chars().next_back())
            && edge(page[i + words.len()..].chars().next())
    })
}

/// What a written number can mean. In 8.849 the point may set off thousands or decimals.
fn readings(token: &str) -> Vec<f64> {
    let marks: Vec<(usize, char)> = token
        .char_indices()
        .filter(|(_, c)| !c.is_ascii_digit())
        .collect();
    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    let thousands = |s: &str| {
        let mut parts = s.split(|c: char| !c.is_ascii_digit());
        let first = parts.next().map_or(0, str::len);
        (1..=3).contains(&first) && parts.all(|part| part.len() == 3)
    };
    let mut out = vec![];
    if marks.is_empty() || thousands(token) {
        out.extend(digits(token).parse::<f64>());
    }
    if let Some(&(at, mark)) = marks.last()
        && matches!(mark, '.' | ',')
        && marks[..marks.len() - 1].iter().all(|(_, c)| *c != mark)
        && (marks.len() == 1 || thousands(&token[..at]))
    {
        out.extend(format!("{}.{}", digits(&token[..at]), &token[at + 1..]).parse::<f64>());
    }
    out
}

/// The numbers in a text, in every way they can be read.
pub(super) fn numbers(text: &str) -> Vec<f64> {
    let mut out = vec![];
    let mut at = 0;
    while let Some(start) = text[at..].find(|c: char| c.is_ascii_digit()) {
        let start = at + start;
        // A dash after a letter or digit is a hyphen or a range.
        let below = text[..start]
            .strip_suffix('-')
            .is_some_and(|before| !before.ends_with(char::is_alphanumeric));
        let from = &text[start..];
        let mut end = 0;
        // A mark belongs to the number if another digit follows. Spaces only set off thousands.
        for (i, c) in from.char_indices() {
            let next = from[i + c.len_utf8()..]
                .chars()
                .take(3)
                .take_while(char::is_ascii_digit)
                .count();
            match c {
                '0'..='9' => end = i + 1,
                '.' | ',' | '\'' if next > 0 => {}
                ' ' if next == 3 => {}
                _ => break,
            }
        }
        let token = &from[..end];
        let sign = if below { -1.0 } else { 1.0 };
        out.extend(readings(token).into_iter().map(|n| n * sign));
        // Neighbours in a list look like thousands as well.
        if token.contains(' ') {
            let each = token.split(' ').flat_map(readings);
            out.extend(each.map(|n| n * sign));
        }
        at = start + end;
    }
    out
}

const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

/// A thousand, a million and so on, with the words that say so on a page.
const SCALES: [(f64, &[&str]); 4] = [
    (1e12, &["trillion", "trillions", "tn", "trn"]),
    (1e9, &["billion", "billions", "bn", "mrd", "milliarden"]),
    (
        1e6,
        &["million", "millions", "mn", "mln", "mio", "millionen"],
    ),
    (1e3, &["thousand", "thousands", "k", "tausend"]),
];

fn scale(text: &str) -> f64 {
    let said = |word: &&str| {
        places(text, word).next().is_some()
            // 12k and 30bn have no space.
            || text.match_indices(*word).any(|(i, _)| {
                text[..i].ends_with(|c: char| c.is_ascii_digit())
                    && !text[i + word.len()..].starts_with(char::is_alphanumeric)
            })
    };
    let found = SCALES
        .iter()
        .find(|(_, words)| words.iter().any(|w| said(w)));
    found.map_or(1.0, |(by, _)| *by)
}

/// The number that has to stand on the page for a value, if what was read there means that value.
fn printed(value: f64, shown: Option<&str>, page: &str) -> Option<f64> {
    let Some(shown) = shown else {
        return Some(value);
    };
    let by = scale(shown);
    let decimals = |n: f64| {
        let text = format!("{n}");
        text.split_once('.')
            .map_or(0, |(_, after)| after.len() as i32)
    };
    numbers(shown).into_iter().find(|n| {
        let near = |by: f64| {
            let step = 0.5 * 10_f64.powi(-decimals(*n)) * by;
            (value - n * by).abs() <= step * 1.001
        };
        // A heading can say “in millions” for all numbers below it.
        near(by)
            || by == 1.0
                && SCALES.iter().any(|(by, words)| {
                    near(*by) && words.iter().any(|w| places(page, w).next().is_some())
                })
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Finding {
    /// It stands there, next to the name of its row.
    Confirmed,
    /// Nothing on the page speaks for or against it.
    Unclear,
    /// The page is about this row and says something else.
    Absent,
}

/// Whether a page says that a row has a value. The page has to be plain already.
pub(super) fn check(page: &str, row: &str, value: &Json, shown: Option<&str>) -> Finding {
    let row = plain(row);
    let shown = shown.map(plain).filter(|s| !s.is_empty());
    let shown = shown.as_deref();
    let holds: Box<dyn Fn(&str) -> bool> = match value {
        Json::Number(n) => {
            let Some(n) = n.as_f64().and_then(|n| printed(n, shown, page)) else {
                return Finding::Absent;
            };
            Box::new(move |text| {
                numbers(text)
                    .iter()
                    .any(|found| (found - n).abs() <= n.abs() * 1e-9)
            })
        }
        Json::String(text) => match day(text) {
            Some(day) => Box::new(move |text| says_day(text, day)),
            None => {
                let text = shown.map_or_else(|| plain(text), str::to_owned);
                if text.is_empty() {
                    return Finding::Unclear;
                }
                Box::new(move |around| places(around, &text).next().is_some())
            }
        },
        _ => return Finding::Unclear,
    };
    let mut there = false;
    for at in places(page, &row).take(400) {
        there = true;
        let from = page.floor_char_boundary(at.saturating_sub(BEFORE));
        let to = page.ceil_char_boundary((at + row.len() + AFTER).min(page.len()));
        if holds(&page[from..to]) {
            return Finding::Confirmed;
        }
    }
    let about = places(&page[..page.floor_char_boundary(TOP)], &row)
        .next()
        .is_some();
    // One digit or two stand on any page.
    let telling =
        value.as_str().is_some() || value.to_string().trim_matches(['0', '.', '-']).len() > 2;
    match holds(page) {
        true if about && telling => Finding::Confirmed,
        true => Finding::Unclear,
        false if there => Finding::Absent,
        false => Finding::Unclear,
    }
}

fn day(text: &str) -> Option<(i64, i64, i64)> {
    let mut parts = text.splitn(3, '-').map(|part| part.parse::<i64>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    ((1..=12).contains(&m) && (1..=31).contains(&d) && text.len() == 10).then_some((y, m, d))
}

fn says_day(text: &str, (y, m, d): (i64, i64, i64)) -> bool {
    let month = MONTHS[m as usize - 1];
    let short = &month[..3];
    places(text, &y.to_string()).any(|at| {
        let from = text.floor_char_boundary(at.saturating_sub(24));
        let to = text.ceil_char_boundary((at + 24).min(text.len()));
        let near = &text[from..to];
        let said = |n: i64| {
            let ordinal = ["", "st", "nd", "rd", "th"];
            [format!("{n}"), format!("{n:02}")].iter().any(|n| {
                ordinal
                    .iter()
                    .any(|end| places(near, &format!("{n}{end}")).next().is_some())
            })
        };
        let named = places(near, month).next().is_some() || places(near, short).next().is_some();
        said(d) && (named || said(m))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn of(html: &str, row: &str, value: Json, shown: Option<&str>) -> Finding {
        check(&plain(&words(html)), row, &value, shown)
    }

    const PEAKS: &str = "<html><head><title>Highest mountains</title><script>var x='K2 9,999'</script></head>
        <body><h1>Highest mountains</h1><table><tr><th>Mountain<th>Metres<th>Feet<th>First ascent</tr>
        <tr><td>Mount Everest</td><td>8,849</td><td>29,032</td><td>29&nbsp;May 1953</td></tr>
        <tr><td>K2</td><td>8,611<sup>[4]</sup></td><td>28,251</td><td>31 July 1954</td></tr>
        <tr><td>Côte d&#8217;Or &amp; Sons</td><td>−12.5</td></tr></table></body></html>";

    #[test]
    fn finds_values_next_to_the_name_of_their_row() {
        use Finding::*;
        for (row, value, shown, finding) in [
            ("Mount Everest", json!(8849), None, Confirmed),
            ("Mount Everest", json!(8848), None, Absent),
            ("K2", json!(8611), Some("8,611 m"), Confirmed),
            ("K2", json!("1954-07-31"), Some("31 July 1954"), Confirmed),
            ("K2", json!("1954-07-30"), None, Absent),
            ("Côte d'Or & Sons", json!(-12.5), None, Confirmed),
            ("Côte d'Or & Sons", json!(12.5), None, Absent),
            ("Lhotse", json!(8516), None, Unclear),
            // Scripts aren't part of what the page says.
            ("K2", json!(9999), None, Absent),
        ] {
            assert_eq!(
                of(PEAKS, row, value.clone(), shown),
                finding,
                "{row} {value}"
            );
        }
    }

    #[test]
    fn a_rounded_or_scaled_number_has_to_mean_the_value() {
        use Finding::*;
        let page =
            "<h1>GDP</h1><p>United States 30.77 trillion dollars, Germany 5.12 trillion dollars";
        let us = |value: Json, shown| of(page, "United States", value, Some(shown));
        assert_eq!(
            us(json!(30_769_700_000_000_i64), "$30.77 trillion"),
            Confirmed
        );
        assert_eq!(us(json!(30_000_000_000_000_i64), "$30.77 trillion"), Absent);
        assert_eq!(us(json!(30_769_700_000_i64), "$30.77 trillion"), Absent);
        let table = "<p>GDP in millions of dollars<table><tr><td>Germany<td>5,118,496<tr><td>Japan<td>4,435,163";
        let germany = of(
            table,
            "Germany",
            json!(5_118_496_000_000_i64),
            Some("5,118,496"),
        );
        assert_eq!(germany, Confirmed);
        // Without a word about it, a thousand times as much is something else.
        let bare = "<table><tr><td>Germany<td>5,118,496";
        assert_eq!(
            of(bare, "Germany", json!(5_118_496_000_i64), Some("5,118,496")),
            Absent
        );
    }

    #[test]
    fn reads_numbers_as_different_countries_write_them() {
        for (text, n) in [
            ("8,849", 8849.0),
            ("8.849", 8849.0),
            ("8 849 m", 8849.0),
            ("8'849", 8849.0),
            ("1.234.567,89", 1_234_567.89),
            ("1,234,567.89", 1_234_567.89),
            ("0.5", 0.5),
            ("-3.2 %", -3.2),
        ] {
            assert!(
                numbers(&plain(text)).contains(&n),
                "{text}: {:?}",
                numbers(text)
            );
        }
        // 18,611 doesn't confirm 8,611, and a range isn't a negative number.
        assert!(!numbers("18,611").contains(&8611.0));
        assert!(numbers("2019-20").contains(&20.0));
    }

    #[test]
    fn only_opens_pages_on_the_web() {
        for url in [
            "https://en.wikipedia.org/wiki/K2",
            "https://data.worldbank.org:443/x?y=1",
        ] {
            assert!(public(url), "{url}");
        }
        for url in [
            "http://example.com",
            "file:///etc/passwd",
            "https://localhost/x",
            "https://192.168.1.1/",
            "https://[::1]/",
            "https://printer.local/",
            "https://me@example.com/",
            "https://example.com:8443/",
            "https://intranet/",
        ] {
            assert!(!public(url), "{url}");
        }
    }
}
