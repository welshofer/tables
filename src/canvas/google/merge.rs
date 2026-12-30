//! Brings a newer copy of a spreadsheet into its canvas. Three copies decide each cell: the one
//! both sides last agreed on, the one here, and the one Google has now. An edit made here is
//! never replaced, and nothing here writes to Google.

use super::grid;
use super::import::{self, Import};
use super::looks::{self, Look, changed, finer_changes};
use super::order;
use super::send::{Change, Sent};
use super::{Auto, Baseline, MAX_COLS, Snapshot, Tab, names};
use crate::canvas::{Canvas, Project, Table, count, layout::GAP};
use crate::engine::parse;
use crate::engine::pattern::Pattern;
use crate::engine::sheet::DEFAULT_COL_WIDTH;
use crate::engine::value::{display, parse_literal};
use crate::engine::{Cell, Format, Pos, Style, Value};
use rune::Tx;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use uuid::Uuid;

type Result<T> = std::result::Result<T, &'static str>;
pub(super) type Content = (String, Style);
type Cells = BTreeMap<(u32, u32), Content>;
pub(super) type Renames = Vec<(String, String)>;

#[path = "merge_columns.rs"]
mod columns;

const CHANGED: &str = "This canvas is no longer linked to that spreadsheet.";
/// Starts the name of a table Google doesn't have. No tab can be called this.
pub(super) const ONLY_HERE: char = '\u{1}';
/// Starts the name of a table a formula still asks for, though nothing has it.
pub(super) const MISSING: char = '\u{2}';

#[derive(Default)]
struct Outcome {
    changed: bool,
    // The canvas still differs from Google.
    ours: bool,
    cells: usize,
    clashes: Vec<(Uuid, Pos)>,
    added: Vec<String>,
    gone: Vec<String>,
    /// Tables from here that now have a tab.
    joined: Vec<String>,
    /// Tables that have the order of Google again, where other rows or columns moved as well.
    back: Vec<String>,
}

impl Outcome {
    fn message(&self) -> String {
        let (cells, kept) = (count(self.cells, "cell"), count(self.clashes.len(), "cell"));
        let named = |names: &[String]| match names {
            [one] => format!("“{one}”"),
            many => count(many.len(), "table"),
        };
        let mut said = Vec::new();
        let added = named(&self.added);
        match (self.cells, self.added.len()) {
            (0, 0) => {}
            (_, 0) => said.push(format!("Updated {cells} from Google Sheets.")),
            (0, _) => said.push(format!("Added {added} from Google Sheets.")),
            _ => said.push(format!(
                "Updated {cells} and added {added} from Google Sheets."
            )),
        }
        if !self.gone.is_empty() {
            said.push(format!(
                "Kept {}, no longer in Google Sheets.",
                named(&self.gone)
            ));
        }
        if !self.back.is_empty() {
            said.push(format!(
                "{} the order of rows and columns that Google Sheets has, as they changed there too.",
                match &self.back[..] {
                    [one] => format!("“{one}” has"),
                    many => format!("{} have", count(many.len(), "table")),
                }
            ));
        }
        if !self.clashes.is_empty() {
            said.push(format!(
                "Kept your version of {kept} also changed in Google Sheets."
            ));
        }
        if said.is_empty() {
            said.push(match (self.changed, self.ours) {
                (true, _) => "Updated from Google Sheets.".into(),
                (_, false) => "Already up to date with Google Sheets.".into(),
                _ => {
                    "Nothing to take from Google Sheets. This canvas has changes of its own.".into()
                }
            });
        }
        said.join(" ")
    }
}

pub(super) fn note(tab: &Tab, at: Pos) -> Option<&str> {
    let found = (tab.notes).binary_search_by_key(&(at.col, at.row), |note| (note.0, note.1));
    Some(&tab.notes[found.ok()?].2)
}

/// The cells with a note in any of these.
pub(super) fn noted(tabs: &[&Tab]) -> BTreeSet<Pos> {
    let notes = tabs.iter().flat_map(|tab| &tab.notes);
    notes.map(|note| Pos::new(note.0, note.1)).collect()
}

/// Takes Google's version unless this side has moved on too. They clash if both did, apart.
fn either<T: PartialEq>(base: T, here: T, google: T, clash: &mut bool) -> T {
    either_by(base, here, google, T::eq, clash)
}

