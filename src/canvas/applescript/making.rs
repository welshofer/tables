//! What a script makes and deletes: canvases, tables, rows and columns.

use super::changes::*;
use super::finder::{CANVAS, COLUMN, Finder, Kind, ROW, TABLE, Thing};
use super::properties::NAME;
use super::setting::{in_order, one, put};
use super::{Event, Failure, Result, values, word};
use crate::canvas::layout::{MAX_TABLE_COLS, MAX_TABLE_ROWS};
use crate::canvas::{Canvas, Table, agent, count};
use crate::engine::{Pos, Rect, col_name};
use rune::Tx;
use serde_json::{Map, Value as Json, json};
use std::collections::{BTreeMap, BTreeSet};

/// Where something new goes: into something, at its beginning or end, or beside something.
#[derive(Clone, Copy)]
enum Place {
    In(Thing, bool),
    Beside(Thing, bool),
}

fn place(finder: &Finder, event: &Event) -> Result<Place> {
    let at = event.get("insh");
    let Some(at) = at.get("insl") else {
        let at = if at.is_null() { event.get("subj") } else { at };
        return Ok(Place::In(finder.single(at, None)?, false));
    };
    let (what, how) = (&at["kobj"], word(&at["kpos"]));
    match how {
        "befo" | "afte" => Ok(Place::Beside(finder.single(what, None)?, how == "afte")),
        "bgng" | "end " => {
            // “end of rows of table 1” is about the table.
            let object = &what["obj "];
            let all = word(&object["seld"]) == "all ";
            let what = if all { &object["from"] } else { what };
            Ok(Place::In(finder.single(what, None)?, how == "bgng"))
        }
        _ => Err(Failure::missing(
            "Say where it goes, as in at end of table 1.",
        )),
    }
}

pub(super) fn make(s: &mut Canvas, event: &Event, tx: &mut Tx) -> Result<Json> {
    let finder = event.finder(s);
    let class = word(event.get("kocl"));
    let place = place(&finder, event)?;
    let data = match event.get("data") {
        Json::Null => None,
        data => Some(finder.told(&finder.find(data, None)?)),
    };
    let mut given = Map::new();
    for (key, value) in event.get("prdt")["reco"].as_object().into_iter().flatten() {
        given.insert(key.clone(), finder.told(&finder.find(value, None)?));
    }
    let thing = match class {
        CANVAS => make_canvas(s, place, data, given, tx),
        TABLE => make_table(s, place, data, given, tx),
        ROW | COLUMN => make_line(s, place, class == COLUMN, data, given, tx),
        _ => Err(not_allowed(
            "Scripts can make canvases, tables, rows and columns.",
        )),
    }?;
    Ok(Finder { s, case: false }.specifier(thing))
}

fn make_canvas(
    s: &mut Canvas,
    place: Place,
    data: Option<Json>,
    mut given: Map<String, Json>,
    tx: &mut Tx,
) -> Result<Thing> {
    if !matches!(place, Place::In(Thing::App, false)) {
        return Err(not_allowed("A new canvas goes to the end of the list."));
    }
    let name = given.remove(NAME);
    if data.is_some() || !given.is_empty() {
        return Err(not_allowed("A new canvas can only be given a name."));
    }
    free(s, s.current, tx)?;
    let args = match name {
        Some(name) if name.is_string() => json!({"name": name}),
        Some(_) => return Err(wrong("Give the name as text.")),
        None => json!({}),
    };
    tool(s, "create_canvas", args, tx)?;
    Ok(Thing::Canvas(s.current))
}

