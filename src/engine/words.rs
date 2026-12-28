//! Functions about text, kinds of values and finding a value in a list.

use std::collections::HashSet;

use super::eval::Computed;
use super::functions::{Args, Seek, check_len};
use super::refs::Pos;
use super::value::{ErrorKind, Format, Value, display, grouped, round_half_up};

type Res<T> = Result<T, ErrorKind>;

/// A number rounded to `places`, which may count tens and hundreds with a minus.
fn rounded(a: &Args<'_, '_>) -> Res<(f64, u8)> {
    let places = a.num_or(1, 2.0)?.trunc().clamp(-300.0, 100.0);
    Ok((
        round_half_up(a.num(0)?, places as i32),
        places.max(0.0) as u8,
    ))
}

/// Replaces only the `nth` place where `from` appears, or all of them without one.
fn substitute(s: &str, from: &str, to: &str, nth: Option<usize>) -> Res<String> {
    let Some(nth) = nth else {
        check_len(s.len() + s.matches(from).count().saturating_mul(to.len()))?;
        return Ok(s.replace(from, to));
    };
    Ok(match s.match_indices(from).nth(nth - 1) {
        Some((at, _)) => [&s[..at], to, &s[at + from.len()..]].concat(),
        None => s.into(),
    })
}

pub(super) fn call(a: &Args<'_, '_>, name: &str) -> Option<Res<Value>> {
    let text = |s: String| {
        check_len(s.len())?;
        Ok(Value::text(s))
    };
    let kind = |is: fn(&Value) -> bool| a.raw(0).map(|v| Value::Bool(is(&v)));
    Some(match name {
        // Kinds of values
        "ISERR" => kind(|v| matches!(v, Value::Err(e) if *e != ErrorKind::NA)),
        "ISNA" => kind(|v| *v == Value::Err(ErrorKind::NA)),
        "ISLOGICAL" => kind(|v| matches!(v, Value::Bool(_))),
        "ISNONTEXT" => kind(|v| !matches!(v, Value::Text(_))),
        "ISEVEN" | "ISODD" => (|| {
            let odd = a.num(0)?.trunc().rem_euclid(2.0) == 1.0;
            Ok(Value::Bool(odd == (name == "ISODD")))
        })(),
        "XOR" => a
            .bools()
            .map(|all| Value::Bool(all.iter().filter(|b| **b).count() % 2 == 1)),
        "N" => a.val(0).map(|v| match v {
            Value::Num(_) | Value::Bool(_) => Value::num(v.as_num().unwrap_or_default()),
            _ => Value::Num(0.0),
        }),
        "T" => a.val(0).map(|v| match v {
            Value::Text(_) => v,
            _ => Value::text(""),
        }),
        "COUNTUNIQUE" => (|| {
            let mut seen = HashSet::new();
            for v in a.values(0) {
                seen.insert(match v {
                    Value::Num(n) => (true, (n + 0.0).to_bits(), "".into()),
                    v => (matches!(v, Value::Bool(_)), 0, v.as_text()?),
                });
            }
            Ok(Value::Num(seen.len() as f64))
        })(),

        // Text
        "CHAR" => (|| {
            let code = a.num(0)?.trunc();
            let known = (1.0..=1_114_111.0).contains(&code);
            let char = known.then(|| char::from_u32(code as u32)).flatten();
            text(char.ok_or(ErrorKind::Num)?.into())
        })(),
        "CODE" => a.text(0).and_then(|s| {
            let first = s.chars().next().ok_or(ErrorKind::Value)?;
            Ok(Value::Num(f64::from(u32::from(first))))
        }),
        "CLEAN" => a
            .text(0)
            .and_then(|s| text(s.chars().filter(|c| !c.is_ascii_control()).collect())),
        "DOLLAR" => rounded(a)
            .and_then(|(n, places)| text(display(&Value::num(n), Format::Currency, Some(places)))),
        "FIXED" => (|| {
            let ((n, places), plain) = (rounded(a)?, a.has(2) && a.val(2)?.as_bool()?);
            let s = grouped(n, usize::from(places));
            text(if plain { s.replace(',', "") } else { s })
        })(),
        "JOIN" => a
            .text(0)
            .and_then(|between| text(a.joined(1, &between, false)?)),
        "TEXTJOIN" => (|| {
            let (between, skip) = (a.text(0)?, a.val(1)?.as_bool()?);
            text(a.joined(2, &between, skip)?)
        })(),
        "REPLACE" => (|| {
            let (s, new) = (a.text(0)?, a.text(3)?);
            let (start, count) = (a.int(1)?, a.int(2)?);
            if start < 1 || count < 0 {
                return Err(ErrorKind::Value);
            }
            let start = start as usize - 1;
            let before = s.chars().take(start);
            let after = s.chars().skip(start + count as usize);
            text(before.chain(new.chars()).chain(after).collect())
        })(),
        "SUBSTITUTE" => (|| {
            let (s, from, to) = (a.text(0)?, a.text(1)?, a.text(2)?);
            let nth = a.has(3).then(|| a.int(3)).transpose()?;
            let nth = nth.map(|n| {
                usize::try_from(n)
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or(ErrorKind::Value)
            });
            match from.is_empty() {
                true => text(s),
                false => text(substitute(&s, &from, &to, nth.transpose()?)?),
            }
        })(),

        // Finding a value
        "XMATCH" => (|| {
            let seek = Seek::new(a.num_or(2, 0.0)?, a.num_or(3, 1.0)?)?;
            let at = a.seek(&a.val(0)?, a.range(1)?, seek)?;
            Ok(Value::Num(f64::from(at) + 1.0))
        })(),
        "XLOOKUP" => xlookup(a).map(|c| c.value),
        "LOOKUP" => (|| {
            let want = a.val(0)?;
            let mut keys = a.range(1)?;
            let mut results = keys;
            if a.has(2) {
                results = a.range(2)?;
                if results.cols() != 1 && results.rows() != 1 {
                    return Err(ErrorKind::Value);
                }
            } else if keys.cols() > keys.rows() {
                // The first row holds the values to find and the last one the results.
                keys.max.row = keys.min.row;
                results.min.row = results.max.row;
            } else {
                keys.max.col = keys.min.col;
                results.min.col = results.max.col;
            }
            Ok(a.along(results, a.position(&want, keys, true)?))
        })(),
        _ => return None,
    })
}

