//! Whole tables and charts: delete, duplicate, cut, copy, paste and nudge.

mod group;

use super::{Canvas, Project, Rename, Table, clipboard, count, files, layout::held, names, pivot};
use crate::engine::{Pos, delimited};
use rune::{Live, PopupItem, PopupMenu, Tx};
use std::collections::BTreeSet;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use uuid::Uuid;

const OFFSET: f32 = 24.0;
const NO_ROOM: &str = "This canvas has no room for that many more columns.";

/// Tables on the clipboard. Other apps see their values. A paste here brings back formulas,
/// styles and layout.
pub(super) struct Tables {
    text: String,
    tables: Vec<Table>,
    project: Uuid,
    // A paste beside the originals steps clear of them. Cut tables go back where they were.
    step: f32,
    /// The headings of what the pivot tables among them read, and how many rows it has, at this
    /// time.
    sources: Vec<(Uuid, Vec<String>, u32)>,
    reshaped: u64,
    values: Option<clipboard::Clipboard>,
    charts: Vec<group::ChartCopy>,
    order: Vec<super::layers::Layer>,
    // Table offers keep their existing text matching.
    owned: Option<Arc<AtomicBool>>,
    // A single object's source stays on its original canvas after paste.
    pub(super) origin: Option<(Uuid, u64)>,
}

impl Tables {
    pub(super) fn single_object(&self) -> bool {
        self.tables.is_empty() && self.charts.len() == 1
    }

    pub(super) fn keep_single_source(&mut self, before: (Uuid, u64), after: &Project) {
        if self.origin == Some(before) && after.id == before.0 {
            self.origin = Some((after.id, after.reshaped));
        }
    }

    fn source_current(&self, p: &Project) -> bool {
        match self.origin {
            Some(origin) => origin == (p.id, p.reshaped),
            None => self.reshaped == p.reshaped,
        }
    }

    fn owns(&self, text: &str) -> bool {
        self.owned
            .as_ref()
            .is_none_or(|flag| flag.load(Ordering::Acquire))
            && clipboard::same_text(&self.text, text)
    }

    pub(super) fn values(&self, text: &str) -> Option<&clipboard::Clipboard> {
        clipboard::same_text(&self.text, text)
            .then(|| self.values.as_ref())
            .flatten()
    }
}

impl Project {
    /// Returns the names of the pivot tables that read one of them.
    fn remove_tables(&mut self, gone: &[usize], blank: Table) -> Vec<String> {
        self.drop_subtotals(gone);
        let mut next = 0;
        let moved: Vec<_> = (0..self.tables.len())
            .map(|i| {
                (!gone.contains(&i)).then(|| {
                    next += 1;
                    next - 1
                })
            })
            .collect();
        let mut kept = moved.iter().map(Option::is_some);
        let place = self.tables[self.active.0].position.get();
        self.tables.retain(|_| kept.next().unwrap());
        for chart in &mut self.charts {
            match moved[chart.table] {
                Some(i) => chart.table = i,
                None => chart.unlink(),
            }
        }
        self.order = self.order.iter().filter_map(|&i| moved[i]).collect();
        let settled = self.settle_pivots(&[], &[]);
        if self.tables.is_empty() {
            // Everything on a canvas is measured from a table, so one is always there.
            blank.position.set(place);
            self.push_table(blank);
            self.order = vec![0];
        }
        let front = *self.order.last().unwrap();
        self.active = match moved[self.active.0] {
            Some(i) => (i, self.active.1),
            None => (front, self.tables[front].first_cell()),
        };
        self.far = None;
        self.selected.clear();
        self.recalculate();
        settled
    }

    /// How many formulas and charts elsewhere on the canvas use these tables.
    fn readers(&self, gone: &[usize]) -> (usize, usize) {
        let reads = |owner: usize, input: &str| {
            let refs = names::references(input);
            let mut tables = refs.iter().filter_map(|r| r.source(&self.tables, owner));
            tables.any(|i| gone.contains(&i))
        };
        let formulas = (0..self.tables.len())
            .filter(|i| !gone.contains(i))
            .flat_map(|i| {
                self.tables[i]
                    .sheet
                    .cells()
                    .iter()
                    .map(move |(&at, c)| (i, at, c))
            })
            .filter(|(i, at, cell)| {
                cell.is_formula()
                    && (reads(*i, &cell.input) || self.results.uses_tables(*i, *at, gone))
            })
            .count();
        let charts = self.charts.iter().filter(|c| !c.unlinked);
        let charts = charts.filter(|c| gone.contains(&c.table)).count();
        (formulas, charts)
    }

