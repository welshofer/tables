//! Evaluate all the tables together on a temporary sheet. Each table gets a
//! disjoint band of columns, independent of its position or stacking order.

use super::{Table, names};
use crate::app::now_serial;
use crate::engine::functions::{FUNCTIONS, Function};
use crate::engine::parse::{self, Tok};
use crate::engine::sheet::Summary;
use crate::engine::value::ErrorKind;
use crate::engine::{Calc, Format, Pos, Rect, Sheet, Value};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::{cell::RefCell, collections::BTreeMap};

static GENERATION: AtomicU64 = AtomicU64::new(1);

/// The functions that work on a canvas. COLUMN would give away where a table is on the temporary
/// sheet.
pub(super) fn functions() -> impl Iterator<Item = &'static Function> {
    FUNCTIONS.iter().filter(|f| f.name != "COLUMN")
}

#[derive(Default)]
pub(super) struct Results {
    pub(super) populations:
        RefCell<BTreeMap<(uuid::Uuid, [u32; 4], bool), Arc<super::rules::population::Population>>>,
    pub(super) generation: u64,
    sheet: Sheet,
    calc: Calc,
    bands: Vec<Rect>,
    sources: Vec<(uuid::Uuid, String, u32, u32, Sheet)>,
    errors: Vec<(usize, Pos, ErrorKind)>,
    error_sources: RefCell<BTreeMap<(usize, Pos), Option<(usize, Pos)>>>,
    shown: RefCell<BTreeMap<Pos, String>>,
    /// What several parts of a table added up to the last time.
    added: RefCell<Option<(usize, Vec<Rect>, Summary)>>,
    #[cfg(test)]
    pub(super) displays: std::cell::Cell<usize>,
    #[cfg(test)]
    pub(super) runs: usize,
}

impl Results {
    pub(super) fn ready(&self) -> bool {
        !self.bands.is_empty()
    }

    pub(super) fn run(&mut self, tables: &[Table]) {
        self.generation = GENERATION.fetch_add(1, Ordering::Relaxed);
        self.shown.get_mut().clear();
        self.added.take();
        let changed = self.prepare(tables);
        let merged = self.rows(tables);
        match changed.filter(|_| !merged) {
            Some(changed) => self.calc.update(&self.sheet, &changed, now_serial()),
            None => self.calc.run(&self.sheet, now_serial()),
        }
        self.refresh_errors();
    }

    /// The same once more after some cells changed, at the same moment and with the same luck.
    pub(super) fn again(&mut self, tables: &[Table]) {
        self.at(self.calc.moment(), tables);
    }

    /// The same as at an earlier moment.
    pub(super) fn at(&mut self, moment: (u64, f64), tables: &[Table]) {
        self.generation = GENERATION.fetch_add(1, Ordering::Relaxed);
        self.shown.get_mut().clear();
        self.added.take();
        let changed = self.prepare(tables);
        let merged = self.rows(tables);
        match changed.filter(|_| !merged) {
            Some(changed) => self.calc.changed(&self.sheet, &changed, moment),
            None => self.calc.again(&self.sheet, moment),
        }
        self.refresh_errors();
    }

    pub(super) fn moment(&self) -> (u64, f64) {
        self.calc.moment()
    }

    pub(super) fn population(
        &self,
        table: &Table,
        i: usize,
        area: [u32; 4],
        headers: bool,
    ) -> Arc<super::rules::population::Population> {
        let key = (table.id, area, headers);
        if let Some(stats) = self.populations.borrow().get(&key) {
            return stats.clone();
        }
        let [left, right, first, last] = area;
        let end = table.closing_row().unwrap_or(table.rows);
        let band = self.bands[i];
        let left = left.max(u32::from(headers && table.header_col));
        let right = right.min(table.cols - 1).min(band.cols() - 1);
        let first = first.max(u32::from(table.sheet.header));
        let last = last.min(end.saturating_sub(1));
        let values: Vec<_> = if left <= right && first <= last && first < end {
            self.calc
                .values()
                .range(Pos::new(band.min.col + left, first)..=Pos::new(band.min.col + right, last))
                .filter(|(at, _)| {
                    (first..=last).contains(&at.row) && !table.hidden_rows.contains(&at.row)
                })
                .map(|(_, cell)| cell.value.clone())
                .collect()
        } else {
            vec![]
        };
        let stats = Arc::new(super::rules::population::Population::new(
            values.into_iter(),
            u32::from(table.sheet.header)..end,
        ));
        let mut cache = self.populations.borrow_mut();
        if cache.len() >= 512
            || cache.values().map(|v| v.size()).sum::<usize>() + stats.size() > 2_000_000
        {
            cache.clear();
        }
        cache.insert(key, stats.clone());
        stats
    }

    /// Takes over which rows are hidden and which cells are one. Returns whether the latter
    /// changed, because results can fit then that didn't before, or the other way around.
    fn rows(&mut self, tables: &[Table]) -> bool {
        let merged = tables.iter().zip(&self.bands).flat_map(|(t, band)| {
            let by = band.min.col;
            t.merges.iter().map(move |Rect { min, max }| {
                Rect::new(
                    Pos::new(min.col + by, min.row),
                    Pos::new(max.col + by, max.row),
                )
            })
        });
        let merged: Vec<_> = merged.collect();
        let changed = merged != self.calc.references.merged;
        self.calc.references.merged = merged;
        self.calc.references.rows = self
            .bands
            .iter()
            .zip(tables)
            .map(|(band, t)| {
                (
                    *band,
                    t.hidden_rows.clone(),
                    t.filter
                        .as_ref()
                        .map(|f| f.hidden.clone())
                        .unwrap_or_default(),
                )
            })
            .collect();
        changed
    }

