//! Address text and the original text of formulas.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use super::{
    eval::{Env, Res},
    functions::{Args, check_len},
    parse::Expr,
    refs::{Pos, Rect, col_name},
    value::{ErrorKind, Value},
};

#[derive(Default)]
pub(crate) struct References {
    pub inputs: BTreeMap<Pos, Arc<str>>,
    pub bands: Vec<Rect>,
    pub tables: Vec<(String, Rect)>,
    pub reads: BTreeMap<Pos, Vec<Rect>>,
    pub rows: Vec<(Rect, BTreeSet<u32>, Vec<bool>)>,
    /// Address-only reads do not participate in calculation order.
    pub addresses: BTreeMap<Pos, Vec<Rect>>,
    pub owners: BTreeMap<Pos, Pos>,
    /// Cells that are one. An array would be hidden in them.
    pub merged: Vec<Rect>,
}

fn integer(a: &Args<'_, '_>, i: usize, default: f64) -> Res<i64> {
    let n = a.num_or(i, default)?.trunc();
    if n.is_finite() && n.abs() < 1e9 {
        Ok(n as i64)
    } else {
        Err(ErrorKind::Value)
    }
}

pub(super) fn call(env: &Env<'_>, name: &str, args: &[Expr]) -> Res<Value> {
    let a = Args { env, args };
    match name {
        "ADDRESS" => {
            if !(2..=5).contains(&a.len()) {
                return Err(ErrorKind::Value);
            }
            let (row, col, absolute) = (
                integer(&a, 0, 0.0)?,
                integer(&a, 1, 0.0)?,
                integer(&a, 2, 1.0)?,
            );
            let (row_abs, col_abs) = (absolute <= 2, absolute == 1 || absolute == 3);
            let a1 = !a.has(3) || a.val(3)?.as_bool()?;
            let fits = |n: i64, max: i64, abs: bool| {
                if a1 || abs {
                    (1..=max).contains(&n)
                } else {
                    (-max + 1..max).contains(&n)
                }
            };
            if !fits(row, 1_048_576, row_abs)
                || !fits(col, 16_384, col_abs)
                || !(1..=4).contains(&absolute)
            {
                return Err(ErrorKind::Value);
            }
            let address = if a1 {
                format!(
                    "{}{}{}{}",
                    if col_abs { "$" } else { "" },
                    col_name(col as u32 - 1),
                    if row_abs { "$" } else { "" },
                    row
                )
            } else {
                let axis = |n, abs| {
                    if abs {
                        format!("{n}")
                    } else if n == 0 {
                        String::new()
                    } else {
                        format!("[{n}]")
                    }
                };
                format!("R{}C{}", axis(row, row_abs), axis(col, col_abs))
            };
            let table = if a.has(4) { a.text(4)? } else { String::new() };
            let text = if table.is_empty() {
                address
            } else {
                format!("'{}'::{address}", table.replace('\'', "''"))
            };
            check_len(text.len())?;
            Ok(Value::text(text))
        }
        "FORMULATEXT" => {
            if a.len() != 1 {
                return Err(ErrorKind::Value);
            }
            let range = a.range(0)?;
            if let Some(trace) = env.trace {
                trace.address(range);
            }
            let p = range.min;
            let input = env
                .references
                .inputs
                .get(&p)
                .map(|s| &**s)
                .or_else(|| {
                    env.sheet
                        .cell(p)
                        .filter(|c| c.is_formula())
                        .map(|c| &*c.input)
                })
                .ok_or(ErrorKind::NA)?;
            check_len(input.len())?;
            Ok(Value::text(input))
        }
        _ => Err(ErrorKind::Name),
    }
}
