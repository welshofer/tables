//! Brings a newer copy of a spreadsheet into its canvas. Three copies decide each cell: the one
//! both sides last agreed on, the one here, and the one Google has now. An edit made here is
//! never replaced, and nothing here writes to Google.

use super::import::{self, Import};
use super::{Baseline, MAX_COLS, Snapshot, Tab, names};
use crate::canvas::{Canvas, Project, Table, count};
use crate::engine::sheet::DEFAULT_COL_WIDTH;
use crate::engine::{Cell, Format, Pos, Style, Value, value::parse_literal};
use rune::Tx;
use std::collections::{BTreeMap, BTreeSet};

type Result<T> = std::result::Result<T, &'static str>;
type Content = (String, Style);
type Cells = BTreeMap<(u32, u32), Content>;
type Renames = Vec<(String, String)>;

const CHANGED: &str = "This canvas is no longer linked to that spreadsheet.";
const TABS: &str = "Tabs were added, renamed or deleted in Google Sheets. Updating can’t follow that yet, so nothing changed.";
/// Starts the name of a table Google doesn't have. No tab can be called this.
const ONLY_HERE: char = '\u{1}';

#[derive(Default)]
struct Outcome {
    changed: bool,
    // The canvas still differs from Google.
    ours: bool,
    cells: usize,
    kept: usize,
}

impl Outcome {
    fn message(&self) -> String {
        let (cells, kept) = (count(self.cells, "cell"), count(self.kept, "cell"));
        match (self.cells, self.kept) {
            (0, 0) if self.changed => "Updated from Google Sheets.".into(),
            (0, 0) if self.ours => {
                "Nothing to take from Google Sheets. This canvas has changes of its own.".into()
            }
            (0, 0) => "Already up to date with Google Sheets.".into(),
            (0, _) => format!("Kept your version of {kept} also changed in Google Sheets."),
            (_, 0) => format!("Updated {cells} from Google Sheets."),
            _ => format!(
                "Updated {cells} from Google Sheets. Kept your version of {kept} also changed there."
            ),
        }
    }
}

/// Takes Google's version unless this side has moved on too. They clash if both did, apart.
fn either<T: PartialEq>(base: T, here: T, google: T, clash: &mut bool) -> T {
    if here == base {
        return google;
    }
    *clash |= google != base && google != here;
    here
}

/// `$4800` typed here and 4800 in Google are one value. A formula never equals text that only
/// looks like it.
fn meaning((input, style): &Content) -> (bool, Value) {
    if style.format == Format::Text {
        (false, Value::text(input.as_str()))
    } else if input.starts_with('=') {
        (true, Value::text(crate::edit::tidy(input)))
    } else {
        (false, parse_literal(input).0)
    }
}

#[derive(Default)]
struct Merged {
    // Only what is different from the canvas.
    changes: Vec<(Pos, Content)>,
    agreed: Vec<(u32, u32, String, Style)>,
    kept: usize,
}

fn merge(base: &Cells, here: &Cells, google: &Cells) -> Merged {
    let blank = Content::default();
    let mut out = Merged::default();
    let places = base.keys().chain(here.keys()).chain(google.keys());
    for at in places.copied().collect::<BTreeSet<_>>() {
        let [b, h, g] = [base, here, google].map(|cells| cells.get(&at).unwrap_or(&blank));
        let number = |c: &Content| (c.1.format, c.1.decimals);
        // Only its format tells text from a number, so for text the two belong together.
        let text = [b, h, g].iter().any(|c| c.1.format == Format::Text);
        let same = |x: &Content, y: &Content| {
            x == y || (meaning(x) == meaning(y) && (!text || number(x) == number(y)))
        };
        let (mine, theirs) = (!same(h, b), !same(g, b));
        let take = theirs && !mine;
        let mut clash = mine && theirs && !same(h, g);
        let (format, decimals) = match text {
            true => number(if take { g } else { h }),
            false => either(number(b), number(h), number(g), &mut clash),
        };
        let merged = (
            if take { g } else { h }.0.clone(),
            Style {
                bold: either(b.1.bold, h.1.bold, g.1.bold, &mut clash),
                italic: either(b.1.italic, h.1.italic, g.1.italic, &mut clash),
                align: either(b.1.align, h.1.align, g.1.align, &mut clash),
                color: either(b.1.color, h.1.color, g.1.color, &mut clash),
                fill: either(b.1.fill, h.1.fill, g.1.fill, &mut clash),
                format,
                decimals,
            },
        );
        out.kept += usize::from(clash);
        // Agree on the spelling here when only that differs, so it isn't an edit to send.
        let settled = same(&merged, g) && merged.1 == g.1;
        let agreed = if settled { &merged } else { g };
        if *agreed != blank {
            out.agreed.push((at.0, at.1, agreed.0.clone(), agreed.1));
        }
        if merged != *h {
            out.changes.push((Pos::new(at.0, at.1), merged));
        }
    }
    out
}

