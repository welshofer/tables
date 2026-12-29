//! Rows and columns that someone hid. They keep their addresses, and formulas go on reading them.
//! As with rows a filter leaves out, nothing done to a selection reaches what can't be seen.

use super::view::{GUTTER, HEAD};
use super::{Canvas, Project, Table};
use crate::engine::{Pos, Rect, Tint, col_name};
use crate::theme::{Theme, font};
use rune::{Cursor, El, Tx, el, text};
use std::collections::BTreeSet;
use std::ops::Range;

impl Table {
    pub(super) fn can_hide_range(&self, cols: bool, r: Rect) -> bool {
        if cols {
            self.visible_cols().any(|c| c < r.min.col || c > r.max.col)
        } else {
            self.shown_rows()
                .any(|row| row < r.min.row || row > r.max.row)
        }
    }

    pub(super) fn show_range(&mut self, cols: bool, which: Range<u32>) {
        let hidden = if cols {
            &mut self.hidden_cols
        } else {
            &mut self.hidden_rows
        };
        hidden.retain(|n| !which.contains(n));
    }

    pub(super) fn col_visible(&self, col: u32) -> bool {
        col < self.cols && !self.hidden_cols.contains(&col)
    }

    /// Whether the grid has a place for this cell, whatever is there.
    pub(super) fn in_grid(&self, p: Pos) -> bool {
        self.col_visible(p.col) && self.row_visible(p.row)
    }

    /// Whether what a cell has can be seen. That of a merged one shows as long as a part of it does.
    pub(super) fn visible(&self, p: Pos) -> bool {
        let area = self.area(p);
        if area.is_single() {
            return self.in_grid(p);
        }
        p == area.min
            && (area.min.col..=area.max.col).any(|col| self.col_visible(col))
            && (area.min.row..=area.max.row).any(|row| self.row_visible(row))
    }

    pub(super) fn visible_cols(&self) -> impl DoubleEndedIterator<Item = u32> {
        (0..self.cols).filter(|&c| self.col_visible(c))
    }

    pub(super) fn first_col(&self) -> u32 {
        self.visible_cols().next().unwrap_or(0)
    }

    pub(super) fn last_col(&self) -> u32 {
        self.visible_cols().next_back().unwrap_or(self.cols - 1)
    }

    /// Where the selection goes in a table that is opened.
    pub(super) fn first_cell(&self) -> Pos {
        Pos::new(self.first_col(), self.first_row())
    }

    /// How wide a column is on the canvas.
    pub(super) fn width(&self, col: u32) -> f32 {
        match self.hidden_cols.contains(&col) {
            true => 0.0,
            false => self.sheet.width(col),
        }
    }

    pub(super) fn next_col(&self, col: u32, dx: i32) -> u32 {
        let mut next = col;
        for _ in 0..dx.unsigned_abs() {
            let candidate = match dx < 0 {
                true => (0..next).rev().find(|&c| self.col_visible(c)),
                false => (next + 1..self.cols).find(|&c| self.col_visible(c)),
            };
            let Some(c) = candidate else { break };
            next = c;
        }
        next
    }

    /// The next rows or columns from this one on that can be seen, or that aren't there yet.
    pub(super) fn landing(&self, from: u32, end: u32, n: usize, cols: bool) -> Vec<u32> {
        let free = |i: &u32| match cols {
            true => *i >= self.cols || self.col_visible(*i),
            false => *i >= self.rows || self.row_visible(*i),
        };
        (from..end).filter(free).take(n).collect()
    }

    pub(super) fn axes(&self, r: Rect) -> [Vec<u32>; 2] {
        [
            self.landing(r.min.col, r.max.col + 1, r.cols() as usize, true),
            self.landing(r.min.row, r.max.row + 1, r.rows() as usize, false),
        ]
    }

    /// Whether someone hid a part of these cells, or collapsed a group with some of them.
    pub(super) fn hides(&self, r: Rect) -> bool {
        let any = |hidden: &BTreeSet<u32>, min, max| hidden.range(min..=max).next().is_some();
        any(&self.hidden_rows, r.min.row, r.max.row)
            || any(&self.hidden_cols, r.min.col, r.max.col)
            || self.folds(r)
    }