    pub(super) fn free_name(&self, wanted: &str) -> String {
        let taken = |name: &str| self.tables.iter().any(|t| names::same(&t.name, name));
        if !taken(wanted) {
            return wanted.to_owned();
        }
        let base = wanted
            .trim_end_matches(|c: char| c.is_ascii_digit())
            .trim_end()
            .strip_suffix(" copy")
            .unwrap_or(wanted);
        std::iter::once(format!("{base} copy"))
            .chain((2..).map(|n| format!("{base} copy {n}")))
            .find(|name| !taken(name))
            .unwrap()
    }

    // Add independent tables in front of the others and select them.
    fn insert_tables(&mut self, tables: Vec<Table>) -> Result<Vec<String>, &'static str> {
        let settled = self.put_tables(tables)?;
        self.recalculate();
        Ok(settled)
    }

    /// Adds tables to the canvas, which has to be recalculated afterwards. Returns the names of
    /// the pivot tables that came without their source.
    pub(super) fn put_tables(&mut self, tables: Vec<Table>) -> Result<Vec<String>, &'static str> {
        if tables.iter().map(|t| t.cols).sum::<u32>() > self.free_columns() {
            return Err(NO_ROOM);
        }
        self.mixed.clear();
        self.selected.clear();
        self.far = None;
        self.chart = None;
        let mut names = Vec::with_capacity(tables.len());
        let mut ids = Vec::with_capacity(tables.len());
        for t in tables {
            let i = self.tables.len();
            let name = self.free_name(&t.name);
            names.push((t.name.clone(), name.clone()));
            let id = Uuid::new_v4();
            ids.push((t.id, id));
            let mut pivot = t.pivot;
            if let Some(pivot) = &mut pivot {
                // Only the original follows Google Sheets.
                pivot.origin = None;
            }
            self.push_table(Table {
                id,
                sheet_id: None,
                places: Default::default(),
                name,
                pivot,
                ..t
            });
            self.order.push(i);
            self.selected.push(i);
        }
        // Tables copied together keep reading each other, whatever names they end up with.
        for &i in &self.selected {
            names::rename_in(&mut self.tables[i].sheet, &names);
        }
        let settled = self.settle_pivots(&ids, &self.selected.clone());
        let i = self.tables.len() - 1;
        self.active = (i, self.tables[i].first_cell());
        Ok(settled)
    }

    pub(super) fn table_text(&self, i: usize, separator: char) -> String {
        let t = &self.tables[i];
        let rows = t.shown_rows().map(|r| {
            t.visible_cols()
                .map(|c| self.shown_at(i, Pos::new(c, r)))
                .collect()
        });
        delimited::write(rows, separator)
    }

    /// What is seen at a place in the grid. That of a merged cell is only at its first one.
    pub(super) fn shown_at(&self, i: usize, at: Pos) -> String {
        let cell = self.tables[i].seen_at(at);
        cell.map_or_else(String::new, |at| self.results.display(i, at))
    }
}

impl Canvas {
    pub(super) fn delete_tables(&mut self, tx: &mut Tx) {
        if !self.project().mixed.is_empty() {
            self.delete_mixed(tx);
            return;
        }
        if self.refuse_locked(self.project().locked_selection(), tx) {
            return;
        }
        self.end_rename(true);
        self.finish(true, tx);
        let gone = self.project().selected.clone();
        if gone.is_empty() {
            return;
        }
        let said = format!("Deleted {}", self.drop_tables(self.current, &gone));
        self.say(said, tx);
        tx.instant();
    }

