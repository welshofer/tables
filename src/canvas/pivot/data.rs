use super::calculated::{Calculations, Calculator};
use super::{Every, Group, How, Key, Measure, ShowAs, Source, Tallies, Tally};
use crate::canvas::names;
use crate::engine::eval::{Computed, Res};
use crate::engine::{
    Format, Style, Value,
    value::{ErrorKind, parse_literal},
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq)]
struct Field {
    names: Vec<String>,
    every: Every,
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::canvas) struct Data {
    fields: [Vec<Field>; 2],
    values: Vec<(Vec<String>, How, ShowAs, Format)>,
    tallies: Tallies,
    shown: BTreeMap<[Option<Vec<Key>>; 2], Vec<Computed>>,
    cols: Vec<u32>,
    calculated: Calculations,
}

impl Data {
    pub(super) fn new(
        source: &Source<'_>,
        fields: [&[Group]; 2],
        values: &[&Measure],
        titles: &[String],
        looks: &[Style],
        tallies: Tallies,
        shown: BTreeMap<[Option<Vec<Key>>; 2], Vec<Computed>>,
        calculated: &Calculations,
    ) -> Self {
        let name = |col| {
            calculated.get(&col).map_or_else(
                || source.t.field(source.results, source.i, col),
                |c| c.name.clone(),
            )
        };
        let cols = values.iter().map(|m| m.col).collect();
        let fields = fields.map(|fields| {
            fields
                .iter()
                .map(|g| {
                    let own = name(g.col);
                    Field {
                        names: vec![own.clone(), format!("{own} [{}]", g.every.name())],
                        every: g.every,
                    }
                })
                .collect()
        });
        let values = values
            .iter()
            .enumerate()
            .map(|(n, m)| {
                (
                    vec![
                        name(m.col),
                        titles[n].clone(),
                        format!("{} of {}", m.how.name(), name(m.col)),
                    ],
                    m.how,
                    m.show_as,
                    looks[n].format,
                )
            })
            .collect();
        Self {
            fields,
            values,
            tallies,
            shown,
            cols,
            calculated: calculated.clone(),
        }
    }

    fn matches(&self, keys: &[Option<Vec<Key>>; 2], items: &[(usize, usize, &Value)]) -> bool {
        items.iter().all(|&(axis, n, item)| {
            let Some(key) = keys[axis].as_ref().and_then(|keys| keys.get(n)) else { return false };
            if let Some(label) = self.fields[axis][n].every.label(key) {
                return !label.is_empty() && item.as_text().is_ok_and(|text| names::same(&text, &label));
            }
            if key.0 == Value::Empty {
                return *item == Value::Empty || matches!(item, Value::Text(text) if text.is_empty() || names::same(text, "(blank)"));
            }
            let item = match (&key.0, item) {
                (Value::Num(_), Value::Text(text)) => parse_literal(text).0,
                _ => item.clone(),
            };
            *key == Key::new(item)
        })
    }
}

impl crate::engine::pivot::Source for Data {
    fn get(&self, value: &str, items: &[(String, Value)]) -> Res<Computed> {
        let mut values = self.values.iter().enumerate().filter(|(_, (names, ..))| {
            names
                .iter()
                .any(|name| crate::canvas::names::same(name, value))
        });
        let (m, (_, how, show, format)) = values.next().ok_or(ErrorKind::NA)?;
        if values.next().is_some() {
            return Err(ErrorKind::NA);
        }
        let mut wanted = vec![];
        for (name, item) in items {
            let mut fields = self.fields.iter().enumerate().flat_map(|(axis, fields)| {
                fields
                    .iter()
                    .enumerate()
                    .map(move |(n, field)| (axis, n, field))
            });
            let mut fields = fields
                .by_ref()
                .filter(|(_, _, field)| field.names.iter().any(|s| names::same(s, name)));
            let (axis, n, _) = fields.next().ok_or(ErrorKind::NA)?;
            if fields.next().is_some() || wanted.iter().any(|&(a, c, _)| (a, c) == (axis, n)) {
                return Err(ErrorKind::NA);
            }
            wanted.push((axis, n, item));
        }
        let mut leaves: Vec<_> = self
            .tallies
            .iter()
            .filter(|(keys, _)| {
                (0..2)
                    .all(|axis| keys[axis].as_ref().map_or(0, Vec::len) == self.fields[axis].len())
            })
            .collect();
        for &(axis, n, item) in &wanted {
            let keys: BTreeSet<_> = leaves
                .iter()
                .filter(|(keys, _)| self.matches(keys, &[(axis, n, item)]))
                .filter_map(|(keys, _)| keys[axis].as_ref().and_then(|keys| keys.get(n)))
                .collect();
            if keys.len() > 1 {
                return Err(ErrorKind::NA);
            }
        }
        leaves.retain(|(keys, _)| self.matches(keys, &wanted));
        if leaves.is_empty() && !wanted.is_empty() {
            return Err(ErrorKind::NA);
        }
        if *show != ShowAs::Values {
            let found = self.shown.iter().find(|(keys, _)| {
                (0..2).all(|axis| {
                    keys[axis].iter().flatten().count()
                        == wanted.iter().filter(|(a, _, _)| *a == axis).count()
                }) && self.matches(keys, &wanted)
            });
            return found
                .and_then(|(_, values)| values.get(m))
                .cloned()
                .ok_or(ErrorKind::NA);
        }
        if self.calculated.contains_key(&self.cols[m]) {
            let mut all = vec![Tally::default(); self.values.len()];
            let mut merge = |values: &[Tally]| {
                all.iter_mut()
                    .zip(values)
                    .for_each(|(to, from)| to.merge(from))
            };
            if wanted.is_empty() {
                if let Some(values) = self.tallies.get(&[None, None]) {
                    merge(values);
                }
            } else {
                for (_, values) in leaves {
                    merge(values);
                }
            }
            let base: Vec<_> = all
                .iter()
                .zip(&self.values)
                .map(|(t, (_, how, ..))| t.result(*how))
                .collect();
            let calculator = Calculator::new(&self.cols, &self.calculated);
            return Ok(Computed {
                value: calculator.values(&base)[m].clone(),
                format: *format,
            });
        }
        let mut tally = Tally::default();
        if wanted.is_empty() {
            if let Some(values) = self.tallies.get(&[None, None]) {
                tally.merge(&values[m]);
            }
        } else {
            for (_, values) in leaves {
                tally.merge(&values[m]);
            }
        }
        Ok(Computed {
            value: tally.result(*how),
            format: *format,
        })
    }
}
