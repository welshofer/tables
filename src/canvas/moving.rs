use super::{
    Canvas, Project, Table,
    commands::{Press, Target},
    layout::DRAG_THRESHOLD,
    merges, names, pivot,
};
use crate::engine::{
    Pos, Rect, Value,
    refs::{Corner, Reference},
};
use rune::{Drag, Phase, Tx};
use std::collections::BTreeMap;
const TWIN: &str =
    "Google Sheets has a pivot table there, which would lose its place. Move them there instead.";
const APART: &str = "Only rows or columns next to each other can be moved together.";

/// Whether two results are the same but for the trace that adding in another order leaves.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Num(a), Value::Num(b)) => (a - b).abs() <= (1e-12 * a.abs().max(b.abs())).max(1e-9),
        _ => a == b,
    }
}

fn span(r: Rect, cols: bool) -> (u32, u32) {
    match cols {
        true => (r.min.col, r.max.col),
        false => (r.min.row, r.max.row),
    }
}

fn body(t: &Table, cols: bool) -> (u32, u32) {
    match cols {
        true => (u32::from(t.header_col), t.cols),
        false => (u32::from(t.sheet.header), t.rows - u32::from(t.footer)),
    }
}

impl Table {
    pub(super) fn axis_at(&self, cols: bool, n: u32) -> (f32, f32) {
        match cols {
            true => (self.x(n), self.width(n)),
            false => (
                self.y(n.min(self.rows)) + n.saturating_sub(self.rows) as f32 * super::view::CELL_H,
                self.height(n),
            ),
        }
    }
}

/// Where rows or columns go.
#[derive(Clone, Copy)]
pub(super) struct Place {
    at: u32,
    /// The one they are dropped on. Rows join its group.
    beside: u32,
}

pub(super) struct Heading {
    pub(super) table: usize,
    pub(super) cols: bool,
    pub(super) heading: u32,
    pub(super) from: Rect,
    pub(super) moved: bool,
    origin: f32,
    pan: [f32; 2],
    by: [f32; 2],
}

impl Heading {
    pub(super) fn scrolled(&mut self, pan: [f32; 2], zoom: f32) {
        let by = [0, 1].map(|a| self.pan[a] - pan[a]);
        self.moved |= by[0].hypot(by[1]) * zoom > DRAG_THRESHOLD;
    }

    pub(super) fn keeps(&self, i: usize, cols: bool, n: u32) -> bool {
        (self.table, self.cols, self.heading) == (i, cols, n)
    }

    pub(super) fn position(&self, t: &Table, pan: [f32; 2]) -> Option<(Place, f32, [f32; 2])> {
        let (low, high) = body(t, self.cols);
        if low >= high {
            return None;
        }
        let axis = usize::from(!self.cols);
        let by = [0, 1].map(|a| self.by[a] + self.pan[a] - pan[a]);
        let point = self.origin + by[axis];
        let frozen = match self.cols {
            true => t.freeze_col && t.col_visible(0),
            false => t.freeze_row && t.row_visible(0),
        };
        let shift = t.pinned(pan)[axis];
        let n = if frozen && point < shift + t.axis_at(self.cols, 0).1 {
            0
        } else if self.cols {
            t.column_at(point)
        } else {
            t.row_at(point)
        };
        let (edge, size) = t.axis_at(self.cols, n);
        let edge = edge + if n == 0 { shift } else { 0.0 };
        let at = (n + u32::from(point >= edge + size / 2.0)).clamp(low, high);
        let beside = n.clamp(low, high - 1);
        // Below a row, not below the summary row of the next group.
        let line = match at > beside && !self.cols {
            true => t.bottom(at - 1),
            false => t.axis_at(self.cols, at).0,
        };
        let line = if frozen {
            if at == 0 {
                shift
            } else {
                line.max(shift + t.axis_at(self.cols, 0).1)
            }
        } else {
            line
        };
        Some((Place { at, beside }, line, by))
    }
}

/// A press on a selected heading that can’t be moved: why not, and whether that was said.
pub(super) struct Stuck {
    why: &'static str,
    said: bool,
}

