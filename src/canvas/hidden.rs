//! Rows and columns that someone hid. They keep their addresses, and formulas go on reading them.
//! As with rows a filter leaves out, nothing done to a selection reaches what can't be seen.

use super::{Project, Table};
use crate::engine::{Pos, Rect};
use std::collections::BTreeSet;

impl Table {
    pub(super) fn col_visible(&self, col: u32) -> bool {
        col < self.cols && !self.hidden_cols.contains(&col)
    }

    pub(super) fn visible(&self, p: Pos) -> bool {
        self.col_visible(p.col) && self.row_visible(p.row)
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

    /// Whether someone hid a part of these cells.
    pub(super) fn hides(&self, r: Rect) -> bool {
        let any = |hidden: &BTreeSet<u32>, min, max| hidden.range(min..=max).next().is_some();
        any(&self.hidden_rows, r.min.row, r.max.row) || any(&self.hidden_cols, r.min.col, r.max.col)
    }

    /// The part of `to` around `from` that ends before anything hidden.
    pub(super) fn in_sight(&self, from: Rect, mut to: Rect) -> Rect {
        let (rows, cols) = (&self.hidden_rows, &self.hidden_cols);
        let after = |hidden: &BTreeSet<u32>, n: u32| hidden.range(n + 1..).next().copied();
        let before = |hidden: &BTreeSet<u32>, n: u32| hidden.range(..n).next_back().copied();
        to.max.row = after(rows, from.max.row).map_or(to.max.row, |n| to.max.row.min(n - 1));
        to.max.col = after(cols, from.max.col).map_or(to.max.col, |n| to.max.col.min(n - 1));
        to.min.row = before(rows, from.min.row).map_or(to.min.row, |n| to.min.row.max(n + 1));
        to.min.col = before(cols, from.min.col).map_or(to.min.col, |n| to.min.col.max(n + 1));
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
        let (t, r) = (&self.tables[self.active.0], self.structure_range());
        self.cells_selected()
            && match cols {
                true => t.visible_cols().any(|c| c < r.min.col || c > r.max.col),
                false => t.visible_rows().any(|n| n < r.min.row || n > r.max.row),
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
        let r = self.structure_range();
        let (i, mut at) = self.active;
        let t = &mut self.tables[i];
        if cols {
            t.hidden_cols.extend(r.min.col..=r.max.col);
            at.col = t.next_col(r.max.col, 1);
            if !t.col_visible(at.col) {
                at.col = t.next_col(r.min.col, -1);
            }
        } else {
            t.hidden_rows.extend(r.min.row..=r.max.row);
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
        let hidden = if cols {
            &mut t.hidden_cols
        } else {
            &mut t.hidden_rows
        };
        hidden.clear();
        self.recalculate();
    }
}