fn either_by<T>(base: T, here: T, google: T, same: impl Fn(&T, &T) -> bool, clash: &mut bool) -> T {
    let theirs = !same(&google, &base);
    if same(&here, &base) {
        return if theirs { google } else { here };
    }
    *clash |= theirs && !same(&google, &here);
    here
}

/// The same for two formulas when they read the same: as the same numbers, names, cells, signs
/// and quoted text. Spaces and capitals outside quotes don't count. What can't be read stays as
/// it was typed.
fn spelled(input: &str) -> String {
    let plain = |text: &str| match parse::tokenize(text) {
        (tokens, true) => format!(
            "{:?}",
            tokens.into_iter().map(|t| t.tok).collect::<Vec<_>>()
        ),
        _ => text.to_owned(),
    };
    let mut out = String::new();
    let mut last = 0;
    for r in names::references(input) {
        if let Some((name, (_, address))) = r.name.zip(input[r.span.clone()].rsplit_once("::")) {
            let before = &input[last..r.span.start];
            if before.ends_with(|c: char| c.is_alphanumeric() || "_.".contains(c)) {
                // Nothing separates 1 from the name in =1Costs::A1.
                return input.to_owned();
            }
            out += &plain(before);
            out += &names::qualifier(&name).to_uppercase();
            last = r.span.end - address.len();
        }
    }
    out + &plain(&input[last..])
}

/// `$4800` typed here and 4800 in Google are one value. A formula never equals text that only
/// looks like it.
pub(super) fn meaning((input, style): &Content) -> (bool, Value) {
    if style.format == Format::Text && !input.is_empty() {
        (false, Value::text(input.as_str()))
    } else if input.starts_with('=') {
        (true, Value::text(spelled(input)))
    } else {
        (false, parse_literal(input).0)
    }
}

/// Whether this stays text by itself, without an apostrophe or the Text format.
pub(super) fn words(text: &str) -> bool {
    !text.starts_with(['=', '\'']) && matches!(parse_literal(text).0, Value::Text(_))
}

/// The number format as Google holds it. There a format always has a number of decimals, where
/// here it can be left to each value.
pub(super) fn number(content: &Content) -> (Format, Option<u8>) {
    if crate::engine::numeral::Numeral::of(content.1.format).is_some() {
        return (Format::Auto, None);
    }
    // Google has no apostrophe for text like '007. It comes back with the Text format, which
    // makes no difference to words.
    let format = match (content.1.format, content.0.strip_prefix('\'')) {
        (format @ (Format::Checkbox | Format::Menu(_)), _) => format,
        (Format::Text, _) if words(&content.0) => Format::Auto,
        (format, Some(text)) if format != Format::Text && !words(text) => Format::Text,
        // Google has no stars.
        (Format::Rating, _) => Format::Auto,
        (format, _) => format,
    };
    let decimals = content.1.decimals;
    let own = match (format, decimals) {
        (Format::Custom(own), Some(places)) => Some(own.with_decimals(places)),
        (Format::Custom(own), None) => Some(own),
        // In Google only a format can say how many decimals to show.
        (Format::Auto, Some(places)) => Some(Pattern::new("0").with_decimals(places)),
        _ => None,
    };
    if let Some(own) = own {
        // It may look like one of the common formats, and is one then.
        return grid::number_format(Some("NUMBER"), own.text());
    }
    match (format, decimals) {
        (Format::Text | Format::Date | Format::Auto, None) | (Format::Text | Format::Date, _) => {
            (format, None)
        }
        (Format::Custom(_) | Format::Checkbox | Format::Rating | Format::Menu(_), _) => {
            (format, None)
        }
        (_, Some(_)) => (format, decimals),
        (Format::Number | Format::Percent, None) => {
            let (_, value @ Value::Num(_)) = meaning(content) else {
                return (format, Some(2));
            };
            let shown = display(&value, format, None);
            if shown.contains('E') {
                // No number of decimals shows it this way.
                return (format, None);
            }
            let decimals = shown.split_once('.').map_or("", |(_, digits)| digits);
            let places = decimals.bytes().take_while(u8::is_ascii_digit).count();
            (format, Some(places as u8))
        }
        (Format::Currency, None) => (format, Some(2)),
    }
}

/// What there is to click in a cell, as far as Google has it too.
pub(super) fn control(content: &Content) -> Option<Format> {
    let format = content.1.format;
    matches!(format, Format::Checkbox | Format::Menu(_)).then_some(format)
}

