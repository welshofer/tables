//! What the menus, the inspector and the summary rows do with categories.

use super::super::{Canvas, Project, Table, count, locks};
use super::{Categories, Group, MOST, Show};
use rune::{LiveRegion, Tx};
use uuid::Uuid;

const PIVOT: &str = "A pivot table already groups its rows. Change its fields instead.";
const MERGED: &str = "Unmerge the cells that span several rows before grouping rows.";
const FULL: &str = "A table can have up to three categories. Remove one first.";
const STALE: &str = "The categories changed. Choose again.";

/// How a table grouped its rows when a menu about that opened. Meanwhile someone else may change
/// it.
pub(super) struct Opened {
    canvas: Uuid,
    table: Uuid,
    categories: Categories,
    /// How often columns had moved on the canvas by then.
    reshaped: u64,
}

/// Whether this is one of these commands.
pub(in crate::canvas) fn named(id: &str) -> bool {
    matches!(
        id,
        "add-category"
            | "remove-category"
            | "categories"
            | "collapse-groups"
            | "expand-groups"
            | "category-more"
    )
}

impl Project {
    /// Changes how a table groups its rows and moves them there. If they can't go there, nothing
    /// changes.
    pub(in crate::canvas) fn categorize(
        &mut self,
        i: usize,
        change: impl FnOnce(&mut Categories),
    ) -> Result<(), &'static str> {
        self.categorize_by(i, change, &[])
    }

    /// The same, and sorts the rows of each group by some columns.
    pub(in crate::canvas) fn categorize_by(
        &mut self,
        i: usize,
        change: impl FnOnce(&mut Categories),
        by: &[(u32, bool)],
    ) -> Result<(), &'static str> {
        self.ensure_calculated();
        let t = &mut self.tables[i];
        if t.locked {
            return Err(locks::LOCKED);
        }
        if t.pivot.is_some() {
            return Err(PIVOT);
        }
        let mut categories = t.categories.clone();
        change(&mut categories);
        if categories.levels.len() > MOST {
            return Err(FULL);
        }
        if categories.on() && t.merges.iter().any(|area| area.rows() > 1) {
            return Err(MERGED);
        }
        let before = (self.tables.clone(), self.charts.clone());
        let place = (self.active, self.far, self.moves.len(), self.shifts.len());
        let t = &mut self.tables[i];
        let groups = |c: &Categories| {
            let levels = c.levels.iter().map(|level| (level.col, level.every));
            levels.collect::<Vec<_>>()
        };
        if groups(&categories) != groups(&t.categories) {
            // All groups are other ones, so no row has changed its own.
            t.sections = Default::default();
        }
        t.categories = categories;
        let went = match t.categories.on() {
            true => self
                .close_total(i)
                .and_then(|()| self.regroup(i, by).map(|_| ())),
            false => Ok(()),
        };
        if went.is_err() {
            (self.tables, self.charts) = before;
            (self.active, self.far) = (place.0, place.1);
            self.moves.truncate(place.2);
            self.shifts.truncate(place.3);
            self.results.again(&self.tables);
        }
        self.refresh();
        self.leave_rows();
        went
    }

    /// Collapses or expands some of the groups of a table.
    pub(in crate::canvas) fn collapse(
        &mut self,
        i: usize,
        on: bool,
        which: impl Fn(&Group) -> bool,
    ) {
        let t = &mut self.tables[i];
        let sections = t.sections.clone();
        for group in sections.list.iter().filter(|group| which(group)) {
            match on {
                true => t.categories.collapsed.insert(group.path.clone()),
                false => t.categories.collapsed.remove(&group.path),
            };
        }
        self.refresh_filters();
    }

    /// The category that a column is, if it is one.
    pub(in crate::canvas) fn category_of(&self, i: usize, col: u32) -> Option<usize> {
        let mut levels = self.tables[i].categories.levels.iter();
        levels.position(|level| level.col == col)
    }

    /// What a menu calls the column that rows are grouped by.
    pub(in crate::canvas) fn category_title(&self, i: usize, col: u32) -> String {
        let t = &self.tables[i];
        let name = t.field(&self.results, i, col);
        match name == format!("Column {}", crate::engine::col_name(col)) {
            true => name,
            false if name.chars().count() > 40 => {
                format!("“{}…”", name.chars().take(39).collect::<String>())
            }
            false => format!("“{name}”"),
        }
    }
}

impl Canvas {
    pub(super) fn opened_groups(&self, i: usize) -> Opened {
        let p = self.project();
        Opened {
            canvas: p.id,
            table: p.tables[i].id,
            categories: p.tables[i].categories.clone(),
            reshaped: p.reshaped,
        }
    }

    /// Where the table of a menu is, if its categories are still the same.
    pub(super) fn still_grouped(&mut self, was: &Opened, tx: &mut Tx) -> Option<usize> {
        let p = self.project();
        let same = |t: &Table| t.id == was.table && t.categories == was.categories;
        let found = p.tables.iter().position(same);
        let found = found.filter(|_| (p.id, p.reshaped) == (was.canvas, was.reshaped));
        if found.is_none() {
            self.refuse(STALE, tx);
        }
        found
    }

    pub(in crate::canvas) fn category_command_title(&self, id: &str) -> Option<String> {
        let p = self.project();
        let (i, at) = p.active;
        let column = || p.category_title(i, at.col);
        Some(match id {
            _ if !p.cells_selected() => return None,
            "add-category" => format!("Add Category for {}", column()),
            "remove-category" if p.category_of(i, at.col).is_some() => {
                format!("Remove Category for {}", column())
            }
            "categories" if p.tables[i].categories.off => "Turn On Categories".into(),
            _ => return None,
        })
    }

