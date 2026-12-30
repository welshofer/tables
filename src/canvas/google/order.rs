//! Rows and columns that have other places here than in Google. Both sides are compared in the
//! order they have here. Google gets the moves themselves, so that a whole row or column goes
//! along with everything in it, also what only Google can work out.

use super::grid::Notes;
use super::import::Import;
use super::merge::{Content, Names, cells, meaning};
use super::send::{Change, Outgoing};
use super::{Snapshot, Tab, names};
use crate::canvas::moving::Order;
use crate::canvas::places::Places;
use crate::canvas::{Canvas, Project};
use crate::engine::refs::Reference;
use crate::engine::{Format, Pos, Rect, Splice, Style};
use serde_json::{Value, json};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

type Result<T> = std::result::Result<T, &'static str>;

const MERGED: &str = "Merged cells in Google Sheets hold rows or columns together that are apart here, so nothing was sent. Unmerge them there, or take Google’s order.";
/// Google says no more than that something isn’t possible.
pub(super) const HELD: &str = "Google Sheets didn’t accept the new order of rows or columns, so nothing was sent. Something there may keep them in place, such as a protected range or a filter. You can take Google’s order here.";
const APART: &str = "its rows or columns changed places in Google Sheets";

/// How a table gets the order it has here from the one in Google.
#[derive(Clone, Debug)]
pub(super) struct Turned {
    pub(super) table: Uuid,
    pub(super) tab: i32,
    pub(super) orders: Vec<Order>,
    /// The way back.
    pub(super) back: Vec<Order>,
    /// What its rows and columns are about afterwards.
    pub(super) places: Places,
}

/// Where rows and columns are in Google that have another place here.
#[derive(Clone, Copy, PartialEq)]
enum Whereabouts {
    /// Where they were.
    Before,
    /// Where they are here.
    Here,
    /// Somewhere else, or gone.
    Lost,
}

/// Where a cell is after these moves.
pub(super) fn cell(orders: &[Order], at: Pos) -> Pos {
    orders.iter().fold(at, |at, order| order.cell(at))
}

impl Turned {
    /// How a tab gets an order, if it is another one than it has.
    fn new(old: &Tab, places: &Places) -> Option<Self> {
        let orders = places.since(&old.places);
        let tab = old.sheet_id.filter(|_| !orders.is_empty())?;
        Some(Self {
            table: old.id,
            tab,
            orders,
            back: old.places.since(places),
            places: places.clone(),
        })
    }

    pub(super) fn is_about(&self, tab: &Tab) -> bool {
        tab.sheet_id == Some(self.tab)
    }

    /// The same moves after columns came in.
    pub(super) fn beside(&self, inserted: impl Iterator<Item = Splice>) -> Vec<Order> {
        let mut orders = self.orders.clone();
        for edit in inserted {
            let mut at = edit.at;
            for order in orders.iter_mut().filter(|order| order.cols) {
                (*order, at) = order.beside(at, edit.count as u32);
            }
        }
        orders
    }

    fn at(&self, (col, row): (u32, u32)) -> (u32, u32) {
        let at = cell(&self.orders, Pos::new(col, row));
        (at.col, at.row)
    }

    fn rect(&self, r: Rect) -> Rect {
        self.orders.iter().fold(r, |r, order| order.rect(r))
    }

    fn reference(&self, r: Reference) -> Reference {
        self.orders.iter().fold(r, |r, order| order.reference(r))
    }

    /// The first and the last row or column that goes somewhere else.
    pub(super) fn reach(&self, cols: bool) -> Option<(u32, u32)> {
        let orders = self.orders.iter().filter(|order| order.cols == cols);
        let reach = orders.map(Order::reach);
        reach.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
    }

    /// Whether these cells could be other ones for Google than for this app afterwards, as they
    /// begin or end with something that moves.
    fn is_open(&self, mut r: Rect) -> bool {
        self.orders.iter().any(|order| {
            let (low, high) = match order.cols {
                true => (r.min.col, r.max.col),
                false => (r.min.row, r.max.row),
            };
            let (first, last) = order.reach();
            r = order.rect(r);
            low < high && [low, high].iter().any(|n| (first..=last).contains(n))
        })
    }
}

fn is_formula(input: &str, style: Style) -> bool {
    style.format != Format::Text && input.starts_with('=')
}