/// Whether Google would hold the same cell for both.
pub(super) fn alike(a: &Content, b: &Content) -> bool {
    let local = [a, b].iter().any(|c| {
        c.1.format == Format::Rating || crate::engine::numeral::Numeral::of(c.1.format).is_some()
    });
    let format = match (control(a), control(b)) {
        // Local-only formats leave the format there alone. An empty cell shows none.
        (None, None) => local || (a.0.is_empty() && b.0.is_empty()) || number(a) == number(b),
        (a, b) => a == b,
    };
    a == b || (meaning(a) == meaning(b) && format && changed(&a.1, &b.1).next().is_none())
}

#[derive(Default)]
struct Merged {
    // Only what is different from the canvas.
    changes: Vec<(Pos, Content)>,
    agreed: Vec<(u32, u32, String, Style)>,
    clashes: Vec<Pos>,
    // How many columns and rows hold every edit made here, including emptied cells.
    edited: (u32, u32),
}

fn merge(
    base: &Cells,
    here: &Cells,
    google: &Cells,
    broken: &HashSet<(u32, u32)>,
    finer: impl Fn((u32, u32)) -> Vec<Look>,
) -> Merged {
    let blank = Content::default();
    let mut out = Merged::default();
    let places = base.keys().chain(here.keys()).chain(google.keys());
    for at in places.copied().collect::<BTreeSet<_>>() {
        let [b, h, g] = [base, here, google].map(|cells| cells.get(&at).unwrap_or(&blank));
        let raw = |c: &Content| (c.1.format, c.1.decimals);
        let rates = |c: &Content| {
            let (formula, value) = meaning(c);
            formula || matches!(value, Value::Num(_) | Value::Empty)
        };
        let shown = |x: &Content, y: &Content| raw(x) == raw(y) || number(x) == number(y);
        // Only its format tells text from a number, so for text the two belong together.
        let text = [b, h, g].iter().any(|c| c.1.format == Format::Text);
        let same = |x: &Content, y: &Content| {
            x == y || (meaning(x) == meaning(y) && (!text || shown(x, y)))
        };
        // Deleting a tab breaks its readers in Google. Here the table is still around to read.
        let lost = h.0.contains(ONLY_HERE) && broken.contains(&at);
        let (mine, theirs) = (!same(h, b), !same(g, b) && !lost);
        if mine {
            out.edited = (out.edited.0.max(at.0 + 1), out.edited.1.max(at.1 + 1));
        }
        let take = theirs && !mine;
        let mut clash = mine && theirs && !same(h, g);
        // Local-only formats stay unless Google brings a different kind of value.
        let local = h.1.format == Format::Rating
            || crate::engine::numeral::Numeral::of(h.1.format).is_some();
        let (format, decimals) = raw(match take {
            _ if local => {
                // They stay as long as Google holds a number to rate, and nothing to click.
                let stay = control(g).is_none() && (!take || rates(g));
                if stay { h } else { g }
            }
            true if text || shown(h, b) => g,
            false if text || shown(h, g) => h,
            _ => either_by(b, h, g, |x, y| shown(x, y), &mut clash),
        });
        let mut style = Style {
            format,
            decimals,
            ..h.1
        };
        if matches!(
            format,
            Format::Text | Format::Checkbox | Format::Rating | Format::Menu(_)
        ) {
            style.control = None;
        }
        for look in changed(&b.1, &g.1) {
            if look.same(&h.1, &b.1) {
                look.copy(&g.1, &mut style);
            } else {
                clash |= !look.same(&h.1, &g.1);
            }
        }
        for look in finer(at) {
            clash |= !look.same(&h.1, &b.1) && !look.same(&h.1, &g.1);
        }
        let merged = (if take { g } else { h }.0.clone(), style);
        if clash {
            out.clashes.push(Pos::new(at.0, at.1));
        }
        // Agree on the spelling here when only that differs, so it isn't an edit to send.
        let mut agreed = if alike(&merged, g) {
            merged.clone()
        } else {
            g.clone()
        };
        agreed.1.borders = Default::default();
        if agreed != blank {
            out.agreed.push((at.0, at.1, agreed.0.clone(), agreed.1));
        }
        if merged != *h {
            out.changes.push((Pos::new(at.0, at.1), merged));
        }
    }
    out
}

pub(super) fn renamed(input: &str, style: Style, names: &Renames) -> Content {
    match style.format != Format::Text && input.starts_with('=') {
        true => (names::renamed(input, names), style),
        false => (input.into(), style),
    }
}

pub(super) fn cells(tab: &Tab, names: &Renames) -> Cells {
    let cells = tab.cells.iter();
    let cells = cells.map(|(c, r, input, style)| ((*c, *r), renamed(input, *style, names)));
    cells.collect()
}