    /// Deletes tables of any canvas. Says which, and what still reads them.
    pub(super) fn drop_tables(&mut self, project: usize, gone: &[usize]) -> String {
        let p = &self.projects[project];
        let (what, them) = match gone {
            [i] => (format!("“{}”", p.tables[*i].name), "it"),
            _ => (count(gone.len(), "table"), "them"),
        };
        let used = match p.readers(gone) {
            (0, 0) => String::new(),
            (1, 0) => format!(" One formula still reads {them}."),
            (n, 0) => format!(" {n} formulas still read {them}."),
            (0, n) => format!(" {} still used {them}.", count(n, "chart")),
            (n, m) => {
                let (formulas, charts) = (count(n, "formula"), count(m, "chart"));
                format!(" {formulas} and {charts} still used {them}.")
            }
        };
        let settled = pivot::settled(&self.remove_tables(project, gone));
        format!("{what}.{used} {settled}").trim_end().into()
    }

    fn take_tables(&mut self) -> Vec<String> {
        self.remove_tables(self.current, &self.project().selected.clone())
    }

    fn remove_tables(&mut self, project: usize, gone: &[usize]) -> Vec<String> {
        let blank = self.settings.values.blank("Table1");
        if project == self.current {
            self.clear_references();
        }
        self.changed();
        self.projects[project].remove_tables(gone, blank)
    }

    // Everything that holds a table number, apart from the canvas itself.
    fn clear_references(&mut self) {
        self.chart_data = None;
        self.find = Default::default();
        self.notice = None;
    }

    fn tell(&mut self, settled: &[String], tx: &mut Tx) {
        if !settled.is_empty() {
            self.say(pivot::settled(settled), tx);
        }
    }

    fn add_tables(&mut self, tables: Vec<Table>, tx: &mut Tx) -> bool {
        self.chart_data = None;
        self.find = Default::default();
        let settled = self.project_mut().insert_tables(tables);
        self.notice = settled.as_ref().err().copied();
        self.tell(&settled.unwrap_or_default(), tx);
        tx.blur();
        tx.instant();
        self.notice.is_none()
    }

    pub(super) fn duplicate_objects(&mut self, tx: &mut Tx) {
        if !self.project().mixed.is_empty() {
            self.duplicate_mixed(tx);
            return;
        }
        self.end_rename(true);
        self.finish(true, tx);
        let step = |[x, y]: [f32; 2]| [x + OFFSET, y + OFFSET];
        if let Some(i) = self.project().chart {
            self.chart_data = None;
            let p = self.project_mut();
            let mut copy = p.charts[i].clone();
            copy.id = Uuid::new_v4();
            copy.position.set(step(copy.position.get()));
            p.chart = Some(p.charts.len());
            p.push_chart(copy);
            tx.instant();
            return;
        }
        let p = self.project();
        let copies: Vec<_> = p
            .ordered_tables()
            .iter()
            .map(|&i| p.tables[i].clone())
            .collect();
        if copies.is_empty() {
            return;
        }
        for t in &copies {
            t.position.set(step(t.position.get()));
        }
        self.add_tables(copies, tx);
    }

    pub(super) fn copy_tables(&mut self, cut: bool, tx: &mut Tx) {
        if !self.project().mixed.is_empty() {
            self.copy_mixed(cut, tx);
            return;
        }
        if cut && self.refuse_locked(self.project().locked_selection(), tx) {
            return;
        }
        if !self.clipboard_active(tx) {
            return;
        }
        let p = self.project();
        if p.selected.is_empty() {
            return;
        }
        let selected = p.ordered_tables();
        let text = selected
            .iter()
            .map(|&i| p.table_text(i, '\t'))
            .collect::<Vec<_>>()
            .join("\n\n");
        let tables = selected.iter().map(|&i| p.tables[i].clone()).collect();
        let sources = selected.iter().filter_map(|&i| p.pivot_source(i));
        let sources: BTreeSet<_> = sources.collect();
        let sources = sources.iter().map(|&i| {
            let t = &p.tables[i];
            (t.id, p.headings(i), t.rows)
        });
        let sources = sources.collect();
        let (project, reshaped) = (p.id, p.reshaped);
        let values = (p.selected.len() == 1 && p.tables[p.selected[0]].pivot.is_some())
            .then(|| self.copied_pivot_values(p.selected[0]));
        tx.copy_text_or_html(text.clone(), p.tables_html(&selected));
        if cut {
            self.end_rename(true);
            self.finish(true, tx);
            let settled = self.take_tables();
            self.tell(&settled, tx);
            tx.instant();
        }
        self.clip = None;
        self.table_clip = Some(Tables {
            text,
            tables,
            project,
            step: if cut { 0.0 } else { OFFSET },
            sources,
            reshaped,
            values,
            charts: vec![],
            order: vec![],
            owned: None,
            origin: None,
        });
    }

