//! What a script can read of canvases, tables and cells.

use super::finder::{Finder, Found, Kind, OTHER, Thing, noun};
use super::{Failure, Result, values};
use crate::canvas::{agent, durations, formats};
use crate::engine::numeral::Numeral;
use crate::engine::{Format, HAlign, NumericKind, Pos, Rect, Style, VAlign, col_name, date};
use crate::theme::on_paper;
use serde_json::{Value as Json, json};

pub(super) const NAME: &str = "pnam";
pub(super) const VALUE: &str = "NMCv";
/// All properties of something in one record.
pub(super) const ALL: &str = "pALL";
pub(super) const FORMAT: &str = "NMCT";
pub(super) const LOCKED: &str = "pLck";
pub(super) const CURRENT: &str = "TbCc";
pub(super) const SELECTION: &str = "NMTs";
/// Lists and text have it, as everywhere in AppleScript.
pub(super) const LENGTH: &str = "leng";
/// How cells look, as far as the dictionary has words for it.
pub(super) const LOOKS: [&str; 7] = [FORMAT, "texA", "txVA", "wrap", "NMfs", "texC", "ceBC"];

/// The properties of a class, besides its class.
fn words(of: Thing) -> Vec<&'static str> {
    let own: &[&str] = match of {
        Thing::App => &[NAME, "vers", "pisf", CURRENT],
        Thing::Canvas(_) | Thing::Script(_) => &[NAME, "ID  "],
        Thing::Table(..) => &[
            NAME, "ID  ", "sipt", LOCKED, "NmTr", "NmTc", "NmHr", "NmHC", "NmFr", "NmFH", "NmFC",
            "NMTf", "NMTc", SELECTION,
        ],
        Thing::Cells(_, _, Kind::Range, _) => &[NAME],
        Thing::Cells(_, _, Kind::Row, _) => &[NAME, "NMad", "sith"],
        Thing::Cells(_, _, Kind::Column, _) => &[NAME, "NMad", "sitw"],
        Thing::Cells(_, _, Kind::Cell, _) => &[NAME, VALUE, "NMfv", "NMCf", "NMCo", "NMRw"],
    };
    let looks = matches!(of, Thing::Cells(..)).then_some(LOOKS);
    own.iter()
        .copied()
        .chain(looks.into_iter().flatten())
        .collect()
}

/// Whether something has this property. Rows and columns are parts as well, and count as those.
pub(super) fn has(of: Thing, word: &str) -> bool {
    noun(word) == OTHER && words(of).contains(&word)
}