const DELETED: &str = " (deleted here)";

/// Whether formulas use this name for a tab whose table was deleted here, because another table
/// has its name. It can end in a number to stay unique.
fn stands_in(name: &str, tab: &str) -> bool {
    let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let numbered = name.strip_suffix(')').and_then(|s| s.rsplit_once(" ("));
    let name = numbered.filter(|(_, n)| number(n)).map_or(name, |(s, _)| s);
    let end = name.len().checked_sub(DELETED.len());
    end.and_then(|end| name.split_at_checked(end))
        .is_some_and(|(name, end)| end.eq_ignore_ascii_case(DELETED) && names::same(name, tab))
}

/// What each copy calls a table. Comparing cells in Google's names keeps a table renamed on
/// either side from looking like an edit to every formula that reads it.
#[derive(Default)]
pub(super) struct Names {
    base: Renames,
    pub(super) here: Renames,
    pub(super) local: Renames,
    // Names on the canvas that follow a new name in Google.
    followed: Renames,
    // For each table on the canvas afterwards.
    tables: Vec<String>,
}

impl Names {
    pub(super) fn new(tables: &[Table], base: &[Tab], google: &[Tab]) -> Self {
        let before = |t: &Table| base.iter().find(|old| old.id == t.id);
        let after = |old: &Tab| google.iter().find(|new| new.sheet_id == old.sheet_id);
        // Follow a new name from Google, unless the table was also renamed here.
        let follow = |t: &Table| {
            let old = before(t)?;
            let new = after(old)?;
            (t.name == old.name && new.name != old.name).then(|| new.name.clone())
        };
        let mut out = Self::default();
        let kept = tables.iter().filter(|t| follow(t).is_none());
        let mut taken: Vec<String> = kept.map(|t| t.name.clone()).collect();
        let deleted = base
            .iter()
            .filter(|old| !tables.iter().any(|t| t.id == old.id));
        let deleted: Vec<_> = deleted.map(|old| (old, after(old))).collect();
        let mut asked: Vec<(usize, String)> = Vec::new();
        // A formula that names a missing table shows an error. It must not start reading
        // whichever table takes that name now.
        let formulas = tables.iter().flat_map(|t| t.sheet.cells().values());
        let formulas = formulas.filter(|cell| cell.is_formula());
        for r in formulas.flat_map(|cell| names::references(&cell.input)) {
            let Some(name) = r.name else { continue };
            let is = |other: &str| names::same(&name, other);
            if tables.iter().any(|t| is(&t.name))
                || taken.iter().any(|name| is(name))
                || asked.iter().any(|(_, name)| is(name))
            {
                continue;
            }
            let old = deleted
                .iter()
                .position(|(old, _)| is(&old.name) || stands_in(&name, &old.name));
            if let Some(i) = old {
                asked.push((i, name.clone()));
                if deleted[i].1.is_some() {
                    continue;
                }
            } else {
                let held = format!("{MISSING}{}", out.local.len());
                if !base.iter().any(|old| is(&old.name)) {
                    out.base.push((name.clone(), held.clone()));
                }
                out.here.push((name.clone(), held.clone()));
                out.local.push((held, name.clone()));
            }
            taken.push(name);
        }
        let mut claim = |name: &str| {
            let name = import::unique(name, |s| taken.iter().any(|n| names::same(n, s)));
            taken.push(name.clone());
            name
        };
        for (i, t) in tables.iter().enumerate() {
            let theirs = match before(t).and_then(after) {
                Some(new) => new.name.clone(),
                None => format!("{ONLY_HERE}{i}"),
            };
            match before(t) {
                Some(old) => out.base.push((old.name.clone(), theirs.clone())),
                // Google deleted its tab, but a tab remembered from before can still read it.
                None if base.iter().any(|old| names::same(&old.name, &t.name)) => {}
                None => out.base.push((t.name.clone(), theirs.clone())),
            }
            let name = follow(t).map_or_else(|| t.name.clone(), |name| claim(&name));
            if name != t.name {
                out.followed.push((t.name.clone(), name.clone()));
            }
            out.here.push((t.name.clone(), theirs.clone()));
            out.local.push((theirs, name.clone()));
            out.tables.push(name);
        }
        let known = |new: &&Tab| base.iter().any(|old| old.sheet_id == new.sheet_id);
        for new in google.iter().filter(|new| !known(new)) {
            let name = claim(&new.name);
            out.local.push((new.name.clone(), name.clone()));
            out.tables.push(name);
        }
        for (i, (old, new)) in deleted.into_iter().enumerate() {
            // Another table can have its name by now, but isn't what Google's formulas mean.
            let (theirs, local) = match new {
                None => (format!("{MISSING}{}", out.local.len()), old.name.clone()),
                Some(new) if taken.iter().any(|name| names::same(name, &new.name)) => {
                    let taken = |s: &str| taken.iter().any(|name| names::same(name, s));
                    let name = format!("{}{DELETED}", new.name);
                    (new.name.clone(), import::unique(&name, taken))
                }
                Some(new) => (new.name.clone(), new.name.clone()),
            };
            out.base.push((old.name.clone(), theirs.clone()));
            for (_, name) in asked.iter().filter(|(asked, _)| *asked == i) {
                out.here.push((name.clone(), theirs.clone()));
                if new.is_some() {
                    out.followed.push((name.clone(), local.clone()));
                }
            }
            out.local.push((theirs, local));
        }
        out
    }
}