/// Some rows or columns next to each other that go somewhere else.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Order {
    pub(super) cols: bool,
    /// The first and the last of them.
    pub(super) block: [u32; 2],
    /// Where the first of them is afterwards.
    pub(super) to: u32,
}

impl Order {
    /// The first and the last one that is somewhere else afterwards.
    pub(super) fn reach(&self) -> (u32, u32) {
        let [first, last] = self.block;
        (first.min(self.to), last.max(self.to + last - first))
    }

    /// Where a row or column is afterwards.
    pub(super) fn axis(&self, at: u32) -> u32 {
        let [first, last] = self.block;
        let count = last - first + 1;
        if (first..=last).contains(&at) {
            return self.to + at - first;
        }
        let at = at - if at > last { count } else { 0 };
        at + if at >= self.to { count } else { 0 }
    }

    /// The same move after `count` others came in at a place, and where those are afterwards.
    #[cfg(any(target_os = "macos", test))]
    pub(super) fn beside(&self, at: u32, count: u32) -> (Self, u32) {
        let ([first, last], to) = (self.block, self.to);
        let (block, to) = match (first + 1..=last).contains(&at) {
            // They are among the ones that move. Then those that they pass go the other way.
            true if to > first => ([last + 1, to + last - first], first),
            true => ([to, first - 1], to + last - first + 1),
            false => (self.block, to),
        };
        let follow = |n| n + if n >= at { count } else { 0 };
        // It stays next to the last one that it passes.
        let more = if to > block[0] {
            block[1] - block[0]
        } else {
            0
        };
        let order = Self {
            cols: self.cols,
            block: block.map(follow),
            to: follow(to + more) - more,
        };
        (order, order.axis(at))
    }

    fn bounds(&self, low: u32, high: u32) -> (u32, u32) {
        let [first, last] = self.block;
        let inside = |n| (first..=last).contains(&n);
        if inside(low) && inside(high) {
            return (self.axis(low), self.axis(high));
        }
        let a = self.axis(if inside(low) { last + 1 } else { low });
        let edge = first.saturating_sub(1);
        let b = self.axis(if inside(high) { edge } else { high });
        let (start, end) = (self.axis(first), self.axis(last));
        let touches = end.checked_add(1) == Some(a) || b.checked_add(1) == Some(start);
        if low <= last && high >= first && touches {
            (a.min(start), b.max(end))
        } else {
            (a, b)
        }
    }

    pub(super) fn cell(&self, at: Pos) -> Pos {
        match self.cols {
            true => Pos::new(self.axis(at.col), at.row),
            false => Pos::new(at.col, self.axis(at.row)),
        }
    }

    pub(super) fn rect(&self, mut r: Rect) -> Rect {
        let (low, high) = match self.cols {
            true => (&mut r.min.col, &mut r.max.col),
            false => (&mut r.min.row, &mut r.max.row),
        };
        (*low, *high) = self.bounds(*low, *high);
        r
    }

    /// Where cells go that are one and so stay side by side. None if they don't.
    pub(super) fn whole(&self, r: Rect) -> Option<Rect> {
        let (low, high) = span(r, self.cols);
        let places = || (low..=high).map(|n| self.axis(n));
        let (first, last) = (places().min()?, places().max()?);
        let at = |n, p: Pos| match self.cols {
            true => Pos::new(n, p.row),
            false => Pos::new(p.col, n),
        };
        (last - first == high - low).then(|| Rect::new(at(first, r.min), at(last, r.max)))
    }

    /// The cell of a merged one that becomes its first, and so has to have the content.
    pub(super) fn first(&self, r: Rect) -> Pos {
        let (low, high) = span(r, self.cols);
        let n = (low..=high).min_by_key(|n| self.axis(*n)).unwrap_or(low);
        match self.cols {
            true => Pos::new(n, r.min.row),
            false => Pos::new(r.min.col, n),
        }
    }