pub(super) fn xlookup(a: &Args<'_, '_>) -> Res<Computed> {
    let (keys, results) = (a.range(1)?, a.range(2)?);
    if (keys.cols(), keys.rows()) != (results.cols(), results.rows()) {
        return Err(ErrorKind::Value);
    }
    let seek = Seek::new(a.num_or(4, 0.0)?, a.num_or(5, 1.0)?)?;
    match a.seek(&a.val(0)?, keys, seek) {
        Ok(at) => {
            let p = if results.cols() == 1 {
                Pos::new(results.min.col, results.min.row + at)
            } else {
                Pos::new(results.min.col + at, results.min.row)
            };
            Ok(Computed {
                value: a.along(results, at),
                format: a.env.values.get(&p).map_or(Format::Auto, |c| c.format),
            })
        }
        Err(_) if a.has(3) => {
            a.env.control(|| Ok(()))?;
            Ok(a.env.computed(&a.args[3]))
        }
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use crate::engine::{Calc, Pos, Sheet};

    fn check(cases: &[(&str, &str)]) {
        let mut s = Sheet::default();
        let column = ["10", "20", "20", "", "red", "Red", "40"];
        for (row, input) in column.into_iter().enumerate() {
            s.enter(Pos::new(0, row as u32), input);
            s.enter(Pos::new(1, row as u32), &format!("row {}", row + 1));
        }
        for (row, input) in ["a~x", "a*", "?~z"].into_iter().enumerate() {
            s.enter(Pos::new(2, row as u32), input);
        }
        for (formula, expected) in cases {
            s.enter(Pos::new(3, 0), formula);
            let mut calc = Calc::default();
            calc.run(&s, 46_000.0);
            assert_eq!(calc.display(&s, Pos::new(3, 0)), *expected, "{formula}");
        }
    }

    #[test]
    fn kinds_of_values_are_told_apart() {
        check(&[
            ("=ISERR(1/0)", "TRUE"),
            ("=ISERR(NA())", "FALSE"),
            ("=ISNA(MATCH(99,A1:A3,0))", "TRUE"),
            ("=ISLOGICAL(1=1)", "TRUE"),
            ("=ISNONTEXT(A4)", "TRUE"),
            ("=ISEVEN(-2.9)", "TRUE"),
            ("=ISODD(-3)", "TRUE"),
            ("=ISODD(\"x\")", "#VALUE!"),
            ("=XOR(1=1,1=1,1=1)", "TRUE"),
            ("=XOR(1=1,1=1)", "FALSE"),
            ("=N(\"7\")+N(1=1)", "1"),
            ("=T(5)&T(\"a\")", "a"),
            ("=COUNTUNIQUE(A1:A7,\"20\")", "6"),
            (
                "=COUNTUNIQUE(0.000000010000001,0.000000010000002,0,TRUE)",
                "4",
            ),
        ]);
    }

    #[test]
    fn text_is_cut_joined_and_written_like_in_google_sheets() {
        check(&[
            ("=CHAR(65)&CHAR(8364)", "A€"),
            ("=CHAR(55296)", "#NUM!"),
            ("=CODE(\"€5\")", "8364"),
            ("=CLEAN(\"a\"&CHAR(10)&\"b\")", "ab"),
            ("=REPLACE(\"Größe 9\",3,2,\"-\")", "Gr-e 9"),
            ("=REPLACE(\"ab\",9,1,\"c\")", "abc"),
            ("=REPLACE(\"ab\",0,1,\"c\")", "#VALUE!"),
            ("=FIXED(1234.567)", "1,234.57"),
            ("=FIXED(1234.567,1,1=1)", "1234.6"),
            ("=FIXED(1250,-2)", "1,300"),
            ("=DOLLAR(-1234.5)", "-$1,234.50"),
            ("=JOIN(\"-\",A1:A5)", "10-20-20--red"),
            ("=JOIN(\"-\",A1:B2)", "10-row 1-20-row 2"),
            ("=TEXTJOIN(\"-\",1=0,A3:A5,\"x\")", "20--red-x"),
            ("=TEXTJOIN(\"-\",1=1,A3:A5,\"x\")", "20-red-x"),
            (
                "=TEXTJOIN(\"-\",1=1,A2:B2,A4:ZZ90000)",
                "20-row 2-row 4-red-row 5-Red-row 6-40-row 7",
            ),
            (
                "=JOIN(\"\",A1:B90000,\"!\")",
                "10row 120row 220row 3row 4redrow 5Redrow 640row 7!",
            ),
            ("=SUBSTITUTE(\"a-b-c\",\"-\",\"+\")", "a+b+c"),
            ("=SUBSTITUTE(\"a-b-c\",\"-\",\"+\",2)", "a-b+c"),
            ("=SUBSTITUTE(\"a-b-c\",\"-\",\"+\",3)", "a-b-c"),
            ("=SUBSTITUTE(\"a-b-c\",\"-\",\"+\",0)", "#VALUE!"),
        ]);
    }

    #[test]
    fn a_value_is_found_from_either_end_or_next_to_it() {
        check(&[
            ("=XMATCH(20,A1:A7)", "2"),
            ("=XMATCH(20,A1:A7,0,-1)", "3"),
            ("=XMATCH(25,A1:A7)", "#N/A"),
            ("=XMATCH(25,A1:A7,1)", "7"),
            ("=XMATCH(25,A1:A7,-1)", "2"),
            ("=XMATCH(\"r*\",A1:A7)", "#N/A"),
            ("=XMATCH(\"r*\",A1:A7,2,-1)", "6"),
            ("=XMATCH(25,A1:A7,5)", "#VALUE!"),
            ("=XMATCH(\"\",A1:A9)", "4"),
            ("=XMATCH(C9,A1:A9,0,-1)", "9"),
            ("=XMATCH(\"\",A1:A3)", "#N/A"),
            ("=COUNTIF(C1:C3,\"a~*\")", "1"),
            ("=XMATCH(\"~?~~*\",C1:C3,2)", "3"),
            ("=COUNTIF(C1:C3,\"a~~x\")+COUNTIF(C1:C3,\"a~x\")", "2"),
            ("=XLOOKUP(20,A1:A7,B1:B7,\"none\",0,-1)", "row 3"),
            ("=XLOOKUP(5,A1:A7,B1:B7,\"none\",-1)", "none"),
            ("=XLOOKUP(5,A1:A7,B1:B7,,1)", "row 1"),
            ("=LOOKUP(30,A1:A3,B1:B3)", "row 3"),
            ("=LOOKUP(15,A1:B3)", "row 1"),
            ("=LOOKUP(5,A1:B3)", "#N/A"),
            ("=LOOKUP(20,A1:A2,A1:B1)", "row 1"),
            ("=LOOKUP(20,A1:A2,A1:B2)", "#VALUE!"),
        ]);
    }
}