    pub(super) fn rows_match(&self, tables: &[Table]) -> bool {
        if !self.calc.references.inputs.values().any(|s| {
            parse::tokenize(&names::masked(s)).0.windows(2).any(|w| {
                matches!(&w[0].tok,Tok::Name(n) if n == "SUBTOTAL" || n == "AGGREGATE")
                    && w[1].tok == Tok::Open
            })
        }) {
            return true;
        }
        self.calc.references.rows.len() == tables.len()
            && self
                .calc
                .references
                .rows
                .iter()
                .zip(tables)
                .all(|((_, h, f), t)| {
                    h == &t.hidden_rows
                        && f.as_slice()
                            == t.filter.as_ref().map_or(&[][..], |f| f.hidden.as_slice())
                })
    }

    fn prepare(&mut self, tables: &[Table]) -> Option<Vec<Pos>> {
        self.populations.get_mut().clear();
        #[cfg(test)]
        {
            self.runs += 1;
        }
        let changed = self.cells(tables);
        self.calc.pivots = tables
            .iter()
            .enumerate()
            .filter_map(|(i, t)| {
                Some(crate::engine::pivot::Pivot {
                    range: self.bands[i],
                    source: t.data.clone().filter(|_| !t.failed)?,
                })
            })
            .collect();
        changed
    }

    fn cells(&mut self, tables: &[Table]) -> Option<Vec<Pos>> {
        let same = self.sources.len() == tables.len()
            && self
                .sources
                .iter()
                .zip(tables)
                .all(|((id, name, cols, rows, _), t)| {
                    (*id, name, *cols, *rows) == (t.id, &t.name, t.cols, t.rows)
                });
        if same {
            let mut changed = Vec::new();
            for (i, table) in tables.iter().enumerate() {
                for p in table.sheet.changed_cells(&self.sources[i].4) {
                    if p.col >= table.cols || p.row >= table.rows {
                        continue;
                    }
                    let at = self.address(i, p);
                    let mut cell = table.sheet.cell(p).cloned().unwrap_or_default();
                    self.calc.references.inputs.remove(&at);
                    if cell.is_formula() {
                        self.calc.references.inputs.insert(at, cell.input.clone());
                        cell.input = self.formula(tables, i, &cell.input).into();
                    }
                    self.sheet.put(at, cell);
                    changed.push(at);
                }
                self.sources[i].4 = table.sheet.clone();
            }
            return Some(changed);
        }
        self.sheet = Sheet::default();
        self.bands.clear();
        let mut left = 0;
        for t in tables {
            let end = Pos::new(left + t.cols - 1, t.rows - 1);
            self.bands.push(Rect::new(Pos::new(left, 0), end));
            left += t.cols;
        }
        self.calc.tables(&self.bands);
        self.calc.references.tables = tables
            .iter()
            .zip(&self.bands)
            .map(|(t, r)| (t.name.clone(), *r))
            .collect();
        self.calc.references.inputs.clear();
        for (i, table) in tables.iter().enumerate() {
            for (&p, cell) in table.sheet.cells() {
                // A resize preview can temporarily hide formatted empty cells.
                if p.col >= table.cols || p.row >= table.rows {
                    continue;
                }
                let mut cell = cell.clone();
                if cell.is_formula() {
                    self.calc
                        .references
                        .inputs
                        .insert(self.address(i, p), cell.input.clone());
                    cell.input = self.formula(tables, i, &cell.input).into();
                }
                self.sheet.put(self.address(i, p), cell);
            }
        }
        self.sources = tables
            .iter()
            .map(|t| (t.id, t.name.clone(), t.cols, t.rows, t.sheet.clone()))
            .collect();
        None
    }

    /// Every cell with an error: its table, its place there, and what is wrong.
    pub(super) fn errors(&self) -> impl Iterator<Item = (usize, Pos, ErrorKind)> {
        self.errors.iter().copied()
    }

    fn refresh_errors(&mut self) {
        self.error_sources.get_mut().clear();
        let wrong = self
            .calc
            .values()
            .iter()
            .filter_map(|(at, c)| match c.value {
                Value::Err(e) => Some((at, e)),
                _ => None,
            });
        self.errors = wrong
            .filter_map(|(at, e)| {
                let i = self.bands.iter().position(|band| band.contains(*at))?;
                Some((i, Pos::new(at.col - self.bands[i].min.col, at.row), e))
            })
            .collect();
    }

