//! Groups the rows of a table by what is in some of its columns, and sums up others for each group,
//! as pivot tables do.

use super::calc::Results;
use super::layout::{MAX_TABLE_COLS, MAX_TABLE_ROWS};
use super::{Table, names};
use crate::engine::value::{ErrorKind, literal_text};
use crate::engine::{Cell, Format, HAlign, Pos, Rect, Style, Value, col_name};
use serde::Deserialize;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

const TOTAL: &str = "Grand Total";
const NO_VALUE: &str = "(blank)";

/// What a pivot table shows.
pub(super) struct Pivot {
    /// The columns whose values become its rows, and those whose values become its columns.
    pub(super) rows: Vec<Group>,
    pub(super) cols: Vec<Group>,
    pub(super) values: Vec<Measure>,
}

pub(super) struct Group {
    pub(super) col: u32,
}

pub(super) struct Measure {
    pub(super) col: u32,
    pub(super) how: How,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum How {
    Sum,
    Count,
    Average,
    Min,
    Max,
}

impl How {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Sum => "Sum",
            Self::Count => "Count",
            Self::Average => "Average",
            Self::Min => "Minimum",
            Self::Max => "Maximum",
        }
    }
}

/// A value to group by. Text is the same in any case, and what has no value comes last.
#[derive(Clone, Debug)]
struct Key(Value);

impl Key {
    fn new(value: Value) -> Self {
        Self(match value {
            // 0.1 + 0.2 is 0.3, but whole numbers are exact, like those of an account.
            Value::Num(n) if n.fract() != 0.0 => {
                Value::Num(format!("{n:.14e}").parse().unwrap_or(n))
            }
            Value::Num(n) => Value::Num(n + 0.0),
            Value::Text(text) => Value::text(text.to_lowercase()),
            value => value,
        })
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
}

impl Tally {
    fn add(&mut self, value: &Value) {
        match value {
            Value::Empty => return,
            Value::Err(e) => _ = self.error.get_or_insert(*e),
            Value::Num(n) => {
                let first = self.numbers == 0;
                self.numbers += 1;
                self.sum += n;
                self.least = if first { *n } else { self.least.min(*n) };
                self.most = if first { *n } else { self.most.max(*n) };
            }
            _ => {}
        }
        self.all += 1;
    }

    fn result(&self, how: How) -> Value {
        match (how, self.error) {
            (How::Count, _) => Value::Num(self.all.into()),
            (_, Some(e)) => Value::Err(e),
            _ if self.numbers == 0 => Value::Empty,
            (How::Sum, _) => Value::num(self.sum),
            (How::Average, _) => Value::num(self.sum / f64::from(self.numbers)),
            (How::Min, _) => Value::Num(self.least),
            (How::Max, _) => Value::Num(self.most),
        }
    }
}

/// The cells of a pivot table.
pub(super) struct Made {
    pub(super) cells: BTreeMap<Pos, Cell>,
    pub(super) cols: u32,
    pub(super) rows: u32,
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
    /// The columns it reads.
    pub(super) fn fields(&self) -> impl Iterator<Item = u32> {
        let groups = self.rows.iter().chain(&self.cols).map(|g| g.col);
        groups.chain(self.values.iter().map(|m| m.col))
    }

    /// Works out all cells, or says why there can't be any. `room` is how many columns there are for
    /// them.
    pub(super) fn make(&self, source: &Source, room: u32) -> Result<Made, String> {
        let has = |col: &u32| *col < source.t.cols;
        let columns =
            |groups: &[Group]| -> Vec<u32> { groups.iter().map(|g| g.col).filter(has).collect() };
        let (down, across) = (columns(&self.rows), columns(&self.cols));
        let values: Vec<_> = self.values.iter().filter(|m| has(&m.col)).collect();
        if down.is_empty() && across.is_empty() && values.is_empty() {
            return Err("Choose what this pivot table shows.".into());
        }

        // Every group with the first of its rows, the first row with each value, which says how it
        // is written, and what is in each cell. None stands for all groups.
        let mut groups: [BTreeSet<Vec<Key>>; 2] = Default::default();
        let mut firsts: BTreeMap<(u32, Key), u32> = BTreeMap::new();
        let mut tallies: BTreeMap<[Option<Vec<Key>>; 2], Vec<Tally>> = BTreeMap::new();
        for row in source.rows() {
            let key = |cols: &[u32]| -> Vec<Key> {
                cols.iter()
                    .map(|&col| Key::new(source.value(col, row)))
                    .collect()
            };
            let own = [key(&down), key(&across)];
            for (group, own) in groups.iter_mut().zip(&own) {
                group.insert(own.clone());
            }
            for &col in down.iter().chain(&across) {
                let first = firsts.entry((col, Key::new(source.value(col, row))));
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
                    tally.add(&source.value(m.col, row));
                }
            }
        }
        let [lines, stacks] = groups;
        let lines = if down.is_empty() {
            BTreeSet::new()
        } else {
            lines
        };
        let first = |col: u32, key: &Key| firsts[&(col, key.clone())];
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
        for (n, &col) in down.iter().enumerate() {
            put(n, 0, &Value::text(field(col)), bold);
        }
        let titles: Vec<_> = values
            .iter()
            .map(|m| format!("{} ({})", field(m.col), m.how.name()))
            .collect();
        for (n, stack) in stacks.iter().enumerate() {
            let group = stack.map(|keys| {
                let texts = across.iter().zip(keys);
                let texts = texts.map(|(&col, key)| source.text(col, first(col, key)));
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
            .map(|m| match m.how {
                How::Count => Style::default(),
                _ => source.numbers(m.col),
            })
            .collect();
        let mut before: Option<&Vec<Key>> = None;
        let all = lines.iter().map(Some).chain(footer.then_some(None));
        for (n, key) in all.enumerate() {
            let line = n + 1;
            match key {
                // A group within a group only says once which one that is.
                Some(key) => {
                    for (n, &col) in down.iter().enumerate() {
                        if before.is_none_or(|before| before[..=n] != key[..=n]) {
                            let at = Pos::new(col, first(col, &key[n]));
                            let value = source.value(col, at.row);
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
        Ok(Made { cells, cols, rows })
    }
}
