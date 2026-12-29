use super::{Every, Group, Key, Measure, Pivot, Source};
use crate::actions::constant;
use crate::canvas::{
    Canvas, Table,
    layout::{MAX_TABLE_COLS, MAX_TABLE_ROWS},
};
use crate::engine::{Cell, Format, Pos, Sheet, Style, Value, value};
use rune::{LiveRegion, Tx};
use std::collections::BTreeSet;
use uuid::Uuid;

fn copied(value: Value, mut style: Style, source: &Sheet, at: Pos) -> Cell {
    if style.format == Format::Text && !matches!(value, Value::Text(_)) {
        style.format = Format::Auto;
    }
    let mut cell = constant(value.clone(), source, at);
    match value {
        Value::Text(text) => {
            cell.input = if style.format == Format::Text {
                text
            } else {
                value::literal_text(&text).into()
            }
        }
        Value::Err(error) => cell.input = format!("={}", error.text()).into(),
        _ => {}
    }
    cell.style = style;
    cell.note = None;
    cell
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::canvas) struct Basis {
    rows: Vec<Option<Vec<Key>>>,
    cols: Vec<Option<Vec<Key>>>,
    left: usize,
    each: usize,
    /// How many groups are around each value, down and across.
    depth: [usize; 2],
    fields: Vec<Option<Column>>,
}

#[derive(Clone, Debug, PartialEq)]
struct Column {
    group: Option<Vec<(u32, Every, Key)>>,
    value: Measure,
}

impl Column {
    fn same_group(&self, other: &Self) -> bool {
        match (&self.group, &other.group) {
            (Some(a), Some(b)) => a.len() == b.len() && a.iter().all(|item| b.contains(item)),
            (None, None) => true,
            _ => false,
        }
    }

    fn same(&self, other: &Self) -> bool {
        self.same_group(other) && self.value == other.value
    }
}

impl Basis {
    pub(super) fn new(
        rows: Vec<Option<Vec<Key>>>,
        cols: Vec<Option<Vec<Key>>>,
        left: usize,
        each: usize,
        [down, across]: [&[Group]; 2],
        values: &[&Measure],
    ) -> Self {
        let mut fields = vec![None; left];
        for key in &cols {
            let group = key.as_ref().map(|keys| {
                across
                    .iter()
                    .zip(keys)
                    .map(|(g, key)| (g.col, g.every, key.clone()))
                    .collect()
            });
            fields.extend(values.iter().map(|m| {
                Some(Column {
                    group: group.clone(),
                    value: (*m).clone(),
                })
            }));
        }
        Self {
            rows,
            cols,
            left,
            each,
            depth: [down.len(), across.len()],
            fields,
        }
    }

    pub(super) fn subtotal(&self, row: u32) -> Option<usize> {
        let key = self.rows.get(row.checked_sub(1)? as usize)?.as_ref()?;
        (key.len() < self.depth[0]).then(|| key.len() - 1)
    }

    /// Where rows are once `follow` moved them, which knows nothing of the subtotals among them.
    /// None if they were nothing but a subtotal that is gone.
    pub(super) fn rows(
        &self,
        before: &Self,
        (from, to): (u32, u32),
        follow: impl Fn([u32; 2], (u32, u32)) -> (u32, u32),
    ) -> Option<(u32, u32)> {
        let last = |basis: &Self| basis.rows.len() as u32 + 1;
        let above = |basis: &Self, row: u32| {
            let rows = (1..row).filter(|row| basis.subtotal(*row).is_some());
            rows.count() as u32
        };
        let own = u32::from(before.subtotal(to).is_some());
        let (first, end) = (from - above(before, from), to - above(before, to));
        if first + own > end {
            let key = before.rows.get(from.checked_sub(1)? as usize)?;
            let same = self.rows.iter().position(|other| other == key)?;
            return Some((same as u32 + 1, same as u32 + 1));
        }
        let left_out = [before, self].map(|basis| above(basis, last(basis)));
        let (first, end) = follow(left_out, (first, end - own));
        let shown = |row: u32| {
            let mut rows = (1..last(self)).filter(|row| self.subtotal(*row).is_none());
            row.checked_sub(1).map_or(Some(0), |n| rows.nth(n as usize))
        };
        Some((shown(first)?, shown(end)?))
    }