    /// Whether the clipboard still has the objects that were copied here.
    pub(super) fn owns_paste(&self, text: &str) -> bool {
        self.table_clip.as_ref().is_some_and(|clip| clip.owns(text))
    }

    /// Pastes copied tables, or makes a table out of rows from another app. Returns false when
    /// the text belongs in cells instead.
    pub(super) fn paste_tables(&mut self, text: &str, tx: &mut Tx) -> bool {
        let ours = self.table_clip.as_ref().is_some_and(|c| c.owns(text));
        if ours
            && self
                .table_clip
                .as_ref()
                .is_some_and(|c| !c.charts.is_empty())
        {
            self.paste_mixed(tx);
            return true;
        }
        if !ours {
            self.table_clip = None;
            if !self.clipboard_active(tx) || self.project().cells_selected() {
                return false;
            }
            self.history.name = Some("Paste".into());
            self.paste_new_table(text, tx);
            return true;
        }
        if !self.clipboard_active(tx) {
            return true;
        }
        let here = self.project().id;
        let clip = self.table_clip.as_ref().unwrap();
        let mut tables = clip.tables.clone();
        if clip.project == here {
            for t in &tables {
                let [x, y] = t.position.get();
                t.position.set([x + clip.step, y + clip.step]);
            }
        } else {
            // Keep the group's own arrangement and put it where there's room.
            let (mut lo, mut hi) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
            for t in &tables {
                let (at, size) = (t.position.get(), t.size());
                for axis in 0..2 {
                    lo[axis] = lo[axis].min(at[axis]);
                    hi[axis] = hi[axis].max(at[axis] + size[axis]);
                }
            }
            let size = [hi[0] - lo[0], hi[1] - lo[1]];
            let to = self.project().place_object(size, self.world_viewport());
            for t in &tables {
                let [x, y] = t.position.get();
                t.position.set([x - lo[0] + to[0], y - lo[1] + to[1]]);
            }
        }
        let placed = tables.clone();
        let p = self.project();
        // Where rows came or went since, the original has followed that if it is still around.
        let steps = clip.sources.iter().filter(|(id, _, rows)| {
            let mut now = p.tables.iter();
            now.any(|t| t.id == *id && t.rows != *rows)
        });
        for (id, ..) in steps {
            for t in &mut tables {
                let same = p.tables.iter().find(|other| other.id == t.id);
                let same = same.and_then(|other| other.pivot.as_ref());
                if let (Some(pivot), Some(same)) = (&mut t.pivot, same)
                    && pivot.source == *id
                    && same.source == *id
                    && pivot.span.is_some()
                {
                    pivot.span = same.span.or(pivot.span);
                }
            }
        }
        let moved = clip.reshaped != p.reshaped;
        for (id, old, _) in clip.sources.iter().filter(|_| moved) {
            let source = p.tables.iter().position(|t| t.id == *id);
            let together = tables.iter().any(|t| t.id == *id);
            let Some(source) = source.filter(|_| !together) else {
                continue;
            };
            let new = p.headings(source);
            let pivots = tables.iter_mut().filter_map(|t| t.pivot.as_mut());
            for pivot in pivots.filter(|pivot| pivot.source == *id) {
                if !pivot.find_again(old, &new) {
                    // Without its columns it becomes an ordinary table, as without its source.
                    pivot.source = Uuid::nil();
                }
            }
        }
        self.history.name = Some("Paste".into());
        if self.add_tables(tables, tx)
            && let Some(clip) = &mut self.table_clip
        {
            // Another paste steps on from this one.
            clip.tables = placed;
            clip.project = here;
            clip.step = OFFSET;
        }
        true
    }