fn make_table(
    s: &mut Canvas,
    place: Place,
    data: Option<Json>,
    mut given: Map<String, Json>,
    tx: &mut Tx,
) -> Result<Thing> {
    let p = match place {
        Place::In(Thing::App, false) => s.current,
        Place::In(Thing::Canvas(p), false) => p,
        _ => return Err(not_allowed("A new table goes to the end of a canvas.")),
    };
    free(s, p, tx)?;
    let (rows, room) = rows(s, data, &mut given)?;
    let name = match given.remove(NAME) {
        Some(name) => name.as_str().map(str::to_owned),
        None => Some(s.projects[p].new_table_name()),
    };
    let name = name.ok_or_else(|| wrong("Give the name as text."))?;
    let mut args = json!({"canvas": s.projects[p].id, "name": name, "rows": rows});
    for (word, field, what) in [
        ("NmHr", "header_row", "header row"),
        ("NmHC", "header_column", "header column"),
        ("NmFr", "footer_row", "footer row"),
    ] {
        if let Some(n) = given.remove(word) {
            args[field] = json!(one(&n, what)?);
        }
    }
    let made = step(s, ("create_table", p, None), tx, |s, tx| {
        let reply = tool(s, "create_table", args, tx)?;
        let made = |t: &Table| json!(t.id) == reply["id"];
        let i = s.projects[p].tables.iter().position(made);
        let i = i.ok_or("The table is gone.")?;
        if let Some((first, count)) = room {
            let project = &mut s.projects[p];
            project.stretch_footer(i, first, first, count);
            project.recalculate();
        }
        for (word, value) in in_order(given) {
            put(s, Thing::Table(p, i), &word, &value, tx)?;
        }
        let name = &s.projects[p].tables[i].name;
        Ok((i, format!("made the table “{name}”.")))
    })?;
    Ok(Thing::Table(p, made))
}

type Rows = Vec<Vec<Json>>;

/// The cells of a new table: at least its data, and as many rows and columns as it is given. If
/// that makes room above a footer, it says where and how many rows.
fn rows(
    s: &Canvas,
    data: Option<Json>,
    given: &mut Map<String, Json>,
) -> Result<(Rows, Option<(u32, u32)>)> {
    let mut rows = match data {
        None => vec![],
        Some(Json::Array(rows)) if rows.iter().all(Json::is_array) => {
            let rows = rows.iter().filter_map(Json::as_array);
            let rows = rows.map(|row| row.iter().map(values::given).collect());
            rows.collect::<Result<Rows>>()?
        }
        Some(_) => {
            return Err(wrong(
                "Give the data as a list of rows, each of them a list.",
            ));
        }
    };
    let mut size = |word: &str| match given.remove(word).map(|n| n.as_u64()) {
        None => Ok(None),
        Some(Some(n @ 1..)) => Ok(Some(usize::try_from(n).unwrap_or(usize::MAX))),
        Some(_) => Err(wrong("Use a whole number of rows and columns, at least 1.")),
    };
    let (height, width) = (size("NmTr")?, size("NmTc")?);
    if height.is_none() && width.is_none() && rows.is_empty() {
        // The size that people chose for new tables.
        return Ok((rows, None));
    }
    let usual = &s.settings.values;
    let longest = rows.iter().map(Vec::len).max();
    let width = width.max(longest).unwrap_or(usual.cols as usize);
    let filled = Some(rows.len()).filter(|n| *n > 0);
    let height = height.max(filled).unwrap_or(usual.rows as usize);
    if width > MAX_TABLE_COLS as usize || height > MAX_TABLE_ROWS as usize {
        return Err("A table has at most 100 columns and 2,000 rows.".into());
    }
    // The last row of the data is for a footer, if there is one, and stays the last.
    let footer = !rows.is_empty() && given.get("NmFr") == Some(&json!(1));
    let first = rows.len() - usize::from(footer);
    let count = height - rows.len();
    rows.splice(first..first, vec![vec![]; count]);
    // The tool counts empty cells as well.
    for row in &mut rows {
        row.resize(width, Json::Null);
    }
    let room = (footer && count > 0).then_some((first as u32, count as u32));
    Ok((rows, room))
}

