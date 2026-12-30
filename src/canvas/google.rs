//! Local state for one spreadsheet per canvas. Only a verified exchange can
//! advance the baseline. Ordinary saves must keep it intact, even offline.

use super::layout::{MAX_TABLE_COLS, MAX_TABLE_ROWS};
use super::{Project, names, places::Places};
use crate::engine::{
    Style,
    refs::MAX_COLS,
    sheet::{DEFAULT_COL_WIDTH, column_width},
};
use crate::store::SheetData;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use uuid::Uuid;

#[cfg(target_os = "macos")]
mod account;
#[cfg(target_os = "macos")]
mod adding;
#[cfg(target_os = "macos")]
mod agree;
#[cfg(target_os = "macos")]
mod api;
#[cfg(target_os = "macos")]
mod formula;
#[cfg(target_os = "macos")]
mod grid;
#[cfg(target_os = "macos")]
mod import;
#[cfg(target_os = "macos")]
mod live;
#[cfg(target_os = "macos")]
mod looks;
#[cfg(target_os = "macos")]
mod merge;
#[cfg(target_os = "macos")]
mod oauth;
#[cfg(target_os = "macos")]
mod order;
#[cfg(target_os = "macos")]
pub(super) mod panel;
#[cfg(target_os = "macos")]
mod pivots;
#[cfg(target_os = "macos")]
mod review;
#[cfg(target_os = "macos")]
mod send;

#[cfg(target_os = "macos")]
pub(super) use account::{Action, Client, File, Spreadsheet, State};
#[cfg(target_os = "macos")]
pub(super) use grid::nearest;
#[cfg(target_os = "macos")]
pub(super) use pivots::notes as pivot_notes;
#[cfg(target_os = "macos")]
const SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
#[cfg(target_os = "macos")]
const MIME: &str = "application/vnd.google-apps.spreadsheet";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Link {
    pub spreadsheet_id: String,
    // A reference to the account, never an OAuth credential.
    pub account_id: String,
    pub last_seen_version: Option<u64>,
    pub baseline: Option<Baseline>,
    #[serde(default, skip_serializing_if = "Auto::is_off")]
    pub live: Auto,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub adding: Vec<Adding>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub twins: Vec<Twin>,
    /// How many updates from Google were undone here. Sending waits until they are redone.
    #[serde(skip)]
    pub undone: usize,
    /// The order of rows and columns that was sent last for each tab, as Google’s answer may
    /// never arrive.
    #[serde(skip)]
    pub turning: Vec<(i32, Places)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::canvas) enum Auto {
    #[default]
    Off,
    /// Takes what is new in Google.
    Updates,
    /// Sends edits, too.
    Both,
    /// As `Both`, but a cell was changed on both sides. Nothing is sent until someone chose.
    Paused,
}

impl Auto {
    pub(super) fn is_off(&self) -> bool {
        *self == Self::Off
    }
}

/// A table on its way to Google as it was sent, with the number of its new tab. Until Google
/// shows the tab, nobody knows whether it is there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Adding {
    pub tab: Tab,
    /// The request hasn't ended yet. After a restart it has.
    #[serde(skip)]
    pub sending: bool,
    /// When an update first missed the tab after that.
    #[serde(default)]
    pub missed_ms: Option<u64>,
}

/// A pivot table of the spreadsheet, and the one that shows the same here.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Twin {
    /// Its tab there, and the column and row where it begins.
    pub tab: i32,
    pub at: (u32, u32),
    /// Google’s description of it, to see when it is another one.
    pub known: serde_json::Value,
    /// The table here, also if someone deleted or changed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub here: Option<Uuid>,
    /// What Google has now never came to this table, which was deleted or changed by then.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub missed: bool,
    /// Why there can’t be one that shows the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Baseline {
    pub version: u64,
    pub synced_at_ms: u64,
    pub snapshot: Snapshot,
}

/// A comparable, owned copy of the shared content. Keep the original formula
/// and literal inputs with their styles, independent of recalculation and UI.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Snapshot {
    pub id: Uuid,
    pub name: String,
    pub tables: Vec<Tab>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Tab {
    pub id: Uuid,
    pub sheet_id: Option<i32>,
    pub name: String,
    pub cols: u32,
    pub rows: u32,
    pub freeze_row: bool,
    pub freeze_col: bool,
    pub widths: Vec<(u32, f32)>,
    pub cells: Vec<(u32, u32, String, Style)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<super::rules::Rule>,
    /// By column and row, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<(u32, u32, String)>,
    #[serde(default, skip_serializing_if = "Finer::is_unknown")]
    pub finer: Finer,
    /// Which rows and columns of the table here these are about.
    #[serde(default, skip_serializing_if = "Places::is_usual")]
    pub places: Places,
}

/// The exact fill, text color, size and wrapping of cells in Google, which has more of them.
/// Two that are one here are still two there. It makes no difference between two copies.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct Finer(pub Option<Vec<(u32, u32, [Option<u32>; 4])>>);

