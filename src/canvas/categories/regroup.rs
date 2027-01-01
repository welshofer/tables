//! Rows go to their groups for real, as they do when someone sorts them: with their formulas, their
//! heights and what else belongs to them.

use super::super::{Canvas, Project, Table, names, pivot::OPEN};
use super::Path;
use crate::engine::refs::{Axis, Corner, Reference};
use crate::engine::{Cell, Pos, Rect};
use rune::Tx;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;
use uuid::Uuid;

/// Where the rows of a table went, by where they were.
pub(in crate::canvas) type Shift = (Uuid, BTreeMap<u32, u32>);

pub(in crate::canvas) const LINKED: &str =
    "Rows can’t move to their groups while the canvas is linked to Google Sheets.";
const FORMULA: &str = "Moving rows to their groups would pull apart a range that a formula uses. \
                       Change the formula first.";
const CHART: &str = "Moving rows to their groups would pull apart the rows of a chart. Change the \
                     chart’s data first.";
const RULE: &str = "Moving rows to their groups would pull apart the rows of a highlighting rule. \
                    Remove the rule first.";
const PIVOT: &str = "Moving rows to their groups would pull apart the source rows of a pivot table. \
                     Change its Source Rows first.";
const TOTAL: &str = "Moving rows to their groups would change which row counts as the total.";

/// How long a script in another app or in Terminal has to be quiet before rows go to their groups.
const PAUSE: f64 = 2.0;

const OUTSIDE: &str = "Header rows, header columns, and footer rows stay in place.";
const COMPUTED: &str = "A formula sets the category of these rows, so they stay in their group.";

/// Where these cells are once rows have moved, if they are still together.
fn follow(r: Rect, area: Rect, rows: &BTreeMap<u32, u32>, free: &BTreeSet<u32>) -> Option<Rect> {
    let axis = |at| Some(Axis { at, abs: false });
    let corner = |at: Pos| Corner {
        col: axis(at.col),
        row: axis(at.row),
    };
    let r = Reference {
        start: corner(r.min),
        end: Some(corner(r.max)),
    };
    r.regrouped(area, rows, free).map(|r| r.rect())
}

impl Table {
    pub(in crate::canvas) fn same_group(&self, a: u32, b: u32) -> bool {
        let [a, b] = [a, b].map(|row| self.group_of(row).map(|group| &group.path));
        a == b
    }

    /// What some rows need in their cells to be in the same group as another one.
    pub(in crate::canvas) fn joining(
        &self,
        rows: Range<u32>,
        beside: u32,
    ) -> Result<Vec<(Pos, Cell)>, &'static str> {
        let mut cells = vec![];
        if !self.categorized() {
            return Ok(cells);
        }
        let group = self.group_of(beside).ok_or(OUTSIDE)?;
        for row in rows {
            let own = self.group_of(row).ok_or(OUTSIDE)?;
            for (n, level) in self.categories.levels.iter().enumerate() {
                if own.path[n] == group.path[n] {
                    continue;
                }
                let at = Pos::new(level.col, row);
                let [from, to] = [Pos::new(level.col, beside), at]
                    .map(|at| self.sheet.cell(at).cloned().unwrap_or_default());
                if from.is_formula() || to.is_formula() {
                    return Err(COMPUTED);
                }
                let mut cell = Cell {
                    input: from.input,
                    ..to
                };
                cell.style.format = from.style.format;
                cells.push((at, cell));
            }
        }
        Ok(cells)
    }

    pub(in crate::canvas) fn put_cells(&mut self, cells: Vec<(Pos, Cell)>) {
        for (at, cell) in cells {
            self.sheet.put(at, cell);
        }
    }

    /// Lets new rows begin in the group of the one beside them, with its values.
    pub(in crate::canvas) fn join_group(&mut self, rows: Range<u32>, beside: u32) {
        let levels = self.categories.levels.iter();
        let cells = levels.filter_map(|level| {
            let cell = self.sheet.cell(Pos::new(level.col, beside))?;
            let typed = !cell.input.is_empty() && !cell.is_formula();
            typed.then(|| (level.col, cell.clone()))
        });
        let cells: Vec<_> = cells.collect();
        if !self.categorized() || cells.is_empty() {
            return;
        }
        let blank = self.before_entry(rows.clone());
        for row in rows {
            for (col, like) in &cells {
                let at = Pos::new(*col, row);
                let mut cell = self.sheet.cell(at).cloned().unwrap_or_default();
                cell.input = like.input.clone();
                cell.style.format = like.style.format;
                self.sheet.put(at, cell);
            }
        }
        self.after_entry(blank, |_| false);
    }
}

