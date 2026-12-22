//! One atomic snapshot per workspace. Tables on a canvas can depend on each
//! other, so a rename and the formulas that follow it must land together.

use super::layout::{MAX_TABLE_COLS, MAX_TABLE_ROWS};
use super::{Canvas, Project, Table, names};
use crate::engine::{Pos, Tint, refs::MAX_COLS};
use crate::store::SheetData;
use rune::{Live, MessageButton, MessageDialog, QuitResponse, Tx};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, Error, ErrorKind, Write};
use std::path::{Path, PathBuf};

const VERSION: u32 = 1;
const SAVE_AFTER: f64 = 0.4;
const RETRY_AFTER: f64 = 3.0;

#[derive(Serialize, Deserialize)]
struct Workspace {
    version: u32,
    window: (f32, f32),
    sidebar: bool,
    inspector: bool,
    current: usize,
    projects: Vec<SavedProject>,
    deleted: Vec<SavedProject>,
}

#[derive(Serialize, Deserialize)]
struct SavedProject {
    name: String,
    tables: Vec<SavedTable>,
    order: Vec<usize>,
    pan: [f32; 2],
    active: (usize, u32, u32),
    far: Option<(u32, u32)>,
    selected: Vec<usize>,
}

#[derive(Serialize, Deserialize)]
struct SavedTable {
    name: String,
    sheet: SheetData,
    cols: u32,
    rows: u32,
    position: [f32; 2],
    tint: Tint,
    banded: bool,
    gridlines: bool,
}

impl From<&Project> for SavedProject {
    fn from(p: &Project) -> Self {
        let tables = p
            .tables
            .iter()
            .map(|t| SavedTable {
                name: t.name.clone(),
                sheet: SheetData::of(&t.sheet),
                cols: t.cols,
                rows: t.rows,
                position: t.position.get(),
                tint: t.tint,
                banded: t.banded,
                gridlines: t.gridlines,
            })
            .collect();
        let (i, cell) = p.active;
        Self {
            name: p.name.clone(),
            tables,
            order: p.order.clone(),
            pan: p.pan.get(),
            active: (i, cell.col, cell.row),
            far: p.far.map(|pos| (pos.col, pos.row)),
            selected: p.selected.clone(),
        }
    }
}

fn invalid(reason: &str) -> Error {
    Error::new(ErrorKind::InvalidData, reason)
}

impl SavedProject {
    fn restore(self) -> io::Result<Project> {
        let len = self.tables.len();
        let (i, col, row) = self.active;
        if self.name.trim().is_empty()
            || len > MAX_COLS as usize
            || i >= len
            || self.order.len() != len
            || !self.pan.into_iter().all(f32::is_finite)
        {
            return Err(invalid("Invalid canvas or table selection."));
        }
        for indices in [&self.order, &self.selected] {
            let mut seen = vec![false; len];
            for &index in indices {
                if index >= len || seen[index] {
                    return Err(invalid("Invalid table order or selection."));
                }
                seen[index] = true;
            }
        }
        let mut tables: Vec<Table> = Vec::with_capacity(len);
        let mut free = MAX_COLS;
        for t in self.tables {
            if !(1..=MAX_TABLE_COLS.min(free)).contains(&t.cols)
                || !(1..=MAX_TABLE_ROWS).contains(&t.rows)
                || t.name.trim().is_empty()
                || tables.iter().any(|other| names::same(&other.name, &t.name))
                || !t.position.into_iter().all(f32::is_finite)
                || t.sheet
                    .cells
                    .iter()
                    .any(|(c, r, _, _)| *c >= t.cols || *r >= t.rows)
                || t.sheet
                    .widths
                    .iter()
                    .any(|(c, w)| *c >= MAX_COLS || !w.is_finite())
            {
                return Err(invalid(
                    "Invalid table name, dimensions or cell coordinates.",
                ));
            }
            free -= t.cols;
            tables.push(Table {
                name: t.name,
                sheet: t.sheet.sheet(),
                cols: t.cols,
                rows: t.rows,
                position: Live::new(t.position),
                tint: t.tint,
                banded: t.banded,
                gridlines: t.gridlines,
            });
        }
        // Rebuild calculation bands from raw inputs only after every table is present.
        let mut p = Project::new(self.name, tables);
        p.order = self.order;
        p.pan_to(self.pan);
        p.active = (i, p.tables[i].clamp(Pos::new(col, row)));
        p.far = self.far.map(|(c, r)| p.tables[i].clamp(Pos::new(c, r)));
        p.selected = self.selected;
        Ok(p)
    }
}

impl Workspace {
    fn capture(s: &Canvas) -> Self {
        let mut snapshot = Self {
            version: VERSION,
            window: s.window,
            sidebar: s.sidebar,
            inspector: s.inspector,
            current: s.current,
            projects: s.projects.iter().map(SavedProject::from).collect(),
            deleted: s.deleted.iter().map(SavedProject::from).collect(),
        };
        // A quit can arrive while a shrink preview still keeps out-of-bounds
        // blank styles for Escape. Only store cells inside the visible grid.
        if let Some(i) = s.resizing {
            let t = &mut snapshot.projects[s.current].tables[i];
            t.sheet
                .cells
                .retain(|(c, r, _, _)| *c < t.cols && *r < t.rows);
        }
        snapshot
    }