    pub(in crate::canvas) fn category_command_available(&self, id: &str) -> bool {
        let p = self.project();
        let (i, at) = p.active;
        let t = &p.tables[i];
        if !p.cells_selected() || t.pivot.is_some() {
            return false;
        }
        let list = &t.sections.list;
        match id {
            "add-category" => {
                p.active_visible()
                    && t.categories.levels.len() < MOST
                    && p.category_of(i, at.col).is_none()
            }
            "remove-category" => p.active_visible() && p.category_of(i, at.col).is_some(),
            "categories" => !t.categories.levels.is_empty(),
            "collapse-groups" => list.iter().any(|group| !group.collapsed),
            "expand-groups" => list.iter().any(|group| group.collapsed),
            _ => true,
        }
    }

    pub(in crate::canvas) fn category_command(&mut self, id: &str, tx: &mut Tx) {
        let p = self.project();
        let (i, at) = p.active;
        match id {
            "add-category" => self.add_category(i, at.col, tx),
            "remove-category" => {
                if let Some(level) = p.category_of(i, at.col) {
                    self.remove_category(i, level, tx);
                }
            }
            "categories" => self.turn_categories(i, p.tables[i].categories.off, tx),
            "collapse-groups" => self.collapse_groups(i, true, "Collapse All Groups", |_| true, tx),
            "expand-groups" => self.collapse_groups(i, false, "Expand All Groups", |_| true, tx),
            _ => self.show_categories(tx),
        }
    }

    /// Changes the categories of a table as one step.
    pub(super) fn change_categories(
        &mut self,
        i: usize,
        name: &str,
        change: impl FnOnce(&mut Categories),
        tx: &mut Tx,
    ) -> bool {
        self.finish(true, tx);
        self.notice = None;
        let went = self.project_mut().categorize(i, change);
        match went {
            Ok(()) => {
                self.history.name = Some(name.into());
                self.changed();
            }
            Err(message) => self.refuse(message, tx),
        }
        tx.instant();
        went.is_ok()
    }

    pub(super) fn add_category(&mut self, i: usize, col: u32, tx: &mut Tx) {
        self.finish(true, tx);
        let p = self.project();
        if p.category_of(i, col).is_some() {
            return;
        }
        let level = p.usual_level(i, col);
        let add = |c: &mut Categories| {
            c.off = false;
            c.levels.push(level);
        };
        if self.change_categories(i, "Add Category", add, tx) {
            let p = self.project();
            let groups = p.tables[i].sections.list.iter();
            let groups = groups.filter(|group| group.count > 0).count();
            let title = p.category_title(i, col);
            tx.announce(
                format!("Grouped by {title}, {}.", count(groups, "group")),
                LiveRegion::Polite,
            );
        }
    }

    pub(super) fn remove_category(&mut self, i: usize, level: usize, tx: &mut Tx) {
        self.change_categories(i, "Remove Category", |c| c.remove(level), tx);
    }

    pub(super) fn turn_categories(&mut self, i: usize, on: bool, tx: &mut Tx) {
        let name = match on {
            true => "Turn On Categories",
            false => "Turn Off Categories",
        };
        self.change_categories(i, name, |c| c.off = !on, tx);
    }

    pub(super) fn collapse_groups(
        &mut self,
        i: usize,
        on: bool,
        name: &str,
        which: impl Fn(&Group) -> bool,
        tx: &mut Tx,
    ) {
        if self.refuse_locked(self.project().tables[i].locked, tx) {
            return;
        }
        self.finish(true, tx);
        self.notice = None;
        self.project_mut().collapse(i, on, which);
        self.history.name = Some(name.into());
        self.changed();
        tx.instant();
    }

    /// Collapses the group of a summary row, or expands it. `all` does that to its whole level.
    pub(super) fn toggle_group(&mut self, i: usize, n: usize, all: bool, tx: &mut Tx) {
        let group = self.project().tables[i].sections.list.get(n);
        if let Some(on) = group.map(|group| !group.collapsed) {
            self.set_group(i, n, on, all, tx);
        }
    }

    pub(super) fn set_group(&mut self, i: usize, n: usize, on: bool, all: bool, tx: &mut Tx) {
        let Some(group) = self.project().tables[i].sections.list.get(n) else {
            return;
        };
        let (level, path) = (group.level, group.path.clone());
        let name = match (on, all) {
            (true, false) => "Collapse Group",
            (false, false) => "Expand Group",
            (true, true) => "Collapse Groups",
            (false, true) => "Expand Groups",
        };
        let which = |g: &Group| {
            if all {
                g.level == level
            } else {
                g.path == path
            }
        };
        self.collapse_groups(i, on, name, which, tx);
    }

    /// Chooses what the summary rows of a level show below a column.
    pub(super) fn summarize(
        &mut self,
        i: usize,
        level: usize,
        col: u32,
        show: Option<Show>,
        tx: &mut Tx,
    ) {
        if self.refuse_locked(self.project().tables[i].locked, tx) {
            return;
        }
        self.finish(true, tx);
        let p = self.project_mut();
        let Some(level) = p.tables[i].categories.levels.get_mut(level) else {
            return;
        };
        match show {
            Some(show) => level.sums.insert(col, show),
            None => level.sums.remove(&col),
        };
        p.refresh_sections();
        self.history.name = Some("Change Summary".into());
        self.changed();
        tx.instant();
    }

    /// Opens the inspector where categories are.
    fn show_categories(&mut self, tx: &mut Tx) {
        self.finish(true, tx);
        (self.inspector, self.organizing) = (true, true);
        self.changed();
        tx.scroll_into_view("category-add");
        tx.instant();
    }
}