impl Finder<'_> {
    pub(super) fn property(&self, of: Thing, word: &str) -> Result<Found> {
        let data = |value: Json| Ok(Found::Data(value));
        match word {
            "pcls" => return data(json!({"type": of.class()})),
            ALL => {
                let mut all = json!({"pcls": {"type": of.class()}});
                for word in words(of) {
                    all[word] = self.told(&self.property(of, word)?);
                }
                return data(json!({"reco": all}));
            }
            _ => {}
        }
        match of {
            Thing::App => match word {
                NAME => data(json!("Tables Canvas")),
                "vers" => data(json!(env!("CARGO_PKG_VERSION"))),
                "pisf" => data(json!((self.s.in_front)())),
                CURRENT => Ok(Found::Thing(Thing::Canvas(self.s.current))),
                _ => unknown(of),
            },
            Thing::Canvas(p) => match word {
                NAME => data(json!(self.s.projects[p].name)),
                "ID  " => data(json!(self.s.projects[p].id)),
                _ => unknown(of),
            },
            Thing::Script(k) => match word {
                NAME => data(json!(self.s.scripts.saved[k].name)),
                "ID  " => data(json!(self.s.scripts.saved[k].id)),
                _ => unknown(of),
            },
            Thing::Table(p, i) => self.table_property(p, i, word),
            Thing::Cells(p, i, kind, r) => self.cells_property(p, i, kind, r, word),
        }
    }

    fn table_property(&self, p: usize, i: usize, word: &str) -> Result<Found> {
        let (project, t) = (&self.s.projects[p], self.table(p, i));
        let cells = |r| Found::Thing(Thing::Cells(p, i, Kind::Range, r));
        let count = |on: bool| json!(u8::from(on));
        Ok(Found::Data(match word {
            NAME => json!(t.name),
            "ID  " => json!(t.id),
            "sipt" => return Ok(Found::Thing(Thing::Canvas(p))),
            LOCKED => json!(t.locked),
            "NmTr" => json!(t.rows),
            "NmTc" => json!(t.cols),
            "NmHr" => count(t.sheet.header),
            "NmHC" => count(t.header_col),
            "NmFr" => count(t.is_footer(t.rows - 1)),
            "NmFH" => json!(t.freeze_row),
            "NmFC" => json!(t.freeze_col),
            "NMTf" => json!(t.filter.is_some()),
            "NMTc" => return Ok(cells(agent::all(t))),
            SELECTION if project.cells_selected() && project.active.0 == i => {
                return Ok(cells(project.structure_range()));
            }
            SELECTION => values::missing(),
            _ => return unknown(Thing::Table(p, i)),
        }))
    }

    fn cells_property(&self, p: usize, i: usize, kind: Kind, r: Rect, word: &str) -> Result<Found> {
        let (project, t, at) = (&self.s.projects[p], self.table(p, i), r.min);
        let line =
            |kind, a: Pos, b: Pos| Ok(Found::Thing(Thing::Cells(p, i, kind, Rect::new(a, b))));
        let value = match (kind, word) {
            (Kind::Row, NAME) => json!((at.row + 1).to_string()),
            (Kind::Column, NAME) => json!(col_name(at.col)),
            (_, NAME) => json!(r.to_string()),
            (Kind::Row, "NMad") => json!(at.row + 1),
            (Kind::Column, "NMad") => json!(at.col + 1),
            (Kind::Row, "sith") => json!(t.height(at.row)),
            (Kind::Column, "sitw") => json!(t.sheet.width(at.col)),
            (Kind::Cell, VALUE) => {
                values::told(&project.results.value(i, at), project.results.format(i, at))
            }
            (Kind::Cell, "NMfv") => match project.results.display(i, at) {
                shown if shown.is_empty() => values::missing(),
                shown => json!(shown),
            },
            (Kind::Cell, "NMCf") => match t.sheet.cell(at) {
                Some(cell) if cell.is_formula() => json!(agent::entered(t, at)),
                _ => values::missing(),
            },
            (Kind::Cell, "NMCo") => {
                let end = Pos::new(at.col, t.rows - 1);
                return line(Kind::Column, Pos::new(at.col, 0), end);
            }
            (Kind::Cell, "NMRw") => {
                let end = Pos::new(t.cols - 1, at.row);
                return line(Kind::Row, Pos::new(0, at.row), end);
            }
            (_, word) if LOOKS.contains(&word) => {
                let mut looks = r.iter().map(|at| look(t.sheet.style(at), word));
                let first = looks.next().unwrap_or_else(values::missing);
                match looks.all(|look| look == first) {
                    true => first,
                    false => values::missing(),
                }
            }
            _ => return unknown(Thing::Cells(p, i, kind, r)),
        };
        Ok(Found::Data(value))
    }

    /// Numbers, text and the like only have a class here, and text has a length.
    pub(super) fn property_of_value(&self, value: &Json, word: &str) -> Result<Found> {
        let class = match value {
            Json::String(text) if word == LENGTH => {
                return Ok(Found::Data(json!(text.chars().count())));
            }
            _ if word != "pcls" => {
                return Err(Failure::missing("That is a value, and has no properties."));
            }
            Json::String(_) => "ctxt",
            Json::Bool(_) => "bool",
            Json::Number(n) if n.is_f64() => "doub",
            Json::Number(_) => "long",
            Json::Array(_) => "list",
            value if value.get("ldt ").is_some() => "ldt ",
            _ => "type",
        };
        Ok(Found::Data(json!({"type": class})))
    }
}

fn unknown<T>(of: Thing) -> Result<T> {
    let [_, more] = noun(of.class());
    let more = if of == Thing::App {
        "applications"
    } else {
        more
    };
    Err(Failure::missing(format!(
        "That isn’t a property of {more}."
    )))
}

/// One property of how a cell looks, or what cells without it have.
pub(super) fn look(style: Style, word: &str) -> Json {
    let color = |rgb: u32| {
        let [_, red, green, blue] = rgb.to_be_bytes();
        json!([red, green, blue].map(|c| u32::from(c) * 257))
    };
    match word {
        FORMAT => json!({"enum": format(style)}),
        "texA" => json!({"enum": match style.align {
            None => "aaut",
            Some(HAlign::Left) => "alft",
            Some(HAlign::Center) => "actr",
            Some(HAlign::Right) => "arit",
        }}),
        "txVA" => json!({"enum": match style.valign {
            Some(VAlign::Top) => "avtp",
            Some(VAlign::Bottom) => "avbt",
            Some(VAlign::Middle) | None => "actr",
        }}),
        "wrap" => json!(style.wrap),
        "NMfs" => json!(style.points()),
        "texC" => style
            .color
            .map_or_else(values::missing, |tint| color(on_paper(tint).1)),
        "ceBC" => style
            .fill
            .map_or_else(values::missing, |tint| color(on_paper(tint).0)),
        _ => values::missing(),
    }
}

/// What a script calls the format of a cell.
pub(super) fn format(style: Style) -> &'static str {
    let format = style.format;
    let own = match format {
        Format::Custom(own) => own.text(),
        _ => "",
    };
    match format.kind() {
        _ if style
            .control
            .is_some_and(|c| c.kind() == NumericKind::Slider) =>
        {
            "fcsl"
        }
        _ if style.control.is_some() => "fcst",
        _ if format.is_general() => "faut",
        _ if Numeral::of(format).is_some() => "fcns",
        _ if formats::fractional(format) => "ffra",
        _ if formats::scientific(format) => "fsci",
        _ if durations::of(format).is_some() || date::elapsed(own) => "fdur",
        Format::Auto => "faut",
        Format::Currency => "fcur",
        Format::Percent => "fper",
        Format::Date => "fdtm",
        Format::Text => "ctxt",
        Format::Checkbox => "fcch",
        Format::Rating => "frat",
        Format::Menu(_) => "fcpp",
        Format::Number | Format::Custom(_) => "nmbr",
    }
}