fn make_line(
    s: &mut Canvas,
    place: Place,
    cols: bool,
    data: Option<Json>,
    given: Map<String, Json>,
    tx: &mut Tx,
) -> Result<Thing> {
    let what = if cols { "column" } else { "row" };
    let (p, i, n) = spot(s, place, cols).ok_or_else(|| {
        Failure::missing(format!(
            "Say where the {what} goes, as in at end of table 1 of current canvas."
        ))
    })?;
    open(s, p, i, tx)?;
    let data = match data {
        Some(Json::Array(data)) => data,
        data => data.into_iter().collect(),
    };
    let mut data: Vec<Json> = data.iter().map(values::given).collect::<Result<_>>()?;
    let t = &s.projects[p].tables[i];
    let room = if cols { t.rows } else { t.cols } as usize;
    if data.len() > room {
        return Err(format!(
            "There are {} for a {what} with {}.",
            count(data.len(), "value"),
            count(room, "cell")
        )
        .into());
    }
    let (table, name) = (t.id, t.name.clone());
    // Rows with data follow the last one that has some, as when someone goes on typing.
    let append = !cols && !data.is_empty() && matches!(place, Place::In(_, false));
    let about = (if cols { "edit_columns" } else { "edit_rows" }, p, Some(i));
    step(s, about, tx, |s, tx| {
        let n = if append {
            // Data is typed into cells that look as they will: 007 stays 007 in one for text. So a
            // row that is to look like something is empty at first.
            let now = match given.is_empty() {
                true => std::mem::take(&mut data),
                false => vec![json!(""); data.len()],
            };
            let args = json!({"table": table, "rows": [now]});
            let reply = tool(s, "add_rows", args, tx)?;
            let range = reply["range"].as_str().unwrap_or_default();
            agent::exact(&s.projects[p].tables[i], range)?.min.row
        } else {
            insert(s, (p, i), cols, n, tx)?;
            n
        };
        let made = line(s, (p, i), cols, n);
        for (word, value) in given {
            put(s, made, &word, &value, tx)?;
        }
        fill(s, (p, i), cols, n, data);
        Ok((made, format!("added a {what} to “{name}”.")))
    })
}

/// Which table a new row or column goes to, and the number that it gets there.
fn spot(s: &Canvas, place: Place, cols: bool) -> Option<(usize, usize, u32)> {
    let (p, i, n) = match place {
        Place::In(Thing::Table(p, i), false) => (p, i, u32::MAX),
        Place::In(Thing::Table(p, i), true) => {
            let t = &s.projects[p].tables[i];
            let header = if cols { t.header_col } else { t.sheet.header };
            (p, i, u32::from(header))
        }
        Place::Beside(Thing::Cells(p, i, _, r), after) => {
            let (first, last) = match cols {
                true => (r.min.col, r.max.col),
                false => (r.min.row, r.max.row),
            };
            (p, i, if after { last + 1 } else { first })
        }
        _ => return None,
    };
    Some((p, i, n.min(end(&s.projects[p].tables[i], cols))))
}

/// The number that something gets at the end of a table. Nothing goes below a footer.
fn end(t: &Table, cols: bool) -> u32 {
    match cols {
        true => t.cols,
        false => t.rows - u32::from(t.is_footer(t.rows - 1)),
    }
}

/// Makes room for a row or a column.
fn insert(s: &mut Canvas, (p, i): (usize, usize), cols: bool, n: u32, tx: &mut Tx) -> Result<()> {
    let t = &s.projects[p].tables[i];
    let (beside, action) = match n < end(t, cols) {
        true => (n, "insert_before"),
        // It looks like the last one, and not like a footer.
        false => (n - 1, "insert_after"),
    };
    let args = json!({"table": t.id, "range": address(cols, beside), "action": action});
    let name = if cols { "edit_columns" } else { "edit_rows" };
    tool(s, name, args, tx).map(drop)
}