    pub(super) fn reference(&self, mut r: Reference) -> Reference {
        let end = r.end.unwrap_or(r.start);
        let axis = |c: Corner| if self.cols { c.col } else { c.row };
        let ends = axis(r.start).zip(axis(end));
        let backwards = ends.is_some_and(|(a, b)| a.at > b.at);
        let moved = self.rect(r.rect());
        let mut points = [moved.min, moved.max];
        if backwards {
            points.reverse();
        }
        for (c, at) in std::iter::once(&mut r.start).chain(&mut r.end).zip(points) {
            if let Some(a) = if self.cols { &mut c.col } else { &mut c.row } {
                a.at = if self.cols { at.col } else { at.row };
            }
        }
        r
    }
}

impl Project {
    pub(super) fn moving_range(&self, cols: bool) -> Result<Rect, &'static str> {
        let (mut r, t) = (self.structure_range(), &self.tables[self.active.0]);
        if t.locked {
            return Err(super::locks::LOCKED);
        }
        let whole = match cols {
            true => r.rows() == t.rows,
            false => r.min.col == t.first_col() && r.max.col + 1 == t.cols,
        };
        if !self.cells_selected() || !self.active_visible() || !whole {
            return Err("Select visible whole rows or columns by their headings first.");
        }
        if self.several() {
            return Err(APART);
        }
        if t.pivot.is_some() {
            return Err(pivot::FIXED);
        }
        if self.google_keeps(self.active.0, cols, span(r, cols).1) {
            return Err(TWIN);
        }
        if t.filter.is_some() {
            return Err("Clear the filter before moving rows or columns.");
        }
        let (low, high) = body(t, cols);
        let (first, last) = span(r, cols);
        if low >= high || first < low || last >= high {
            return Err("Header rows, header columns, and footer rows stay in place.");
        }
        if !cols && t.folds(r) {
            return Err("Expand the groups in the selection before moving its rows.");
        }
        r.min.col = if cols { r.min.col } else { 0 };
        Ok(r)
    }

    pub(super) fn move_destination(&self, id: &str) -> Result<(bool, Place), &'static str> {
        let cols = id.starts_with("move-cols-");
        let (r, t) = (self.moving_range(cols)?, &self.tables[self.active.0]);
        let forward = id.ends_with("right") || id.ends_with("down");
        let (first, last) = span(r, cols);
        let from = if forward { last } else { first };
        let way = if forward { 1 } else { -1 };
        let next = match cols {
            true => t.next_col(from, way),
            false => t.next_row(from, way),
        };
        let (low, high) = body(t, cols);
        if next < low || next >= high || next == from {
            return Err("The selection is already at the edge of the table’s body.");
        }
        // On its way into another group a row only passes the summary row.
        let enters = !cols && !t.same_group(from, next);
        let place = Place {
            at: next + u32::from(forward != enters),
            beside: next,
        };
        Ok((cols, place))
    }

    /// What the formulas show whose ranges have some of the cells that change places.
    fn at_stake(&self, source: usize, order: &Order) -> Vec<(usize, Pos, Value)> {
        let (first, last) = order.reach();
        let mut out = vec![];
        for (owner, t) in self.tables.iter().enumerate() {
            for (&at, cell) in t.sheet.cells().iter().filter(|(_, c)| c.is_formula()) {
                let touched = names::ranges(&cell.input).iter().any(|r| {
                    let (low, high) = span(r.reference.rect(), order.cols);
                    let own = r.source(&self.tables, owner) == Some(source);
                    own && low < high && low <= last && high >= first
                });
                if touched {
                    out.push((owner, at, self.results.value(owner, at)));
                }
            }
        }
        out
    }

    /// Moves the selected rows or columns, unless they are there already. Tells which formulas come
    /// out differently then.
    fn move_to(
        &mut self,
        cols: bool,
        to: Place,
    ) -> Result<Option<Vec<(usize, Pos)>>, &'static str> {
        let (i, r) = (self.active.0, self.moving_range(cols)?);
        let t = &self.tables[i];
        let (first, last) = span(r, cols);
        let (low, high) = body(t, cols);
        let at = to.at.clamp(low, high);
        let joins = match cols {
            true => vec![],
            false => t.joining(first..last + 1, to.beside)?,
        };
        if (first..=last + 1).contains(&at) {
            let joined = !joins.is_empty();
            if joined {
                self.tables[i].put_cells(joins);
                self.recalculate();
            }
            return Ok(joined.then(Vec::new));
        }
        let count = last - first + 1;
        let to = if at > last { at - count } else { at };
        let order = Order {
            cols,
            block: [first, last],
            to,
        };
        if self.google_keeps(i, cols, order.reach().1) {
            return Err(TWIN);
        }
        let total = t.total_row(&self.results, i);
        if !cols && total.is_some_and(|row| order.axis(row) != row) {
            return Err("Footer totals stay in place.");
        }
        if t.merges.iter().any(|area| order.whole(area).is_none()) {
            return Err(merges::TORN);
        }
        let firsts = t.merges.iter().map(|area| (area.min, order.first(area)));
        let firsts: BTreeMap<_, _> = firsts.filter(|(from, to)| from != to).collect();
        let at_stake = self.at_stake(i, &order);
        self.carry(i, &firsts);
        let headed = self.by_heading();
        self.tables[i].put_cells(joins);
        self.turn(i, &order);
        let (r, t) = (order.rect(r), &self.tables[i]);
        let anchor = Pos::new(
            (r.min.col..=r.max.col).find(|&c| t.col_visible(c)).unwrap(),
            (r.min.row..=r.max.row).find(|&r| t.row_shown(r)).unwrap(),
        );
        (self.active, self.far) = ((i, anchor), Some(r.max));
        self.keep_heading(headed);
        self.recalculate();
        self.reshaped += u64::from(cols);
        let changed = at_stake.into_iter().filter_map(|(owner, at, before)| {
            let at = match owner == i {
                true => order.cell(*firsts.get(&at).unwrap_or(&at)),
                false => at,
            };
            (!same(&before, &self.results.value(owner, at))).then_some((owner, at))
        });
        let mut changed: Vec<_> = changed.collect();
        changed.sort_unstable_by_key(|(owner, at)| (*owner != i, *owner, at.row, at.col));
        Ok(Some(changed))
    }

    /// Takes rows or columns of a table to another place, with all that is about them. What
    /// merged cells have must be in their new first cell already.
    pub(super) fn turn(&mut self, i: usize, order: &Order) {
        let (cols, name) = (order.cols, self.tables[i].name.clone());
        self.tables[i].sheet.reorder(cols, |n| order.axis(n));
        for (owner, t) in self.tables.iter_mut().enumerate() {
            let local = owner == i;
            let change = |r: &names::ReferenceSpan| {
                let own = r.name.as_deref().map_or(local, |n| names::same(n, &name));
                match own {
                    true => order.reference(r.reference),
                    false => r.reference,
                }
            };
            names::rewrite_in(&mut t.sheet, |input| names::followed(input, change));
        }
        self.reorder_pivots(i, cols, |n| order.axis(n), |rows| order.rect(rows));
        let t = &mut self.tables[i];
        if self.google.is_some() {
            t.places.turn(order);
        }
        let hidden = match cols {
            true => &mut t.hidden_cols,
            false => &mut t.hidden_rows,
        };
        *hidden = hidden.iter().map(|&n| order.axis(n)).collect();
        t.merges = t.merges.map(|area| order.whole(area));
        if cols {
            for (col, _) in &mut t.sort {
                *col = order.axis(*col);
            }
            t.categories.moved(|col| Some(order.axis(col)));
            t.filter = (t.filter.take()).and_then(|f| f.moved(|col| Some(order.axis(col))));
        } else {
            let heights = t.heights.iter().map(|(&n, &h)| (order.axis(n), h));
            t.heights = heights.collect();
            t.carry_groups(|n| Some(order.axis(n)));
        }
        for rule in &mut t.rules {
            let [a, b, c, d] = rule.area;
            let Rect { min, max } = order.rect(Rect::new(Pos::new(a, c), Pos::new(b, d)));
            rule.area = [min.col, max.col, min.row, max.row];
        }
        let plots = &mut self.charts;
        let charts = plots.iter_mut().filter(|c| c.table == i && !c.unlinked);
        for chart in charts {
            chart.range = order.rect(chart.range);
            if cols {
                let series = chart.series.map(|n| order.axis(n));
                chart.series =
                    series.filter(|n| (chart.range.min.col..=chart.range.max.col).contains(n));
                if let Some(labels) = &mut chart.pivot_labels {
                    labels.iter_mut().for_each(|n| *n = order.axis(*n));
                }
                chart.colors = std::mem::take(&mut chart.colors)
                    .into_iter()
                    .map(|(col, tint)| (order.axis(col), tint))
                    .filter(|(col, _)| (chart.range.min.col..=chart.range.max.col).contains(col))
                    .collect();
                let inside = chart.range.min.col..=chart.range.max.col;
                for cols in [&mut chart.line_series, &mut chart.left_out] {
                    let moved = std::mem::take(cols).into_iter();
                    let moved = moved.map(|col| order.axis(col));
                    *cols = moved.filter(|col| inside.contains(col)).collect();
                }
            }
        }
    }
}

