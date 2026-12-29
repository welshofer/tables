//! What a script can change. One event is one step to undo, whatever it is about, and either all of
//! it happens or nothing.

use super::finder::{COLUMN, Found, Kind, ROW, Thing};
use super::making::{beside, delete, make};
use super::setting::set;
use super::*;
use crate::canvas::{agent, agent_changes, count};
use crate::engine::{Pos, Rect, col_name};
use std::collections::BTreeMap;
use uuid::Uuid;

pub(super) fn change(s: &mut Canvas, event: &Event, tx: &mut Tx) -> Answer {
    match event.event.as_str() {
        SET => set(s, event, tx).map(|()| None),
        MAKE => make(s, event, tx).map(Some),
        DELETE | REMOVE => delete(s, event, tx).map(|()| None),
        CLEAR => clear(s, event, tx).map(|()| None),
        SORT => sort(s, event, tx).map(|()| None),
        ROW_ABOVE => beside(s, event, ROW, false, tx).map(Some),
        ROW_BELOW => beside(s, event, ROW, true, tx).map(Some),
        COLUMN_BEFORE => beside(s, event, COLUMN, false, tx).map(Some),
        COLUMN_AFTER => beside(s, event, COLUMN, true, tx).map(Some),
        _ => Err(Failure::new(
            number::NOT_UNDERSTOOD,
            "Tables Canvas doesn’t know that command.",
        )),
    }
}

pub(super) const READ_ONLY: &str = "That property can only be read.";

pub(super) fn wrong(message: impl Into<String>) -> Failure {
    Failure::new(number::WRONG_TYPE, message)
}

pub(super) fn not_allowed(message: impl Into<String>) -> Failure {
    Failure::new(number::NOT_ALLOWED, message)
}

/// Whether nobody is in the middle of something on a canvas.
pub(super) fn free(s: &Canvas, p: usize, tx: &Tx) -> Result<()> {
    agent::free(s, p, tx).map_err(|why| {
        // Agents hear of the person in front of the Mac. Here it is that person who reads it.
        let why = why.replace("The person is", "Someone is");
        Failure::new(number::BUSY, why.replace("ask them to press", "press"))
    })
}

/// Whether a table can be changed now, apart from its cells.
pub(super) fn unlocked(s: &Canvas, p: usize, i: usize, tx: &Tx) -> Result<()> {
    if s.projects[p].tables[i].locked {
        return Err(not_allowed(locks::LOCKED));
    }
    free(s, p, tx)
}

/// Whether the cells of a table can be changed now.
pub(super) fn open(s: &Canvas, p: usize, i: usize, tx: &Tx) -> Result<()> {
    let t = &s.projects[p].tables[i];
    if t.pivot.is_some() {
        return Err(not_allowed(format!(
            "“{}” is a pivot table. Its cells follow the table that it sums up, so change those.",
            t.name
        )));
    }
    unlocked(s, p, i, tx)
}

pub(super) fn tool(s: &mut Canvas, name: &str, args: Json, tx: &mut Tx) -> Result<Json> {
    match agent::run(s, name, args, WHO, tx) {
        // Agents should notice when they do something in vain. A script can set what is set.
        Err(why) if why.starts_with("Nothing changed. Choose") => Ok(Json::Null),
        reply => reply.map_err(Failure::from),
    }
}

pub(super) fn id(s: &Canvas, p: usize, i: usize) -> Uuid {
    s.projects[p].tables[i].id
}