    fn restore(self) -> io::Result<Canvas> {
        if self.version != VERSION {
            return Err(invalid(
                "This version of Tables can’t read the saved canvas format.",
            ));
        }
        if self.current >= self.projects.len()
            || !(1.0..=65536.0).contains(&self.window.0)
            || !(1.0..=65536.0).contains(&self.window.1)
        {
            return Err(invalid("Invalid workspace or window dimensions."));
        }
        let restore = |projects: Vec<SavedProject>| {
            projects
                .into_iter()
                .map(SavedProject::restore)
                .collect::<io::Result<Vec<_>>>()
        };
        let mut s = Canvas::with_projects(restore(self.projects)?);
        s.deleted = restore(self.deleted)?;
        s.current = self.current;
        s.sidebar = self.sidebar;
        s.inspector = self.inspector;
        s.window = self.window;
        s.initial_layout = false;
        Ok(s)
    }
}

pub(super) struct Autosave {
    path: PathBuf,
    // Lock a separate file. Replacing the workspace changes its inode.
    _lock: File,
    dirty: bool,
    deadline: Option<f64>,
    error: Option<String>,
}

fn replace(path: &Path, workspace: &Workspace) -> io::Result<()> {
    let bytes = serde_json::to_vec(workspace)?;
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = File::create_new(&temp)?;
    let write = || -> io::Result<()> {
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)
    };
    let result = write();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

impl Canvas {
    pub(super) fn launch() -> io::Result<Self> {
        let dirs = rune::dirs::AppDirs::new(crate::app::APP_ID)
            .ok_or_else(|| Error::other("Couldn’t locate your application data directory."))?;
        let path = dirs.data().join("canvases.json");
        Self::open(path.clone())
            .map_err(|e| Error::new(e.kind(), format!("{}\n{}", path.display(), e)))
    }

    pub(super) fn open(path: PathBuf) -> io::Result<Self> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let lock = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.with_extension("lock"))?;
        lock.try_lock().map_err(|e| match e {
            fs::TryLockError::WouldBlock => {
                Error::other("Your canvases are already open in another window.")
            }
            fs::TryLockError::Error(err) => err,
        })?;
        // Only a missing workspace starts the sample. Never replace unreadable user data.
        let mut s = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice::<Workspace>(&bytes)?.restore()?,
            Err(err) if err.kind() == ErrorKind::NotFound => Self::new(),
            Err(err) => return Err(err),
        };
        s.storage = Some(Autosave {
            path,
            _lock: lock,
            dirty: s.initial_layout,
            deadline: None,
            error: None,
        });
        Ok(s)
    }

    pub(super) fn changed(&mut self) {
        if let Some(store) = &mut self.storage {
            store.dirty = true;
            store.deadline = None;
        }
    }

    pub(super) fn poll(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let Some(store) = &mut self.storage else {
            return false;
        };
        if !store.dirty || self.resizing.is_some() || !self.drag_origins.is_empty() {
            return false;
        }
        let due = *store.deadline.get_or_insert(clock + SAVE_AFTER);
        if clock < due {
            tx.wake_at(due);
            return false;
        }
        self.flush_canvas(tx);
        true
    }

    fn flush_canvas(&mut self, tx: &mut Tx) {
        let Some(store) = self.storage.as_ref().filter(|s| s.dirty) else {
            return;
        };
        let result = replace(&store.path, &Workspace::capture(self));
        let store = self.storage.as_mut().unwrap();
        match result {
            Ok(()) => {
                store.dirty = false;
                store.error = None;
                store.deadline = None;
            }
            Err(err) => {
                let due = tx.clock() + RETRY_AFTER;
                store.error = Some(err.to_string());
                store.deadline = Some(due);
                tx.wake_at(due);
            }
        }
    }

    pub(super) fn save_status(&self) -> (&'static str, String, bool) {
        let Some(store) = &self.storage else {
            return (
                "Temporary preview",
                "This preview doesn’t save changes.".into(),
                false,
            );
        };
        if let Some(err) = &store.error {
            return ("Save failed · Retrying", err.clone(), true);
        }
        let status = if self.editing.is_some() || self.renaming.is_some() {
            "Editing"
        } else if store.dirty {
            "Saving…"
        } else {
            "Saved"
        };
        (status, store.path.display().to_string(), false)
    }

    pub(super) fn leave(&mut self, tx: &mut Tx) {
        self.end_rename(true);
        self.finish(true, tx);
        self.flush_canvas(tx);
    }

    pub(super) fn confirm_quit(&mut self, tx: &mut Tx) -> QuitResponse {
        self.leave(tx);
        if let Some(err) = self.storage.as_ref().and_then(|s| s.error.as_deref()) {
            let answer = MessageDialog::new("Your latest canvas changes couldn’t be saved.")
                .detail(err)
                .button(MessageButton::cancel("Keep Editing"))
                .button(MessageButton::destructive("Quit Without Saving"))
                .try_show();
            if answer.clicked() != Some(1) {
                return QuitResponse::Defer;
            }
            self.storage = None;
        }
        QuitResponse::Quit
    }
}
