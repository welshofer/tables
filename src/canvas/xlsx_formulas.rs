//! Formulas as Excel has them. What Excel would work out differently stays a value.

use super::xlsx::forbidden;
use super::{Project, names};
use crate::engine::eval::{Arg, Env, several};
use crate::engine::parse::{self, Expr, Op, Tok};
use crate::engine::value::ErrorKind;
use crate::engine::{
    Format, Pos, Value,
    arrays::{self, Grid},
    functions,
};

/// A formula in a workbook.
#[derive(Debug, PartialEq)]
pub(super) struct Formula {
    pub(super) text: String,
    /// Whether it works with lists of values. Any other formula only looks at single cells in Excel.
    pub(super) lists: bool,
}

/// What matters where a part of a formula is.
#[derive(Clone, Copy)]
struct Place {
    /// It can have several values here.
    range: bool,
    /// Whether the whole formula works with lists.
    lists: bool,
    /// Whether the result depends on it now. Not so in the branch that `IF` doesn't take.
    counts: bool,
    /// Whether a blank cell in a list is as good as a zero.
    zeros: bool,
}

/// Functions that always give a list, as those of the engine do.
fn listing(n: &str) -> bool {
    arrays::known(n)
        || matches!(
            n,
            "WRAPROWS" | "WRAPCOLS" | "EXPAND" | "FREQUENCY" | "TEXTSPLIT"
        )
}

