//! Match unchanged, unique headings before merging inserted columns by cell address.

use super::super::order::{self, Turned};
use super::{Import, Outcome, Project, Result, Snapshot, Tab};
use crate::canvas::charts::{self, ChartKind};
use crate::canvas::google::{grid, import};
use crate::engine::{Pos, Rect, Splice};
use crate::store::SheetData;
use std::collections::{BTreeSet, HashSet};
use uuid::Uuid;

fn headings(tab: &Tab) -> Vec<Option<&str>> {
    let mut labels = vec![None; tab.cols as usize];
    for (c, _, label, _) in tab.cells.iter().filter(|cell| cell.1 == 0) {
        if let Some(slot) = labels.get_mut(*c as usize) {
            *slot = Some(label.as_str());
        }
    }
    labels
}

pub(super) fn insertions(
    project: &Project,
    import: &Import,
    turns: &[Turned],
) -> Vec<(Uuid, Splice)> {
    let Some(base) = project
        .google
        .as_ref()
        .and_then(|link| link.baseline.as_ref())
    else {
        return vec![];
    };
    let mut changes = vec![];
    for old in &base.snapshot.tables {
        let Some(new) = import.tabs.iter().find(|t| t.sheet_id == old.sheet_id) else {
            continue;
        };
        let Some(here) = project.tables.iter().find(|t| t.id == old.id) else {
            continue;
        };
        if new.cols <= old.cols || here.cols < old.cols {
            continue;
        }
        let used = old
            .cells
            .iter()
            .filter(|cell| !cell.2.is_empty())
            .map(|cell| cell.0 + 1)
            .max()
            .unwrap_or(0);
        if used > old.cols {
            continue;
        }
        let mut seen = HashSet::new();
        let mut moved = vec![];
        let (old_headings, new_headings) = (headings(old), headings(new));
        let own = turns.iter().find(|turned| turned.table == old.id);
        let place = |at| own.map_or(at, |turned| order::cell(&turned.orders, at));
        for c in 0..used {
            let Some(label) = old_headings[c as usize]
                .filter(|label| !label.is_empty() && !label.starts_with('='))
            else {
                break;
            };
            if !seen.insert(label) || here.sheet.input(place(Pos::new(c, 0))) != label {
                break;
            }
            let mut matches = new_headings
                .iter()
                .enumerate()
                .filter(|(_, label_here)| **label_here == Some(label))
                .map(|(c, _)| c as u32);
            let Some(to) = matches.next().filter(|&n| n >= c) else {
                break;
            };
            if matches.next().is_some() || moved.last().is_some_and(|&n| n >= to) {
                break;
            }
            moved.push(to);
        }
        if used == 0 || moved.len() != used as usize {
            continue;
        }
        let mut extra = 0;
        let mut inserts = vec![];
        for (c, to) in (0..used).zip(moved) {
            let gap = to - c;
            if gap < extra || gap > new.cols - old.cols {
                inserts.clear();
                break;
            }
            if gap > extra {
                inserts.push((
                    old.id,
                    Splice {
                        cols: true,
                        at: c + extra,
                        count: i64::from(gap - extra),
                    },
                ));
                extra = gap;
            }
        }
        changes.extend(inserts);
    }
    changes
}

fn insert(project: &mut Project, changes: &[(Uuid, Splice)]) -> Result<()> {
    for &(id, edit) in changes {
        let i = project.tables.iter().position(|t| t.id == id).unwrap();
        let (active, far) = (project.active, project.far);
        project.active = (i, Pos::new(edit.at, 0));
        project.far = None;
        let range = Rect::new(
            Pos::new(edit.at, 0),
            Pos::new(edit.at + edit.count as u32 - 1, 0),
        );
        project.change_structure_range("col-left", range)?;
        project.active = (
            active.0,
            if active.0 == i {
                edit.moved_pos(active.1).unwrap()
            } else {
                active.1
            },
        );
        project.far = if active.0 == i {
            far.and_then(|p| edit.moved_pos(p))
        } else {
            far
        };
    }
    Ok(())
}

