//! Categories keep the rows of a table together by the values of a column, with a summary row above
//! each group. A summary row is no row of the table: it is room above the first row of its group,
//! drawn into. So cells keep their addresses, and formulas, the selection and exports go on working
//! with the rows themselves.

mod commands;
mod panel;
mod regroup;
pub(super) mod summary;

pub(super) use commands::named;
pub(super) use panel::section;
pub(super) use regroup::{LINKED, Shift};

use super::pivot::{Every, How, Key, Source, Tally};
use super::{Project, Table, view::CELL_H};
use crate::engine::{Format, Pos, Style, Value, value};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::{Arc, OnceLock};

pub(super) const MOST: usize = 3;
pub(super) const BLANK: &str = "(Blank)";
/// The spans of time that dates can be grouped by.
pub(super) const SPANS: [Every; 5] = [
    Every::Day,
    Every::Week,
    Every::Month,
    Every::Quarter,
    Every::Year,
];

/// How a table groups its rows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Categories {
    /// Turned off, they are kept for later.
    pub(super) off: bool,
    /// The outermost one first.
    pub(super) levels: Vec<Level>,
    /// The groups whose rows are out of sight, each by the values of its levels.
    pub(super) collapsed: BTreeSet<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Level {
    pub(super) col: u32,
    pub(super) descending: bool,
    /// How much time a group covers in a column of dates.
    pub(super) every: Every,
    /// What its summary rows show below which column.
    pub(super) sums: BTreeMap<u32, Show>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Show {
    Subtotal,
    Average,
    Minimum,
    Maximum,
    Count,
}

impl Show {
    pub(super) const ALL: [Self; 5] = [
        Self::Subtotal,
        Self::Average,
        Self::Minimum,
        Self::Maximum,
        Self::Count,
    ];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Subtotal => "Subtotal",
            Self::Average => "Average",
            Self::Minimum => "Minimum",
            Self::Maximum => "Maximum",
            Self::Count => "Count",
        }
    }

    fn how(self) -> How {
        match self {
            Self::Subtotal => How::Sum,
            Self::Average => How::Average,
            Self::Minimum => How::Min,
            Self::Maximum => How::Max,
            Self::Count => How::Count,
        }
    }
}

/// The values of a group and of those around it, from the outermost level on.
type Path = Arc<[String]>;

/// The groups of a table as its rows stand, found again after every change.
#[derive(Clone, Debug, Default)]
pub(super) struct Sections {
    /// From the top down, each one before those inside it.
    pub(super) list: Vec<Group>,
    /// Which of them have a summary row, and above which row.
    heads: Vec<(u32, usize)>,
    /// Which rows are inside collapsed groups, if any are.
    folded: Vec<bool>,
    /// Some rows aren't where their values belong.
    scattered: bool,
    /// The selected row has a new value, and the group of that is collapsed.
    entered: bool,
    /// Whether both have been seen to.
    tried: OnceLock<()>,
    /// The group of each row when all were last in place, for as long as they aren't. A new row
    /// had none.
    homes: Option<BTreeMap<u32, Path>>,
    /// The rows that can't go to their group, and which one that is.
    held: BTreeMap<u32, Path>,
}

impl Sections {
    /// Whether rows are about to move to their groups, or one is about to be shown there.
    fn waiting(&self) -> bool {
        (self.scattered || self.entered) && self.tried.get().is_none()
    }

    /// Whether the selected row is about to be shown in a group that is collapsed.
    pub(super) fn opens(&self) -> bool {
        self.entered && self.tried.get().is_none()
    }

    fn folds(&self, row: u32) -> bool {
        self.folded.get(row as usize).copied().unwrap_or(false)
    }

    /// The group of each row as they stand.
    fn paths(&self) -> BTreeMap<u32, Path> {
        let mut paths = BTreeMap::new();
        // The groups inside another one come later, and have the last word.
        for group in &self.list {
            let path = Path::from(group.path.as_slice());
            paths.extend(group.rows.clone().map(|row| (row, path.clone())));
        }
        paths
    }

    fn homes(&self) -> BTreeMap<u32, Path> {
        self.homes.clone().unwrap_or_else(|| self.paths())
    }

    /// The rows that have come to another group since all were in place, and which one that is.
    fn changed(&self) -> BTreeMap<u32, Path> {
        let Some(homes) = &self.homes else {
            return BTreeMap::new();
        };
        let mut paths = self.paths();
        paths.retain(|row, path| homes.get(row) != Some(path));
        paths
    }

    /// Those of them that nobody has tried to move there yet.
    fn fresh(&self) -> BTreeMap<u32, Path> {
        let mut fresh = self.changed();
        fresh.retain(|row, path| self.held.get(row) != Some(path));
        fresh
    }
}

