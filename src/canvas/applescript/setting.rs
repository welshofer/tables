//! What a script can set: the values of cells, how they look, and the properties of tables and
//! canvases.

use super::changes::*;
use super::finder::{Finder, Found, Kind, Thing};
use super::making::resize;
use super::properties::{ALL, CURRENT, LOCKED, LOOKS, NAME, SELECTION, VALUE};
use super::{Event, Failure, Result, number, values, word};
use crate::canvas::{Canvas, controls, count, google};
use crate::engine::{Pos, Rect, col_name};
use rune::Tx;
use serde_json::{Map, Value as Json, json};
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub(super) fn set(s: &mut Canvas, event: &Event, tx: &mut Tx) -> Result<()> {
    let object = &event.direct()["obj "];
    if word(&object["form"]) != "prop" {
        return Err(not_allowed(
            "Say which property to set, as in set value of cell \"B2\" to 5.",
        ));
    }
    let to = event
        .given
        .get("data")
        .ok_or_else(|| Failure::new(number::PARAMETER_MISSING, "Say what to set it to."))?;
    let property = word(&object["seld"]);
    let finder = event.finder(s);
    let things = finder.find(&object["from"], None)?.things()?;
    let to = match (property, &things[..]) {
        (SELECTION, [table]) => finder.find_in(*table, to)?,
        _ => finder.find(to, None)?,
    };
    let value = finder.told(&to);
    match (property, &things[..]) {
        (_, []) => Ok(()),
        (CURRENT, [Thing::App]) => open_canvas(s, &to, tx),
        (SELECTION, &[Thing::Table(p, i)]) => select(s, (p, i), &to, tx),
        (VALUE, _) => set_values(s, &things, value, tx),
        (ALL, _) => match value["reco"].as_object() {
            Some(all) => set_all(s, &things, all.clone(), tx),
            None => Err(wrong("Give a record, as in {name:\"Plan\", locked:true}.")),
        },
        _ => {
            let only = Map::from_iter([(property.to_owned(), value)]);
            set_all(s, &things, only, tx)
        }
    }
}

fn open_canvas(s: &mut Canvas, to: &Found, tx: &mut Tx) -> Result<()> {
    let &Found::Thing(Thing::Canvas(p)) = to else {
        return Err(wrong("Name a canvas, as in canvas \"Plan\"."));
    };
    free(s, s.current, tx)?;
    tool(s, "open_canvas", json!({"canvas": s.projects[p].id}), tx).map(drop)
}

/// Sets properties of several things as one step.
fn set_all(s: &mut Canvas, things: &[Thing], to: Map<String, Json>, tx: &mut Tx) -> Result<()> {
    let tables: BTreeSet<_> = things.iter().filter_map(|thing| thing.table()).collect();
    let about = match (tables.first(), things) {
        (Some(&(p, i)), [first, ..]) => {
            let name = match first {
                Thing::Table(..) => "format_table",
                _ => "format_cells",
            };
            (name, p, (tables.len() == 1).then_some(i))
        }
        (None, [Thing::Canvas(p), ..]) => ("rename_canvas", *p, None),
        _ => return Err(not_allowed(READ_ONLY)),
    };
    step(s, about, tx, |s, tx| {
        for (property, value) in in_order(to) {
            put_all(s, things, &property, &value, tx)?;
        }
        let what = match (about, tables.len()) {
            ((_, p, Some(i)), _) => format!("“{}”", s.projects[p].tables[i].name),
            ((_, p, None), 0) => format!("“{}”", s.projects[p].name),
            (_, n) => count(n, "table"),
        };
        Ok(((), format!("changed {what}.")))
    })
}

/// A locked table takes nothing else, so it is unlocked first or locked last.
pub(super) fn in_order(given: Map<String, Json>) -> Vec<(String, Json)> {
    let mut given: Vec<_> = given.into_iter().collect();
    given.sort_by_key(|(property, to)| match property == LOCKED {
        true => 2 * u8::from(*to == json!(true)),
        false => 1,
    });
    given
}