pub(super) fn function(name: &str) -> Option<String> {
    let name = match functions::find(name)?.name {
        "COUNTUNIQUE" | "JOIN" | "SPARK" | "COLUMN" | "FORMULATEXT" | "ASEC" | "ASECH" | "ACSC"
        | "ACSCH" | "SUBTOTAL" | "AGGREGATE" | "REGEXMATCH" | "REGEXEXTRACT" | "REGEXREPLACE" => {
            return None;
        }
        "TEXTBETWEEN" => return None,
        "CHAR" => "UNICHAR",
        "DURATION" | "DUR2DAYS" | "DUR2HOURS" | "DUR2MILLISECONDS" | "DUR2MINUTES"
        | "DUR2SECONDS" | "DUR2WEEKS" | "STRIPDURATION" => return None,
        "CODE" => "UNICODE",
        "CONCATENATE" => "CONCAT",
        name => name,
    };
    let newer = "ACOT|ACOTH|ARABIC|BASE|BITAND|BITLSHIFT|BITOR|BITRSHIFT|BITXOR|CHOOSECOLS|CHOOSEROWS|COMBINA|CONCAT|COT|COTH|CSC|CSCH|DAYS|DECIMAL|DROP|EXPAND|GAMMA|HSTACK|IFNA|IFS|ISOWEEKNUM|LET|MAXIFS|MINIFS|PERMUTATIONA|SEC|SECH|SEQUENCE|SORTBY|SWITCH|TAKE|TEXTAFTER|TEXTBEFORE|TEXTJOIN|TEXTSPLIT|TOCOL|TOROW|UNICHAR|UNICODE|UNIQUE|VSTACK|WRAPCOLS|WRAPROWS|XLOOKUP|XMATCH|XOR";
    // Excel shows #NAME? for a newer function without this mark, and for an older one with it.
    let mark = match name {
        "FILTER" | "SORT" => "_xlfn._xlws.",
        "NETWORKDAYS.INTL" | "WORKDAY.INTL" => "",
        _ if name.contains('.') || newer.split('|').any(|n| n == name) => "_xlfn.",
        _ => "",
    };
    Some(format!("{mark}{name}"))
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

/// Excel takes only cells here, and calls a file with anything else damaged.
fn needs_cells(n: &str, i: usize) -> bool {
    match n {
        "COUNTIFS" => i % 2 == 0,
        "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS" => i == 0 || i % 2 == 1,
        "SUMIF" | "AVERAGEIF" => i == 0 || i == 2,
        "COUNTIF" | "COUNTBLANK" | "ROW" => i == 0,
        "RANK" | "RANK.AVG" => i == 1,
        _ => false,
    }
}

/// Whether Excel has the cells themselves here, too, and not a list of what is in them.
fn refers(e: &Expr, env: &Env<'_>) -> bool {
    match e {
        Expr::Ref(_) => true,
        Expr::Name(_) => matches!(env.arg(e), Arg::Range(_)),
        Expr::Call(n, a) => match &**n {
            "INDEX" => a.first().is_some_and(|e| refers(e, env)),
            "IF" | "CHOOSE" => a.iter().skip(1).all(|e| refers(e, env)),
            _ => false,
        },
        _ => false,
    }
}

/// Whether Excel also puts the first of two different texts before the second. Its language decides
/// where signs go, and it has digits before spaces.
fn alike(a: &str, b: &str) -> bool {
    let apart = a.chars().zip(b.chars()).find(|(a, b)| a != b);
    apart.is_none_or(|(a, b)| {
        let first = a.is_ascii_alphanumeric() || a == ' ' && b.is_ascii_alphabetic();
        first && b.is_ascii_alphanumeric()
    })
}

/// Whether this is something that a function passes on, which can be a list.
fn branch(n: &str, i: usize, count: usize) -> bool {
    match n {
        "IF" | "CHOOSE" => i > 0,
        "IFERROR" | "IFNA" => true,
        "IFS" => i % 2 == 1,
        "SWITCH" => i > 0 && (i % 2 == 0 || i + 1 == count),
        _ => false,
    }
}

/// Whether Excel gets the same from a function that takes and gives lists.
fn same_list(e: &Expr, n: &str, a: &[Expr], env: &Env<'_>, place: Place) -> bool {
    let sorted = |list: &Expr, col: Option<f64>| {
        let Ok(g) = env.grid(&env.arg(list)) else {
            return false;
        };
        let mut texts = vec![];
        for (i, c) in g.cells.iter().enumerate() {
            if col.is_some_and(|col| (i as u32 % g.cols + 1) != col.trunc() as u32) {
                continue;
            }
            match &c.value {
                // Excel passes over these two signs.
                Value::Text(t) if t.is_ascii() && !t.contains(['-', '\'']) => {
                    texts.push(t.to_lowercase());
                }
                Value::Num(_) | Value::Bool(_) => {}
                _ => return false,
            }
        }
        texts.sort();
        texts.windows(2).all(|pair| alike(&pair[0], &pair[1]))
    };
    let order = |i: usize| match a.get(i) {
        None | Some(Expr::Missing) => true,
        // Written as a number.
        Some(Expr::Bool(_)) => n == "SORT",
        Some(e) => matches!(env.eval(e), Value::Num(1.0 | -1.0)),
    };
    let same = match n {
        "SORT" if a.is_empty() => false,
        "SORT" => {
            // The functions here also take the cells to sort by.
            let col = match a.get(1) {
                None | Some(Expr::Missing) => Some(1.0),
                Some(e) if matches!(env.arg(e), Arg::Range(_) | Arg::Grid(_)) => None,
                Some(e) => env.eval(e).as_num().ok(),
            };
            // The fourth sorts columns by what is in a row.
            let key = col.filter(|_| a.len() < 4);
            a.len() <= 4 && col.is_some() && order(2) && sorted(&a[0], key)
        }
        "SORTBY" => (1..a.len())
            .step_by(2)
            .all(|i| order(i + 1) && sorted(&a[i], None)),
        _ => true,
    };
    let lists = |i: usize| match n {
        "SEQUENCE" | "TEXTSPLIT" => false,
        "HSTACK" | "VSTACK" | "FREQUENCY" => true,
        "FILTER" => i < 2,
        "SORTBY" => i == 0 || i % 2 == 1,
        _ => i == 0,
    };
    // Excel makes zeros of blank cells in a list, and has other errors for one without anything.
    let result = match env.arg(e) {
        Arg::Val(Value::Err(_)) => false,
        result => env
            .grid(&result)
            .is_ok_and(|g| place.zeros || g.cells.iter().all(|c| c.value != Value::Empty)),
    };
    let part = |(i, e): (usize, &Expr)| {
        let place = Place {
            range: lists(i),
            zeros: place.zeros || i > 0,
            ..place
        };
        exact(e, place, env)
    };
    same && result && a.iter().enumerate().all(part)
}

fn exact(e: &Expr, place: Place, env: &Env<'_>) -> bool {
    let Place {
        range,
        lists,
        counts,
        zeros,
    } = place;
    let here = |range: bool| Place { range, ..place };
    let size = |e: &Expr| match env.arg(e) {
        Arg::Range(r) => Some((r.cols(), r.rows())),
        a => env.grid(&a).ok().map(|g| (g.cols, g.rows())),
    };
    // Other functions give a list for a list, which these here don't.
    if lists && !range && several(&env.arg(e)) {
        return false;
    }
    match e {
        Expr::Call(n, a)
            if n == "XMATCH"
                && !lists
                && a.iter().take(2).any(|e| matches!(env.arg(e), Arg::Grid(_))) =>
        {
            false
        }
        Expr::Apply(_, _) => false,
        Expr::Call(n, _) if crate::engine::lambda::known(n) => false,
        Expr::Call(n, _) if n == "SPLIT" => false,
        Expr::Ref(r) => range || r.rect().is_single(),
        Expr::Name(_) => !matches!(env.arg(e), Arg::Range(r) if !range && !r.is_single()),
        Expr::Neg(a) | Expr::Plus(a) | Expr::Percent(a) => exact(a, here(lists), env),
        Expr::Binary(op, a, b) => {
            let here = Place {
                range: lists,
                zeros: matches!(op, Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Pow),
                ..place
            };
            // Excel also combines lists of different sizes.
            let fits = [size(a), size(b)].contains(&Some((1, 1))) || size(a) == size(b);
            let fits = fits || !lists;
            fits && exact(a, here, env) && exact(b, here, env)
        }
        Expr::Call(n, a) if listing(n) => lists && same_list(e, n, a, env, place),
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
            let least = match &**n {
                "SUMPRODUCT" => 1,
                _ => fields.clone().filter(|s| !s.contains('[')).count(),
            };
            let most = fields.count();
            if a.len() < least || a.len() > 255 || (!f.args.contains('…') && a.len() > most) {
                return false;
            }
            if n == "LET" {
                let safe = std::cell::Cell::new(true);
                let bound = env.naming(a, |env, value| {
                    let here = Place {
                        range: true,
                        zeros: false,
                        ..place
                    };
                    safe.set(safe.get() && exact(value, here, env));
                    let list = match env.arg(value) {
                        a @ Arg::Range(_) if !refers(value, env) => env.grid(&a).map(Arg::Grid),
                        a => Ok(a),
                    };
                    let list = list.unwrap_or_else(|e| Arg::Val(Value::Err(e)));
                    (list, env.format_of(value))
                });
                return safe.get() && bound.is_ok_and(|(env, last)| exact(last, place, &env));
            }
            // One value for each argument, or several where the functions here take a list.
            let spread = |i: usize| takes_range(n, i) || lists && branch(n, i, a.len());
            let cells = |e| matches!(env.arg(e), Arg::Range(_)) && refers(e, env);
            let values: Vec<_> = a.iter().map(|e| env.eval(e)).collect();
            let value = |i: usize| values.get(i).cloned().unwrap_or(Value::Empty);
            let paired = matches!(&**n, "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS");
            // Whole rows and columns end where the used cells do.
            let clipped = a.get(usize::from(paired)).is_some_and(|e| {
                let part =
                    matches!(e, Expr::Ref(r) if r.start.row.is_some() && r.start.col.is_some());
                !part && matches!(env.arg(e), Arg::Range(r) if env.clip(r) != Some(r))
            });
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
            // An empty text finds a blank cell only here.
            let found_blank = counts
                && matches!(value(0), Value::Text(t) if t.is_empty())
                && !matches!(env.eval(e), Value::Err(_));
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
                "DATEVALUE" | "TIMEVALUE" => !counts || !matches!(value(0), Value::Num(_) | Value::Bool(_) | Value::Empty),
                "DAY" | "MONTH" | "YEAR" => !counts || value(0).as_num() != Ok(0.0),
                "TEXT" => {
                    let format = value(1).as_text().unwrap_or_default();
                    let format = crate::engine::pattern::zero_section(&format);
                    // Seven has zero's weekday and time, but different calendar fields.
                    !counts || value(0).as_num() != Ok(0.0) ||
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
                    (lists || (1..a.len()).all(|i| value(i).as_num().map_or(true, |n| n.trunc() != 0.0)))
                        && (a.len() == 3 || size(&a[0]).is_some_and(|(w, h)| w == 1 || h == 1))
                }
                "XLOOKUP" => {
                    (a.len() < 6 || matches!(a[5], Expr::Missing) || matches!(value(5), Value::Num(1.0 | -1.0)))
                        && size(&a[1]).zip(size(&a[2])).is_some_and(|((w, h), (across, down))| {
                            let whole = (w, h) != (1, 1) && (w == 1 && h == down || h == 1 && w == across);
                            (w == 1 || h == 1) && (across <= w && down <= h || lists && whole)
                        })
                        && !found_blank
                }
                "XMATCH" => {
                    (a.len() < 4 || matches!(a[3], Expr::Missing) || matches!(value(3), Value::Num(1.0 | -1.0)))
                        && !found_blank
                }
                "LOOKUP" => a.len() < 3 || size(&a[1]) == size(&a[2]),
                _ => true,
            };
            valid
                && a.iter().enumerate().all(|(i, e)| {
                    let criteria = n == "COUNTIFS" && i % 2 == 1
                        || matches!(&**n, "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS")
                            && i > 1
                            && i % 2 == 0;
                    let active = counts
                        && (n != "IF"
                            || i == 0
                            || value(0).as_bool().ok().map(|b| 1 + usize::from(!b)) == Some(i));
                    let here = Place {
                        range: spread(i),
                        lists,
                        counts: active,
                        zeros: matches!(&**n, "SUM" | "SUMSQ" | "SUMPRODUCT")
                            || zeros && branch(n, i, a.len()),
                    };
                    (!criteria || value(i) != Value::Empty && !empty_text(i))
                        && (!needs_cells(n, i) || cells(e))
                        && exact(e, here, env)
                })
        }
        _ => true,
    }
}

