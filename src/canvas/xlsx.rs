use super::{Project, Table, names, view};
use crate::engine::eval::{Arg, Env};
use crate::engine::parse::{self, Expr, Tok};
use crate::engine::value::ErrorKind;
use crate::engine::{Format, HAlign, Pos, Style, VAlign, Value, functions, pattern::Pattern};
use crate::theme::theme;
use std::fmt::Write;

const NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const LARGE: &str = "This canvas is too large for Excel.";
type Written<T> = Result<T, &'static str>;
type Paint = (Style, Option<u32>, u32, String);
macro_rules! append {
    ($out:ident => $part:literal) => {
        let _ = write!($out, $part);
    };
}
fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
        .replace('\r', "&#13;")
        .replace('\n', "&#10;")
        .replace('\t', "&#9;")
}
fn forbidden(c: char) -> bool {
    (c < ' ' && !matches!(c, '\t' | '\n' | '\r')) || matches!(c, '\u{fffe}' | '\u{ffff}')
}
fn text(s: &str) -> Result<String, &'static str> {
    if s.encode_utf16().count() > 32_767 {
        return Err("Some text is too long for Excel. Shorten it to 32,767 characters.");
    }
    let mut out = String::new();
    for (i, c) in s.char_indices() {
        let escape = s.as_bytes().get(i..i + 7).is_some_and(|b| {
            b.starts_with(b"_x") && b[6] == b'_' && b[2..6].iter().all(u8::is_ascii_hexdigit)
        });
        if escape {
            out += "_x005F_";
        } else if forbidden(c) {
            _ = write!(out, "_x{:04X}_", c as u32);
        } else {
            out.push(c);
        }
    }
    Ok(xml(&out))
}
fn short(s: &str, limit: usize) -> String {
    let mut out: String = s.chars().take(limit).collect();
    while out.encode_utf16().count() > limit {
        out.pop();
    }
    out.trim_end_matches([' ', '\'']).into()
}
pub(super) fn sheet_names(tables: &[Table]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for table in tables {
        let clean = table.name.replace(
            |c: char| "[]:*?/\\".contains(c) || c.is_control() || forbidden(c),
            "-",
        );
        let base = clean.trim_matches(|c: char| c.is_whitespace() || c == '\'');
        let base = if base.is_empty() { "Table" } else { base };
        let mut name = short(base, 31);
        let mut number = 2;
        while names::same(&name, "History") || out.iter().any(|old| names::same(old, &name)) {
            let suffix = format!(" {number}");
            name = short(base, 31 - suffix.len()) + &suffix;
            number += 1;
        }
        out.push(name);
    }
    out
}
fn function(name: &str) -> Option<String> {
    let name = match functions::find(name)?.name {
        "COUNTUNIQUE" | "JOIN" | "SPARK" | "COLUMN" | "FORMULATEXT" | "ASEC" | "ASECH" | "ACSC"
        | "ACSCH" | "SUBTOTAL" | "AGGREGATE" | "REGEXMATCH" | "REGEXEXTRACT" | "REGEXREPLACE" => {
            return None;
        }
        "CHAR" => "UNICHAR",
        "DURATION" | "DUR2DAYS" | "DUR2HOURS" | "DUR2MILLISECONDS" | "DUR2MINUTES"
        | "DUR2SECONDS" | "DUR2WEEKS" | "STRIPDURATION" => return None,
        "CODE" => "UNICODE",
        "CONCATENATE" => "CONCAT",
        name => name,
    };
    let newer = name.contains('.')
        || matches!(name, "ACOT" | "ACOTH" | "COMBINA" | "COT" | "COTH" | "CSC" | "CSCH" | "PERMUTATIONA" | "SEC" | "SECH" | "SEQUENCE")
        || "ARABIC|BASE|BITAND|BITLSHIFT|BITOR|BITRSHIFT|BITXOR|CONCAT|DAYS|DECIMAL|FORMULATEXT|GAMMA|IFNA|IFS|ISOWEEKNUM|LET|MAXIFS|MINIFS|SWITCH|TEXTJOIN|UNICHAR|UNICODE|XLOOKUP|XMATCH|XOR".split('|').any(|n| n == name);
    Some(format!("{}{name}", if newer { "_xlfn." } else { "" }))
}
fn takes_range(n: &str, i: usize) -> bool {
    let all = "SUM|AVERAGE|MIN|MAX|COUNT|COUNTA|PRODUCT|SUMSQ|STDEV|STDEVP|VAR|VARP|AVEDEV|DEVSQ|GEOMEAN|HARMEAN|MEDIAN|MODE|SKEW|KURT|GCD|LCM|CONCAT|CONCATENATE|AND|OR|XOR|SUMPRODUCT";
    let first = "COUNTBLANK|COUNTIF|FORMULATEXT|ROWS|COLUMNS|INDEX|IRR|LARGE|SMALL|PERCENTILE|PERCENTILE.EXC|QUARTILE|QUARTILE.EXC|PERCENTRANK|PERCENTRANK.EXC|PERCENTRANK.INC|TRIMMEAN";
    let pair = "CORREL|COVAR|COVARIANCE.P|COVARIANCE.S|INTERCEPT|SLOPE|RSQ|STEYX|SUMX2MY2|SUMX2PY2|SUMXMY2|XIRR";
    match n {
        "COUNTIFS" => i % 2 == 0,
        "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS" => i == 0 || i % 2 == 1,
        "SUMIF" | "AVERAGEIF" => i == 0 || i == 2,
        "LOOKUP" | "XLOOKUP" | "XNPV" | "FORECAST" => i == 1 || i == 2,
        "MATCH" | "XMATCH" | "VLOOKUP" | "HLOOKUP" | "RANK" | "RANK.AVG" => i == 1,
        "TEXTJOIN" => i > 1,
        "NPV" => i > 0,
        "NETWORKDAYS" | "WORKDAY" => i == 2,
        "NETWORKDAYS.INTL" | "WORKDAY.INTL" => i == 3,
        "SERIESSUM" => i == 3,
        "MULTINOMIAL" => true,
        _ => {
            all.split('|').any(|s| s == n)
                || i == 0 && first.split('|').any(|s| s == n)
                || i < 2 && pair.split('|').any(|s| s == n)
        }
    }
}
fn exact(e: &Expr, range: bool, env: &Env<'_>, dates: bool) -> bool {
    match e {
        Expr::Call(n, a)
            if n == "XMATCH" && a.iter().take(2).any(|e| matches!(env.arg(e), Arg::Grid(_))) =>
        {
            false
        }
        Expr::Call(n, _) if matches!(&**n, "WRAPROWS" | "WRAPCOLS" | "EXPAND" | "FREQUENCY") => {
            false
        }
        Expr::Apply(_, _) => false,
        Expr::Call(n, _) if crate::engine::lambda::known(n) => false,
        Expr::Call(n, _) if crate::engine::text_arrays::known(n) => false,
        Expr::Ref(r) => range || r.rect().is_single(),
        Expr::Name(_) => !matches!(env.arg(e), Arg::Range(r) if !range && !r.is_single()),
        Expr::Neg(a) | Expr::Plus(a) | Expr::Percent(a) => exact(a, false, env, dates),
        Expr::Binary(_, a, b) => exact(a, false, env, dates) && exact(b, false, env, dates),
        Expr::Call(n, a) => {
            let Some(f) = functions::find(n) else {
                return false;
            };
            if n == "INDIRECT" {
                return false;
            }
            let fields = f
                .args
                .split(',')
                .filter(|s| !s.is_empty() && !s.contains('…'));
            let least = fields.clone().filter(|s| !s.contains('[')).count();
            let most = fields.count();
            if a.len() < least || a.len() > 255 || (!f.args.contains('…') && a.len() > most) {
                return false;
            }
            if n == "LET" {
                let safe = std::cell::Cell::new(true);
                let bound = env.naming(a, |env, value| {
                    safe.set(safe.get() && exact(value, true, env, dates));
                    (env.arg(value), env.format_of(value))
                });
                return safe.get()
                    && bound.is_ok_and(|(env, last)| exact(last, range, &env, dates));
            }
            let values: Vec<_> = a.iter().map(|e| env.eval(e)).collect();
            let value = |i: usize| values.get(i).cloned().unwrap_or(Value::Empty);
            let paired = matches!(&**n, "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS");
            let clipped = a
                .get(usize::from(paired))
                .is_some_and(|e| matches!(env.arg(e), Arg::Range(r) if env.clip(r) != Some(r)));
            let blanks = |i| functions::matches_criterion(&Value::Empty, &value(i));
            let excluded = |from: usize, to: usize| {
                matches!((env.arg(&a[from]), env.arg(&a[to])),
                (Arg::Range(c), Arg::Range(t)) if env.filled(t).any(|(p,v)|
                    matches!(v, Value::Num(_) | Value::Err(_)) && !env.clip(c).is_some_and(|r|
                        r.contains(Pos::new(c.min.col + p.col - t.min.col, c.min.row + p.row - t.min.row)))))
            };
            let empty_text = |i: usize| {
                matches!(env.arg(&a[i - 1]), Arg::Range(r) if
                    env.filled(r).any(|(_, v)| functions::different_criterion(v, &value(i))))
            };
            let valid = match &**n {
                "SEC" | "CSC" | "COT" => value(0).as_num().is_ok_and(|x| !crate::engine::everyday::pole(n,x)),
                "GETPIVOTDATA" => false,
                "COUNT" | "AND" | "OR" | "XOR" => a.iter().all(|e| {
                    !matches!(env.arg(e), Arg::Val(Value::Text(_) | Value::Bool(_)) if n == "COUNT")
                        && !matches!(env.arg(e), Arg::Val(Value::Text(_)))
                }),
                "SEARCH" => !value(0)
                    .as_text()
                    .unwrap_or_default()
                    .contains(['?', '*', '~']),
                "DATEVALUE" | "TIMEVALUE" => !dates || !matches!(value(0), Value::Num(_) | Value::Bool(_) | Value::Empty),
                "DAY" | "MONTH" | "YEAR" => !dates || value(0).as_num() != Ok(0.0),
                "TEXT" => {
                    let format = value(1).as_text().unwrap_or_default();
                    let format = crate::engine::pattern::zero_section(&format);
                    // Seven has zero's weekday and time, but different calendar fields.
                    !dates || value(0).as_num() != Ok(0.0) ||
                        crate::engine::pattern::Pattern::new(format).kind() != Format::Date ||
                        crate::engine::date::elapsed(format) ||
                        crate::engine::date::pattern(0.0, format) == crate::engine::date::pattern(7.0, format)
                }
                "COUNTIF" | "SUMIF" | "AVERAGEIF" => value(1) != Value::Empty &&
                    !(blanks(1) && if n == "COUNTIF" { clipped } else { excluded(0, if a.len() == 3 { 2 } else { 0 }) } || empty_text(1)),
                "IFS" => a.len() % 2 == 0,
                "COUNTIFS" => a.len() % 2 == 0 && !(clipped &&
                    (1..a.len()).step_by(2).all(blanks))
                    && !(1..a.len()).step_by(2).any(empty_text),
                "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS" => a.len() % 2 == 1 &&
                    (1..a.len()).step_by(2).all(|i| matches!((env.arg(&a[0]), env.arg(&a[i])),
                        (Arg::Range(t), Arg::Range(r)) if (r.cols(),r.rows()) == (t.cols(),t.rows())))
                    && !(excluded(1, 0) && (2..a.len()).step_by(2).all(blanks)),
                "CEILING" | "FLOOR" => !matches!(value(1), Value::Num(n) if n < 0.0),
                "INDEX" => {
                    (1..a.len()).all(|i| value(i).as_num().map_or(true, |n| n.trunc() != 0.0))
                        && (a.len() == 3
                            || matches!(env.arg(&a[0]), Arg::Range(r) if r.cols() == 1 || r.rows() == 1))
                }
                "XLOOKUP" => {
                    (a.len() < 6 || matches!(a[5], Expr::Missing) || matches!(value(5), Value::Num(1.0 | -1.0)))
                        && matches!((env.arg(&a[1]), env.arg(&a[2])), (Arg::Range(k), Arg::Range(r))
                        if (k.cols() == 1 || k.rows() == 1) && r.cols() <= k.cols() && r.rows() <= k.rows())
                }
                "XMATCH" => {
                    a.len() < 4 || matches!(a[3], Expr::Missing) || matches!(value(3), Value::Num(1.0 | -1.0))
                }
                _ => true,
            };
            valid
                && a.iter().enumerate().all(|(i, e)| {
                    let criteria = n == "COUNTIFS" && i % 2 == 1
                        || matches!(&**n, "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS")
                            && i > 1
                            && i % 2 == 0;
                    let active = dates
                        && (n != "IF"
                            || i == 0
                            || value(0).as_bool().ok().map(|b| 1 + usize::from(!b)) == Some(i));
                    (!criteria || value(i) != Value::Empty && !empty_text(i))
                        && exact(e, takes_range(n, i), env, active)
                })
        }
        _ => true,
    }
}

