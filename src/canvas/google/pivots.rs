//! Pivot tables of a spreadsheet. Google gives what they show as values, which come along like any
//! others, and describes them in their first cell. Where this app can work out the same, it adds a
//! pivot table of its own next to those values, which follows every change here at once. The one
//! in Google stays as it is.

use super::grid::{condition, has_value};
use super::import::Import;
use super::{Twin, names};
use crate::canvas::filters::Keep;
use crate::canvas::layout::{GAP, MAX_TABLE_ROWS};
use crate::canvas::pivot::{
    Every, Group, How, Layout, Measure, OPEN, Order, Origin, Pivot, ShowAs, Shown, Top,
};
use crate::canvas::{Canvas, Project, Table};
use crate::engine::{Pos, Sheet, Value as CellValue};
use crate::theme::{Theme, font};
use rune::{Cursor, El, Tx, col, el, text};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

type Result<T> = std::result::Result<T, String>;

// Each says why there is none here, after “because”.
const OUTSIDE: &str = "its data comes from outside of the spreadsheet";
const LOST: &str = "the table it reads isn’t on this canvas";
const HEADINGS: &str = "the table it reads has other headings here";
const FORMULA: &str = "it has a formula of its own";
const BY_HAND: &str = "someone put its groups together by hand";
const DATES: &str = "it groups dates in a way that isn’t available here";
const RANGES: &str = "it groups numbers in a way that isn’t available here";
const FILTER: &str = "it has a filter that isn’t available here";
const BY_NAME: &str = "it shows only the first of its groups by name";
const EMPTY: &str = "it doesn’t show any numbers";
const DIFFERENT: &str = "its numbers would be different here";
const LARGE: &str = "it would be too large here";
const FULL: &str = "this canvas has no room for more columns";
/// The columns that stay free for what else comes from Google.
const SPARE: u32 = 52;
/// A group of blank cells has no name, and may have no values either.
const BLANK: u32 = 1;
/// How many rows can be here that are not in Google yet, or the other way around.
const FAR: i32 = 100;

/// A pivot table as it is in Google.
pub(super) struct Found {
    tab: i32,
    /// Its first cell, by column and row.
    at: (u32, u32),
    raw: Value,
    /// What Google worked out from there on, by how many rows and columns it is away, and the
    /// number if it is one.
    cells: Vec<((u32, u32), Option<f64>)>,
    /// How many rows and columns there is room for it.
    room: (u32, u32),
    /// How far down others begin to its left, and how far to the right above it. They can fill
    /// cells after its last ones.
    others: (u32, u32),
}

pub(super) fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn number(v: &Value) -> u32 {
    // Google leaves out what is zero.
    v.as_u64().map_or(0, |n| n.min(u64::from(u32::MAX)) as u32)
}

/// The cells around pivot tables, by row and column.
#[derive(Default)]
struct Cells {
    /// What Google worked out, and the number if it is one.
    shown: BTreeMap<(u32, u32), Option<f64>>,
    typed: BTreeSet<(u32, u32)>,
}

impl Cells {
    /// Up to where a pivot table can reach that begins here. All of its cells are worked out, so
    /// what someone typed is outside of it, but others that are worked out can be next to it.
    fn end(&self, (top, left): (u32, u32)) -> (u32, u32) {
        let (mut bottom, mut right) = (top, left);
        let typed = |rows: [u32; 2], cols: [u32; 2]| {
            let mut rows = rows[0]..=rows[1];
            rows.any(|row| {
                self.typed
                    .range((row, cols[0])..=(row, cols[1]))
                    .next()
                    .is_some()
            })
        };
        let shown = |rows: [u32; 2], cols: [u32; 2]| {
            let mut rows = rows[0]..=rows[1];
            rows.any(|row| {
                self.shown
                    .range((row, cols[0])..=(row, cols[1]))
                    .next()
                    .is_some()
            })
        };
        loop {
            let before = (bottom, right);
            let wider = |right: u32| {
                let next =
                    (right + 1..=right + 1 + BLANK).find(|&col| shown([top, bottom], [col; 2]))?;
                (!typed([top, bottom], [right + 1, next])).then_some(next)
            };
            while let Some(next) = wider(right) {
                right = next;
            }
            let longer = |bottom: u32| {
                let next = (bottom + 1..=bottom + 1 + BLANK)
                    .find(|&row| shown([row; 2], [left, right]))?;
                (!typed([bottom + 1, next], [left, right])).then_some(next)
            };
            while let Some(next) = longer(bottom) {
                bottom = next;
            }
            if before == (bottom, right) {
                return before;
            }
        }
    }
}

