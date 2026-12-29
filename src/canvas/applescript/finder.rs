//! Finds what a script speaks of, such as “cell "B2" of table 1 of canvas "Plan"”, as it is right
//! now. Indexes are only good until the next turn, so scripts get ids to keep.

use super::properties::LENGTH;
use super::{Failure, Result, number, word};
use crate::canvas::{Canvas, Table, agent, names};
use crate::engine::{Pos, Rect, parse, refs::col_index};
use serde_json::{Value as Json, json};
use std::ops::RangeInclusive;
use uuid::Uuid;

pub(super) const CANVAS: &str = "TbCv";
pub(super) const TABLE: &str = "NmTb";
pub(super) const RANGE: &str = "NmCR";
pub(super) const ROW: &str = "NMRw";
pub(super) const COLUMN: &str = "NMCo";
pub(super) const CELL: &str = "NmCl";
pub(super) const SCRIPT: &str = "TbSc";
/// What any list has.
pub(super) const ITEM: &str = "cobj";

/// What a class of the dictionary is called: one, and several.
pub(super) fn noun(class: &str) -> [&'static str; 2] {
    match class {
        CANVAS => ["canvas", "canvases"],
        TABLE => ["table", "tables"],
        RANGE => ["range", "ranges"],
        ROW => ["row", "rows"],
        COLUMN => ["column", "columns"],
        CELL => ["cell", "cells"],
        SCRIPT => ["saved script", "saved scripts"],
        ITEM => ["item", "items"],
        _ => OTHER,
    }
}

/// What isn’t a class here.
pub(super) const OTHER: [&str; 2] = ["object", "objects"];

/// How a script came to these cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Range,
    Row,
    Column,
    Cell,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Thing {
    App,
    Canvas(usize),
    Table(usize, usize),
    Cells(usize, usize, Kind, Rect),
    Script(usize),
}

impl Thing {
    /// The table that this is, or is in.
    pub(super) fn table(self) -> Option<(usize, usize)> {
        match self {
            Self::Table(p, i) | Self::Cells(p, i, ..) => Some((p, i)),
            _ => None,
        }
    }

    pub(super) fn class(self) -> &'static str {
        match self {
            Self::App => "capp",
            Self::Canvas(_) => CANVAS,
            Self::Table(..) => TABLE,
            Self::Cells(_, _, Kind::Range, _) => RANGE,
            Self::Cells(_, _, Kind::Row, _) => ROW,
            Self::Cells(_, _, Kind::Column, _) => COLUMN,
            Self::Cells(_, _, Kind::Cell, _) => CELL,
            Self::Script(_) => SCRIPT,
        }
    }
}

/// One thing, a value, or a list of either.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Found {
    Thing(Thing),
    Data(Json),
    List(Vec<Found>),
}

impl Found {
    pub(super) fn len(&self) -> usize {
        match self {
            Self::List(all) => all.iter().map(Self::len).sum(),
            _ => 1,
        }
    }

    /// The things in it, without the lists around them.
    pub(super) fn things(self) -> Result<Vec<Thing>> {
        match self {
            Self::Thing(thing) => Ok(vec![thing]),
            Self::List(all) => {
                let all = all.into_iter().map(Self::things);
                Ok(all.collect::<Result<Vec<_>>>()?.concat())
            }
            Self::Data(_) => Err(Failure::missing(
                "That is a value. Name a canvas, a table or some of its cells.",
            )),
        }
    }

    fn each(self, look: &impl Fn(Thing) -> Result<Found>) -> Result<Found> {
        match self {
            Self::Thing(thing) => look(thing),
            Self::List(all) => {
                let all = all.into_iter().map(|found| found.each(look));
                all.collect::<Result<_>>().map(Self::List)
            }
            Self::Data(_) => Err(Failure::missing(
                "To use a part of a value, get the value first, as in word 1 of (get value of \
                 cell 1 of table 1 of current canvas).",
            )),
        }
    }
}

pub(super) struct Finder<'a> {
    pub(super) s: &'a Canvas,
    /// Whether comparisons tell capital letters from small ones.
    pub(super) case: bool,
}

