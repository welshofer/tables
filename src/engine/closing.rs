//! Closing totals share one rule for summaries, charts and sorting.

use std::collections::BTreeSet;

use super::parse::Expr;
use super::{Pos, Rect, Sheet};

pub(super) fn row(
    sheet: &Sheet,
    area: Rect,
    expression: impl Fn(&str) -> Option<Expr>,
) -> Option<u32> {
    let last = sheet
        .cells()
        .iter()
        .filter(|(at, cell)| area.contains(**at) && !cell.input.trim().is_empty())
        .map(|(at, _)| at.row)
        .max()?;
    let first = area.min.row.max(u32::from(sheet.header));
    if last <= first {
        return None;
    }
    let label = (area.min.col..=area.max.col).any(|col| {
        matches!(
            sheet
                .input(Pos::new(col, last))
                .trim()
                .to_lowercase()
                .as_str(),
            "total" | "subtotal" | "grand total"
        )
    });
    let mut totals = BTreeSet::new();
    let mut beside = Vec::new();
    for col in area.min.col..=area.max.col {
        let at = Pos::new(col, last);
        let input = sheet.input(at).trim();
        if input.is_empty()
            || matches!(
                input.to_lowercase().as_str(),
                "total" | "subtotal" | "grand total"
            )
        {
            continue;
        }
        let cell = sheet.cell(at)?;
        if !cell.is_formula() {
            return None;
        }
        let expr = expression(input)?;
        if above(&expr, at) {
            let prior = sheet.input(Pos::new(col, last - 1));
            if !label && expression(prior).is_some_and(|e| above(&e, Pos::new(col, last - 1))) {
                return None;
            }
            totals.insert(col);
        } else {
            let mut refs = Vec::new();
            expr.each_ref(&mut |r| refs.push(r.rect()));
            if refs.is_empty()
                || refs.iter().any(|r| {
                    r.min.row != last
                        || r.max.row != last
                        || r.min.col < area.min.col
                        || r.max.col > area.max.col
                        || (r.min.col..=r.max.col).contains(&col)
                })
            {
                return None;
            }
            beside.push((col, refs));
        }
    }
    if totals.is_empty() {
        return None;
    }
    while !beside.is_empty() {
        let before = beside.len();
        beside.retain(|(col, refs)| {
            let columns: Vec<_> = refs.iter().flat_map(|r| r.min.col..=r.max.col).collect();
            if columns.iter().any(|c| totals.contains(c))
                && columns.iter().all(|c| {
                    totals.contains(c) || sheet.input(Pos::new(*c, last)).trim().is_empty()
                })
            {
                totals.insert(*col);
                false
            } else {
                true
            }
        });
        if before == beside.len() {
            return None;
        }
    }
    Some(last)
}

pub(crate) fn above(expr: &Expr, at: Pos) -> bool {
    let Expr::Call(name, args) = expr else {
        return false;
    };
    let ranges = if name == "SUBTOTAL" {
        match args.split_first() {
            Some((Expr::Num(code), ranges))
                if matches!(
                    *code,
                    1.0 | 2.0 | 4.0 | 5.0 | 9.0 | 101.0 | 102.0 | 104.0 | 105.0 | 109.0
                ) =>
            {
                ranges
            }
            _ => return false,
        }
    } else if matches!(name.as_str(), "SUM" | "AVERAGE" | "MIN" | "MAX" | "COUNT") {
        args.as_slice()
    } else {
        return false;
    };
    !ranges.is_empty()
        && ranges.iter().all(|arg| {
            let Expr::Ref(reference) = arg else {
                return false;
            };
            let r = reference.rect();
            r.min.col == at.col && r.max.col == at.col && r.max.row < at.row
        })
}