    fn paste_new_table(&mut self, text: &str, tx: &mut Tx) {
        let rows = delimited::read(text, '\t');
        let mut table = match files::table(&self.new_table_name(), &rows) {
            Ok(table) => table,
            Err(_) if text.trim().is_empty() => {
                self.notice = Some("There’s no text to paste.");
                return;
            }
            Err(_) => {
                self.notice = Some("The pasted cells would exceed the table size limit.");
                return;
            }
        };
        table.tint = Table::tint_for(self.project().tables.len());
        let at = self
            .project()
            .place_object(table.size(), self.world_viewport());
        table.position.set(at);
        self.add_tables(vec![table], tx);
    }

    /// Arrow keys move whole tables, as they do a chart.
    pub(super) fn nudge_tables(&mut self, (dx, dy): (i32, i32), far: bool, tx: &mut Tx) {
        if self.refuse_locked(self.project().locked_selection(), tx) {
            return;
        }
        let step = if far { 10.0 } else { 1.0 };
        let p = self.project_mut();
        let places = p.selected.iter().map(|&i| &p.tables[i].position);
        let by = [dx as f32 * step, dy as f32 * step];
        let [dx, dy] = held(places.clone().map(Live::get), by);
        for position in places {
            let [x, y] = position.get();
            position.set([x + dx, y + dy]);
        }
    }

    pub(super) fn table_menu(&mut self, i: usize, at: impl Into<rune::PopupAnchor>, tx: &mut Tx) {
        self.end_rename(true);
        self.deselect_chart(tx);
        self.finish(true, tx);
        self.notice = None;
        tx.blur();
        self.raise(i);
        let p = self.project_mut();
        if !p.selected.contains(&i) {
            p.selected = vec![i];
        }
        p.far = None;
        let several = p.selected.len() > 1;
        let project = p.id;
        let table = p.tables[i].id;
        let selected: Vec<_> = p.selected.iter().map(|&j| p.tables[j].id).collect();
        let mut menu = PopupMenu::new();
        if !several {
            menu = menu
                .item(PopupItem::new("rename-table", "Rename Table"))
                .separator();
        }
        let delete = if several {
            "Delete Tables"
        } else {
            "Delete Table"
        };
        let menu = menu
            .item(PopupItem::new("cut", "Cut"))
            .item(PopupItem::new("copy", "Copy"))
            .item(PopupItem::new("paste", "Paste"))
            .item(PopupItem::new("duplicate", "Duplicate"));
        #[cfg(target_os = "macos")]
        let menu = match self.project().google_addable() {
            Some(_) => menu
                .separator()
                .item(PopupItem::new("google-add", "Add to Google Sheets…")),
            None => menu,
        };
        let menu = menu
            .separator()
            .item(PopupItem::new("delete-tables", delete).destructive(true));
        let menu = super::layers::menu(self, menu);
        let menu = super::locks::menu(self, menu);
        tx.popup_menu(menu, at, move |s: &mut Canvas, id, tx| {
            if id.is_none() {
                return;
            }
            let Some((p, i)) = s.object_at(project, table, false, tx) else {
                return;
            };
            let tables: Vec<_> = selected
                .iter()
                .filter_map(|id| s.projects[p].tables.iter().position(|t| t.id == *id))
                .collect();
            if tables.len() != selected.len() {
                s.refuse("A selected table isn’t there any more.", tx);
                return;
            }
            if p != s.current {
                s.switch_project(p, tx);
            }
            s.deselect_chart(tx);
            s.project_mut().selected = tables;
            match id {
                Some("rename-table") => {
                    s.open_object(project, table, false, tx);
                    s.project_mut().selected = vec![i];
                    s.rename(Rename::Table(i), tx);
                }
                Some("cut") => s.copy_tables(true, tx),
                Some("copy") => s.copy_tables(false, tx),
                Some("paste") => tx.request_paste(),
                Some("duplicate") => s.duplicate_objects(tx),
                Some("delete-tables") => s.delete_tables(tx),
                Some(id @ "google-add") => s.act(id, tx),
                Some(id) if super::layers::named(id) => s.act(id, tx),
                Some(id @ ("lock" | "unlock")) => s.act(id, tx),
                _ => {}
            }
        });
        tx.instant();
    }
}
