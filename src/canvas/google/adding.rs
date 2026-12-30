//! Makes a table that is only here a new tab of its spreadsheet. Someone asks for this each time;
//! automatic sync never does it, and deleting a table here never deletes a tab.

use super::grid::Notes;
use super::import::{self, Import};
use super::merge::{self, Content, Names, cells, meaning};
use super::send::{Change, Outgoing};
use super::{Adding, Finer, MAX_COLS, Snapshot, Tab, formula, looks, names};
use crate::canvas::{Canvas, INITIAL_COLS, Project};
use crate::engine::{Pos, Style, sheet::DEFAULT_COL_WIDTH};
use rune::{MessageButton, MessageDialog, Tx};
use serde_json::{Value, json};
use uuid::Uuid;

/// Google gives up on a request after three minutes. What two updates four minutes apart don't find
/// never came.
const PATIENCE: u64 = 240_000;
/// As large as a new tab is in Google Sheets.
const ROWS: u32 = 1000;
const COLUMNS: u32 = 26;

impl Project {
    /// The active or selected table, if this canvas has a spreadsheet and the table isn't in it.
    pub(in crate::canvas) fn google_addable(&self) -> Option<usize> {
        let base = self.google.as_ref()?.baseline.as_ref()?;
        if self.chart.is_some() || self.selected.len() > 1 {
            return None;
        }
        let i = self.selected.first().copied().unwrap_or(self.active.0);
        let known = |t: &Tab| t.id == self.tables[i].id;
        let new = !base.snapshot.tables.iter().any(known);
        // The cells of a pivot table are worked out here.
        (new && self.tables[i].pivot.is_none()).then_some(i)
    }

    /// Everything in a table, for a tab with this number. The canvas remembers what it sent, so
    /// that it knows its tab again even if Google's answer never arrives.
    pub(super) fn google_new_tab(&mut self, i: usize, sheet: i32) -> Option<Outgoing> {
        let mut out = self.google_outgoing()?;
        let id = self.tables[i].id;
        let here = Snapshot::capture(self).tables;
        let mut tab = here.into_iter().find(|tab| tab.id == id)?;
        tab.sheet_id = Some(sheet);
        // Its formulas are written as if the tab was already there.
        let mut known = out.seen.tables.clone();
        known.push(tab.clone());
        let called = Names::new(&self.tables, &known, &known);
        let mut new = cells(&tab, &called.here);
        for note in &tab.notes {
            new.entry((note.0, note.1)).or_default();
        }
        let written = |at: (u32, u32)| merge::note(&tab, Pos::new(at.0, at.1)).map(str::to_owned);
        let new = new.into_iter().map(|(at, to)| Change {
            tab: sheet,
            at,
            from: Content::default(),
            to,
            note: written(at).map(|note| [None, Some(note)]),
            again: false,
        });
        // The others keep the order they have there until their own edits are sent.
        let turns = std::mem::take(&mut out.turns);
        let turned = |tab: &Tab| turns.iter().any(|turned| turned.is_about(tab));
        // A formula that reads cells another tab may not have yet waits until later, as making
        // room for them would change that tab. Only up to its last cell in use it surely has them,
        // and only if it is still followed here. Where it has another order, they are elsewhere.
        let within = |change: &Change| {
            let formula = meaning(&change.to).0;
            let reads = names::references(&change.to.0).into_iter();
            reads.filter(|_| formula).all(|r| {
                let Some(name) = &r.name else { return true };
                let mut followed = known.iter().filter(|tab| !out.deleted.contains(&tab.id));
                let other = followed.find(|tab| names::same(&tab.name, name));
                let (cols, rows) = formula::extent(&r.reference);
                other.is_some_and(|tab| {
                    let has = |used: fn(&(u32, u32, String, Style)) -> u32, needed| {
                        tab.cells.iter().any(|cell| used(cell) >= needed)
                    };
                    let has_all = has(|cell| cell.0 + 1, cols) && has(|cell| cell.1 + 1, rows);
                    tab.id == id || (!turned(tab) && has_all)
                })
            })
        };
        let new = new.filter_map(|mut c| {
            let fits = c.possible() && within(&c);
            if !fits {
                c.to.clone_from(&c.from);
            }
            (fits || c.note.is_some()).then_some(c)
        });
        out.changes = new.collect();
        // What is sent is what both sides agree on, once Google has it.
        let sent = out.changes.iter().filter(|c| c.to != c.from);
        tab.cells = sent
            .map(|c| (c.at.0, c.at.1, c.to.0.clone(), c.to.1))
            .collect();
        let notes = out.changes.iter().filter_map(|c| {
            let [_, note] = c.note.clone()?;
            Some((c.at.0, c.at.1, note?))
        });
        tab.notes = notes.collect();
        let exact = out
            .changes
            .iter()
            .map(|c| (c.at.0, c.at.1, looks::sent(&c.to.1)));
        tab.finer = Finer(Some(exact.filter(|cell| cell.2 != [None; 4]).collect()));
        tab.rules = vec![];
        out.new = Some(tab.clone());
        self.google.as_mut()?.adding.push(Adding {
            tab,
            sending: true,
            missed_ms: None,
        });
        Some(out)
    }

