use super::*;
use std::collections::BTreeSet;
#[derive(Default)]
pub(super) struct Fills {
    grids: BTreeMap<Pos, Grid>,
    messages: BTreeMap<Pos, String>,
    changed: BTreeSet<Pos>,
    blocked: BTreeMap<Pos, BTreeSet<Pos>>,
    pub(super) circles: BTreeSet<Pos>,
    used: (u32, u32),
}
pub(super) fn possible(e: &Expr) -> bool {
    match e {
        Expr::Ref(r) => !r.rect().is_single(),
        Expr::Apply(_, _) => true,
        Expr::Neg(a) | Expr::Plus(a) | Expr::Percent(a) => possible(a),
        Expr::Binary(_, a, b) => possible(a) || possible(b),
        Expr::Call(n, _) => {
            crate::engine::arrays::known(n)
                || crate::engine::arrays::lazy(n)
                || crate::engine::lambda::known(n)
                || "LET|INDEX|INDIRECT|WRAPROWS|WRAPCOLS|EXPAND|FREQUENCY|XLOOKUP|XMATCH|TEXTSPLIT|TEXTBEFORE|TEXTAFTER|SPLIT|MMULT|MINVERSE|MUNIT".split('|').any(|name| name == n)
        }
        _ => false,
    }
}

fn area(at: Pos, g: &Grid) -> Rect {
    Rect::new(at, Pos::new(at.col + g.cols - 1, at.row + g.rows() - 1))
}

