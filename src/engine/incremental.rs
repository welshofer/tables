//! Reverse references use row intervals, without expanding a whole-column reference into cells.

use super::{Calc, Formula, Sheet};
use crate::engine::{
    Pos, Rect,
    parse::Expr,
    refs::{MAX_COLS, MAX_ROWS},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// What conditional totals and LOOKUP read past the ranges written in them. True if a range can't
/// be told from what is written.
pub(crate) fn targets(expr: &Expr, names: &BTreeMap<String, Rect>, reads: &mut Vec<Rect>) -> bool {
    match expr {
        Expr::Apply(callee, args) => std::iter::once(&**callee)
            .chain(args)
            .fold(false, |unknown, arg| targets(arg, names, reads) | unknown),
        Expr::Call(name, args) if name == "LET" => {
            let Some((result, pairs)) = args.split_last() else {
                return false;
            };
            let (mut names, mut unknown) = (names.clone(), false);
            for pair in pairs.chunks_exact(2) {
                unknown |= targets(&pair[1], &names, reads);
                bind(&pair[0], &pair[1], &mut names);
            }
            targets(result, &names, reads) | unknown
        }
        Expr::Call(name, args) => {
            let pair = match &**name {
                "SUMIF" | "AVERAGEIF" => Some((0, 2)),
                "LOOKUP" => Some((1, 2)),
                _ => None,
            };
            if let Some((shape, target)) = pair
                && let Some(shape) = args.get(shape).and_then(|e| range(e, names))
                && let Some(target) = args.get(target).and_then(|e| range(e, names))
                && (name != "LOOKUP" || shape.cols() == 1 || shape.rows() == 1)
            {
                let (cols, rows) = if name == "LOOKUP" {
                    let span = shape.cols() + shape.rows() - 1;
                    if target.cols() == 1 {
                        (1, span)
                    } else {
                        (span, 1)
                    }
                } else {
                    (shape.cols(), shape.rows())
                };
                reads.push(Rect::new(
                    target.min,
                    Pos::new(
                        (target.min.col + cols - 1).min(MAX_COLS - 1),
                        (target.min.row + rows - 1).min(MAX_ROWS - 1),
                    ),
                ));
            }
            let unknown = pair.is_some_and(|(_, target)| {
                args.get(target)
                    .is_some_and(|e| !matches!(e, Expr::Missing) && range(e, names).is_none())
            });
            args.iter()
                .fold(unknown, |unknown, arg| targets(arg, names, reads) | unknown)
        }
        Expr::Neg(a) | Expr::Plus(a) | Expr::Percent(a) => targets(a, names, reads),
        Expr::Binary(_, a, b) => targets(a, names, reads) | targets(b, names, reads),
        _ => false,
    }
}

fn bind(name: &Expr, value: &Expr, names: &mut BTreeMap<String, Rect>) {
    if let Expr::Name(name) = name {
        if let Some(range) = range(value, names) {
            names.insert(name.clone(), range);
        } else {
            names.remove(name);
        }
    }
}

fn range(expr: &Expr, names: &BTreeMap<String, Rect>) -> Option<Rect> {
    match expr {
        Expr::Ref(r) => Some(r.rect()),
        Expr::Name(name) => names.get(name).copied(),
        Expr::Call(name, args) if name == "LET" => {
            let (result, pairs) = args.split_last()?;
            let mut names = names.clone();
            for pair in pairs.chunks_exact(2) {
                bind(&pair[0], &pair[1], &mut names);
            }
            range(result, &names)
        }
        _ => None,
    }
}

#[derive(Default)]
pub(super) struct Dependencies {
    intervals: BTreeMap<(u32, u32), BTreeSet<Pos>>,
    pub(super) volatile: BTreeSet<Pos>,
}

impl Dependencies {
    pub(super) fn edit(&mut self, at: Pos, formula: &Formula, add: bool) {
        if add && formula.volatile {
            self.volatile.insert(at);
        } else if !add {
            self.volatile.remove(&at);
        }
        for &Rect { min, max } in &formula.watches {
            let (mut left, mut right) = (
                min.row + MAX_ROWS.next_power_of_two(),
                max.row.min(MAX_ROWS - 1) + MAX_ROWS.next_power_of_two() + 1,
            );
            while left < right {
                for node in [
                    (left & 1 == 1).then_some(left),
                    (right & 1 == 1).then_some(right - 1),
                ]
                .into_iter()
                .flatten()
                {
                    for col in min.col..=max.col.min(MAX_COLS - 1) {
                        let key = (col, node);
                        if add {
                            self.intervals.entry(key).or_default().insert(at);
                        } else if let Some(readers) = self.intervals.get_mut(&key) {
                            readers.remove(&at);
                            if readers.is_empty() {
                                self.intervals.remove(&key);
                            }
                        }
                    }
                }
                left = (left + 1) / 2;
                right /= 2;
            }
        }
    }

    /// The formulas that read any cell of a range.
    pub(super) fn readers_in(&self, range: Rect) -> impl Iterator<Item = Pos> + '_ {
        let first = MAX_ROWS.next_power_of_two();
        let [top, bottom] = [range.min.row, range.max.row].map(|row| row + first);
        (range.min.col..=range.max.col)
            .flat_map(move |col| (0..=first.ilog2()).map(move |level| (col, level)))
            .flat_map(move |(col, level)| {
                self.intervals
                    .range((col, top >> level)..=(col, bottom >> level))
                    .flat_map(|(_, readers)| readers.iter().copied())
            })
    }

    pub(super) fn readers(&self, at: Pos) -> impl Iterator<Item = Pos> + '_ {
        let mut node = at.row + MAX_ROWS.next_power_of_two();
        let nodes = std::iter::from_fn(move || {
            let next = (node > 0).then_some(node);
            node /= 2;
            next
        });
        nodes.flat_map(move |node| {
            self.intervals
                .get(&(at.col, node))
                .into_iter()
                .flatten()
                .copied()
        })
    }
}