    /// Whether a pivot table with these fields has a group, or a total. This one has all totals.
    #[cfg(target_os = "macos")]
    fn shows(key: &Option<Vec<Key>>, fields: &[Group], total: bool) -> bool {
        match key {
            Some(key) if key.len() < fields.len() => fields[key.len() - 1].subtotals,
            Some(_) => true,
            None => total || fields.is_empty(),
        }
    }

    /// Whether a value is that of a single group, or the only one there is, and whether a pivot
    /// table with these fields shows it.
    #[cfg(target_os = "macos")]
    pub(super) fn is_shown(&self, at: Pos, pivot: &Pivot) -> [bool; 2] {
        let Some((row, col)) = self.at(at) else {
            return [false; 2];
        };
        let whole = |key: &Option<Vec<Key>>, depth: usize| {
            key.as_ref().map_or(depth == 0, |key| key.len() == depth)
        };
        let [side, below] = pivot.layout.grand_totals;
        [
            whole(row, self.depth[0]) && whole(col, self.depth[1]),
            Self::shows(row, &pivot.rows, below) && Self::shows(col, &pivot.cols, side),
        ]
    }

    /// How many groups such a pivot table has to the right and down, with its totals.
    #[cfg(target_os = "macos")]
    pub(super) fn size(&self, pivot: &Pivot) -> [u32; 2] {
        let count = |keys: &[Option<Vec<Key>>], fields: &[Group], total: bool| {
            let keys = keys.iter().filter(|key| Self::shows(key, fields, total));
            keys.count() as u32
        };
        let [side, below] = pivot.layout.grand_totals;
        [
            count(&self.cols, &pivot.cols, side),
            count(&self.rows, &pivot.rows, below),
        ]
    }

    pub(super) fn is_subtotal(&self, col: u32) -> bool {
        let stack = (col as usize).checked_sub(self.left);
        let stack = stack.and_then(|n| n.checked_div(self.each));
        let key = stack.and_then(|n| self.cols.get(n)?.as_ref());
        key.is_some_and(|key| key.len() < self.depth[1])
    }

    pub(in crate::canvas) fn follow(&mut self, mut to: impl FnMut(u32) -> Option<u32>) {
        for field in self.fields.iter_mut().flatten() {
            if field.value.col < super::calculated::FIRST {
                field.value.col = to(field.value.col).unwrap_or(u32::MAX);
            }
            for (col, _, _) in field.group.iter_mut().flatten() {
                *col = to(*col).unwrap_or(u32::MAX);
            }
        }
    }

    pub(super) fn column(&self, before: &Self, col: u32) -> Option<u32> {
        let was = before.fields.get(col as usize)?.as_ref()?;
        let values = |basis: &Self| {
            basis.fields[basis.left..]
                .iter()
                .take(basis.each)
                .flatten()
                .map(|field| field.value.clone())
                .collect::<Vec<_>>()
        };
        let (old, new) = (values(before), values(self));
        if old.len() == new.len()
            && old.iter().zip(&new).all(|(a, b)| a.col == b.col)
            && old.iter().zip(&new).filter(|(a, b)| a != b).count() == 1
        {
            let slot = (col as usize - before.left) % before.each;
            return self.fields.iter().enumerate().find_map(|(n, field)| {
                let field = field.as_ref()?;
                (n >= self.left && (n - self.left) % self.each == slot && field.same_group(was))
                    .then_some(n as u32)
            });
        }
        let count = before.fields[..col as usize]
            .iter()
            .filter(|field| field.as_ref().is_some_and(|field| field.same(was)))
            .count();
        let found = self
            .fields
            .iter()
            .enumerate()
            .filter(|(_, field)| field.as_ref().is_some_and(|field| field.same(was)))
            .nth(count)
            .map(|(col, _)| col);
        let exact = || {
            self.fields
                .iter()
                .position(|field| field.as_ref().is_some_and(|field| field.same(was)))
        };
        let found = found.or_else(|| (self.each < before.each).then(exact).flatten());
        if self.each < before.each {
            return found.map(|col| col as u32);
        }
        let found = found.or_else(|| {
            let alike = |field: &&Option<Column>| {
                field
                    .as_ref()
                    .is_some_and(|field| field.same_group(was) && field.value.col == was.value.col)
            };
            let count = before.fields[..col as usize].iter().filter(alike).count();
            self.fields
                .iter()
                .enumerate()
                .filter(|(_, field)| alike(field))
                .nth(count)
                .map(|(col, _)| col)
        });
        let found = found.or_else(exact);
        found.map(|col| col as u32)
    }

