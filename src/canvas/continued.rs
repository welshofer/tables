//! New rows go on like the ones beside them. They take over their look at once. The formulas that
//! those rows share come with the first thing someone enters, since a row that only had formulas
//! would add zeros to an average.

use super::{Project, Table, names};
use crate::engine::sheet::DEFAULT_COL_WIDTH;
use crate::engine::value::ErrorKind;
use crate::engine::{Cell, Pos, Style};
use std::ops::Range;
use std::sync::Arc;

/// Empty rows, one below the other, that something is about to be entered into.
pub(super) struct Fresh {
    rows: Range<u32>,
    /// Where each formula comes from, and what it is there.
    formulas: Vec<(Pos, Arc<str>)>,
}

impl Table {
    /// Neither a heading nor a footer.
    fn is_ordinary(&self, row: u32) -> bool {
        row < self.rows && !(row == 0 && self.sheet.header) && !self.is_footer(row)
    }

    pub(super) fn is_blank(&self, row: u32) -> bool {
        (0..self.cols).all(|col| self.sheet.input(Pos::new(col, row)).is_empty())
    }

    /// Up to two ordinary rows beside `count` others from `first` on, the nearest first: those
    /// above, and those below where there aren't enough.
    fn neighbors(&self, first: u32, count: u32, fits: impl Fn(u32) -> bool) -> Vec<u32> {
        let fits = |row: &u32| self.is_ordinary(*row) && fits(*row);
        let above = (0..first).rev().take_while(fits).take(2);
        let below = (first + count..self.rows).take_while(fits).take(2);
        above.chain(below).take(2).collect()
    }

    /// Gives new columns the shared look of their neighbors.
    pub(super) fn dress_columns(&mut self, first: u32, count: u32) {
        if count == 0 {
            return;
        }
        let beside = self.column_neighbors(first, count);
        if let Some(&nearest) = beside.first() {
            let width = self.sheet.width(nearest);
            if width != DEFAULT_COL_WIDTH && beside.iter().all(|&c| self.sheet.width(c) == width) {
                for col in first..first + count {
                    if !self.sheet.widths().contains_key(&col) {
                        self.sheet.set_width(col, width);
                    }
                }
            }
        }
        self.dress(first, count, true);
        for rule in &mut self.rules {
            let [left, right, _, _] = &mut rule.area;
            if left < right && *right + 1 == first {
                *right += count;
            }
            if left < right && *left == first + count && !(self.header_col && first == 0) {
                *left = first;
            }
        }
    }

    fn column_neighbors(&self, first: u32, count: u32) -> Vec<u32> {
        let ordinary = |c: &u32| !(self.header_col && *c == 0);
        let visible = || self.visible_cols().filter(ordinary);
        let left = visible().filter(|&c| c < first).rev().take(2);
        let right = visible().filter(|&c| c >= first + count).take(2);
        let mut all: Vec<_> = left.chain(right).collect();
        all.sort_by_key(|c| c.abs_diff(first).min(c.abs_diff(first + count - 1)));
        all.truncate(2);
        all
    }

    fn dress(&mut self, first: u32, count: u32, cols: bool) {
        let beside = if cols {
            self.column_neighbors(first, count)
        } else {
            self.neighbors(first, count, |_| true)
        };
        let Some(nearest) = beside.first() else {
            return;
        };
        for across in 0..if cols { self.rows } else { self.cols } {
            let pos = |along| {
                if cols {
                    Pos::new(along, across)
                } else {
                    Pos::new(across, along)
                }
            };
            let look = |at| Style {
                borders: Default::default(),
                ..self.sheet.style(self.holder(at))
            };
            let style = look(pos(*nearest));
            let same = |n: &u32| look(pos(*n)) == style;
            if style == Style::default() || !beside.iter().all(same) {
                continue;
            }
            for at in (first..first + count).map(pos) {
                if self.is_covered(at) {
                    continue;
                }
                if self.sheet.cell(at).is_none_or(|c| {
                    c.input.is_empty()
                        && c.note.is_none()
                        && Style {
                            borders: Default::default(),
                            ..c.style
                        } == Style::default()
                }) {
                    self.sheet.put(
                        at,
                        Cell {
                            style: Style {
                                borders: self.sheet.style(at).borders,
                                ..style
                            },
                            ..Cell::default()
                        },
                    );
                }
            }
        }
    }