#[derive(Clone, Debug)]
pub(super) struct Group {
    pub(super) level: usize,
    pub(super) rows: Range<u32>,
    /// The values of its levels, as `Categories::collapsed` has them.
    pub(super) path: Vec<String>,
    pub(super) name: String,
    /// How many of its rows would show if it isn't collapsed.
    pub(super) count: u32,
    pub(super) collapsed: bool,
    /// It is inside a collapsed one.
    inside: bool,
    pub(super) sums: BTreeMap<u32, Sum>,
}

/// What a table shows below its column letters, from the top down.
#[derive(Clone, Copy)]
pub(super) enum Part {
    Row(u32),
    /// The summary row of a group, and the first row of that.
    Summary(usize, u32),
}

/// What a summary row shows below a column.
#[derive(Clone, Debug)]
pub(super) struct Sum {
    pub(super) value: Value,
    pub(super) shown: String,
    look: Style,
}

impl Categories {
    pub(super) fn on(&self) -> bool {
        !self.off && !self.levels.is_empty()
    }

    pub(super) fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// What someone could have made in a table with this many columns.
    pub(super) fn sound(mut self, cols: u32) -> Self {
        let mut seen = BTreeSet::new();
        self.moved(|col| (col < cols).then_some(col));
        self.levels.retain(|level| seen.insert(level.col));
        self.levels.truncate(MOST);
        for level in &mut self.levels {
            if !SPANS.contains(&level.every) {
                level.every = Every::Day;
            }
        }
        let levels = self.levels.len();
        self.regrouped(levels);
        self
    }

    /// Follows its columns where they went, and forgets those that are gone.
    pub(super) fn moved(&mut self, to: impl Fn(u32) -> Option<u32>) {
        for n in (0..self.levels.len()).rev() {
            match to(self.levels[n].col) {
                Some(col) => self.levels[n].col = col,
                None => self.remove(n),
            }
        }
        for level in &mut self.levels {
            let sums = std::mem::take(&mut level.sums).into_iter();
            level.sums = sums
                .filter_map(|(col, show)| Some((to(col)?, show)))
                .collect();
        }
    }

    pub(super) fn remove(&mut self, level: usize) {
        self.levels.remove(level);
        self.regrouped(level);
    }

    /// Forgets which groups are collapsed from this level on, where they are other ones now.
    pub(super) fn regrouped(&mut self, level: usize) {
        self.collapsed.retain(|path| path.len() <= level);
    }

    fn compare(&self, a: &[Key], b: &[Key]) -> Ordering {
        let mut levels = self.levels.iter().zip(a.iter().zip(b));
        let order = levels.find_map(|(level, (a, b))| {
            let way = match level.descending {
                true => b.cmp(a),
                false => a.cmp(b),
            };
            let way = a.is_blank().cmp(&b.is_blank()).then(way);
            way.is_ne().then_some(way)
        });
        order.unwrap_or(Ordering::Equal)
    }
}

impl Table {
    /// Whether its rows are in groups.
    pub(super) fn categorized(&self) -> bool {
        self.categories.on() && self.pivot.is_none()
    }

    /// The rows between the headings and what closes the table.
    pub(super) fn body(&self) -> Range<u32> {
        let first = u32::from(self.sheet.header || self.freeze_row);
        first..self.closing_row().unwrap_or(self.rows).max(first)
    }

    /// Whether a row is inside a collapsed group.
    pub(super) fn folded(&self, row: u32) -> bool {
        self.sections.folds(row)
    }

    pub(super) fn has_folded(&self) -> bool {
        !self.sections.folded.is_empty()
    }

    /// How much room summary rows take up to a row, with those above it.
    pub(super) fn summaries(&self, row: u32) -> f32 {
        let heads = &self.sections.heads;
        heads.partition_point(|(first, _)| *first <= row) as f32 * CELL_H
    }

    /// The room for the summary rows that a blank row at the end would come with.
    pub(super) fn blank_summaries(&self) -> f32 {
        let last = self.sections.list.last();
        let last = last.filter(|group| group.rows.end == self.rows);
        let new = last.map_or(0, |group| {
            let blank = group.path.iter().take_while(|value| value.is_empty());
            group.path.len() - blank.count()
        });
        new as f32 * CELL_H
    }

    /// The groups with a summary row, and which row that is above.
    pub(super) fn heads(&self) -> impl Iterator<Item = (u32, usize, &Group)> {
        let heads = self.sections.heads.iter();
        heads.map(|&(row, n)| (row, n, &self.sections.list[n]))
    }

