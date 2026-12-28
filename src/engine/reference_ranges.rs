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
        self.reads.borrow_mut().insert((r.min, r.max));
        true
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
