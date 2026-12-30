//! Sends this canvas's edits to its spreadsheet. Google is read right before, and nothing is
//! written if it holds anything this canvas hasn't seen. It is read again right after, and only
//! what it then shows counts as sent.

use super::grid::Notes;
use super::import::Import;
use super::looks::{self, Look};
use super::merge::{self, Content, MISSING, ONLY_HERE, alike, cells, control, meaning, number};
use super::order::{self, Turned};
use super::{Snapshot, Tab, adding, api, formula, names};
use crate::canvas::{controls, count, places::Places};
use crate::engine::{Format, Pos, Value as CellValue};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use uuid::Uuid;

type Result<T> = std::result::Result<T, &'static str>;

pub(super) const UNSURE: &str =
    "Google may not have received your changes. Update from Google Sheets to find out.";

const STALE: &str = "Google Sheets had newer edits, so nothing was sent. Check the list again.";

/// One cell to change in Google, in Google's names.
#[derive(Clone)]
pub(super) struct Change {
    pub(super) tab: i32,
    pub(super) at: (u32, u32),
    pub(super) from: Content,
    pub(super) to: Content,
    /// Its note there and here, if they aren't the same.
    pub(super) note: Option<[Option<String>; 2]>,
    /// It is the same as before, but goes there again, as Google may change it by itself.
    pub(super) again: bool,
}

pub(super) struct Outgoing {
    pub(super) changes: Vec<Change>,
    // What this canvas has seen of the spreadsheet, and the tabs whose table was deleted here.
    // It no longer follows those, so what they hold doesn't matter.
    pub(super) seen: Snapshot,
    pub(super) deleted: HashSet<Uuid>,
    /// A table that gets a tab of its own, and that all changes are about.
    pub(super) new: Option<Tab>,
    /// The tabs whose rows or columns change places first. All changes are about the places they
    /// have then.
    pub(super) turns: Vec<Turned>,
}

impl Outgoing {
    pub(super) fn is_empty(&self) -> bool {
        self.changes.is_empty() && self.turns.is_empty()
    }

    /// The order each tab has afterwards.
    pub(super) fn turning(&self) -> Vec<(i32, Places)> {
        let turns = self.turns.iter();
        turns.map(|t| (t.tab, t.places.clone())).collect()
    }

    /// The same number for the same edits.
    pub(super) fn key(&self) -> u64 {
        let mut hash = std::hash::DefaultHasher::new();
        for change in &self.changes {
            let Change {
                tab, at, to, note, ..
            } = change;
            format!("{tab} {at:?} {to:?} {note:?}").hash(&mut hash);
        }
        for turned in &self.turns {
            format!("{} {:?}", turned.tab, turned.orders).hash(&mut hash);
        }
        hash.finish()
    }
}

impl Change {
    /// Whether a tab has the note this change is about, as it was before or will be after.
    fn noted(&self, tab: Option<&Tab>, after: bool) -> bool {
        let at = Pos::new(self.at.0, self.at.1);
        let note = self
            .note
            .as_ref()
            .map(|notes| notes[usize::from(after)].as_deref());
        note.is_none_or(|note| tab.and_then(|tab| merge::note(tab, at)) == note)
    }

    fn value(&self) -> bool {
        self.again || meaning(&self.from) != meaning(&self.to)
    }

    // Google can't leave the number of decimals open, as this app does for 1E-8. An empty cell
    // shows no format, and past the last value Google wouldn't say it has one.
    fn format(&self) -> bool {
        if crate::engine::numeral::Numeral::of(self.to.1.format).is_some() {
            return false;
        }
        let (format, places) = number(&self.to);
        let open = matches!(format, Format::Number | Format::Currency | Format::Percent);
        // Only its format says that something like 007 is text.
        let text = self.value() && format == Format::Text;
        // A cell with something to click has no other format in this app.
        let from = match control(&self.from) {
            Some(_) => (Format::Auto, None),
            None => number(&self.from),
        };
        !controls::known(self.to.1.format)
            && !self.to.0.is_empty()
            && (!open || places.is_some())
            && (text || from != number(&self.to))
    }

    /// Whether a checkbox or a list of choices came, went or is another one.
    fn control(&self) -> bool {
        control(&self.from) != control(&self.to)
    }