impl Finder<'_> {
    /// What an object specifier stands for. `it` is what a comparison or a range looks at.
    pub(super) fn find(&self, what: &Json, it: Option<Thing>) -> Result<Found> {
        if what.is_null() {
            return Ok(Found::Thing(Thing::App));
        }
        if let Json::Array(each) = what {
            let each = each.iter().map(|what| self.find(what, it));
            return each.collect::<Result<_>>().map(Found::List);
        }
        if what.get("exmn").or(what.get("ccnt")).is_some() {
            return Ok(Found::Thing(it.unwrap_or(Thing::App)));
        }
        let Some(object) = what.get("obj ") else {
            return Ok(Found::Data(what.clone()));
        };
        let [class, form] = [&object["want"], &object["form"]].map(word);
        let (key, from) = (&object["seld"], &object["from"]);
        let of = self.find(from, it)?;
        match (form, of) {
            ("prop", Found::List(all)) if word(key) == LENGTH => Ok(Found::Data(json!(all.len()))),
            ("prop", Found::Data(value)) => self.property_of_value(&value, word(key)),
            ("prop", of) => of.each(&|of| self.property(of, word(key))),
            // “first row whose …” and “cell 2 of cells 3 thru 9” choose from what was found.
            ("indx", Found::List(mut all)) if class == ITEM || several(from, class) => {
                Ok(match self.which(key, all.len(), class, None)? {
                    Some(n) => all.swap_remove(n),
                    None => Found::List(all),
                })
            }
            ("rang", Found::List(all)) if class == ITEM => {
                let end = |end: &str| {
                    let key = &key["rang"][end]["obj "]["seld"];
                    let n = self.which(key, all.len(), class, None)?;
                    n.ok_or_else(|| Failure::missing("Give the numbers of two items."))
                };
                let (from, to) = (end("star")?, end("stop")?);
                Ok(Found::List(all[from.min(to)..=from.max(to)].to_vec()))
            }
            (_, of) => of.each(&|of| self.part(of, class, form, key)),
        }
    }

    fn part(&self, of: Thing, class: &str, form: &str, key: &Json) -> Result<Found> {
        let list = |things: Vec<Thing>| {
            let things = things.into_iter().map(Found::Thing);
            Ok(Found::List(things.collect()))
        };
        match form {
            "indx" => match self.which(key, self.count(of, class)?, class, Some(of))? {
                Some(n) => Ok(Found::Thing(self.nth(of, class, n))),
                None => list(self.all(of, class)?),
            },
            "name" | "ID  " => {
                let name = key.as_str().map(str::trim).ok_or_else(|| {
                    let [one, _] = noun(class);
                    Failure::missing(format!("Give the name or the id of a {one} as text."))
                })?;
                let id = form == "ID  ";
                self.named(of, class, name, id).map(Found::Thing)
            }
            "rang" => {
                let ends = [&key["rang"]["star"], &key["rang"]["stop"]];
                let [from, to] = ends.map(|end| self.single(end, Some(of)));
                let (from, to) = (from?, to?);
                // “cells "A1" thru "B3"” go from corner to corner, as everywhere in a table.
                if let Thing::Cells(p, i, Kind::Cell, a) = from
                    && let Thing::Cells(_, _, Kind::Cell, b) = to
                    && ends.iter().all(|end| word(&end["obj "]["form"]) == "name")
                {
                    let cells = Rect::new(a.min, b.min).iter();
                    let cell = |at| Thing::Cells(p, i, Kind::Cell, Rect::cell(at));
                    return list(cells.map(cell).collect());
                }
                let all = self.all(of, class)?;
                let place = |end| all.iter().position(|thing| *thing == end);
                match (place(from), place(to)) {
                    (Some(a), Some(b)) => list(all[a.min(b)..=a.max(b)].to_vec()),
                    _ => Err(Failure::missing("Those two aren’t in the same list.")),
                }
            }
            "test" => {
                let mut passed = vec![];
                for thing in self.all(of, class)? {
                    if self.passes(key, thing)? {
                        passed.push(thing);
                    }
                }
                list(passed)
            }
            "rele" => self
                .beside(of, class, word(key) == "next")
                .map(Found::Thing),
            _ => Err(Failure::missing(
                "That way to name something isn’t known here.",
            )),
        }
    }

    fn all(&self, of: Thing, class: &str) -> Result<Vec<Thing>> {
        let n = self.count(of, class)?;
        Ok((0..n).map(|n| self.nth(of, class, n)).collect())
    }

    /// What a script names for a table that is known already. “sort table 1 by column "B"” needn’t
    /// say once more which table that column is in.
    pub(super) fn find_in(&self, table: Thing, what: &Json) -> Result<Found> {
        if let Json::Array(each) = what {
            let each = each.iter().map(|what| self.find_in(table, what));
            return each.collect::<Result<_>>().map(Found::List);
        }
        let object = &what["obj "];
        let cells = [RANGE, ROW, COLUMN, CELL].contains(&word(&object["want"]));
        if cells
            && let Found::Thing(Thing::App | Thing::Canvas(_)) = self.find(&object["from"], None)?
        {
            let mut object = object.clone();
            object["from"] = self.specifier(table);
            return self.find(&json!({"obj ": object}), None);
        }
        self.find(what, None)
    }

    /// The only thing that this stands for.
    pub(super) fn single(&self, what: &Json, it: Option<Thing>) -> Result<Thing> {
        match self.find(what, it)?.things()?[..] {
            [thing] => Ok(thing),
            _ => Err(Failure::missing("Name exactly one thing there.")),
        }
    }

    /// Which one an index means, from zero, or none for all of them. They are in something, or
    /// are what passed a test.
    fn which(
        &self,
        key: &Json,
        len: usize,
        class: &str,
        of: Option<Thing>,
    ) -> Result<Option<usize>> {
        let [one, more] = noun(class);
        let none = |which: String| {
            let has = match len {
                1 => format!("1 {one}"),
                n => format!("{n} {more}"),
            };
            let message = match of {
                Some(of) => format!("{} has no {which}. It has {has}.", self.called(of)),
                None if class == ITEM => format!("The list has no {which}. It has {has}."),
                None if len == 0 => format!("No {one} fits."),
                None => format!("There is no {which} among the {has} that fit."),
            };
            Err(Failure::new(number::NO_SUCH_INDEX, message))
        };
        let index = match (word(key), key.as_i64()) {
            ("all ", _) => return Ok(None),
            ("firs", _) => 1,
            ("last", _) => -1,
            ("midd", _) => len.div_ceil(2) as i64,
            ("any ", _) if len > 0 => (Uuid::new_v4().as_u128() % len as u128) as i64 + 1,
            (_, Some(n)) => n,
            _ => return none(format!("such {one}")),
        };
        let place = match index {
            1.. => usize::try_from(index - 1).ok(),
            _ => len.checked_sub(index.unsigned_abs() as usize),
        };
        match place.filter(|place| *place < len && index != 0) {
            Some(place) => Ok(Some(place)),
            None => none(format!("{one} {index}")),
        }
    }

    pub(super) fn count(&self, of: Thing, class: &str) -> Result<usize> {
        let cells = |r: Rect| match class {
            ROW => Some(r.rows()),
            COLUMN => Some(r.cols()),
            CELL => Some(r.rows() * r.cols()),
            _ => None,
        };
        let n = match (of, class) {
            (Thing::App, CANVAS) => Some(self.s.projects.len()),
            (Thing::App, SCRIPT) => Some(self.scripts().count()),
            (Thing::Canvas(p), TABLE) => Some(self.s.projects[p].tables.len()),
            (Thing::Table(p, i), _) => cells(agent::all(self.table(p, i))).map(|n| n as usize),
            (Thing::Cells(_, _, _, r), _) => cells(r).map(|n| n as usize),
            _ => None,
        };
        n.ok_or_else(|| {
            let [one, more] = noun(class);
            Failure::missing(match (of, class) {
                (Thing::Table(..), RANGE) => {
                    "Name a range by its corners, such as range \"A1:D3\".".into()
                }
                (Thing::App, TABLE) => "Say which canvas, as in table 1 of current canvas.".into(),
                (Thing::App | Thing::Canvas(_), ROW | COLUMN | CELL | RANGE) => {
                    format!("Say which table, as in {one} 1 of table 1 of current canvas.")
                }
                _ if noun(class) == OTHER => {
                    "Scripts can reach canvases, tables, ranges, rows, columns, cells and saved \
                     scripts."
                        .into()
                }
                _ => format!("{} has no {more}.", self.called(of)),
            })
        })
    }

    /// One of those that `count` counted, from zero.
    fn nth(&self, of: Thing, class: &str, n: usize) -> Thing {
        let (p, i, r) = match of {
            Thing::Canvas(p) => return Thing::Table(p, n),
            Thing::Table(p, i) => (p, i, agent::all(self.table(p, i))),
            Thing::Cells(p, i, _, r) => (p, i, r),
            _ if class == SCRIPT => {
                return Thing::Script(self.scripts().nth(n).expect("a counted script"));
            }
            _ => return Thing::Canvas(n),
        };
        let n = n as u32;
        let (kind, r) = match class {
            ROW => {
                let row = r.min.row + n;
                let ends = [r.min.col, r.max.col].map(|col| Pos::new(col, row));
                (Kind::Row, Rect::new(ends[0], ends[1]))
            }
            COLUMN => {
                let col = r.min.col + n;
                let ends = [r.min.row, r.max.row].map(|row| Pos::new(col, row));
                (Kind::Column, Rect::new(ends[0], ends[1]))
            }
            _ => {
                let at = Pos::new(r.min.col + n % r.cols(), r.min.row + n / r.cols());
                (Kind::Cell, Rect::cell(at))
            }
        };
        Thing::Cells(p, i, kind, r)
    }

    fn named(&self, of: Thing, class: &str, name: &str, id: bool) -> Result<Thing> {
        // It also says so if there can’t be any.
        let all = if class == RANGE && matches!(of, Thing::Table(..)) {
            0
        } else {
            self.count(of, class)?
        };
        let is = |its: &Uuid, called: &str| match id {
            true => its.to_string().eq_ignore_ascii_case(name),
            false => names::same(called, name),
        };
        let found = match (of, class) {
            (Thing::App, CANVAS) => {
                let mut canvases = self.s.projects.iter();
                canvases.position(|p| is(&p.id, &p.name)).map(Thing::Canvas)
            }
            (Thing::Canvas(p), _) => {
                let mut tables = self.s.projects[p].tables.iter();
                let i = tables.position(|t| is(&t.id, &t.name));
                i.map(|i| Thing::Table(p, i))
            }
            (Thing::App, _) => {
                let saved = &self.s.scripts.saved;
                let mut scripts = self.scripts();
                let k = scripts.find(|&k| is(&saved[k].id, &saved[k].name));
                k.map(Thing::Script)
            }
            _ if id => None,
            (Thing::Table(p, i), RANGE) if parse::address(name).is_some() => {
                let r = agent::exact(self.table(p, i), name).map_err(Failure::missing)?;
                Some(Thing::Cells(p, i, Kind::Range, r))
            }
            (Thing::Table(p, i) | Thing::Cells(p, i, ..), _) => {
                let within = match of {
                    Thing::Cells(_, _, _, r) => r,
                    _ => agent::all(self.table(p, i)),
                };
                let n = self.place(p, i, within, class, name)?;
                n.filter(|n| *n < all).map(|n| self.nth(of, class, n))
            }
            _ => None,
        };
        found.ok_or_else(|| {
            let [one, _] = noun(class);
            let how = if id { "with the id" } else { "named" };
            let of = self.called(of);
            Failure::missing(format!("{of} has no {one} {how} “{name}”."))
        })
    }

    /// Where the row, column or cell with this name is among those of some cells.
    fn place(
        &self,
        p: usize,
        i: usize,
        within: Rect,
        class: &str,
        name: &str,
    ) -> Result<Option<usize>> {
        // Also as the name of a range: 2:2 and B:B.
        let (first, last) = name.split_once(':').unwrap_or((name, name));
        let single = Some(first).filter(|first| names::same(first, last));
        Ok(match class {
            ROW => {
                let row = single.and_then(|row| row.parse::<usize>().ok());
                row.and_then(|row| row.checked_sub(within.min.row as usize + 1))
            }
            COLUMN => {
                let cols = within.min.col..=within.max.col;
                let letter = single.and_then(col_index).filter(|col| cols.contains(col));
                let headed = match letter {
                    // B:B can only be meant as a letter.
                    Some(_) if name.contains(':') => None,
                    _ => self.headed(p, i, cols, name)?,
                };
                let place = |col: u32| (col - within.min.col) as usize;
                match (letter, headed) {
                    (Some(letter), Some(headed)) if letter != headed => {
                        return Err(Failure::missing(format!(
                            "“{name}” is the letter of one column of “{}” and the heading of \
                             another one. Use the number, column {} or column {}.",
                            self.table(p, i).name,
                            place(letter) + 1,
                            place(headed) + 1
                        )));
                    }
                    (letter, headed) => letter.or(headed).map(place),
                }
            }
            _ => {
                let at = parse::address(name).map(|r| r.rect());
                let at = at.filter(|r| r.is_single() && within.contains(r.min));
                let at = at.map(|r| (r.min.row - within.min.row, r.min.col - within.min.col));
                at.map(|(row, col)| (row * within.cols() + col) as usize)
            }
        })
    }

    /// Which of these columns has this heading.
    fn headed(
        &self,
        p: usize,
        i: usize,
        cols: RangeInclusive<u32>,
        name: &str,
    ) -> Result<Option<u32>> {
        let (project, t) = (&self.s.projects[p], self.table(p, i));
        if !t.sheet.header {
            return Ok(None);
        }
        let heading = |col: &u32| t.field(&project.results, i, *col);
        let mut cols = cols.filter(|col| names::same(&heading(col), name));
        match (cols.next(), cols.next()) {
            (Some(_), Some(_)) => Err(Failure::missing(format!(
                "Several columns of “{}” are headed “{name}”. Use the number of one, such as \
                 column 2.",
                t.name
            ))),
            (col, _) => Ok(col),
        }
    }

    /// The one after or before another.
    fn beside(&self, thing: Thing, class: &str, next: bool) -> Result<Thing> {
        let (parent, n) = match thing {
            Thing::Canvas(p) => (Thing::App, p),
            Thing::Table(p, i) => (Thing::Canvas(p), i),
            Thing::Cells(p, i, kind, r) => {
                let parent = Thing::Table(p, i);
                let n = match kind {
                    Kind::Row => r.min.row,
                    Kind::Column => r.min.col,
                    _ => r.min.row * self.table(p, i).cols + r.min.col,
                };
                (parent, n as usize)
            }
            _ => (Thing::App, usize::MAX),
        };
        let beside = match next {
            true => n.checked_add(1),
            false => n.checked_sub(1),
        };
        let there = class == thing.class() && class != RANGE;
        let beside = beside.filter(|_| there);
        match beside.filter(|n| self.count(parent, class).is_ok_and(|all| *n < all)) {
            Some(n) => Ok(self.nth(parent, class, n)),
            None => {
                let [one, _] = noun(class);
                let way = if next { "after" } else { "before" };
                let of = self.called(thing);
                let message = format!("There is no {one} {way} {of}.");
                Err(Failure::new(number::NO_SUCH_INDEX, message))
            }
        }
    }

    pub(super) fn table(&self, p: usize, i: usize) -> &Table {
        &self.s.projects[p].tables[i]
    }

    /// The places of the scripts that aren’t deleted.
    fn scripts(&self) -> impl Iterator<Item = usize> {
        let saved = self.s.scripts.saved.iter().enumerate();
        saved.filter(|(_, script)| !script.deleted).map(|(k, _)| k)
    }

    /// What to call something in a message, at the start of a sentence or in it.
    pub(super) fn called(&self, thing: Thing) -> String {
        match thing {
            Thing::App => "Tables Canvas".into(),
            Thing::Canvas(p) => format!("“{}”", self.s.projects[p].name),
            Thing::Table(p, i) => format!("“{}”", self.table(p, i).name),
            Thing::Cells(p, i, _, r) => format!("{r} of “{}”", self.table(p, i).name),
            Thing::Script(k) => format!("“{}”", self.s.scripts.saved[k].name),
        }
    }

    /// How a script can get back to something, whatever its name and its place are by then.
    pub(super) fn specifier(&self, thing: Thing) -> Json {
        let object = |form: &str, key: Json, from: Json| {
            let want = json!({"type": thing.class()});
            json!({"obj ": {"want": want, "form": {"enum": form}, "seld": key, "from": from}})
        };
        match thing {
            Thing::App => Json::Null,
            Thing::Canvas(p) => object("ID  ", json!(self.s.projects[p].id), Json::Null),
            Thing::Script(k) => object("ID  ", json!(self.s.scripts.saved[k].id), Json::Null),
            Thing::Table(p, i) => {
                let canvas = self.specifier(Thing::Canvas(p));
                object("ID  ", json!(self.table(p, i).id), canvas)
            }
            Thing::Cells(p, i, kind, r) => {
                let table = self.specifier(Thing::Table(p, i));
                let all = agent::all(self.table(p, i));
                let part = || self.specifier(Thing::Cells(p, i, Kind::Range, r));
                match kind {
                    Kind::Range | Kind::Cell => object("name", json!(r.to_string()), table),
                    Kind::Row if r.cols() < all.cols() => object("indx", json!(1), part()),
                    Kind::Column if r.rows() < all.rows() => object("indx", json!(1), part()),
                    Kind::Row => object("indx", json!(r.min.row + 1), table),
                    // Its letter could be the heading of another one.
                    Kind::Column => object("indx", json!(r.min.col + 1), table),
                }
            }
        }
    }

    pub(super) fn told(&self, found: &Found) -> Json {
        match found {
            Found::Thing(thing) => self.specifier(*thing),
            Found::Data(value) => value.clone(),
            Found::List(all) => all.iter().map(|found| self.told(found)).collect(),
        }
    }
}

/// Whether this names several of a class, for another specifier of that class to choose from.
fn several(from: &Json, class: &str) -> bool {
    let object = &from["obj "];
    word(&object["want"]) == class
        && match word(&object["form"]) {
            "test" | "rang" => true,
            _ => word(&object["seld"]) == "all ",
        }
}