/// The pivot tables of a tab, without those that nobody filled in yet.
pub(super) fn find(sheet: &Value, tab: i32) -> Vec<Found> {
    let cells = || {
        list(&sheet["data"]).iter().flat_map(|block| {
            let (x, y) = (number(&block["startColumn"]), number(&block["startRow"]));
            let rows = (y..).zip(list(&block["rowData"]));
            rows.flat_map(move |(row, line)| {
                let cells = (x..).zip(list(&line["values"]));
                cells.map(move |(col, cell)| ((row, col), cell))
            })
        })
    };
    let filled = |raw: &Value| {
        ["rows", "columns", "values"]
            .iter()
            .any(|key| !list(&raw[key]).is_empty())
    };
    let begins = cells().filter(|(_, cell)| has_value(&cell["pivotTable"]));
    let begins: Vec<_> = begins.map(|(at, cell)| (at, &cell["pivotTable"])).collect();
    if begins.is_empty() {
        return vec![];
    }
    let mut all = Cells::default();
    for (at, cell) in cells() {
        if has_value(&cell["userEnteredValue"]) {
            all.typed.insert(at);
        } else if has_value(&cell["effectiveValue"]) {
            let n = cell["effectiveValue"]["numberValue"].as_f64();
            all.shown.insert(at, n);
        }
    }
    all.typed.extend(begins.iter().map(|(at, _)| *at));
    let formulas = cells().filter(|(_, cell)| !cell["userEnteredValue"]["formulaValue"].is_null());
    let fill: Vec<_> = formulas
        .map(|(at, _)| at)
        .chain(begins.iter().map(|(at, _)| *at))
        .collect();
    let begins = begins.into_iter().filter(|(_, raw)| filled(raw));
    let found = begins.map(|((top, left), raw)| {
        let below = fill.iter().filter(|(_, col)| *col < left);
        let below = below.map(|(row, _)| row.saturating_sub(top)).max();
        let right = fill.iter().filter(|(row, _)| *row < top);
        let right = right.map(|(_, col)| col.saturating_sub(left)).max();
        let (bottom, end) = all.end((top, left));
        let after = all.shown.range((top, left)..);
        let after = after.filter(|((_, col), _)| *col >= left);
        let cells = after.map(|((row, col), n)| ((row - top, col - left), *n));
        Found {
            tab,
            at: (left, top),
            raw: raw.clone(),
            cells: cells.collect(),
            room: (bottom - top + 1, end - left + 1),
            others: (below.unwrap_or(0), right.unwrap_or(0)),
        }
    });
    found.collect()
}

fn every(rule: &Value) -> Result<Every> {
    let (dates, ranges) = (&rule["dateTimeRule"], &rule["histogramRule"]);
    if !dates.is_null() {
        return Ok(match dates["type"].as_str() {
            Some("YEAR") => Every::Year,
            Some("YEAR_QUARTER") => Every::Quarter,
            Some("YEAR_MONTH") => Every::Month,
            Some("YEAR_MONTH_DAY") => Every::Day,
            Some("DAY_OF_WEEK") => Every::Weekday,
            Some("MONTH") => Every::MonthOfYear,
            Some("QUARTER") => Every::QuarterOfYear,
            _ => return Err(DATES.into()),
        });
    }
    if !ranges.is_null() {
        let size = ranges["interval"].as_f64().filter(|size| *size > 0.0);
        // They count from zero here. What is outside of a smallest and largest range has
        // different numbers, which is seen later.
        let begins = ranges["start"].as_f64().unwrap_or(0.0);
        let size = size.filter(|size| ((begins / size).round() * size - begins).abs() < 1e-9);
        return size.map(Every::Range).ok_or_else(|| RANGES.into());
    }
    match rule.is_null() {
        true => Ok(Every::Unique),
        false => Err(BY_HAND.into()),
    }
}

/// Whether some groups only show their total there.
fn collapsed(group: &Value) -> bool {
    let values = list(&group["valueMetadata"]);
    values.iter().any(|value| value["collapsed"] == true)
}

/// Google's fields for the rows or the columns. Each says whether those around it have totals.
fn groups(fields: &Value, left: u32, values: usize) -> Result<Vec<Group>> {
    let fields = list(fields);
    let group = |(n, field): (usize, &Value)| {
        let descending = field["sortOrder"] == "DESCENDING";
        let by = &field["valueBucket"];
        let by = (!by.is_null()).then(|| number(&by["valuesIndex"]) as usize);
        let by = by.filter(|value| *value < values);
        let top = match number(&field["groupLimit"]["countLimit"]) {
            0 => None,
            count => Some(Top {
                value: by.ok_or(BY_NAME)?,
                count: count as usize,
                bottom: !descending,
                other: false,
            }),
        };
        let inner = fields.get(n + 1);
        Ok(Group {
            col: left.saturating_add(number(&field["sourceColumnOffset"])),
            every: every(&field["groupRule"])?,
            sort: Order {
                value: by,
                descending,
            },
            top,
            subtotals: inner.is_some_and(|inner| inner["showTotals"] == true || collapsed(field)),
        })
    };
    fields.iter().enumerate().map(group).collect()
}

