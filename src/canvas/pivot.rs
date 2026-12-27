//! Pivot tables group the rows of another table and summarize them. A pivot table is a table whose
//! cells are worked out again with every change to the canvas, so nobody types over them.

pub(super) mod options;

use super::calc::Results;
use super::layout::{MAX_TABLE_COLS, MAX_TABLE_ROWS};
use super::{Canvas, Project, Table, names};
use crate::engine::functions::{median, variance};
use crate::engine::sheet::DEFAULT_COL_WIDTH;
use crate::engine::value::{ErrorKind, literal_text};
use crate::engine::{Cell, Format, HAlign, Pos, Rect, Sheet, Splice, Style, Value, col_name, date};
use rune::{LiveRegion, Tx};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use uuid::Uuid;

const TOTAL: &str = "Grand Total";
const NO_VALUE: &str = "(blank)";
/// The columns of a pivot table are as wide as their contents at first, up to this.
const WIDE: f32 = 260.0;
pub(super) const FIXED: &str =
    "The cells of a pivot table come from its source. Change them there.";

/// What a pivot table shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Pivot {
    /// The table whose rows it groups.
    pub(super) source: Uuid,
    /// The columns whose values become its rows, and those whose values become its columns.
    pub(super) rows: Vec<Group>,
    pub(super) cols: Vec<Group>,
    pub(super) values: Vec<Measure>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Group {
    pub(super) col: u32,
    #[serde(default)]
    pub(super) every: Every,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Every {
    #[default]
    Unique,
    Day,
    Week,
    Month,
    Quarter,
    Year,
    Weekday,
    Hour,
    #[serde(untagged)]
    Range(f64),
}

impl Every {
    const DATES: [Self; 8] = [
        Self::Unique,
        Self::Day,
        Self::Week,
        Self::Month,
        Self::Quarter,
        Self::Year,
        Self::Weekday,
        Self::Hour,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Unique => "Unique Dates",
            Self::Day => "Day",
            Self::Week => "Week",
            Self::Month => "Month",
            Self::Quarter => "Quarter",
            Self::Year => "Year",
            Self::Weekday => "Weekday",
            Self::Hour => "Hour",
            Self::Range(_) => "Group Numbers by Range",
        }
    }

    fn bucket(self, n: f64) -> Option<f64> {
        if let Self::Range(size) = self {
            let [times, _] = crate::engine::functions::around(n / size, n, size);
            let times = if n < 0.0 && times == 0.0 { -1.0 } else { times };
            let ends = [times * size, (times + 1.0) * size];
            return ends.into_iter().all(f64::is_finite).then_some(times);
        }
        let (y, m, _) = date::civil(n)?;
        Some(match self {
            Self::Unique | Self::Range(_) => return None,
            Self::Day => n.floor(),
            Self::Week => n.floor() - date::weekday(n) as f64,
            Self::Month => date::serial(y, m, 1),
            Self::Quarter => date::serial(y, (m - 1) / 3 * 3 + 1, 1),
            Self::Year => date::serial(y, 1, 1),
            Self::Weekday => date::weekday(n) as f64,
            Self::Hour => n.floor() * 24.0 + (n.rem_euclid(1.0) * 24.0 + 1e-9).floor().min(23.0),
        })
    }

    fn label(self, key: &Key) -> Option<String> {
        if self == Self::Hour
            && let Key(Value::Text(hour), true) = key
        {
            return date::pattern(hour.parse::<f64>().ok()? / 24.0, "h am/pm");
        }
        let Key(Value::Num(n), true) = key else {
            return None;
        };
        match self {
            Self::Unique => None,
            Self::Day => date::pattern(*n, "mmm d, yyyy"),
            Self::Week => date::pattern(*n, "mmmm d, yyyy").map(|s| format!("Week of {s}")),
            Self::Month => date::pattern(*n, "mmmm yyyy"),
            Self::Quarter => date::civil(*n).map(|(y, m, _)| format!("Q{} {y}", (m - 1) / 3 + 1)),
            Self::Year => date::civil(*n).map(|(y, _, _)| y.to_string()),
            Self::Weekday => date::pattern(n + 1.0, "dddd"),
            Self::Hour => date::pattern(n / 24.0, "mmm d, yyyy h am/pm"),
            Self::Range(size) => {
                let number = |n: f64| match n.abs() >= 1e15 {
                    true => n.to_string(),
                    false => crate::engine::value::general(n, 15),
                };
                Some(format!("{}–{}", number(n * size), number((n + 1.0) * size)))
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Measure {
    pub(super) col: u32,
    pub(super) how: How,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum How {
    Sum,
    Count,
    Unique,
    Average,
    Median,
    Min,
    Max,
    Product,
    Deviation,
    Variance,
}

impl How {
    pub(super) const ALL: [Self; 10] = [
        Self::Sum,
        Self::Count,
        Self::Unique,
        Self::Average,
        Self::Median,
        Self::Min,
        Self::Max,
        Self::Product,
        Self::Deviation,
        Self::Variance,
    ];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Sum => "Sum",
            Self::Count => "Count",
            Self::Unique => "Count Unique",
            Self::Average => "Average",
            Self::Median => "Median",
            Self::Min => "Minimum",
            Self::Max => "Maximum",
            Self::Product => "Product",
            Self::Deviation => "Standard Deviation",
            Self::Variance => "Variance",
        }
    }

    /// Whether the result is an amount like the ones it comes from, in dollars for example.
    fn is_alike(self) -> bool {
        !matches!(
            self,
            Self::Count | Self::Unique | Self::Product | Self::Variance
        )
    }
}

/// Text ignores case, blanks come last, and the flag separates grouped numbers.
#[derive(Clone, Debug)]
struct Key(Value, bool);

impl Key {
    fn new(value: Value) -> Self {
        let value = match value {
            // 0.1 + 0.2 is 0.3, but whole numbers are exact, like those of an account.
            Value::Num(n) if n.fract() != 0.0 => {
                Value::Num(format!("{n:.14e}").parse().unwrap_or(n))
            }
            Value::Num(n) => Value::Num(n + 0.0),
            Value::Text(text) => Value::text(text.to_lowercase()),
            value => value,
        };
        Self(value, false)
    }

    /// Numbers, then text, then the rest, as in a sorted column.
    fn rank(&self) -> u8 {
        match self.0 {
            Value::Num(_) => 0,
            Value::Text(_) => 1,
            Value::Bool(_) => 2,
            Value::Err(_) | Value::Spark(_) => 3,
            Value::Empty => 4,
        }
    }
}

impl Ord for Key {
    fn cmp(&self, other: &Self) -> Ordering {
        match (&self.0, &other.0) {
            (Value::Num(a), Value::Num(b)) => a.total_cmp(b),
            (Value::Text(a), Value::Text(b)) => a.cmp(b),
            (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
            (Value::Err(a), Value::Err(b)) => a.text().cmp(b.text()),
            _ => self.rank().cmp(&other.rank()),
        }
        .then_with(|| self.1.cmp(&other.1))
    }
}

impl PartialOrd for Key {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for Key {}

/// The values of one group, for all ways to summarize them.
#[derive(Clone, Default)]
struct Tally {
    all: u32,
    numbers: u32,
    sum: f64,
    least: f64,
    most: f64,
    error: Option<ErrorKind>,
    /// All of them, for what can't be worked out as they come.
    list: Vec<f64>,
    unique: BTreeSet<Key>,
}

impl Tally {
    fn add(&mut self, value: &Value, how: How) {
        match value {
            Value::Empty => return,
            Value::Err(e) => _ = self.error.get_or_insert(*e),
            Value::Num(n) => {
                let first = self.numbers == 0;
                self.numbers += 1;
                self.sum += n;
                self.least = if first { *n } else { self.least.min(*n) };
                self.most = if first { *n } else { self.most.max(*n) };
                if matches!(
                    how,
                    How::Median | How::Product | How::Deviation | How::Variance
                ) {
                    self.list.push(*n);
                }
            }
            _ => {}
        }
        if how == How::Unique {
            self.unique.insert(Key::new(value.clone()));
        }
        self.all += 1;
    }

    fn result(&self, how: How) -> Value {
        match (how, self.error) {
            (How::Count, _) => Value::Num(self.all.into()),
            (How::Unique, _) => Value::num(self.unique.len() as f64),
            (_, Some(e)) => Value::Err(e),
            _ if self.numbers == 0 => Value::Empty,
            (How::Sum, _) => Value::num(self.sum),
            (How::Average, _) => Value::num(self.sum / f64::from(self.numbers)),
            (How::Min, _) => Value::Num(self.least),
            (How::Max, _) => Value::Num(self.most),
            (How::Median, _) => median(self.list.clone()).map_or_else(Value::Err, Value::num),
            (How::Product, _) => Value::num(product(&self.list)),
            // One number has no spread, which is no mistake.
            (How::Deviation, _) => {
                variance(&self.list).map_or(Value::Empty, |v| Value::num(v.sqrt()))
            }
            (How::Variance, _) => variance(&self.list).map_or(Value::Empty, Value::num),
        }
    }
}

/// The same in any order: what is multiplied on the way can be larger than any number there is, or
/// smaller, so powers of two are counted apart.
fn product(list: &[f64]) -> f64 {
    let (mut rest, mut twos) = (1.0_f64, 0.0_f64);
    for n in list.iter().chain([&1.0]) {
        rest *= n;
        if rest == 0.0 {
            return 0.0;
        }
        let two = rest.abs().log2().floor();
        (rest, twos) = (rest / two.exp2(), twos + two);
    }
    rest * (twos / 2.0).floor().exp2() * (twos / 2.0).ceil().exp2()
}

/// The cells of a pivot table.
pub(super) struct Made {
    pub(super) cells: BTreeMap<Pos, Cell>,
    pub(super) cols: u32,
    pub(super) rows: u32,
    header_col: bool,
    footer: bool,
}

impl Made {
    /// Only says why there is nothing in a table. It stays as large as it was, for what points at
    /// its cells, and what it held is missing for everyone who reads it.
    fn message(text: &str, t: &Table, room: u32) -> Self {
        let style = Style {
            wrap: true,
            ..Style::default()
        };
        let filled = t
            .sheet
            .cells()
            .iter()
            .filter(|(_, cell)| !cell.input.is_empty());
        let missing = |at| (at, written(&Value::Err(ErrorKind::NA), Style::default()));
        let mut cells: BTreeMap<_, _> = filled.map(|(at, _)| missing(*at)).collect();
        cells.insert(Pos::new(0, 0), written(&Value::text(text), style));
        Self {
            cells,
            cols: t.cols.min(room),
            rows: t.rows,
            header_col: t.header_col,
            footer: t.footer,
        }
    }
}

/// A cell that holds a value as if someone had typed it.
fn written(value: &Value, style: Style) -> Cell {
    let input = match value {
        Value::Text(text) => literal_text(text),
        Value::Num(n) => n.to_string(),
        Value::Bool(on) => on.to_string().to_uppercase(),
        Value::Err(e) => format!("={}", e.text()),
        Value::Empty | Value::Spark(_) => String::new(),
    };
    Cell {
        input: input.into(),
        style,
        note: None,
    }
}

/// How a table's cells are read for a pivot table.
pub(super) struct Source<'a> {
    pub(super) t: &'a Table,
    pub(super) i: usize,
    pub(super) results: &'a Results,
    /// The columns that matter.
    pub(super) cols: Vec<u32>,
}

impl Source<'_> {
    fn value(&self, col: u32, row: u32) -> Value {
        match self.results.value(self.i, Pos::new(col, row)) {
            Value::Text(text) if text.trim().is_empty() => Value::Empty,
            Value::Spark(_) => Value::Empty,
            value => value,
        }
    }

    /// The rows with data: without headings, totals and rows that are empty in these columns.
    fn rows(&self) -> impl Iterator<Item = u32> {
        let first = u32::from(self.t.sheet.header);
        let end = self
            .t
            .total_row(self.results, self.i)
            .unwrap_or(self.t.rows);
        let filled = |row: &u32| {
            let mut cols = self.cols.iter();
            cols.any(|col| self.value(*col, *row) != Value::Empty)
        };
        (first..end).filter(filled)
    }

    /// How a cell shows its number.
    fn look(&self, at: Pos) -> Style {
        let format = self.results.format(self.i, at);
        Style {
            format: match format {
                Format::Checkbox | Format::Rating | Format::Menu(_) => Format::Auto,
                format => format,
            },
            decimals: self.t.sheet.style(at).decimals,
            ..Style::default()
        }
    }

    /// How the numbers of a column show: as the first one does.
    fn numbers(&self, col: u32) -> Style {
        let mut rows = self.rows();
        let first = rows.find(|row| matches!(self.value(col, *row), Value::Num(_)));
        first.map_or_else(Style::default, |row| self.look(Pos::new(col, row)))
    }

    fn text(&self, col: u32, row: u32) -> String {
        match self.value(col, row) {
            Value::Empty => NO_VALUE.into(),
            _ => self.results.display(self.i, Pos::new(col, row)),
        }
    }

    fn clock_kind(&self, col: u32, row: u32) -> u8 {
        match self.results.format(self.i, Pos::new(col, row)) {
            Format::Custom(p) if date::elapsed(p.text()) => 2,
            Format::Custom(p) if date::hours_only(p.text()) => 1,
            _ => 0,
        }
    }

    fn dates(&self, col: u32) -> impl Iterator<Item = f64> + '_ {
        self.rows()
            .filter_map(move |row| match self.value(col, row) {
                Value::Num(n)
                    if self.results.format(self.i, Pos::new(col, row)).kind() == Format::Date
                        && date::civil(n).is_some() =>
                {
                    (self.clock_kind(col, row) == 0).then_some(n)
                }
                _ => None,
            })
    }

    fn usual(&self, col: u32) -> Every {
        let mut dates = self.dates(col);
        let Some(first) = dates.next() else {
            return Every::Unique;
        };
        let (lo, hi) = dates.fold((first, first), |(lo, hi), n| (lo.min(n), hi.max(n)));
        let (y, m, d) = date::civil(lo).unwrap();
        let time = lo.rem_euclid(1.0);
        if hi > date::serial(y + 2, m, d) + time {
            Every::Year
        } else if hi > date::serial(y, m + 2, d) + time {
            Every::Month
        } else {
            Every::Day
        }
    }

    pub(super) fn choices(&self, col: u32) -> Vec<Every> {
        let clock = self
            .rows()
            .any(|r| self.clock_kind(col, r) == 1 && matches!(self.value(col, r), Value::Num(_)));
        if self.dates(col).next().is_some() {
            let times = clock || self.dates(col).any(|n| n.rem_euclid(1.0) != 0.0);
            Every::DATES
                .into_iter()
                .filter(|e| *e != Every::Hour || times)
                .collect()
        } else if clock {
            vec![Every::Unique, Every::Hour]
        } else if self
            .rows()
            .any(|r| matches!(self.value(col, r), Value::Num(_)))
        {
            vec![Every::Unique, Every::Range(10.0)]
        } else {
            vec![Every::Unique]
        }
    }

    fn key(&self, g: Group, row: u32) -> Key {
        let value = self.value(g.col, row);
        let clock = self.clock_kind(g.col, row);
        if g.every == Every::Hour
            && clock == 1
            && let Value::Num(n) = value
            && let Some(hour) = g.every.bucket(n.rem_euclid(1.0))
        {
            return Key(Value::text(format!("{hour:02.0}")), true);
        }
        if let Value::Num(n) = value
            && (matches!(g.every, Every::Range(_))
                || clock == 0
                    && self.results.format(self.i, Pos::new(g.col, row)).kind() == Format::Date)
            && let Some(n) = g.every.bucket(n)
        {
            return Key(Value::Num(n + 0.0), true);
        }
        Key::new(value)
    }
}

impl Table {
    /// What a column is called: by its heading, or by its letter.
    pub(super) fn field(&self, results: &Results, i: usize, col: u32) -> String {
        let heading = results.display(i, Pos::new(col, 0));
        match self.sheet.header && !heading.trim().is_empty() {
            true => heading.split_whitespace().collect::<Vec<_>>().join(" "),
            false => format!("Column {}", col_name(col)),
        }
    }

    /// The footer, or a last row of nothing but totals and numbers that only depend on them. When in
    /// doubt it is data, since a total among the groups can be seen, and a missing row can't.
    pub(super) fn total_row(&self, results: &Results, i: usize) -> Option<u32> {
        if self.is_footer(self.rows - 1) {
            return Some(self.rows - 1);
        }
        let cells = self.sheet.cells().iter();
        let filled = cells.filter(|(at, cell)| at.row < self.rows && !cell.input.is_empty());
        let last = filled.map(|(at, _)| at.row).max()?;
        let first = u32::from(self.sheet.header);
        let value = |col| results.value(i, Pos::new(col, last));
        let number = |col: &u32| matches!(value(*col), Value::Num(_) | Value::Err(_));
        let mut totals = false;
        for at in (0..self.cols).filter(number).map(|col| Pos::new(col, last)) {
            // An amount that someone typed is data, and so is one that goes on from the row above.
            let formula = self.sheet.cell(at).filter(|cell| cell.is_formula())?;
            let refs = names::references(&formula.input);
            let all = Rect::new(Pos::new(at.col, first), Pos::new(at.col, last.max(1) - 1));
            let (mut total, mut beside) = (false, !refs.is_empty());
            for r in &refs {
                let own = r.name.as_ref().is_none_or(|n| names::same(n, &self.name));
                let (range, r) = (r.reference.end.is_some(), r.reference.rect());
                total |= own && range && r == all;
                // The other numbers of this row are checked just the same.
                let mut cols = r.min.col..=r.max.col;
                let sure = |col| number(&col) || value(col) == Value::Empty;
                beside &= own && r.max.col < self.cols && (r.min.row, r.max.row) == (last, last);
                beside = beside && cols.clone().any(|col| number(&col)) && cols.all(sure);
            }
            // An error in the data is one in its totals as well. A formula that can't work has none.
            let error = [
                ErrorKind::Ref,
                ErrorKind::Name,
                ErrorKind::Circular,
                ErrorKind::Parse,
            ];
            if !total && (!beside || error.map(Value::Err).contains(&value(at.col))) {
                return None;
            }
            totals |= total;
        }
        (totals && first < last).then_some(last)
    }
}

impl Pivot {
    /// A useful one to begin with: the numbers of a table for each kind of thing in it.
    fn suggested(source: &Source) -> Self {
        let rows: Vec<_> = source.rows().collect();
        let (mut kinds, mut values) = (vec![], vec![]);
        for col in 0..source.t.cols {
            let (mut numbers, mut filled, mut seen) = (0, 0, BTreeSet::new());
            for value in rows.iter().map(|row| source.value(col, *row)) {
                numbers += usize::from(matches!(value, Value::Num(_)));
                if value != Value::Empty {
                    filled += 1;
                    seen.insert(Key::new(value));
                }
            }
            let day = source.numbers(col).format.kind() == Format::Date;
            match numbers * 2 > filled && !day {
                true => values.push(Measure { col, how: How::Sum }),
                false if filled > 0 => kinds.push((seen.len() < filled, day, col)),
                false => {}
            }
        }
        // Best is one that brings rows together, and names say more than days.
        let best = kinds
            .iter()
            .min_by_key(|(groups, day, col)| (!groups, *day, *col));
        let col = best.map_or(0, |(.., col)| *col);
        let group = Group {
            col,
            every: source.usual(col),
        };
        values.retain(|m| m.col != group.col);
        values.truncate(3);
        if values.is_empty() {
            values.push(Measure {
                col: group.col,
                how: How::Count,
            });
        }
        Self {
            source: source.t.id,
            rows: vec![group],
            cols: vec![],
            values,
        }
    }

    /// Follows its columns when they move. Without a place for one it goes without.
    pub(super) fn follow(&mut self, to: impl Fn(u32) -> Option<u32>) {
        let follow = |col: &mut u32| to(*col).map(|at| *col = at).is_some();
        self.rows.retain_mut(|g| follow(&mut g.col));
        self.cols.retain_mut(|g| follow(&mut g.col));
        self.values.retain_mut(|m| follow(&mut m.col));
    }

    /// Finds its columns by their headings, after some may have been added to the source or
    /// deleted there while this was on the clipboard. Says whether all are there.
    pub(super) fn find_again(&mut self, old: &[String], new: &[String]) -> bool {
        let place = |col: u32| {
            let name = old.get(col as usize).filter(|name| !name.is_empty())?;
            let mut named = (0..).zip(new).filter(|(_, other)| *other == name);
            match (named.next(), named.next()) {
                (Some((at, _)), None) => Some(at),
                _ => None,
            }
        };
        let found = self.fields().all(|col| place(col).is_some());
        self.follow(place);
        found
    }

    /// The columns it reads.
    pub(super) fn fields(&self) -> impl Iterator<Item = u32> {
        let groups = self.rows.iter().chain(&self.cols).map(|g| g.col);
        groups.chain(self.values.iter().map(|m| m.col))
    }

    /// Works out all cells, or says why there can't be any. `room` is how many columns there are for
    /// them.
    pub(super) fn make(&self, source: &Source, room: u32) -> Result<Made, String> {
        let has = |col: &u32| *col < source.t.cols;
        let columns = |groups: &[Group]| -> Vec<Group> {
            groups.iter().copied().filter(|g| has(&g.col)).collect()
        };
        let (down, across) = (columns(&self.rows), columns(&self.cols));
        if down
            .iter()
            .chain(&across)
            .any(|g| matches!(g.every, Every::Range(size) if !size.is_finite() || size <= 0.0))
        {
            return Err("Type a range size greater than zero, such as 10 or 0.5.".into());
        }
        let values: Vec<_> = self.values.iter().filter(|m| has(&m.col)).collect();
        if down.is_empty() && across.is_empty() && values.is_empty() {
            return Err("Choose what this pivot table shows.".into());
        }

        // Every group with the first of its rows, the first row with each value, which says how it
        // is written, and what is in each cell. None stands for all groups.
        let mut groups: [BTreeSet<Vec<Key>>; 2] = Default::default();
        let mut firsts: BTreeMap<(usize, Key), u32> = BTreeMap::new();
        let mut tallies: BTreeMap<[Option<Vec<Key>>; 2], Vec<Tally>> = BTreeMap::new();
        for row in source.rows() {
            let key =
                |cols: &[Group]| -> Vec<Key> { cols.iter().map(|&g| source.key(g, row)).collect() };
            let own = [key(&down), key(&across)];
            for (group, own) in groups.iter_mut().zip(&own) {
                group.insert(own.clone());
            }
            for (n, &g) in down.iter().chain(&across).enumerate() {
                let first = firsts.entry((n, source.key(g, row)));
                first.or_insert(row);
            }
            for (all_down, all_across) in
                [(false, false), (false, true), (true, false), (true, true)]
            {
                let place = [
                    (!all_down).then(|| own[0].clone()),
                    (!all_across).then(|| own[1].clone()),
                ];
                let cell = tallies.entry(place);
                let cell = cell.or_insert_with(|| vec![Tally::default(); values.len()]);
                for (tally, m) in cell.iter_mut().zip(&values) {
                    tally.add(&source.value(m.col, row), m.how);
                }
            }
        }
        let [lines, stacks] = groups;
        let lines = if down.is_empty() {
            BTreeSet::new()
        } else {
            lines
        };
        let first = |n: usize, key: &Key| firsts[&(n, key.clone())];
        // One stack of values for each group across, and one for all of them.
        let stacks: Vec<_> = match across.is_empty() {
            true => vec![None],
            false => stacks.iter().map(Some).chain([None]).collect(),
        };
        let left = down.len().max(1);
        let each = values.len().max(usize::from(!across.is_empty()));
        let (wide, footer) = (left + stacks.len() * each, !values.is_empty());
        let high = 1 + lines.len() + usize::from(footer);
        let room = room.min(MAX_TABLE_COLS) as usize;
        if wide > room {
            return Err(format!(
                "This would take {wide} columns, and there is room for {room}. Choose a field with \
                 fewer different values for the columns."
            ));
        }
        if high > MAX_TABLE_ROWS as usize {
            return Err(format!(
                "This would take {high} rows, and a table has at most {MAX_TABLE_ROWS}. Choose a \
                 field with fewer different values for the rows."
            ));
        }

        let mut cells = BTreeMap::new();
        let mut put = |col: usize, row: usize, value: &Value, style: Style| {
            if *value != Value::Empty {
                cells.insert(Pos::new(col as u32, row as u32), written(value, style));
            }
        };
        let bold = Style {
            bold: true,
            ..Style::default()
        };
        let field = |col| source.t.field(source.results, source.i, col);
        for (n, g) in down.iter().enumerate() {
            put(n, 0, &Value::text(field(g.col)), bold);
        }
        let titles: Vec<_> = values
            .iter()
            .map(|m| format!("{} ({})", field(m.col), m.how.name()))
            .collect();
        for (n, stack) in stacks.iter().enumerate() {
            let group = stack.map(|keys| {
                let texts = across.iter().zip(keys);
                let texts = texts.enumerate().map(|(n, (g, key))| {
                    g.every
                        .label(key)
                        .unwrap_or_else(|| source.text(g.col, first(down.len() + n, key)))
                });
                texts.collect::<Vec<_>>().join(" · ")
            });
            let group = group.or_else(|| (!across.is_empty()).then(|| TOTAL.into()));
            for m in 0..each {
                let title = match (&group, titles.get(m)) {
                    (Some(group), Some(title)) if each > 1 => format!("{group} · {title}"),
                    (Some(group), _) => group.clone(),
                    (None, title) => title.cloned().unwrap_or_default(),
                };
                let style = Style {
                    align: Some(HAlign::Right),
                    ..bold
                };
                put(left + n * each + m, 0, &Value::text(title), style);
            }
        }

        let looks: Vec<_> = values
            .iter()
            .map(|m| match m.how.is_alike() {
                true => source.numbers(m.col),
                false => Style::default(),
            })
            .collect();
        let mut before: Option<&Vec<Key>> = None;
        let all = lines.iter().map(Some).chain(footer.then_some(None));
        for (n, key) in all.enumerate() {
            let line = n + 1;
            match key {
                // A group within a group only says once which one that is.
                Some(key) => {
                    for (n, g) in down.iter().enumerate() {
                        if before.is_none_or(|before| before[..=n] != key[..=n]) {
                            let at = Pos::new(g.col, first(n, &key[n]));
                            let label = g.every.label(&key[n]);
                            let value = label
                                .map(Value::text)
                                .unwrap_or_else(|| source.value(g.col, at.row));
                            match value {
                                Value::Num(_) => put(n, line, &value, source.look(at)),
                                Value::Empty => {
                                    put(n, line, &Value::text(NO_VALUE), Style::default());
                                }
                                _ => put(n, line, &value, Style::default()),
                            }
                        }
                    }
                }
                None => put(0, line, &Value::text(TOTAL), bold),
            }
            before = key;
            for (n, stack) in stacks.iter().enumerate() {
                let place = [key.cloned(), stack.cloned()];
                let Some(tallies) = tallies.get(&place) else {
                    continue;
                };
                for (m, (tally, measure)) in tallies.iter().zip(&values).enumerate() {
                    let style = Style {
                        bold: key.is_none(),
                        ..looks[m]
                    };
                    put(left + n * each + m, line, &tally.result(measure.how), style);
                }
            }
        }
        let (cols, rows) = (wide as u32, high as u32);
        let header_col = !down.is_empty();
        Ok(Made {
            cells,
            cols,
            rows,
            header_col,
            footer,
        })
    }
}

/// Where the columns or rows of a chart are after there are more groups or fewer. One that shows
/// all of them goes on doing so, with or without their totals.
fn follow((from, to): (u32, u32), whole: bool, old: [u32; 3], new: [u32; 3]) -> (u32, u32) {
    let ([_, end, _], [_, new_end, len]) = (old, new);
    let moved = |at: u32| (at + new_end).saturating_sub(end).min(len - 1);
    let (from, to) = match from >= end {
        true => (moved(from), moved(to)),
        false if whole => (from, moved(to)),
        false => (from, to.min(new_end.max(1) - 1)),
    };
    (from.min(to), to)
}

/// Says that pivot tables became ordinary ones.
pub(super) fn settled(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [name] => format!("“{name}” keeps what it shows, as an ordinary table."),
        _ => format!("{} pivot tables keep what they show.", names.len()),
    }
}

impl Table {
    /// Where the groups of a pivot table begin and end, and where their totals end: its columns
    /// and its rows. That is about the cells it has, also when other fields were just chosen.
    pub(super) fn groups(&self) -> [[u32; 3]; 2] {
        if let Some(groups) = self.grouped {
            return groups;
        }
        let pivot = self.pivot.as_ref();
        let left = pivot.map_or(1, |p| p.rows.len().max(1) as u32);
        let across = pivot.filter(|p| !p.cols.is_empty());
        let totals = across.map_or(0, |p| p.values.len().max(1) as u32);
        let end = self.cols.saturating_sub(totals).max(1);
        let rows = self.rows - u32::from(self.is_footer(self.rows - 1));
        [
            [left.min(self.cols - 1), end, self.cols],
            [u32::from(self.sheet.header), rows, self.rows],
        ]
    }

    /// Whether a range has all groups of a pivot table: across, and down.
    pub(super) fn covered(&self, r: Rect) -> [bool; 2] {
        let all = |from, to, [first, end, _]: [u32; 3]| from <= first && to + 1 >= end;
        let [cols, rows] = self.groups();
        let across = all(r.min.col, r.max.col, cols);
        [across, all(r.min.row, r.max.row, rows)].map(|all| all && self.pivot.is_some())
    }

    /// Makes an ordinary table of a pivot table, with what it shows. Values that were missing for
    /// others weren't shown.
    fn detach(&mut self) {
        (self.pivot, self.grouped) = (None, None);
        if std::mem::take(&mut self.failed) {
            for at in self
                .sheet
                .cells()
                .keys()
                .skip(1)
                .copied()
                .collect::<Vec<_>>()
            {
                self.sheet.put(at, Cell::default());
            }
        }
    }

    /// Takes on new cells and says whether anything is different.
    fn refill(&mut self, mut made: Made) -> bool {
        made.cells
            .retain(|at, _| at.col < made.cols && at.row < made.rows);
        let mut sheet = self.sheet.clone();
        sheet.header = made.rows > 1;
        for at in sheet.cells().keys().copied().collect::<Vec<_>>() {
            sheet.put(at, Cell::default());
        }
        for (at, cell) in made.cells {
            sheet.put(at, cell);
        }
        let flags = (made.header_col, made.footer);
        if (self.cols, self.rows) == (made.cols, made.rows)
            && (self.header_col, self.footer) == flags
            && self.sheet.same(&sheet)
        {
            return false;
        }
        self.sheet = sheet;
        (self.cols, self.rows) = (made.cols, made.rows);
        (self.header_col, self.footer) = flags;
        true
    }
}

impl Project {
    /// The table a pivot table reads.
    pub(super) fn pivot_source(&self, i: usize) -> Option<usize> {
        let source = self.tables[i].pivot.as_ref()?.source;
        let at = self.tables.iter().position(|t| t.id == source);
        at.filter(|at| *at != i)
    }

    /// What the columns of a table are headed.
    pub(super) fn headings(&self, i: usize) -> Vec<String> {
        let t = &self.tables[i];
        let heading = |col| match t.sheet.header {
            true => self.results.display(i, Pos::new(col, 0)),
            false => String::new(),
        };
        let mut headings: Vec<_> = (0..t.cols).map(heading).collect();
        if let Some(pivot) = &t.pivot {
            for (g, name) in pivot.rows.iter().zip(&mut headings) {
                *name = format!("{name} [{:?}]", g.every);
            }
        }
        headings
    }

    /// Whether a range of a table is there, also after a pivot table got smaller.
    pub(super) fn has_cells(&self, (i, r): (usize, Rect)) -> bool {
        self.tables.get(i).is_some_and(|t| t.clamp(r.max) == r.max)
    }

    /// Whether the selected cells belong to a pivot table.
    pub(super) fn in_pivot(&self) -> bool {
        self.cells_selected() && self.tables[self.active.0].pivot.is_some()
    }

    /// The pivot tables that read cells which depend on what they show, directly or through other
    /// tables. They could never be right.
    fn circular(&self) -> Vec<usize> {
        let tables = 0..self.tables.len();
        let sources: Vec<_> = tables.clone().map(|i| self.pivot_source(i)).collect();
        let pivots: Vec<_> = tables.filter(|&i| sources[i].is_some()).collect();
        let reads = |i: usize, input: &str| {
            let refs = names::value_references(input).into_iter();
            refs.filter_map(move |r| Some((r.source(&self.tables, i)?, r.reference.rect())))
        };
        // What each formula reads counts as it stands there, inside of a table or not, since
        // pivot tables grow and shrink.
        let mut formulas = BTreeMap::new();
        if !pivots.is_empty() {
            for (i, t) in self.tables.iter().enumerate() {
                let cells = t.sheet.cells().iter().filter(|(_, cell)| cell.is_formula());
                formulas.extend(cells.map(|(at, cell)| ((i, *at), &*cell.input)));
            }
        }
        // Without any that reads a pivot table, which is how it is most often, none leads back.
        let mut others = formulas.iter().filter(|(_, input)| input.contains("::"));
        if !others.any(|((i, _), input)| reads(*i, input).any(|(t, _)| sources[t].is_some())) {
            formulas.clear();
        }
        // The columns that a pivot table reads, without a footer.
        let fields = |i: usize| {
            let from = sources[i].expect("a pivot table with a source");
            let t = &self.tables[from];
            let last = t.rows - 1 - u32::from(t.is_footer(t.rows - 1));
            let pivot = self.tables[i].pivot.iter();
            pivot.flat_map(Pivot::fields).map(move |col| {
                let column = Rect::new(Pos::new(col, 0), Pos::new(col, last));
                (from, column)
            })
        };
        let leads_back = |&pivot: &usize| {
            // Each formula is only looked at the first time something reads it.
            let (mut left, mut seen) = (formulas.clone(), HashSet::new());
            let mut todo: Vec<_> = fields(pivot).collect();
            while let Some((i, r)) = todo.pop() {
                if i == pivot {
                    return true;
                }
                if !seen.insert((i, r.min, r.max)) {
                    continue;
                }
                if sources[i].is_some() {
                    todo.extend(fields(i));
                }
                for col in r.min.col..=r.max.col.min(self.tables[i].cols) {
                    let rows = (i, Pos::new(col, r.min.row))..=(i, Pos::new(col, r.max.row));
                    let found: Vec<_> = left.range(rows).map(|(at, _)| *at).collect();
                    for at in found {
                        todo.extend(left.remove(&at).into_iter().flat_map(|f| reads(i, f)));
                    }
                }
            }
            false
        };
        pivots.into_iter().filter(leads_back).collect()
    }

    /// Brings all pivot tables up to date after everything was calculated. They can read each
    /// other, and formulas read them, so it goes on until nothing changes any more.
    pub(super) fn refresh_pivots(&mut self) {
        let circular = self.circular();
        let pivots = 0..self.tables.len();
        let pivots: Vec<_> = pivots.filter(|&i| self.tables[i].pivot.is_some()).collect();
        let before: Vec<_> = pivots.iter().map(|&i| self.tables[i].clone()).collect();
        // One round for each that reads another one, and one to see that all is done.
        for _ in 0..=pivots.len() {
            let mut changed = false;
            for (&i, before) in pivots.iter().zip(&before) {
                let Some(source) = self.pivot_source(i) else {
                    continue;
                };
                let room = self.free_columns() + self.tables[i].cols;
                let made = match circular.contains(&i) {
                    true => Err("This can’t be worked out, since its source reads it.".into()),
                    false => self.summary_of(source, i, room),
                };
                self.tables[i].failed = made.is_err();
                let made = made.unwrap_or_else(|why| Made::message(&why, before, room));
                changed |= self.tables[i].refill(made);
                // As the fields are now, which these cells come from.
                let t = &mut self.tables[i];
                t.grouped = Some(before.groups()).filter(|_| t.failed);
                t.grouped = Some(t.groups());
            }
            if !changed {
                break;
            }
            self.results.again(&self.tables);
        }
        for (i, before) in pivots.into_iter().zip(before) {
            self.settle(i, before.groups());
        }
    }

    /// The new cells of a pivot table, or why there are none.
    fn summary_of(&self, source: usize, i: usize, room: u32) -> Result<Made, String> {
        let pivot = self.tables[i].pivot.as_ref().expect("a pivot table");
        let (t, results) = (&self.tables[source], &self.results);
        if t.failed {
            return Err(format!("“{}” can’t be shown right now.", t.name));
        }
        let cols = pivot.fields().filter(|col| *col < t.cols).collect();
        let source = Source {
            t,
            i: source,
            results,
            cols,
        };
        pivot.make(&source, room)
    }

    /// Lets what points at the cells of a pivot table follow them. That waits for the end, since it
    /// can be smaller for a round.
    fn settle(&mut self, i: usize, old: [[u32; 3]; 2]) {
        for col in 0..self.tables[i].cols {
            if !self.tables[i].sheet.widths().contains_key(&col) {
                let width = self.fitted_width(i, col).clamp(DEFAULT_COL_WIDTH, WIDE);
                self.tables[i].sheet.set_width(col, width);
            }
        }
        let t = &mut self.tables[i];
        // Rows come and go, so what someone did to one would soon be about another.
        t.hidden_rows.clear();
        t.hidden_cols.clear();
        (t.filter, t.sort) = (None, vec![]);
        t.heights.retain(|row, _| *row < t.rows);
        let t = &self.tables[i];
        let new = t.groups();
        let charts = self.charts.iter_mut();
        for chart in charts.filter(|c| c.table == i && !c.unlinked) {
            let (min, max) = (chart.range.min, chart.range.max);
            let cols = follow((min.col, max.col), chart.whole[0], old[0], new[0]);
            let rows = follow((min.row, max.row), chart.whole[1], old[1], new[1]);
            let (min, max) = (Pos::new(cols.0, rows.0), Pos::new(cols.1, rows.1));
            chart.range = Rect::new(min, max);
            chart
                .series
                .take_if(|col| !(min.col..=max.col).contains(col));
        }
        if self.active.0 == i {
            self.active.1 = t.clamp(self.active.1);
            self.far = self.far.map(|far| t.clamp(far));
        }
    }

    /// Pivot tables follow the columns of a table when it gets some or loses some.
    pub(super) fn splice_pivots(&mut self, source: usize, edit: Splice) {
        let id = self.tables[source].id;
        let pivots = self.tables.iter_mut().filter_map(|t| t.pivot.as_mut());
        pivots
            .filter(|p| p.source == id)
            .for_each(|p| p.follow(|col| edit.moved(col)));
    }

    /// Pivot tables whose source is gone keep what they show, as ordinary tables, and are named.
    /// Copied together with their source, they read the copy. `ids` are pairs of an old and a new
    /// one.
    pub(super) fn settle_pivots(&mut self, ids: &[(Uuid, Uuid)], fresh: &[usize]) -> Vec<String> {
        for &i in fresh {
            if let Some(pivot) = &mut self.tables[i].pivot
                && let Some((_, new)) = ids.iter().find(|(old, _)| *old == pivot.source)
            {
                pivot.source = *new;
            }
        }
        let mut names = vec![];
        for i in 0..self.tables.len() {
            if self.tables[i].pivot.is_some() && self.pivot_source(i).is_none() {
                self.tables[i].detach();
                names.push(self.tables[i].name.clone());
            }
        }
        names
    }
}

/// Commands that change the cells of a table, their look, or which rows and columns there are.
const CHANGES: &str = "paste-values delete clear cut paste function note delete-notes row-above \
    row-below col-left col-right delete-rows delete-cols hide-rows hide-cols fill-down fill-right \
    filter-more header header-col footer highlight paste-style clear-style bold italic underline \
    strike bigger smaller left center right top middle bottom wrap auto number currency percent \
    date text checkbox rating choices fraction more-decimals fewer-decimals";

pub(super) fn changes_cells(id: &str) -> bool {
    if matches!(id, "paste-transposed" | "paste-formats") {
        return true;
    }
    CHANGES.split(' ').any(|change| change == id)
        || ["size:", "pattern:", "filter:", "filter-more:", "sort-"]
            .iter()
            .any(|group| id.starts_with(group))
}

impl Canvas {
    /// Says why nothing happens when someone wants to change the cells of a pivot table.
    pub(super) fn is_fixed(&mut self, tx: &mut Tx) -> bool {
        let fixed = self.project().in_pivot();
        if fixed {
            self.notice = Some(FIXED);
            tx.announce(FIXED, LiveRegion::Assertive);
        }
        fixed
    }

    /// The table that a new pivot table would read.
    pub(super) fn pivotable(&self) -> Option<usize> {
        let p = self.project();
        let i = match p.selected[..] {
            [] if p.cells_selected() => p.active.0,
            [i] => i,
            _ => return None,
        };
        (p.tables[i].rows > 1).then_some(i)
    }

    /// Makes a pivot table of the selected table, with what is most likely wanted from it.
    pub(super) fn add_pivot(&mut self, tx: &mut Tx) {
        let Some(i) = self.pivotable() else { return };
        let viewport = self.world_viewport();
        let p = self.project_mut();
        let (t, results) = (&p.tables[i], &p.results);
        let cols = (0..t.cols).collect();
        let source = Source {
            t,
            i,
            results,
            cols,
        };
        if source.rows().next().is_none() {
            self.notice = Some("There is nothing in this table to summarize yet.");
            return;
        }
        let pivot = Pivot::suggested(&source);
        let mut table = Table::new(&format!("{} Pivot", t.name), Sheet::default());
        (table.cols, table.rows) = (1, 1);
        table.tint = t.tint;
        table.pivot = Some(pivot);
        if let Err(why) = p.put_tables(vec![table]) {
            self.notice = Some(why);
            return;
        }
        p.recalculate();
        // Its place depends on its size, which is known by now.
        let i = p.tables.len() - 1;
        let table = p.tables.pop().expect("the new table");
        table.position.set(p.place_object(table.size(), viewport));
        p.tables.push(table);
        self.deselect_chart();
        tx.blur();
        self.project_mut().selected = vec![i];
        // Its fields are there to be changed.
        self.inspector = true;
        tx.instant();
    }
}
