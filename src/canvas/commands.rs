//! Pointer selection, formula picking and the same selection menu as the grid.

use super::{Canvas, Table, names, view::CELL_H};
use crate::{
    actions,
    edit::Place,
    engine::{Pos, Rect, Style},
};
use rune::{Drag, Phase, PointerPress, Tx};

#[derive(Clone, Copy)]
pub(super) enum Target {
    Cell(Pos),
    Row(u32),
    Column(u32),
    All,
}

impl Target {
    // x and y are local to the originally pressed cell or header.
    fn endpoints(self, t: &Table, x: f32, y: f32) -> (Pos, Pos) {
        let last = Pos::new(t.cols - 1, t.rows - 1);
        let col = |c| t.column_at(t.x(c) + x);
        let row = |r: u32| {
            r.saturating_add_signed((y / CELL_H).floor() as i32)
                .min(last.row)
        };
        match self {
            Self::Cell(p) => (p, Pos::new(col(p.col), row(p.row))),
            Self::Column(c) => (Pos::new(c, 0), Pos::new(col(c), last.row)),
            Self::Row(r) => (Pos::new(0, r), Pos::new(last.col, row(r))),
            Self::All => (Pos::new(0, 0), last),
        }
    }
}

impl Canvas {
    pub(super) fn pointer(&mut self, i: usize, target: Target, d: &mut Drag, tx: &mut Tx) {
        let (start, end) = target.endpoints(&self.project().tables[i], d.x, d.y);
        if d.phase == Phase::Down {
            self.end_rename(true);
            self.notice = None;
            let (a, b) = self.input.range();
            let before = self.input.text[..a].trim_end();
            if self.editing.is_some()
                && before.starts_with('=')
                && before.ends_with(|c: char| "=+-*/^&(,;<>".contains(c))
            {
                self.picking = Some((i, Rect::cell(start), a));
                self.input.set_selection(a, b);
            } else {
                self.finish(true, tx);
                self.raise(i);
                let p = self.project_mut();
                p.selected.clear();
                let at = if d.press_mods.shift && p.active.0 == i {
                    match target {
                        Target::Row(_) => Pos::new(0, p.active.1.row),
                        Target::Column(_) => Pos::new(p.active.1.col, 0),
                        Target::Cell(_) => p.active.1,
                        Target::All => start,
                    }
                } else {
                    start
                };
                p.active = (i, at);
                p.far = (end != at).then_some(end);
                if d.clicks == 2 && matches!(target, Target::Cell(_)) {
                    self.begin(Place::Cell, None, tx);
                }
                return;
            }
        }
        let project = &mut self.projects[self.current];
        let (Some(place), Some((_, range, at))) = (self.editing, &mut self.picking) else {
            if self.editing.is_none() {
                project.far = (end != project.active.1 && !d.cancelled()).then_some(end);
                if d.phase == Phase::Up {
                    self.changed();
                }
            }
            return;
        };
        *range = Rect::new(start, end);
        let reference = if i == project.active.0 {
            range.to_string()
        } else {
            format!("{}{range}", names::qualifier(&project.tables[i].name))
        };
        self.input.set_selection(*at, self.input.range().1);
        self.input.insert(&reference);
        tx.focus(place.key(), false);
        if d.phase == Phase::Up {
            self.picking = None;
        }
    }

    pub(super) fn context_menu(&mut self, i: usize, target: Target, at: PointerPress, tx: &mut Tx) {
        self.end_rename(true);
        self.finish(true, tx);
        self.raise(i);
        self.notice = None;
        let p = self.project_mut();
        let (start, end) = target.endpoints(&p.tables[i], 0.0, 0.0);
        if !p.selected.is_empty()
            || p.active.0 != i
            || !p.range().contains(start)
            || !p.range().contains(end)
        {
            p.active = (i, start);
            p.far = (start != end).then_some(end);
        }
        p.selected.clear();
        let menu = actions::selection_menu(p.range(), p.range(), &p.tables[i].sheet, |pos| {
            p.results.display(i, pos)
        });
        tx.popup_menu(menu, at, |s: &mut Canvas, id, tx| {
            if let Some(id) = id {
                s.command(id, tx);
            }
        });
    }

    pub(super) fn command(&mut self, id: &str, tx: &mut Tx) {
        self.notice = None;
        match id {
            "cut" | "copy" => self.copy(id == "cut", tx),
            "paste" => tx.request_paste(),
            "clear" => self.write(""),
            "clear-style" => self.format(id, tx),
            _ => self.structure(id),
        }
        tx.instant();
    }

    pub(super) fn format(&mut self, id: &str, tx: &mut Tx) {
        self.finish(true, tx);
        let p = self.project();
        let (i, pos) = p.active;
        if let Some(change) = actions::style_change(id, p.style(), || p.results.display(i, pos)) {
            self.restyle(change, tx);
        }
    }

    pub(super) fn restyle(&mut self, change: impl Fn(&mut Style), tx: &mut Tx) {
        self.end_rename(true);
        self.finish(true, tx);
        let p = self.project_mut();
        if !p.selected.is_empty() {
            return;
        }
        // Unlike the single-sheet grid, the canvas has finite table edges.
        // Apply styles even to the empty part of a whole column or row.
        let range = p.range();
        let sheet = &mut p.tables[p.active.0].sheet;
        for pos in range.iter() {
            let mut cell = sheet.cell(pos).cloned().unwrap_or_default();
            change(&mut cell.style);
            sheet.put(pos, cell);
        }
        p.recalculate();
        tx.instant();
    }
}