fn measure(value: &Value, left: u32) -> Result<Measure> {
    let how = match value["summarizeFunction"].as_str() {
        _ if !value["formula"].is_null() => return Err(FORMULA.into()),
        Some("SUM") => How::Sum,
        Some("COUNTA") => How::Count,
        Some("COUNT") => How::Numbers,
        Some("COUNTUNIQUE") => How::Unique,
        Some("AVERAGE") => How::Average,
        Some("MAX") => How::Max,
        Some("MIN") => How::Min,
        Some("MEDIAN") => How::Median,
        Some("PRODUCT") => How::Product,
        Some("STDEV") => How::Deviation,
        Some("VAR") => How::Variance,
        Some("CUSTOM") | None => return Err(FORMULA.into()),
        Some(other) => return Err(format!("it uses {other}, which isn’t available here")),
    };
    Ok(Measure {
        col: left.saturating_add(number(&value["sourceColumnOffset"])),
        how,
        show_as: match value["calculatedDisplayType"].as_str() {
            Some("PERCENT_OF_ROW_TOTAL") => ShowAs::RowTotal,
            Some("PERCENT_OF_COLUMN_TOTAL") => ShowAs::ColumnTotal,
            Some("PERCENT_OF_GRAND_TOTAL") => ShowAs::GrandTotal,
            _ => ShowAs::Values,
        },
    })
}

/// What a row needs to count. Older files have the filters by column. A list of values has no
/// effect if others are visible by default, unless `listed` says so.
fn filters(raw: &Value, left: u32, listed: bool) -> Result<Vec<(u32, Keep)>> {
    let specs = list(&raw["filterSpecs"]).iter();
    let mut all: Vec<_> = specs
        .map(|spec| (number(&spec["columnOffsetIndex"]), &spec["filterCriteria"]))
        .collect();
    if all.is_empty() {
        let old = raw["criteria"].as_object().into_iter().flatten();
        all = old
            .map(|(col, criteria)| Ok((col.parse().map_err(|_| FILTER)?, criteria)))
            .collect::<Result<_>>()?;
    }
    let mut out = vec![];
    for (col, criteria) in all {
        let col = left.saturating_add(col);
        let chosen = list(&criteria["visibleValues"]);
        if (listed || criteria["visibleByDefault"] != true) && !chosen.is_empty() {
            let names = chosen.iter().map(|name| name.as_str().map(str::to_owned));
            let names: Option<BTreeSet<_>> = names.collect();
            out.push((col, Keep::Values(names.ok_or(FILTER)?)));
        }
        if !criteria["condition"].is_null() {
            let (test, with) = condition(&criteria["condition"]).ok_or(FILTER)?;
            out.push((col, Keep::Rule(test, with)));
        }
    }
    Ok(out)
}

/// The pivot table that a description is about, as far as this app has the same.
fn read(raw: &Value, source: Uuid, listed: bool) -> Result<Pivot> {
    if raw["source"].is_null() {
        return Err(OUTSIDE.into());
    }
    let left = number(&raw["source"]["startColumnIndex"]);
    let values = list(&raw["values"]).iter();
    let values: Vec<_> = values.map(|v| measure(v, left)).collect::<Result<_>>()?;
    // The outermost field says whether there is a total of everything.
    let totals = |key: &str| {
        let outer = list(&raw[key]).first();
        outer.is_none_or(|field| field["showTotals"] == true)
    };
    let mut fields = list(&raw["rows"]).iter().chain(list(&raw["columns"]));
    Ok(Pivot {
        source,
        span: None,
        rows: groups(&raw["rows"], left, values.len())?,
        cols: groups(&raw["columns"], left, values.len())?,
        values,
        filter: filters(raw, left, listed)?,
        heads: Default::default(),
        layout: Layout {
            grand_totals: [totals("columns"), totals("rows")],
            repeat_names: fields.any(|field| field["repeatHeadings"] == true),
            zero: false,
        },
        auto_widths: Default::default(),
        calculated: Default::default(),
        origin: None,
    })
}

/// The numbers of the first that the second doesn't have, or None if the second has more. Both
/// are in order. Sums can differ in their last digits.
fn beyond(all: &[f64], known: &[f64]) -> Option<Vec<f64>> {
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-9 + 1e-11 * a.abs().max(b.abs());
    let mut known = known.iter().peekable();
    let mut rest = vec![];
    for &n in all {
        match known.next_if(|k| near(n, **k)) {
            Some(_) => {}
            None => rest.push(n),
        }
    }
    known.next().is_none().then_some(rest)
}