    /// What can be seen of the table, each with its top and its height.
    pub(super) fn parts(&self) -> Vec<(Part, f32, f32)> {
        let (mut parts, mut bottom) = (vec![], 0.0);
        let mut put = |part: Part, height: f32| {
            parts.push((part, bottom, height));
            bottom += height;
        };
        let mut heads = self.sections.heads.iter().peekable();
        for row in 0..self.rows {
            while let Some((_, n)) = heads.next_if(|(first, _)| *first == row) {
                put(Part::Summary(*n, row), CELL_H);
            }
            if self.row_visible(row) {
                put(Part::Row(row), self.height(row));
            }
        }
        parts
    }

    /// The names of each group, from the outermost level on.
    pub(super) fn group_names(&self) -> Vec<(Vec<&str>, &Group)> {
        let mut names: Vec<&str> = vec![];
        let list = self.sections.list.iter();
        list.map(|group| {
            names.truncate(group.level);
            names.push(&group.name);
            (names.clone(), group)
        })
        .collect()
    }

    /// Lets rows keep what is known about their groups where they go now.
    pub(super) fn carry_groups(&mut self, to: impl Fn(u32) -> Option<u32>) {
        if self.sections.list.is_empty() {
            return;
        }
        let carried = |rows: BTreeMap<u32, Path>| {
            let rows = rows.into_iter();
            rows.filter_map(|(row, path)| Some((to(row)?, path)))
                .collect()
        };
        let sections = Arc::make_mut(&mut self.sections);
        sections.homes = Some(carried(sections.homes()));
        sections.held = carried(std::mem::take(&mut sections.held));
    }

    /// The innermost group a row is in.
    pub(super) fn group_of(&self, row: u32) -> Option<&Group> {
        let list = &self.sections.list;
        let begun = list.partition_point(|group| group.rows.start <= row);
        let group = begun.checked_sub(1).map(|last| &list[last]);
        group.filter(|group| group.rows.contains(&row))
    }
}