// Filtered rows become hidden rows in Excel. Only the 100-series codes
// skip both, and an inner total exported as a value would be counted twice.
fn visible_total(
    p: &Project,
    owner: usize,
    at: Pos,
    args: &[Expr],
    refs: &[names::ReferenceSpan],
) -> bool {
    let [Expr::Num(code), Expr::Ref(_)] = args else {
        return false;
    };
    let [source] = refs else { return false };
    let t = &p.tables[owner];
    let r = source.reference.rect();
    let numeric = |cell| {
        p.results.format(owner, cell).kind() != Format::Date
            && matches!(p.results.value(owner, cell), Value::Num(n) if n.is_finite())
    };
    matches!(*code, 101.0 | 102.0 | 104.0 | 105.0 | 109.0)
        && source.name.is_none()
        && source.reference.end.is_some()
        && r.min.col == at.col
        && r.max.col == at.col
        && r.max.row < at.row
        && t.merges.touching(r).next().is_none()
        && numeric(at)
        && r.iter().all(|cell| {
            !t.sheet.cell(cell).is_some_and(|c| c.is_formula())
                && p.results.area(owner, cell).is_single()
                && (numeric(cell) || p.results.value(owner, cell) == Value::Empty)
        })
}

#[cfg(test)]
pub(super) fn formula(input: &str, p: &Project, owner: usize, sheets: &[String]) -> Option<String> {
    formula_at(input, p, owner, Pos::new(0, 0), sheets).map(|f| f.text)
}
pub(super) fn formula_at(
    input: &str,
    p: &Project,
    owner: usize,
    at: Pos,
    sheets: &[String],
) -> Option<Formula> {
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
    let mut lists = false;
    let mut subtotal = false;
    let same = p.results.inspect(&p.tables, owner, at, input, |expr, env| {
        if let Expr::Call(name, args) = expr
            && name == "SUBTOTAL"
        {
            subtotal = visible_total(p, owner, at, args, &refs);
            return subtotal;
        }
        let place = Place {
            range: false,
            lists,
            counts: true,
            zeros: false,
        };
        let result = env.arg(expr);
        if !several(&result) && exact(expr, place, env) {
            return true;
        }
        lists = true;
        let t = &p.tables[owner];
        // Excel has room for what goes beyond the table here.
        let fits = |g: &Grid| at.col + g.cols <= t.cols && at.row + g.rows() <= t.rows;
        let full = |g: &Grid| g.cells.iter().all(|c| c.value != Value::Empty);
        let here = Place {
            range: true,
            lists,
            ..place
        };
        env.grid(&result).is_ok_and(|g| fits(&g) && full(&g)) && exact(expr, here, env)
    });
    if !same {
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
            Tok::Name(n) if matches!(n.as_str(), "TRUE" | "FALSE") => {
                let alone = [i.wrapping_sub(1), i + 1].into_iter().all(|i| {
                    let beside = tokens.get(i).map(|t| &t.tok);
                    matches!(beside, Some(Tok::Comma | Tok::Close))
                });
                match calls.last() {
                    // Up or down.
                    Some((Tok::Name(call), 2)) if call == "SORT" && alone => {
                        if n == "TRUE" { "1" } else { "-1" }.into()
                    }
                    _ => n.clone(),
                }
            }
            Tok::Name(n) if called && subtotal && n == "SUBTOTAL" => n.clone(),
            Tok::Name(n) if called => function(n)?,
            Tok::Name(n) if given.iter().any(|g| names::same(n, g)) => {
                format!("_xlpm.{}", &input[token.span.clone()])
            }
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
    let text = out[1..].to_owned();
    (text.encode_utf16().count() <= 8192).then_some(Formula { text, lists })
}
