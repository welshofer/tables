//! What copied formulas read in their new place, when what was copied has gaps or gets a table of
//! its own.

use super::{Clipboard, names, positions};
use crate::actions;
use crate::canvas::{Project, Table};
use crate::engine::refs::{Corner, Reference};
use crate::engine::{Cell, Format, Pos, Rect, Value};

/// The same kind of reference, to other cells.
fn led(mut r: Reference, to: Rect) -> Reference {
    let put = |corner: &mut Corner, at: Pos| {
        if let Some(col) = &mut corner.col {
            col.at = at.col;
        }
        if let Some(row) = &mut corner.row {
            row.at = at.row;
        }
    };
    put(&mut r.start, to.min);
    if let Some(end) = &mut r.end {
        put(end, to.max);
    }
    r
}

fn is_fixed(r: &Reference) -> bool {
    let corners = [Some(r.start), r.end].into_iter().flatten();
    let mut axes = corners
        .flat_map(|corner| [corner.col, corner.row])
        .flatten();
    axes.any(|axis| axis.abs)
}

/// What a cell shows, without the formula behind it.
fn shown(p: &Project, i: usize, at: Pos, value: &Value) -> Cell {
    let value = match value {
        // A small chart is nothing without its cells.
        Value::Spark(_) => Value::Empty,
        value => value.clone(),
    };
    let mut cell = actions::constant(value, &p.tables[i].sheet, at);
    if cell.style.format == Format::Auto {
        cell.style.format = p.results.format(i, at);
    }
    cell
}

impl Clipboard {
    /// Where cells are among the copied ones, if all of them are and nothing is between them.
    fn among(&self, r: Rect) -> Option<Rect> {
        let axis = |list: &[u32], first: u32, last: u32| {
            let place = |n| Some(list.binary_search(&n).ok()? as u32);
            let (a, b) = (place(first)?, place(last)?);
            (b - a == last - first).then_some((a, b))
        };
        let (left, right) = axis(&self.cols, r.min.col, r.max.col)?;
        let (top, bottom) = axis(&self.rows, r.min.row, r.max.row)?;
        Some(Rect::new(Pos::new(left, top), Pos::new(right, bottom)))
    }

    /// A formula that reads what `to` makes of each reference, given where that is among the
    /// copied cells. None if it can't read one of them.
    fn reading(
        &self,
        p: &Project,
        input: &str,
        to: impl Fn(&names::ReferenceSpan, Option<Rect>) -> Option<String>,
    ) -> Option<String> {
        let mut out = input.to_owned();
        for r in names::references(input).into_iter().rev() {
            let target = r.target(&p.tables, self.table);
            let own = target.filter(|(table, _)| *table == self.table);
            let text = to(&r, own.and_then(|(_, rect)| self.among(rect)))?;
            out.replace_range(r.span, &text);
        }
        Some(out)
    }

    /// Lets formulas read the same cells once these are side by side. What reads anything else
    /// has its value from now on, as those cells are at another distance there.
    pub(super) fn close_gaps(&mut self, p: &Project) {
        let width = self.cols.len();
        for n in 0..self.cells.len() {
            let (cell, value) = &self.cells[n];
            if !cell.is_formula() {
                continue;
            }
            let from = self.from[n];
            // Wherever it goes, the formula moves by the way from here to there.
            let gap = [from.col - (n % width) as u32, from.row - (n / width) as u32];
            let input = self.reading(p, &cell.input, |r, place| {
                let Rect { min, max } = place.filter(|_| !is_fixed(&r.reference))?;
                let by = |at: Pos| Pos::new(at.col + gap[0], at.row + gap[1]);
                Some(led(r.reference, Rect::new(by(min), by(max))).to_string())
            });
            let next = match input {
                Some(input) => Cell {
                    input: input.into(),
                    ..cell.clone()
                },
                None => shown(p, self.table, from, value),
            };
            self.cells[n].0 = next;
        }
    }

    /// Lets the formulas of a new table with these cells read them there, and all others where
    /// they still are.
    pub(super) fn settle(&self, p: &Project, table: &mut Table) {
        let source = names::qualifier(&p.tables[self.table].name);
        for (n, (_, from)) in positions(&self.cols, &self.rows)
            .zip(&self.from)
            .enumerate()
        {
            let width = self.cols.len();
            let at = Pos::new((n % width) as u32, (n / width) as u32);
            let cell = p.tables[self.table].sheet.cell(*from);
            let Some(cell) = cell.filter(|cell| cell.is_formula()) else {
                continue;
            };
            let input = self.reading(p, &cell.input, |r, place| {
                Some(match (place, &r.name) {
                    (Some(place), _) => led(r.reference, place).to_string(),
                    (None, Some(_)) => cell.input[r.span.clone()].to_owned(),
                    (None, None) => format!("{source}{}", r.reference),
                })
            });
            let mut own = table.sheet.cell(at).cloned().unwrap_or_default();
            own.input = input.unwrap_or_default().into();
            table.sheet.put(at, own);
        }
    }
}
