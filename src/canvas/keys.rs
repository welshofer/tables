//! Moving around a table and entering data from the keyboard.

use super::layout::MAX_TABLE_ROWS;
use super::{Canvas, Table, names};
use crate::engine::{Pos, Rect};
use rune::Tx;
use std::iter::once;
use uuid::Uuid;

/// Where a run of Tabs began, and what became of its row. It only counts while the active cell is
/// where Tab left it. The arrow keys go on with it along the row.
#[derive(Clone, Copy)]
pub(super) struct TabRun {
    pub(super) table: Uuid,
    at: Pos,
    from: u32,
    /// The row was blank at first.
    new: bool,
    /// The row went to its group since, so the one below it isn't the next.
    moved: bool,
}

impl TabRun {
    /// Goes along with its row.
    pub(super) fn follow(&mut self, to: impl Fn(Pos) -> Pos) {
        let at = to(self.at);
        self.moved |= at != self.at;
        self.at = at;
    }
}

/// Where the keyboard came into a merged cell. It goes on from there, in the same row or column.
#[derive(Clone, Copy)]
pub(super) struct Entry {
    table: Uuid,
    cell: Pos,
    at: Pos,
}

impl Table {
    /// Where a cell shows in the grid. The first cells of a merged one can be hidden.
    fn shown(&self, at: Pos) -> Pos {
        let area = self.area(at);
        let mut cols = once(at.col).chain(area.min.col..=area.max.col);
        let mut rows = once(at.row).chain(area.min.row..=area.max.row);
        let col = cols.find(|col| self.col_visible(*col));
        let row = rows.find(|row| self.row_visible(*row));
        Pos::new(col.unwrap_or(at.col), row.unwrap_or(at.row))
    }

    /// The place beside this one, past all of a merged cell. The same at the end of the table.
    fn beside(&self, p: Pos, (dx, dy): (i32, i32)) -> Pos {
        let area = self.area(p);
        let past = |by: i32, at: u32, [first, last]: [u32; 2], next: &dyn Fn(u32) -> u32| {
            let edge = if by < 0 { first } else { last };
            match next(edge) {
                to if by == 0 || to == edge => at,
                to => to,
            }
        };
        let (cols, rows) = ([area.min.col, area.max.col], [area.min.row, area.max.row]);
        self.clamp(Pos::new(
            past(dx, p.col, cols, &|col| self.next_col(col, dx)),
            past(dy, p.row, rows, &|row| self.next_row(row, dy)),
        ))
    }