/// Sets one property of several things. Cells of one table can look different all at once.
fn put_all(s: &mut Canvas, things: &[Thing], property: &str, to: &Json, tx: &mut Tx) -> Result<()> {
    if !LOOKS.contains(&property) && property != "sitw" {
        return things
            .iter()
            .try_for_each(|&thing| put(s, thing, property, to, tx));
    }
    let mut tables: BTreeMap<(usize, usize), Vec<Rect>> = BTreeMap::new();
    for &thing in things {
        // It also says so if there is no such property.
        Finder { s, case: true }.property(thing, property)?;
        if let Thing::Cells(p, i, _, r) = thing {
            tables.entry((p, i)).or_default().push(r);
        }
    }
    for ((p, i), mut areas) in tables {
        // “every cell of” a range is a single area again.
        let cells: HashSet<_> = areas.iter().flat_map(Rect::iter).collect();
        let all = areas.iter().copied().reduce(around);
        if let Some(all) = all.filter(|all| cells.len() == all.iter().count()) {
            areas = vec![all];
        }
        match property {
            "sitw" => set_widths(s, (p, i), &areas, to, tx)?,
            _ => set_looks(s, (p, i), &areas, property, to, tx)?,
        }
    }
    Ok(())
}

/// The smallest area that has both of them in it.
pub(super) fn around(a: Rect, b: Rect) -> Rect {
    Rect::new(
        Pos::new(a.min.col.min(b.min.col), a.min.row.min(b.min.row)),
        Pos::new(a.max.col.max(b.max.col), a.max.row.max(b.max.row)),
    )
}

fn set_widths(
    s: &mut Canvas,
    (p, i): (usize, usize),
    areas: &[Rect],
    to: &Json,
    tx: &mut Tx,
) -> Result<()> {
    unlocked(s, p, i, tx)?;
    let width = to.as_f64().filter(|w| (32.0..=800.0).contains(w));
    let width = width.ok_or("A column is 32 to 800 points wide.")?.round();
    let cols = areas.iter().flat_map(|r| r.min.col..=r.max.col);
    let widths: Map<_, _> = cols
        .map(|col| (format!("column:{}", col_name(col)), json!(width)))
        .collect();
    let args = json!({"table": id(s, p, i), "widths": widths});
    tool(s, "format_table", args, tx).map(drop)
}

fn set_looks(
    s: &mut Canvas,
    (p, i): (usize, usize),
    areas: &[Rect],
    property: &str,
    to: &Json,
    tx: &mut Tx,
) -> Result<()> {
    open(s, p, i, tx)?;
    let t = &s.projects[p].tables[i];
    let controlled = |at: Pos| {
        let style = t.sheet.style(at);
        controls::known(style.format) || style.control.is_some()
    };
    if property == "NMCT" && areas.iter().flat_map(Rect::iter).any(controlled) {
        return Err(not_allowed(format!(
            "Some of these cells of “{}” have checkboxes, stars or other controls. Change those in \
             the app.",
            t.name
        )));
    }
    let (field, value) = look(property, to)?;
    let areas: Vec<_> = areas.iter().map(Rect::to_string).collect();
    let args = json!({"table": t.id, "range": areas, field: value});
    tool(s, "format_cells", args, tx).map(drop)
}