impl Canvas {
    pub(super) fn heading_selected(&self, i: usize, target: Target) -> bool {
        let p = self.project();
        let (first, last) = target.endpoints(&p.tables[i], p.pan.get(), None);
        let has = |r: &Rect| r.contains(first) && r.contains(last);
        target.heading().is_some()
            && p.active.0 == i
            && p.cells_selected()
            && p.ranges().iter().any(has)
    }

    pub(super) fn heading_drag(&mut self, i: usize, target: Target, d: &mut Drag, tx: &mut Tx) {
        if d.phase == Phase::Down
            && !(d.press_mods.shift || d.press_mods.cmd)
            && !self.is_typing()
            && self.chart_data.is_none()
            && self.heading_selected(i, target)
        {
            let cols = matches!(target, Target::Column(_));
            let from = self.project().moving_range(cols);
            if let Ok(from) = from {
                self.end_rename(true);
                self.record();
                let p = self.project();
                let t = &p.tables[i];
                let heading = match target {
                    Target::Column(n) | Target::Row(n) => n,
                    _ => unreachable!(),
                };
                let axis = usize::from(!cols);
                let origin = if heading == 0 {
                    t.pinned(p.pan.get())[axis]
                } else {
                    t.axis_at(cols, heading).0
                };
                self.moving = Some(Heading {
                    table: i,
                    cols,
                    heading,
                    from,
                    moved: false,
                    origin: origin + [d.start_x, d.start_y][axis],
                    pan: p.pan.get(),
                    by: [0.0; 2],
                });
                self.pressing = true;
                self.notice = None;
            } else if self.project().tables[i].locked {
                self.pointer(i, target, d.into(), tx);
                self.refuse_locked(true, tx);
                return;
            } else if let Err(why) = from
                && self.project().whole() != [true; 2]
            {
                self.end_rename(true);
                self.stuck = Some(Stuck { why, said: false });
                self.pressing = true;
                self.notice = None;
            }
        }
        if let Some(stuck) = &mut self.stuck {
            if !stuck.said && d.dx.hypot(d.dy) > DRAG_THRESHOLD {
                stuck.said = true;
                let why = stuck.why;
                self.refuse(why, tx);
            }
            if d.phase == Phase::Up {
                self.pressing = false;
                let stuck = self.stuck.take();
                if !d.cancelled() && stuck.is_some_and(|stuck| !stuck.said) {
                    self.click_heading(i, target, d, tx);
                }
            }
            return tx.instant();
        }
        let Some(m) = &mut self.moving else {
            return self.pointer(i, target, d.into(), tx);
        };
        let p = &self.projects[self.current];
        m.by = p.logical([d.dx, d.dy]);
        m.scrolled(p.pan.get(), p.zoom);
        m.moved |= d.dx.hypot(d.dy) > DRAG_THRESHOLD;
        if d.phase == Phase::Up {
            let m = self.moving.take().unwrap();
            self.pressing = false;
            if !d.cancelled() {
                if m.moved {
                    let p = self.project();
                    if p.active.0 != m.table || p.moving_range(m.cols) != Ok(m.from) {
                        self.refuse(
                            "The selection changed. Select the rows or columns again.",
                            tx,
                        );
                    } else if let Some((at, _, _)) = m.position(&p.tables[i], p.pan.get()) {
                        self.move_heading(m.cols, at, tx);
                    }
                } else {
                    self.click_heading(i, target, d, tx);
                }
            }
        }
        tx.instant();
    }