fn renamed(input: &str, style: Style, names: &Renames) -> Content {
    match style.format != Format::Text && input.starts_with('=') {
        true => (names::renamed(input, names), style),
        false => (input.into(), style),
    }
}

fn cells(tab: &Tab, names: &Renames) -> Cells {
    let cells = tab.cells.iter();
    let cells = cells.map(|(c, r, input, style)| ((*c, *r), renamed(input, *style, names)));
    cells.collect()
}

impl Project {
    fn google_update(&mut self, import: &Import) -> Result<Outcome> {
        let link = self.google.as_ref().ok_or(CHANGED)?;
        let base = link.baseline.as_ref().ok_or(CHANGED)?;
        if (&link.spreadsheet_id, &link.account_id) != (&import.file.id, &import.account_id) {
            return Err(CHANGED);
        }
        if import.file.version < base.version {
            return Err("Google returned an older copy. Try again in a moment.");
        }
        let known = &base.snapshot.tables;
        let same_tab = |a: &Tab, b: &Tab| (a.sheet_id, &a.name) == (b.sheet_id, &b.name);
        if known.len() != import.tabs.len()
            || !known
                .iter()
                .all(|old| import.tabs.iter().any(|new| same_tab(old, new)))
        {
            return Err(TABS);
        }

        // Compare in Google's names. A table renamed here would otherwise look like an edit to
        // every formula that reads it.
        let (mut to_google, mut to_here) = (Renames::new(), Renames::new());
        for (i, t) in self.tables.iter().enumerate() {
            let tab = known.iter().find(|tab| tab.id == t.id);
            let theirs = tab.map_or_else(|| format!("{ONLY_HERE}{i}"), |tab| tab.name.clone());
            to_google.push((t.name.clone(), theirs.clone()));
            to_here.push((theirs, t.name.clone()));
        }
        let gone = |old: &&Tab| !self.tables.iter().any(|t| t.id == old.id);
        for old in known.iter().filter(gone) {
            // Another table can have its name by now, but isn't what Google's formulas mean.
            let alias = format!("{} (deleted here)", old.name);
            to_google.push((alias.clone(), old.name.clone()));
            if self.tables.iter().any(|t| names::same(&t.name, &old.name)) {
                to_here.push((old.name.clone(), alias));
            }
        }

        let here = Snapshot::capture(self);
        let mut out = Outcome::default();
        let mut tables = self.tables.clone();
        let mut agreed = Vec::with_capacity(known.len());
        let mut room = MAX_COLS - import.tabs.iter().map(|t| t.cols).sum::<u32>();
        for old in known {
            let new = import.tabs.iter().find(|new| same_tab(old, new)).unwrap();
            let Some(t) = tables.iter_mut().find(|t| t.id == old.id) else {
                // Deleted here. Remember what fits of it as it was, so that if undo brings it
                // back, later edits can still be taken.
                let mut tab = old.clone();
                tab.cols = old.cols.min(new.cols + room);
                room -= tab.cols.saturating_sub(new.cols);
                tab.cells.retain(|cell| cell.0 < tab.cols);
                tab.widths.retain(|width| width.0 < tab.cols);
                agreed.push(tab);
                continue;
            };
            let ours = here.tables.iter().find(|tab| tab.id == t.id).unwrap();
            let none = Renames::new();
            let m = merge(
                &cells(old, &none),
                &cells(ours, &to_google),
                &cells(new, &none),
            );
            out.cells += m.changes.len();
            out.kept += m.kept;
            for (at, (input, style)) in m.changes {
                let input = renamed(&input, style, &to_here).0.into();
                t.sheet.put(at, Cell { input, style });
            }
            // Rows and columns added on either side stay.
            let size = |base, here, google| match here != base && google != base {
                true => u32::max(here, google),
                false => either(base, here, google, &mut false),
            };
            t.cols = size(old.cols, t.cols, new.cols);
            t.rows = size(old.rows, t.rows, new.rows);
            let quiet = &mut false;
            t.freeze_row = either(old.freeze_row, t.freeze_row, new.freeze_row, quiet);
            t.freeze_col = either(old.freeze_col, t.freeze_col, new.freeze_col, quiet);
            let width = |tab: &Tab, c| {
                let set = tab.widths.iter().find(|w| w.0 == c);
                set.map_or(DEFAULT_COL_WIDTH, |w| w.1)
            };
            for c in 0..ours.cols.max(new.cols) {
                let (before, mine) = (width(old, c), width(ours, c));
                let w = either(before, mine, width(new, c), quiet);
                if w != mine {
                    t.sheet.set_width(c, w);
                }
                if mine != before && c < ours.cols {
                    // A column someone sized here stays, even if Google empties it.
                    t.cols = t.cols.max(c + 1);
                }
            }
            agreed.push(Tab {
                id: t.id,
                name: new.name.clone(),
                widths: new.widths.clone(),
                cells: m.agreed,
                ..*new
            });
        }

        let mut link = link.clone();
        link.last_seen_version = Some(import.file.version);
        link.baseline = Some(Baseline {
            version: import.file.version,
            synced_at_ms: import::now_ms(),
            snapshot: Snapshot {
                id: self.id,
                name: base.snapshot.name.clone(),
                tables: agreed,
            },
        });
        if !link.valid_for(self.id) {
            return Err("Google returned incomplete spreadsheet data. Nothing changed.");
        }
        self.install(tables)?;
        out.changed = Snapshot::capture(self) != here;
        out.ours = link.has_local_changes(self);
        self.google = Some(link);
        Ok(out)
    }