/// Fills a row or a column from its beginning.
fn fill(s: &mut Canvas, (p, i): (usize, usize), cols: bool, n: u32, data: Vec<Json>) {
    let cells = data.into_iter().zip(0..).map(|(value, along)| match cols {
        true => (Pos::new(n, along), value),
        false => (Pos::new(along, n), value),
    });
    agent::enter_cells(&mut s.projects[p], i, cells.collect());
}

/// A whole row or column of a table.
fn line(s: &Canvas, (p, i): (usize, usize), cols: bool, n: u32) -> Thing {
    let all = agent::all(&s.projects[p].tables[i]);
    match cols {
        true => {
            let r = Rect::new(Pos::new(n, 0), Pos::new(n, all.max.row));
            Thing::Cells(p, i, Kind::Column, r)
        }
        false => {
            let r = Rect::new(Pos::new(0, n), Pos::new(all.max.col, n));
            Thing::Cells(p, i, Kind::Row, r)
        }
    }
}

/// Adds a row or a column beside some cells.
pub(super) fn beside(
    s: &mut Canvas,
    event: &Event,
    class: &str,
    after: bool,
    tx: &mut Tx,
) -> Result<Json> {
    let cells = event.finder(s).single(event.direct(), None)?;
    let place = Place::Beside(cells, after);
    let made = make_line(s, place, class == COLUMN, None, Map::new(), tx)?;
    Ok(Finder { s, case: false }.specifier(made))
}

pub(super) fn delete(s: &mut Canvas, event: &Event, tx: &mut Tx) -> Result<()> {
    let things = event.finder(s).find(event.direct(), None)?.things()?;
    let mut canvases = BTreeSet::new();
    let mut tables: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    let mut lines = Lines::new();
    for thing in things {
        match thing {
            Thing::Canvas(p) => _ = canvases.insert(p),
            Thing::Table(p, i) => _ = tables.entry(p).or_default().insert(i),
            Thing::Cells(p, i, Kind::Row, r) => {
                lines.entry((p, i, false)).or_default().insert(r.min.row);
            }
            Thing::Cells(p, i, Kind::Column, r) => {
                lines.entry((p, i, true)).or_default().insert(r.min.col);
            }
            Thing::Cells(..) => {
                return Err(not_allowed(
                    "Cells can’t be deleted, only rows and columns. To empty cells, use clear.",
                ));
            }
            _ => return Err(not_allowed("That can only be deleted in the app.")),
        }
    }
    match [canvases.is_empty(), tables.is_empty(), lines.is_empty()] {
        [true, true, true] => Ok(()),
        [false, true, true] => delete_canvases(s, canvases, tx),
        [true, false, true] => delete_tables(s, tables, tx),
        [true, true, false] => delete_lines(s, lines, tx),
        _ => Err("Delete canvases, tables, rows and columns one after another.".into()),
    }
}

/// Numbers of rows, or of columns if that is true, by their canvas and table.
type Lines = BTreeMap<(usize, usize, bool), BTreeSet<u32>>;

fn delete_lines(s: &mut Canvas, lines: Lines, tx: &mut Tx) -> Result<()> {
    for &(p, i, _) in lines.keys() {
        open(s, p, i, tx)?;
    }
    let Some(&(p, i, cols)) = lines.keys().next() else {
        return Ok(());
    };
    let one = lines.keys().all(|&(q, j, _)| (p, i) == (q, j));
    let name = if cols { "edit_columns" } else { "edit_rows" };
    step(s, (name, p, one.then_some(i)), tx, |s, _| {
        let what = match lines.len() {
            1 => {
                let gone = lines.values().map(BTreeSet::len).sum();
                let what = count(gone, if cols { "column" } else { "row" });
                format!("{what} from “{}”", s.projects[p].tables[i].name)
            }
            _ => "rows and columns".into(),
        };
        for ((p, i, cols), gone) in lines {
            remove(s, (p, i), cols, &gone)?;
        }
        Ok(((), format!("deleted {what}.")))
    })
}