impl Found {
    /// Whether this is what Google shows: all that is there is among its numbers, and there is a
    /// place for each, unless Google shows only a `part`. Which totals there are makes no
    /// difference to that if they can be `other` ones.
    fn shows(&self, shown: &Shown, part: bool, other: bool) -> bool {
        // A blank there can be a zero here.
        let sorted = |all: &mut dyn Iterator<Item = f64>| {
            let mut all: Vec<_> = all.filter(|n| n.abs() > 1e-9).collect();
            all.sort_unstable_by(f64::total_cmp);
            all
        };
        let all = sorted(&mut shown.numbers.iter().map(|(n, _)| *n));
        let [single, own] = [0, 1].map(|n| {
            let some = shown.numbers.iter().filter(|(_, is)| is[n]);
            sorted(&mut some.map(|(n, _)| *n))
        });
        let count = |key: &str| list(&self.raw[key]).len() as u32;
        let (rows, cols, values) = (count("rows"), count("columns"), count("values"));
        let down = values > 1 && self.raw["valueLayout"] == "VERTICAL";
        // Names of groups can be numbers, too. They are above its values and to their left.
        let names = (rows + u32::from(down)).max(1);
        let heads = 1 + cols + u32::from(values > 1 && cols > 0 && !down);
        let same = |(bottom, right): (u32, u32), all: &[f64], needed: &[f64]| {
            let there = self.cells.iter();
            let there = there.filter(|((row, col), _)| *row < bottom && *col < right);
            let there = there.filter_map(|(at, n)| Some((at, (*n)?)));
            let sure = there.clone();
            let sure = sure.filter(|((row, col), _)| *row >= heads && *col >= names);
            let sure = sorted(&mut sure.map(|(_, n)| n));
            let complete = || beyond(&sorted(&mut there.clone().map(|(_, n)| n)), needed);
            beyond(all, &sure).is_some()
                && match part {
                    true => !sure.is_empty(),
                    false => complete().is_some(),
                }
        };
        // Where others can be right next to it, it ends as soon as it has all of its groups.
        let [wide, high] = shown.size;
        let size = match down {
            true => (heads + high * values, names + wide),
            false => (heads + high, names + wide * values),
        };
        let within = |rows: u32, cols: u32| {
            let cells = self.cells.iter().map(|(at, _)| *at);
            cells.filter(move |(row, col)| *row < rows && *col < cols)
        };
        let rows: BTreeSet<_> = within(self.room.0, size.1).map(|(row, _)| row).collect();
        let cols: BTreeSet<_> = within(size.0, self.room.1).map(|(_, col)| col).collect();
        let ends = |size: u32, there: &BTreeSet<u32>, other: u32| {
            let more = (size..=size + BLANK).any(|n| there.contains(&n));
            !more || other >= size
        };
        let ends = ends(size.0, &rows, self.others.0) && ends(size.1, &cols, self.others.1);
        match (part, other) {
            (true, _) => same(self.room, &all, &[]),
            (_, true) => same(self.room, &all, &single),
            _ => same(self.room, &own, &own) || (ends && same(size, &own, &own)),
        }
    }

    /// The pivot table that shows the same on a canvas with all that Google has, and how many
    /// columns it takes at most.
    fn plan<'a>(&self, google: impl FnOnce() -> &'a Project) -> Result<(Pivot, u32)> {
        // What can never be the same is known without working anything out.
        read(&self.raw, Uuid::nil(), false)?;
        let (p, range) = (google(), &self.raw["source"]);
        let tab = range["sheetId"].as_i64().unwrap_or(0);
        let mut tables = p.tables.iter();
        let i = tables.position(|t| t.sheet_id.map(i64::from) == Some(tab));
        let i = i.ok_or(LOST)?;
        let head = number(&range["startRowIndex"]);
        let end = range["endRowIndex"].as_u64();
        let end = end.map_or(MAX_TABLE_ROWS, |end| end.min(MAX_TABLE_ROWS.into()) as u32);
        let part = ["rows", "columns"].iter().any(|key| {
            let fields = list(&self.raw[*key]);
            fields.iter().any(collapsed)
        });
        let first = read(&self.raw, p.tables[i].id, false)?;
        let other = read(&self.raw, p.tables[i].id, true)?;
        let other = (!other.same_definition(&first)).then_some(other);
        let mut tried = vec![];
        for mut pivot in [first].into_iter().chain(other) {
            let used = |row: &u32| {
                let mut cols = pivot.fields();
                cols.any(|col| p.results.value(i, Pos::new(col, *row)) != CellValue::Empty)
            };
            let last = (0..p.tables[i].rows).rev().find(used).ok_or(EMPTY)?;
            // One of everything goes on with rows that are added here. If a total that closes the
            // table counts in Google, all rows are named.
            let all = match head {
                0 => None,
                _ => Some([head, OPEN]),
            };
            let all = (end > last).then_some(all);
            let named = [head, end.saturating_sub(1).min(OPEN - 1)];
            let named = (named[0] < named[1]).then_some(Some(named));
            for span in all.into_iter().chain(named) {
                pivot.span = span;
                let shown = p.pivot_numbers(i, &pivot).map_err(|_| LARGE)?;
                if shown.numbers.is_empty() {
                    return Err(EMPTY.into());
                }
                if self.shows(&shown, part, false) {
                    return Ok((pivot, shown.cols));
                }
                tried.push((pivot.clone(), shown));
            }
        }
        // Google's description may leave it open which totals there are.
        let mut tried = tried.into_iter();
        let same = tried.find(|(_, shown)| self.shows(shown, part, true));
        same.map(|(pivot, shown)| (pivot, shown.cols))
            .ok_or_else(|| DIFFERENT.into())
    }
}