    pub(super) fn looks(&self) -> impl Iterator<Item = Look> {
        looks::changed(&self.from.1, &self.to.1)
    }

    /// Whether there is more to it than a look.
    pub(super) fn content(&self) -> bool {
        self.value() || self.format() || self.control()
    }

    /// Whether Google could hold this version: something about it is new, and no formula that
    /// uses a table or function only this app has.
    pub(super) fn possible(&self) -> bool {
        let input = &self.to.0;
        (self.content() || self.looks().next().is_some())
            && !input.contains([ONLY_HERE, MISSING])
            && (!meaning(&self.to).0 || returns(input))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Sent {
    /// Google held something new, so nothing was written.
    Stale,
    /// How many cells Google now holds as they are here, how many were left alone because Google
    /// calculates them, and how many formulas come out differently there.
    Done {
        sent: usize,
        calculated: usize,
        differ: usize,
        /// How many tabs have their rows and columns in another order now.
        turned: usize,
    },
}

impl Sent {
    pub(super) fn message(self) -> String {
        let Self::Done {
            sent,
            calculated,
            differ,
            turned,
        } = self
        else {
            return STALE.into();
        };
        let cells = count(sent + differ, "cell");
        let mut said = match (turned, sent + differ) {
            (0, _) => format!("Sent {cells} to Google Sheets."),
            (1, 0) => "Google Sheets has the new order now.".into(),
            (_, 0) => format!("Google Sheets has the new order of {turned} tables now."),
            _ => format!("Sent the new order and {cells} to Google Sheets."),
        };
        if calculated > 0 {
            let cells = count(calculated, "cell");
            said += &format!(" Skipped {cells} that Google calculates.");
        }
        if differ > 0 {
            let formulas = count(differ, "formula");
            said += &format!(" Google shows another result for {formulas}.");
        }
        said
    }
}

impl Import {
    fn notes(&self, change: &Change) -> Option<&Notes> {
        let mut tabs = self.tabs.iter().zip(&self.notes);
        let tab = tabs.find(|(t, _)| t.sheet_id == Some(change.tab));
        tab.map(|(_, notes)| notes)
    }

    fn calculates(&self, change: &Change) -> bool {
        let notes = self.notes(change);
        notes.is_some_and(|notes| notes.calculated.contains(&change.at))
    }

    /// Whether Google has this formula but shows another result for it.
    fn differs(&self, change: &Change) -> bool {
        let formula = self
            .notes(change)
            .and_then(|notes| notes.differ.get(&change.at));
        formula.is_some_and(|input| meaning(&(input.clone(), change.to.1)) == meaning(&change.to))
    }

    // The same tabs under the same names, holding what the canvas last saw. A cell Google works
    // out by itself can change at any time. Both are in the order they have here.
    fn holds(&self, out: &Outgoing) -> bool {
        let seen = order::here(&out.seen.tables, &out.turns);
        let (none, blank) = (Vec::new(), Content::default());
        let same = |(now, notes): (&Tab, &Notes)| {
            let find = |t: &&Tab| t.sheet_id == now.sheet_id && t.name == now.name;
            let Some(then) = seen.iter().find(find) else {
                return false;
            };
            // A color that is another one there can still be the same here.
            let finer = out.changes.iter().filter(|c| now.sheet_id == Some(c.tab));
            let finer = finer.flat_map(|c| {
                let there = looks::finer_changes(then, now, c.at);
                c.looks().filter(move |look| there.contains(look))
            });
            let finer = finer.count() == 0;
            let mut ours = out.changes.iter().filter(|c| now.sheet_id == Some(c.tab));
            let notes_same = ours.all(|c| c.noted(Some(now), false));
            let (now, seen) = (cells(now, &none), cells(then, &none));
            out.deleted.contains(&then.id)
                || finer
                    && notes_same
                    && now.keys().chain(seen.keys()).all(|at| {
                        let [a, b] = [&now, &seen].map(|cells| cells.get(at).unwrap_or(&blank));
                        // Google changes its values by itself, but not how the cell looks.
                        let same_look = || looks::changed(&a.1, &b.1).next().is_none();
                        alike(a, b) || (notes.calculated.contains(at) && same_look())
                    })
        };
        self.tabs.len() == out.seen.tables.len() && self.tabs.iter().zip(&self.notes).all(same)
    }
}

pub(super) fn send(
    out: &Outgoing,
    mut read: impl FnMut() -> Result<Import>,
    write: impl FnOnce(&Value) -> Result<()>,
) -> Result<(Import, Sent)> {
    let mut now = read()?;
    let (moves, was) = (order::requests(&out.turns, &now), now.turn(&out.turns));
    if !now.holds(out) {
        if let Some(was) = was {
            (now.tabs, now.notes) = was;
        }
        return Ok((now, Sent::Stale));
    }
    let moves = moves?;
    if let Some(new) = &out.new {
        adding::with(&mut now, new)?;
    }
    // The look of a cell Google calculates is still its own, and so is its note.
    let mut calculated = 0;
    let sent = out.changes.iter().filter_map(|c| {
        let mut c = c.clone();
        if c.content() && now.calculates(&c) {
            calculated += usize::from(!c.again);
            c.note.as_ref()?;
            c.to.clone_from(&c.from);
        }
        Some(c)
    });
    let sent: Vec<_> = sent.collect();
    let sent: Vec<_> = sent.iter().collect();
    if sent.is_empty() && out.new.is_none() && moves.is_empty() {
        let (sent, differ, turned) = (0, 0, 0);
        let done = Sent::Done {
            sent,
            calculated,
            differ,
            turned,
        };
        return Ok((now, done));
    }
    let mut all = out.new.as_ref().map_or_else(Vec::new, adding::requests);
    all.extend(requests(&sent, &now, &out.turns, moves)?);
    write(&json!({ "requests": all })).map_err(|error| match error {
        api::REFUSED if !out.turns.is_empty() => order::HELD,
        error => error,
    })?;
    // From here on Google has the changes, whatever happens next.
    let mut after = read().map_err(|_| UNSURE)?;
    after.turned = out.turning();
    let tab = |t: &Tab| (t.sheet_id, cells(t, &Vec::new()));
    let tabs: HashMap<_, _> = after.tabs.iter().map(tab).collect();
    let blank = Content::default();
    let arrived = |c: &&&Change| {
        let tab = tabs.get(&Some(c.tab));
        let cell = tab.and_then(|t| t.get(&c.at)).unwrap_or(&blank);
        (!c.value() || meaning(cell) == meaning(&c.to))
            && (!c.format() || number(cell) == number(&c.to))
            && (!c.control() || control(cell) == control(&c.to))
            && c.looks().all(|look| look.same(&cell.1, &c.to.1))
            && c.noted(after.tabs.iter().find(|t| t.sheet_id == Some(c.tab)), true)
    };
    // Google has the formula, but its value came back because it isn't the one here.
    let edits = sent.iter().filter(|c| !c.again);
    let (differ, sent): (Vec<_>, Vec<_>) = edits.partition(|c| after.differs(c));
    let (differ, sent) = (differ.len(), sent.iter().filter(arrived).count());
    let done = Sent::Done {
        sent,
        calculated,
        differ,
        turned: out.turns.len(),
    };
    Ok((after, done))
}

pub(super) fn requests(
    changes: &[&Change],
    now: &Import,
    turns: &[Turned],
    moves: Vec<Value>,
) -> Result<Vec<Value>> {
    const GONE: &str = "A formula reads a table that isn’t in Google Sheets, so nothing was sent.";
    // Google's grid can end before a cell added here, or before one that a formula reads.
    let mut sizes = HashMap::<_, (u32, u32)>::new();
    for c in changes {
        let mut reach = |tab, (cols, rows): (u32, u32)| {
            let size = sizes.entry(tab).or_default();
            *size = (size.0.max(cols), size.1.max(rows));
        };
        reach(Some(c.tab), (c.at.0 + 1, c.at.1 + 1));
        for r in names::references(&c.to.0)
            .iter()
            .filter(|_| meaning(&c.to).0)
        {
            let name = r.name.as_deref();
            let tab = now
                .tabs
                .iter()
                .find(|t| name.is_some_and(|n| names::same(&t.name, n)));
            let tab = tab.map_or(Some(c.tab), |t| t.sheet_id);
            reach(tab, formula::extent(&r.reference));
        }
    }
    for turned in turns {
        let (cols, rows) = order::sizes(turned);
        let size = sizes.entry(Some(turned.tab)).or_default();
        *size = (size.0.max(cols), size.1.max(rows));
    }
    let mut out = Vec::new();
    for (tab, notes) in now.tabs.iter().zip(&now.notes) {
        let (cols, rows) = sizes.get(&tab.sheet_id).copied().unwrap_or_default();
        let mut grow = |dimension: &str, needed: u32, has: u32| {
            if needed > has {
                let (id, more) = (tab.sheet_id, needed - has);
                out.push(json!({"appendDimension":
                    {"sheetId": id, "dimension": dimension, "length": more}}));
            }
        };
        grow("COLUMNS", cols, notes.grid.0);
        grow("ROWS", rows, notes.grid.1);
    }
    // First everything goes to its place. What is written after that is about those places.
    out.extend(moves);
    // Cells that only get the same look go together, as when someone colors a whole table.
    let mut looks = BTreeMap::<_, BTreeSet<(u32, u32)>>::new();
    for change in changes {
        let (data, fields) = cell(change, now).ok_or(GONE)?;
        let (col, row) = change.at;
        if !change.content() && change.note.is_none() {
            let same = (change.tab, fields.join(","), data.to_string());
            looks.entry(same).or_default().insert((row, col));
            continue;
        }
        out.push(json!({"updateCells": {
            "start": {"sheetId": change.tab, "rowIndex": row, "columnIndex": col},
            "rows": [{"values": [data]}],
            "fields": fields.join(",")
        }}));
    }
    for ((tab, fields, data), places) in looks {
        let data: Value = serde_json::from_str(&data).unwrap_or_default();
        for [left, right, top, bottom] in areas(&places) {
            out.push(json!({"repeatCell": {
                "range": {
                    "sheetId": tab,
                    "startRowIndex": top, "endRowIndex": bottom + 1,
                    "startColumnIndex": left, "endColumnIndex": right + 1
                },
                "cell": data,
                "fields": fields
            }}));
        }
    }
    Ok(out)
}

/// Rectangles that cover exactly these cells, given by row and column: first and last column,
/// then first and last row.
pub(super) fn areas(places: &BTreeSet<(u32, u32)>) -> Vec<[u32; 4]> {
    let mut done: Vec<[u32; 4]> = Vec::new();
    let mut open: Vec<[u32; 4]> = Vec::new();
    let mut close = |run: [u32; 4], open: &mut Vec<[u32; 4]>| {
        let [left, right, row, _] = run;
        let above = |area: &&mut [u32; 4]| area[..2] == [left, right] && area[3] + 1 == row;
        match open.iter_mut().find(above) {
            Some(area) => area[3] = row,
            None => open.push(run),
        }
        let old = open.extract_if(.., |area| area[3] + 1 < row);
        done.extend(old);
    };
    let mut run: Option<[u32; 4]> = None;
    for &(row, col) in places {
        match &mut run {
            Some([_, right, on, _]) if *on == row && *right + 1 == col => *right = col,
            _ => {
                if let Some(run) = run.replace([col, col, row, row]) {
                    close(run, &mut open);
                }
            }
        }
    }
    if let Some(run) = run {
        close(run, &mut open);
    }
    done.extend(open);
    done
}

fn cell(change: &Change, now: &Import) -> Option<(Value, Vec<&'static str>)> {
    let to = &change.to;
    let title = |name: &str| {
        let i = now.tabs.iter().position(|t| names::same(&t.name, name))?;
        Some(now.file.tabs[i].clone())
    };
    let mut data = json!({});
    let mut fields = Vec::new();
    if change.value() {
        fields.push("userEnteredValue");
        let entered = match meaning(to) {
            (true, _) => Some(json!({"formulaValue": in_google(&to.0, title)?})),
            (_, CellValue::Num(n)) => Some(json!({"numberValue": n})),
            (_, CellValue::Bool(b)) => Some(json!({"boolValue": b})),
            // An apostrophe typed first only says that this is text.
            (_, CellValue::Text(text)) => Some(json!({"stringValue": &*text})),
            _ => None,
        };
        // Without a value, the cell is cleared.
        if let Some(entered) = entered {
            data["userEnteredValue"] = entered;
        }
    }
    if change.format() {
        fields.push("userEnteredFormat.numberFormat");
        if let Some((kind, pattern)) = pattern(to) {
            data["userEnteredFormat"]["numberFormat"] = json!({"type": kind, "pattern": pattern});
        }
    }
    if change.control() {
        fields.push("dataValidation");
        if let Some(rule) = rule(change, now) {
            data["dataValidation"] = rule;
        }
    }
    for look in change.looks() {
        fields.extend(look.fields());
        look.write(&to.1, &mut data);
    }
    if let Some([_, note]) = &change.note {
        // Without one, Google's goes away.
        fields.push("note");
        if let Some(note) = note {
            data["note"] = json!(note);
        }
    }
    Some((data, fields))
}

/// Google's checkbox, or its list of choices, which still takes other text as this app does. What
/// else someone chose for a list there, such as a hint, stays.
fn rule(change: &Change, now: &Import) -> Option<Value> {
    let format = control(&change.to)?;
    let condition = match format {
        Format::Menu(own) => {
            let choices = own.text().split('\n');
            let choices = choices.map(|c| json!({ "userEnteredValue": c }));
            json!({"type": "ONE_OF_LIST", "values": choices.collect::<Vec<_>>()})
        }
        _ => json!({"type": "BOOLEAN"}),
    };
    let old = now
        .notes(change)
        .and_then(|notes| notes.accepts.get(&change.at));
    let old = old.filter(|old| old["condition"]["type"] == condition["type"]);
    let new = || json!({"strict": format == Format::Checkbox, "showCustomUi": true});
    let mut rule = old.cloned().unwrap_or_else(new);
    rule["condition"] = condition;
    Some(rule)
}

/// The number format that shows what this canvas shows, and that reads back as the same one.
fn pattern(content: &Content) -> Option<(&'static str, String)> {
    let (format, decimals) = number(content);
    let places = match decimals {
        None | Some(0) => String::new(),
        Some(n) => format!(".{}", "0".repeat(n.into())),
    };
    Some(match format {
        Format::Auto | Format::Checkbox | Format::Rating | Format::Menu(_) => return None,
        Format::Number => ("NUMBER", format!("#,##0{places}")),
        Format::Currency => ("CURRENCY", format!("\"$\"#,##0{places}")),
        Format::Percent => ("PERCENT", format!("0{places}%")),
        Format::Text => ("TEXT", "@".into()),
        Format::Date => match meaning(content).1 {
            CellValue::Num(n) if n.fract() != 0.0 => ("DATE_TIME", "mmm d, yyyy h:mm am/pm".into()),
            _ => ("DATE", "mmm d, yyyy".into()),
        },
        Format::Custom(own) => {
            let codes = own.text().to_lowercase();
            let kind = match own.kind() {
                _ if own.scientific() => "SCIENTIFIC",
                Format::Currency => "CURRENCY",
                Format::Percent => "PERCENT",
                Format::Date if !codes.contains(['y', 'd']) && codes.contains(['h', 's']) => "TIME",
                Format::Date if codes.contains(['h', 's']) => "DATE_TIME",
                Format::Date => "DATE",
                _ => "NUMBER",
            };
            (kind, own.text().into())
        }
    })
}

/// `Net sales::A1` is `'Net sales'!A1` in Google. `title` is what Google calls a table.
fn in_google(input: &str, title: impl Fn(&str) -> Option<String>) -> Option<String> {
    let mut out = input.to_owned();
    for r in names::references(input).into_iter().rev() {
        let Some(name) = &r.name else { continue };
        let title = title(name)?.replace('\'', "''");
        let (_, address) = input[r.span.clone()].rsplit_once("::")?;
        out.replace_range(r.span, &format!("'{title}'!{}", address.trim_start()));
    }
    Some(out)
}

/// Whether this formula would come back from Google as a formula. Otherwise the next update
/// would find a value in its place.
fn returns(input: &str) -> bool {
    let names = names::references(input).into_iter().filter_map(|r| r.name);
    let names: Vec<_> = names.map(|name| (name.clone(), name)).collect();
    in_google(input, |name| Some(name.into()))
        .is_some_and(|google| formula::translate(&google, &names).is_some())
}