impl Project {
    /// A cell changed on both sides stops automatic sending, whoever read it, until someone chose.
    /// Sending from the comparison is a choice. Tells whether it stopped just now.
    fn google_pause(&mut self, out: &Outcome, sent: Option<Sent>) -> bool {
        let Some(link) = &mut self.google else {
            return false;
        };
        let clash = !out.clashes.is_empty();
        let sending = link.live == Auto::Both || link.undone > 0;
        match link.live {
            Auto::Both | Auto::Paused if clash => {
                (link.live, link.undone) = (Auto::Paused, 0);
                sending
            }
            Auto::Paused if matches!(sent, Some(Sent::Done { .. })) => {
                (link.live, link.undone) = (Auto::Both, 0);
                false
            }
            _ => false,
        }
    }

    /// Both sides agree on what was just sent and confirmed, whatever someone typed there since.
    fn google_arrived(&mut self, import: &Import, changes: &[Change]) {
        let link = self.google.as_mut();
        let Some(base) = link.and_then(|link| link.baseline.as_mut()) else {
            return;
        };
        for change in changes {
            let same = |t: &&mut Tab| t.sheet_id == Some(change.tab);
            let old = base.snapshot.tables.iter_mut().find(same);
            let new = import.tabs.iter().find(|t| t.sheet_id == Some(change.tab));
            let (Some(old), Some(new)) = (old, new) else {
                continue;
            };
            let at = |cell: &&(u32, u32, String, Style)| (cell.0, cell.1) == change.at;
            let content = |tab: &Tab| {
                let cell = tab.cells.iter().find(at);
                cell.map_or_else(Content::default, |cell| (cell.2.clone(), cell.3))
            };
            let (mut agreed, holds) = (content(old), content(new));
            let mut value = meaning(&holds) == meaning(&change.to);
            let mut format = number(&holds) == number(&change.to);
            // Only its format tells text from a number, so there it is both or neither.
            let text = |c: &Content| c.1.format == Format::Text;
            if text(&agreed) || text(&holds) || text(&change.to) {
                (value, format) = (value && format, value && format);
            }
            if value {
                agreed.0.clone_from(&holds.0);
            }
            if format {
                (agreed.1.format, agreed.1.decimals) = (holds.1.format, holds.1.decimals);
            }
            for look in change
                .looks()
                .filter(|look| look.same(&holds.1, &change.to.1))
            {
                look.copy(&change.to.1, &mut agreed.1);
                looks::agree(old, new, change.at, look);
            }
            if let Some([_, sent]) = &change.note {
                let at = Pos::new(change.at.0, change.at.1);
                if note(new, at) == sent.as_deref() {
                    old.notes.retain(|note| (note.0, note.1) != change.at);
                    let noted = sent.clone().map(|text| (at.col, at.row, text));
                    old.notes.extend(noted);
                    old.notes.sort_unstable_by_key(|note| (note.0, note.1));
                }
            }
            old.cells.retain(|cell| (cell.0, cell.1) != change.at);
            if agreed != Content::default() {
                let (col, row) = change.at;
                old.cells.push((col, row, agreed.0, agreed.1));
                old.cells.sort_unstable_by_key(|cell| (cell.0, cell.1));
            }
        }
    }

