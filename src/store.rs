//! The tables a person keeps, saved as they work: a preferences file natively, `localStorage` in
//! a browser.

#[cfg(not(target_arch = "wasm32"))]
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use rune::prefs::Prefs;
use serde::{Deserialize, Serialize};

use crate::engine::{Cell, Pos, Sheet, Style, Tint};
#[cfg(not(target_arch = "wasm32"))]
use crate::sync::Synced;

pub struct Doc {
    pub id: String,
    pub title: String,
    /// Milliseconds since 1970, UTC.
    pub modified: i64,
    pub sheet: Sheet,
    pub preview: std::cell::OnceCell<String>,
    pub undo: Vec<(Sheet, Selection)>,
    pub redo: Vec<(Sheet, Selection)>,
    pub sel: Selection,
    /// Session-only. The scroll callback updates its own document, even across a switch.
    pub scroll: std::rc::Rc<std::cell::Cell<[f32; 2]>>,
    #[cfg(target_os = "macos")]
    pub google: Option<crate::google::Link>,
}

/// The active cell, and the opposite corner of the rectangle selected from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub active: Pos,
    pub far: Pos,
}

impl Selection {
    pub const fn cell(p: Pos) -> Self {
        Self { active: p, far: p }
    }

    pub fn rect(&self) -> crate::engine::Rect {
        crate::engine::Rect::new(self.active, self.far)
    }
}

impl Doc {
    pub fn new(id: String, title: String, modified: i64, sheet: Sheet) -> Self {
        Self {
            id,
            title,
            modified,
            sheet,
            preview: Default::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            sel: Selection::cell(Pos::new(0, 0)),
            scroll: Default::default(),
            #[cfg(target_os = "macos")]
            google: None,
        }
    }

    /// Selects as much of `sel` as is on the sheet.
    pub fn select(&mut self, sel: Selection) {
        let (cols, rows) = (self.sheet.cols(), self.sheet.rows());
        let clamp = |p: Pos| Pos::new(p.col.min(cols - 1), p.row.min(rows - 1));
        self.sel = Selection {
            active: clamp(sel.active),
            far: clamp(sel.far),
        };
    }
}

/// A table as written to disk.
#[derive(Clone, Serialize, Deserialize)]
pub struct Saved {
    pub title: String,
    pub modified: i64,
    #[serde(flatten)]
    data: SheetData,
}

/// The same sparse sheet format is used by standalone documents and canvas tables.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct SheetData {
    pub(crate) header: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bands: Option<Tint>,
    pub(crate) widths: Vec<(u32, f32)>,
    pub(crate) cells: Vec<(u32, u32, String, Style)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) notes: Vec<(u32, u32, String)>,
}

impl Saved {
    pub fn of(doc: &Doc) -> Self {
        Self {
            title: doc.title.clone(),
            modified: doc.modified,
            data: SheetData::of(&doc.sheet),
        }
    }

    pub fn parse(json: &str) -> Option<Self> {
        serde_json::from_str(json).ok()
    }

    pub fn json(&self) -> String {
        serde_json::to_string(self).expect("a table has no maps with odd keys")
    }

    pub fn sheet(self) -> Sheet {
        self.data.sheet()
    }
}

impl SheetData {
    pub(crate) fn of(sheet: &Sheet) -> Self {
        Self {
            header: sheet.header,
            bands: sheet.bands,
            widths: sheet.widths().iter().map(|(c, w)| (*c, *w)).collect(),
            cells: sheet
                .cells()
                .iter()
                .filter(|(_, c)| !c.input.is_empty() || c.style != Style::default())
                .map(|(p, c)| (p.col, p.row, c.input.to_string(), c.style))
                .collect(),
            notes: sheet
                .cells()
                .iter()
                .filter_map(|(p, c)| Some((p.col, p.row, c.note.as_ref()?.to_string())))
                .collect(),
        }
    }

    pub(crate) fn sheet(self) -> Sheet {
        let mut sheet = Sheet::default();
        sheet.header = self.header;
        sheet.bands = self.bands;
        for (col, w) in self.widths {
            sheet.set_width(col, w);
        }
        for (col, row, input, style) in self.cells {
            sheet.put(
                Pos::new(col, row),
                Cell {
                    input: input.into(),
                    style,
                    note: None,
                },
            );
        }
        for (col, row, note) in self.notes {
            sheet.set_note(Pos::new(col, row), Some(&note));
        }
        sheet
    }
}

const IDS: &str = "tables";

#[derive(Serialize, Deserialize)]
pub struct Workspace {
    pub table: String,
    pub sidebar: bool,
    pub zoom: u16,
}

impl Workspace {
    pub fn load(prefs: &Prefs) -> Option<Self> {
        let data: String = prefs.get("workspace")?;
        match serde_json::from_str::<Self>(&data) {
            Ok(view) if matches!(view.zoom, 80 | 90 | 100 | 110 | 120) => Some(view),
            _ => {
                eprintln!("Tables couldn’t restore the previous window settings.");
                None
            }
        }
    }

