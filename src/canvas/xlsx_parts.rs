//! Workbook parts and typed cells, without opening files or changing a canvas.

use super::xml;
use crate::engine::{
    Format, Pos, Style, Value, date,
    pattern::Pattern,
    value::{ErrorKind, literal_text},
};
use std::collections::BTreeMap;

pub(super) type Read<T> = Result<T, &'static str>;
pub(super) type Parts = BTreeMap<String, Vec<u8>>;
pub(super) const BAD: &str = "The Excel workbook has missing or damaged data.";

pub(super) fn part(parts: &Parts, path: &str, name: &str) -> Read<xml::Element> {
    let node = xml::read(parts.get(path).ok_or(BAD)?)?;
    node.named(name).then_some(node).ok_or(BAD)
}
pub(super) fn required<'a>(e: &'a xml::Element, name: &str) -> Read<&'a str> {
    e.attr(name).ok_or(BAD)
}
pub(super) fn integer(e: &xml::Element, name: &str, default: u32) -> Read<u32> {
    e.attr(name)
        .map_or(Ok(default), |n| n.parse().map_err(|_| BAD))
}
pub(super) fn yes(value: Option<&str>) -> bool {
    matches!(value, Some("1" | "true"))
}
pub(super) fn resolve(owner: &str, target: &str) -> Read<String> {
    if target.contains(['\\', ':', '\0']) {
        return Err(BAD);
    }
    let parent = owner.rsplit_once('/').map_or("", |(p, _)| p);
    let joined = if target.starts_with('/') {
        target.into()
    } else {
        format!("{parent}/{target}")
    };
    let mut pieces = vec![];
    for p in joined.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                pieces.pop().ok_or(BAD)?;
            }
            p => pieces.push(p),
        }
    }
    if pieces.is_empty() {
        return Err(BAD);
    }
    Ok(pieces.join("/"))
}
fn relationship_path(owner: &str) -> String {
    let (parent, name) = owner.rsplit_once('/').unwrap_or(("", owner));
    format!("{parent}/_rels/{name}.rels")
        .trim_start_matches('/')
        .to_owned()
}

/// Worksheets can have links to many unrelated resources. Only resolve classic notes.
pub(super) fn comments(parts: &Parts, owner: &str) -> Read<Option<String>> {
    let path = relationship_path(owner);
    if !parts.contains_key(&path) {
        return Ok(None);
    }
    let root = part(parts, &path, "Relationships")?;
    let mut links = root.all("Relationship").filter(|e| {
        e.attr("Type")
            .is_some_and(|kind| kind.ends_with("/comments"))
            && e.attr("TargetMode").unwrap_or("Internal") == "Internal"
    });
    let Some(link) = links.next() else {
        return Ok(None);
    };
    if links.next().is_some() {
        return Err(BAD);
    }
    resolve(owner, required(link, "Target")?).map(Some)
}

