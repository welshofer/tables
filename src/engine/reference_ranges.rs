//! Keep the reads that are known before a formula needs an unfinished value.

use super::{
    eval::{Env, Res},
    parse::Expr,
    refs::Rect,
    value::ErrorKind,
};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
};

#[derive(Default)]
pub(crate) struct Trace {
    reading: Cell<bool>,
    pub(super) pending: Cell<u64>,
    reads: RefCell<BTreeSet<(super::Pos, super::Pos)>>,
    /// Those of them with several cells.
    areas: RefCell<Vec<Rect>>,
    certain: RefCell<BTreeSet<(super::Pos, super::Pos)>>,
    ranges: RefCell<BTreeMap<usize, Res<Rect>>>,
    addresses: RefCell<BTreeSet<(super::Pos, super::Pos)>>,
}

impl Trace {
    pub(super) fn new() -> Self {
        Self {
            reading: Cell::new(true),
            ..Self::default()
        }
    }

    pub(super) fn read(&self, r: Rect) -> bool {
        if !self.reading.get() {
            return false;
        }
        if self.reads.borrow_mut().insert((r.min, r.max)) && !r.is_single() {
            self.areas.borrow_mut().push(r);
        }
        true
    }

    /// Whether the value needs this cell, as far as is known by now.
    pub(super) fn has_read(&self, p: super::Pos) -> bool {
        self.reads.borrow().contains(&(p, p)) || self.areas.borrow().iter().any(|r| r.contains(p))
    }

    /// Cells of part of a column that a result fills and the value needs, the first `most` that
    /// are `full` of each range that was read.
    pub(super) fn filled(
        &self,
        owners: &BTreeMap<super::Pos, super::Pos>,
        [top, bottom]: [super::Pos; 2],
        most: usize,
        full: impl Fn(&super::Pos) -> bool,
    ) -> Vec<super::Pos> {
        if owners.is_empty() {
            return Vec::new();
        }
        let (reads, areas) = (self.reads.borrow(), self.areas.borrow());
        let ends = (top, top)..=(bottom, super::Pos::new(u32::MAX, u32::MAX));
        let single = reads
            .range(ends)
            .filter(|(min, max)| min == max && owners.contains_key(min) && full(min))
            .map(|(p, _)| *p);
        let parts = areas
            .iter()
            .filter(|r| (r.min.col..=r.max.col).contains(&top.col))
            .map(|r| [r.min.row.max(top.row), r.max.row.min(bottom.row)])
            .filter(|[first, last]| first <= last)
            .map(|rows| rows.map(|row| super::Pos::new(top.col, row)))
            .flat_map(|[first, last]| {
                let cells = owners.range(first..=last).map(|(p, _)| *p);
                cells.filter(&full).take(most)
            });
        single.take(most).chain(parts).collect()
    }

    pub(super) fn wait(&self) {
        if self.pending.get() == 0 {
            self.certain.replace(self.reads.borrow().clone());
        }
        self.pending.set(self.pending.get() + 1);
    }

    pub(super) fn address(&self, r: Rect) {
        if self.reading.get() {
            self.addresses.borrow_mut().insert((r.min, r.max));
        }
    }

    pub(super) fn addresses(&self) -> Vec<Rect> {
        self.addresses
            .take()
            .into_iter()
            .map(|(min, max)| Rect::new(min, max))
            .collect()
    }

    pub(super) fn formatted<T>(&self, f: impl FnOnce() -> T) -> T {
        let reading = self.reading.replace(false);
        let result = f();
        self.reading.set(reading);
        result
    }

    pub(super) fn finish(&self) -> Vec<Rect> {
        self.reading.set(false);
        let reads = if self.pending.get() == 0 {
            &self.reads
        } else {
            &self.certain
        };
        reads
            .take()
            .into_iter()
            .map(|(min, max)| Rect::new(min, max))
            .collect()
    }

    pub(super) fn resolve(&self, env: &Env<'_>, e: &Expr, args: &[Expr]) -> Res<Rect> {
        let key = e as *const Expr as usize;
        if !self.reading.get()
            && let Some(r) = self.ranges.borrow().get(&key).copied()
        {
            return r;
        }
        // A format must not depend on what happens to be calculated already.
        if !self.reading.get() && !args.iter().all(|a| env.fixed(a)) {
            return Err(ErrorKind::Value);
        }
        let r = super::indirect::range(env, args);
        if self.pending.get() > 0 {
            return Err(ErrorKind::Value);
        }
        self.ranges.borrow_mut().insert(key, r);
        r
    }
}

pub(super) fn dynamic(e: &Expr) -> bool {
    match e {
        Expr::Call(name, args) => {
            if name == "INDIRECT" {
                return true;
            }
            if name == "GETPIVOTDATA" {
                return true;
            }
            let shape = match name.as_str() {
                "SUMIF" | "AVERAGEIF" => Some(0),
                "LOOKUP" => Some(1),
                _ => None,
            };
            shape.is_some_and(|i| args.get(i).is_some_and(|e| !matches!(e, Expr::Ref(_))))
                || args.iter().any(dynamic)
        }
        Expr::Neg(e) | Expr::Plus(e) | Expr::Percent(e) => dynamic(e),
        Expr::Binary(_, a, b) => dynamic(a) || dynamic(b),
        Expr::Apply(callee, args) => dynamic(callee) || args.iter().any(dynamic),
        _ => false,
    }
}
