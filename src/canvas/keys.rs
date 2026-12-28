//! Moving around a table and entering data from the keyboard.

use super::layout::MAX_TABLE_ROWS;
use super::{Canvas, Table, names};
use crate::engine::Pos;
use rune::Tx;
use uuid::Uuid;

/// Where a run of Tabs began. It only counts while the active cell is where Tab left it.
#[derive(Clone, Copy)]
pub(super) struct TabRun {
    table: Uuid,
    at: Pos,
    from: u32,
}

impl Table {
    fn beside(&self, p: Pos, (dx, dy): (i32, i32)) -> Pos {
        self.clamp(Pos::new(self.next_col(p.col, dx), self.next_row(p.row, dy)))
    }

    /// The end of the run of filled cells in one direction, or the next filled cell.
    fn edge(&self, from: Pos, delta: (i32, i32)) -> Pos {
        let filled = |p: Pos| !self.sheet.input(p).is_empty();
        let mut p = self.beside(from, delta);
        let within = filled(from) && filled(p);
        loop {
            let next = self.beside(p, delta);
            let stop = if within { !filled(next) } else { filled(p) };
            if next == p || stop {
                return p;
            }
            p = next;
        }
    }
}

impl Canvas {
    fn travel(&mut self, extend: bool, to: impl FnOnce(&Table, Pos) -> Pos) {
        self.number_open = None;
        self.tab_run = None;
        let p = self.project_mut();
        let (i, anchor) = p.active;
        let from = if extend {
            p.far.unwrap_or(anchor)
        } else {
            anchor
        };
        let end = to(&p.tables[i], from);
        p.far = extend.then_some(end);
        if !extend {
            p.active.1 = end;
        }
        self.keep_in_view(i, end);
    }

    pub(super) fn step(&mut self, delta: (i32, i32), extend: bool) {
        self.travel(extend, |t, p| t.beside(p, delta));
    }

    pub(super) fn jump(&mut self, delta: (i32, i32), extend: bool) {
        self.travel(extend, |t, p| t.edge(p, delta));
    }

    /// Command-A takes the table's cells first, and every table once those are selected.
    pub(super) fn select_all(&mut self, tx: &mut Tx) {
        let p = self.project();
        let t = &p.tables[p.active.0];
        let start = t.first_cell();
        let end = Pos::new(t.cols - 1, t.rows - 1);
        if !p.cells_selected() || (p.range().min, p.range().max) == (start, end) {
            return self.select_all_tables(tx);
        }
        let p = self.project_mut();
        p.active.1 = start;
        p.far = Some(end);
        tx.instant();
    }

    /// Return keeps what was typed and goes down, back under the cell where tabbing began.
    pub(super) fn enter(&mut self, back: bool, tx: &mut Tx) {
        let (i, at) = self.project().active;
        let id = self.project().tables[i].id;
        if !back {
            self.make_room();
        }
        self.finish(true, tx);
        let run = self.tab_run.take().filter(|r| (r.table, r.at) == (id, at));
        if let Some(run) = run.filter(|_| !back) {
            self.project_mut().active.1.col = run.from;
        }
        self.step((0, if back { -1 } else { 1 }), false);
    }

    /// Tab goes across, and on to the next row from the last column.
    pub(super) fn tab(&mut self, back: bool, tx: &mut Tx) {
        let (i, at) = self.project().active;
        let id = self.project().tables[i].id;
        let from = self
            .tab_run
            .filter(|r| (r.table, r.at) == (id, at))
            .map_or(at.col, |r| r.from);
        let table = &self.project().tables[i];
        let (first, last) = (table.first_col(), table.last_col());
        if !back && at.col == last && self.editing.is_some() {
            self.make_room();
        }
        self.finish(true, tx);
        // One way along the row, then on to the far end of the next.
        let (way, turn, start) = if back {
            (-1, first, last)
        } else {
            (1, last, first)
        };
        self.travel(false, |t, p| match t.next_row(p.row, way) {
            _ if p.col != turn => t.beside(p, (way, 0)),
            row if row != p.row => Pos::new(start, row),
            _ => p,
        });
        let at = self.project().active.1;
        self.tab_run = Some(TabRun {
            table: id,
            at,
            from,
        });
    }

    /// Adds a row under the last one while someone is typing there, so that the next entry
    /// doesn't replace this one.
    fn make_room(&mut self) {
        let p = self.project();
        let (i, at) = p.active;
        let t = &p.tables[i];
        // The row as it will be once this entry is in it.
        let input = |c| match c == at.col {
            true => self.input.text.as_str(),
            false => t.sheet.input(Pos::new(c, at.row)),
        };
        // A row of totals closes a table, so nothing follows it.
        let total = |c| {
            names::references(input(c))
                .iter()
                .any(|r| r.reference.rect().rows() > 1)
        };
        if at.row + 1 == t.rows
            && t.rows < MAX_TABLE_ROWS
            && t.filter.is_none()
            && !t.footer
            && (0..t.cols).any(|c| !input(c).is_empty())
            && !(0..t.cols).any(total)
        {
            let typed = self.raw() != self.input.text;
            let p = self.project_mut();
            // This row takes over a look before the next one does.
            p.tables[i].before_entry([at.row]);
            p.tables[i].rows += 1;
            p.go_on(i, at.row + 1, 1);
            // Otherwise what was typed is worked out in a moment, together with the new row.
            if !typed {
                p.recalculate();
            }
        }
    }
}
