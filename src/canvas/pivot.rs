//! Pivot tables group the rows of another table and summarize them. A pivot table is a table whose
//! cells are worked out again with every change to the canvas, so nobody types over them.

mod calculated;
pub(super) mod data;
pub(super) mod drill;
pub(super) mod ideas;
mod layout;
pub(super) mod options;
mod plain;
pub(super) use layout::Layout;

use super::calc::Results;
use super::filters::Keep;
use super::layout::{MAX_TABLE_COLS, MAX_TABLE_ROWS};
use super::{Canvas, Project, Table, names};
use crate::engine::functions::{digits, median, variance};
use crate::engine::sheet::DEFAULT_COL_WIDTH;
use crate::engine::value::{ErrorKind, literal_text};
use crate::engine::{Cell, Format, HAlign, Pos, Rect, Sheet, Splice, Style, Value, col_name, date};
use rune::Tx;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;
use uuid::Uuid;

const TOTAL: &str = "Grand Total";
const NO_VALUE: &str = "(blank)";
const UNSURE: &str =
    "Show the amounts instead. This total is too close to zero to compare reliably.";
/// The columns of a pivot table are as wide as their contents at first, up to this.
const WIDE: f32 = 800.0;
pub(super) const FIXED: &str =
    "The cells of a pivot table come from its source. Change them there.";

/// What a pivot table shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Pivot {
    /// The table whose rows it groups.
    pub(super) source: Uuid,
    /// Which of these rows count, from the one with the headings to the last. None is all of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) span: Option<[u32; 2]>,
    /// The columns whose values become its rows, and those whose values become its columns.
    pub(super) rows: Vec<Group>,
    pub(super) cols: Vec<Group>,
    pub(super) values: Vec<Measure>,
    #[serde(default)]
    pub(super) filter: Vec<(u32, Keep)>,
    #[serde(default)]
    pub(super) heads: BTreeMap<u32, String>,
    #[serde(default)]
    pub(super) layout: Layout,
    #[serde(default)]
    pub(super) auto_widths: BTreeMap<u32, f32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) calculated: calculated::Calculations,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) origin: Option<Origin>,
}

/// The one in Google Sheets that a pivot table follows, as it was the last time. Undo takes this
/// along, so that it is always known whether someone changed the fields since. That makes no
/// difference between two pivot tables.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Origin {
    /// Google’s description of it.
    pub(super) known: serde_json::Value,
    /// What that was here.
    pub(super) made: Box<Pivot>,
}