/// Sets one property of one thing.
pub(super) fn put(
    s: &mut Canvas,
    thing: Thing,
    property: &str,
    to: &Json,
    tx: &mut Tx,
) -> Result<()> {
    if LOOKS.contains(&property) || property == "sitw" {
        return put_all(s, &[thing], property, to, tx);
    }
    // It also says so if there is no such property.
    Finder { s, case: true }.property(thing, property)?;
    let text = || to.as_str().ok_or_else(|| wrong("Give the name as text."));
    let on = || to.as_bool().ok_or_else(|| wrong("Use true or false."));
    match thing {
        Thing::Canvas(p) if property == NAME => {
            free(s, s.current, tx)?;
            free(s, p, tx)?;
            let canvas = s.projects[p].id;
            let args = json!({"canvas": canvas, "name": text()?});
            tool(s, "rename_canvas", args, tx).map(drop)
        }
        Thing::Table(p, i) => {
            if property == LOCKED {
                free(s, p, tx)?;
                s.projects[p].tables[i].locked = on()?;
                return Ok(());
            }
            unlocked(s, p, i, tx)?;
            let (field, value) = match property {
                NAME => ("name", json!(text()?)),
                "NmHr" => ("header_row", json!(one(to, "header row")?)),
                "NmHC" => ("header_column", json!(one(to, "header column")?)),
                "NmFr" => ("footer_row", json!(one(to, "footer row")?)),
                "NmFH" => ("freeze_row", json!(on()?)),
                "NmFC" => ("freeze_column", json!(on()?)),
                "NmTr" | "NmTc" => {
                    let to = to.as_u64().and_then(|n| u32::try_from(n).ok());
                    let to = to.ok_or_else(|| wrong("Use a whole number."))?;
                    return resize(s, (p, i), property == "NmTc", to, tx);
                }
                _ => return Err(not_allowed(READ_ONLY)),
            };
            let args = json!({"table": id(s, p, i), field: value});
            tool(s, "format_table", args, tx).map(drop)
        }
        Thing::Cells(p, i, Kind::Cell, r) if property == VALUE => {
            open(s, p, i, tx)?;
            write(s, (p, i), vec![(r.min, values::given(to)?)], tx)
        }
        Thing::Cells(p, i, Kind::Row, r) if property == "sith" => {
            unlocked(s, p, i, tx)?;
            let height = to.as_f64().filter(|h| (20.0..=1_000.0).contains(h));
            let height = height.ok_or("A row is 20 to 1,000 points high.")?;
            s.projects[p].tables[i]
                .heights
                .insert(r.min.row, height as f32);
            Ok(())
        }
        Thing::Cells(_, _, Kind::Cell, _) if property == "NMCf" => Err(not_allowed(
            "To enter a formula, set the value of the cell to text that begins with =.",
        )),
        _ => Err(not_allowed(READ_ONLY)),
    }
}

/// Whether a table is to have a header or a footer. Scripts count them, as in Numbers.
pub(super) fn one(n: &Json, what: &str) -> Result<bool> {
    match n.as_u64() {
        Some(n @ 0..=1) => Ok(n == 1),
        _ => Err(wrong(format!(
            "A table has one {what} or none. Use 1 or 0."
        ))),
    }
}

/// How the tools know a way for cells to look.
fn look(property: &str, to: &Json) -> Result<(&'static str, Json)> {
    let unknown = || wrong("Cells can’t look like that.");
    Ok(match property {
        "NMCT" => {
            let format = match word(to) {
                "faut" => json!("Automatic"),
                "nmbr" => json!("Number"),
                "fcur" => json!("Currency"),
                "fper" => json!("Percent"),
                "fdtm" => json!("Date"),
                "fdur" => json!("Duration"),
                "ctxt" => json!("Plain Text"),
                "fcns" => json!("Numeral System"),
                "ffra" => json!({"Custom": "# ?/?"}),
                "fsci" => json!({"Custom": "0.00E+00"}),
                "" | "msng" => return Err(unknown()),
                _ => {
                    return Err(not_allowed(
                        "Checkboxes, ratings, pop-up menus, steppers and sliders have to be made \
                         in the app.",
                    ));
                }
            };
            ("format", format)
        }
        "texA" => {
            let align = match word(to) {
                "aaut" => Json::Null,
                "alft" => json!("Left"),
                "actr" => json!("Center"),
                "arit" => json!("Right"),
                _ => return Err(unknown()),
            };
            ("align", align)
        }
        "txVA" => {
            let align = match word(to) {
                "avtp" => json!("Top"),
                "actr" => json!("Middle"),
                "avbt" => json!("Bottom"),
                _ => return Err(unknown()),
            };
            ("valign", align)
        }
        "wrap" => (
            "wrap",
            json!(to.as_bool().ok_or_else(|| wrong("Use true or false."))?),
        ),
        "NMfs" => {
            let size = to.as_f64().filter(|n| (6.0..=96.0).contains(n));
            let size = size.ok_or("Text is 6 to 96 points large.")?;
            ("size", json!(size.round() as u8))
        }
        color => {
            let field = if color == "texC" { "color" } else { "fill" };
            if *to == values::missing() {
                return Ok((field, Json::Null));
            }
            let parts = to.as_array().into_iter().flatten();
            let parts = parts.map(|c| c.as_u64().filter(|c| *c <= 65_535));
            let parts: Option<Vec<_>> = parts.map(|c| Some((c? / 257) as u8)).collect();
            let Some(&[red, green, blue]) = parts.as_deref() else {
                return Err(wrong(
                    "A color is a list of red, green and blue, each from 0 to 65535.",
                ));
            };
            let near = google::nearest(u32::from_be_bytes([0, red, green, blue]));
            (field, json!(near.name()))
        }
    })
}