    // All or nothing: when the result doesn't fit, the canvas keeps what it had.
    fn install(&mut self, tables: Vec<Table>) -> Result<()> {
        let before = std::mem::replace(&mut self.tables, tables);
        for (i, old) in before.iter().enumerate() {
            // Charts, filters and other tables can still use cells past Google's last one.
            let t = &mut self.tables[i];
            let (cols, rows) = (t.cols, t.rows);
            (t.cols, t.rows) = (cols.max(old.cols), rows.max(old.rows));
            let least = self.minimum_size(i);
            let t = &mut self.tables[i];
            let used = t.sheet.used();
            t.cols = cols.max(least.0).max(used.0);
            t.rows = rows.max(least.1).max(used.1);
        }
        if self.tables.iter().map(|t| t.cols).sum::<u32>() > MAX_COLS {
            self.tables = before;
            return Err("The spreadsheet no longer fits on one canvas. Nothing changed.");
        }
        let active = &self.tables[self.active.0];
        self.active.1 = active.clamp(self.active.1);
        self.far = self.far.map(|p| active.clamp(p));
        self.recalculate();
        Ok(())
    }
}

impl Canvas {
    pub(super) fn google_merge(&mut self, import: &Import, tx: &mut Tx) -> Result<()> {
        let i = self.google_existing(&import.file.id)?.ok_or(CHANGED)?;
        let out = self.projects[i].google_update(import)?;
        self.chart_data = None;
        self.tab_run = None;
        self.find = Default::default();
        self.google.open = false;
        self.google.updating = false;
        self.changed();
        self.say(out.message(), tx);
        Ok(())
    }
}