impl Project {
    fn source(&self, i: usize, col: u32) -> Source<'_> {
        Source {
            t: &self.tables[i],
            i,
            results: &self.results,
            cols: vec![col],
            span: None,
        }
    }

    /// What decides which groups each row is in, from the outermost level on.
    fn group_keys(&self, i: usize) -> Vec<(u32, Vec<Key>)> {
        let t = &self.tables[i];
        let levels = t.categories.levels.iter();
        let levels: Vec<_> = levels.map(|l| (l, self.source(i, l.col))).collect();
        let key = |level: &Level, source: &Source, row: u32| {
            let key = source.key_every(level.col, level.every, row);
            let boxed = || self.results.format(i, Pos::new(level.col, row)) == Format::Checkbox;
            match key.is_blank() && boxed() {
                // It looks like one that isn't checked.
                true => Key::new(Value::Bool(false)),
                false => key,
            }
        };
        let keys = |row| {
            let keys = levels.iter().map(|(l, source)| key(l, source, row));
            (row, keys.collect())
        };
        t.body().map(keys).collect()
    }

    /// The name of the group that a row with this key begins.
    fn group_name(&self, i: usize, level: &Level, key: &Key, row: u32) -> String {
        if key.is_blank() {
            return BLANK.into();
        }
        if let Some(span) = level.every.label(key) {
            return span;
        }
        let at = Pos::new(level.col, row);
        let value = self.results.value(i, at);
        match (self.results.format(i, at), &value) {
            (Format::Checkbox, Value::Bool(true)) => "Checked".into(),
            (Format::Checkbox, Value::Bool(false) | Value::Empty) => "Not Checked".into(),
            (Format::Rating, Value::Num(0.0)) => "No Stars".into(),
            (Format::Rating, Value::Num(1.0)) => "1 Star".into(),
            (Format::Rating, Value::Num(n)) => format!("{n} Stars"),
            _ => {
                let shown = self.results.display(i, at);
                let shown: Vec<_> = shown.split_whitespace().collect();
                match shown.is_empty() {
                    // Its format shows nothing.
                    true => value::display(&value, Format::Auto, None),
                    false => shown.join(" "),
                }
            }
        }
    }

    /// Finds the groups of every table with categories.
    pub(super) fn refresh_sections(&mut self) {
        for i in 0..self.tables.len() {
            let t = &self.tables[i];
            let mut sections = match t.categorized() && self.results.ready() {
                true => self.sections(i),
                false => Sections::default(),
            };
            let row = self.active.1.row;
            let folded = self.active.0 == i && sections.folds(row);
            if sections.scattered || folded {
                let levels = t.categories.levels.len();
                // The first groups, or those by fewer columns than before, are new for all rows.
                let known = |homes: &BTreeMap<_, Path>| {
                    let mut homes = homes.values();
                    homes.next().is_some_and(|home| home.len() == levels)
                };
                sections.homes = Some(t.sections.homes()).filter(known);
                sections.held = t.sections.held.clone();
                sections.entered = folded && sections.fresh().contains_key(&row);
            }
            if !sections.scattered {
                (sections.homes, sections.held) = Default::default();
            }
            self.tables[i].sections = Arc::new(sections);
        }
    }

    fn sections(&self, i: usize) -> Sections {
        let t = &self.tables[i];
        let mut s = Sections::default();
        let mut open: Vec<usize> = vec![];
        let mut before: Option<Vec<Key>> = None;
        for (row, keys) in self.group_keys(i) {
            let same = before.as_ref().map_or(0, |before| {
                let pairs = keys.iter().zip(before);
                pairs.take_while(|(a, b)| a == b).count()
            });
            let order = before.map(|before| t.categories.compare(&before, &keys));
            s.scattered |= order == Some(Ordering::Greater);
            open.truncate(same);
            for level in same..keys.len() {
                let path: Vec<_> = keys[..=level].iter().map(Key::id).collect();
                let outer = open.last().map(|n: &usize| &s.list[*n]);
                let inside = outer.is_some_and(|outer| outer.collapsed || outer.inside);
                open.push(s.list.len());
                s.list.push(Group {
                    level,
                    rows: row..row,
                    collapsed: t.categories.collapsed.contains(&path),
                    path,
                    name: self.group_name(i, &t.categories.levels[level], &keys[level], row),
                    count: 0,
                    inside,
                    sums: BTreeMap::new(),
                });
            }
            for n in &open {
                s.list[*n].rows.end = row + 1;
                s.list[*n].count += u32::from(t.row_shown(row));
            }
            let inner = open.last().map(|n| &s.list[*n]);
            if inner.is_some_and(|group| group.collapsed || group.inside) {
                s.folded.resize(t.rows as usize, false);
                s.folded[row as usize] = true;
            }
            before = Some(keys);
        }
        let mut looks = BTreeMap::new();
        for (n, group) in s.list.iter_mut().enumerate() {
            if group.count == 0 || group.inside {
                continue;
            }
            s.heads.push((group.rows.start, n));
            for (&col, &show) in &t.categories.levels[group.level].sums {
                let look = looks
                    .entry(col)
                    .or_insert_with(|| self.source(i, col).numbers(col));
                group
                    .sums
                    .insert(col, self.sum(i, group.rows.clone(), col, show, look));
            }
        }
        s
    }

    fn sum(&self, i: usize, rows: Range<u32>, col: u32, show: Show, look: &Style) -> Sum {
        let source = self.source(i, col);
        let mut tally = Tally::default();
        for row in rows.filter(|row| self.tables[i].row_shown(*row)) {
            tally.add(&source.value(col, row), show.how());
        }
        let look = match show {
            Show::Count => Style {
                format: Format::Number,
                ..Style::default()
            },
            _ => *look,
        };
        let value = tally.result(show.how());
        Sum {
            shown: value::display(&value, look.format, look.decimals),
            value,
            look,
        }
    }

    /// Whether the cells of a column have something that this can summarize.
    pub(super) fn sums_up(&self, i: usize, col: u32, show: Show) -> bool {
        let source = self.source(i, col);
        let rows = || self.tables[i].body();
        match show {
            Show::Count => true,
            Show::Minimum | Show::Maximum => {
                rows().any(|row| matches!(source.value(col, row), Value::Num(_)))
            }
            // A sum of days says nothing.
            Show::Subtotal | Show::Average => {
                source.dates(col).next().is_none()
                    && rows().any(|row| matches!(source.value(col, row), Value::Num(_)))
            }
        }
    }

    pub(super) fn has_dates(&self, i: usize, col: u32) -> bool {
        self.source(i, col).dates(col).next().is_some()
    }

    /// A category by this column, before someone changes anything about it.
    pub(super) fn usual_level(&self, i: usize, col: u32) -> Level {
        let money =
            |c: &u32| *c != col && self.source(i, *c).numbers(*c).format.kind() == Format::Currency;
        let sums = (0..self.tables[i].cols).filter(money);
        Level {
            col,
            descending: false,
            every: match self.source(i, col).usual(col) {
                every if SPANS.contains(&every) => every,
                _ => Every::Day,
            },
            sums: sums.map(|c| (c, Show::Subtotal)).collect(),
        }
    }
}