/// The cells that are to get a value, in the order that a script gave them.
type Cells = Vec<((usize, usize), Pos)>;

fn set_values(s: &mut Canvas, things: &[Thing], to: Json, tx: &mut Tx) -> Result<()> {
    let cells = things.iter().map(|&thing| match thing {
        Thing::Cells(p, i, Kind::Cell, r) => Ok(((p, i), r.min)),
        _ => Err(Failure::missing(
            "Only cells have a value, as in value of every cell of row 2.",
        )),
    });
    let cells: Cells = cells.collect::<Result<_>>()?;
    let values = one_each(to, &cells)?;
    let mut tables: BTreeMap<(usize, usize), Vec<(Pos, Json)>> = BTreeMap::new();
    for ((table, at), value) in cells.into_iter().zip(values) {
        tables.entry(table).or_default().push((at, value));
    }
    for &(p, i) in tables.keys() {
        open(s, p, i, tx)?;
    }
    let about = match tables.keys().next() {
        Some(&(p, i)) => ("write_cells", p, (tables.len() == 1).then_some(i)),
        None => return Ok(()),
    };
    step(s, about, tx, |s, tx| {
        let wrote = tables.values().map(Vec::len).sum();
        let place = match tables.len() {
            1 => format!(
                "“{}”",
                s.projects[about.1].tables[about.2.unwrap_or(0)].name
            ),
            n => count(n, "table"),
        };
        for ((p, i), cells) in tables {
            write(s, (p, i), cells, tx)?;
        }
        Ok(((), format!("wrote {} in {place}.", count(wrote, "cell"))))
    })
}

/// A value for each cell: the same for all, or one from a list for each, also row by row.
fn one_each(to: Json, cells: &Cells) -> Result<Vec<Json>> {
    let Json::Array(list) = to else {
        return Ok(vec![values::given(&to)?; cells.len()]);
    };
    let rows: Option<Vec<_>> = list.iter().map(Json::as_array).collect();
    if let Some(rows) = rows.filter(|rows| !rows.is_empty()) {
        let lines = cells.chunk_by(|(t, a), (u, b)| (t, a.row) == (u, b.row));
        if !lines.map(<[_]>::len).eq(rows.iter().map(|row| row.len())) {
            return Err("Give one list for each row, with a value for each of its cells.".into());
        }
        return rows.into_iter().flatten().map(values::given).collect();
    }
    if list.len() != cells.len() {
        let (values, cells) = (count(list.len(), "value"), count(cells.len(), "cell"));
        let is = if list.len() == 1 { "is" } else { "are" };
        return Err(format!("There {is} {values} for {cells}. Give one for each.").into());
    }
    list.iter().map(values::given).collect()
}

/// Enters values into cells of one table. The ones between them stay as they are.
pub(super) fn write(
    s: &mut Canvas,
    (p, i): (usize, usize),
    mut cells: Vec<(Pos, Json)>,
    tx: &mut Tx,
) -> Result<()> {
    let t = &s.projects[p].tables[i];
    // Emptying an empty cell isn’t an entry that its row could go on from.
    cells.retain(|(at, value)| !(value == "" && t.sheet.input(*at).is_empty()));
    let Some(area) = cells.iter().map(|(at, _)| Rect::cell(*at)).reduce(around) else {
        return Ok(());
    };
    let mut rows = vec![vec![Json::Null; area.cols() as usize]; area.rows() as usize];
    for (at, value) in cells {
        let (row, col) = (at.row - area.min.row, at.col - area.min.col);
        rows[row as usize][col as usize] = value;
    }
    let args = json!({"table": t.id, "start": area.min.to_string(), "rows": rows});
    tool(s, "write_cells", args, tx).map(drop)
}