    /// Does what a click on a heading does, once it is known to be one.
    fn click_heading(&mut self, i: usize, target: Target, d: &mut Drag, tx: &mut Tx) {
        let mut click = Press::from(d);
        click.at = None;
        for phase in [Phase::Down, Phase::Up] {
            click.phase = phase;
            self.pointer(i, target, click, tx);
        }
    }

    pub(super) fn move_command(&mut self, id: &str, tx: &mut Tx) {
        match self.project().move_destination(id) {
            Ok((cols, at)) => self.move_heading(cols, at, tx),
            Err(message) => self.refuse(message, tx),
        }
    }

    fn move_heading(&mut self, cols: bool, to: Place, tx: &mut Tx) {
        self.record();
        let (first, last) = span(self.project().structure_range(), cols);
        let at = to.at;
        let before = self.project().selected_group();
        match self.project_mut().move_to(cols, to) {
            Ok(Some(changed)) => {
                self.invalidate_move(cols, [first.min(at), last.max(at.saturating_sub(1))]);
                self.history.reorder = true;
                self.record();
                let p = self.project();
                let group = p.selected_group().filter(|_| !cols);
                let joined = group.filter(|group| before.as_ref() != Some(group));
                let mut said = joined.map(|(_, name)| format!("Moved to “{name}”."));
                if let Some((owner, at)) = changed.first() {
                    let at = match *owner == p.active.0 {
                        true => at.to_string(),
                        false => format!("{}{at}", names::qualifier(&p.tables[*owner].name)),
                    };
                    let told = match changed.len() {
                        1 => format!("This move changed the result in {at}. Undo takes it back."),
                        n => format!(
                            "This move changed {n} results, the first one in {at}. Undo takes it back."
                        ),
                    };
                    said = Some(said.map_or(told.clone(), |said| format!("{said} {told}")));
                }
                if let Some(said) = said {
                    self.say(said, tx);
                }
                let p = self.project();
                let ((i, at), r) = (p.active, p.range());
                let t = &p.tables[i];
                let size = match cols {
                    true => [t.x(r.max.col + 1) - t.x(at.col), t.height(at.row)],
                    false => [t.width(at.col), t.bottom(r.max.row) - t.y(at.row)],
                };
                self.keep_box(i, at, size);
            }
            Err(message) => self.refuse(message, tx),
            _ => (),
        }
        tx.instant();
    }
}

#[cfg(test)]
impl Canvas {
    /// Moves whole rows or columns of a table so that the first of them comes to a place.
    pub(super) fn moves(&mut self, i: usize, cols: bool, block: [u32; 2], to: u32) {
        let p = self.project_mut();
        let t = &p.tables[i];
        let [first, last] = block;
        let at = |n, end| match (cols, end) {
            (true, false) => Pos::new(n, 0),
            (true, true) => Pos::new(n, t.rows - 1),
            (false, false) => Pos::new(t.first_col(), n),
            (false, true) => Pos::new(t.cols - 1, n),
        };
        (p.active, p.far) = ((i, at(first, false)), Some(at(last, true)));
        p.keep_heading(true);
        let (at, beside) = match to > first {
            true => (to + last - first + 1, to + last - first),
            false => (to, to),
        };
        self.move_heading(cols, Place { at, beside }, &mut Tx::default());
    }
}