impl Project {
    /// The groups around the active cell: their values, and what they are called.
    pub(in crate::canvas) fn selected_group(&self) -> Option<(Vec<String>, String)> {
        let (i, at) = self.active;
        let t = &self.tables[i];
        let around = t.sections.list.iter().filter(|g| g.rows.contains(&at.row));
        let names: Vec<_> = around.map(|group| group.name.as_str()).collect();
        Some((t.group_of(at.row)?.path.clone(), names.join(", ")))
    }

    /// Moves the rows of a table to their groups and says whether any had to. Inside of these they
    /// are sorted by some columns, or stay as they were. Those that changed their group join the
    /// ranges they come into, as inserted rows do. All others in a range must stay together.
    pub(super) fn regroup(&mut self, i: usize, by: &[(u32, bool)]) -> Result<bool, &'static str> {
        let t = &self.tables[i];
        let mut order: Vec<_> = t.body().collect();
        self.sort_by(i, &mut order, by);
        let keys: BTreeMap<_, _> = self.group_keys(i).into_iter().collect();
        order.sort_by(|a, b| t.categories.compare(&keys[a], &keys[b]));
        let changed = t.sections.changed().into_keys().collect();
        self.put_in_order(i, order, &changed, !by.is_empty())
    }

    /// The same after a change. If its rows can't go they stay for now, but those of later changes
    /// don't wait for them. The answer says whether any went, or why those of this one didn't.
    fn regroup_changed(&mut self, i: usize) -> (bool, Option<&'static str>) {
        let went = self.regroup(i, &[]);
        let fresh = self.tables[i].sections.fresh();
        let went = match went {
            Err(_) if fresh.is_empty() => Ok(false),
            Err(_) => self.regroup_only(i, &fresh),
            went => went,
        };
        if went.is_err() {
            Arc::make_mut(&mut self.tables[i].sections)
                .held
                .extend(fresh);
        }
        (went == Ok(true), went.err())
    }

    /// Moves only these rows to their groups, to the same places as `regroup`.
    fn regroup_only(&mut self, i: usize, some: &BTreeMap<u32, Path>) -> Result<bool, &'static str> {
        let t = &self.tables[i];
        let keys: BTreeMap<_, _> = self.group_keys(i).into_iter().collect();
        let others = t.body().filter(|row| !some.contains_key(row));
        let mut order: Vec<_> = others.collect();
        for row in some.keys() {
            let above = |other: &u32| {
                let way = t.categories.compare(&keys[other], &keys[row]);
                way.then(other.cmp(row)).is_lt() && !t.sections.held.contains_key(other)
            };
            let last = order.iter().rposition(above);
            order.insert(last.map_or(0, |last| last + 1), *row);
        }
        let free = some.keys().copied().collect();
        let before = t.sections.clone();
        let sections = Arc::make_mut(&mut self.tables[i].sections);
        // They are in place then, even though not all are.
        sections.homes.get_or_insert_default().extend(some.clone());
        let went = self.put_in_order(i, order, &free, false);
        if went.is_err() {
            self.tables[i].sections = before;
        }
        went
    }

    /// Puts the rows between the headings and the total in this order. Says whether any had to go
    /// elsewhere.
    fn put_in_order(
        &mut self,
        i: usize,
        order: Vec<u32>,
        free: &BTreeSet<u32>,
        sorting: bool,
    ) -> Result<bool, &'static str> {
        let rows: BTreeMap<_, _> = order.into_iter().zip(self.tables[i].body()).collect();
        if rows.iter().all(|(from, to)| from == to) {
            return Ok(false);
        }
        self.move_rows(i, rows, free, sorting)?;
        // The same luck as before, or a random number could send its row on at once.
        self.results.again(&self.tables);
        self.refresh();
        Ok(true)
    }

    /// Makes the total that closes a table its footer, below the rows that are still empty. So new
    /// rows go above it, and it counts them.
    pub(in crate::canvas) fn close_total(&mut self, i: usize) -> Result<(), &'static str> {
        let t = &self.tables[i];
        let Some(total) = t.closing_row().filter(|_| !t.footer) else {
            return Ok(());
        };
        let last = t.rows - 1;
        if total < last {
            let empty: BTreeSet<_> = (total + 1..last + 1).collect();
            let up = empty.iter().map(|row| (*row, row - 1));
            self.move_rows(i, up.chain([(total, last)]).collect(), &empty, false)?;
            self.stretch_footer(i, total, total, last - total);
        }
        self.tables[i].footer = true;
        self.results.again(&self.tables);
        self.refresh();
        Ok(())
    }

    /// Moves the rows of a table to where `rows` says, with everything that points at them. The
    /// canvas has to be worked out again then.
    fn move_rows(
        &mut self,
        i: usize,
        rows: BTreeMap<u32, u32>,
        free: &BTreeSet<u32>,
        sorting: bool,
    ) -> Result<(), &'static str> {
        if self.google.is_some() {
            return Err(LINKED);
        }
        let t = &self.tables[i];
        let [first, last] = [rows.first_key_value(), rows.last_key_value()];
        let [first, last] = [first, last].map(|row| *row.expect("rows to move").0);
        let area = Rect::new(Pos::new(0, first), Pos::new(t.cols - 1, last));
        let formulas = self.rewritten(i, |input, local| {
            names::regrouped(input, &t.name, local, t.cols, area, (&rows, free))
        });
        let formulas = formulas.ok_or(FORMULA)?;
        let charts = self
            .charts
            .iter()
            .map(|c| match c.table == i && !c.unlinked {
                true => follow(c.range, area, &rows, free),
                false => Some(c.range),
            });
        let charts = charts.collect::<Option<Vec<_>>>().ok_or(CHART)?;
        let rules = t.rules.iter().map(|rule| {
            let [left, right, top, bottom] = rule.area;
            let r = Rect::new(Pos::new(left, top), Pos::new(right, bottom));
            // Whoever sorts rows leaves a rule for some of them where it is, as in other tables.
            let r = follow(r, area, &rows, free).or(sorting.then_some(r))?;
            Some([r.min.col, r.max.col, r.min.row, r.max.row])
        });
        let rules = rules.collect::<Option<Vec<_>>>().ok_or(RULE)?;
        let spans = self.tables.iter().map(|other| {
            let pivot = other.pivot.as_ref().filter(|pivot| pivot.source == t.id);
            let Some([head, last]) = pivot.and_then(|pivot| pivot.span) else {
                return Some(None);
            };
            // The row with the headings can only stay where it is.
            let records = Rect::new(Pos::new(0, head + 1), Pos::new(0, last));
            let records = follow(records, area, &rows, free);
            let records = records.filter(|_| !rows.contains_key(&head))?;
            let last = if last == OPEN { OPEN } else { records.max.row };
            Some(Some([head, last]))
        });
        let spans = spans.collect::<Option<Vec<_>>>().ok_or(PIVOT)?;
        if !self.put_rows(i, area, &rows, formulas) {
            return Err(TOTAL);
        }
        self.select_rows(i, &rows);
        let t = &mut self.tables[i];
        let to = |row: &u32| rows.get(row).copied().unwrap_or(*row);
        t.hidden_rows = t.hidden_rows.iter().map(to).collect();
        for (rule, area) in t.rules.iter_mut().zip(rules) {
            rule.area = area;
        }
        for (chart, range) in self.charts.iter_mut().zip(charts) {
            chart.range = range;
        }
        for (t, span) in self.tables.iter_mut().zip(spans) {
            if let Some((pivot, span)) = t.pivot.as_mut().zip(span) {
                pivot.span = Some(span);
            }
        }
        self.shifts.push((self.tables[i].id, rows));
        Ok(())
    }

    /// The selection goes with its rows. Where they part, the active cell stays selected.
    fn select_rows(&mut self, i: usize, rows: &BTreeMap<u32, u32>) {
        if self.active.0 != i || self.whole_columns() {
            return;
        }
        let to = |row: u32| rows.get(&row).copied().unwrap_or(row);
        let r = self.range();
        let went: BTreeSet<_> = (r.min.row..=r.max.row).map(to).collect();
        let [first, last] = [went.first(), went.last()].map(|row| *row.unwrap());
        let at = &mut self.active.1;
        let down = self.far.is_none_or(|far| far.row >= at.row);
        self.far = self.far.filter(|_| last - first + 1 == r.rows());
        match &mut self.far {
            Some(far) if down => (at.row, far.row) = (first, last),
            Some(far) => (at.row, far.row) = (last, first),
            None => at.row = to(at.row),
        }
    }

    /// Tables with rows outside their groups that nobody has tried to move there yet.
    fn waiting(&self) -> Vec<usize> {
        let tables = self.tables.iter().enumerate();
        let waiting = tables.filter(|(_, t)| t.sections.waiting() && !t.locked);
        waiting.map(|(i, _)| i).collect()
    }

    /// Expands the groups around a row and says whether any were collapsed.
    pub(in crate::canvas) fn expand_to(&mut self, i: usize, row: u32) -> bool {
        let t = &mut self.tables[i];
        let path = t.group_of(row).map(|group| group.path.clone());
        let path = path.unwrap_or_default();
        let collapsed = &mut t.categories.collapsed;
        let before = collapsed.len();
        collapsed.retain(|other| !path.starts_with(other));
        collapsed.len() < before
    }

    /// Leaves rows where they are until something changes again.
    pub(in crate::canvas) fn leave_rows(&self) {
        for t in &self.tables {
            t.sections.tried.get_or_init(|| ());
        }
    }

    /// Where a cell is now that rows may have moved `since` then.
    pub(in crate::canvas) fn followed(&self, i: usize, at: Pos, since: usize) -> Pos {
        let id = self.tables[i].id;
        let shifts = self.shifts.iter().skip(since).filter(|(t, _)| *t == id);
        let row = shifts.fold(at.row, |row, (_, rows)| {
            rows.get(&row).copied().unwrap_or(row)
        });
        Pos::new(at.col, row)
    }
}