/// What became of the pivot tables in a spreadsheet.
#[derive(Default)]
pub(super) struct News {
    added: Vec<String>,
    changed: Vec<String>,
    /// Those here that no longer follow Google's, and why if nobody changed them.
    apart: Vec<(String, Option<String>)>,
    /// Tables that only have Google's values, and why.
    left: Vec<(String, String)>,
}

impl News {
    pub(super) fn message(&self) -> Option<String> {
        let mut said = vec![];
        match &self.added[..] {
            [] => {}
            [one] => said.push(format!(
                "Added “{one}”, a pivot table that follows your data here."
            )),
            many => said.push(format!(
                "Added {} pivot tables that follow your data here.",
                many.len()
            )),
        }
        match &self.changed[..] {
            [] => {}
            [one] => said.push(format!(
                "“{one}” now has the fields of its pivot table in Google Sheets."
            )),
            many => said.push(format!(
                "{} pivot tables now have the fields of those in Google Sheets.",
                many.len()
            )),
        }
        match &self.apart[..] {
            [] => {}
            [(name, None)] => said.push(format!(
                "“{name}” keeps your changes, although its pivot table is different in Google \
                 Sheets now."
            )),
            [(name, Some(why))] => said.push(format!(
                "“{name}” no longer follows its pivot table in Google Sheets, because {why}."
            )),
            many => said.push(format!(
                "{} pivot tables no longer follow those in Google Sheets.",
                many.len()
            )),
        }
        match &self.left[..] {
            [] => {}
            [(name, why)] => said.push(format!(
                "The pivot table in “{name}” stays as values, because {why}."
            )),
            many => said.push(format!(
                "{} pivot tables stay as values. The inspector says why.",
                many.len()
            )),
        }
        (!said.is_empty()).then(|| said.join(" "))
    }
}

/// Which of those that were known each one is, and with that what became of it here.
fn known(pivots: &[Found], twins: Vec<Twin>) -> Vec<Option<Twin>> {
    let mut twins: Vec<_> = twins.into_iter().map(Some).collect();
    let mut known: Vec<Option<Twin>> = pivots.iter().map(|_| None).collect();
    // Rows and columns that come or go there move it within its tab, where another one can be in
    // its place then. In other tabs there can be copies of it.
    let ways: [fn(&Found, &Twin) -> bool; 4] = [
        |found, twin| (found.tab, found.at) == (twin.tab, twin.at) && found.raw == twin.known,
        |found, twin| found.tab == twin.tab && found.raw == twin.known,
        |found, twin| (found.tab, found.at) == (twin.tab, twin.at),
        |found, twin| found.raw == twin.known,
    ];
    for is in ways {
        for (found, known) in pivots.iter().zip(&mut known) {
            let is = |twin: &&mut Option<Twin>| twin.as_ref().is_some_and(|twin| is(found, twin));
            if known.is_none() {
                *known = twins.iter_mut().find(is).and_then(Option::take);
            }
        }
    }
    // The only one left in a tab was changed and moved.
    for n in 0..pivots.len() {
        let tab = pivots[n].tab;
        let mut others = (0..pivots.len()).filter(|&n| pivots[n].tab == tab);
        let alone = known[n].is_none() && others.all(|other| other == n || known[other].is_some());
        let here = |twin: &&mut Option<Twin>| twin.as_ref().is_some_and(|twin| twin.tab == tab);
        let mut left = twins.iter_mut().filter(here);
        if let (true, Some(twin), None) = (alone, left.next(), left.next()) {
            known[n] = twin.take();
        }
    }
    known
}

/// No step, then one down, one up, two down and so on.
fn steps() -> impl Iterator<Item = i32> {
    std::iter::once(0).chain((1..=FAR).flat_map(|n| [n, -n]))
}

/// How far the last of some rows is from where it is in Google. What is right above and below it
/// tells most, as people add, delete and change rows anywhere. `usual` is as good as any other.
fn step(
    last: i32,
    usual: i32,
    there: impl Fn(i32) -> Option<Vec<String>>,
    here: impl Fn(i32) -> Option<Vec<String>>,
) -> i32 {
    const SOME: i32 = 20;
    let around = (1 - SOME..=SOME).filter_map(|away| {
        let far = if away > 0 { away - 1 } else { -away };
        Some((last + away, 1_u32 << (SOME - 1 - far), there(last + away)?))
    });
    let around: Vec<_> = around.collect();
    let mut rows = BTreeMap::new();
    let mut alike = |step: i32| -> u32 {
        let same = around.iter().filter(|(row, _, cells)| {
            let row = row + step;
            let now = rows.entry(row).or_insert_with(|| here(row));
            now.as_ref() == Some(cells)
        });
        same.map(|(_, weight, _)| weight).sum()
    };
    let mut best = (usual, alike(usual));
    for step in steps() {
        let count = alike(step);
        if count > best.1 {
            best = (step, count);
        }
    }
    best.0
}