fn baseline(snapshot: &mut Snapshot, changes: &[(Uuid, Splice)], local: &Snapshot) -> Result<()> {
    let tables = snapshot
        .tables
        .iter()
        .cloned()
        .enumerate()
        .map(|(i, tab)| import::table(tab, &grid::Notes::default(), i))
        .collect();
    let mut project = Project::bare(snapshot.id, snapshot.name.clone(), tables);
    insert(&mut project, changes)?;
    for tab in &mut snapshot.tables {
        let table = project.tables.iter().find(|t| t.id == tab.id).unwrap();
        let data = SheetData::of(&table.sheet);
        (tab.cells, tab.notes, tab.widths, tab.rules, tab.cols) = (
            data.cells,
            data.notes,
            data.widths,
            table.rules.clone(),
            table.cols,
        );
        let mut inserted = BTreeSet::new();
        for &(_, edit) in changes.iter().filter(|(id, _)| *id == tab.id) {
            inserted = inserted
                .into_iter()
                .map(|c| edit.moved(c).unwrap())
                .collect();
            inserted.extend(edit.at..edit.at + edit.count as u32);
        }
        if !inserted.is_empty() {
            let mine = local.tables.iter().find(|t| t.id == tab.id).unwrap();
            // Inherited blank styles are not edits to a new Google column.
            tab.cells.retain(|cell| !inserted.contains(&cell.0));
            tab.cells.extend(
                mine.cells
                    .iter()
                    .filter(|cell| inserted.contains(&cell.0))
                    .cloned(),
            );
            tab.cells.sort_unstable_by_key(|cell| (cell.0, cell.1));
            tab.widths.retain(|width| !inserted.contains(&width.0));
            tab.widths.extend(
                mine.widths
                    .iter()
                    .filter(|width| inserted.contains(&width.0))
                    .copied(),
            );
            tab.widths.sort_unstable_by_key(|width| width.0);
        }
        if let Some(finer) = &mut tab.finer.0 {
            for &(_, edit) in changes.iter().filter(|(id, _)| *id == tab.id) {
                for (c, _, _) in finer.iter_mut() {
                    *c = edit.moved(*c).unwrap();
                }
            }
        }
    }
    Ok(())
}

pub(super) fn update(
    project: &mut Project,
    import: &Import,
    changes: &[(Uuid, Splice)],
) -> Result<Outcome> {
    let mut next = Project::bare(project.id, project.name.clone(), project.tables.clone());
    next.google = project.google.clone();
    next.charts = project.charts.clone();
    next.order = project.order.clone();
    next.reshaped = project.reshaped;
    next.moves = project.moves.clone();
    next.results.at(project.results.moment(), &next.tables);
    (next.active, next.far, next.selected, next.chart) = (
        project.active,
        project.far,
        project.selected.clone(),
        project.chart,
    );
    for i in 0..next.charts.len() {
        let c = &next.charts[i];
        if !c.unlinked
            && c.series.is_none()
            && matches!(c.kind, ChartKind::Pie | ChartKind::Donut)
            && changes
                .iter()
                .any(|(id, _)| next.tables.get(c.table).is_some_and(|t| t.id == *id))
        {
            let shown = charts::shown_series(&next, c);
            next.charts[i].series = shown;
        }
    }
    insert(&mut next, changes)?;
    let local = Snapshot::capture(&next);
    let snapshot = &mut next
        .google
        .as_mut()
        .unwrap()
        .baseline
        .as_mut()
        .unwrap()
        .snapshot;
    baseline(snapshot, changes, &local)?;
    let mut out = next.google_update_plain(import)?;
    out.changed = true;
    (
        project.tables,
        project.charts,
        project.results,
        project.order,
        project.google,
    ) = (
        next.tables,
        next.charts,
        next.results,
        next.order,
        next.google,
    );
    (project.active, project.far, project.moves, project.reshaped) =
        (next.active, next.far, next.moves, next.reshaped);
    Ok(out)
}
