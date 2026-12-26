//! Pointer selection, formula picking and the same selection menu as the grid.

use super::{Canvas, Table, names, view::CELL_H};
use crate::{
    actions,
    edit::Place,
    engine::{Pos, Rect, Style},
};
use rune::{Drag, Phase, PointerPress, Tx};

const ACTIONS: &[crate::quick::Action] = &[
    ("undo", "Undo", "⌘Z"),
    ("redo", "Redo", "⇧⌘Z"),
    ("find", "Find in Table", "⌘F"),
    #[cfg(target_os = "macos")]
    ("google", "Google Sheets", ""),
    ("new", "New Canvas", "⌘N"),
    ("add-table", "Add Table", ""),
    ("add-chart", "Add Chart", "⇧⌘K"),
    ("duplicate", "Duplicate Selected Tables or Chart", "⌘D"),
    ("delete-tables", "Delete Selected Tables", "⌫"),
    ("fit-columns", "Fit Selected Columns", ""),
    ("fit", "Fit All Tables and Charts", "⌘9"),
    ("gather", "Gather Tables and Charts", ""),
    ("sidebar", "Show or Hide Sidebar", "⌘\\"),
    ("bold", "Bold", "⌘B"),
    ("italic", "Italic", "⌘I"),
    ("currency", "Format as Currency", ""),
    ("percent", "Format as Percent", ""),
    ("date", "Format as Date", ""),
    ("zoom-in", "Zoom In", "⌘+"),
    ("zoom-out", "Zoom Out", "⌘−"),
    ("zoom-reset", "Zoom: Actual Size", "⌘0"),
];

#[derive(Clone, Copy)]
pub(super) enum Target {
    Cell(Pos),
    Row(u32),
    Column(u32),
    All,
}

impl Target {
    fn far(self, start: Pos, end: Pos) -> Option<Pos> {
        (start != end || matches!(self, Self::Column(_) | Self::All)).then_some(end)
    }

    // Drag coordinates are local to the originally pressed cell or header.
    fn endpoints(self, t: &Table, pan: [f32; 2], drag: Option<&Drag>) -> (Pos, Pos) {
        let last = Pos::new(t.cols - 1, t.rows - 1);
        let [dx, dy] = t.pinned(pan);
        let col = |c| {
            let Some(d) = drag else { return c };
            let at = if c == 0 { dx } else { t.x(c) } + d.x;
            if at < dx + t.sheet.width(0) {
                0
            } else {
                t.column_at(at)
            }
        };
        let row = |r: u32| {
            let Some(d) = drag else { return r };
            let at = if r == 0 {
                dy
            } else {
                t.row_slot(r) as f32 * CELL_H
            } + d.y;
            let slot = if at < dy + CELL_H {
                0
            } else {
                (at / CELL_H).floor() as usize
            };
            t.visible_rows()
                .nth(slot)
                .or_else(|| t.visible_rows().next_back())
                .unwrap_or(0)
        };
        match self {
            Self::Cell(p) => (p, Pos::new(col(p.col), row(p.row))),
            Self::Column(c) => (Pos::new(c, t.first_row()), Pos::new(col(c), last.row)),
            Self::Row(r) => (Pos::new(0, r), Pos::new(last.col, row(r))),
            Self::All => (Pos::new(0, t.first_row()), last),
        }
    }
}

impl Canvas {
    pub(super) fn show_quick(&mut self, tx: &mut Tx) {
        self.end_rename(true);
        self.finish(true, tx);
        self.quick = Some(crate::quick::Quick::new(ACTIONS));
        tx.focus("quick-query", false);
    }

    pub(super) fn quick_action(&mut self, id: Option<&str>, tx: &mut Tx) {
        use super::{INITIAL_COLS, Zoom};
        self.quick = None;
        let Some(id) = id else { return };
        self.notice = None;
        let p = self.project();
        match id {
            "undo" | "redo" => self.undo(id == "redo", tx),
            "find" => self.show_find(tx),
            #[cfg(target_os = "macos")]
            "google" => self.google_open(tx),
            "new" => self.new_project(tx),
            "add-table" if p.free_columns() >= INITIAL_COLS => self.add_table(tx),
            "add-chart" if p.cells_selected() || p.selected.len() == 1 => self.add_chart(tx),
            "duplicate" if !p.cells_selected() => self.duplicate_objects(tx),
            "delete-tables" if !p.selected.is_empty() => self.delete_tables(tx),
            "fit" => self.zoom(Zoom::Fit, tx),
            "gather" => self.gather(tx),
            "sidebar" => self.toggle_sidebar(tx),
            "zoom-in" => self.zoom(Zoom::In, tx),
            "zoom-out" => self.zoom(Zoom::Out, tx),
            "zoom-reset" => self.zoom(Zoom::Actual, tx),
            "fit-columns" if p.cells_selected() => self.command(id, tx),
            "bold" | "italic" | "currency" | "percent" | "date" if p.cells_selected() => {
                self.format(id, tx);
            }
            _ => {
                let message = "This action isn’t available for the current selection.";
                self.notice = Some(message);
                tx.announce(message, rune::LiveRegion::Assertive);
            }
        }
    }