    pub(super) fn range(&self, before: &Self, (from, to): (u32, u32)) -> Option<(u32, u32)> {
        if self.fields == before.fields {
            return Some((from, to));
        }
        let groups = before.cols.iter().any(Option::is_some)
            && from < (before.left + before.each * before.cols.len().saturating_sub(1)) as u32;
        let mapped: BTreeSet<_> = (from..=to)
            .filter_map(|col| {
                if groups
                    && before
                        .fields
                        .get(col as usize)
                        .and_then(|field| field.as_ref())
                        .is_some_and(|field| field.group.is_none())
                {
                    return None;
                }
                if (col as usize) < before.left {
                    Some(col.min(self.left.saturating_sub(1) as u32))
                } else {
                    self.column(before, col)
                }
            })
            .collect();
        let (first, last) = (*mapped.first()?, *mapped.last()?);
        let known = |col| (col as usize) < self.left || mapped.contains(&col);
        (first..=last)
            .all(|col| known(col) || self.is_subtotal(col))
            .then_some((first, last))
    }

    fn at(&self, at: Pos) -> Option<(&Option<Vec<Key>>, &Option<Vec<Key>>)> {
        let row = at.row.checked_sub(1)? as usize;
        let col = (at.col as usize).checked_sub(self.left)?;
        if self.each == 0 {
            return None;
        }
        Some((self.rows.get(row)?, self.cols.get(col / self.each)?))
    }

    pub(super) fn repeated(&self, at: Pos) -> bool {
        let row = at.row as usize;
        let key = |n: usize| self.rows.get(n)?.as_ref()?.get(..=at.col as usize);
        row > 1 && key(row - 1).is_some_and(|now| Some(now) == key(row - 2))
    }
}

pub(in crate::canvas) struct Target {
    project: Uuid,
    table: Uuid,
    at: Pos,
    pivot: Pivot,
    row: Option<Vec<Key>>,
    col: Option<Vec<Key>>,
}

impl Canvas {
    pub(in crate::canvas) fn source_target(&self, i: usize, at: Pos) -> Option<Target> {
        let p = self.project();
        let t = p.tables.get(i)?;
        if t.failed {
            return None;
        }
        let mut pivot = t.pivot.clone()?;
        let (row, col) = t.basis.as_ref()?.at(at)?;
        let (row, col) = (row.clone(), col.clone());
        pivot.auto_widths.clear();
        Some(Target {
            project: p.id,
            table: t.id,
            at,
            pivot,
            row,
            col,
        })
    }