#[cfg(test)]
pub(super) fn formula(input: &str, p: &Project, owner: usize, sheets: &[String]) -> Option<String> {
    formula_at(input, p, owner, Pos::new(0, 0), sheets)
}
fn formula_at(
    input: &str,
    p: &Project,
    owner: usize,
    at: Pos,
    sheets: &[String],
) -> Option<String> {
    if input.strip_prefix('=')?.chars().any(forbidden) {
        return None;
    }
    let refs = names::references(input);
    let mut edits = vec![];
    for r in refs.iter().rev() {
        let (i, rect) = r.target(&p.tables, owner)?;
        if p.tables[i].failed {
            return None;
        }
        let start = r.reference.start;
        let end = r.reference.end.unwrap_or(start);
        let address = if start.row.is_none() {
            let [a, b] = [start, end].map(|c| {
                if c.col.is_some_and(|a| a.abs) {
                    "$"
                } else {
                    ""
                }
            });
            format!(
                "{start}{a}{}:{end}{b}{}",
                rect.min.row + 1,
                rect.max.row + 1
            )
        } else if start.col.is_none() {
            format!(
                "{}{start}:{}{end}",
                crate::engine::col_name(rect.min.col),
                crate::engine::col_name(rect.max.col)
            )
        } else {
            r.reference.to_string()
        };
        let address = if r.name.is_some() {
            format!("'{}'!{address}", sheets[i].replace('\'', "''"))
        } else {
            address
        };
        edits.push((r.span.clone(), address));
    }
    if !p.results.inspect(&p.tables, owner, at, input, |expr, env| {
        exact(expr, false, env, true)
    }) {
        return None;
    }
    let masked = names::masked(input);
    let given = parse::given(&masked);
    let tokens = parse::tokenize(&masked).0;
    let mut calls = vec![];
    for (i, token) in tokens.iter().enumerate() {
        match token.tok {
            Tok::Open => calls.push((tokens[i.saturating_sub(1)].tok.clone(), 0)),
            Tok::Comma => {
                if let Some((_, count)) = calls.last_mut() {
                    *count += 1;
                }
            }
            Tok::Close => {
                if let Some((Tok::Name(n), count)) = calls.pop() {
                    let default = match (&*n, count) {
                        ("ROUND" | "ROUNDUP" | "ROUNDDOWN", 0) => Some(",0"),
                        ("CEILING" | "FLOOR", 0) => Some(",1"),
                        ("CUMIPMT" | "CUMPRINC", 4) => Some(",0"),
                        _ => None,
                    };
                    if let Some(default) = default {
                        edits.push((token.span.start..token.span.start, default.into()));
                    }
                }
            }
            _ => {}
        }
        if token.span.start == 0 || refs.iter().any(|r| r.span.contains(&token.span.start)) {
            continue;
        }
        let called = tokens.get(i + 1).is_some_and(|t| t.tok == Tok::Open);
        let replacement = match &token.tok {
            Tok::Name(n) if called => function(n)?,
            Tok::Name(n) if matches!(n.as_str(), "TRUE" | "FALSE") => n.clone(),
            Tok::Name(n) if given.iter().any(|g| names::same(n, g)) => format!("_xlpm.{n}"),
            Tok::Name(_) => return None,
            Tok::Err(ErrorKind::Circular | ErrorKind::Parse) => return None,
            Tok::Comma => ",".into(),
            Tok::Op(_) => parse::plain(&input[token.span.clone()]).into(),
            _ => continue,
        };
        edits.push((token.span.clone(), replacement));
    }
    edits.sort_by_key(|(span, _)| span.start);
    let mut out = input.to_owned();
    // Byte spans, not text replacement: quoted literals never become references.
    for (span, value) in edits.into_iter().rev() {
        out.replace_range(span, &value);
    }
    (out[1..].encode_utf16().count() <= 8192).then(|| out[1..].into())
}
fn cell(at: Pos, value: &Value, f: Option<&str>, style: usize, format: Format) -> Written<String> {
    let string = if f.is_some() { "str" } else { "inlineStr" };
    let f = f.map_or(String::new(), |f| format!("<f>{}</f>", xml(f)));
    let (kind, value) = match value {
        Value::Empty => ("n", String::new()),
        Value::Num(n) if !n.is_finite() => ("e", "#NUM!".into()),
        Value::Num(n) => {
            // Excel alone pretends that 1900 had a leap day.
            let date = format.kind() == Format::Date
                && !matches!(format, Format::Custom(p) if crate::engine::date::hours_only(p.text()));
            let n = n - f64::from(u8::from(date && (1.0..61.0).contains(n)));
            ("n", n.to_string())
        }
        Value::Bool(b) => ("b", u8::from(*b).to_string()),
        Value::Err(ErrorKind::Circular | ErrorKind::Parse) => ("e", "#VALUE!".into()),
        Value::Err(e) => ("e", e.text().into()),
        v => (string, text(&v.as_text().unwrap_or_default())?),
    };
    let body = if kind == "inlineStr" {
        format!("<is><t xml:space=\"preserve\">{value}</t></is>")
    } else {
        format!("{f}<v>{value}</v>")
    };
    Ok(format!(
        "<c r=\"{at}\" s=\"{style}\" t=\"{kind}\">{body}</c>"
    ))
}
fn number_format(style: Style, value: &Value) -> String {
    if let Format::Custom(p) = style.format {
        return style
            .decimals
            .map_or(p, |d| p.with_decimals(d))
            .text()
            .into();
    }
    let shown = crate::engine::value::display(value, style.format, style.decimals);
    if matches!(style.format, Format::Number | Format::Auto)
        && style.decimals.is_none()
        && shown.contains(['E', 'e'])
        && matches!(value, Value::Num(_))
    {
        return "General".into();
    }
    let places = shown.split_once('.').map_or(0, |(_, d)| {
        d.chars().take_while(char::is_ascii_digit).count().min(12) as u8
    });
    let code = match style.format {
        Format::Text => "@",
        Format::Number => "#,##0",
        Format::Currency => "$#,##0",
        Format::Percent => "0%",
        Format::Date if matches!(value, Value::Num(n) if (n.fract() * 86_400.0).round() >= 60.0) => {
            "mmm d, yyyy h:mm am/pm"
        }
        Format::Date => "mmm d, yyyy",
        _ if style.decimals.is_some() => "0",
        _ => "General",
    };
    let places = if style.format == Format::Currency {
        2
    } else {
        places
    };
    if code == "General" {
        return code.into();
    }
    Pattern::new(code)
        .with_decimals(style.decimals.unwrap_or(places))
        .text()
        .into()
}
fn rgb(c: rune::Color) -> u32 {
    u32::from_str_radix(&c.hex()[1..7], 16).unwrap()
}
fn share<T: PartialEq>(all: &mut Vec<T>, value: T) -> usize {
    let i = all
        .iter()
        .position(|old| *old == value)
        .unwrap_or(all.len());
    if i == all.len() {
        all.push(value);
    }
    i
}
fn styles(paints: &[Paint]) -> Written<String> {
    let n = paints.len();
    let (mut codes, mut fonts, mut colors, mut xfs) = (vec![], vec![], vec![], String::new());
    let mut fills = "<fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill>".to_owned();
    for (s, bg, ink, code) in paints {
        let id = match &**code {
            "General" => 0,
            "0" => 1,
            "0.00" => 2,
            "#,##0" => 3,
            "#,##0.00" => 4,
            "0%" => 9,
            "0.00%" => 10,
            "@" => 49,
            _ => share(&mut codes, code.clone()) + 164,
        };
        let [bold, italic, strike] = [s.bold, s.italic, s.strike].map(u8::from);
        let underline = if s.underline { "single" } else { "none" };
        let size = s.points();
        let font = format!(
            "<font><b val=\"{bold}\"/><i val=\"{italic}\"/><strike val=\"{strike}\"/><u val=\"{underline}\"/><sz val=\"{size}\"/><color rgb=\"FF{ink:06X}\"/><name val=\"Arial\"/></font>"
        );
        let font = share(&mut fonts, font);
        let fill = bg.map_or(0, |bg| share(&mut colors, bg) + 2);
        let horizontal = format!("{:?}", s.align.unwrap_or(HAlign::Left)).to_lowercase();
        let vertical = match s.valign {
            Some(VAlign::Top) => "top",
            Some(VAlign::Bottom) => "bottom",
            _ => "center",
        };
        let wrap = u8::from(s.wrap);
        append!(xfs => "<xf numFmtId=\"{id}\" fontId=\"{font}\" fillId=\"{fill}\" borderId=\"0\" xfId=\"0\" applyFont=\"1\" applyFill=\"1\" applyNumberFormat=\"1\" applyAlignment=\"1\"><alignment horizontal=\"{horizontal}\" vertical=\"{vertical}\" wrapText=\"{wrap}\"/></xf>");
    }
    let (num_count, font_count, fills_count) = (codes.len(), fonts.len(), colors.len() + 2);
    if num_count > 200 {
        return Err("Excel supports up to 200 custom number formats. Use fewer formats.");
    }
    if font_count > 512 {
        return Err("Excel supports up to 512 fonts. Use fewer text styles or colors.");
    }
    if fills_count > 256 {
        return Err("Excel supports up to 256 fills. Use fewer background colors.");
    }
    let mut nums = String::new();
    for (i, code) in codes.iter().enumerate() {
        let id = i + 164;
        append!(nums => "<numFmt numFmtId=\"{id}\" formatCode=\"{code}\"/>");
    }
    for bg in colors {
        append!(fills => "<fill><patternFill patternType=\"solid\"><fgColor rgb=\"FF{bg:06X}\"/><bgColor indexed=\"64\"/></patternFill></fill>");
    }
    let fonts = fonts.join("");
    Ok(format!(
        "<styleSheet xmlns=\"{NS}\"><numFmts count=\"{num_count}\">{nums}</numFmts><fonts count=\"{font_count}\">{fonts}</fonts><fills count=\"{fills_count}\">{fills}</fills><borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs><cellXfs count=\"{n}\">{xfs}</cellXfs><cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles></styleSheet>"
    ))
}
struct Writer<'a> {
    project: &'a Project,
    names: Vec<String>,
    paints: Vec<Paint>,
    skipped: [bool; 4],
}
impl Writer<'_> {
    fn cell(&mut self, i: usize, at: Pos, slot: u32) -> Written<String> {
        let p = self.project;
        let t = &p.tables[i];
        // All of a merged cell looks like its first, which alone has the content.
        let (part, at) = (at, t.holder(at));
        let slot = if part.row == at.row {
            slot
        } else {
            t.row_slot(at.row)
        };
        let value = if t.failed && at != Pos::new(0, 0) {
            Value::Empty
        } else {
            p.results.value(i, at)
        };
        let input = t.sheet.input(at);
        let mut style = t.sheet.style(at);
        if !t.rules.is_empty() {
            t.highlighter(&p.results, i)(at, &value, &p.results.display(i, at), &mut style);
        }
        if matches!(style.format, Format::Auto | Format::Menu(_)) {
            style.format = p.results.format(i, at);
        }
        style.align = Some(view::alignment(style.align, &value));
        style.wrap |= input.contains('\n');
        let theme = theme(false, false);
        let fill = style.fill.map(|f| theme.fill(f)).or_else(|| {
            if (t.sheet.header && at.row == 0) || (t.header_col && at.col == 0) {
                Some(theme.fill(t.tint))
            } else if t.is_footer(at.row) {
                Some(theme.bg.mix(theme.fill(t.tint), 0.6))
            } else if t.banded && slot % 2 == 0 {
                Some(theme.bg.mix(theme.fill(t.tint), 0.42))
            } else {
                None
            }
        });
        let ink = match (&value, style.color) {
            (Value::Err(_), _) => theme.danger,
            (_, Some(f)) => theme.ink(f),
            _ => theme.text_on(style.fill),
        };
        let code = text(&number_format(style, &value))?;
        let index = share(&mut self.paints, (style, fill.map(rgb), rgb(ink), code));
        if self.paints.len() > 60_000 {
            return Err(LARGE);
        }
        if part != at {
            return cell(part, &Value::Empty, None, index, style.format);
        }
        let is_formula =
            !t.failed && t.pivot.is_none() && t.sheet.cell(at).is_some_and(|c| c.is_formula());
        let f = is_formula
            .then(|| formula_at(input, p, i, at, &self.names))
            .flatten()
            .filter(|_| !matches!(value, Value::Err(ErrorKind::Name | ErrorKind::Circular)));
        self.skipped[3] |= is_formula && f.is_none();
        self.skipped[1] |= t.sheet.cell(at).is_some_and(|c| c.note.is_some());
        cell(at, &value, f.as_deref(), index, style.format)
    }
    fn sheet(&mut self, i: usize) -> Written<String> {
        let p = self.project;
        let t = &p.tables[i];
        self.skipped[2] |= !t.rules.is_empty();
        let last = Pos::new(t.cols - 1, t.rows - 1);
        let grid = u8::from(t.gridlines);
        let mut out = String::new();
        append!(out => "<worksheet xmlns=\"{NS}\"><dimension ref=\"A1:{last}\"/><sheetViews><sheetView workbookViewId=\"0\" showGridLines=\"{grid}\">");
        if t.freeze_col || t.freeze_row {
            let (x, y) = (u8::from(t.freeze_col), u8::from(t.freeze_row));
            let top = Pos::new(x.into(), y.into());
            let pane = match (x, y) {
                (1, 1) => "bottomRight",
                (1, _) => "topRight",
                _ => "bottomLeft",
            };
            append!(out => "<pane xSplit=\"{x}\" ySplit=\"{y}\" topLeftCell=\"{top}\" activePane=\"{pane}\" state=\"frozen\"/>");
        }
        let h = view::CELL_H;
        append!(out => "</sheetView></sheetViews><sheetFormatPr defaultRowHeight=\"{h}\"/><cols>");
        for c in 0..t.cols {
            let width = t.sheet.width(c) * 4.0 / 30.0;
            let col = c + 1;
            let hidden = u8::from(t.hidden_cols.contains(&c));
            append!(out => "<col min=\"{col}\" max=\"{col}\" width=\"{width}\" customWidth=\"1\" hidden=\"{hidden}\"/>");
        }
        out += "</cols><sheetData>";
        for r in 0..t.rows {
            let row = r + 1;
            let height = t.heights.get(&r).or(t.fitted.get(&r)).copied().unwrap_or(h);
            if height > 409.0 {
                return Err(
                    "Excel supports row heights up to 409 points. Make these rows shorter.",
                );
            }
            let slot = t.row_slot(r);
            let hidden = u8::from(!t.row_visible(r));
            append!(out => "<row r=\"{row}\" ht=\"{height}\" customHeight=\"1\" hidden=\"{hidden}\">");
            for c in 0..t.cols {
                out += &self.cell(i, Pos::new(c, r), slot)?;
            }
            out += "</row>";
        }
        out += "</sheetData>";
        let merged: Vec<_> = t.merges.iter().collect();
        if !merged.is_empty() {
            let count = merged.len();
            append!(out => "<mergeCells count=\"{count}\">");
            for area in merged {
                append!(out => "<mergeCell ref=\"{area}\"/>");
            }
            out += "</mergeCells>";
        }
        Ok(out + "</worksheet>")
    }
}
pub(super) fn workbook(p: &Project) -> Written<(Vec<u8>, String)> {
    if p.tables.is_empty() {
        return Err("Add a table before exporting to Excel.");
    }
    let mut writer = Writer {
        project: p,
        names: sheet_names(&p.tables),
        paints: vec![(Style::default(), None, 0x1d1d1f, "General".into())],
        skipped: [!p.charts.is_empty(), false, false, false],
    };
    let (mut entries, mut sheets, mut rels, mut types) =
        (vec![], String::new(), String::new(), String::new());
    for i in 0..p.tables.len() {
        let id = i + 1;
        let name = text(&writer.names[i])?;
        entries.push((format!("xl/worksheets/sheet{id}.xml"), writer.sheet(i)?));
        append!(sheets => "<sheet name=\"{name}\" sheetId=\"{id}\" r:id=\"rId{id}\"/>");
        append!(rels => "<Relationship Id=\"rId{id}\" Type=\"{REL}/worksheet\" Target=\"worksheets/sheet{id}.xml\"/>");
        append!(types => "<Override PartName=\"/xl/worksheets/sheet{id}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>");
    }
    let id = p.tables.len() + 1;
    append!(rels => "<Relationship Id=\"rId{id}\" Type=\"{REL}/styles\" Target=\"styles.xml\"/>");
    let package = "http://schemas.openxmlformats.org/package/2006";
    entries.push(("xl/workbook.xml".into(), format!("<workbook xmlns=\"{NS}\" xmlns:r=\"{REL}\"><workbookPr date1904=\"0\"/><bookViews><workbookView/></bookViews><sheets>{sheets}</sheets><calcPr calcId=\"0\" fullCalcOnLoad=\"1\"/></workbook>")));
    entries.push((
        "xl/_rels/workbook.xml.rels".into(),
        format!("<Relationships xmlns=\"{package}/relationships\">{rels}</Relationships>"),
    ));
    entries.push(("_rels/.rels".into(), format!("<Relationships xmlns=\"{package}/relationships\"><Relationship Id=\"rId1\" Type=\"{REL}/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>")));
    entries.push(("[Content_Types].xml".into(), format!("<Types xmlns=\"{package}/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/><Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/>{types}</Types>")));
    entries.push(("xl/styles.xml".into(), styles(&writer.paints)?));
    let limits = [
        match p.images().next() {
            Some(_) => " Charts, text boxes and images aren’t included.",
            None => " Charts and text boxes aren’t included.",
        },
        " Notes aren’t included.",
        " Highlighting was exported as colors, not rules.",
        " Some formulas were exported as values.",
    ];
    let mut notice: String = limits
        .into_iter()
        .zip(writer.skipped)
        .map(|(text, skipped)| if skipped { text } else { "" })
        .collect();
    if p.tables.iter().any(|t| {
        t.sheet.cells().iter().any(|(_, c)| {
            c.style
                .borders
                .into_iter()
                .flatten()
                .any(|b| b.line != crate::engine::borders::Line::None)
        })
    }) {
        notice += " Cell borders aren’t included.";
    }
    Ok((zip(entries)?, notice))
}
fn crc(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for b in bytes {
        crc ^= u32::from(*b);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}
fn push(out: &mut Vec<u8>, fields: &[u32], size: usize) {
    for n in fields {
        out.extend_from_slice(&n.to_le_bytes()[..size]);
    }
}
pub(super) fn zip(entries: Vec<(String, String)>) -> Written<Vec<u8>> {
    let count = u16::try_from(entries.len()).map_err(|_| LARGE)? as u32;
    let (mut out, mut dir) = (vec![], vec![]);
    for (name, text) in entries {
        let size = u32::try_from(text.len()).map_err(|_| LARGE)?;
        let offset = u32::try_from(out.len()).map_err(|_| LARGE)?;
        let length = u16::try_from(name.len()).map_err(|_| LARGE)? as u32;
        let crc = crc(text.as_bytes());
        push(&mut out, &[0x04034b50], 4);
        push(&mut out, &[20, 0x800, 0, 0, 33], 2);
        push(&mut out, &[crc, size, size], 4);
        push(&mut out, &[length, 0], 2);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(text.as_bytes());
        push(&mut dir, &[0x02014b50], 4);
        push(&mut dir, &[20, 20, 0x800, 0, 0, 33], 2);
        push(&mut dir, &[crc, size, size], 4);
        push(&mut dir, &[length, 0, 0, 0, 0], 2);
        push(&mut dir, &[0, offset], 4);
        dir.extend_from_slice(name.as_bytes());
    }
    let offset = u32::try_from(out.len()).map_err(|_| LARGE)?;
    let size = u32::try_from(dir.len()).map_err(|_| LARGE)?;
    if out.len() as u64 + dir.len() as u64 + 22 > u32::MAX as u64 {
        return Err(LARGE);
    }
    out.extend(dir);
    push(&mut out, &[0x06054b50], 4);
    push(&mut out, &[0, 0, count, count], 2);
    push(&mut out, &[size, offset], 4);
    push(&mut out, &[0], 2);
    Ok(out)
}
