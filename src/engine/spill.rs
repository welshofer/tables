use super::*;
use std::collections::BTreeSet;
#[derive(Default)]
pub(super) struct Fills {
    grids: BTreeMap<Pos, Grid>,
    messages: BTreeMap<Pos, String>,
    /// The cells that a result would need which others keep it from.
    kept: BTreeMap<Pos, Rect>,
    changed: BTreeSet<Pos>,
    blocked: BTreeMap<Pos, BTreeSet<Pos>>,
    pub(super) circles: BTreeSet<Pos>,
    used: (u32, u32),
    /// Results that never came to rest.
    unsettled: bool,
    /// Results that fill cells which other results depend on that could get in their way.
    tangled: bool,
}

impl Fills {
    pub(super) fn take_changed(&mut self) -> BTreeSet<Pos> {
        std::mem::take(&mut self.changed)
    }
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
        self.fills.kept.remove(&p);
        let old = self.fills.grids.remove(&p)?;
        let used = |r: Rect| (r.max.col + 1, r.max.row + 1);
        let (end, last) = (used(area(p, &old)), self.fills.used);
        if end.0 == last.0 || end.1 == last.1 {
            let all = self.fills.grids.iter().map(|(p, g)| used(area(*p, g)));
            self.fills.used = all.fold((0, 0), |a, b| (a.0.max(b.0), a.1.max(b.1)));
        }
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
    fn band(&self, p: Pos) -> Rect {
        let all = Pos::new(super::MAX_COLS - 1, super::MAX_ROWS - 1);
        let band = self.references.bands.iter().find(|b| b.contains(p));
        band.copied().unwrap_or(Rect::new(Pos::new(0, 0), all))
    }

    /// Whether results never came to rest, go in circles, want the same cells or could do so. What
    /// becomes of them depends on where the calculation began, so it has to begin with everything.
    pub(super) fn unsettled(&self) -> bool {
        let shared = |(p, r): (&Pos, &Rect)| {
            r.iter()
                .any(|q| q != *p && self.owner(q).is_some_and(|owner| owner != *p))
        };
        self.fills.unsettled
            || self.fills.tangled
            || !self.fills.circles.is_empty()
            || self.fills.kept.iter().any(shared)
    }

    /// Whether filled cells reach a formula that could fill cells itself, and could get in the way
    /// of what filled them or change it. A full calculation begins with nothing filled. Then such a
    /// formula sees blank cells first, unless it also names the cell which fills them.
    fn tangled(&self, all: &BTreeMap<Pos, Arc<Formula>>) -> bool {
        let reads = |p: Pos| self.references.reads.get(&p).into_iter().flatten();
        let names = |q: Pos, p: Pos| all[&q].watches.iter().any(|r| r.contains(p));
        let volatile = &self.dependencies.volatile;
        let (mut early, mut late) = (BTreeSet::new(), BTreeSet::new());
        for (&p, g) in &self.fills.grids {
            // What INDIRECT reads isn't written anywhere, but it was noticed.
            let noticed = |q: &Pos| reads(*q).any(|r| *r == Rect::cell(p));
            let readers = self.dependencies.readers_in(area(p, g));
            let found: Vec<_> = readers
                .chain(volatile.iter().copied().filter(noticed))
                .filter(|&q| q != p && !names(q, p))
                .collect();
            if !found.is_empty() {
                early.insert(p);
                late.extend(found);
            }
        }
        let mut pending: Vec<_> = late.iter().copied().collect();
        while !pending.is_empty() {
            while let Some(p) = pending.pop() {
                for q in self.dependencies.readers_in(self.filled_by(p)) {
                    if late.insert(q) {
                        pending.push(q);
                    }
                }
            }
            let within = |r: &Rect| {
                let mut cols = r.min.col..=r.max.col;
                cols.any(|col| {
                    let rows = Pos::new(col, r.min.row)..=Pos::new(col, r.max.row);
                    late.range(rows).next().is_some()
                })
            };
            let noticed = |q: &&Pos| !late.contains(q) && reads(**q).any(within);
            pending.extend(volatile.iter().filter(noticed));
            late.extend(&pending);
        }
        late.retain(|p| all.get(p).is_some_and(|f| f.kinds[0]));
        if late.is_empty() {
            return false;
        }
        // How far down something stands that the first results fill or read, directly or not, in
        // each column or to its right in the same table.
        let mut depth = vec![0; super::MAX_COLS as usize];
        let bands = match &self.references.bands[..] {
            [] => vec![self.band(Pos::new(0, 0))],
            bands => bands.to_vec(),
        };
        let mut mark = |r: Rect| {
            for band in &bands {
                let last = r.max.col.min(band.max.col);
                if r.min.col.max(band.min.col) <= last {
                    let depth = &mut depth[last as usize];
                    *depth = r.max.row.saturating_add(1).max(*depth);
                }
            }
        };
        let (mut pending, mut seen) = (early.iter().copied().collect::<Vec<_>>(), BTreeSet::new());
        while let Some(p) = pending.pop() {
            mark(self.filled_by(p));
            for r in reads(p) {
                if seen.insert((r.min, r.max)) {
                    mark(*r);
                    for q in reads_in(all, *r, (super::MAX_COLS, super::MAX_ROWS)) {
                        if early.insert(q) {
                            pending.push(q);
                        }
                    }
                }
            }
        }
        for band in &bands {
            for col in (band.min.col as usize..band.max.col as usize).rev() {
                depth[col] = depth[col].max(depth[col + 1]);
            }
        }
        late.iter().any(|p| depth[p.col as usize] > p.row)
    }