impl Canvas {
    /// Finishes an edit and says where a cell is then, since rows may have gone to their groups.
    pub(in crate::canvas) fn finish_and_follow(&mut self, i: usize, at: Pos, tx: &mut Tx) -> Pos {
        let since = self.project().shifts.len();
        self.finish(true, tx);
        self.project().followed(i, at, since)
    }

    /// Moves rows to their groups after a change, and says whether anything looks different for it.
    /// A person can go on with the selected one even if its new group is collapsed; what agents and
    /// scripts do leaves groups as they are.
    pub(in crate::canvas) fn regroup(&mut self, person: bool) -> bool {
        let mut moved = false;
        if self.rows_held.is_some() {
            return false;
        }
        for (n, p) in self.projects.iter_mut().enumerate() {
            let (waiting, since) = (p.waiting(), p.shifts.len());
            for &i in &waiting {
                let opens = p.active.0 == i && p.tables[i].sections.opens();
                if person && opens && p.expand_to(i, p.active.1.row) {
                    moved = true;
                    p.refresh_sections();
                }
                let (went, why) = p.regroup_changed(i);
                moved |= went;
                self.notice = why.or(self.notice);
            }
            if !waiting.is_empty() {
                // A random number could go on sending rows from one group to the next.
                p.leave_rows();
                let columns = p.whole_columns();
                p.select_visible(columns);
            }
            if let Some((project, table, at)) = &mut self.number_open
                && *project == p.id
                && let Some(i) = p.tables.iter().position(|t| t.id == *table)
            {
                *at = p.followed(i, *at, since);
            }
            if n == self.current {
                self.find.follow(|i, at| p.followed(i, at, since));
                if let Some(run) = &mut self.tab_run
                    && let Some(i) = p.tables.iter().position(|t| t.id == run.table)
                {
                    run.follow(|at| p.followed(i, at, since));
                }
            }
        }
        if moved {
            self.look_anew();
        }
        moved
    }