/// The same pivot table for the canvas as it is here. Its columns can be elsewhere, and there can
/// be rows here that are not in Google yet.
fn moved(pivot: Pivot, from: &Project, to: &Project) -> Result<Pivot> {
    let there = from.tables.iter().position(|t| t.id == pivot.source);
    let there = there.ok_or(LOST)?;
    let tab = from.tables[there].sheet_id;
    let here = to.tables.iter().position(|t| t.sheet_id == tab);
    let here = here.ok_or(LOST)?;
    let shown = |p: &Project, i: usize, cols: &[u32], row: u32| -> Vec<String> {
        let cells = cols.iter().map(|col| Pos::new(*col, row));
        cells.map(|at| p.results.display(i, at)).collect()
    };
    let all = |p: &Project, i: usize| (0..p.tables[i].cols).collect::<Vec<_>>();
    let (old_cols, new_cols) = (all(from, there), all(to, here));
    let head = pivot.span.map_or(0, |[head, _]| head);
    let names = shown(from, there, &old_cols, head);
    let mut found = steps().filter_map(|step| {
        let row = head.checked_add_signed(step)?;
        let now = row < to.tables[here].rows;
        let now = now.then(|| shown(to, here, &new_cols, row))?;
        let mut moved = pivot.clone();
        let stay = |col: u32| names.get(col as usize) == now.get(col as usize);
        (moved.fields().all(stay) || moved.find_again(&names, &now)).then_some((moved, row))
    });
    let (mut moved, first) = found.next().ok_or(HEADINGS)?;
    moved.source = to.tables[here].id;
    let last = match pivot.span {
        Some([_, last]) if last != OPEN => {
            let [old, new] = [&pivot, &moved].map(|pivot| pivot.fields().collect::<Vec<_>>());
            let cells = |p: &Project, i: usize, cols: &[u32], row: i32, above: u32| {
                let row = u32::try_from(row).ok();
                let row = row.filter(|row| (above + 1..p.tables[i].rows).contains(row))?;
                let cells = shown(p, i, cols, row);
                cells.iter().any(|cell| !cell.is_empty()).then_some(cells)
            };
            let step = step(
                last as i32,
                first as i32 - head as i32,
                |row| cells(from, there, &old, row, head),
                |row| cells(to, here, &new, row, first),
            );
            let last = last.saturating_add_signed(step);
            last.min(OPEN - 1).max(first + 1)
        }
        _ => OPEN,
    };
    // Without a header row the first one would count as well here.
    let whole = pivot.span.is_none() && first == 0 && to.tables[here].sheet.header;
    moved.span = (!whole).then_some([first, last]);
    Ok(moved)
}

impl Pivot {
    /// Whether nobody changed it since it came from Google Sheets.
    pub(super) fn follows(&self) -> bool {
        let origin = self.origin.as_ref();
        origin.is_some_and(|origin| self.same_definition(&origin.made))
    }

    /// Whether someone took back what Google has now.
    fn is_behind(&self, twin: &Twin) -> bool {
        let mut origin = self.origin.iter();
        !twin.missed && origin.any(|origin| origin.known != twin.known)
    }

    fn from_google(self, known: &Value) -> Self {
        let origin = Origin {
            known: known.clone(),
            made: Box::new(self.clone()),
        };
        Self {
            origin: Some(origin),
            ..self
        }
    }
}