fn delete_tables(
    s: &mut Canvas,
    tables: BTreeMap<usize, BTreeSet<usize>>,
    tx: &mut Tx,
) -> Result<()> {
    for (&p, gone) in &tables {
        for &i in gone {
            unlocked(s, p, i, tx)?;
        }
    }
    let p = tables.keys().next().copied().unwrap_or(s.current);
    step(s, ("delete_table", p, None), tx, |s, _| {
        let said = tables.into_iter().map(|(p, gone)| {
            let gone: Vec<_> = gone.into_iter().collect();
            s.drop_tables(p, &gone)
        });
        let said = said.collect::<Vec<_>>().join(" ");
        Ok(((), format!("deleted {said}")))
    })
}

/// They go to Recently Deleted.
fn delete_canvases(s: &mut Canvas, gone: BTreeSet<usize>, tx: &mut Tx) -> Result<()> {
    free(s, s.current, tx)?;
    for &p in &gone {
        free(s, p, tx)?;
        if s.projects[p].has_locks() {
            return Err(not_allowed(format!(
                "“{}” has a locked object. Unlock it before deleting the canvas.",
                s.projects[p].name
            )));
        }
    }
    let gone = gone
        .iter()
        .map(|&p| (s.projects[p].id, s.projects[p].name.clone()));
    let gone: Vec<_> = gone.collect();
    let first = s.projects.iter().position(|p| p.id == gone[0].0);
    let about = ("delete_canvas", first.unwrap_or(s.current), None);
    step(s, about, tx, |s, tx| {
        let what = match &gone[..] {
            [(_, name)] => format!("“{name}”"),
            all => format!("{} canvases", all.len()),
        };
        for (id, name) in gone {
            tool(s, "delete_canvas", json!({"id": id, "name": name}), tx)?;
        }
        Ok(((), format!("moved {what} to Recently Deleted.")))
    })
}

const LINKED: &str = "Change rows and columns in Google Sheets for a linked table.";

/// Gives a table this many rows or columns. They come and go at its end, but above a footer.
pub(super) fn resize(
    s: &mut Canvas,
    (p, i): (usize, usize),
    cols: bool,
    to: u32,
    tx: &mut Tx,
) -> Result<()> {
    open(s, p, i, tx)?;
    let project = &mut s.projects[p];
    let (free, linked) = (project.free_columns(), project.google.is_some());
    let t = &mut project.tables[i];
    if linked && t.sheet_id.is_some() {
        return Err(LINKED.into());
    }
    let now = if cols { t.cols } else { t.rows };
    if to < now {
        let end = now - u32::from(!cols && t.is_footer(now - 1));
        let gone = end.saturating_sub(now - to)..end;
        return remove(s, (p, i), cols, &gone.collect());
    }
    if cols {
        if to > MAX_TABLE_COLS {
            return Err("This table would exceed the column limit.".into());
        }
        if to - now > free {
            return Err("This canvas has no room for that many more columns.".into());
        }
        t.cols = to;
        t.dress_columns(now, to - now);
    } else {
        if to > MAX_TABLE_ROWS {
            return Err("This table would exceed the row limit.".into());
        }
        project.add_rows(i, to - now);
    }
    s.projects[p].recalculate();
    Ok(())
}

fn remove(s: &mut Canvas, (p, i): (usize, usize), cols: bool, gone: &BTreeSet<u32>) -> Result<()> {
    let project = &mut s.projects[p];
    if project.google.is_some() && project.tables[i].sheet_id.is_some() {
        return Err(LINKED.into());
    }
    Ok(agent::delete_lines(project, i, cols, gone)?)
}

/// A row or a column as an address: 3:3 or B:B.
fn address(cols: bool, n: u32) -> String {
    match cols {
        true => format!("{0}:{0}", col_name(n)),
        false => format!("{0}:{0}", n + 1),
    }
}