/// The tabs that change, by what formulas call them.
struct Followed<'a> {
    own: Option<&'a Turned>,
    named: &'a [(&'a str, &'a Turned)],
}

impl<'a> Followed<'a> {
    fn of(&self, name: Option<&str>) -> Option<&'a Turned> {
        let Some(name) = name else { return self.own };
        let mut named = self.named.iter();
        named.find(|(n, _)| names::same(n, name)).map(|(_, t)| *t)
    }

    fn formula(&self, input: &mut String) {
        if self.own.is_none() && !input.contains("::") {
            return;
        }
        *input = names::followed(input, |r| {
            let turned = self.of(r.name.as_deref());
            turned.map_or(r.reference, |turned| turned.reference(r.reference))
        });
    }
}

impl Tab {
    fn follow(&mut self, turns: &Followed<'_>) {
        for (_, _, input, style) in &mut self.cells {
            if is_formula(input, *style) {
                turns.formula(input);
            }
        }
        let Some(own) = turns.own else { return };
        for (col, row, ..) in &mut self.cells {
            (*col, *row) = own.at((*col, *row));
        }
        self.cells.sort_unstable_by_key(|cell| (cell.0, cell.1));
        for (col, row, _) in &mut self.notes {
            (*col, *row) = own.at((*col, *row));
        }
        self.notes.sort_unstable_by_key(|note| (note.0, note.1));
        if let Some(finer) = &mut self.finer.0 {
            for (col, row, _) in finer.iter_mut() {
                (*col, *row) = own.at((*col, *row));
            }
            finer.sort_unstable_by_key(|cell| (cell.0, cell.1));
        }
        for (col, _) in &mut self.widths {
            *col = own.at((*col, 0)).0;
        }
        self.widths.sort_unstable_by_key(|width| width.0);
        for rule in &mut self.rules {
            let [left, right, top, bottom] = rule.area;
            let area = own.rect(Rect::new(Pos::new(left, top), Pos::new(right, bottom)));
            rule.area = [area.min.col, area.max.col, area.min.row, area.max.row];
        }
        // As far as anything goes that was in it.
        let cols = (0..self.cols).map(|col| own.at((col, 0)).0 + 1);
        let rows = (0..self.rows).map(|row| own.at((0, row)).1 + 1);
        (self.cols, self.rows) = (cols.max().unwrap_or(1), rows.max().unwrap_or(1));
    }
}

impl Notes {
    fn follow(&mut self, turns: &Followed<'_>) {
        self.differ
            .values_mut()
            .for_each(|input| turns.formula(input));
        let Some(own) = turns.own else { return };
        for cells in [&mut self.broken, &mut self.calculated] {
            *cells = cells.iter().map(|at| own.at(*at)).collect();
        }
        fn keys<T>(cells: &mut BTreeMap<(u32, u32), T>, own: &Turned) {
            let old = std::mem::take(cells).into_iter();
            *cells = old.map(|(at, value)| (own.at(at), value)).collect();
        }
        keys(&mut self.values, own);
        keys(&mut self.differ, own);
        keys(&mut self.accepts, own);
        let [rows, cols] = &mut self.hidden;
        *rows = rows.iter().map(|row| own.at((0, *row)).1).collect();
        *cols = cols.iter().map(|col| own.at((*col, 0)).0).collect();
    }
}

fn named<'a>(tabs: &'a [Tab], turns: &'a [Turned]) -> Vec<(&'a str, &'a Turned)> {
    let named = turns.iter().filter_map(|turned| {
        let tab = tabs.iter().find(|tab| tab.sheet_id == Some(turned.tab))?;
        Some((tab.name.as_str(), turned))
    });
    named.collect()
}

fn of(tab: &Tab, turns: &[Turned]) -> Option<usize> {
    turns.iter().position(|t| Some(t.tab) == tab.sheet_id)
}

/// The same tabs in the order their tables have here.
pub(super) fn here<'a>(tabs: &'a [Tab], turns: &[Turned]) -> Cow<'a, [Tab]> {
    if turns.is_empty() {
        return Cow::Borrowed(tabs);
    }
    let mut out = tabs.to_vec();
    let named = named(tabs, turns);
    for tab in &mut out {
        let own = of(tab, turns).map(|i| &turns[i]);
        tab.follow(&Followed { own, named: &named });
    }
    Cow::Owned(out)
}

