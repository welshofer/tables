//! The same formula can come out differently in Google and here. Where it does, an import keeps
//! the value Google shows, as it does for functions this app doesn't have.

use super::merge::{Content, meaning};
use super::{Tab, grid::Notes, import, names};
use crate::canvas::{Table, calc::Results};
use crate::engine::{Cell, Pos, Rect, Value};
use std::collections::{BTreeMap, BTreeSet};

type At = (usize, Pos);
type Area = (usize, Rect);

/// Cells of each table.
struct Cells(Vec<BTreeSet<Pos>>);

impl Cells {
    fn new(tables: &[Table]) -> Self {
        Self(vec![BTreeSet::new(); tables.len()])
    }

    fn within(&self, areas: &[Area]) -> bool {
        areas.iter().any(|&(i, area)| {
            (area.min.col..=area.max.col).any(|col| {
                let rows = Pos::new(col, area.min.row)..=Pos::new(col, area.max.row);
                self.0[i].range(rows).next().is_some()
            })
        })
    }
}

/// Every formula with the areas it reads.
fn formulas(tables: &[Table]) -> BTreeMap<At, Vec<Area>> {
    let cells = tables.iter().enumerate().flat_map(|(i, t)| {
        let formulas = t.sheet.cells().iter().filter(|(_, cell)| cell.is_formula());
        formulas.map(move |(&at, cell)| ((i, at), &cell.input))
    });
    let areas = |((i, at), input): (At, &std::rc::Rc<str>)| {
        let areas = names::references(input).into_iter();
        ((i, at), areas.filter_map(|r| r.target(tables, i)).collect())
    };
    cells.map(areas).collect()
}

/// Formulas that follow the clock or chance, and all that depend on them. They differ from one
/// second to the next.
fn moving(tables: &[Table], formulas: &BTreeMap<At, Vec<Area>>) -> Cells {
    let mut found = Cells::new(tables);
    let mut rest = Vec::new();
    for (&(i, at), areas) in formulas {
        let input = tables[i].sheet.input(at).to_uppercase();
        let own = ["NOW(", "TODAY(", "RAND(", "RANDBETWEEN("];
        if own.iter().any(|f| input.contains(f)) {
            found.0[i].insert(at);
        } else {
            rest.push(((i, at), areas));
        }
    }
    loop {
        let before = rest.len();
        rest.retain(|&((i, at), areas)| {
            let moves = found.within(areas);
            if moves {
                found.0[i].insert(at);
            }
            !moves
        });
        if rest.len() == before {
            return found;
        }
        // One pass follows a chain that runs down or right, the next one up or left.
        rest.reverse();
    }
}

fn same(here: &Value, (google, error): &(Content, bool)) -> bool {
    if *error || matches!(here, Value::Err(_)) {
        return *error && matches!(here, Value::Err(_));
    }
    match (here, &meaning(google).1) {
        (Value::Num(a), Value::Num(b)) => (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0),
        (Value::Empty, Value::Text(text)) | (Value::Text(text), Value::Empty) => text.is_empty(),
        (here, google) => here == google,
    }
}

/// Puts Google's value in place of each formula that comes out differently here.
pub(super) fn agree(tabs: &mut [Tab], notes: &mut [Notes]) {
    // Cells that are wrong one after the other take one calculation each. Past this many, all
    // that are left take Google's value together.
    const ROUNDS: usize = 8;
    if notes.iter().all(|note| note.values.is_empty()) {
        return;
    }
    let tables = tabs.iter().cloned().enumerate();
    let plain = Notes::default();
    let tables = tables.map(|(i, tab)| import::table(tab, &plain, i));
    let mut tables: Vec<_> = tables.collect();
    let formulas = formulas(&tables);
    let moving = moving(&tables, &formulas);
    for (note, moving) in notes.iter_mut().zip(&moving.0) {
        note.values
            .retain(|&(col, row), _| !moving.contains(&Pos::new(col, row)));
    }
    for round in 0.. {
        let mut results = Results::default();
        results.run(&tables);
        let mut wrong = Cells::new(&tables);
        for (i, note) in notes.iter().enumerate() {
            let at = note
                .values
                .iter()
                .map(|(&(col, row), google)| (Pos::new(col, row), google));
            let differ = at.filter(|(at, google)| !same(&results.value(i, *at), google));
            wrong.0[i].extend(differ.map(|(at, _)| at));
        }
        let all = wrong.0.iter().enumerate();
        let all: Vec<At> = all
            .flat_map(|(i, cells)| cells.iter().map(move |&at| (i, at)))
            .collect();
        // What reads a wrong value is wrong because of it, and may come right by itself.
        let first = |at: &&At| round < ROUNDS && !formulas.get(at).is_some_and(|a| wrong.within(a));
        let first: Vec<_> = all.iter().filter(first).copied().collect();
        let fix = if first.is_empty() { all } else { first };
        if fix.is_empty() {
            return;
        }
        for (i, at) in fix {
            let place = (at.col, at.row);
            let Some(((input, style), _)) = notes[i].values.remove(&place) else {
                continue;
            };
            let formula = tables[i].sheet.input(at).to_owned();
            notes[i].calculated.insert(place);
            notes[i].differ.insert(place, formula);
            let input_here = input.as_str().into();
            let note = tables[i].sheet.cell(at).and_then(|cell| cell.note.clone());
            tables[i].sheet.put(
                at,
                Cell {
                    input: input_here,
                    style,
                    note,
                },
            );
            if let Some(cell) = tabs[i].cells.iter_mut().find(|c| (c.0, c.1) == place) {
                (cell.2, cell.3) = (input, style);
            }
        }
    }
}