    pub fn save(&self, prefs: &mut Prefs) {
        let data = serde_json::to_string(self).expect("window settings contain only simple values");
        if let Err(e) = prefs.set("workspace", &data) {
            eprintln!("Tables couldn’t save the window settings: {e}");
        }
    }
}

#[test]
fn standalone_documents_keep_their_original_json_format() {
    let json = r#"{"title":"Sales","modified":42,"header":true,"widths":[[1,148.0]],"cells":[[0,0,"Hello",{"italic":true}],[1,0,"=B2",{}]]}"#;
    let saved = Saved::parse(json).unwrap();
    let doc = Doc::new(
        "id".into(),
        saved.title.clone(),
        saved.modified,
        saved.sheet(),
    );
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(json).unwrap(),
        serde_json::to_value(Saved::of(&doc)).unwrap()
    );
}

fn key(id: &str) -> String {
    format!("table.{id}")
}

pub fn load(prefs: &Prefs) -> Option<Vec<Doc>> {
    let ids: String = prefs.get(IDS)?;
    let docs = ids.split_whitespace().filter_map(|id| {
        let saved = Saved::parse(&prefs.get::<String>(&key(id))?)?;
        let (title, modified) = (saved.title.clone(), saved.modified);
        Some(Doc::new(id.into(), title, modified, saved.sheet()))
    });
    Some(docs.collect())
}

pub fn save(prefs: &mut Prefs, doc: &Doc) -> bool {
    prefs.set(&key(&doc.id), &Saved::of(doc).json()).is_ok()
}

/// Every table as written, by id.
#[cfg(not(target_arch = "wasm32"))]
pub fn raw(prefs: &Prefs) -> BTreeMap<String, String> {
    let ids: String = prefs.get(IDS).unwrap_or_default();
    ids.split_whitespace()
        .filter_map(|id| Some((id.to_string(), prefs.get(&key(id))?)))
        .collect()
}

#[cfg(not(target_arch = "wasm32"))]
const FOLDER: &str = "folder";
#[cfg(not(target_arch = "wasm32"))]
const SYNCED: &str = "synced";

/// The folder tables are kept in step with, and what was last agreed with it.
#[cfg(not(target_arch = "wasm32"))]
pub fn load_link(prefs: &Prefs) -> (Option<PathBuf>, Synced) {
    let synced = prefs.get::<String>(SYNCED);
    (
        prefs.get::<String>(FOLDER).map(PathBuf::from),
        (synced.and_then(|s| serde_json::from_str(&s).ok())).unwrap_or_default(),
    )
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save_link(prefs: &mut Prefs, dir: Option<&Path>, synced: &Synced) {
    let Some(dir) = dir else {
        prefs.remove(FOLDER).ok();
        prefs.remove(SYNCED).ok();
        return;
    };
    let synced = serde_json::to_string(synced).unwrap_or_default();
    prefs.set(SYNCED, &synced).ok();
    prefs.set(FOLDER, &dir.to_string_lossy().into_owned()).ok();
}

pub fn save_ids(prefs: &mut Prefs, docs: &[Doc]) -> bool {
    let ids: Vec<&str> = docs.iter().map(|d| d.id.as_str()).collect();
    prefs.set(IDS, &ids.join(" ")).is_ok()
}

pub fn remove(prefs: &mut Prefs, id: &str) -> bool {
    prefs.remove(&key(id)).is_ok()
}

/// A deleted table, kept for a while in case it's wanted back.
pub struct Deleted {
    pub doc: Doc,
    /// When it was deleted, in milliseconds since 1970.
    pub at: i64,
}

/// The deleted tables, which keep their saved copies under the same keys as the others.
const DELETED: &str = "deleted";
/// How long a deleted table is kept.
pub const KEEP_MS: i64 = 30 * 86_400_000;

/// The deleted tables, newest first. Ones kept their full time are deleted for good.
pub fn load_deleted(prefs: &mut Prefs, now: i64) -> Vec<Deleted> {
    let list: String = prefs.get(DELETED).unwrap_or_default();
    let live: String = prefs.get(IDS).unwrap_or_default();
    let mut kept = Vec::new();
    for item in list.split_whitespace() {
        let Some((id, at)) = item.split_once(':') else {
            continue;
        };
        // One that came back from elsewhere is in the list again.
        if live.split_whitespace().any(|l| l == id) {
            continue;
        }
        let at = at.parse().unwrap_or(now);
        let saved = prefs.get::<String>(&key(id)).and_then(|s| Saved::parse(&s));
        match saved {
            Some(saved) if now - at < KEEP_MS => {
                let (title, modified) = (saved.title.clone(), saved.modified);
                let doc = Doc::new(id.into(), title, modified, saved.sheet());
                kept.push(Deleted { doc, at });
            }
            _ => drop(remove(prefs, id)),
        }
    }
    save_deleted(prefs, &kept);
    kept
}

pub fn save_deleted(prefs: &mut Prefs, deleted: &[Deleted]) -> bool {
    let list: Vec<String> = (deleted.iter())
        .map(|d| format!("{}:{}", d.doc.id, d.at))
        .collect();
    prefs.set(DELETED, &list.join(" ")).is_ok()
}
