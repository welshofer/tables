//! Eligibility for calculating a copy. Check the original Excel cells, before
//! unsupported cached formulas can be mistaken for numeric literals.

use super::{Format, Pos, REFRESH, Read, Table, Value, layout, xml};
use crate::engine::parse::{self, Expr, Op};
use std::collections::{BTreeMap, BTreeSet};

const INPUT: &str = "A formula needs a number, but an input is missing or not numeric. Recalculate and save the workbook in Excel first.";

fn places(e: &Expr) -> bool {
    let magnitude = match e {
        Expr::Neg(a) | Expr::Plus(a) => a.as_ref(),
        other => other,
    };
    matches!(magnitude, Expr::Num(n) if (0.0..=15.0).contains(n) && n.fract() == 0.0)
}

fn simple(e: &Expr, range: bool) -> bool {
    match e {
        Expr::Num(n) => n.is_finite(),
        Expr::Ref(r) => {
            r.start.col.is_some() && r.start.row.is_some() && (range || r.end.is_none())
        }
        Expr::Neg(a) | Expr::Plus(a) => simple(a, false),
        Expr::Binary(Op::Add | Op::Sub | Op::Mul | Op::Div, a, b) => {
            simple(a, false) && simple(b, false)
        }
        Expr::Call(name, args) if (1..=255).contains(&args.len()) => match name.as_str() {
            "ABS" | "INT" | "SIGN" | "TRUNC" if args.len() == 1 => simple(&args[0], false),
            "ROUND" | "ROUNDUP" | "ROUNDDOWN" | "TRUNC" => {
                matches!(args.as_slice(), [number, digits] if simple(number, false) && places(digits))
            }
            "SUM" | "AVERAGE" | "MIN" | "MAX" | "MEDIAN" | "PRODUCT" => {
                args.iter().all(|a| simple(a, true))
            }
            "SUMPRODUCT" if args.len() >= 2 => {
                let shape = |arg: &Expr| match arg {
                    Expr::Ref(r) if r.end.is_some() && simple(arg, true) => {
                        Some((r.rect().cols(), r.rect().rows()))
                    }
                    _ => None,
                };
                let first = shape(&args[0]);
                first.is_some() && args[1..].iter().all(|arg| shape(arg) == first)
            }
            // COUNT skips errors. Only count literals and cells we verify individually.
            "COUNT" => args
                .iter()
                .all(|a| matches!(a, Expr::Ref(_) | Expr::Num(_)) && simple(a, true)),
            _ => false,
        },
        _ => false,
    }
}

struct Inputs<'a> {
    table: &'a Table,
    cells: BTreeMap<Pos, &'a xml::Element>,
    visiting: BTreeSet<Pos>,
    checked: BTreeSet<Pos>,
    remaining: usize,
}

impl Inputs<'_> {
    fn visit(&mut self, at: Pos) -> Read<()> {
        if self.checked.contains(&at) {
            return Ok(());
        }
        if self.visiting.len() >= 64 || !self.visiting.insert(at) {
            return Err(
                "A formula depends on itself or too many other formulas. Recalculate and save the workbook in Excel first.",
            );
        }
        let cell = self.cells.get(&at).ok_or(INPUT)?;
        let typed = self.table.sheet.cell(at).ok_or(INPUT)?;
        if cell.attr("cm").is_some()
            || cell.attr("vm").is_some()
            || cell.all("v").count() > 1
            || cell.all("f").count() > 1
            || cell.first("is").is_some()
        {
            return Err(REFRESH);
        }
        if !matches!(cell.attr("t"), None | Some("n"))
            || matches!(typed.style.format.kind(), Format::Date | Format::Text)
            || !self.table.area(at).is_single()
        {
            return Err(INPUT);
        }
        if let Some(f) = cell.first("f") {
            let raw = f.text();
            if !matches!(f.attr("t"), None | Some("normal"))
                || f.attrs.keys().any(|k| k != "t")
                || f.children.iter().any(|part| !part.name.is_empty())
                || !typed.is_formula()
                || typed.input.strip_prefix('=') != Some(&raw)
                || !raw.is_ascii()
                || raw.contains([';', '!', '_', '%'])
            {
                return Err(REFRESH);
            }
            let expr = parse::parse(&raw).map_err(|_| REFRESH)?;
            if !simple(&expr, false) {
                return Err(REFRESH);
            }
            let mut ranges = vec![];
            expr.each_ref(&mut |r| ranges.push(r.rect()));
            drop(expr);
            for r in ranges {
                if r.max.col >= self.table.cols || r.max.row >= self.table.rows {
                    return Err(INPUT);
                }
                // Bound the total work, including overlapping ranges.
                self.remaining = self
                    .remaining
                    .checked_sub((r.cols() * r.rows()) as usize)
                    .ok_or(REFRESH)?;
                for source in r.iter() {
                    self.visit(source)?;
                }
            }
        } else if !typed.input.parse::<f64>().is_ok_and(f64::is_finite) {
            return Err(INPUT);
        }
        self.visiting.remove(&at);
        self.checked.insert(at);
        Ok(())
    }
}

pub(super) fn check(
    table: &Table,
    cells: &[(Pos, &xml::Element)],
    caches: &BTreeMap<Pos, Option<Value>>,
) -> Read<BTreeSet<Pos>> {
    if caches.values().all(Option::is_some) {
        return Ok(BTreeSet::new());
    }
    let mut inputs = Inputs {
        table,
        cells: cells.iter().copied().collect(),
        visiting: BTreeSet::new(),
        checked: BTreeSet::new(),
        remaining: (layout::MAX_TABLE_ROWS * layout::MAX_TABLE_COLS) as usize,
    };
    for (&at, _) in caches.iter().filter(|(_, v)| v.is_none()) {
        inputs.visit(at)?;
    }
    Ok(inputs.checked)
}