    /// Leaves all rows where they are for now. A script elsewhere fills in a row command by command,
    /// and has to find it at the same place each time.
    pub(in crate::canvas) fn hold_rows(&mut self, tx: &mut Tx) {
        let mut tables = self.projects.iter().flat_map(|p| &p.tables);
        if tables.any(Table::categorized) {
            self.rows_held = Some(tx.clock() + PAUSE);
        }
    }

    /// Lets these rows go to their groups as a step of its own, once their time has come or at once.
    pub(in crate::canvas) fn release_rows(&mut self, wait: bool, tx: &mut Tx) -> bool {
        let Some(until) = self.rows_held else {
            return false;
        };
        let clock = tx.clock();
        if wait && clock < until || self.is_typing() || !self.settled() {
            tx.wake_at(until.max(clock + 0.1));
            return false;
        }
        self.rows_held = None;
        let moved = self.regroup(false);
        if moved {
            self.history.name = Some("Group Rows".into());
            self.changed();
            self.record();
        }
        moved
    }

    /// Ends the step of an event, and shows where the selected row went.
    pub(in crate::canvas) fn record_in_view(&mut self) -> bool {
        self.projects.iter_mut().for_each(|p| p.shifts.clear());
        let changed = self.record();
        let p = self.project();
        let (i, at) = p.active;
        let shifts = p.shifts.iter().filter(|(id, _)| *id == p.tables[i].id);
        let went = shifts
            .flat_map(|(_, rows)| rows)
            .any(|(from, to)| from != to && *to == at.row);
        if went && p.cells_selected() && p.active_visible() {
            self.keep_in_view(i, at);
        }
        changed
    }
}