    /// Links tables with the tabs that were made for them, as they were sent. What changed on
    /// either side since then is an edit like any other.
    pub(super) fn google_adopt(&mut self, import: &Import) -> Vec<String> {
        let mut named = Vec::new();
        let link = self.google.as_mut();
        let Some((adding, base)) = link.and_then(|l| Some((&mut l.adding, l.baseline.as_mut()?)))
        else {
            return named;
        };
        let known = &mut base.snapshot.tables;
        adding.retain_mut(|one| {
            let sent = &one.tab;
            let Some(tab) = import.tabs.iter().find(|t| t.sheet_id == sent.sheet_id) else {
                if one.sending {
                    return true;
                }
                // It may still be on its way.
                let missed = *one.missed_ms.get_or_insert_with(import::now_ms);
                return import.read_ms.saturating_sub(missed) < PATIENCE;
            };
            if !known
                .iter()
                .any(|t| t.id == sent.id || t.sheet_id == sent.sheet_id)
            {
                known.push(sent.clone());
                if let Some(t) = self.tables.iter_mut().find(|t| t.id == sent.id) {
                    t.sheet_id = sent.sheet_id;
                    named.push(tab.name.clone());
                }
            }
            false
        });
        known.sort_unstable_by_key(|tab| tab.id);
        named
    }

    /// The request that makes a tab for this table has ended. The table is as before if Google
    /// refused it or never got it.
    pub(super) fn google_tried(&mut self, table: Uuid, refused: bool) {
        if let Some(link) = &mut self.google {
            link.adding.retain_mut(|one| {
                let this = one.tab.id == table;
                one.sending &= !this;
                !(this && refused)
            });
        }
    }

    /// Whether a table may be on its way to Google, or there already.
    fn google_adding(&self, i: usize) -> bool {
        let mut adding = self.google.iter().flat_map(|link| &link.adding);
        adding.any(|sent| sent.tab.id == self.tables[i].id)
    }
}

impl Canvas {
    pub(in crate::canvas) fn google_add(&mut self, tx: &mut Tx) {
        self.end_rename(true);
        self.finish(true, tx);
        let Some(i) = self.project().google_addable() else {
            return;
        };
        if self.google.busy.is_some() {
            let busy = "Google Sheets is still busy with something else. Try again in a moment.";
            return self.say(busy.into(), tx);
        }
        let name = &self.project().tables[i].name;
        if self.project().google_adding(i) {
            // Sending it again could make a second tab. An update tells what became of the first.
            let said = format!("Google may already have “{name}”. Looking for it first.");
            self.say(said, tx);
            return self.google_update(tx);
        }
        let answer = MessageDialog::new(format!("Add “{name}” to Google Sheets?"))
            .detail("It becomes a new tab in the spreadsheet of this canvas. Everyone who can open the spreadsheet will see it.")
            .button(MessageButton::new("Add Tab"))
            .button(MessageButton::cancel("Cancel"))
            .try_show();
        if answer.clicked() != Some(0) {
            return;
        }
        // Google leaves the number to whoever makes the tab, as long as it is new.
        let sheet = (Uuid::new_v4().as_u128() as u32 >> 1) as i32;
        let out = self.project_mut().google_new_tab(i, sheet);
        self.google.adding = Some(self.project().tables[i].id);
        self.changed();
        self.google_sync(super::account::Action::Send, out, tx);
    }
}

/// The spreadsheet as it will be with the new tab, for the requests that fill it.
pub(super) fn with(now: &mut Import, new: &Tab) -> Result<(), &'static str> {
    const FULL: &str =
        "The spreadsheet would have more columns than a canvas can hold, so nothing was sent.";
    const TAKEN: &str =
        "The spreadsheet already has a tab with this name. Rename the table and try again.";
    if now
        .file
        .tabs
        .iter()
        .any(|name| names::same(name, &new.name))
    {
        return Err(TAKEN);
    }
    // As an update will read them all: also tabs whose table was deleted here, at least a few
    // columns of an empty one, and as far as formulas reach.
    let mut all = now.tabs.clone();
    all.push(Tab {
        cols: new.cols.max(INITIAL_COLS),
        ..new.clone()
    });
    formula::include_references(&mut all);
    if all.iter().map(|tab| tab.cols).sum::<u32>() > MAX_COLS {
        return Err(FULL);
    }
    now.file.tabs.push(new.name.clone());
    now.file.sheet_ids.extend(new.sheet_id);
    now.tabs.push(new.clone());
    now.notes.push(Notes {
        grid: (new.cols.max(COLUMNS), new.rows.max(ROWS)),
        ..Notes::default()
    });
    Ok(())
}

/// What makes the tab, before its cells are filled.
pub(super) fn requests(new: &Tab) -> Vec<Value> {
    let tab = json!({"addSheet": {"properties": {
        "sheetId": new.sheet_id,
        "title": new.name,
        "gridProperties": {
            "rowCount": new.rows.max(ROWS),
            "columnCount": new.cols.max(COLUMNS),
            "frozenRowCount": u32::from(new.freeze_row),
            "frozenColumnCount": u32::from(new.freeze_col)
        }
    }}});
    let own = new.widths.iter().filter(|(_, w)| *w != DEFAULT_COL_WIDTH);
    let widths = own.map(|(col, width)| {
        json!({"updateDimensionProperties": {
            "range": {
                "sheetId": new.sheet_id, "dimension": "COLUMNS",
                "startIndex": col, "endIndex": col + 1
            },
            "properties": {"pixelSize": width.round() as u32},
            "fields": "pixelSize"
        }})
    });
    std::iter::once(tab).chain(widths).collect()
}