impl PartialEq for Origin {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// The last of the source rows if all that follow count, up to a total that closes the table.
pub(super) const OPEN: u32 = MAX_TABLE_ROWS - 1;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Group {
    pub(super) col: u32,
    #[serde(default)]
    pub(super) every: Every,
    #[serde(default)]
    pub(super) sort: Order,
    #[serde(default)]
    pub(super) top: Option<Top>,
    /// Whether each of its groups has a total of those within it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) subtotals: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Order {
    pub(super) value: Option<usize>,
    pub(super) descending: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Top {
    #[serde(default)]
    pub(super) value: usize,
    pub(super) count: usize,
    #[serde(default)]
    pub(super) bottom: bool,
    #[serde(default)]
    pub(super) other: bool,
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
    /// All years together.
    #[serde(rename = "month_of_year")]
    MonthOfYear,
    #[serde(rename = "quarter_of_year")]
    QuarterOfYear,
    #[serde(untagged)]
    Range(f64),
}

impl Every {
    const DATES: [Self; 10] = [
        Self::Unique,
        Self::Day,
        Self::Week,
        Self::Month,
        Self::Quarter,
        Self::Year,
        Self::Weekday,
        Self::MonthOfYear,
        Self::QuarterOfYear,
        Self::Hour,
    ];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Unique => "Unique Dates",
            Self::Day => "Day",
            Self::Week => "Week",
            Self::Month => "Month",
            Self::Quarter => "Quarter",
            Self::Year => "Year",
            Self::Weekday => "Weekday",
            Self::Hour => "Hour",
            Self::MonthOfYear => "Month of the Year",
            Self::QuarterOfYear => "Quarter of the Year",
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
            Self::MonthOfYear => m as f64,
            Self::QuarterOfYear => ((m - 1) / 3 + 1) as f64,
            Self::Hour => n.floor() * 24.0 + (n.rem_euclid(1.0) * 24.0 + 1e-9).floor().min(23.0),
        })
    }

    pub(super) fn label(self, key: &Key) -> Option<String> {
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
            Self::MonthOfYear => date::pattern(date::serial(2000, *n as i64, 1), "mmmm"),
            Self::QuarterOfYear => Some(format!("Q{n}")),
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
    #[serde(default)]
    pub(super) show_as: ShowAs,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ShowAs {
    #[default]
    Values,
    GrandTotal,
    RowTotal,
    ColumnTotal,
    ParentGroup,
    RunningTotal,
    Difference,
    PercentDifference,
    Rank,
}

impl ShowAs {
    pub(super) const ALL: [Self; 9] = [
        Self::Values,
        Self::GrandTotal,
        Self::RowTotal,
        Self::ColumnTotal,
        Self::ParentGroup,
        Self::RunningTotal,
        Self::Difference,
        Self::PercentDifference,
        Self::Rank,
    ];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Values => "Values",
            Self::GrandTotal => "% of Grand Total",
            Self::RowTotal => "% of Row Total",
            Self::ColumnTotal => "% of Column Total",
            Self::ParentGroup => "% of Parent Group",
            Self::RunningTotal => "Running Total",
            Self::Difference => "Difference from Previous",
            Self::PercentDifference => "% Difference from Previous",
            Self::Rank => "Rank",
        }
    }

    fn percent(self) -> bool {
        matches!(
            self,
            Self::GrandTotal
                | Self::RowTotal
                | Self::ColumnTotal
                | Self::ParentGroup
                | Self::PercentDifference
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum How {
    Sum,
    Count,
    Numbers,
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
    pub(super) const ALL: [Self; 11] = [
        Self::Sum,
        Self::Count,
        Self::Numbers,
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
            Self::Numbers => "Count Numbers",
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
            Self::Count | Self::Numbers | Self::Unique | Self::Product | Self::Variance
        )
    }
}

/// Text ignores case, blanks come last, and the flag separates grouped numbers.
#[derive(Clone, Debug)]
pub(super) struct Key(Value, bool);

impl Key {
    pub(super) fn new(value: Value) -> Self {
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

    pub(super) fn is_blank(&self) -> bool {
        self.0 == Value::Empty
    }

    /// Tells it from other ones in a file.
    pub(super) fn id(&self) -> String {
        match &self.0 {
            Value::Num(n) => format!("n{n}"),
            Value::Text(text) => format!("t{text}"),
            Value::Bool(on) => format!("b{on}"),
            Value::Err(e) => format!("e{}", e.text()),
            Value::Empty | Value::Spark(_) => String::new(),
        }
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
#[derive(Clone, Default, Debug, PartialEq)]
pub(super) struct Tally {
    all: u32,
    numbers: u32,
    sum: f64,
    lost: f64,
    other: [f64; 2],
    mixed: bool,
    decimal: Option<(i128, i32)>,
    least: f64,
    most: f64,
    error: Option<ErrorKind>,
    /// All of them, for what can't be worked out as they come.
    list: Vec<f64>,
    unique: BTreeSet<Key>,
    cached: std::sync::OnceLock<Value>,
}

fn add_sum(sum: f64, lost: f64, n: f64) -> [f64; 2] {
    let next = sum + n;
    let lost = lost
        + if sum.abs() >= n.abs() {
            (sum - next) + n
        } else {
            (n - next) + sum
        };
    [next, lost]
}

impl Tally {
    fn merge(&mut self, other: &Self) {
        self.cached.take();
        self.all += other.all;
        if other.numbers > 0 {
            self.least = if self.numbers == 0 {
                other.least
            } else {
                self.least.min(other.least)
            };
            self.most = if self.numbers == 0 {
                other.most
            } else {
                self.most.max(other.most)
            };
        }
        self.numbers += other.numbers;
        [self.sum, self.lost] = add_sum(self.sum, self.lost, other.sum);
        [self.sum, self.lost] = add_sum(self.sum, self.lost, other.lost);
        if let Some((b, y)) = other.decimal {
            let (a, x) = self.decimal.unwrap_or((0, y));
            let p = x.min(y);
            let scale =
                |n: i128, power: i32| n.checked_mul(10i128.checked_pow((power - p) as u32)?);
            if let Some(n) = scale(a, x).and_then(|a| a.checked_add(scale(b, y)?)) {
                self.decimal = Some((n, p));
            } else {
                self.mixed = true;
                self.other = add_sum(
                    self.other[0],
                    self.other[1],
                    format!("{b}e{y}").parse().unwrap_or(0.0),
                );
            }
        }
        self.mixed |= other.mixed;
        for n in other.other {
            self.other = add_sum(self.other[0], self.other[1], n);
        }
        self.error = self.error.or(other.error);
        self.list.extend(&other.list);
        self.unique.extend(other.unique.iter().cloned());
    }

    pub(super) fn add(&mut self, value: &Value, how: How) {
        self.cached.take();
        match value {
            Value::Empty => return,
            Value::Err(e) => _ = self.error.get_or_insert(*e),
            Value::Num(n) => {
                let first = self.numbers == 0;
                self.numbers += 1;
                [self.sum, self.lost] = add_sum(self.sum, self.lost, *n);
                // Decimal inputs need not inherit the rounding of their binary representation.
                let decimal = digits(*n).and_then(|(b, y)| {
                    let (a, x) = self.decimal.unwrap_or((0, y));
                    let p = x.min(y);
                    let scale = |n: i128, power: i32| {
                        n.checked_mul(10i128.checked_pow((power - p) as u32)?)
                    };
                    Some((scale(a, x)?.checked_add(scale(b, y)?)?, p))
                });
                if let Some(decimal) = decimal {
                    self.decimal = Some(decimal);
                } else {
                    self.mixed = true;
                    self.other = add_sum(self.other[0], self.other[1], *n);
                }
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

    pub(super) fn result(&self, how: How) -> Value {
        self.cached.get_or_init(|| self.calculate(how)).clone()
    }

    fn uncertain(&self, how: How) -> bool {
        let decimal = self.decimal.map_or(0.0, |(n, p)| n as f64 * 10f64.powi(p));
        self.mixed
            && self.error.is_none()
            && matches!(how, How::Sum | How::Average)
            && self.result(how) != Value::Num(0.0)
            && Key::new(Value::Num(decimal))
                == Key::new(Value::Num(-(self.other[0] + self.other[1])))
    }

    fn calculate(&self, how: How) -> Value {
        #[cfg(test)]
        CALCULATIONS.set(CALCULATIONS.get() + 1);
        let decimal = self
            .decimal
            .and_then(|(n, power)| format!("{n}e{power}").parse::<f64>().ok())
            .unwrap_or(0.0);
        let sum = (!self.mixed)
            .then_some(decimal)
            .unwrap_or(self.sum + self.lost);
        match (how, self.error) {
            (How::Count, _) => Value::Num(self.all.into()),
            (How::Numbers, _) => Value::Num(self.numbers.into()),
            (How::Unique, _) => Value::num(self.unique.len() as f64),
            (_, Some(e)) => Value::Err(e),
            _ if self.numbers == 0 => Value::Empty,
            (How::Sum, _) => Value::num(sum),
            (How::Average, _) => Value::num(sum / f64::from(self.numbers)),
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

type Tallies = BTreeMap<[Option<Vec<Key>>; 2], Vec<Tally>>;

#[cfg(test)]
thread_local! { pub(super) static LOOKUPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
#[cfg(test)]
thread_local! { pub(super) static CALCULATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

fn compare(
    a: &[Key],
    b: &[Key],
    order: Order,
    values: &[&Measure],
    tallies: &Tallies,
    axis: usize,
) -> Ordering {
    let name = a.last().unwrap().cmp(b.last().unwrap());
    let Some(m) = order.value.filter(|m| *m < values.len()) else {
        return if order.descending {
            name.reverse()
        } else {
            name
        };
    };
    let score = |key: &[Key]| {
        let place = [0, 1].map(|n| (n == axis).then(|| key.to_vec()));
        tallies
            .get(&place)
            .and_then(|all| match all[m].result(values[m].how) {
                Value::Num(n) => Some(Key::new(Value::Num(n))),
                _ => None,
            })
    };
    let way = match (score(a), score(b)) {
        (Some(a), Some(b)) if order.descending => b.cmp(&a),
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        _ => Ordering::Equal,
    };
    way.then(name)
}

/// The groups with the total of each one around them below it, or to the right.
fn with_subtotals(keys: Vec<Vec<Key>>, fields: &[Group]) -> Vec<Vec<Key>> {
    let outer = fields.len().saturating_sub(1);
    let mut all = Vec::with_capacity(keys.len());
    for (n, key) in keys.iter().enumerate() {
        all.push(key.clone());
        for (level, field) in fields[..outer].iter().enumerate().rev() {
            let own = &key[..=level];
            let ends = keys.get(n + 1).is_none_or(|next| !next.starts_with(own));
            if field.subtotals && ends {
                all.push(own.to_vec());
            }
        }
    }
    all
}

/// Where these are among the groups that running totals and ranks go through, which end with the
/// total of all. A subtotal is none of them.
fn steps<'a>(keys: impl Iterator<Item = Option<&'a Vec<Key>>>, depth: usize) -> Vec<Option<usize>> {
    let mut next = 0..;
    let step = |key: Option<&Vec<Key>>| match key {
        Some(key) if key.len() < depth => None,
        _ => next.next(),
    };
    keys.map(step).collect()
}

fn limited(
    keys: &BTreeSet<Vec<Key>>,
    fields: &[Group],
    values: &[&Measure],
    tallies: &Tallies,
    axis: usize,
) -> BTreeMap<Vec<Key>, Option<Vec<Key>>> {
    let mut kept = BTreeMap::new();
    for (n, g) in fields.iter().enumerate() {
        let Some(top) = g.top else { continue };
        let children: BTreeSet<_> = keys.iter().map(|key| key[..=n].to_vec()).collect();
        let mut parents: BTreeMap<Vec<Key>, Vec<Vec<Key>>> = BTreeMap::new();
        for key in children {
            parents.entry(key[..n].to_vec()).or_default().push(key);
        }
        let mut keep = BTreeSet::new();
        for children in parents.values_mut() {
            let order = Order {
                value: Some(top.value),
                descending: !top.bottom,
            };
            children.sort_by(|a, b| compare(a, b, order, values, tallies, axis));
            keep.extend(children.iter().take(top.count).cloned());
        }
        kept.insert(n, keep);
    }
    keys.iter()
        .map(|key| {
            let include = kept.iter().all(|(&n, keep)| keep.contains(&key[..=n]));
            (key.clone(), include.then(|| key.clone()))
        })
        .collect()
}

fn ratio(value: Value, base: Value) -> Value {
    match (value, base) {
        (Value::Empty, _) => Value::Empty,
        (Value::Err(e), _) | (_, Value::Err(e)) => Value::Err(e),
        (Value::Num(n), Value::Num(d)) if d != 0.0 => Value::num(n / d),
        _ => Value::Empty,
    }
}

fn sequence(how: ShowAs, keys: &[Vec<Key>], get: impl Fn(&Vec<Key>) -> Value) -> Vec<Value> {
    let (mut out, mut all) = (vec![], Tally::default());
    for group in
        keys.chunk_by(|a, b| a[..a.len().saturating_sub(1)] == b[..b.len().saturating_sub(1)])
    {
        let (mut sum, mut ranks) = (Tally::default(), vec![]);
        for key in group {
            let value = get(key);
            if how == ShowAs::RunningTotal {
                sum.add(&value, How::Sum);
                all.add(&value, How::Sum);
                out.push(match value {
                    Value::Empty => Value::Empty,
                    _ => sum.result(How::Sum),
                });
            } else {
                if let Value::Num(n) = value {
                    ranks.push((Key::new(Value::Num(n)), out.len()));
                }
                out.push(value);
            }
        }
        ranks.sort_unstable_by(|a, b| b.0.cmp(&a.0));
        let (mut rank, mut previous) = (0, None);
        for (n, (value, at)) in ranks.into_iter().enumerate() {
            if previous.as_ref() != Some(&value) {
                rank = n + 1;
            }
            previous = Some(value);
            out[at] = Value::num(rank as f64);
        }
    }
    out.push(all.result(How::Sum));
    out
}

fn shown(
    measure: &Measure,
    m: usize,
    place: [Option<Vec<Key>>; 2],
    tallies: &Tallies,
    siblings: &[Vec<Key>],
    axis: usize,
    total: bool,
    (prepared, at, refused): (&mut Vec<Value>, Option<usize>, &mut bool),
) -> Value {
    if let Some(at) = at
        && !prepared.is_empty()
    {
        return prepared[at].clone();
    }
    let value = |place: &[Option<Vec<Key>>; 2]| {
        #[cfg(test)]
        LOOKUPS.set(LOOKUPS.get() + 1);
        tallies
            .get(place)
            .and_then(|all| all.get(m))
            .map_or(Value::Empty, |t| t.result(measure.how))
    };
    let raw = value(&place);
    let mut base = [None, None];
    match measure.show_as {
        ShowAs::Values => return raw,
        ShowAs::GrandTotal => base = [None, None],
        ShowAs::RowTotal => base[0] = place[0].clone(),
        ShowAs::ColumnTotal => base[1] = place[1].clone(),
        ShowAs::ParentGroup => {
            if siblings.first().is_some_and(|key| key.len() > 1) {
                base = place.clone();
                let parent = place[axis].as_ref().map(|key| &key[..key.len() - 1]);
                let parent = parent.filter(|key| !key.is_empty());
                base[axis] = parent.map(<[_]>::to_vec);
            }
        }
        _ => {
            if (total || at.is_none()) && measure.show_as != ShowAs::RunningTotal {
                return Value::Empty;
            }
            let key = place[axis].as_ref();
            let amount = |key: &Vec<Key>| {
                let mut own = place.clone();
                own[axis] = Some(key.clone());
                value(&own)
            };
            if measure.show_as == ShowAs::RunningTotal && siblings.iter().all(Vec::is_empty) {
                return raw;
            }
            let Some(at) = at else {
                // As far as it gets within these groups.
                let own = |other: &&Vec<Key>| key.is_some_and(|key| other.starts_with(key));
                let mut sum = Tally::default();
                for other in siblings.iter().filter(own) {
                    sum.add(&amount(other), How::Sum);
                }
                return sum.result(How::Sum);
            };
            if matches!(measure.show_as, ShowAs::RunningTotal | ShowAs::Rank) {
                if prepared.is_empty() {
                    *prepared = sequence(measure.show_as, siblings, amount);
                }
                return prepared[at].clone();
            }
            let Value::Num(n) = raw else { return raw };
            let previous = key
                .map(|_| at)
                .and_then(|at| at.checked_sub(1))
                .filter(|at| {
                    key.is_some_and(|key| {
                        siblings[*at][..key.len().saturating_sub(1)]
                            == key[..key.len().saturating_sub(1)]
                    })
                })
                .map(|at| amount(&siblings[at]));
            if measure.show_as == ShowAs::PercentDifference && previous.is_some() {
                let mut base = place.clone();
                base[axis] = Some(siblings[at - 1].clone());
                *refused |= tallies
                    .get(&base)
                    .is_some_and(|all| all[m].uncertain(measure.how));
            }
            let difference = match previous {
                Some(Value::Num(previous)) => Value::num(n - previous),
                Some(Value::Err(e)) => Value::Err(e),
                _ => Value::Empty,
            };
            return match measure.show_as {
                ShowAs::PercentDifference => ratio(difference, previous.unwrap_or(Value::Empty)),
                _ => difference,
            };
        }
    }
    *refused |= raw != Value::Empty
        && tallies
            .get(&base)
            .is_some_and(|all| all[m].uncertain(measure.how));
    ratio(raw, value(&base))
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
    grouped: [[u32; 3]; 2],
    basis: Option<drill::Basis>,
    data: Option<Arc<data::Data>>,
}

/// What a pivot table would show.
#[cfg(target_os = "macos")]
pub(super) struct Shown {
    pub(super) cols: u32,
    /// Its numbers without the names of groups. Each comes with whether it is that of a single
    /// group, and whether it is among the totals that it has.
    pub(super) numbers: Vec<(f64, [bool; 2])>,
    /// How many groups there are to the right and down, with the totals that it has.
    pub(super) size: [u32; 2],
}

impl Made {
    /// Only says why there is nothing in a table. It stays as large as it was, for what points at
    /// its cells, and what it held is missing for everyone who reads it.
    fn message(text: &str, t: &Table, room: u32) -> Self {
        let style = Style {
            wrap: true,
            ..Style::default()
        };
        let filled = t.sheet.cells().iter().filter(|(at, cell)| {
            at.col < t.cols.min(room) && at.row < t.rows && !cell.input.is_empty()
        });
        let missing = |at| (at, written(&Value::Err(ErrorKind::NA), Style::default()));
        let mut cells: BTreeMap<_, _> = filled.map(|(at, _)| missing(*at)).collect();
        cells.insert(Pos::new(0, 0), written(&Value::text(text), style));
        Self {
            cells,
            cols: t.cols.min(room),
            rows: t.rows,
            header_col: t.header_col,
            footer: t.footer,
            grouped: t.groups(),
            basis: t.basis.clone(),
            data: None,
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
    /// The rows that count, as `Pivot::span` has them.
    pub(super) span: Option<[u32; 2]>,
}

impl Source<'_> {
    pub(super) fn value(&self, col: u32, row: u32) -> Value {
        match self.results.value(self.i, Pos::new(col, row)) {
            Value::Text(text) if text.trim().is_empty() => Value::Empty,
            Value::Spark(_) => Value::Empty,
            value => value,
        }
    }

    /// The rows with data: without headings, totals and rows that are empty in these columns.
    fn rows(&self) -> impl Iterator<Item = u32> {
        let rows = match self.span {
            // Whoever names the last row wants all of them.
            Some([head, last]) if last != OPEN => head + 1..self.t.rows.min(last + 1),
            span => {
                let first = span.map_or(u32::from(self.t.sheet.header), |[head, _]| head + 1);
                let end = match self.t.pivot.is_some() && !self.t.header_col {
                    true => None,
                    false => self.t.total_row(self.results, self.i),
                };
                first..end.unwrap_or(self.t.rows)
            }
        };
        let filled = |row: &u32| {
            let mut cols = self.cols.iter();
            cols.any(|col| self.value(*col, *row) != Value::Empty)
        };
        let counts = |row: &u32| self.t.subtotal(*row).is_none();
        rows.filter(counts).filter(filled)
    }

    /// The row with the headings.
    fn head(&self) -> u32 {
        self.span.map_or(0, |[head, _]| head)
    }

    /// What a column is called: by its heading, or by its letter.
    pub(super) fn field(&self, col: u32) -> String {
        let headed = self.span.is_some() || self.t.sheet.header;
        let heading = headed.then(|| Pos::new(col, self.head()));
        self.t.called(self.results, self.i, col, heading)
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
    pub(super) fn numbers(&self, col: u32) -> Style {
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

    pub(super) fn dates(&self, col: u32) -> impl Iterator<Item = f64> + '_ {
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

    pub(super) fn usual(&self, col: u32) -> Every {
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
        self.key_every(g.col, g.every, row)
    }

    pub(super) fn key_every(&self, col: u32, every: Every, row: u32) -> Key {
        let value = self.value(col, row);
        let clock = self.clock_kind(col, row);
        if every == Every::Hour
            && clock == 1
            && let Value::Num(n) = value
            && let Some(hour) = every.bucket(n.rem_euclid(1.0))
        {
            return Key(Value::text(format!("{hour:02.0}")), true);
        }
        if let Value::Num(n) = value
            && (matches!(every, Every::Range(_))
                || clock == 0
                    && self.results.format(self.i, Pos::new(col, row)).kind() == Format::Date)
            && let Some(n) = every.bucket(n)
        {
            return Key(Value::Num(n + 0.0), true);
        }
        Key::new(value)
    }
}

impl Table {
    /// What a column is called: by its heading, or by its letter.
    pub(super) fn field(&self, results: &Results, i: usize, col: u32) -> String {
        let heading = self.sheet.header.then(|| Pos::new(col, 0));
        self.called(results, i, col, heading)
    }

    fn called(&self, results: &Results, i: usize, col: u32, heading: Option<Pos>) -> String {
        let heading = heading.map(|at| results.display(i, at));
        match heading.filter(|heading| !heading.trim().is_empty()) {
            Some(heading) => heading.split_whitespace().collect::<Vec<_>>().join(" "),
            None => format!("Column {}", col_name(col)),
        }
    }

    /// How many groups are around the one whose total a row of a pivot table is.
    pub(super) fn subtotal(&self, row: u32) -> Option<usize> {
        let basis = self.basis.as_ref().filter(|_| self.pivot.is_some());
        basis.filter(|_| !self.failed)?.subtotal(row)
    }

    /// Whether a column of a pivot table has the totals of some of its groups.
    pub(super) fn is_subtotal(&self, col: u32) -> bool {
        let basis = self.basis.as_ref().filter(|_| self.pivot.is_some());
        basis.is_some_and(|basis| !self.failed && basis.is_subtotal(col))
    }

    /// The footer, or a last row of nothing but totals and numbers that only depend on them. When in
    /// doubt it is data, since a total among the groups can be seen, and a missing row can't.
    pub(super) fn total_row(&self, _results: &Results, _i: usize) -> Option<u32> {
        self.closing_row()
    }

    pub(super) fn closing_row(&self) -> Option<u32> {
        if self.is_footer(self.rows - 1) {
            return Some(self.rows - 1);
        }
        let area = Rect::new(Pos::new(0, 0), Pos::new(self.cols - 1, self.rows - 1));
        self.sheet
            .closing_row(area, |input| names::local_expression(input, &self.name))
    }

    pub(super) fn sort_within(&self, range: Rect) -> Option<Rect> {
        self.sheet.sort_without(range, self.closing_row())
    }

    pub(super) fn sort_region(&self, at: Pos) -> Option<Rect> {
        self.sheet.region_without(at, self.closing_row())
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
                true => values.push(Measure {
                    col,
                    how: How::Sum,
                    show_as: ShowAs::Values,
                }),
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
            sort: Order::default(),
            top: None,
            subtotals: false,
        };
        values.retain(|m| m.col != group.col);
        values.truncate(3);
        if values.is_empty() {
            values.push(Measure {
                col: group.col,
                how: How::Count,
                show_as: ShowAs::Values,
            });
        }
        Self {
            source: source.t.id,
            span: source.span,
            rows: vec![group],
            cols: vec![],
            values,
            filter: vec![],
            heads: BTreeMap::new(),
            layout: Layout::default(),
            auto_widths: BTreeMap::new(),
            calculated: BTreeMap::new(),
            origin: None,
        }
    }

    fn remap_values(&mut self, to: impl Fn(usize) -> Option<usize>) {
        for c in self.calculated.values_mut() {
            for n in c.bindings.values_mut() {
                *n = n.and_then(&to);
            }
        }
        for g in self.rows.iter_mut().chain(&mut self.cols) {
            g.sort.value = g.sort.value.and_then(&to);
            g.top = g
                .top
                .and_then(|top| to(top.value).map(|value| Top { value, ..top }));
        }
    }

    fn follow_headings(&mut self, headings: Vec<String>) {
        let mut old = std::mem::take(&mut self.heads);
        let used: HashSet<_> = self.fields().collect();
        old.retain(|col, _| *col < MAX_TABLE_COLS || used.contains(col));
        let real = headings.len() as u32;
        let mut next: BTreeMap<u32, String> = (0..).zip(headings).collect();
        let last = old.keys().copied().max().unwrap_or(0);
        let mut missing = last.max(MAX_TABLE_COLS);
        let mut moved = BTreeMap::new();
        self.follow(|col| {
            if let Some(to) = moved.get(&col) {
                return Some(*to);
            }
            let Some(name) = old.get(&col) else {
                return Some(col);
            };
            let same = |other: &String| names::same(name, other);
            let found: Vec<_> = next
                .iter()
                .filter(|(c, other)| **c < real && !name.is_empty() && same(other))
                .map(|(c, _)| *c)
                .collect();
            let count = old.values().filter(|other| same(other)).count();
            let at = old.range(..col).filter(|(_, other)| same(other)).count();
            let to = found.get(at).filter(|_| found.len() == count).copied();
            let to = to.unwrap_or_else(|| {
                if col < MAX_TABLE_COLS {
                    missing += 1;
                }
                let at = if col >= MAX_TABLE_COLS { col } else { missing };
                next.insert(at, name.clone());
                at
            });
            moved.insert(col, to);
            Some(to)
        });
        self.heads = next;
    }

    fn showing(&self, mode: ShowAs, cols: u32) -> ShowAs {
        let count = |groups: &[Group]| groups.iter().filter(|g| g.col < cols).count();
        let n = count(&self.rows);
        match mode {
            ShowAs::ParentGroup if n < 2 && (n > 0 || count(&self.cols) < 2) => ShowAs::GrandTotal,
            _ => mode,
        }
    }

    /// Follows its columns when they move. Without a place for one it goes without.
    pub(super) fn follow(&mut self, mut to: impl FnMut(u32) -> Option<u32>) {
        let mut follow = |col: &mut u32| to(*col).map(|at| *col = at).is_some();
        self.rows.retain_mut(|g| follow(&mut g.col));
        self.cols.retain_mut(|g| follow(&mut g.col));
        self.filter.retain_mut(|(col, _)| follow(col));
        let mut kept = vec![];
        self.values.retain_mut(|m| {
            kept.push(self.calculated.contains_key(&m.col) || follow(&mut m.col));
            *kept.last().unwrap()
        });
        self.remap_values(|n| {
            kept.get(n)
                .copied()
                .filter(|keep| *keep)
                .map(|_| kept[..n].iter().filter(|keep| **keep).count())
        });
    }

    /// Follows the rows that count. All that follow go on doing so.
    pub(super) fn follow_rows(&mut self, moved: impl Fn(Rect) -> Rect) {
        if let Some([head, last]) = &mut self.span {
            let rows = moved(Rect::new(Pos::new(0, *head), Pos::new(0, *last)));
            *head = rows.min.row;
            if *last != OPEN {
                *last = rows.max.row.min(OPEN - 1);
            }
        }
    }

    /// As it was saved, as far as that can be.
    pub(super) fn sound(mut self) -> Self {
        self.span = self
            .span
            .filter(|[head, last]| head <= last && *last <= OPEN);
        self
    }

    /// Finds its columns by their headings, after some may have been added to the source or
    /// deleted there while this was on the clipboard. Says whether all are there.
    pub(super) fn find_again(&mut self, old: &[String], new: &[String]) -> bool {
        if !self.heads.is_empty() {
            self.follow_headings(new.to_vec());
            return true;
        }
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
        groups
            .chain(
                self.values
                    .iter()
                    .map(|m| m.col)
                    .filter(|c| !self.calculated.contains_key(c)),
            )
            .chain(self.filter.iter().map(|(col, _)| *col))
    }

    pub(super) fn data_fields(&self) -> impl Iterator<Item = u32> {
        self.rows.iter().chain(&self.cols).map(|g| g.col).chain(
            self.values
                .iter()
                .map(|m| m.col)
                .filter(|c| !self.calculated.contains_key(c)),
        )
    }

    fn selected(
        &self,
        source: &Source,
        fields: [&[Group]; 2],
        values: &[&Measure],
    ) -> Vec<(u32, [Vec<Key>; 2])> {
        let keep = |row: &u32| {
            self.filter.iter().all(|(col, keep)| {
                if *col >= source.t.cols {
                    return true;
                }
                keep.passes(
                    &source.value(*col, *row),
                    &source.results.display(source.i, Pos::new(*col, *row)),
                )
            })
        };
        let key = |fields: &[Group], row| fields.iter().map(|&g| source.key(g, row)).collect();
        let rows: Vec<_> = source
            .rows()
            .filter(keep)
            .map(|row| (row, [key(fields[0], row), key(fields[1], row)]))
            .collect();
        if !fields.into_iter().flatten().any(|g| g.top.is_some()) {
            return rows;
        }
        let mut groups: [BTreeSet<Vec<Key>>; 2] = Default::default();
        let mut tallies = Tallies::new();
        for (row, own) in &rows {
            for axis in 0..2 {
                groups[axis].insert(own[axis].clone());
                for n in 1..=own[axis].len() {
                    let mut place = [None, None];
                    place[axis] = Some(own[axis][..n].to_vec());
                    let all = tallies
                        .entry(place)
                        .or_insert_with(|| vec![Tally::default(); values.len()]);
                    for (tally, m) in all.iter_mut().zip(values) {
                        if !self.calculated.contains_key(&m.col) {
                            tally.add(&source.value(m.col, *row), m.how);
                        }
                    }
                }
            }
        }
        calculated::fill(source, values, &self.calculated, &mut tallies);
        let maps: [_; 2] = std::array::from_fn(|axis| {
            limited(&groups[axis], fields[axis], values, &tallies, axis)
        });
        rows.into_iter()
            .filter_map(|(row, own)| {
                Some((row, [maps[0][&own[0]].clone()?, maps[1][&own[1]].clone()?]))
            })
            .collect()
    }

    /// Works out all cells, or says why there can't be any. `room` is how many columns there are for
    /// them.
    pub(super) fn make(&self, source: &Source, room: u32, capture: bool) -> Result<Made, String> {
        if self
            .fields()
            .filter(|col| *col >= MAX_TABLE_COLS)
            .any(|col| {
                self.heads.get(&col).is_some_and(|name| {
                    self.heads
                        .range(..MAX_TABLE_COLS)
                        .any(|(_, other)| names::same(name, other))
                })
            })
        {
            return Err("Use unique source headings before changing the pivot layout.".into());
        }
        let has = |col: &u32| *col < source.t.cols;
        let columns = |groups: &[Group]| -> Vec<Group> {
            groups.iter().copied().filter(|g| has(&g.col)).collect()
        };
        let (down, across) = (columns(&self.rows), columns(&self.cols));
        if down
            .iter()
            .chain(&across)
            .any(|g| g.top.is_some_and(|t| t.other))
        {
            return Err("Turn off Include Other or choose All. Combining the rest into Other isn’t available yet.".into());
        }
        if down
            .iter()
            .chain(&across)
            .any(|g| matches!(g.every, Every::Range(size) if !size.is_finite() || size <= 0.0))
        {
            return Err("Type a range size greater than zero, such as 10 or 0.5.".into());
        }
        let values: Vec<_> = self
            .values
            .iter()
            .filter(|m| has(&m.col) || self.calculated.contains_key(&m.col))
            .collect();
        if down.iter().chain(&across).any(|g| {
            g.sort.value.is_some_and(|m| m >= self.values.len())
                || g.top
                    .is_some_and(|t| t.count == 0 || t.value >= self.values.len())
        }) {
            return Err("Choose an existing value and at least one group to show.".into());
        }
        if down.is_empty() && across.is_empty() && values.is_empty() {
            return Err("Choose what this pivot table shows.".into());
        }
        let slots: Vec<_> = self
            .values
            .iter()
            .enumerate()
            .filter(|(_, m)| has(&m.col) || self.calculated.contains_key(&m.col))
            .map(|(n, _)| n)
            .collect();
        let mut config = self.clone();
        config.remap_values(|n| slots.iter().position(|old| *old == n));
        let (down, across) = (columns(&config.rows), columns(&config.cols));

        // Every group with the first of its rows, the first row with each value, which says how it
        // is written, and what is in each cell. None stands for all groups.
        let mut groups: [BTreeSet<Vec<Key>>; 2] = Default::default();
        let mut firsts: BTreeMap<(usize, Key), u32> = BTreeMap::new();
        let mut tallies = Tallies::new();
        let fields = [&down[..], &across[..]];
        for (row, own) in config.selected(source, fields, &values) {
            for (group, own) in groups.iter_mut().zip(&own) {
                group.insert(own.clone());
            }
            for (n, &g) in down.iter().chain(&across).enumerate() {
                let first = firsts.entry((n, source.key(g, row)));
                first.or_insert(row);
            }
            let parents = (1..=own[0].len()).rev().map(|n| Some(own[0][..n].to_vec()));
            for parent in parents.chain([None]) {
                let stacks = (1..=own[1].len()).rev().map(|n| Some(own[1][..n].to_vec()));
                for stack in stacks.chain([None]) {
                    let cell = tallies.entry([parent.clone(), stack]);
                    let cell = cell.or_insert_with(|| vec![Tally::default(); values.len()]);
                    for (tally, m) in cell.iter_mut().zip(&values) {
                        if !self.calculated.contains_key(&m.col) {
                            tally.add(&source.value(m.col, row), m.how);
                        }
                    }
                }
            }
        }
        calculated::fill(source, &values, &config.calculated, &mut tallies);
        let groups: [Vec<_>; 2] = std::array::from_fn(|axis| {
            let mut keys: Vec<_> = groups[axis].iter().cloned().collect();
            keys.sort_by(|a, b| {
                for (n, g) in fields[axis].iter().enumerate() {
                    if a[n] != b[n] {
                        return compare(&a[..=n], &b[..=n], g.sort, &values, &tallies, axis);
                    }
                }
                Ordering::Equal
            });
            keys
        });
        let axis = usize::from(down.is_empty());
        let siblings = groups[axis].clone();
        let [lines, stacks] = groups;
        let lines = match down.is_empty() {
            true => vec![],
            false => with_subtotals(lines, &down),
        };
        let stacks = with_subtotals(stacks, &across);
        let first = |n: usize, key: &Key| firsts[&(n, key.clone())];
        // One stack of values for each group across, and one for all of them.
        let stacks: Vec<_> = match across.is_empty() {
            true => vec![None],
            false => stacks.iter().map(Some).chain([None]).collect(),
        };
        let left = down.len().max(1);
        let each = values.len().max(usize::from(!across.is_empty()));
        let wide = left + stacks.len() * each;
        let footer = !values.is_empty();
        let summary = footer || (!values.is_empty() && down.is_empty());
        let high = 1 + lines.len() + usize::from(summary);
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
        let field = |col| {
            let calculated = self.calculated.get(&col);
            calculated.map_or_else(|| source.field(col), |c| c.name.clone())
        };
        for (n, g) in down.iter().enumerate() {
            put(n, 0, &Value::text(field(g.col)), bold);
        }
        let titles: Vec<_> = values
            .iter()
            .map(|m| match self.showing(m.show_as, source.t.cols) {
                ShowAs::Values if self.calculated.contains_key(&m.col) => field(m.col),
                ShowAs::Values => format!("{} ({})", field(m.col), m.how.name()),
                show => format!("{} of {}, {}", m.how.name(), field(m.col), show.name()),
            })
            .collect();
        for (n, stack) in stacks.iter().enumerate() {
            let group = stack.map(|keys| {
                let texts = across.iter().zip(keys);
                let texts = texts.enumerate().map(|(n, (g, key))| {
                    g.every
                        .label(key)
                        .unwrap_or_else(|| source.text(g.col, first(down.len() + n, key)))
                });
                let name = texts.filter(|s| !s.is_empty()).collect::<Vec<_>>();
                match keys.len() < across.len() {
                    true => format!("{} Total", name.join(" · ")),
                    false => name.join(" · "),
                }
            });
            let group = group.or_else(|| (!across.is_empty()).then(|| TOTAL.into()));
            for m in 0..each {
                let title = match (&group, titles.get(m)) {
                    (Some(group), Some(title))
                        if each > 1 || values[m].show_as != ShowAs::Values =>
                    {
                        format!("{group} · {title}")
                    }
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
            .map(|m| match (m.show_as.percent(), m.how.is_alike()) {
                _ if m.show_as == ShowAs::Rank => Style::default(),
                (_, true)
                    if m.show_as == ShowAs::Difference
                        && !self.calculated.contains_key(&m.col)
                        && source.numbers(m.col).format.kind() == Format::Date =>
                {
                    Style::default()
                }
                (true, _) => Style {
                    format: Format::Percent,
                    decimals: Some(2),
                    ..Style::default()
                },
                _ if self.calculated.contains_key(&m.col) => Style::default(),
                (_, true) => source.numbers(m.col),
                _ => Style::default(),
            })
            .collect();
        let mut before: Option<&Vec<Key>> = None;
        let mut refused = false;
        let mut displayed = BTreeMap::new();
        let mut prepared = vec![vec![]; values.len() * stacks.len()];
        let all: Vec<_> = lines
            .iter()
            .map(Some)
            .chain(summary.then_some(None))
            .collect();
        let across_steps = steps(stacks.iter().copied(), across.len());
        let down_steps = steps(all.iter().copied(), down.len());
        for (n, (key, step)) in all.into_iter().zip(down_steps).enumerate() {
            let line = n + 1;
            let part = key.is_some_and(|key| key.len() < down.len());
            match key {
                // A group within a group only says once which one that is.
                Some(key) => {
                    for (n, g) in down.iter().enumerate().take(key.len()) {
                        let at = Pos::new(g.col, first(n, &key[n]));
                        if part && n + 1 == key.len() {
                            let name = g.every.label(&key[n]);
                            let name = name.unwrap_or_else(|| source.text(g.col, at.row));
                            put(n, line, &Value::text(format!("{name} Total")), bold);
                        } else if self.layout.repeat_names
                            || before.is_none_or(|b| !b.starts_with(&key[..=n]))
                        {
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
                None if !down.is_empty() || self.layout.grand_totals[1] => {
                    put(0, line, &Value::text(TOTAL), bold)
                }
                None => {}
            }
            before = key;
            for (n, stack) in stacks.iter().enumerate() {
                let place = [key.cloned(), stack.cloned()];
                for (m, v) in values.iter().enumerate() {
                    let mut style = Style {
                        bold: key.is_none() || part,
                        ..looks[m]
                    };
                    let total = (!down.is_empty() && key.is_none())
                        || (axis == 0 && across_steps[n].is_none())
                        || (!across.is_empty() && stack.is_none());
                    let slot = usize::from(axis == 0) * n * values.len() + m;
                    let at = if axis == 0 { step } else { across_steps[n] };
                    let state = (&mut prepared[slot], at, &mut refused);
                    let value = shown(v, m, place.clone(), &tallies, &siblings, axis, total, state);
                    let value =
                        if self.layout.zero && value == Value::Empty && v.show_as == ShowAs::Values
                        {
                            if style.format.kind() == Format::Date {
                                style.format = Format::Number;
                                style.decimals = Some(0);
                            }
                            Value::Num(0.0)
                        } else {
                            value
                        };
                    put(left + n * each + m, line, &value, style);
                    if capture && v.show_as != ShowAs::Values {
                        let all = displayed.entry(place.clone()).or_insert_with(|| {
                            vec![
                                crate::engine::eval::Computed {
                                    value: Value::Empty,
                                    format: Format::Auto,
                                };
                                values.len()
                            ]
                        });
                        all[m] = crate::engine::eval::Computed {
                            value,
                            format: style.format,
                        };
                    }
                }
            }
        }
        if refused {
            return Err(UNSURE.into());
        }
        let (cols, rows) = (wide as u32, high as u32);
        let header_col = !down.is_empty();
        Ok(Made {
            data: capture.then(|| {
                Arc::new(data::Data::new(
                    source,
                    [&down, &across],
                    &values,
                    &titles,
                    &looks,
                    tallies,
                    displayed,
                    &config.calculated,
                ))
            }),
            cells,
            cols,
            rows,
            header_col,
            footer,
            grouped: [
                [
                    left as u32,
                    cols - if across.is_empty() { 0 } else { each as u32 },
                    cols,
                ],
                [
                    1,
                    if down.is_empty() && !values.is_empty() {
                        1
                    } else {
                        rows - u32::from(footer)
                    },
                    rows,
                ],
            ],
            basis: Some(drill::Basis::new(
                lines
                    .iter()
                    .cloned()
                    .map(Some)
                    .chain(summary.then_some(None))
                    .collect(),
                stacks.iter().map(|stack| stack.cloned()).collect(),
                left,
                values.len(),
                [&down, &across],
                &values,
            )),
        })
    }
}

/// Where the columns or rows of a chart are after there are more groups or fewer. One that shows
/// all of them goes on doing so, with or without their totals.
fn follow((from, to): (u32, u32), whole: bool, old: [u32; 3], new: [u32; 3]) -> (u32, u32) {
    if old == new {
        return (from, to);
    }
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
        let count = |p: &Pivot| p.rows.iter().filter(|g| g.col < MAX_TABLE_COLS).count();
        let left = pivot.map_or(1, count).max(1) as u32;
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
        self.ideas.clear();
        self.basis = None;
        self.data = None;
        self.footer &= self.pivot.is_none() || self.header_col;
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
        let changed = self.data != made.data;
        if changed {
            self.data = made.data;
        }
        self.basis = made.basis;
        self.grouped = Some(made.grouped);
        made.cells
            .retain(|at, _| at.col < made.cols && at.row < made.rows);
        let mut sheet = self.sheet.clone();
        sheet.header = !self.failed || made.rows > 1;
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
            return changed;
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
            // Pivot headings are written before results are recalculated.
            true if t.pivot.is_some() => t
                .sheet
                .cell(Pos::new(col, 0))
                .map(|c| c.input.strip_prefix('\'').unwrap_or(&c.input).to_owned())
                .unwrap_or_default(),
            true => self.results.display(i, Pos::new(col, 0)),
            false => String::new(),
        };
        let mut headings: Vec<_> = (0..t.cols).map(heading).collect();
        if let Some(pivot) = &t.pivot {
            let cols = self
                .pivot_source(i)
                .map_or(0, |source| self.tables[source].cols);
            let fields = pivot.rows.iter().filter(|g| g.col < cols);
            for (g, name) in fields.zip(&mut headings) {
                *name = format!("{name} [{:?}]", g.every);
            }
            if pivot.cols.iter().any(|g| g.col < cols) {
                let each = pivot
                    .values
                    .iter()
                    .filter(|m| m.col < cols || pivot.calculated.contains_key(&m.col))
                    .count()
                    .max(1);
                for name in headings.iter_mut().rev().take(each) {
                    name.push_str("\0Grand Total");
                }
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
        let reads = |i: usize, at: Pos, input: &str| {
            self.results
                .dynamic_reads(i, at)
                .unwrap_or_else(|| {
                    names::value_references(input)
                        .into_iter()
                        .filter_map(|r| Some((r.source(&self.tables, i)?, r.reference.rect())))
                        .collect()
                })
                .into_iter()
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
        let mut others = formulas.iter();
        if !others.any(|((i, at), input)| reads(*i, *at, input).any(|(t, _)| sources[t].is_some()))
        {
            formulas.clear();
        }
        // The columns that a pivot table reads, without a footer unless someone named its rows.
        let fields = |i: usize| {
            let from = sources[i].expect("a pivot table with a source");
            let t = &self.tables[from];
            let end = t.rows - 1;
            let pivot = self.tables[i].pivot.as_ref().expect("a pivot table");
            let [first, last] = match pivot.span {
                Some([head, last]) if last != OPEN => [head, last.min(end)],
                span => [
                    span.map_or(0, |[head, _]| head),
                    end - u32::from(t.is_footer(end)),
                ],
            };
            let cols = pivot.fields().filter(move |col| *col < t.cols);
            cols.filter(move |_| first <= last).map(move |col| {
                let column = Rect::new(Pos::new(col, first), Pos::new(col, last));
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
                        todo.extend(left.remove(&at).into_iter().flat_map(|f| reads(i, at.1, f)));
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
        let capture = self
            .tables
            .iter()
            .flat_map(|t| t.sheet.cells().values())
            .any(|cell| {
                cell.is_formula() && cell.input.to_ascii_uppercase().contains("GETPIVOTDATA")
            });
        for i in 0..self.tables.len() {
            if let Some(source) = self.pivot_source(i)
                && self.tables[source].pivot.is_some()
                && !self.tables[source].failed
                && self.tables[i].pivot.as_ref().unwrap().heads.is_empty()
            {
                let headings = self.headings(source);
                self.tables[i]
                    .pivot
                    .as_mut()
                    .unwrap()
                    .follow_headings(headings);
            }
        }
        let mut circular = self.circular();
        let pivots = 0..self.tables.len();
        let pivots: Vec<_> = pivots.filter(|&i| self.tables[i].pivot.is_some()).collect();
        let before: Vec<_> = pivots.iter().map(|&i| self.tables[i].clone()).collect();
        // One round for each that reads another one, and one to see that all is done.
        for _ in 0..=pivots.len() + 1 {
            let mut changed = false;
            for (&i, before) in pivots.iter().zip(&before) {
                let Some(source) = self.pivot_source(i) else {
                    continue;
                };
                if self.tables[source].pivot.is_some() && !self.tables[source].failed {
                    let headings = self.headings(source);
                    self.tables[i]
                        .pivot
                        .as_mut()
                        .unwrap()
                        .follow_headings(headings);
                }
                let room = self.free_columns() + self.tables[i].cols;
                let made = match circular.contains(&i) {
                    true => Err("This can’t be worked out, since its source reads it.".into()),
                    false => self.summary_of(source, i, room, capture),
                };
                self.tables[i].failed = made.is_err();
                let made = made.unwrap_or_else(|why| {
                    let mut size = before.clone();
                    if circular.contains(&i) {
                        for (at, cell) in self.tables[i].sheet.cells() {
                            size.sheet.put(*at, cell.clone());
                        }
                        size.cols = size.cols.max(self.tables[i].cols);
                        size.rows = size.rows.max(self.tables[i].rows);
                    }
                    Made::message(&why, &size, room)
                });
                changed |= self.tables[i].refill(made);
                // As the fields are now, which these cells come from.
                let t = &mut self.tables[i];
                if t.failed {
                    t.grouped = Some(before.groups());
                }
            }
            if !changed {
                break;
            }
            self.results.again(&self.tables);
            circular = self.circular();
        }
        for (i, before) in pivots.into_iter().zip(before) {
            self.settle(i, &before);
            let ideas = self.pivot_ideas(i);
            self.tables[i].ideas = ideas;
        }
    }

    /// The new cells of a pivot table, or why there are none.
    fn summary_of(
        &self,
        source: usize,
        i: usize,
        room: u32,
        capture: bool,
    ) -> Result<Made, String> {
        let pivot = self.tables[i].pivot.as_ref().expect("a pivot table");
        let (t, results) = (&self.tables[source], &self.results);
        if t.failed {
            return Err(format!("“{}” can’t be shown right now.", t.name));
        }
        let cols = pivot.data_fields().filter(|col| *col < t.cols).collect();
        let source = Source {
            t,
            i: source,
            results,
            cols,
            span: pivot.span,
        };
        pivot.make(&source, room, capture)
    }

    /// What a pivot table of this one would show, with all totals that it can have if there is room
    /// for them, or else with its own.
    #[cfg(target_os = "macos")]
    pub(super) fn pivot_numbers(&self, i: usize, pivot: &Pivot) -> Result<Shown, String> {
        let mut all = pivot.clone();
        for group in all.rows.iter_mut().chain(&mut all.cols) {
            group.subtotals = true;
        }
        let t = &self.tables[i];
        let source = Source {
            t,
            i,
            results: &self.results,
            cols: pivot.data_fields().filter(|col| *col < t.cols).collect(),
            span: pivot.span,
        };
        let make = |pivot: &Pivot| pivot.make(&source, MAX_TABLE_COLS, false);
        let made = make(&all).or_else(|_| make(pivot))?;
        let [[left, ..], [top, ..]] = made.grouped;
        let basis = made.basis.expect("where its values are from");
        let cells = made.cells.iter();
        let cells = cells.filter(|(at, _)| at.col >= left && at.row >= top);
        let numbers = cells.filter_map(|(at, cell)| {
            let n: f64 = cell.input.parse().ok()?;
            n.is_finite().then(|| (n, basis.is_shown(*at, pivot)))
        });
        Ok(Shown {
            cols: made.cols,
            numbers: numbers.collect(),
            size: basis.size(pivot),
        })
    }

    /// Lets what points at the cells of a pivot table follow them. That waits for the end, since it
    /// can be smaller for a round.
    fn settle(&mut self, i: usize, before: &Table) {
        let old = before.groups();
        let t = &mut self.tables[i];
        t.hidden_rows.clear();
        t.hidden_cols.clear();
        if let Some(p) = &t.pivot {
            if !p.layout.grand_totals[0] && !p.cols.is_empty() {
                t.hidden_cols.extend(t.groups()[0][1]..t.cols);
            }
            if !p.layout.grand_totals[1] && t.header_col && t.footer {
                t.hidden_rows.insert(t.rows - 1);
            }
        }
        for col in 0..self.tables[i].cols {
            let t = &self.tables[i];
            if !t.sheet.widths().contains_key(&col)
                || t.pivot
                    .as_ref()
                    .is_some_and(|p| p.auto_widths.get(&col) == Some(&t.sheet.width(col)))
            {
                let width = crate::engine::sheet::column_width(
                    self.fitted_width(i, col).clamp(DEFAULT_COL_WIDTH, WIDE),
                );
                let t = &mut self.tables[i];
                t.sheet.set_width(col, width);
                t.pivot.as_mut().unwrap().auto_widths.insert(col, width);
            }
        }
        let t = &mut self.tables[i];
        // Rows come and go, so what someone did to one would soon be about another.
        (t.filter, t.sort) = (None, vec![]);
        t.categories = Default::default();
        t.heights.retain(|row, _| *row < t.rows);
        let t = &self.tables[i];
        let new = t.groups();
        let charts = self.charts.iter_mut();
        for chart in charts.filter(|c| c.table == i && !c.unlinked) {
            let selected = chart.series.and_then(|col| match before.basis.as_ref() {
                Some(old) => t.basis.as_ref()?.column(old, col),
                None => Some(col),
            });
            let (min, max) = (chart.range.min, chart.range.max);
            let mut cols = follow((min.col, max.col), chart.whole[0], old[0], new[0]);
            if chart.whole[0] && min.col == old[0][0] {
                cols.0 = new[0][0].min(cols.1);
            }
            if !chart.whole[0]
                && let Some((was, now)) = before.basis.as_ref().zip(t.basis.as_ref())
            {
                match now.range(was, (min.col, max.col)) {
                    Some(span) => cols = span,
                    None => {
                        chart.unlink();
                        continue;
                    }
                }
            }
            let data = |t: &Table, [start, end, total]: [u32; 3]| {
                [start, if t.header_col { end } else { total }, total]
            };
            let (whole, old, new) = (chart.whole[1], data(before, old[1]), data(t, new[1]));
            let rows = match before.basis.as_ref().zip(t.basis.as_ref()) {
                Some((was, now)) if !whole => {
                    let less = |[start, end, total]: [u32; 3], n| [start, end - n, total - n];
                    now.rows(was, (min.row, max.row), |[a, b], rows| {
                        follow(rows, false, less(old, a), less(new, b))
                    })
                }
                _ => Some(follow((min.row, max.row), whole, old, new)),
            };
            let Some(rows) = rows else {
                chart.unlink();
                continue;
            };
            let (min, max) = (Pos::new(cols.0, rows.0), Pos::new(cols.1, rows.1));
            chart.range = Rect::new(min, max);
            chart.series = selected.filter(|col| (min.col..=max.col).contains(col));
        }
        if self.active.0 == i {
            self.active.1 = t.clamp(self.active.1);
            if !t.col_visible(self.active.1.col) {
                self.active.1.col = t.next_col(self.active.1.col, -1);
            }
            if !t.row_visible(self.active.1.row) {
                self.active.1.row = t.next_row(self.active.1.row, -1);
            }
            self.far = self.far.map(|far| t.clamp(far));
        }
    }

    /// Changes the pivot tables of a table, also as they came from Google Sheets.
    fn each_reading(
        &mut self,
        source: usize,
        change: impl Fn(&mut Pivot, Option<&mut drill::Basis>),
    ) {
        let id = self.tables[source].id;
        for t in &mut self.tables {
            if let Some(pivot) = t.pivot.as_mut().filter(|pivot| pivot.source == id) {
                change(pivot, t.basis.as_mut());
                if let Some(origin) = &mut pivot.origin {
                    change(&mut origin.made, None);
                }
            }
        }
    }

    /// Pivot tables follow the columns of a table, and the rows that count, when it gets some or
    /// loses some.
    pub(super) fn splice_pivots(&mut self, source: usize, edit: Splice) {
        self.each_reading(source, |pivot, basis| {
            if edit.cols {
                pivot.follow(|col| edit.moved(col));
                if let Some(basis) = basis {
                    basis.follow(|col| edit.moved(col));
                }
            } else {
                // Without any of them there is nothing left to count.
                let moved = |rows| super::charts::moved(rows, edit);
                pivot.follow_rows(|rows| moved(rows).unwrap_or(Rect::cell(rows.min)));
            }
        });
    }

    /// The same when columns or rows of a table change places.
    pub(super) fn reorder_pivots(
        &mut self,
        source: usize,
        cols: bool,
        col: impl Fn(u32) -> u32,
        rows: impl Fn(Rect) -> Rect,
    ) {
        self.each_reading(source, |pivot, basis| {
            if cols {
                pivot.follow(|n| Some(col(n)));
                if let Some(basis) = basis {
                    basis.follow(|n| Some(col(n)));
                }
            } else {
                pivot.follow_rows(&rows);
            }
        });
    }

    /// Takes the subtotals out of pivot tables that are about to become ordinary ones, if a chart
    /// or another pivot table reads them, which would count these rows and columns as well then.
    pub(super) fn drop_subtotals(&mut self, gone: &[usize]) {
        let last = |i: usize| {
            self.pivot_source(i)
                .is_some_and(|source| gone.contains(&source))
        };
        let lost = |i: &usize| {
            !gone.contains(i) && last(*i) && self.has_subtotals(*i) && self.is_summarized(*i, gone)
        };
        let lost: Vec<_> = (0..self.tables.len()).filter(lost).collect();
        for i in &lost {
            let pivot = self.tables[*i].pivot.as_mut().expect("a pivot table");
            for group in pivot.rows.iter_mut().chain(&mut pivot.cols) {
                group.subtotals = false;
            }
        }
        if !lost.is_empty() {
            self.recalculate();
        }
    }

    pub(super) fn has_subtotals(&self, i: usize) -> bool {
        let t = &self.tables[i];
        (0..t.rows).any(|row| t.subtotal(row).is_some())
            || (0..t.cols).any(|col| t.is_subtotal(col))
    }

    /// Whether a chart or a pivot table reads a table, apart from those that go.
    pub(super) fn is_summarized(&self, i: usize, gone: &[usize]) -> bool {
        let mut charts = self.charts.iter();
        let mut pivots = (0..self.tables.len()).filter(|pivot| !gone.contains(pivot));
        charts.any(|chart| !chart.unlinked && chart.table == i)
            || pivots.any(|pivot| self.pivot_source(pivot) == Some(i))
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
                self.make_plain(i);
                names.push(self.tables[i].name.clone());
            }
        }
        names
    }
}

/// Commands that change the cells of a table, their look, or which rows and columns there are.
const CHANGES: &str = "paste-values formula-values delete clear cut paste function note delete-notes merge-cells \
    unmerge-cells row-above row-below col-left col-right delete-rows delete-cols hide-rows hide-cols fill-down fill-right \
    autofill-down autofill-right autofill-up autofill-left \
    filter-more header header-col footer highlight paste-style clear-style bold italic underline \
    strike bigger smaller left center right top middle bottom wrap auto number currency percent \
    date text checkbox rating choices fraction numerals duration custom-format more-decimals fewer-decimals";

pub(super) fn changes_cells(id: &str) -> bool {
    if id == "empty-rows" {
        return true;
    }
    if matches!(id, "trim-text" | "upper-text" | "lower-text" | "title-text") {
        return true;
    }
    if matches!(id, "join-space" | "join-comma" | "join-none") {
        return true;
    }
    if id == "split-column" {
        return true;
    }
    if id.starts_with("duration:") || id.starts_with("border:") {
        return true;
    }
    if id == "delete-duplicates" {
        return true;
    }
    if id == "transpose-table" {
        return true;
    }
    if matches!(
        id,
        "paste-transposed" | "paste-formats" | "stepper" | "slider"
    ) {
        return true;
    }
    CHANGES.split(' ').any(|change| change == id)
        || id.starts_with("total-")
        || id.starts_with("stamp-")
        || [
            "size:",
            "pattern:",
            "radix:",
            "filter:",
            "filter-more:",
            "sort-",
        ]
        .iter()
        .any(|group| id.starts_with(group))
}

impl Canvas {
    /// Says why nothing happens when someone wants to change the cells of a pivot table.
    pub(super) fn is_fixed(&mut self, tx: &mut Tx) -> bool {
        if self.refuse_locked(self.project().locked_selection(), tx) {
            return true;
        }
        let fixed = self.project().in_pivot();
        if fixed {
            self.refuse(FIXED, tx);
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
            span: None,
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
        self.deselect_chart(tx);
        tx.blur();
        self.project_mut().selected = vec![i];
        // Its fields are there to be changed.
        self.inspector = true;
        tx.instant();
    }
}