/// What a step is called in the list of changes, and which canvas and table it is about.
pub(super) type About = (&'static str, usize, Option<usize>);

/// Does something that takes several changes as one step, or leaves everything as it was. It says
/// what it did, for the footer.
pub(super) fn step<T>(
    s: &mut Canvas,
    (name, p, i): About,
    tx: &mut Tx,
    change: impl FnOnce(&mut Canvas, &mut Tx) -> Result<(T, String)>,
) -> Result<T> {
    let about = (s.projects[p].id, i.map(|i| id(s, p, i)));
    let before = s.project().active;
    s.record();
    let (kept, serial) = (s.keep(), s.history.serial);
    s.agent_staging = true;
    let result = change(s, tx);
    s.agent_staging = false;
    let (value, said) = match result {
        Ok(done) => done,
        Err(why) => {
            s.put_back(&kept);
            return Err(why);
        }
    };
    s.record();
    if s.history.serial != serial {
        agent::done(s, format!("{WHO} {said}"), before, tx);
        agent_changes::changed(s, name, WHO, about, &Json::Null, &[], tx);
    }
    Ok(value)
}

/// Selects cells of a table, which isn’t a step to undo.
pub(super) fn select(
    s: &mut Canvas,
    (p, i): (usize, usize),
    to: &Found,
    tx: &mut Tx,
) -> Result<()> {
    let &Found::Thing(Thing::Cells(q, j, _, r)) = to else {
        return Err(wrong("Give a range of the table, as in range \"A1:B3\"."));
    };
    if (p, i) != (q, j) {
        return Err(wrong("Those cells are in another table."));
    }
    free(s, p, tx)?;
    let t = &s.projects[p].tables[i];
    let cols = (r.min.col..=r.max.col).filter(|col| t.col_visible(*col));
    let rows = (r.min.row..=r.max.row).filter(|row| t.row_visible(*row));
    let (cols, rows): (Vec<_>, Vec<_>) = (cols.collect(), rows.collect());
    let ([left, ..], [top, ..]) = (&cols[..], &rows[..]) else {
        return Err(not_allowed("Those cells are hidden."));
    };
    let start = Pos::new(*left, *top);
    let end = Pos::new(cols[cols.len() - 1], rows[rows.len() - 1]);
    if p == s.current {
        s.deselect_chart(tx);
        s.raise(i);
    }
    let project = &mut s.projects[p];
    project.mixed.clear();
    project.selected.clear();
    project.chart = None;
    (project.active, project.far) = ((i, start), (start != end).then_some(end));
    project.keep_heading(false);
    if p == s.current {
        s.reveal_cell(i, start);
    }
    s.changed();
    tx.instant();
    Ok(())
}

/// Empties cells and takes their look away. Hidden ones stay as they are, as when someone deletes.
fn clear(s: &mut Canvas, event: &Event, tx: &mut Tx) -> Result<()> {
    let mut tables: BTreeMap<(usize, usize), Vec<Rect>> = BTreeMap::new();
    for thing in event.finder(s).find(event.direct(), None)?.things()? {
        let (table, r) = match thing {
            Thing::Table(p, i) => ((p, i), agent::all(&s.projects[p].tables[i])),
            Thing::Cells(p, i, _, r) => ((p, i), r),
            _ => return Err(Failure::missing("Only cells can be cleared.")),
        };
        tables.entry(table).or_default().push(r);
    }
    for &(p, i) in tables.keys() {
        open(s, p, i, tx)?;
    }
    let Some(&(p, i)) = tables.keys().next() else {
        return Ok(());
    };
    let one = (tables.len() == 1).then_some(i);
    step(s, ("clear_cells", p, one), tx, |s, _| {
        let place = match one {
            Some(i) => format!("“{}”", s.projects[p].tables[i].name),
            None => count(tables.len(), "table"),
        };
        for ((p, i), areas) in tables {
            let project = &mut s.projects[p];
            let t = &mut project.tables[i];
            let cells = areas.into_iter().flat_map(|r| t.sheet.filled(r));
            for at in cells.filter(|at| t.visible(*at)).collect::<Vec<_>>() {
                let mut cell = t.sheet.cell(at).cloned().unwrap_or_default();
                cell.input = "".into();
                cell.style = agent::cleared(cell.style);
                t.sheet.put(at, cell);
            }
            project.recalculate();
        }
        Ok(((), format!("cleared cells in {place}.")))
    })
}

fn sort(s: &mut Canvas, event: &Event, tx: &mut Tx) -> Result<()> {
    let finder = event.finder(s);
    let Thing::Table(p, i) = finder.single(event.direct(), None)? else {
        return Err(Failure::missing("Name a table to sort."));
    };
    let by = event.given.get("NMsb").ok_or_else(|| {
        let message = "Say what to sort by, as in by column \"B\".";
        Failure::new(number::PARAMETER_MISSING, message)
    })?;
    let descending = word(event.get("NMsd")) == "dscn";
    let columns = finder.find_in(Thing::Table(p, i), by)?.things()?;
    let columns = columns.into_iter().map(|by| match by {
        Thing::Cells(q, j, Kind::Column, r) if (p, i) == (q, j) => {
            let column = format!("column:{}", col_name(r.min.col));
            Ok(json!({"column": column, "descending": descending}))
        }
        _ => Err(wrong("Sort a table by columns of its own.")),
    });
    let columns = columns.collect::<Result<Vec<_>>>()?;
    open(s, p, i, tx)?;
    let args = json!({"table": id(s, p, i), "by": columns});
    tool(s, "sort_table", args, tx).map(drop)
}