impl Project {
    /// Adds a pivot table for each one in the spreadsheet that shows the same here, next to
    /// Google's values, and brings those it added before up to date. One that someone deleted or
    /// changed here is left alone. `google` is a canvas with all that Google has, if this one
    /// can be different.
    pub(super) fn google_pivots(
        &mut self,
        pivots: &[Found],
        google: impl FnOnce() -> Option<Project>,
    ) -> News {
        let mut news = News::default();
        let Some(link) = &mut self.google else {
            return news;
        };
        let known = known(pivots, std::mem::take(&mut link.twins));
        let google = std::cell::LazyCell::new(google);
        let (mut twins, mut changes, mut additions) = (vec![], vec![], vec![]);
        for (found, was) in pivots.iter().zip(known) {
            let new = was.as_ref().is_none_or(|twin| twin.known != found.raw);
            let (here, missed, told) = was.map_or((None, false, None), |twin| {
                (twin.here, twin.missed, twin.why)
            });
            let twin = |here, missed, why| Twin {
                tab: found.tab,
                at: found.at,
                known: found.raw.clone(),
                here,
                missed,
                why,
            };
            let find = |is: &dyn Fn(&Table) -> bool| self.tables.iter().position(is);
            let live = here.map(|id| find(&|t| t.id == id && t.pivot.is_some()));
            let beside = find(&|t| t.sheet_id == Some(found.tab));
            let pivot = |i: usize| self.tables[i].pivot.as_ref().expect("a pivot table");
            let follows = live.flatten().is_none_or(|i| pivot(i).follows());
            let (settled, missed) = match live {
                // Someone deleted it here. Undo can bring it back.
                Some(None) => (true, missed || new),
                Some(Some(_)) if follows => (!new && !missed && told.is_none(), missed),
                Some(Some(_)) => (!new, missed || new),
                // Whoever deleted Google's values here doesn't want to see it.
                None => (beside.is_none(), false),
            };
            if settled {
                twins.push(twin(here, missed, told));
                continue;
            }
            let live = live.flatten();
            let there = || google.as_ref().unwrap_or(self);
            let plan = found.plan(there);
            let plan = plan.and_then(|(new, cols)| Ok((moved(new, there(), self)?, cols)));
            let name = |i: usize| self.tables[i].name.clone();
            twins.push(match (plan, live) {
                (Ok((new, _)), Some(i)) => {
                    let same = pivot(i).same_definition(&new);
                    match (same, follows) {
                        (true, _) => {}
                        (false, true) => news.changed.push(name(i)),
                        (false, false) => news.apart.push((name(i), None)),
                    }
                    if same || follows {
                        changes.push((i, new.from_google(&found.raw)));
                    }
                    twin(here, !same && !follows, None)
                }
                (Ok((new, cols)), None) => {
                    let new = new.from_google(&found.raw);
                    additions.push((twins.len(), beside.expect("a table"), new, cols));
                    twin(None, false, told)
                }
                // It follows nothing any more, so this makes no difference to it.
                (Err(_), Some(_)) if !follows => twin(here, true, None),
                (Err(why), live) => {
                    if told.as_ref() != Some(&why) {
                        match live {
                            Some(i) => news.apart.push((name(i), Some(why.clone()))),
                            None => {
                                let beside = beside.expect("a table");
                                news.left.push((name(beside), why.clone()));
                            }
                        }
                    }
                    twin(here, live.is_some(), Some(why))
                }
            });
        }
        drop(google);
        let first = self.tables.len();
        let again = !changes.is_empty() || !additions.is_empty();
        for (i, pivot) in changes {
            let own = self.tables[i].pivot.as_mut().expect("a pivot table");
            let auto_widths = std::mem::take(&mut own.auto_widths);
            *own = Pivot {
                auto_widths,
                ..pivot
            };
        }
        let mut places = vec![];
        let mut room = self.free_columns();
        for (n, beside, pivot, cols) in additions {
            if cols + SPARE > room {
                if twins[n].why.as_deref() != Some(FULL) {
                    let name = self.tables[beside].name.clone();
                    news.left.push((name, FULL.into()));
                }
                twins[n].why = Some(FULL.into());
                continue;
            }
            room -= cols;
            let of = &self.tables[beside];
            let name = |n: usize| match n {
                1 => format!("{} (live)", of.name),
                n => format!("{} (live {n})", of.name),
            };
            let free = |name: &String| !self.tables.iter().any(|t| names::same(&t.name, name));
            let name = (1..).map(name).find(free).expect("a free name");
            let mut t = Table::new(&name, Sheet::default());
            (t.cols, t.rows, t.tint) = (1, 1, of.tint);
            t.pivot = Some(pivot);
            (twins[n].here, twins[n].why) = (Some(t.id), None);
            news.added.push(name);
            places.push(beside);
            self.order.push(self.tables.len());
            self.push_table(t);
        }
        if let Some(link) = &mut self.google {
            link.twins = twins;
        }
        if again {
            self.recalculate();
        }
        for (i, beside) in (first..).zip(places) {
            let place = self.place_beside(i, beside);
            self.tables[i].position.set(place);
        }
        news
    }