/// What Google says about these tabs, in the same order as [`here`].
pub(super) fn notes_here<'a>(
    notes: &'a [Notes],
    tabs: &[Tab],
    turns: &[Turned],
) -> Cow<'a, [Notes]> {
    if turns.is_empty() {
        return Cow::Borrowed(notes);
    }
    let mut out = notes.to_vec();
    let named = named(tabs, turns);
    for (notes, tab) in out.iter_mut().zip(tabs) {
        let own = of(tab, turns).map(|i| &turns[i]);
        notes.follow(&Followed { own, named: &named });
    }
    Cow::Owned(out)
}

/// What puts everything in its new place, or why Google wouldn’t do that.
pub(super) fn requests(turns: &[Turned], now: &Import) -> Result<Vec<Value>> {
    let mut out = vec![];
    for turned in turns {
        let tab = of_tab(now, turned.tab);
        let mut merged = tab.map_or(vec![], |notes| notes.merged.clone());
        for order in &turned.orders {
            for area in &mut merged {
                *area = order.whole(*area).ok_or(MERGED)?;
            }
            let [first, last] = order.block;
            // Counted as if they were still where they come from.
            let to = match order.to > first {
                true => order.to + last - first + 1,
                false => order.to,
            };
            out.push(json!({"moveDimension": {
                "source": {
                    "sheetId": turned.tab,
                    "dimension": if order.cols { "COLUMNS" } else { "ROWS" },
                    "startIndex": first, "endIndex": last + 1
                },
                "destinationIndex": to
            }}));
        }
    }
    Ok(out)
}

fn of_tab(import: &Import, tab: i32) -> Option<&Notes> {
    let i = import.tabs.iter().position(|t| t.sheet_id == Some(tab))?;
    import.notes.get(i)
}

/// How many columns and rows a tab needs for these moves.
pub(super) fn sizes(turned: &Turned) -> (u32, u32) {
    let end = |cols| turned.reach(cols).map_or(0, |(_, last)| last + 1);
    (end(true), end(false))
}

/// What is in each row or column, by its place there.
fn lines(tab: &Tab, cols: bool) -> BTreeMap<u32, BTreeMap<u32, String>> {
    let mut out = BTreeMap::<u32, BTreeMap<u32, String>>::new();
    for (col, row, input, style) in tab.cells.iter().filter(|cell| !cell.2.is_empty()) {
        let (line, place) = if cols { (*col, *row) } else { (*row, *col) };
        let cell = format!("{:?}", meaning(&(input.clone(), *style)));
        out.entry(line).or_default().insert(place, cell);
    }
    out
}

/// What more rows than this have in a column doesn’t tell one from another.
const COMMON: usize = 20;

/// Whether these columns and rows are still the same ones in Google, although some cells may be
/// others. If another one is more like it than the one in its place, they aren’t.
fn stay(old: &Tab, new: &Tab, which: [Option<(u32, u32)>; 2]) -> bool {
    [true, false].into_iter().zip(which).all(|(cols, reach)| {
        let Some((first, last)) = reach else {
            return true;
        };
        let (was, now) = (lines(old, cols), lines(new, cols));
        let mut found = HashMap::<_, Vec<u32>>::new();
        for (n, line) in &now {
            for cell in line {
                found.entry(cell).or_default().push(*n);
            }
        }
        was.range(first..=last).all(|(n, line)| {
            let alike = |n: &u32| {
                let other = now.get(n);
                let same = |(at, cell)| other.and_then(|other| other.get(at)) == Some(cell);
                line.iter().filter(|cell| same(*cell)).count()
            };
            let own = alike(n);
            let others = line.iter().filter_map(|cell| found.get(&cell));
            own == line.len()
                || !others
                    .filter(|others| others.len() <= COMMON)
                    .flatten()
                    .any(|other| {
                        let count = alike(other);
                        count > own && count * 2 >= line.len()
                    })
        })
    })
}

impl Import {
    /// Puts everything in the order it has here, and gives back how it was if that is another.
    pub(super) fn turn(&mut self, turns: &[Turned]) -> Option<(Vec<Tab>, Vec<Notes>)> {
        if turns.is_empty() {
            return None;
        }
        let notes = notes_here(&self.notes, &self.tabs, turns).into_owned();
        let tabs = here(&self.tabs, turns).into_owned();
        Some((
            std::mem::replace(&mut self.tabs, tabs),
            std::mem::replace(&mut self.notes, notes),
        ))
    }
}