impl Calc {
    pub(crate) fn update(&mut self, sheet: &Sheet, changed: &[Pos], now: f64) {
        self.seed.set(
            self.seed
                .get()
                .wrapping_add(now.to_bits())
                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                | 1,
        );
        self.changed(sheet, changed, (self.seed.get(), now));
    }

    /// Adds or removes what a formula reads and which kind it is.
    pub(super) fn know(&mut self, at: Pos, formula: &Formula, add: bool) {
        self.dependencies.edit(at, formula, add);
        for (count, is) in self.kinds.iter_mut().zip(formula.kinds) {
            *count = if add {
                *count + usize::from(is)
            } else {
                *count - usize::from(is)
            };
        }
    }

    pub(crate) fn changed(&mut self, sheet: &Sheet, changed: &[Pos], moment: (u64, f64)) {
        self.began = moment;
        self.last_summary.set(None);
        let mut touched: BTreeSet<Pos> = changed.iter().copied().collect();
        for &at in changed {
            touched.extend(self.give_way(at));
            if let Some(old) = self.formulas.remove(&at) {
                self.know(at, &old, false);
            }
            if let Some(cell) = sheet.cell(at).filter(|c| c.is_formula()) {
                let formula = self
                    .parsed
                    .entry(cell.input.clone())
                    .or_insert_with(|| Arc::new(Formula::new(&cell.input, &self.references.bands)))
                    .clone();
                self.know(at, &formula, true);
                self.formulas.insert(at, formula);
            }
        }
        // The rules differ with and without formulas that could fill cells, and whole columns end
        // with the occupied area.
        let [fillers, open] = self.kinds;
        if self.spilling != (fillers > 0)
            || self.unsettled()
            || open > 0 && self.occupied != self.used(sheet)
        {
            self.work(sheet, moment.1);
            return;
        }
        touched.extend(self.fills.take_changed());
        let formulas = std::mem::take(&mut self.formulas);
        let dirty = self.dependents(&formulas, touched);
        for &at in changed.iter().chain(dirty.keys()) {
            self.forget(at);
            self.references.reads.remove(&at);
            if let Some(computed) = sheet.cell(at).and_then(Self::literal) {
                self.values.insert(at, computed);
            }
        }
        if self.spilling {
            #[cfg(test)]
            {
                self.evaluated = 0;
            }
            self.fill_from(sheet, moment.1, &formulas, dirty);
        } else {
            self.evaluate(sheet, moment.1, &dirty);
        }
        self.formulas = formulas;
        if self.unsettled() || open > 0 && self.occupied != self.used(sheet) {
            self.work(sheet, moment.1);
            return;
        }
        if self.parsed.len() > self.formulas.len() + 1_024 {
            self.parsed
                .retain(|_, formula| Arc::strong_count(formula) > 1);
        }
    }
}