    /// Whether some of these rows are in collapsed groups.
    pub(super) fn folds(&self, r: Rect) -> bool {
        self.has_folded() && (r.min.row..=r.max.row).any(|row| self.folded(row))
    }

    /// The part of `to` around `from` that ends before anything hidden.
    pub(super) fn in_sight(&self, from: Rect, mut to: Rect) -> Rect {
        let row = |row: &u32| self.hidden_rows.contains(row) || self.folded(*row);
        let col = |col: &u32| self.hidden_cols.contains(col);
        let after = |mut rest: Range<u32>, gone: &dyn Fn(&u32) -> bool| rest.find(gone);
        let before = |rest: Range<u32>, gone: &dyn Fn(&u32) -> bool| rest.rev().find(gone);
        let [below, above] = [from.max.row + 1..to.max.row + 1, to.min.row..from.min.row];
        let [right, left] = [from.max.col + 1..to.max.col + 1, to.min.col..from.min.col];
        to.max.row = after(below, &row).map_or(to.max.row, |n| n - 1);
        to.max.col = after(right, &col).map_or(to.max.col, |n| n - 1);
        to.min.row = before(above, &row).map_or(to.min.row, |n| n + 1);
        to.min.col = before(left, &col).map_or(to.min.col, |n| n + 1);
        to
    }

    /// Something can always be seen, and nothing is hidden past the last row and column.
    pub(super) fn keep_some(&mut self) {
        let (cols, rows) = (self.cols, self.rows);
        self.hidden_cols.retain(|c| *c < cols);
        self.hidden_rows.retain(|r| *r < rows);
        if self.hidden_cols.len() as u32 == cols {
            self.hidden_cols.clear();
        }
        if self.hidden_rows.len() as u32 == rows {
            self.hidden_rows.clear();
        }
    }
}

impl Project {
    /// Whether something else can still be seen without the selected rows or columns.
    pub(super) fn can_hide(&self, cols: bool) -> bool {
        let (t, parts) = (&self.tables[self.active.0], self.structure_ranges());
        let stays = |n: u32| {
            !parts.iter().any(|r| match cols {
                true => (r.min.col..=r.max.col).contains(&n),
                false => (r.min.row..=r.max.row).contains(&n),
            })
        };
        self.cells_selected()
            && match cols {
                true => t.visible_cols().any(stays),
                false => t.shown_rows().any(stays),
            }
    }

    pub(super) fn has_hidden(&self, cols: bool) -> bool {
        let t = &self.tables[self.active.0];
        self.cells_selected()
            && match cols {
                true => !t.hidden_cols.is_empty(),
                false => !t.hidden_rows.is_empty(),
            }
    }

    /// Hides the selected rows or columns and selects what comes next.
    pub(super) fn hide(&mut self, cols: bool) {
        self.hide_parts(cols, &self.structure_ranges());
    }

    pub(super) fn hide_range(&mut self, cols: bool, r: Rect) {
        self.hide_parts(cols, &[r]);
    }

    fn hide_parts(&mut self, cols: bool, parts: &[Rect]) {
        let (i, mut at) = self.active;
        let t = &mut self.tables[i];
        for r in parts {
            match cols {
                true => t.hidden_cols.extend(r.min.col..=r.max.col),
                false => t.hidden_rows.extend(r.min.row..=r.max.row),
            }
        }
        let Some(&r) = parts.first() else { return };
        if cols {
            at.col = t.next_col(r.max.col, 1);
            if !t.col_visible(at.col) {
                at.col = t.next_col(r.min.col, -1);
            }
        } else {
            at.row = t.next_row(r.max.row, 1);
            if !t.row_visible(at.row) {
                at.row = t.next_row(r.min.row, -1);
            }
        }
        (self.active.1, self.far) = (at, None);
        self.recalculate();
    }

    /// Shows all rows or columns of the table again.
    pub(super) fn unhide(&mut self, cols: bool) {
        let t = &mut self.tables[self.active.0];
        if let Some(p) = &mut t.pivot {
            p.layout.grand_totals[usize::from(!cols)] = true;
        }
        let end = if cols { t.cols } else { t.rows };
        t.show_range(cols, 0..end);
        self.recalculate();
    }
}

