//! Splitting and selecting text without changing character boundaries.
use super::eval::{Arg, Computed, Env, Grid, Res};
use super::functions::Args;
use super::parse::Expr;
use super::value::{ErrorKind, Format, Value, parse_literal};
use std::collections::HashSet;

pub(crate) fn known(name: &str) -> bool {
    matches!(
        name,
        "SPLIT" | "TEXTSPLIT" | "TEXTBEFORE" | "TEXTAFTER" | "TEXTBETWEEN"
    )
}

fn flag(a: &Args<'_, '_>, i: usize, default: bool) -> Res<bool> {
    if a.has(i) {
        a.val(i)?.as_bool()
    } else {
        Ok(default)
    }
}

fn spans(s: &str, delimiter: &str, each: bool, fold: bool, reverse: bool) -> Vec<(usize, usize)> {
    if each {
        let delimiters: HashSet<_> = delimiter.chars().collect();
        return s
            .char_indices()
            .filter(|(_, c)| delimiters.contains(c))
            .map(|(i, c)| (i, i + c.len_utf8()))
            .collect();
    }
    if !fold {
        if reverse {
            let mut found: Vec<_> = s
                .rmatch_indices(delimiter)
                .map(|(i, d)| (i, i + d.len()))
                .collect();
            found.reverse();
            return found;
        }
        return s
            .match_indices(delimiter)
            .map(|(i, d)| (i, i + d.len()))
            .collect();
    }
    let folded = |c: char| {
        (if c == 'ẞ' { 'ß' } else { c })
            .to_uppercase()
            .flat_map(char::to_lowercase)
    };
    let (mut text, mut positions) = (String::new(), vec![(0, 0)]);
    for (i, c) in s.char_indices() {
        text.extend(folded(c));
        positions.push((text.len(), i + c.len_utf8()));
    }
    let at = |i| {
        positions
            .binary_search_by_key(&i, |p| p.0)
            .ok()
            .map(|i| positions[i].1)
    };
    let delimiter: String = delimiter.chars().flat_map(folded).collect();
    let (mut first, mut last, mut out) = (0, text.len(), vec![]);
    while first < last {
        let found = if reverse {
            text[first..last].rfind(&delimiter)
        } else {
            text[first..last].find(&delimiter)
        };
        let Some(start) = found.map(|i| i + first) else {
            break;
        };
        let end = start + delimiter.len();
        if let Some(a) = at(start).zip(at(end)) {
            out.push(a);
            if reverse {
                last = start;
            } else {
                first = end;
            }
        } else if reverse {
            last = text[..end].char_indices().next_back().map_or(0, |(i, _)| i);
        } else {
            first = start + text[start..].chars().next().unwrap().len_utf8();
        }
    }
    if reverse {
        out.reverse();
    }
    out
}

fn pieces<'a>(s: &'a str, delimiter: &str, each: bool, fold: bool) -> Vec<&'a str> {
    if delimiter.is_empty() {
        return vec![s];
    }
    let mut out = vec![];
    let mut start = 0;
    for (first, last) in spans(s, delimiter, each, fold, false) {
        out.push(&s[start..first]);
        start = last;
    }
    out.push(&s[start..]);
    out
}