pub(super) fn relationships(
    parts: &Parts,
    owner: &str,
) -> Read<BTreeMap<String, (String, String)>> {
    let root = part(parts, &relationship_path(owner), "Relationships")?;
    let mut out = BTreeMap::new();
    for e in root.all("Relationship") {
        let id = required(e, "Id")?.to_owned();
        let target = if e.attr("TargetMode") == Some("External") {
            String::new()
        } else {
            resolve(owner, required(e, "Target")?)?
        };
        if out
            .insert(id, (required(e, "Type")?.into(), target))
            .is_some()
        {
            return Err(BAD);
        }
    }
    Ok(out)
}
pub(super) fn rich(e: &xml::Element) -> String {
    if e.named("t") {
        return e.text();
    }
    e.children
        .iter()
        .filter(|e| !e.named("rPh"))
        .map(rich)
        .collect()
}
pub(super) fn text(raw: &str) -> Read<String> {
    let mut words = vec![];
    let mut rest = raw;
    while !rest.is_empty() {
        let escaped = rest.as_bytes().get(..7).is_some_and(|s| {
            s.starts_with(b"_x") && s[6] == b'_' && s[2..6].iter().all(u8::is_ascii_hexdigit)
        });
        if escaped {
            words.push(u16::from_str_radix(&rest[2..6], 16).map_err(|_| BAD)?);
            rest = &rest[7..];
        } else {
            let c = rest.chars().next().ok_or(BAD)?;
            let mut bytes = [0; 2];
            words.extend_from_slice(c.encode_utf16(&mut bytes));
            rest = &rest[c.len_utf8()..];
        }
    }
    String::from_utf16(&words).map_err(|_| BAD)
}
pub(super) fn formats(root: &xml::Element) -> Read<Vec<Style>> {
    let mut custom = BTreeMap::new();
    for e in root
        .first("numFmts")
        .into_iter()
        .flat_map(|e| e.all("numFmt"))
    {
        let fmt = required(e, "formatCode")?;
        if fmt.len() > 1024 || custom.len() >= 256 {
            return Err(BAD);
        }
        if custom.insert(integer(e, "numFmtId", 0)?, fmt).is_some() {
            return Err(BAD);
        }
    }
    let mut out = vec![];
    for e in root.first("cellXfs").into_iter().flat_map(|e| e.all("xf")) {
        if out.len() >= 60_000 {
            return Err(BAD);
        }
        let id = integer(e, "numFmtId", 0)?;
        let code = match id {
            0 => Some("General"),
            1 => Some("0"),
            2 => Some("0.00"),
            3 => Some("#,##0"),
            4 => Some("#,##0.00"),
            5 | 6 => Some("$#,##0;($#,##0)"),
            7 | 8 => Some("$#,##0.00;($#,##0.00)"),
            9 => Some("0%"),
            10 => Some("0.00%"),
            11 => Some("0.00E+00"),
            12 => Some("# ?/?"),
            13 => Some("# ??/??"),
            14 => Some("m/d/yy"),
            15 => Some("d-mmm-yy"),
            16 => Some("d-mmm"),
            17 => Some("mmm-yy"),
            18 => Some("h:mm am/pm"),
            19 => Some("h:mm:ss am/pm"),
            20 => Some("h:mm"),
            21 => Some("h:mm:ss"),
            22 => Some("m/d/yy h:mm"),
            32 | 55 => Some("h:mm"),
            33 | 56 => Some("h:mm:ss"),
            37 | 38 => Some("#,##0;(#,##0)"),
            39 | 40 => Some("#,##0.00;(#,##0.00)"),
            41 => Some("#,##0;(#,##0)"),
            42 => Some("$#,##0;($#,##0)"),
            43 => Some("#,##0.00;(#,##0.00)"),
            44 => Some("$#,##0.00;($#,##0.00)"),
            45 => Some("mm:ss"),
            46 => Some("[h]:mm:ss"),
            47 => Some("mmss.0"),
            48 => Some("##0.0E+0"),
            164.. => Some(*custom.get(&id).ok_or(BAD)?),
            _ => None,
        };
        let code = custom.get(&id).copied().or(code);
        let format = code.map_or_else(
            || {
                if matches!(id, 27..=36 | 50..=58) {
                    Format::Date
                } else {
                    Format::Auto
                }
            },
            |p| Format::Custom(Pattern::new(p)),
        );
        out.push(Style {
            format,
            ..Default::default()
        });
    }
    if out.is_empty() {
        return Err(BAD);
    }
    Ok(out)
}
pub(super) fn position(raw: &str) -> Read<Pos> {
    let split = raw.find(|c: char| c.is_ascii_digit()).ok_or(BAD)?;
    let mut col = 0u32;
    if split == 0 || split > 3 {
        return Err(BAD);
    }
    for b in raw[..split].bytes() {
        if !b.is_ascii_alphabetic() {
            return Err(BAD);
        }
        col = col * 26 + u32::from(b.to_ascii_uppercase() - b'A') + 1;
    }
    let row: u32 = raw[split..].parse().map_err(|_| BAD)?;
    if col > 16_384 || !(1..=1_048_576).contains(&row) {
        return Err(BAD);
    }
    Ok(Pos::new(col - 1, row - 1))
}
pub(super) fn value(
    e: &xml::Element,
    strings: &[String],
    style: Style,
    later: bool,
) -> Read<Option<Value>> {
    let raw = e.first("v").map(xml::Element::text);
    if e.attr("t") == Some("inlineStr") {
        return e.first("is").map_or(Ok(Some(Value::Empty)), |s| {
            text(&rich(s)).map(|s| Some(Value::text(s)))
        });
    }
    let Some(raw) = raw else {
        return Ok(None);
    };
    if raw.is_empty() {
        return Ok(Some(if e.attr("t") == Some("str") {
            Value::text("")
        } else {
            Value::Empty
        }));
    }
    Ok(Some(match e.attr("t").unwrap_or("n") {
        "s" => Value::text(
            strings
                .get(raw.trim().parse::<usize>().map_err(|_| BAD)?)
                .ok_or(BAD)?
                .clone(),
        ),
        "str" => Value::text(text(&raw)?),
        "b" if matches!(raw.trim(), "0" | "1" | "true" | "false") => {
            Value::Bool(yes(Some(raw.trim())))
        }
        "e" => ErrorKind::ALL
            .iter()
            .find(|e| e.text() == raw)
            .map(|e| Value::Err(*e))
            .ok_or("This workbook contains an Excel error that Tables doesn’t support. Fix it in Excel first.")?,
        "d" => {
            let raw = raw.trim_end_matches('Z').replace('T', " ");
            Value::num(date::moment(&raw).map(|(d, t)| d + t).ok_or(BAD)?)
        }
        "n" => {
            let mut n: f64 = raw.trim().parse().map_err(|_| BAD)?;
            if !n.is_finite() {
                return Err(BAD);
            }
            let calendar = style.format.kind() == Format::Date
                && !matches!(style.format,
                Format::Custom(p) if date::elapsed(p.text()) || date::hours_only(p.text()) &&
                    date::pattern(0.0,p.text()) == date::pattern(7.0,p.text()));
            if calendar {
                if !later && (60.0..61.0).contains(&n) {
                    return Err("Excel’s February 29, 1900 is not a real date.");
                }
                n += if later {
                    1462.0
                } else {
                    f64::from(u8::from((1.0..60.0).contains(&n)))
                };
            }
            Value::num(n)
        }
        _ => return Err(BAD),
    }))
}
pub(super) fn input(v: &Value) -> String {
    match v {
        Value::Empty => String::new(),
        Value::Num(n) => n.to_string(),
        Value::Text(t) => literal_text(t),
        Value::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
        Value::Err(e) => format!("={}", e.text()),
        Value::Spark(_) => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::value::parse_literal;

    #[test]
    fn excel_parts_keep_real_values_dates_and_rich_text() {
        for (bytes, later, serial) in [
            (
                &include_bytes!("../../tests/fixtures/open-1900.xlsx")[..],
                false,
                46027.0,
            ),
            (
                &include_bytes!("../../tests/fixtures/open-1904.xlsx")[..],
                true,
                1462.0,
            ),
        ] {
            let parts = super::super::zipped::read(bytes).unwrap();
            let root = part(&parts, "xl/worksheets/data.xml", "worksheet").unwrap();
            let styles = formats(&part(&parts, "xl/styles.xml", "styleSheet").unwrap()).unwrap();
            let strings = vec!["007".into()];
            let mut values = BTreeMap::new();
            for row in root.first("sheetData").unwrap().all("row") {
                for e in row.all("c") {
                    let at = required(e, "r").unwrap();
                    let st = styles[integer(e, "s", 0).unwrap() as usize];
                    if let Some(v) = value(e, &strings, st, later).unwrap() {
                        if let Value::Err(error) = v {
                            assert!(matches!(crate::engine::parse::parse(&input(&v)[1..]),
                                Ok(crate::engine::parse::Expr::Err(e)) if e == error));
                        } else {
                            assert_eq!(parse_literal(&input(&v)).0, v);
                        }
                        values.insert(at, v);
                    }
                }
            }
            for (at, v) in [
                ("A2", Value::text("007")),
                ("B2", Value::num(0.125)),
                ("C2", Value::num(serial)),
                ("D2", Value::Bool(true)),
                ("E2", Value::Err(ErrorKind::Div0)),
                ("D3", Value::text("=SUM(1)")),
                ("E3", Value::text("_x0001_ & tea")),
            ] {
                assert_eq!(values.get(at), Some(&v));
            }
            assert_eq!(text("_xD83C__xDF75_").unwrap(), "🍵");
        }
    }

    #[test]
    fn excel_parts_follow_only_internal_relationships() {
        let parts =
            super::super::zipped::read(include_bytes!("../../tests/fixtures/open-1900.xlsx"))
                .unwrap();
        let links = relationships(&parts, "xl/workbook.xml").unwrap();
        assert_eq!(links["data"].1, "xl/worksheets/data.xml");
        assert_eq!(
            resolve("xl/workbook.xml", "../worksheets/a.xml").unwrap(),
            "worksheets/a.xml"
        );
        assert_eq!(resolve("xl/workbook.xml", "/xl/a.xml").unwrap(), "xl/a.xml");
        for target in [
            "../../secret",
            "file:///secret",
            "https://example.com/a",
            "a\\b",
            "\0",
        ] {
            assert!(resolve("xl/workbook.xml", target).is_err());
        }
        let mut parts = Parts::new();
        let external = "<Relationships><Relationship Id='x' Type='link' Target='https://example.com' TargetMode='External'/></Relationships>";
        parts.insert("_rels/.rels".into(), external.as_bytes().to_vec());
        assert_eq!(relationships(&parts, "").unwrap()["x"].1, "");
        parts.insert(
            "_rels/.rels".into(),
            external
                .replace(
                    "</Relationships>",
                    "<Relationship Id='x' Type='link' Target='a'/></Relationships>",
                )
                .into_bytes(),
        );
        assert!(relationships(&parts, "").is_err());
    }

    #[test]
    fn excel_parts_optional_inline_and_cached_empty_strings_stay_distinct() {
        for (raw, want) in [
            ("<c t='inlineStr'/>", Value::Empty),
            ("<c t='inlineStr'><is><t/></is></c>", Value::text("")),
            ("<c t='str'><v/></c>", Value::text("")),
        ] {
            let e = xml::read(raw.as_bytes()).unwrap();
            assert_eq!(value(&e, &[], Style::default(), false).unwrap(), Some(want));
        }
        assert_eq!(parse_literal(&input(&Value::text(""))).0, Value::text(""));
    }

    #[test]
    fn excel_parts_localized_clock_formats_do_not_move_to_1904_dates() {
        let raw = "<styleSheet><cellXfs><xf numFmtId='32'/><xf numFmtId='33'/><xf numFmtId='55'/><xf numFmtId='56'/></cellXfs></styleSheet>";
        let styles = formats(&xml::read(raw.as_bytes()).unwrap()).unwrap();
        let e = xml::read(b"<c><v>0.5</v></c>").unwrap();
        for st in styles {
            assert_eq!(value(&e, &[], st, true).unwrap(), Some(Value::num(0.5)));
        }
    }

    #[test]
    fn excel_parts_unrepresentable_errors_are_refused_not_changed_to_text() {
        let e = xml::read(b"<c t='e'><v>#NULL!</v></c>").unwrap();
        assert!(value(&e, &[], Style::default(), false).is_err());
        let e = xml::read(b"<c t='e'><v>#DIV/0!</v></c>").unwrap();
        let v = value(&e, &[], Style::default(), false).unwrap().unwrap();
        assert!(matches!(
            crate::engine::parse::parse(&input(&v)[1..]),
            Ok(crate::engine::parse::Expr::Err(ErrorKind::Div0))
        ));
    }

    #[test]
    fn excel_parts_refuse_damaged_values_and_keep_date_epochs_separate() {
        let st = Style {
            format: Format::Date,
            ..Default::default()
        };
        for (raw, later, want) in [
            ("1", false, 2.0),
            ("59", false, 60.0),
            ("61", false, 61.0),
            ("0", true, 1462.0),
        ] {
            let e = xml::read(format!("<c><v>{raw}</v></c>").as_bytes()).unwrap();
            assert_eq!(value(&e, &[], st, later).unwrap(), Some(Value::num(want)));
        }
        for raw in [
            "<c><v>NaN</v></c>",
            "<c><v>inf</v></c>",
            "<c t='b'><v>2</v></c>",
            "<c t='s'><v>9</v></c>",
            "<c t='str'><v>_xD800_</v></c>",
        ] {
            assert!(
                value(
                    &xml::read(raw.as_bytes()).unwrap(),
                    &[],
                    Style::default(),
                    false
                )
                .is_err()
            );
        }
        for raw in ["A0", "XFE1", "A1048577", "100", "A-1"] {
            assert!(position(raw).is_err());
        }
        assert_eq!(position("XFD1048576").unwrap(), Pos::new(16383, 1048575));
        let e = xml::read(b"<c><v>60</v></c>").unwrap();
        assert!(value(&e, &[], st, false).is_err());
        let clock = Style {
            format: Format::Custom(Pattern::new("h:mm")),
            ..Default::default()
        };
        assert_eq!(value(&e, &[], clock, true).unwrap(), Some(Value::num(60.0)));
    }
}