impl Table {
    /// What someone hid between `n` and the row or column before it that can be seen.
    fn hidden_before(&self, cols: bool, n: u32) -> Option<Range<u32>> {
        let (hidden, seen): (_, &dyn Fn(u32) -> bool) = match cols {
            true => (&self.hidden_cols, &|n| self.col_visible(n)),
            false => (&self.hidden_rows, &|n| self.row_visible(n)),
        };
        let from = (0..n).rev().find(|&n| seen(n)).map_or(0, |n| n + 1);
        // Showing rows inside a collapsed group would change nothing to see.
        let folded = |n: &&u32| !cols && self.folded(**n);
        let mut between = hidden.range(from..n).filter(|n| !folded(n));
        let first = *between.next()?;
        Some(first..between.next_back().unwrap_or(&first) + 1)
    }
}

/// Marks in the heading of `n`, which goes from `start` to `end`: where something is hidden before
/// it, and after it if it is the last. A click shows that again.
pub(super) fn marks(
    t: &Theme,
    i: usize,
    table: &Table,
    cols: bool,
    n: u32,
    [start, end]: [f32; 2],
    last: bool,
) -> Vec<El> {
    // They stay in the corner of a heading, clear of its middle, where a click selects, and of the
    // grips that resize columns. Two of them share the room there is.
    let (from, to, long, all) = match cols {
        true => (start + 4.0, end - 9.0, 24.0, table.cols),
        false => (start, end, 11.0, table.rows),
    };
    let first = table.hidden_before(cols, n);
    let more = last.then(|| table.hidden_before(cols, all)).flatten();
    let count = first.iter().chain(&more).count().max(1);
    let long = ((to - from) / count as f32).clamp(1.0, long);
    let title = table.title_height();
    let first = first.map(|which| mark(t, i, cols, which, from, long, title));
    let more = more.map(|which| mark(t, i, cols, which, to - long, long, title));
    first.into_iter().chain(more).collect()
}

fn mark(
    t: &Theme,
    i: usize,
    cols: bool,
    which: Range<u32>,
    from: f32,
    long: f32,
    title: f32,
) -> El {
    let (kind, [x, y, w, h]) = match cols {
        true => ("column", [from, title + HEAD - 12.0, long, 11.0]),
        false => ("row", [0.0, from, GUTTER / 2.0 - 1.0, long]),
    };
    let [first, last] = [which.start, which.end - 1].map(|n| match cols {
        true => col_name(n),
        false => (n + 1).to_string(),
    });
    let what = match first == last {
        true => format!("Show {kind} {first}"),
        false => format!("Show {kind}s {first} to {last}"),
    };
    let wide = w.min(15.0);
    let dots = text("⋯").font(font(wide * 0.73, 700.0)).color(t.accent);
    let dots = el().size(wide, 9.0).center().radius(4.5).child(dots);
    el().key(format!("table-{i}-hidden-{kind}-{}", which.start))
        .role("button")
        .label(what.clone())
        .help(what)
        .absolute(x, y)
        .size(w, h)
        .center()
        .cursor(Cursor::Pointer)
        .child(dots.fill(t.fill(Tint::Green)).inert())
        .on_press(move |s: &mut Canvas, tx: &mut Tx| {
            if s.refuse_locked(s.project().tables[i].locked, tx) {
                return;
            }
            if s.busy() || s.pressing {
                return;
            }
            let since = s.project().shifts.len();
            s.finish(true, tx);
            let p = s.project_mut();
            let which = which.clone().map(|n| match cols {
                true => n,
                false => p.followed(i, Pos::new(0, n), since).row,
            });
            let which: BTreeSet<_> = which.collect();
            let t = &mut p.tables[i];
            if let Some(p) = &mut t.pivot {
                p.layout.grand_totals[usize::from(!cols)] = true;
            }
            let hidden = match cols {
                true => &mut t.hidden_cols,
                false => &mut t.hidden_rows,
            };
            hidden.retain(|n| !which.contains(n));
            p.recalculate();
            s.changed();
            tx.instant();
        })
}