    pub(super) fn show_find(&mut self, tx: &mut Tx) {
        self.notice = None;
        if let [i] = self.project().selected.as_slice() {
            self.jump_table(*i, tx);
        }
        if !self.project().cells_selected() {
            self.notice = Some("Select one table to search.");
            return;
        }
        self.find.show(tx);
    }

    pub(super) fn find_next(&mut self, back: bool, tx: &mut Tx) {
        if !self.project().cells_selected() {
            return self.show_find(tx);
        }
        // Only the modal search keeps the same table, inputs and visible rows.
        if !self.find.visible {
            self.find.matches = None;
        }
        let p = &self.projects[self.current];
        let (i, active) = p.active;
        let t = &p.tables[i];
        let visible = t
            .sheet
            .cells()
            .iter()
            .filter(|(pos, _)| t.row_visible(pos.row));
        let Some(hit) = self
            .find
            .next(active, back, tx, visible, |pos| p.results.display(i, pos))
        else {
            return;
        };
        self.raise(i);
        let p = self.project_mut();
        p.active.1 = hit;
        p.far = None;
        if p.zoom < super::layout::GRID_ZOOM {
            p.zoom = 1.0;
        }
        self.reveal_cell(i, hit);
        tx.instant();
    }

    pub(super) fn pointer(&mut self, i: usize, target: Target, d: &mut Drag, tx: &mut Tx) {
        let p = self.project();
        let (start, end) = target.endpoints(&p.tables[i], p.pan.get(), Some(d));
        if self.pick_chart_data(i, start, end, d, tx) {
            return;
        }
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
                        Target::Column(_) => Pos::new(p.active.1.col, start.row),
                        Target::Cell(_) => p.active.1,
                        Target::All => start,
                    }
                } else {
                    start
                };
                p.active = (i, at);
                p.far = target.far(at, end);
                if d.clicks == 2 && matches!(target, Target::Cell(_)) {
                    self.begin(Place::Cell, None, tx);
                }
                return;
            }
        }
        let project = &mut self.projects[self.current];
        let (Some(place), Some((_, range, at))) = (self.editing, &mut self.picking) else {
            if self.editing.is_none() {
                project.far = target.far(project.active.1, end).filter(|_| !d.cancelled());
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
        self.deselect_chart();
        self.end_rename(true);
        self.finish(true, tx);
        self.raise(i);
        self.notice = None;
        let p = self.project_mut();
        let (start, end) = target.endpoints(&p.tables[i], p.pan.get(), None);
        if !p.selected.is_empty()
            || p.active.0 != i
            || !p.range().contains(start)
            || !p.range().contains(end)
        {
            p.active = (i, start);
            p.far = target.far(start, end);
        }
        p.selected.clear();
        let r = p.structure_range();
        let menu = actions::selection_menu(r, r, &p.tables[i].sheet, p.summary(), |pos| {
            p.results.display(i, pos)
        });
        let menu = p.filter_menu(menu, target);
        self.changed();
        tx.popup_menu(menu, at, |s: &mut Canvas, id, tx| {
            if let Some(id) = id {
                s.command(id, tx);
            }
        });
    }

    pub(super) fn command(&mut self, id: &str, tx: &mut Tx) {
        self.notice = None;
        match id {
            "cut" | "copy" => return self.copy(id == "cut", tx),
            "copy-selection-csv" => return self.copy_csv(tx),
            "paste" => return tx.request_paste(),
            "paste-values" => return self.paste_values(tx),
            "fit-columns" => self.fit_columns(),
            _ if id.starts_with("copy-stat-") => {
                if actions::copy_calculation(self.project().summary(), id, tx) {
                    self.clip = None;
                    self.table_clip = None;
                }
                return;
            }
            "clear" => self.write(""),
            "clear-style" => self.format(id, tx),
            "freeze-row" | "freeze-col" | "filter-clear" => self.project_mut().filter_command(id),
            _ if id.starts_with("filter:") => self.project_mut().filter_command(id),
            _ => self.structure(id),
        }
        self.changed();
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
        if !p.cells_selected() {
            return;
        }
        // Unlike the single-sheet grid, the canvas has finite table edges.
        // Apply styles even to the empty part of a whole column or row.
        let range = p.range();
        let table = &mut p.tables[p.active.0];
        for pos in range.iter() {
            if !table.row_visible(pos.row) {
                continue;
            }
            let mut cell = table.sheet.cell(pos).cloned().unwrap_or_default();
            change(&mut cell.style);
            table.sheet.put(pos, cell);
        }
        p.recalculate();
        self.changed();
        tx.instant();
    }
}