    /// Gives those of these rows that are empty the look of the rows beside them, and says which
    /// formulas come with the first entry. Ask before anything is entered: rows that are filled
    /// together all go on like the ones that were there already.
    pub(super) fn before_entry(&mut self, rows: impl IntoIterator<Item = u32>) -> Vec<Fresh> {
        let rows = rows.into_iter();
        let mut fresh: Vec<Fresh> = vec![];
        for row in rows.filter(|row| self.is_ordinary(*row) && self.is_blank(*row)) {
            match fresh.last_mut().filter(|last| last.rows.end == row) {
                Some(last) => last.rows.end += 1,
                None => fresh.push(Fresh {
                    rows: row..row + 1,
                    formulas: vec![],
                }),
            }
        }
        for Fresh { rows, formulas } in &mut fresh {
            let count = rows.end - rows.start;
            self.dress(rows.start, count, false);
            let beside = self.neighbors(rows.start, count, |row| !self.is_blank(row));
            *formulas = self.shared(&beside);
        }
        fresh
    }

    /// The formulas that these rows have in common.
    pub(super) fn shared(&self, rows: &[u32]) -> Vec<(Pos, Arc<str>)> {
        let Some(&nearest) = rows.first() else {
            return vec![];
        };
        let formula = |col| {
            let at = Pos::new(col, nearest);
            let cell = self.sheet.cell(at).filter(|cell| cell.is_formula())?;
            if cell
                .input
                .strip_prefix('=')
                .is_some_and(|text| ErrorKind::ALL.iter().any(|kind| kind.text() == text))
            {
                return None;
            }
            let shared = match rows.get(1) {
                Some(&other) => {
                    let down = i64::from(other) - i64::from(nearest);
                    self.sheet.input(Pos::new(col, other)) == names::shifted(&cell.input, 0, down)
                }
                None => self.is_about_its_row(at, &cell.input),
            };
            shared.then(|| (at, cell.input.clone()))
        };
        (0..self.cols).filter_map(formula).collect()
    }

    /// A single row only says what others do if its formula reads that row, and no other one that
    /// would move along, not even in another table.
    fn is_about_its_row(&self, at: Pos, input: &str) -> bool {
        let mut own = false;
        for r in names::references(input) {
            let ends = [Some(r.reference.start), r.reference.end];
            let rows = ends.into_iter().flatten().filter_map(|end| end.row);
            let mut rows = rows.filter(|row| !row.abs).peekable();
            let here = r.name.is_none_or(|name| names::same(&name, &self.name));
            own |= here && rows.peek().is_some();
            if rows.any(|row| row.at != at.row) {
                return false;
            }
        }
        own
    }

    /// Fills in the formulas of rows that have something in them now. What was `written` stays,
    /// also where it is nothing. Returns the cells.
    pub(super) fn after_entry(
        &mut self,
        fresh: Vec<Fresh>,
        written: impl Fn(Pos) -> bool,
    ) -> Vec<Pos> {
        let mut filled = vec![];
        for Fresh { rows, formulas } in fresh {
            for row in rows {
                if formulas.is_empty() || self.is_blank(row) {
                    continue;
                }
                for (like, input) in &formulas {
                    let at = Pos::new(like.col, row);
                    let input = names::shifted(input, 0, i64::from(row) - i64::from(like.row));
                    let free = self.sheet.input(at).is_empty() && !self.is_covered(at);
                    let free = free && !written(at);
                    if free && !input.contains("#REF!") {
                        let mut cell = self.sheet.cell(at).cloned().unwrap_or_default();
                        cell.input = input.into();
                        self.sheet.put(at, cell);
                        filled.push(at);
                    }
                }
            }
        }
        filled
    }
}

impl Project {
    /// Lets `count` new rows from `first` on look like the ones beside them. Rules that color cells
    /// up to there take them in.
    pub(super) fn go_on(&mut self, i: usize, first: u32, count: u32) {
        let table = &mut self.tables[i];
        table.dress(first, count, false);
        for rule in &mut table.rules {
            let [_, _, top, bottom] = &mut rule.area;
            // A rule for a single row is about that row.
            if top < bottom && *bottom + 1 == first {
                *bottom += count;
            }
        }
    }
}
