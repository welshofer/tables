//! Reference totals preserve visibility and reuse the existing statistical functions.
use super::{
    eval::{Arg, Computed, Env, Res},
    functions::Args,
    parse::{self, Expr, Tok},
    value::{ErrorKind, Format, Value},
};

pub(super) fn compute(env: &Env<'_>, name: &str, args: &[Expr]) -> Res<Computed> {
    let a = Args { env, args };
    let subtotal = name == "SUBTOTAL";
    let start = if subtotal { 1 } else { 2 };
    if a.len() <= start || a.len() > 255 {
        return Err(ErrorKind::Value);
    }
    let code = a.num(0)?.trunc();
    let function = if subtotal && code >= 100.0 {
        code - 100.0
    } else {
        code
    };
    let most = if subtotal { 11.0 } else { 19.0 };
    if !(1.0..=most).contains(&function)
        || subtotal && code >= 100.0 && !(101.0..=111.0).contains(&code)
    {
        return Err(ErrorKind::Value);
    }
    let options = if subtotal { 0.0 } else { a.num(1)?.trunc() };
    if !(0.0..=7.0).contains(&options) || function >= 14.0 && a.len() != 4 {
        return Err(ErrorKind::Value);
    }
    let hidden = if subtotal {
        code >= 100.0
    } else {
        [1.0, 3.0, 5.0, 7.0].contains(&options)
    };
    let nested = subtotal || options < 4.0;
    let errors = !subtotal && [2.0, 3.0, 6.0, 7.0].contains(&options);
    let end = if function >= 14.0 { start + 1 } else { a.len() };
    let mut cells = vec![];
    let mut fallback = Format::Auto;
    for e in &args[start..end] {
        let arg = env.arg(e);
        if subtotal
            && let Arg::Val(Value::Err(e))
            | Arg::One(Computed {
                value: Value::Err(e),
                ..
            }) = &arg
        {
            return Err(*e);
        }
        if matches!(
            &arg,
            Arg::Val(Value::Err(ErrorKind::Array))
                | Arg::One(Computed {
                    value: Value::Err(ErrorKind::Array),
                    ..
                })
        ) {
            return Err(ErrorKind::Array);
        }
        let range = if let Arg::Range(r) = arg {
            Some(r)
        } else {
            None
        };
        if subtotal && range.is_none() {
            return Err(ErrorKind::Value);
        }
        let grid = env.grid(&arg)?;
        let range = range.map(|r| {
            if r.rows() >= super::refs::MAX_ROWS || r.cols() >= super::refs::MAX_COLS {
                env.clip(r).unwrap_or(super::Rect::cell(r.min))
            } else {
                r
            }
        });
        for (i, c) in grid.cells.iter().enumerate() {
            if fallback == Format::Auto && matches!(c.value, Value::Num(_)) {
                fallback = c.format;
            }
            if function != 3.0 && !matches!(c.value, Value::Num(_) | Value::Err(_)) {
                continue;
            }
            if errors && matches!(c.value, Value::Err(_)) {
                continue;
            }
            if let Some(r) = range {
                let at = super::Pos::new(
                    r.min.col + i as u32 % grid.cols,
                    r.min.row + i as u32 / grid.cols,
                );
                if env.references.rows.iter().any(|(band, manual, filtered)| {
                    band.contains(at)
                        && (filtered.get(at.row as usize).copied().unwrap_or(false)
                            || hidden && manual.contains(&at.row))
                }) {
                    continue;
                }
                if nested
                    && env.sheet.cell(at).is_some_and(|c| {
                        if !c.is_formula() {
                            return false;
                        }
                        parse::tokenize(&c.input).0.windows(2).any(|w| {
                            matches!(&w[0].tok,Tok::Name(n) if n == "SUBTOTAL" || n == "AGGREGATE")
                                && w[1].tok == Tok::Open
                        })
                    })
                {
                    continue;
                }
            }
            cells.push(c.clone());
        }
    }
    if cells.is_empty() {
        cells.push(Computed {
            value: Value::Empty,
            format: fallback,
        });
    }
    let names = [
        "AVERAGE",
        "COUNT",
        "COUNTA",
        "MAX",
        "MIN",
        "PRODUCT",
        "STDEV",
        "STDEVP",
        "SUM",
        "VAR",
        "VARP",
        "MEDIAN",
        "MODE",
        "LARGE",
        "SMALL",
        "PERCENTILE",
        "QUARTILE",
        "PERCENTILE.EXC",
        "QUARTILE.EXC",
    ];
    let mut args = vec![Expr::Cached(
        Arg::Grid(super::eval::Grid::new(1, cells)),
        None,
    )];
    if function >= 14.0 {
        args.push(a.args[3].clone());
    }
    let result = env.computed(&Expr::Call(names[function as usize - 1].into(), args));
    match result.value {
        Value::Err(e) => Err(e),
        _ => Ok(result),
    }
}