    pub(super) fn error_source(
        &self,
        tables: &[Table],
        owner: usize,
        at: Pos,
        error: ErrorKind,
    ) -> Option<(usize, Pos)> {
        let table = tables.get(owner)?;
        if error == ErrorKind::Value
            || table.clamp(at) != at
            || !table.sheet.cell(at).is_some_and(|c| c.is_formula())
        {
            return None;
        }
        let mut known = self.error_sources.borrow_mut();
        if let Some(source) = known.get(&(owner, at)) {
            return *source;
        }
        let input = tables[owner].sheet.input(at);
        let tokens = parse::tokenize(&names::masked(input)).0;
        // Error-catching and lookup functions can read an error without returning it.
        let direct = tokens.array_windows().all(|[a, b]| {
            !matches!(&a.tok, Tok::Name(n) if b.tok == Tok::Open &&
                !["SUM", "AVERAGE", "MIN", "MAX", "PRODUCT", "ABS"].contains(&n.as_str()))
        });
        let direct = direct
            && self.inspect(tables, owner, at, input, |expr, env| {
                !super::errors::local_error(expr, env, error, &|range| {
                    self.errors
                        .iter()
                        .any(|&(i, cell, e)| e == error && range.contains(self.address(i, cell)))
                })
            })
            && !matches!(
                error,
                ErrorKind::Array
                    | ErrorKind::Parse
                    | ErrorKind::Circular
                    | ErrorKind::Limit
                    | ErrorKind::Callback
            );
        let refs = names::references(input);
        let source = direct
            .then(|| {
                self.errors
                    .iter()
                    .find(|&&(i, cell, e)| {
                        (i, cell) != (owner, at)
                            && e == error
                            && refs.iter().any(|r| {
                                r.target(tables, owner)
                                    .is_some_and(|(j, range)| j == i && range.contains(cell))
                            })
                    })
                    .map(|&(i, cell, _)| (i, cell))
            })
            .flatten();
        known.insert((owner, at), source);
        source
    }

    /// What all parts of a selection add up to.
    pub(super) fn summaries(&self, i: usize, table: &Table, parts: &[Rect]) -> Summary {
        if let [one] = parts {
            return self.summary(i, table, *one);
        }
        // What is hidden can change without a recalculation.
        let whole = table.filter.is_none() && !parts.iter().any(|r| table.hides(*r));
        let mut known = self.added.borrow_mut();
        if let Some((table, known, sum)) = &*known
            && whole
            && (*table, &known[..]) == (i, parts)
        {
            return *sum;
        }
        let each = parts.iter().map(|r| self.summary(i, table, *r));
        let sum = each.fold(Summary::default(), Summary::with);
        *known = whole.then(|| (i, parts.to_vec(), sum));
        sum
    }

    pub(super) fn summary(&self, i: usize, table: &Table, range: Rect) -> Summary {
        let mut r = Rect::new(self.address(i, range.min), self.address(i, range.max));
        // A total under its own rows would count them twice.
        if table.is_footer(r.max.row) && r.rows() > 1 {
            r.max.row -= 1;
        }
        if table.filter.is_some() || table.hides(range) {
            let left = self.bands[i].min.col;
            let seen = |at: Pos| table.visible(Pos::new(at.col - left, at.row));
            self.calc.summary_where(r, seen)
        } else {
            self.calc.summary(r)
        }
    }

    /// All that the result in this cell fills, from the cell of its formula on.
    pub(super) fn area(&self, i: usize, at: Pos) -> Rect {
        let at = self.address(i, at);
        let Rect { min, max } = self.calc.filled_by(self.calc.owner(at).unwrap_or(at));
        let by = self.bands[i].min.col;
        Rect::new(
            Pos::new(min.col - by, min.row),
            Pos::new(max.col - by, max.row),
        )
    }

    /// Whether the result of an array formula goes into one of these cells.
    pub(super) fn fills(&self, i: usize, r: Rect) -> bool {
        let r = Rect::new(self.address(i, r.min), self.address(i, r.max));
        self.calc.references.owners.keys().any(|at| r.contains(*at))
    }

