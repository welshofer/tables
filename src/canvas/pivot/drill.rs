use super::{Group, Key, Pivot, Source};
use crate::actions::constant;
use crate::canvas::{
    Canvas, Table,
    layout::{MAX_TABLE_COLS, MAX_TABLE_ROWS},
};
use crate::engine::{Cell, Format, Pos, Sheet, Style, Value, value};
use rune::{LiveRegion, Tx};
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
}

impl Basis {
    pub(super) fn new(
        rows: Vec<Option<Vec<Key>>>,
        cols: Vec<Option<Vec<Key>>>,
        left: usize,
        each: usize,
    ) -> Self {
        Self {
            rows,
            cols,
            left,
            each,
        }
    }

    fn at(&self, at: Pos) -> Option<(&Option<Vec<Key>>, &Option<Vec<Key>>)> {
        let row = at.row.checked_sub(1)? as usize;
        let col = (at.col as usize).checked_sub(self.left)?;
        if self.each == 0 {
            return None;
        }
        Some((self.rows.get(row)?, self.cols.get(col / self.each)?))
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
        let highlight = t.highlighter();
        let mut sheet = Sheet::default();
        for col in 0..t.cols {
            let mut style = if t.sheet.header {
                t.sheet.style(Pos::new(col, 0))
            } else {
                Style {
                    bold: true,
                    ..Style::default()
                }
            };
            let at = Pos::new(col, 0);
            if t.sheet.header {
                style.format = p.results.format(source.i, at);
                highlight(
                    at,
                    &p.results.value(source.i, at),
                    &p.results.display(source.i, at),
                    &mut style,
                );
            }
            let cell = copied(
                Value::text(t.field(&p.results, source.i, col)),
                style,
                &t.sheet,
                Pos::new(col, 0),
            );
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