    /// The cell of a formula, or all that its result fills.
    pub(crate) fn filled_by(&self, p: Pos) -> Rect {
        let grid = self.fills.grids.get(&p);
        grid.map_or(Rect::cell(p), |g| area(p, g))
    }

    /// The first cell that is in the way of a result.
    fn blocker(&self, p: Pos, r: Rect, sheet: &Sheet) -> Option<Pos> {
        let merged: Vec<_> = (self.references.merged.iter())
            .filter(|m| {
                m.min.col.max(r.min.col) <= m.max.col.min(r.max.col)
                    && m.min.row.max(r.min.row) <= m.max.row.min(r.max.row)
            })
            .collect();
        r.iter()
            .filter(|q| *q != p)
            .find(|q| self.occupied(sheet, *q) || merged.iter().any(|m| m.contains(*q)))
    }

    /// Others can have come or gone since the result was kept from filling its cells.
    fn name_blockers(&mut self, sheet: &Sheet) {
        for (p, r) in self.fills.kept.clone() {
            if let Some(q) = self.blocker(p, r, sheet) {
                let q = Pos::new(q.col - self.band(p).min.col, q.row);
                let message = format!("The result needs {q} to be empty.");
                self.fills.messages.insert(p, message);
            }
        }
    }

    pub(super) fn put_fill(&mut self, p: Pos, g: Grid, sheet: &Sheet) -> bool {
        let old = self.remove_fill(p);
        let band = self.band(p);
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
            self.blocker(p, r, sheet).map(|q| {
                self.fills.blocked.entry(q).or_default().insert(p);
                self.fills.kept.insert(p, r);
                String::new()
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
    /// Takes back what fills this cell, or what it fills. Gives the cell that filled it.
    pub(super) fn give_way(&mut self, at: Pos) -> Option<Pos> {
        let owner = self.owner(at);
        self.clear_fill(owner.unwrap_or(at));
        owner
    }

    pub(super) fn dependents(
        &self,
        all: &BTreeMap<Pos, Arc<Formula>>,
        changed: BTreeSet<Pos>,
    ) -> BTreeMap<Pos, Arc<Formula>> {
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
    /// The formulas that a new circle can go through: also those that read filled cells which
    /// stay the same, and so aren't calculated again.
    fn around(
        &self,
        all: &BTreeMap<Pos, Arc<Formula>>,
        calculated: &BTreeMap<Pos, Arc<Formula>>,
    ) -> BTreeMap<Pos, Arc<Formula>> {
        let mut around = calculated.clone();
        if around.len() == all.len() {
            return around;
        }
        let filling = |p: &&Pos| self.fills.grids.contains_key(p);
        let mut pending: Vec<_> = calculated.keys().filter(filling).copied().collect();
        while let Some(p) = pending.pop() {
            for q in self.dependencies.readers_in(self.filled_by(p)) {
                if !around.contains_key(&q)
                    && let Some(formula) = all.get(&q)
                {
                    around.insert(q, formula.clone());
                    pending.push(q);
                }
            }
        }
        around
    }

    /// Calculates `dirty` and whatever depends on the cells it fills, until nothing changes.
    pub(super) fn fill_from(
        &mut self,
        sheet: &Sheet,
        now: f64,
        all: &BTreeMap<Pos, Arc<Formula>>,
        mut dirty: BTreeMap<Pos, Arc<Formula>>,
    ) {
        let mut calculated = dirty.clone();
        let mut stopped = BTreeSet::new();
        let mut observed: BTreeMap<Pos, Vec<Rect>> = BTreeMap::new();
        let mut used = self.used(sheet);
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
            let before = std::mem::replace(&mut used, self.used(sheet));
            if before != used && self.kinds[1] > 0 {
                // Whole columns end with the occupied area.
                let open = all.iter().filter(|(_, f)| f.kinds[1]);
                changed.extend(open.map(|(p, _)| *p));
            }
            if changed.is_empty() || turn + 1 >= limit {
                let graph = if !changed.is_empty() && turn + 1 >= limit {
                    &observed
                } else {
                    &self.references.reads
                };
                let used = self.used(sheet);
                let around = self.around(all, &calculated);
                for (p, circular) in super::cycles::order(&around, graph, used, true) {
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
            calculated.extend(dirty.iter().map(|(p, f)| (*p, f.clone())));
        }
        self.fills.unsettled |= !dirty.is_empty();
        if self.fills.grids.is_empty() {
            self.fills.tangled = false;
        } else if calculated.values().any(|f| f.kinds[0]) {
            self.fills.tangled = self.tangled(all);
        }
        self.name_blockers(sheet);
        for &p in dirty.keys() {
            self.clear_fill(p);
            self.finish(p, Value::Err(ErrorKind::Limit), Format::Auto, sheet);
        }
    }
    pub(super) fn settle(
        &mut self,
        sheet: &Sheet,
        now: f64,
        formulas: &BTreeMap<Pos, Arc<Formula>>,
    ) {
        let mut waiting = self.round(sheet, now, formulas);
        while !waiting.is_empty() {
            waiting = self.round(sheet, now, &waiting);
        }
    }
}
