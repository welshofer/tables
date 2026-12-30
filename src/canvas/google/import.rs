//! A Google file becomes a separate canvas. Decode and validate every tab
//! before changing the workspace or publishing a new local baseline.

use super::pivots::{self, Found};
use super::{
    Auto, Baseline, Link, MAX_COLS, Snapshot, Spreadsheet, Tab, agree, formula, grid, names,
};
use crate::canvas::{Canvas, Project, Table, places::Places};
use crate::engine::{Cell, Pos, Sheet};
use rune::Tx;
use serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};

type Result<T> = std::result::Result<T, &'static str>;
const INVALID: &str = "Google returned incomplete spreadsheet data. Try importing again.";

pub(super) struct Import {
    pub file: Spreadsheet,
    pub(super) account_id: String,
    pub(super) tabs: Vec<Tab>,
    pub(super) notes: Vec<grid::Notes>,
    pub(super) pivots: Vec<Found>,
    /// When Google's answer was here.
    pub(super) read_ms: u64,
    /// The order that tabs were given right before this.
    pub(super) turned: Vec<(i32, Places)>,
}

pub(super) fn now_ms() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.unwrap_or_default().as_millis() as u64
}

pub(super) fn table(tab: Tab, notes: &grid::Notes, index: usize) -> Table {
    let mut sheet = Sheet::default();
    for (c, w) in tab.widths {
        sheet.set_width(c, w);
    }
    for (c, r, input, style) in tab.cells {
        let input = input.into();
        let note = None;
        sheet.put(Pos::new(c, r), Cell { input, style, note });
    }
    for (c, r, note) in tab.notes {
        sheet.set_note(Pos::new(c, r), Some(&note));
    }
    let mut t = Table::new(&tab.name, sheet);
    t.id = tab.id;
    t.sheet_id = tab.sheet_id;
    t.cols = tab.cols;
    t.rows = tab.rows;
    t.tint = Table::tint_for(index);
    t.freeze_col = tab.freeze_col;
    t.freeze_row = tab.freeze_row;
    t.places = tab.places;
    t.rules = tab.rules;
    [t.hidden_rows, t.hidden_cols] = notes.hidden.clone();
    t.keep_some();
    t
}

pub(super) fn unique(title: &str, taken: impl Fn(&str) -> bool) -> String {
    let title = title.trim().replace(['\n', '\r'], " ");
    if !taken(&title) {
        return title;
    }
    (2..)
        .map(|i| format!("{title} ({i})"))
        .find(|s| !taken(s))
        .unwrap()
}

impl Import {
    pub(super) fn read(file: Spreadsheet, account_id: String, sheets: &[Value]) -> Result<Self> {
        if sheets.is_empty()
            || sheets.len() != file.tabs.len()
            || sheets.len() != file.sheet_ids.len()
        {
            return Err(INVALID);
        }
        if sheets.len() > MAX_COLS as usize {
            return Err("This spreadsheet has too many tabs for one canvas.");
        }
        let mut titles: Vec<(String, String)> = Vec::new();
        for title in &file.tabs {
            let local = unique(title, |s| titles.iter().any(|(_, t)| names::same(t, s)));
            titles.push((title.clone(), local));
        }
        let mut tabs = sheets
            .iter()
            .map(|s| grid::read(s, &titles))
            .collect::<Result<Vec<_>>>()?;
        formula::include_references(&mut tabs);
        let mut free = MAX_COLS;
        for (tab, &id) in tabs.iter().zip(&file.sheet_ids) {
            if tab.cols > free {
                return Err("This spreadsheet exceeds the 702-column limit across all tabs.");
            }
            if tab.sheet_id != Some(id) || !tab.valid_grid(free) {
                return Err(INVALID);
            }
            free -= tab.cols;
        }
        let notes = sheets.iter().zip(&tabs).map(|(s, tab)| grid::notes(s, tab));
        let mut notes: Vec<_> = notes.collect();
        agree::agree(&mut tabs, &mut notes);
        let pivots = sheets.iter().zip(&file.sheet_ids);
        let pivots = pivots.flat_map(|(sheet, &id)| pivots::find(sheet, id));
        Ok(Self {
            pivots: pivots.collect(),
            file,
            account_id,
            tabs,
            notes,
            read_ms: now_ms(),
            turned: vec![],
        })
    }

    /// All that Google has on a canvas of its own.
    pub(super) fn canvas(&self) -> Project {
        let tabs = self.tabs.iter().cloned().zip(&self.notes).enumerate();
        let tables = tabs.map(|(i, (tab, notes))| table(tab, notes, i)).collect();
        Project::new(self.file.name.clone(), tables)
    }

    fn project(self, name: String) -> Result<Project> {
        let finer: Vec<_> = self
            .tabs
            .iter()
            .map(|t| (t.sheet_id, t.finer.clone()))
            .collect();
        let tabs = self.tabs.into_iter().zip(&self.notes).enumerate();
        let tables = tabs.map(|(i, (tab, notes))| table(tab, notes, i)).collect();
        let mut project = Project::new(name, tables);
        let mut snapshot = Snapshot::capture(&project);
        for tab in &mut snapshot.tables {
            // Only Google knows its colors exactly.
            let there = finer.iter().find(|(id, _)| *id == tab.sheet_id);
            tab.finer = there.map(|(_, finer)| finer.clone()).unwrap_or_default();
        }
        let link = Link {
            spreadsheet_id: self.file.id,
            account_id: self.account_id,
            last_seen_version: Some(self.file.version),
            baseline: Some(Baseline {
                version: self.file.version,
                synced_at_ms: now_ms(),
                snapshot,
            }),
            live: Auto::Off,
            adding: vec![],
            twins: vec![],
            undone: 0,
            turning: vec![],
        };
        if !link.valid_for(project.id) {
            return Err(INVALID);
        }
        project.google = Some(link);
        Ok(project)
    }
}

impl Canvas {
    pub(super) fn google_existing(&self, id: &str) -> Result<Option<usize>> {
        let linked = |p: &Project| p.google.as_ref().is_some_and(|g| g.spreadsheet_id == id);
        if self.deleted.iter().any(linked) {
            return Err("This spreadsheet is in Recently Deleted. Recover its canvas to open it.");
        }
        Ok(self.projects.iter().position(linked))
    }

    pub(super) fn google_show(&mut self, index: usize, tx: &mut Tx) {
        self.google.open = false;
        self.google.error = None;
        self.search.clear();
        self.switch_project(index, tx);
        self.sidebar = true;
        tx.scroll_key_to(format!("project-{index}"), 0.0);
    }

    pub(super) fn google_import(&mut self, mut import: Import, tx: &mut Tx) -> Result<()> {
        // Undoing what the script did would take the canvas along.
        if self.history.grouped() {
            return Err("A script is running. Open the spreadsheet again when it is done.");
        }
        // Check again on the UI thread. A repeat selection must never reset
        // local changes, even when the Drive version has advanced.
        if let Some(index) = self.google_existing(&import.file.id)? {
            self.google_show(index, tx);
            return Ok(());
        }
        let name = unique(&import.file.name, |s| {
            self.projects.iter().any(|p| names::same(&p.name, s))
        });
        let pivots = std::mem::take(&mut import.pivots);
        let mut project = import.project(name)?;
        let news = project.google_pivots(&pivots, || None);
        self.finish(true, tx);
        self.projects.push(project);
        self.google_show(self.projects.len() - 1, tx);
        if self.project().tables.len() > 1 {
            self.gather(tx);
        } else {
            self.reset_layout();
        }
        if let Some(news) = news.message() {
            self.say(news, tx);
        }
        Ok(())
    }
}