    pub(in crate::canvas) fn show_source(&mut self, was: Target, tx: &mut Tx) {
        if self.busy() || self.pressing {
            return;
        }
        if !self.finish_command(tx) {
            return;
        }
        let p = self.project();
        let found = p.tables.iter().position(|t| t.id == was.table);
        let same = found
            .and_then(|i| self.source_target(i, was.at))
            .is_some_and(|now| {
                p.id == was.project
                    && now.pivot.same_definition(&was.pivot)
                    && now.row == was.row
                    && now.col == was.col
            });
        if !same {
            self.refuse(
                "This pivot value changed. Choose Show Source Rows again.",
                tx,
            );
            return;
        }
        let i = found.unwrap();
        let Some(source) = p.pivot_source(i) else {
            return;
        };
        let t = &p.tables[source];
        let mut recipe = was.pivot;
        recipe.follow(|col| (col < t.cols).then_some(col));
        let fields = recipe.data_fields().collect();
        let source = Source {
            t,
            i: source,
            results: &p.results,
            cols: fields,
            span: recipe.span,
        };
        let values: Vec<_> = recipe.values.iter().collect();
        let records = recipe.selected(&source, [&recipe.rows, &recipe.cols], &values);
        let rows: Vec<_> = records
            .iter()
            .filter(|(_, keys)| {
                was.row.as_ref().is_none_or(|key| keys[0].starts_with(key))
                    && was.col.as_ref().is_none_or(|key| keys[1].starts_with(key))
            })
            .map(|(row, _)| *row)
            .collect();
        if rows.is_empty() {
            self.refuse("There are no source rows for this value.", tx);
            return;
        }
        if rows.len() + 1 > MAX_TABLE_ROWS as usize || t.cols > MAX_TABLE_COLS {
            self.refuse(
                "There are too many source rows for a new table with headings.",
                tx,
            );
            return;
        }
        let field_labels = |groups: &[Group], key: &Option<Vec<Key>>| -> Vec<String> {
            groups
                .iter()
                .zip(key.iter().flatten())
                .map(|(g, k)| {
                    g.every
                        .label(k)
                        .unwrap_or_else(|| source.text(g.col, rows[0]))
                })
                .filter(|s| !s.is_empty())
                .collect()
        };
        let mut labels = field_labels(&recipe.rows, &was.row);
        labels.extend(field_labels(&recipe.cols, &was.col));
        if labels.is_empty() {
            labels.push("Grand Total".into());
        }
        if t.cols > p.free_columns() {
            self.refuse("There isn’t room on the canvas for the source table.", tx);
            return;
        }
        let name = format!("{}: {}", t.name, labels.join(", "));
        let highlight = t.highlighter(&p.results, source.i);
        let mut sheet = Sheet::default();
        let headed = t.sheet.header || source.span.is_some();
        for col in 0..t.cols {
            let at = Pos::new(col, source.head());
            let mut style = if headed {
                t.sheet.style(at)
            } else {
                Style {
                    bold: true,
                    ..Style::default()
                }
            };
            if headed {
                style.format = p.results.format(source.i, at);
                highlight(
                    at,
                    &p.results.value(source.i, at),
                    &p.results.display(source.i, at),
                    &mut style,
                );
            }
            let cell = copied(Value::text(source.field(col)), style, &t.sheet, at);
            sheet.put(Pos::new(col, 0), cell);
            sheet.set_width(col, t.sheet.width(col));
        }
        for (n, &row) in rows.iter().enumerate() {
            for col in 0..t.cols {
                let at = Pos::new(col, row);
                let mut style = t.sheet.style(at);
                style.format = p.results.format(source.i, at);
                let value = match p.results.value(source.i, at) {
                    Value::Spark(_) => Value::text(p.results.display(source.i, at)),
                    value => value,
                };
                highlight(at, &value, &p.results.display(source.i, at), &mut style);
                let cell = copied(value, style, &t.sheet, at);
                sheet.put(Pos::new(col, n as u32 + 1), cell);
            }
        }
        drop(highlight);
        let mut table = Table::new(&name, sheet);
        table.show_caption = true;
        table.caption = format!(
            "A copy from when this table was created: “{}” source rows.",
            t.name
        );
        (table.cols, table.rows) = (t.cols, rows.len() as u32 + 1);
        (
            table.tint,
            table.design,
            table.banded,
            table.gridlines,
            table.header_col,
        ) = (t.tint, t.design, t.banded, t.gridlines, t.header_col);
        let viewport = self.world_viewport();
        table.position.set(p.place_object(table.size(), viewport));
        match self.project_mut().put_tables(vec![table]) {
            Ok(_) => {
                self.project_mut().recalculate();
                tx.announce(
                    "A table with the source rows was added.",
                    LiveRegion::Polite,
                );
                tx.instant();
            }
            Err(why) => self.refuse(why, tx),
        }
    }
}