pub(super) fn call(env: &Env<'_>, name: &str, args: &[Expr]) -> Res<Arg> {
    let a = Args { env, args };
    let bad = ErrorKind::Value;
    let text = a.text(0)?;
    if name == "TEXTBETWEEN" {
        if !(3..=5).contains(&args.len()) {
            return Err(bad);
        }
        let find = |s: &str, i: usize| -> Res<(usize, usize)> {
            let delimiter = a.text(i)?;
            let n = if a.has(i + 2) { a.int(i + 2)? } else { 1 };
            if delimiter.is_empty() || n == 0 {
                return Err(bad);
            }
            let hits = spans(s, &delimiter, false, true, n < 0);
            let index = if n < 0 {
                hits.len().checked_sub((-n) as usize).ok_or(ErrorKind::NA)?
            } else {
                n as usize - 1
            };
            hits.get(index).copied().ok_or(ErrorKind::NA)
        };
        let (_, start) = find(&text, 1)?;
        let rest = &text[start..];
        let (end, _) = find(rest, 2)?;
        return Ok(Arg::Val(Value::text(&rest[..end])));
    }
    if matches!(name, "TEXTBEFORE" | "TEXTAFTER") {
        if !(2..=6).contains(&args.len()) {
            return Err(bad);
        }
        let delimiter = a.text(1)?;
        let instance = if a.has(2) { a.int(2)? } else { 1 };
        if instance == 0 {
            return Err(bad);
        }
        let mode = a.num_or(3, 0.0)?;
        if ![0.0, 1.0].contains(&mode) {
            return Err(bad);
        }
        if text.is_empty() {
            return Ok(Arg::Val(Value::text("")));
        }
        if instance.unsigned_abs() > text.chars().count() as u64 {
            return Err(bad);
        }
        let mut matches = if delimiter.is_empty() {
            vec![if instance > 0 {
                (0, 0)
            } else {
                (text.len(), text.len())
            }]
        } else {
            spans(&text, &delimiter, false, mode == 1.0, instance < 0)
        };
        if flag(&a, 4, false)? {
            if instance > 0 {
                matches.push((text.len(), text.len()));
            } else {
                matches.insert(0, (0, 0));
            }
        }
        let index = if instance > 0 {
            instance as usize - 1
        } else {
            matches.len().wrapping_sub(instance.unsigned_abs() as usize)
        };
        let Some(&(first, last)) = matches.get(index) else {
            return if a.has(5) {
                Ok(env.arg(&args[5]))
            } else {
                Err(ErrorKind::NA)
            };
        };
        let value = if name == "TEXTBEFORE" {
            &text[..first]
        } else {
            &text[last..]
        };
        return Ok(Arg::Val(Value::text(value)));
    }
    let google = name == "SPLIT";
    if !(2..=if google { 4 } else { 6 }).contains(&args.len()) {
        return Err(bad);
    }
    let column = if a.has(1) { a.text(1)? } else { String::new() };
    let row = if !google && a.has(2) {
        a.text(2)?
    } else {
        String::new()
    };
    if column.is_empty() && row.is_empty() || google && text.is_empty() {
        return Err(bad);
    }
    let each = google && flag(&a, 2, true)?;
    let ignore = flag(&a, 3, google)?;
    let mode = if google { 0.0 } else { a.num_or(4, 0.0)? };
    if ![0.0, 1.0].contains(&mode) {
        return Err(bad);
    }
    let rows: Vec<Vec<_>> = pieces(&text, &row, false, mode == 1.0)
        .into_iter()
        .filter(|s| !ignore || !s.is_empty())
        .map(|s| {
            pieces(s, &column, each, mode == 1.0)
                .into_iter()
                .filter(|s| !ignore || !s.is_empty())
                .collect()
        })
        .collect();
    let width = rows.iter().map(Vec::len).max().unwrap_or(0) as u32;
    Grid::size(width, rows.len() as u32)?;
    let pad = if !google && a.has(5) && rows.iter().any(|r| r.len() < width as usize) {
        a.raw(5)?
    } else {
        Value::Err(ErrorKind::NA)
    };
    let cells = rows
        .iter()
        .flat_map(|r| (0..width).map(move |c| r.get(c as usize)))
        .map(|s| {
            let (value, format) = match s {
                Some(s) if google && !s.trim().is_empty() && !s.trim_start().starts_with('\'') => {
                    parse_literal(s)
                }
                Some(s) => (Value::text(*s), Format::Auto),
                None => (pad.clone(), Format::Auto),
            };
            Computed { value, format }
        })
        .collect();
    Ok(Arg::Grid(Grid::new(width, cells)))
}
