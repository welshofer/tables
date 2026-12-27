use super::{Canvas, Project, Table, names, pivot};
use crate::engine::{
    Pos, Rect,
    refs::{Corner, Reference},
};
use rune::Tx;
pub(super) const LINKED: &str = "Canvases linked to Google Sheets can’t be reordered safely here.";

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

struct Order {
    cols: bool,
    block: [u32; 2],
    to: u32,
}

impl Order {
    fn axis(&self, at: u32) -> u32 {
        let [first, last] = self.block;
        let count = last - first + 1;
        if (first..=last).contains(&at) {
            return self.to + at - first;
        }
        let at = at - if at > last { count } else { 0 };
        at + if at >= self.to { count } else { 0 }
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

    fn rect(&self, mut r: Rect) -> Rect {
        let (low, high) = match self.cols {
            true => (&mut r.min.col, &mut r.max.col),
            false => (&mut r.min.row, &mut r.max.row),
        };
        (*low, *high) = self.bounds(*low, *high);
        r
    }

    fn reference(&self, mut r: Reference) -> Reference {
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
        let whole = match cols {
            true => r.rows() == t.rows,
            false => r.min.col == t.first_col() && r.max.col + 1 == t.cols,
        };
        if !self.cells_selected() || !self.active_visible() || !whole {
            return Err("Select visible whole rows or columns by their headings first.");
        }
        if t.pivot.is_some() {
            return Err(pivot::FIXED);
        }
        if self.google.is_some() {
            return Err(LINKED);
        }
        if t.filter.is_some() {
            return Err("Clear the filter before moving rows or columns.");
        }
        let (low, high) = body(t, cols);
        let (first, last) = span(r, cols);
        if low >= high || first < low || last >= high {
            return Err("Header rows, header columns, and footer rows stay in place.");
        }
        r.min.col = if cols { r.min.col } else { 0 };
        Ok(r)
    }

    pub(super) fn move_destination(&self, id: &str) -> Result<(bool, u32), &'static str> {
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
        Ok((cols, next + u32::from(forward)))
    }

    fn move_to(&mut self, cols: bool, at: u32) -> Result<bool, &'static str> {
        let (i, r) = (self.active.0, self.moving_range(cols)?);
        let t = &self.tables[i];
        let (first, last) = span(r, cols);
        let (low, high) = body(t, cols);
        let at = at.clamp(low, high);
        if (first..=last + 1).contains(&at) {
            return Ok(false);
        }
        let count = last - first + 1;
        let to = if at > last { at - count } else { at };
        let order = Order {
            cols,
            block: [first, last],
            to,
        };
        let total = t.total_row(&self.results, i);
        if !cols && total.is_some_and(|row| order.axis(row) != row) {
            return Err("Footer totals stay in place.");
        }
        // Under this range policy, changed membership changes the range’s length.
        let reads_changed = self.tables.iter().enumerate().any(|(owner, t)| {
            t.sheet
                .cells()
                .values()
                .filter(|c| c.is_formula())
                .any(|c| {
                    let input = c.input.to_ascii_uppercase();
                    let conditional = ["SUMIF", "AVERAGEIF", "MINIFS", "MAXIFS"]
                        .iter()
                        .any(|name| input.contains(name));
                    names::references(&c.input).iter().any(|r| {
                        let rect = r.reference.rect();
                        let (a, b) = span(rect, cols);
                        let (c, d) = span(order.rect(rect), cols);
                        r.source(&self.tables, owner) == Some(i) && (b - a != d - c || conditional)
                    })
                })
        });
        if reads_changed {
            return Err("Adjust the formula ranges before moving these cells.");
        }
        let (name, id) = (t.name.clone(), t.id);
        self.tables[i].sheet.reorder(cols, |n| order.axis(n));
        for (owner, t) in self.tables.iter_mut().enumerate() {
            let local = owner == i;
            let change = |r: &names::ReferenceSpan| {
                let own = r.name.as_deref().map_or(local, |n| names::same(n, &name));
                Some(if own {
                    order.reference(r.reference)
                } else {
                    r.reference
                })
            };
            names::rewrite_in(&mut t.sheet, |input| names::rewrite(input, change));
            if cols && let Some(p) = t.pivot.as_mut().filter(|p| p.source == id) {
                p.follow(|n| Some(order.axis(n)));
            }
        }
        let t = &mut self.tables[i];
        let hidden = match cols {
            true => &mut t.hidden_cols,
            false => &mut t.hidden_rows,
        };
        *hidden = hidden.iter().map(|&n| order.axis(n)).collect();
        if cols {
            for (col, _) in &mut t.sort {
                *col = order.axis(*col);
            }
        } else {
            let heights = t.heights.iter().map(|(&n, &h)| (order.axis(n), h));
            t.heights = heights.collect();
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
            }
        }
        let r = order.rect(r);
        let anchor = Pos::new(
            (r.min.col..=r.max.col).find(|&c| t.col_visible(c)).unwrap(),
            (r.min.row..=r.max.row).find(|&r| t.row_visible(r)).unwrap(),
        );
        (self.active, self.far) = ((i, anchor), Some(r.max));
        self.recalculate();
        self.reshaped += u64::from(cols);
        Ok(true)
    }
}

impl Canvas {
    pub(super) fn move_command(&mut self, id: &str, tx: &mut Tx) {
        match self.project().move_destination(id) {
            Ok((cols, at)) => self.move_heading(cols, at, tx),
            Err(message) => self.refuse(message, tx),
        }
    }

    fn move_heading(&mut self, cols: bool, at: u32, tx: &mut Tx) {
        self.record();
        let (first, last) = span(self.project().structure_range(), cols);
        match self.project_mut().move_to(cols, at) {
            Ok(true) => {
                self.invalidate_move(cols, [first.min(at), last.max(at.saturating_sub(1))]);
                self.history.reorder = true;
                self.record();
                let p = self.project();
                let ((i, at), r) = (p.active, p.range());
                let t = &p.tables[i];
                let size = match cols {
                    true => [t.x(r.max.col + 1) - t.x(at.col), t.height(at.row)],
                    false => [t.width(at.col), t.y(r.max.row + 1) - t.y(at.row)],
                };
                self.keep_box(i, at, size);
            }
            Err(message) => self.refuse(message, tx),
            _ => (),
        }
        tx.instant();
    }
}