impl Project {
    fn google_base(&mut self) -> Option<&mut Snapshot> {
        Some(&mut self.google.as_mut()?.baseline.as_mut()?.snapshot)
    }

    /// The tables whose rows or columns have another order than when both sides last agreed.
    pub(super) fn google_turns(&self) -> Vec<Turned> {
        let link = self.google.as_ref();
        let base = link.and_then(|link| link.baseline.as_ref());
        let known = base.map_or(&[][..], |base| &base.snapshot.tables);
        let turns = self.tables.iter().filter_map(|t| {
            let old = known.iter().find(|tab| tab.id == t.id)?;
            Turned::new(old, &t.places)
        });
        turns.collect()
    }

    /// Both sides agree on this order of a tab. Saying it again changes nothing.
    pub(super) fn google_agree_order(&mut self, tab: i32, places: &Places) {
        let Some(base) = self.google_base() else {
            return;
        };
        let i = base.tables.iter().position(|t| t.sheet_id == Some(tab));
        let turned = i.and_then(|i| Turned::new(&base.tables[i], places));
        if let Some((i, turned)) = i.zip(turned) {
            base.tables = here(&base.tables, &[turned]).into_owned();
            base.tables[i].places.clone_from(places);
        }
    }

    /// Where Google has now what has another place here. Columns that came in are known by the
    /// headings of all the others.
    fn google_finds(
        &self,
        import: &Import,
        turned: &Turned,
        inserted: &[(Uuid, Splice)],
    ) -> Option<Whereabouts> {
        let is = |tab: &&Tab| turned.is_about(tab);
        let new = import.tabs.iter().find(is)?;
        let base = self.google.as_ref()?.baseline.as_ref()?;
        let known = &base.snapshot.tables;
        let old = known.iter().find(is)?;
        let mut reach = [true, false].map(|cols| turned.reach(cols));
        let mut inserted = inserted.iter().filter(|(id, _)| *id == turned.table);
        if let Some((_, first)) = inserted.next() {
            let mut old = old.clone();
            for edit in std::iter::once(first).chain(inserted.map(|(_, edit)| edit)) {
                let cells = old.cells.iter_mut();
                cells.for_each(|cell| cell.0 = edit.moved(cell.0).unwrap_or(cell.0));
            }
            reach[0] = None;
            return Some(match stay(&old, new, reach) {
                true => Whereabouts::Before,
                false => Whereabouts::Lost,
            });
        }
        if stay(old, new, reach) {
            return Some(Whereabouts::Before);
        }
        let there = here(known, std::slice::from_ref(turned));
        Some(match stay(there.iter().find(is)?, new, reach) {
            true => Whereabouts::Here,
            false => Whereabouts::Lost,
        })
    }

    /// What became of the order here since Google was last read, before an update. If Google has
    /// it already, there is nothing left to send. If other rows or columns are at these places
    /// there, nobody could tell any more which ones were meant, and the table goes back to the
    /// order of Google. Those tables are named.
    pub(super) fn google_follow_order(
        &mut self,
        import: &Import,
        inserted: impl Fn(&Self, &[Turned]) -> Vec<(Uuid, Splice)>,
    ) -> Vec<String> {
        // What was sent last can be there although the answer never came.
        let link = self.google.as_mut();
        let sent = link.map_or_else(Vec::new, |link| std::mem::take(&mut link.turning));
        for (tab, places) in sent {
            let base = self.google_base();
            let mut tabs = base.iter().flat_map(|base| &base.tables);
            let old = tabs.find(|t| t.sheet_id == Some(tab));
            let turned = old.and_then(|old| Turned::new(old, &places));
            let found = turned.and_then(|turned| self.google_finds(import, &turned, &[]));
            if found == Some(Whereabouts::Here) {
                self.google_agree_order(tab, &places);
            }
        }
        let mut back = vec![];
        let turns = self.google_turns();
        let inserted = inserted(self, &turns);
        for turned in turns {
            match self.google_finds(import, &turned, &inserted) {
                Some(Whereabouts::Here) => self.google_agree_order(turned.tab, &turned.places),
                Some(Whereabouts::Lost) => {
                    let i = self.google_put(turned.table, &turned.back);
                    back.extend(i.map(|i| self.tables[i].name.clone()));
                }
                _ => {}
            }
        }
        if !back.is_empty() {
            self.recalculate();
        }
        back
    }