    /// The end of the run of filled cells in one direction, or the next filled cell.
    fn edge(&self, from: Pos, delta: (i32, i32)) -> Pos {
        let filled = |p: Pos| !self.sheet.input(self.holder(p)).is_empty();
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
    /// Where the keyboard is in the grid.
    fn spot(&self) -> Pos {
        let p = self.project();
        let (i, at) = p.active;
        let table = &p.tables[i];
        let entry = self.entry.filter(|e| (e.table, e.cell) == (table.id, at));
        let entry = entry.filter(|e| p.far.is_none() && table.area(at).contains(e.at));
        table.shown(entry.map_or(at, |e| e.at))
    }

    pub(super) fn travel(&mut self, extend: bool, to: impl Fn(&Table, Pos) -> Pos) {
        self.number_open = None;
        let (run, spot) = (self.run(), self.spot());
        let p = self.project_mut();
        let i = p.active.0;
        let (table, before) = (&p.tables[i], p.range());
        let mut end = spot;
        if extend {
            // Nothing seems to happen for as long as a merged cell has the end in it.
            let grown = |end| table.merges.grown(Rect::new(p.active.1, end));
            let mut from = p.far.unwrap_or(spot);
            end = to(table, from);
            while end != from && grown(end) == before {
                (from, end) = (end, to(table, end));
            }
            p.far = Some(end);
        } else {
            end = to(table, end);
            (p.active.1, p.far) = (table.holder(end), None);
        }
        p.headed = None;
        let (table, at) = (p.tables[i].id, p.active.1);
        self.entry = (!extend).then_some(Entry {
            table,
            cell: at,
            at: end,
        });
        let along = !extend && at.row == run.at.row;
        self.tab_run = along.then_some(TabRun {
            at,
            from: end.col,
            ..run
        });
        self.keep_in_view(i, end);
    }

    /// The run of Tabs that led to the active cell, or else one that begins there.
    fn run(&self) -> TabRun {
        let p = self.project();
        let (i, at) = p.active;
        let t = &p.tables[i];
        let run = self.tab_run.filter(|r| (r.table, r.at) == (t.id, at));
        run.unwrap_or_else(|| TabRun {
            table: t.id,
            at,
            from: self.spot().col,
            new: t.is_blank(at.row),
            moved: false,
        })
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
        if !p.cells_selected() || p.range() == t.merges.grown(Rect::new(start, end)) {
            return self.select_all_tables(tx);
        }
        let p = self.project_mut();
        p.active.1 = start;
        p.far = Some(end);
        p.headed = None;
        p.anchor();
        tx.instant();
    }

    /// Return keeps what was typed and goes down, back under the cell where tabbing began.
    pub(super) fn enter(&mut self, back: bool, tx: &mut Tx) {
        let run = self.run();
        if !back {
            self.make_room(run);
        }
        let moved = self.finish_in_group(tx);
        self.tab_run = None;
        if moved {
            // What is typed next would replace something in the row below its new place.
            if run.new && !back {
                self.go_to_blank_row(run.from);
            }
            return;
        }
        self.travel(false, |t, p| match back {
            true => t.beside(p, (0, -1)),
            false => t.beside(Pos::new(run.from, p.row), (0, 1)),
        });
    }

    /// Tab goes across, and on to the next row from the last column.
    pub(super) fn tab(&mut self, back: bool, tx: &mut Tx) {
        let run = self.run();
        let p = self.project();
        let table = &p.tables[p.active.0];
        let (first, last) = (table.first_col(), table.last_col());
        let ends = !back && table.area(run.at).max.col >= last;
        if ends && self.editing.is_some() {
            self.make_room(run);
        }
        self.finish_in_group(tx);
        if ends && self.run().moved {
            self.tab_run = None;
            if run.new {
                self.go_to_blank_row(first);
            }
            return;
        }
        // One way along the row, then on to the far end of the next.
        let (way, start) = if back { (-1, last) } else { (1, first) };
        self.travel(false, |t, p| {
            match (t.beside(p, (way, 0)), t.next_row(p.row, way)) {
                (next, _) if next != p => next,
                (_, row) if row != p.row => Pos::new(start, row),
                _ => p,
            }
        });
        self.tab_run = Some(TabRun {
            from: run.from,
            ..self.run()
        });
    }

    /// Finishes an entry and says whether its row is in another group for it, or went to one on
    /// the way through it. The selection goes along, and comes into view.
    pub(super) fn finish_in_group(&mut self, tx: &mut Tx) -> bool {
        let before = self.project().selected_group();
        self.tab_run = Some(self.run());
        self.finish(true, tx);
        let p = self.project();
        let ((i, at), group) = (p.active, p.selected_group());
        let moved = self.run().moved || group != before;
        if moved {
            self.keep_in_view(i, at);
        }
        moved
    }

    /// Goes on from a new row that is in its group now, to a blank one at the end. Without one it
    /// stays there.
    fn go_to_blank_row(&mut self, col: u32) {
        let p = self.project();
        let t = &p.tables[p.active.0];
        let blank = t.body().rev().take_while(|row| t.is_blank(*row));
        if let Some(row) = blank.filter(|row| t.row_visible(*row)).last() {
            self.travel(false, |_, _| Pos::new(col, row));
        }
    }

    /// Adds a row under the last one while someone is typing there, so that the next entry
    /// doesn't replace this one. A new row that goes from there to its group leaves another one.
    fn make_room(&mut self, run: TabRun) {
        let p = self.project();
        let (i, at) = p.active;
        let t = &p.tables[i];
        // The row as it will be once this entry is in it.
        let row = t.area(at).max.row;
        let input = |c| match t.holder(Pos::new(c, row)) {
            here if here == at => self.input.text.as_str(),
            other => t.sheet.input(other),
        };
        // A row of totals closes a table, so nothing follows it.
        let total = |c| {
            names::references(input(c))
                .iter()
                .any(|r| r.reference.rect().rows() > 1)
        };
        let taken = |last| row == last || run.moved && !t.is_blank(last);
        let leaves = run.new
            && t.categorized()
            && (t.footer || t.closing_row().is_none())
            && t.body().next_back().is_some_and(taken);
        if (leaves || row + 1 == t.rows && !t.footer)
            && t.rows < MAX_TABLE_ROWS
            && t.filter.is_none()
            && (0..t.cols).any(|c| !input(c).is_empty())
            && !(0..t.cols).any(total)
        {
            let typed = self.raw() != self.input.text;
            let p = self.project_mut();
            // This row takes over a look before the next one does.
            p.tables[i].before_entry([row]);
            p.add_rows(i, 1);
            // Otherwise what was typed is worked out in a moment, together with the new row.
            if !typed {
                p.recalculate();
            }
        }
    }
}