    fn google_update(&mut self, import: &Import) -> Result<Outcome> {
        self.google_settle(import);
        let sent = self.google.iter().any(|link| !link.turning.is_empty());
        if self.google_turns().is_empty() && !sent {
            return self.google_update_ordered(import);
        }
        // All or nothing, also for what goes back to its place first.
        let before = (
            (self.tables.clone(), self.charts.clone()),
            self.google.clone(),
            (self.active, self.far, self.reshaped),
        );
        let inserted = |p: &Self, turns: &[_]| columns::insertions(p, import, turns);
        let back = self.google_follow_order(import, inserted);
        let done = self.google_update_ordered(import).map(|mut out| {
            out.changed |= !back.is_empty();
            Outcome { back, ..out }
        });
        if done.is_err() {
            ((self.tables, self.charts), self.google) = (before.0, before.1);
            (self.active, self.far, self.reshaped) = before.2;
            self.recalculate();
        }
        done
    }

    /// Both sides have the order that Google was given right before.
    fn google_settle(&mut self, import: &Import) {
        for (tab, places) in &import.turned {
            self.google_agree_order(*tab, places);
        }
    }

    fn google_update_ordered(&mut self, import: &Import) -> Result<Outcome> {
        let mut turns = self.google_turns();
        let insertions = columns::insertions(self, import, &turns);
        if insertions.is_empty() {
            return self.google_update_plain(import);
        }
        // Where columns came in, what has another place here goes back to its own for a moment.
        let inserted = |table: Uuid| {
            let own = insertions.iter().filter(move |(id, _)| *id == table);
            own.map(|(_, edit)| *edit)
        };
        turns.retain(|turned| inserted(turned.table).next().is_some());
        for turned in &turns {
            self.google_put(turned.table, &turned.back);
        }
        let mut out = columns::update(self, import, &insertions)?;
        for turned in turns {
            let orders = turned.beside(inserted(turned.table));
            self.google_put(turned.table, &orders);
            self.recalculate();
            for (_, at) in out.clashes.iter_mut().filter(|c| c.0 == turned.table) {
                *at = order::cell(&orders, *at);
            }
        }
        Ok(out)
    }