impl Calc {
    pub fn owner(&self, p: Pos) -> Option<Pos> {
        self.references.owners.get(&p).copied()
    }
    pub fn occupied(&self, sheet: &Sheet, p: Pos) -> bool {
        self.owner(p).is_some() || !sheet.input(p).is_empty()
    }
    #[cfg(test)]
    pub fn issue(&self, p: Pos) -> Option<&str> {
        self.fills.messages.get(&p).map(|s| &**s)
    }
    pub(super) fn used(&self, sheet: &Sheet) -> (u32, u32) {
        let used = sheet.used();
        (used.0.max(self.fills.used.0), used.1.max(self.fills.used.1))
    }
    fn remove_fill(&mut self, p: Pos) -> Option<Grid> {
        self.fills.messages.remove(&p);
        let old = self.fills.grids.remove(&p)?;
        for q in area(p, &old).iter().skip(1) {
            if self.owner(q) == Some(p) {
                self.references.owners.remove(&q);
                self.values.remove(&q);
            }
        }
        Some(old)
    }
    pub(super) fn clear_fill(&mut self, p: Pos) {
        if let Some(g) = self.remove_fill(p) {
            self.fills.changed.extend(area(p, &g).iter().skip(1));
        }
    }
    pub(super) fn put_fill(&mut self, p: Pos, g: Grid, sheet: &Sheet) -> bool {
        let old = self.remove_fill(p);
        let band = self
            .references
            .bands
            .iter()
            .find(|b| b.contains(p))
            .copied()
            .unwrap_or(Rect::new(
                Pos::new(0, 0),
                Pos::new(super::MAX_COLS - 1, super::MAX_ROWS - 1),
            ));
        let r = area(p, &g);
        let error = if r.max.row > band.max.row {
            Some(format!(
                "This result needs {} rows in this table.",
                r.max.row + 1
            ))
        } else if r.max.col > band.max.col {
            Some(format!(
                "This result needs {} columns in this table.",
                r.max.col - band.min.col + 1
            ))
        } else {
            r.iter()
                .filter(|q| *q != p)
                .find(|q| self.occupied(sheet, *q))
                .map(|q| {
                    self.fills.blocked.entry(q).or_default().insert(p);
                    format!(
                        "The result needs {} to be empty.",
                        Pos::new(q.col - band.min.col, q.row)
                    )
                })
        };
        if let Some(old) = &old {
            self.fills.changed.extend(area(p, old).iter().skip(1));
        }
        if let Some(message) = error {
            self.fills.messages.insert(p, message);
            return false;
        }
        if self.references.reads.get(&p).is_some_and(|reads| {
            reads.iter().any(|s| {
                r.min.col.max(s.min.col) <= r.max.col.min(s.max.col)
                    && r.min.row.max(s.min.row) <= r.max.row.min(s.max.row)
            })
        }) {
            self.fills.circles.insert(p);
            return false;
        }
        for q in r.iter().skip(1) {
            let c = g.at(q.row - p.row, q.col - p.col);
            let unchanged = old.as_ref().is_some_and(|old| {
                area(p, old).contains(q) && old.at(q.row - p.row, q.col - p.col) == c
            });
            if unchanged {
                self.fills.changed.remove(&q);
            } else {
                self.fills.changed.insert(q);
            }
            self.finish(q, c.value.clone(), c.format, sheet);
            self.references.owners.insert(q, p);
        }
        self.fills.used.0 = self.fills.used.0.max(r.max.col + 1);
        self.fills.used.1 = self.fills.used.1.max(r.max.row + 1);
        self.fills.grids.insert(p, g);
        true
    }
    fn dependents(
        &self,
        all: &BTreeMap<Pos, Rc<Formula>>,
        changed: BTreeSet<Pos>,
    ) -> BTreeMap<Pos, Rc<Formula>> {
        let blocked: Vec<_> = changed
            .iter()
            .flat_map(|p| self.fills.blocked.get(p).into_iter().flatten().copied())
            .collect();
        let mut dirty = changed;
        dirty.extend(blocked);
        dirty.extend(self.dependencies.volatile.iter().copied());
        let mut pending: Vec<_> = dirty.iter().copied().collect();
        while let Some(p) = pending.pop() {
            for q in self.dependencies.readers(p) {
                if dirty.insert(q) {
                    pending.push(q);
                }
            }
        }
        dirty
            .into_iter()
            .filter_map(|p| all.get(&p).map(|f| (p, f.clone())))
            .collect()
    }
    pub(super) fn fill_all(&mut self, sheet: &Sheet, now: f64, all: &BTreeMap<Pos, Rc<Formula>>) {
        let mut dirty = all.clone();
        let mut observed: BTreeMap<Pos, Vec<Rect>> = BTreeMap::new();
        let mut stopped = BTreeSet::new();
        let limit = all.len() + 2;
        for turn in 0..limit * 2 {
            for &p in dirty.keys() {
                self.forget(p);
            }
            self.settle(sheet, now, &dirty);
            for (&p, reads) in self
                .references
                .reads
                .iter()
                .filter(|(p, _)| dirty.contains_key(p))
            {
                observed.entry(p).or_default().extend(reads);
            }
            let mut changed = std::mem::take(&mut self.fills.changed);
            if changed.is_empty() || turn + 1 >= limit {
                let graph = if !changed.is_empty() && turn + 1 >= limit {
                    &observed
                } else {
                    &self.references.reads
                };
                for (p, circular) in super::cycles::order(all, graph, self.used(sheet)) {
                    if circular {
                        self.fills.circles.insert(p);
                    }
                }
                let circles = self.fills.circles.clone();
                for &p in circles.difference(&stopped) {
                    changed.insert(p);
                    self.finish(p, Value::Err(ErrorKind::Circular), Format::Auto, sheet);
                }
                stopped.extend(circles);
                changed.extend(std::mem::take(&mut self.fills.changed));
            }
            if changed.is_empty() {
                dirty.clear();
                break;
            }
            dirty = self.dependents(all, changed);
            dirty.retain(|p, _| !stopped.contains(p));
        }
        for &p in dirty.keys() {
            self.clear_fill(p);
            self.finish(p, Value::Err(ErrorKind::Limit), Format::Auto, sheet);
        }
    }
    pub(super) fn settle(
        &mut self,
        sheet: &Sheet,
        now: f64,
        formulas: &BTreeMap<Pos, Rc<Formula>>,
    ) {
        let mut waiting = self.round(sheet, now, formulas);
        while !waiting.is_empty() {
            waiting = self.round(sheet, now, &waiting);
        }
    }
}