impl PartialEq for Finer {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Finer {
    fn is_unknown(&self) -> bool {
        self.0.is_none()
    }
}

impl Snapshot {
    pub(super) fn capture(project: &Project) -> Self {
        let mut tables = Vec::with_capacity(project.tables.len());
        for (i, t) in project.tables.iter().enumerate() {
            let mut sheet = SheetData::of(&t.sheet);
            // A shrink can leave remembered widths and preview-only styles.
            sheet
                .widths
                .retain(|&(c, w)| c < t.cols && w != DEFAULT_COL_WIDTH);
            sheet
                .cells
                .retain(|(c, r, _, _)| *c < t.cols && *r < t.rows);
            sheet.notes.retain(|(c, r, _)| *c < t.cols && *r < t.rows);
            for (col, row, _, style) in &mut sheet.cells {
                if style.format == crate::engine::Format::Auto && style.decimals.is_some() {
                    let format = project
                        .results
                        .format(i, crate::engine::Pos::new(*col, *row));
                    if super::formats::fractional(format) || super::formats::scientific(format) {
                        style.format = format;
                        if super::formats::fractional(format) {
                            style.decimals = None;
                        }
                    }
                }
            }
            tables.push(Tab {
                id: t.id,
                sheet_id: t.sheet_id,
                name: t.name.clone(),
                cols: t.cols,
                rows: t.rows,
                freeze_row: t.freeze_row,
                freeze_col: t.freeze_col,
                widths: sheet.widths,
                cells: sheet.cells,
                rules: t.rules.clone(),
                notes: sheet.notes,
                finer: Finer::default(),
                places: t.places.clone(),
            });
        }
        // Tab order and canvas stacking are independent of content.
        tables.sort_unstable_by_key(|t| t.id);
        Self {
            id: project.id,
            name: project.name.clone(),
            tables,
        }
    }
}

impl Tab {
    // Snapshots are sparse and ordered by (column, row), like SheetData.
    // A styled blank matters, but a blank with the default style vanishes.
    fn valid_grid(&self, free: u32) -> bool {
        (1..=MAX_TABLE_COLS.min(free)).contains(&self.cols)
            && (1..=MAX_TABLE_ROWS).contains(&self.rows)
            && self.widths.is_sorted_by(|a, b| a.0 < b.0)
            && self
                .widths
                .iter()
                .all(|&(c, w)| c < self.cols && w != DEFAULT_COL_WIDTH && w == column_width(w))
            && self.places.is_sound()
            && self.notes.is_sorted_by(|a, b| (a.0, a.1) < (b.0, b.1))
            && self.cells.is_sorted_by(|a, b| (a.0, a.1) < (b.0, b.1))
            && self.cells.iter().all(|(c, r, input, style)| {
                *c < self.cols
                    && *r < self.rows
                    && (!input.is_empty() || *style != Style::default())
            })
    }
}

impl Project {
    /// Whether Google has a pivot table in this table’s tab that begins at or before this column
    /// or row. Nobody knows here how far it goes.
    pub(super) fn google_keeps(&self, i: usize, cols: bool, n: u32) -> bool {
        let mut twins = self.google.iter().flat_map(|link| &link.twins);
        twins.any(|twin| {
            let begins = if cols { twin.at.0 } else { twin.at.1 };
            Some(twin.tab) == self.tables[i].sheet_id && begins <= n
        })
    }
}

impl Link {
    pub(super) fn has_local_changes(&self, project: &Project) -> bool {
        self.baseline.as_ref().is_none_or(|b| {
            let mut here = Snapshot::capture(project);
            // What is worked out here never goes to Google.
            let own = |tab: &Tab| {
                let mut tables = project.tables.iter();
                tables.any(|t| t.id == tab.id && t.pivot.is_some() && t.sheet_id.is_none())
            };
            here.tables.retain(|tab| !own(tab));
            b.snapshot != here
        })
    }

    // A table or tab may be new or deleted. Neither half of an agreed pair
    // can silently become bound to a different partner.
    pub(super) fn matches_table(&self, id: Uuid, sheet_id: Option<i32>) -> bool {
        self.baseline.as_ref().is_none_or(|b| {
            b.snapshot.tables.iter().all(|tab| {
                if tab.id == id {
                    tab.sheet_id == sheet_id
                } else {
                    tab.sheet_id != sheet_id
                }
            })
        })
    }

    /// Check the historical grid against its own bounds. A local rename,
    /// resize or new table can legitimately differ from the last agreement.
    pub(super) fn valid_for(&self, project_id: Uuid) -> bool {
        if [&self.spreadsheet_id, &self.account_id]
            .iter()
            .any(|id| id.is_empty() || id.trim() != id.as_str())
        {
            return false;
        }
        let Some(base) = &self.baseline else {
            return true;
        };
        let s = &base.snapshot;
        if s.id != project_id
            || s.name.trim().is_empty()
            || s.tables.is_empty()
            || self.last_seen_version.is_some_and(|v| v < base.version)
            || !s.tables.is_sorted_by(|a, b| a.id < b.id)
        {
            return false;
        }
        let mut sheets = HashSet::new();
        let mut free = MAX_COLS;
        for (i, t) in s.tables.iter().enumerate() {
            if t.id.is_nil()
                || t.id == project_id
                || !t.sheet_id.is_some_and(|id| id >= 0 && sheets.insert(id))
                || t.name.trim().is_empty()
                || s.tables[..i]
                    .iter()
                    .any(|other| names::same(&other.name, &t.name))
                || !t.valid_grid(free)
            {
                return false;
            }
            free -= t.cols;
        }
        true
    }
}