    fn google_update_plain(&mut self, import: &Import) -> Result<Outcome> {
        let joined = self.google_adopt(import);
        let link = self.google.as_ref().ok_or(CHANGED)?;
        let base = link.baseline.as_ref().ok_or(CHANGED)?;
        if (&link.spreadsheet_id, &link.account_id) != (&import.file.id, &import.account_id) {
            return Err(CHANGED);
        }
        if import.file.version < base.version {
            return Err("Google returned an older copy. Try again in a moment.");
        }
        // Everything is compared in the order it has here. Both sides agree on that of Google.
        let turns = self.google_turns();
        let seen = order::here(&base.snapshot.tables, &turns);
        let notes = order::notes_here(&import.notes, &import.tabs, &turns);
        let tabs = order::here(&import.tabs, &turns);
        let known = &base.snapshot.tables;
        let called = Names::new(&self.tables, known, &import.tabs);
        let here = Snapshot::capture(self);
        let mut out = Outcome {
            joined,
            ..Outcome::default()
        };
        let mut tables = self.tables.clone();
        for (t, name) in tables.iter_mut().zip(&called.tables) {
            t.name.clone_from(name);
            names::rename_in(&mut t.sheet, &called.followed);
            // Undo can bring back a table whose tab both sides had deleted.
            if !known.iter().any(|old| old.id == t.id) {
                t.sheet_id = None;
            }
        }
        let mut agreed = Vec::with_capacity(import.tabs.len());
        let mut room = MAX_COLS - import.tabs.iter().map(|t| t.cols).sum::<u32>();
        for (old, original) in seen.iter().zip(known) {
            let mut tabs = tabs.iter().zip(notes.iter());
            let new = tabs.find(|(new, _)| new.sheet_id == old.sheet_id);
            let t = tables.iter_mut().find(|t| t.id == old.id);
            let (t, (new, notes)) = match (t, new) {
                (Some(t), Some(new)) => (t, new),
                (Some(t), None) => {
                    t.sheet_id = None;
                    out.gone.push(t.name.clone());
                    continue;
                }
                (None, None) => continue,
                (None, Some((new, _))) => {
                    // Deleted here. Remember what fits of it as it was, so that if undo brings
                    // it back, later edits can still be taken.
                    let mut tab = original.clone();
                    tab.cols = original.cols.min(new.cols + room);
                    room -= tab.cols.saturating_sub(new.cols);
                    tab.cells.retain(|cell| cell.0 < tab.cols);
                    tab.widths.retain(|width| width.0 < tab.cols);
                    let real =
                        |(_, new): &&(String, String)| !new.starts_with([ONLY_HERE, MISSING]);
                    let names = called.base.iter().filter(real).cloned().collect();
                    for (_, _, input, style) in &mut tab.cells {
                        *input = renamed(input, *style, &names).0;
                    }
                    tab.name.clone_from(&new.name);
                    agreed.push(tab);
                    continue;
                }
            };
            let ours = here.tables.iter().find(|tab| tab.id == t.id).unwrap();
            let contents = cells(ours, &called.here);
            let m = merge(
                &cells(old, &called.base),
                &contents,
                &cells(new, &Renames::new()),
                &notes.broken,
                |at| finer_changes(old, new, at),
            );
            out.cells += m.changes.len();
            out.clashes.extend(m.clashes.iter().map(|at| (t.id, *at)));
            for (at, (input, mut style)) in m.changes {
                // Unchanged entries keep local settings rather than inferred shared formats.
                if contents
                    .get(&(at.col, at.row))
                    .is_some_and(|(entered, before)| {
                        *entered == input
                            && (before.format, before.decimals) == (style.format, style.decimals)
                    })
                {
                    let held = t.sheet.style(at);
                    (style.format, style.decimals) = (held.format, held.decimals);
                }
                let input = renamed(&input, style, &called.local).0.into();
                let note = t.sheet.cell(at).and_then(|cell| cell.note.clone());
                t.sheet.put(at, Cell { input, style, note });
            }
            for at in noted(&[old, ours, new]) {
                let [before, mine, theirs] = [old, ours, new].map(|tab| note(tab, at));
                if mine == before && theirs != mine {
                    t.sheet.set_note(at, theirs);
                    out.cells += 1;
                } else if theirs != before && theirs != mine && !m.clashes.contains(&at) {
                    out.clashes.push((t.id, at));
                }
            }
            // Rows and columns go when the contents end sooner in Google, unless they were added or
            // edited here.
            let ends = |tab: &Tab| {
                let used = tab.cells.iter().filter(|cell| !cell.2.is_empty());
                used.fold((0, 0), |(c, r), cell| {
                    (c.max(cell.0 + 1), r.max(cell.1 + 1))
                })
            };
            let (was, is) = (ends(old), ends(new));
            let size = |base, here: u32, google: u32, edited: u32, sooner| match google == base {
                true => here,
                false if sooner && here == base => google.max(edited.min(here)),
                false => google.max(here),
            };
            t.cols = size(old.cols, t.cols, new.cols, m.edited.0, is.0 < was.0);
            t.rows = size(old.rows, t.rows, new.rows, m.edited.1, is.1 < was.1);
            let quiet = &mut false;
            t.freeze_row = either(old.freeze_row, t.freeze_row, new.freeze_row, quiet);
            t.freeze_col = either(old.freeze_col, t.freeze_col, new.freeze_col, quiet);
            let mine = std::mem::take(&mut t.rules);
            t.rules = either(old.rules.clone(), mine, new.rules.clone(), quiet);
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
            // Where the order is another one here, it is remembered as Google has it.
            let same = |tab: &&Tab| tab.sheet_id == new.sheet_id;
            let google = import.tabs.iter().find(same).filter(|_| !turns.is_empty());
            let cells = google.map_or(m.agreed, |tab| tab.cells.clone());
            let new = google.unwrap_or(new);
            agreed.push(Tab {
                id: t.id,
                name: new.name.clone(),
                widths: new.widths.clone(),
                cells,
                rules: new.rules.clone(),
                notes: new.notes.clone(),
                finer: new.finer.clone(),
                places: original.places.clone(),
                ..*new
            });
        }

        let google = import.tabs.iter();
        for ((tab, notes), google) in tabs.iter().zip(notes.iter()).zip(google) {
            if known.iter().any(|old| old.sheet_id == tab.sheet_id) {
                continue;
            }
            let mut t = import::table(tab.clone(), notes, tables.len());
            t.name.clone_from(&called.tables[tables.len()]);
            names::rename_in(&mut t.sheet, &called.local);
            out.added.push(t.name.clone());
            tables.push(t);
            agreed.push(google.clone());
        }
        agreed.sort_unstable_by_key(|tab| tab.id);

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
        self.reshaped += 1;
        for (i, old) in before.iter().enumerate() {
            // Charts, filters and other tables can still use cells past Google's last one.
            let t = &mut self.tables[i];
            // Other rows may be in these places now, so none has changed its group.
            t.sections = Default::default();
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
            let own = |t: &Table| t.pivot.is_some() && t.sheet_id.is_none();
            return Err(match self.tables.iter().any(own) {
                true => {
                    "The spreadsheet no longer fits on one canvas. Nothing changed. Delete pivot tables that are only here to make room, and update again."
                }
                false => "The spreadsheet no longer fits on one canvas. Nothing changed.",
            });
        }
        // A new table goes to the right of everything, as a new tab does in Google.
        let old = self.tables[..before.len()].iter();
        let old = old.map(|t| t.position.get()[0] + t.size()[0]);
        let charts = self.charts.iter().map(|c| c.position.get()[0] + c.size[0]);
        let mut right = old.chain(charts).fold(f32::NEG_INFINITY, f32::max);
        let top = self.tables[0].position.get()[1];
        for i in before.len()..self.tables.len() {
            let t = &self.tables[i];
            t.position.set([right + GAP, top]);
            right += GAP + t.size()[0];
            self.order.push(i);
        }
        let active = &self.tables[self.active.0];
        self.active.1 = active.clamp(self.active.1);
        self.far = self.far.map(|p| active.clamp(p));
        self.recalculate();
        Ok(())
    }
}