    /// Outputs of array formulas, excluding the formula cells themselves.
    pub(super) fn spilled(&self, i: usize) -> impl Iterator<Item = Pos> + '_ {
        let band = self.bands[i];
        self.calc
            .references
            .owners
            .range(band.min..=band.max)
            .map(move |(at, _)| Pos::new(at.col - band.min.col, at.row))
    }

    fn address(&self, i: usize, p: Pos) -> Pos {
        Pos::new(self.bands[i].min.col + p.col, p.row)
    }

    pub(super) fn display(&self, i: usize, p: Pos) -> String {
        let at = self.address(i, p);
        let mut shown = self.shown.borrow_mut();
        if let Some(text) = shown.get(&at) {
            return text.clone();
        }
        if shown.len() >= 4_096 {
            shown.clear();
        }
        #[cfg(test)]
        self.displays.set(self.displays.get() + 1);
        let text = self.calc.display(&self.sheet, at);
        if text.len() <= 4_096 {
            shown.insert(at, text.clone());
        }
        text
    }

    pub(super) fn format(&self, i: usize, p: Pos) -> Format {
        let pos = self.address(i, p);
        self.calc
            .values()
            .get(&pos)
            .map_or_else(|| self.sheet.style(pos).format, |c| c.format)
    }

    pub(super) fn value(&self, i: usize, p: Pos) -> Value {
        self.calc.value(self.address(i, p))
    }

    pub(super) fn link(&self, i: usize, p: Pos) -> Option<&str> {
        self.calc.link(self.address(i, p))
    }

    pub(super) fn dynamic_reads(&self, i: usize, p: Pos) -> Option<Vec<(usize, Rect)>> {
        let reads = self.calc.references.reads.get(&self.address(i, p))?;
        Some(
            reads
                .iter()
                .flat_map(|r| {
                    self.bands.iter().enumerate().filter_map(move |(i, band)| {
                        let (left, right) =
                            (r.min.col.max(band.min.col), r.max.col.min(band.max.col));
                        (left <= right).then(|| {
                            (
                                i,
                                Rect::new(
                                    Pos::new(left - band.min.col, r.min.row),
                                    Pos::new(right - band.min.col, r.max.row),
                                ),
                            )
                        })
                    })
                })
                .collect(),
        )
    }

    pub(super) fn uses_tables(&self, owner: usize, at: Pos, tables: &[usize]) -> bool {
        let at = self.address(owner, at);
        let references = &self.calc.references;
        references
            .reads
            .get(&at)
            .into_iter()
            .chain(references.addresses.get(&at))
            .flatten()
            .any(|r| {
                tables.iter().any(|&i| {
                    let band = self.bands[i];
                    r.min.col <= band.max.col && r.max.col >= band.min.col
                })
            })
    }

    pub(super) fn inspect(
        &self,
        tables: &[Table],
        owner: usize,
        at: Pos,
        input: &str,
        check: impl FnOnce(&parse::Expr, &crate::engine::eval::Env<'_>) -> bool,
    ) -> bool {
        let input = self.formula(tables, owner, input);
        let (seed, now) = self.calc.moment();
        let seed = std::cell::Cell::new(seed);
        let link = RefCell::new(None);
        let env = crate::engine::eval::Env {
            values: self.calc.values(),
            scratch: None,
            sheet: &self.sheet,
            references: &self.calc.references,
            trace: None,
            used: self.sheet.used(),
            at: self.address(owner, at),
            now,
            seed: &seed,
            names: None,
            link: &link,
            pivots: &self.calc.pivots,
            formulas: None,
            guesses: None,
        };
        input
            .strip_prefix('=')
            .is_some_and(|input| parse::parse(input).is_ok_and(|expr| check(&expr, &env)))
    }

    pub(super) fn implicit(&self, tables: &[Table], at: (usize, usize), input: &str) -> Vec<Rect> {
        let mut reads = vec![];
        if let Ok(expr) = parse::parse(&self.formula(tables, at.0, input)[1..]) {
            crate::engine::sheet::implicit_targets(&expr, &BTreeMap::new(), &mut reads);
        }
        let band = self.bands[at.1];
        reads.retain(|r| band.contains(r.min));
        for r in &mut reads {
            (r.min.col, r.max.col) = (r.min.col - band.min.col, r.max.col - band.min.col);
        }
        reads
    }

    fn formula(&self, tables: &[Table], owner: usize, input: &str) -> String {
        let mut out = String::new();
        let mut last = 0;
        for r in names::references(input) {
            out.push_str(&input[last..r.span.start]);
            match r.target(tables, owner) {
                Some((i, local)) => {
                    let rect = Rect::new(self.address(i, local.min), self.address(i, local.max));
                    out.push_str(&rect.to_string());
                    if r.reference.end.is_some() && rect.is_single() {
                        out.push(':');
                        out.push_str(&rect.to_string());
                    }
                }
                None => out.push_str(ErrorKind::Ref.text()),
            }
            last = r.span.end;
        }
        out.push_str(&input[last..]);
        // COLUMN would expose the scratch coordinates of later tables.
        if parse::tokenize(&out)
            .0
            .array_windows()
            .any(|[a, b]| matches!(&a.tok, Tok::Name(n) if n == "COLUMN") && b.tok == Tok::Open)
        {
            return "=#NAME?".into();
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A1: Pos = Pos::new(0, 0);
    const B2: Pos = Pos::new(1, 1);

    fn pair() -> [Table; 2] {
        ["Revenue", "Summary"].map(|name| Table::new(name, Sheet::default()))
    }

    #[test]
    fn qualified_and_local_cells_recalculate_together() {
        let mut tables = pair();
        let mut results = Results::default();
        let input = "=SUM(revenue::$B$2:B5)+B2";
        tables[0].sheet.enter(B2, "$5");
        tables[0].sheet.enter(Pos::new(1, 4), "$7");
        tables[1].sheet.enter(B2, "2");
        tables[1].sheet.enter(A1, input);
        results.run(&tables);
        assert_eq!(results.display(1, A1), "$14.00");
        tables[0].sheet.enter(B2, "$1");
        tables[0].cols = 7;
        results.run(&tables);
        assert_eq!(results.value(1, A1), Value::Num(10.0));
        assert_eq!(tables[1].sheet.input(A1), input);
    }

    #[test]
    fn a_cell_keeps_its_random_number_while_others_change() {
        let mut tables = pair();
        let mut results = Results::default();
        tables[1].sheet.enter(B2, "=RAND()");
        results.run(&tables);
        let before = results.value(1, B2);
        tables[0].sheet.enter(B2, "=RAND()");
        tables[0].cols = 7;
        results.again(&tables);
        assert_eq!(results.value(1, B2), before);
        assert_ne!(results.value(0, B2), before);
        results.run(&tables);
        assert_ne!(results.value(1, B2), before);
    }

    #[test]
    fn cross_table_cycles_are_reported() {
        let mut tables = pair();
        let mut results = Results::default();
        tables[0].sheet.enter(A1, "=Summary::A1");
        tables[1].sheet.enter(A1, "=Revenue::A1");
        results.run(&tables);
        assert_eq!(results.display(0, A1), "#CIRC!");
        assert_eq!(results.display(1, A1), "#CIRC!");
    }

    #[test]
    fn fx1_cycle_members_cannot_catch_their_own_error() {
        for (first, second) in [(B2, Pos::new(2, 1)), (Pos::new(2, 1), B2)] {
            let mut tables = pair();
            tables[0].sheet.enter(first, &format!("={second}"));
            tables[0]
                .sheet
                .enter(second, &format!("=IFERROR({first},7)"));
            let mut results = Results::default();
            results.run(&tables);
            for at in [first, second] {
                assert_eq!(results.display(0, at), "#CIRC!", "{at}");
            }
            // A new reader sorts before the cached circle.
            tables[0]
                .sheet
                .enter(Pos::new(0, 1), &format!("=IFERROR({second},0)"));
            results.again(&tables);
            assert_eq!(results.value(0, Pos::new(0, 1)), Value::Num(0.0));
            let mut full = Results::default();
            full.at(results.moment(), &tables);
            assert_eq!(results.calc.values(), full.calc.values());
        }
    }

    #[test]
    fn fx1_overlapping_cycles_leave_only_readers_to_normal_error_rules() {
        let mut tables = pair();
        tables[0].cols = 6;
        for (col, input) in [
            (0, "=B2+C2"),
            (1, "=IFERROR(A2,7)"),
            (2, "=IFERROR(B2,8)"),
            (3, "=IFERROR(A2,9)"),
            (4, "=ISERROR(B2)"),
            (5, "=FORMULATEXT(A2)"),
        ] {
            tables[0].sheet.enter(Pos::new(col, 1), input);
        }
        tables[1].sheet.enter(A1, "=Revenue::B2");
        tables[1].sheet.enter(B2, "=IFERROR(Revenue::C2,12)");
        let mut results = Results::default();
        results.run(&tables);
        for col in 0..3 {
            assert_eq!(results.display(0, Pos::new(col, 1)), "#CIRC!");
        }
        assert_eq!(results.value(0, Pos::new(3, 1)), Value::Num(9.0));
        assert_eq!(results.value(0, Pos::new(4, 1)), Value::Bool(true));
        assert_eq!(results.value(0, Pos::new(5, 1)), Value::text("=B2+C2"));
        assert_eq!(results.display(1, A1), "#CIRC!");
        assert_eq!(results.value(1, B2), Value::Num(12.0));
    }

    #[test]
    fn fx1_editing_breaking_and_reopening_cross_table_cycles_agree() {
        let mut tables = pair();
        tables[0].sheet.enter(B2, "=IFERROR(Summary::B2,7)");
        tables[1].sheet.enter(B2, "=IFERROR(Revenue::B2,8)");
        tables[1].sheet.enter(A1, "=IFERROR(B2,9)");
        let mut results = Results::default();
        results.run(&tables);
        for input in ["3", "=IFERROR(Revenue::B2,8)", "=B2", ""] {
            tables[1].sheet.enter(B2, input);
            results.again(&tables);
            let mut reopened = pair();
            for (to, from) in reopened.iter_mut().zip(&tables) {
                let saved = crate::store::SheetData::of(&from.sheet);
                let saved: crate::store::SheetData =
                    serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap();
                to.sheet = saved.sheet();
            }
            let mut full = Results::default();
            full.at(results.moment(), &reopened);
            assert_eq!(results.calc.values(), full.calc.values(), "{input}");
            if input.starts_with('=') {
                assert_eq!(results.display(1, B2), "#CIRC!");
                assert_eq!(results.value(1, A1), Value::Num(9.0));
            } else {
                assert_eq!(
                    results.value(0, B2),
                    Value::Num(if input.is_empty() { 0.0 } else { 3.0 })
                );
            }
        }
    }

    #[test]
    fn fx2_conditional_totals_do_not_read_beyond_the_target() {
        let mut tables = pair();
        for row in 0..3 {
            tables[0].sheet.enter(Pos::new(0, row), "1");
            tables[0]
                .sheet
                .enter(Pos::new(1, row), &(10 + row).to_string());
        }
        tables[1]
            .sheet
            .enter(A1, "=SUMIFS(Revenue::B1,Revenue::A1:A3,\">0\")");
        let mut results = Results::default();
        results.run(&tables);
        assert_eq!(results.display(1, A1), "#VALUE!");
        tables[0].sheet.enter(B2, "999");
        results.again(&tables);
        assert_eq!(results.display(1, A1), "#VALUE!");
        tables[1]
            .sheet
            .enter(A1, "=SUMIFS(Revenue::B1:B3,Revenue::A1:A3,\">0\")");
        results.again(&tables);
        assert_eq!(results.value(1, A1), Value::Num(1021.0));
        let mut full = Results::default();
        full.at(results.moment(), &tables);
        assert_eq!(results.calc.values(), full.calc.values());
    }

    #[test]
    fn addresses_stay_inside_their_table() {
        let mut tables = pair();
        tables[1].cols = 5;
        tables[1].rows = 7;
        let mut results = Results::default();
        results.run(&tables);
        let formula = |i, input: &str| results.formula(&tables, i, input);
        assert_eq!(formula(1, "=COLUMN()"), "=#NAME?");
        assert_eq!(formula(0, "=Summary::E7"), "=I7");
        assert_eq!(formula(1, "=SUM(1:1)"), "=SUM(E1:I1)");
        assert_eq!(formula(1, "=Revenue::B:B"), "=B1:B6");
        assert_eq!(formula(1, r#"="Revenue::A1"&A1"#), r#"="Revenue::A1"&E1"#);
        for bad in ["=F1", "=A8", "=Revenue::D1:E1", "=Unknown::A1"] {
            assert_eq!(formula(1, bad), "=#REF!");
        }
    }

    #[test]
    fn sp1_changed_cells_and_cross_table_dependents_only() {
        let mut tables = pair();
        tables[0].sheet.enter(A1, "5");
        tables[0].sheet.enter(B2, "=A1+1");
        tables[1].sheet.enter(A1, "=Revenue::B2*2");
        tables[1].sheet.enter(B2, "=3+4");
        let mut results = Results::default();
        results.run(&tables);
        tables[0].sheet.enter(A1, "9");
        results.run(&tables);
        assert_eq!(results.value(1, A1), Value::Num(20.0));
        assert_eq!(results.calc.evaluated, 2);
        results.again(&tables);
        assert_eq!(results.calc.evaluated, 0);
        tables[0].sheet.clear(Rect::cell(A1));
        results.run(&tables);
        assert_eq!(results.value(1, A1), Value::Num(2.0));
        assert_eq!(results.calc.evaluated, 2);
    }

    #[test]
    fn sp1_ranges_cycles_formula_text_and_volatile_match_full() {
        let mut tables = pair();
        for (i, p, text) in [
            (0, A1, "5"),
            (0, B2, "=SUM(A:A)"),
            (0, Pos::new(2, 1), "=Summary::A1"),
            (1, A1, "=Revenue::C2"),
            (1, B2, "=RAND()+RANDBETWEEN(1,99)"),
            (1, Pos::new(2, 1), "=NOW()+TODAY()"),
            (1, Pos::new(3, 1), "=FORMULATEXT(Revenue::C2)"),
        ] {
            tables[i].sheet.enter(p, text);
        }
        let mut results = Results::default();
        for (n, (p, text)) in [
            (A1, "9"),
            (Pos::new(2, 1), "=A1"),
            (Pos::new(2, 1), ""),
            (A1, "12%"),
        ]
        .into_iter()
        .enumerate()
        {
            tables[0].sheet.enter(p, text);
            let moment = (123 + n as u64, 46_000.5 + n as f64);
            results.at(moment, &tables);
            let mut full = Results::default();
            full.at(moment, &tables);
            assert_eq!(results.calc.values(), full.calc.values());
        }
        assert_eq!(results.value(0, B2), Value::Num(0.12));
        assert_eq!(results.value(1, A1), Value::Num(0.0));
    }

    #[test]
    fn sp1_random_edits_match_full_calculation() {
        let mut seed = 73_u64;
        let mut next = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 32) as u32
        };
        let mut tables: Vec<_> = (0..3)
            .map(|i| {
                let mut t = Table::new(&format!("T{i}"), Sheet::default());
                t.rows = 30;
                for row in 0..t.rows {
                    t.sheet.enter(Pos::new(0, row), &(next() % 10).to_string());
                    t.sheet.enter(
                        Pos::new(1, row),
                        &format!("=IF(A{0}<5,A{0}*2,SUM(A1:A{0}))", row + 1),
                    );
                    t.sheet.enter(
                        Pos::new(2, row),
                        &format!("=T{}::B{}+B{}", (i + 1) % 3, row + 1, row + 1),
                    );
                }
                t
            })
            .collect();
        let mut results = Results::default();
        results.at((1, 46_000.0), &tables);
        for n in 0..100 {
            let i = next() as usize % tables.len();
            let at = Pos::new(next() % 4, next() % 30);
            let text = match next() % 6 {
                0 => String::new(),
                1 => "=A1+B1".into(),
                2 => "=SUM(A:A)".into(),
                3 => "=RAND()+NOW()".into(),
                4 => "'007".into(),
                _ => (next() % 100).to_string(),
            };
            tables[i].sheet.enter(at, &text);
            if n % 17 == 0 {
                tables[i]
                    .sheet
                    .restyle(Rect::cell(at), |st| st.format = Format::Text);
            }
            let moment = (17 + n, 46_000.0 + n as f64);
            results.at(moment, &tables);
            let mut full = Results::default();
            full.at(moment, &tables);
            assert_eq!(results.calc.values(), full.calc.values(), "edit {n}");
        }
    }

    #[test]
    fn results_that_can_fill_cells_leave_unaffected_formulas_alone() {
        let mut tables = pair();
        tables[0].rows = 200;
        let sheet = &mut tables[0].sheet;
        for row in 0..200 {
            sheet.enter(Pos::new(0, row), &row.to_string());
            sheet.enter(Pos::new(1, row), &format!("=A{}*2", row + 1));
        }
        sheet.enter(Pos::new(2, 0), "=INDEX(B1:B200,11)");
        sheet.enter(Pos::new(3, 0), "=C1+1");
        let mut results = Results::default();
        results.run(&tables);
        for (text, lookup) in [("7", 14.0), ("50", 100.0)] {
            tables[0].sheet.enter(Pos::new(0, 10), text);
            results.run(&tables);
            assert_eq!(results.value(0, Pos::new(3, 0)), Value::Num(lookup + 1.0));
            assert!(results.calc.evaluated < 10, "{}", results.calc.evaluated);
        }

        // Neither does one that fills them, while it comes, changes, meets another cell and goes.
        let [list, next, sum] = [(3, 4), (3, 6), (4, 0)].map(|(c, r)| Pos::new(c, r));
        for (at, text, shown) in [
            (list, "=A1:A3", 2.0),
            (sum, "=SUM(D5:D7)", 2.0),
            (Pos::new(0, 2), "9", 9.0),
            (next, "4", 4.0),
            (next, "", 9.0),
            (list, "", 0.0),
        ] {
            tables[0].sheet.enter(at, text);
            results.run(&tables);
            assert!(results.calc.evaluated < 10, "{}", results.calc.evaluated);
            let value = results.value(0, next).as_num().unwrap();
            assert_eq!(value, shown, "{at}: {text}");
            if at != next {
                let total = if text.is_empty() { 0.0 } else { shown + 1.0 };
                let expected = [Value::Empty, Value::Num(total)];
                assert!(expected.contains(&results.value(0, sum)), "{at}: {text}");
            }
        }
    }

    #[test]
    fn random_edits_with_results_that_can_fill_cells_match_full_calculation() {
        let some = [3_u64, 62].map(|n| compare_random_edits(n.wrapping_mul(0x9E37_79B9_7F4A_7C15)));
        let [partial, filled] = [0, 1].map(|i| some[0][i] + some[1][i]);
        let both = partial > 200 && filled > 100;
        assert!(both, "{partial} partial, {filled} filled");
    }

    /// How many of 400 edits took the short way, and after how many a result filled cells.
    fn compare_random_edits(mut seed: u64) -> [u32; 2] {
        let mut next = move |n: u32| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 32) as u32 % n
        };
        let mut tables: Vec<_> = (0..2)
            .map(|i| {
                let mut t = Table::new(&format!("T{i}"), Sheet::default());
                (t.cols, t.rows) = (7, 24);
                for row in 0..16 {
                    t.sheet.enter(Pos::new(0, row), &next(10).to_string());
                    let double = format!("=A{}*2", row + 1);
                    t.sheet.enter(Pos::new(1, row), &double);
                }
                t
            })
            .collect();
        let all = Rect::new(A1, Pos::new(20, 40));
        let mut results = Results::default();
        results.at((1, 46_000.0), &tables);
        let (mut partial, mut filled) = (0, 0);
        // What needs a full calculation is soon taken back, so that both ways get their turn.
        let mut unusual = Vec::new();
        for n in 0..400_u32 {
            let (mut i, mut at) = (next(2) as usize, Pos::new(next(7), next(18)));
            let [r, q] = [1 + next(16), next(10)];
            let plain = at.col < 2 && next(8) > 0;
            let mut text = match next(if plain { 5 } else { 24 }) {
                0 => String::new(),
                1 | 2 => q.to_string(),
                16 => format!("{q}0%"),
                17 => format!("${q}"),
                18 => format!("=SUMIFS(C1:C16,A1:A16,{q})"),
                19 => format!("=VLOOKUP({q},A1:C16,{},FALSE)", 1 + r % 4),
                20 => format!("=IF(A{r}>4,C{r},D{r}*2)"),
                21 => format!("=ROW(C{r})"),
                22 => format!("=LET(r,IF(A{r}>4,C1:C4,D1:D4),SUMIF(A1:A9,\">{q}\",r))"),
                23 => format!("=FORMULATEXT(IF(A{r}>4,C{r},D{r}))"),
                3 if plain => format!("{q}0%"),
                4 if plain => format!("${q}"),
                3 => format!("=INDEX(A1:B16,{r},{})", 1 + q % 2),
                4 => format!("=INDEX(B1:B16,MATCH({q},A1:A16,0))"),
                5 => format!("=LET(a,A{r},b,B{r},IF(a>4,a,b))"),
                6 => format!("=SUM(FILTER(A1:A16,A1:A16>{q},0))"),
                7 => "=ROWS(UNIQUE(A:A))".into(),
                8 => "=SUMPRODUCT(--(A:A=\"\"))".into(),
                9 => format!("=IFERROR(XLOOKUP({q},A1:A16,B1:B16),-1)"),
                10 => format!("=INDIRECT(\"B\"&{r})"),
                11 => format!("=T{}::A{r}+RAND()+NOW()", 1 - i),
                12 => format!("=SUMIF(A1:A9,\">{q}\",B1)+COUNTBLANK(A1:A20)"),
                13 => format!("=IF(A{r}>7,A{r}:A{},A{r})", r + 1),
                14 => format!("=SEQUENCE({})", 1 + q % 3),
                _ => format!("=B{r}+C{r}+D{r}"),
            };
            if !unusual.is_empty() && next(2) == 0 {
                (i, at) = unusual.pop().unwrap();
                text.clear();
            }
            tables[i].sheet.enter(at, &text);
            let moment = (17 + u64::from(n), 46_000.0 + f64::from(n));
            results.at(moment, &tables);
            let evaluated = results.calc.evaluated;
            let mut full = Results::default();
            full.at(moment, &tables);
            assert_eq!(results.calc.values(), full.calc.values(), "{n}: {text}");
            for p in all.iter() {
                assert_eq!(results.calc.owner(p), full.calc.owner(p), "{n}: {p}");
                assert_eq!(results.calc.issue(p), full.calc.issue(p), "{n}: {p}");
            }
            filled += u32::from(all.iter().any(|p| full.calc.owner(p).is_some()));
            if evaluated * 2 < full.calc.evaluated {
                partial += 1;
                unusual.clear();
            } else if !text.is_empty() {
                unusual.push((i, at));
            }
        }
        [partial, filled]
    }

    #[test]
    fn sp1_offset_targets_and_blank_counts_refresh() {
        for (formula, expected) in [
            ("=SUMIF(A2:A3,\">0\",B2)", 60.0),
            ("=AVERAGEIF(A2:A3,\">0\",B2)", 30.0),
            ("=SUMIFS(B2:B3,A2:A3,\">0\")", 60.0),
            ("=AVERAGEIFS(B2:B3,A2:A3,\">0\")", 30.0),
            ("=MINIFS(B2:B3,A2:A3,\">0\")", 10.0),
            ("=MAXIFS(B2:B3,A2:A3,\">0\")", 50.0),
            ("=LOOKUP(2,A2:A3,B2)", 50.0),
        ] {
            let mut t = Table::new("Tasks", Sheet::default());
            for (p, text) in [
                (B2, "10"),
                (Pos::new(1, 2), "20"),
                (Pos::new(0, 1), "1"),
                (Pos::new(0, 2), "2"),
                (Pos::new(2, 1), formula),
            ] {
                t.sheet.enter(p, text);
            }
            let mut results = Results::default();
            results.run(std::slice::from_ref(&t));
            t.sheet.enter(Pos::new(1, 2), "50");
            results.run(std::slice::from_ref(&t));
            assert_eq!(
                results.value(0, Pos::new(2, 1)),
                Value::Num(expected),
                "{formula}"
            );
        }
    }

    #[test]
    fn blank_counts_include_every_cell_of_the_range() {
        for formula in ["=COUNTIF(B2:B3,\"\")", "=COUNTIFS(B2:B3,\"\")"] {
            let mut t = Table::new("Tasks", Sheet::default());
            t.sheet.enter(B2, "Done");
            t.sheet.enter(Pos::new(2, 1), formula);
            let mut results = Results::default();
            results.run(std::slice::from_ref(&t));
            assert_eq!(results.value(0, Pos::new(2, 1)), Value::Num(1.0));
            // Whatever else is in the table.
            t.sheet.enter(Pos::new(0, 2), "New task");
            results.run(std::slice::from_ref(&t));
            assert_eq!(results.value(0, Pos::new(2, 1)), Value::Num(1.0));
        }
    }

    #[test]
    #[ignore]
    fn sp1_timing_large_canvas() {
        // A single formula that could fill cells changes how all of them are calculated.
        for last in ["=A2000+50", "=IF(A2000>0,A2000+50)"] {
            let mut table = Table::new("Large", Sheet::default());
            (table.cols, table.rows) = (51, 2_000);
            for row in 0..table.rows {
                table.sheet.enter(Pos::new(0, row), "1");
                for col in 1..table.cols {
                    let formula = format!("=A{}+{col}", row + 1);
                    table.sheet.enter(Pos::new(col, row), &formula);
                }
            }
            table.sheet.enter(Pos::new(50, 1_999), last);
            let mut project = crate::canvas::Project::new("Timing".into(), vec![table]);
            let mut times = Vec::new();
            for n in 2..7 {
                let undo = project.tables[0].sheet.clone();
                let start = std::time::Instant::now();
                project.tables[0].sheet.enter(A1, &n.to_string());
                project.recalculate();
                times.push(start.elapsed().as_secs_f64() * 1_000.0);
                std::hint::black_box(undo);
                assert_eq!(project.results.value(0, B2), Value::Num(2.0));
                assert_eq!(project.results.calc.evaluated, 50);
            }
            times.sort_by(f64::total_cmp);
            eprintln!("SP-1: 100,000 formulas, {last}, edit + recalculate: {times:?} ms");
        }
    }

    #[test]
    fn sp2_display_cache_is_bounded_and_follows_recalculation() {
        let mut tables = pair();
        tables[0].rows = 2_000;
        tables[0].sheet.enter(A1, "12%");
        tables[1].sheet.enter(A1, "=Revenue::A1+Revenue::A1");
        let mut results = Results::default();
        results.run(&tables);
        assert_eq!(results.display(1, A1), "24%");
        assert_eq!(results.display(1, A1), "24%");
        assert_eq!(results.displays.get(), 1);
        for row in 0..2_000 {
            for col in 0..4 {
                let at = Pos::new(col, row);
                assert_eq!(
                    results.display(0, at),
                    results.calc.display(&results.sheet, at)
                );
            }
        }
        assert!(results.shown.borrow().len() <= 4_096);
        tables[0].sheet.enter(A1, "25%");
        results.run(&tables);
        assert_eq!(results.display(1, A1), "50%");
        tables[1]
            .sheet
            .restyle(Rect::cell(A1), |s| s.decimals = Some(2));
        results.again(&tables);
        assert_eq!(results.display(1, A1), "50.00%");
        let long = "x".repeat(4_097);
        tables[0].sheet.enter(A1, &long);
        results.run(&tables);
        assert_eq!(results.display(0, A1), long);
        assert!(!results.shown.borrow().contains_key(&A1));
    }
}