    /// Moves rows and columns of a table as Google has them, or as they were here before that. The
    /// canvas has to be recalculated then.
    pub(super) fn google_put(&mut self, table: Uuid, orders: &[Order]) -> Option<usize> {
        let i = self.tables.iter().position(|t| t.id == table)?;
        for order in orders {
            self.google_turn(i, order);
        }
        Some(i)
    }

    fn google_turn(&mut self, i: usize, order: &Order) {
        let merges = &self.tables[i].merges;
        let torn = merges.iter().filter(|area| order.whole(*area).is_none());
        let torn: Vec<_> = torn.collect();
        if !torn.is_empty() {
            let t = &mut self.tables[i];
            t.unmerge(&torn);
            t.apart.extend(torn.iter().map(|area| (*area, APART)));
        }
        let merges = self.tables[i].merges.iter();
        let firsts = merges.map(|area| (area.min, order.first(area)));
        let firsts = firsts.filter(|(from, to)| from != to).collect();
        self.carry(i, &firsts);
        self.turn(i, order);
        // What comes back shows, also if the table was made smaller since.
        let (free, (_, last)) = (self.free_columns(), order.reach());
        let t = &mut self.tables[i];
        let used = t.sheet.used();
        match order.cols {
            true => t.cols = t.cols.max(used.0.min(last + 1).min(t.cols + free)),
            false => t.rows = t.rows.max(used.1.min(last + 1)),
        }
        self.reshaped += u64::from(order.cols);
        if self.active.0 == i {
            (self.active.1, self.far) = (order.cell(self.active.1), None);
        }
    }

    /// Formulas with ranges that begin or end with something that moves. Google may read other
    /// cells with them afterwards than this app does, so they go there as they are here.
    pub(super) fn google_again(&self, turns: &[Turned], sent: &[Change]) -> Vec<Change> {
        let link = self.google.as_ref();
        let base = link.and_then(|link| link.baseline.as_ref());
        let Some(base) = base.filter(|_| !turns.is_empty()) else {
            return vec![];
        };
        let known = &base.snapshot.tables;
        let named = named(known, turns);
        let called = Names::new(&self.tables, known, known);
        let capture = Snapshot::capture(self);
        let mut out = vec![];
        for old in known {
            let own = of(old, turns).map(|i| &turns[i]);
            let turns = Followed { own, named: &named };
            let open = |input: &str| {
                names::ranges(input).iter().any(|r| {
                    let turned = turns.of(r.name.as_deref());
                    turned.is_some_and(|turned| turned.is_open(r.reference.rect()))
                })
            };
            let formulas = old.cells.iter().filter(|cell| is_formula(&cell.2, cell.3));
            let formulas = formulas.filter(|cell| open(&cell.2));
            let places: Vec<_> = formulas
                .map(|cell| own.map_or((cell.0, cell.1), |own| own.at((cell.0, cell.1))))
                .collect();
            let mine = capture.tables.iter().find(|tab| tab.id == old.id);
            let (Some(mine), Some(tab)) = (mine.filter(|_| !places.is_empty()), old.sheet_id)
            else {
                continue;
            };
            let mine = cells(mine, &called.here);
            for at in places {
                let there = sent.iter().any(|c| (c.tab, c.at) == (tab, at));
                let content: Option<&Content> = mine.get(&at);
                let content = content.filter(|c| !there && is_formula(&c.0, c.1));
                let change = content.map(|content| Change {
                    tab,
                    at,
                    from: content.clone(),
                    to: content.clone(),
                    note: None,
                    again: true,
                });
                out.extend(change.filter(Change::possible));
            }
        }
        out
    }
}

impl Canvas {
    /// Remembers the order that is about to be sent.
    pub(super) fn google_turning(&mut self, out: Option<&Outgoing>) {
        let turning = out.map(Outgoing::turning).filter(|list| !list.is_empty());
        if let Some((link, turning)) = self.project_mut().google.as_mut().zip(turning) {
            link.turning = turning;
        }
    }
}