impl Canvas {
    pub(super) fn google_merge(
        &mut self,
        import: &Import,
        sent: Option<Sent>,
        tx: &mut Tx,
    ) -> Result<()> {
        let i = self.google_existing(&import.file.id)?.ok_or(CHANGED)?;
        self.record();
        let out = self.projects[i].google_update(import)?;
        self.record_merge();
        self.projects[i].google_pause(&out, sent);
        self.chart_data = None;
        self.tab_run = None;
        self.find = Default::default();
        self.google.open = false;
        self.google.updating = false;
        self.changed();
        self.google.review = None;
        let pivots = self.google_follow_pivots(i, import);
        let adding = self.projects[i].google.iter().flat_map(|link| &link.adding);
        let waiting = adding.map(|sent| sent.tab.name.as_str()).next();
        let said = match (&out.joined[..], waiting) {
            ([name], _) => format!("Added “{name}” to Google Sheets."),
            (_, Some(name)) if sent.is_none() => {
                format!("“{name}” isn’t in Google Sheets yet. Update again in a few minutes.")
            }
            _ => sent.map_or_else(|| out.message(), Sent::message),
        };
        self.say(said + &pivots, tx);
        if !out.clashes.is_empty() || sent == Some(Sent::Stale) {
            self.google_compare(&out.clashes, tx);
            self.google_mark_calculated(import);
        }
        Ok(())
    }

    /// The same without a dialog, for automatic sync. Where a cell was changed on both sides,
    /// nothing more is sent until someone chose.
    pub(super) fn google_merge_quietly(
        &mut self,
        import: &Import,
        sent: Option<(Sent, Vec<Change>)>,
        tx: &mut Tx,
    ) -> Result<()> {
        let i = self.google_existing(&import.file.id)?.ok_or(CHANGED)?;
        self.record();
        // Where nothing was sent, nothing was agreed on.
        let sent = sent.filter(|(sent, _)| *sent != Sent::Stale);
        let (sent, changes) = sent.unzip();
        let p = &mut self.projects[i];
        let before = p.google.clone();
        p.google_settle(import);
        p.google_arrived(import, &changes.unwrap_or_default());
        let out = p.google_update(import);
        if out.is_err() {
            p.google = before;
        }
        let out = out?;
        self.record_merge();
        self.changed();
        if out.changed && i == self.current {
            self.chart_data = None;
            self.tab_run = None;
        }
        let pivots = self.google_follow_pivots(i, import);
        if self.projects[i].google_pause(&out, None) {
            let cells = count(out.clashes.len(), "cell");
            let said = format!(
                "Sync paused: {cells} changed here and in Google Sheets. Compare to choose."
            );
            self.say(said, tx);
        } else if let Some(Sent::Done { sent: 1.., .. } | Sent::Done { differ: 1.., .. })
        | Some(Sent::Done { turned: 1.., .. }) = sent
        {
            self.say(sent.map_or_else(String::new, Sent::message) + &pivots, tx);
        } else if out.changed || !out.clashes.is_empty() {
            self.say(out.message() + &pivots, tx);
        } else if !pivots.is_empty() {
            self.say(pivots.trim_start().into(), tx);
        }
        Ok(())
    }
}