    /// Room for a new table as near to another one as there is any, best to its right. Those after
    /// it have no place yet.
    fn place_beside(&self, new: usize, beside: usize) -> [f32; 2] {
        let [w, h] = self.tables[new].size();
        let tables = self.tables[..new].iter();
        let others = tables.map(|t| (t.position.get(), t.size()));
        let charts = self.charts.iter().map(|c| (c.position.get(), c.size));
        let others: Vec<_> = others.chain(charts).collect();
        let free = |&[x, y]: &[f32; 2]| {
            others.iter().all(|&([left, top], [width, height])| {
                x + w + GAP / 2.0 <= left
                    || left + width + GAP / 2.0 <= x
                    || y + h + GAP / 2.0 <= top
                    || top + height + GAP / 2.0 <= y
            })
        };
        let ([x, y], [width, height]) = others[beside];
        let near = [[x + width + GAP, y], [x, y + height + GAP]];
        let far = others.iter().flat_map(|&([left, top], [width, height])| {
            let (right, bottom) = (left + width + GAP, top + height + GAP);
            [[right, y], [right, top], [x, bottom], [left, bottom]]
        });
        let away = |[left, top]: &[f32; 2]| {
            let gap = |from: f32, size: f32, to: f32, room: f32| {
                (to - from - size).max(from - to - room).max(0.0)
            };
            gap(x, width, *left, w) + gap(y, height, *top, h)
        };
        let places = near.into_iter().chain(far).filter(free);
        let nearest = places.min_by(|a, b| away(a).total_cmp(&away(b)));
        nearest.expect("room to the right of everything")
    }

    /// What to know about the pivot tables of the spreadsheet in the selected table, each with
    /// another table to look at.
    pub(super) fn google_pivot_notes(&self) -> Vec<(String, Option<usize>)> {
        let i = match self.selected[..] {
            [] if self.cells_selected() => self.active.0,
            [i] if self.mixed.is_empty() => i,
            _ => return vec![],
        };
        let t = &self.tables[i];
        let twins = self.google.iter().flat_map(|link| &link.twins);
        let own = twins.clone().find(|twin| twin.here == Some(t.id));
        if let (Some(twin), Some(pivot)) = (own, &t.pivot) {
            let mut tables = self.tables.iter();
            let from = tables.position(|t| t.sheet_id == Some(twin.tab));
            // Its values can be deleted here.
            let which = match from {
                Some(from) => format!("the pivot table in “{}”", self.tables[from].name),
                None => "a pivot table".into(),
            };
            let which = format!("{which} from Google Sheets");
            let note = match &twin.why {
                _ if !pivot.follows() => {
                    format!("You changed the fields, so this no longer follows {which}.")
                }
                Some(why) => format!("This no longer follows {which}, because {why}."),
                None if pivot.is_behind(twin) => format!(
                    "The last change of its fields was undone here. This follows the next one of \
                     {which}."
                ),
                None => format!("This follows {which} until you change its fields."),
            };
            return vec![(note, from)];
        }
        let twins = twins.filter(|twin| Some(twin.tab) == t.sheet_id);
        let twins: Vec<_> = twins.collect();
        let note = |twin: &&Twin| {
            let begins = Pos::new(twin.at.0, twin.at.1);
            let which = match twins.len() {
                1 => "The pivot table here has Google’s values.".into(),
                _ => format!("The pivot table in {begins} has Google’s values."),
            };
            if let Some(why) = &twin.why {
                let note = format!("{which} It can’t follow your data, because {why}.");
                return Some((note, None));
            }
            let id = twin.here?;
            let mut tables = self.tables.iter();
            let i = tables.position(|t| t.id == id && t.pivot.is_some())?;
            let live = &self.tables[i].name;
            Some((format!("{which} “{live}” follows your data."), Some(i)))
        };
        twins.iter().filter_map(note).collect()
    }
}

/// These notes in the inspector.
pub(in crate::canvas) fn notes(s: &Canvas, t: &Theme) -> Vec<El> {
    let note = |(n, (note, show)): (usize, (String, Option<usize>))| {
        let button = show.map(|i| {
            let name = &s.project().tables[i].name;
            el().key(format!("google-pivot-show-{n}"))
                .role("button")
                .label(format!("Show {name}"))
                .focusable(true)
                .h(24.0)
                .items_center()
                .cursor(Cursor::Pointer)
                .child(text("Show Table").font(font(12.0, 500.0)).color(t.accent))
                .on_press(move |s: &mut Canvas, tx: &mut Tx| s.jump_table(i, tx))
        });
        let note = text(note).w_full().wrap().font(font(12.0, 450.0));
        col()
            .key(format!("google-pivot-note-{n}"))
            .w_full()
            .px(10.0)
            .py(8.0)
            .mb(16.0)
            .radius(8.0)
            .fill(t.field)
            .child(note.color(t.text))
            .children(button)
    };
    let notes = s.project().google_pivot_notes().into_iter();
    notes.enumerate().map(note).collect()
}

impl Canvas {
    /// Brings pivot tables along with an update, as a step of their own to undo. Returns what there
    /// is to say about that, to follow something else.
    pub(super) fn google_follow_pivots(&mut self, i: usize, import: &Import) -> String {
        let news = self.projects[i].google_pivots(&import.pivots, || Some(import.canvas()));
        if !news.added.is_empty() || !news.changed.is_empty() {
            self.history.name = Some("Pivot Tables from Google Sheets".into());
            self.record();
            self.changed();
        }
        news.message()
            .map_or_else(String::new, |said| format!(" {said}"))
    }
}
