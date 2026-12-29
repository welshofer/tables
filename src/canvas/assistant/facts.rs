//! Facts from outside on their way into a table. Each keeps the place it comes from, and whether that
//! place really says so.

use super::NAME;
use crate::canvas::{Canvas, agent};
use crate::engine::value::parse_literal;
use crate::engine::{Format, HAlign, Pos, Rect, Tint, Value, pattern::Pattern};
use rune::Tx;
use serde_json::{Value as Json, json};

/// What the values of a column are, so they look like it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) enum Kind {
    #[default]
    Text,
    Number,
    /// Such as years, which don't set off thousands.
    Plain,
    /// 12.5 for 12.5 %.
    Percent,
    /// As 2026-03-01.
    Date,
    /// With the sign of the currency.
    Money(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Fact {
    pub(super) value: Json,
    /// What someone should know about it.
    pub(super) note: Option<String>,
    pub(super) doubtful: bool,
}

impl From<Json> for Fact {
    fn from(value: Json) -> Self {
        Self {
            value,
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Found {
    /// The step in the conversation.
    pub(super) title: String,
    /// Without a name it is only an answer.
    pub(super) table: Option<String>,
    pub(super) canvas: Option<String>,
    pub(super) columns: Vec<(String, Kind)>,
    pub(super) rows: Vec<Vec<Fact>>,
    /// The page that each row comes from, if they don't all come from one place.
    pub(super) links: Vec<Option<String>>,
    /// One short line below the table. There is no room for more.
    pub(super) caption: String,
    /// Everything about where it comes from, as a note on the first heading.
    pub(super) about: String,
    /// What the model hears about it.
    pub(super) reply: Json,
}

/// How a value is entered. Text from outside must never become a formula, a date or a number.
fn entered(fact: &Fact, kind: &Kind) -> Json {
    match (&fact.value, kind) {
        (Json::Number(n), Kind::Percent) => json!(n.as_f64().unwrap_or_default() / 100.0),
        (Json::String(text), Kind::Date) if matches!(parse_literal(text), (Value::Num(_), _)) => {
            json!(text)
        }
        (Json::String(text), _) => {
            let plain = matches!(parse_literal(text).0, Value::Text(_))
                && !text.starts_with(['=', '+', '-', '@', '\'']);
            json!(if plain {
                text.clone()
            } else {
                format!("'{text}")
            })
        }
        (value, _) => value.clone(),
    }
}

/// The decimals that a column needs, up to a limit.
fn decimals(facts: impl Iterator<Item = f64>, most: u8) -> u8 {
    facts
        .map(|n| {
            let text = format!("{n}");
            text.split_once('.')
                .map_or(0, |(_, after)| after.len() as u8)
        })
        .max()
        .unwrap_or_default()
        .min(most)
}

/// The site of an address, as people say it.
pub(super) fn site(url: &str) -> &str {
    let host = url.split("://").nth(1).unwrap_or(url);
    let host = host.split(['/', '?', '#']).next().unwrap_or(host);
    host.strip_prefix("www.").unwrap_or(host)
}

fn link(url: &str) -> Json {
    let url = url.replace('"', "%22");
    json!(format!("=HYPERLINK(\"{url}\",\"{}\")", site(&url)))
}

impl Canvas {
    /// Makes a table of facts and says what the model has to know about it.
    pub(super) fn put_facts(&mut self, found: Found, tx: &mut Tx) -> Result<Json, String> {
        let Some(name) = &found.table else {
            return Ok(found.reply);
        };
        let p = agent::canvas(self, found.canvas.as_deref())?;
        let name = self.projects[p].free_name(name.trim());
        let linked = found.links.iter().any(Option::is_some);
        let mut head: Vec<_> = found.columns.iter().map(|(name, _)| json!(name)).collect();
        head.extend(linked.then(|| json!("Source")));
        let mut rows = vec![head];
        for (i, facts) in found.rows.iter().enumerate() {
            let kinds = found.columns.iter().map(|(_, kind)| kind);
            let mut row: Vec<_> = facts
                .iter()
                .zip(kinds)
                .map(|(f, k)| entered(f, k))
                .collect();
            if let Some(url) = found.links.get(i).and_then(Option::as_ref) {
                row.push(link(url));
            }
            rows.push(row);
        }
        let mut args = json!({"name": name, "rows": rows, "header_row": true});
        if let Some(canvas) = &found.canvas {
            args["canvas"] = json!(canvas);
        }
        agent::run(self, "create_table", args, NAME, tx)?;
        let project = &mut self.projects[p];
        let i = project.tables.len() - 1;
        let table = &mut project.tables[i];
        let heads = Rect::new(Pos::new(0, 0), Pos::new(table.cols - 1, 0));
        table.sheet.restyle(heads, |style| style.bold = true);
        if !found.about.is_empty() {
            table.sheet.set_note(Pos::new(0, 0), Some(&found.about));
        }
        for (c, (_, kind)) in found.columns.iter().enumerate() {
            if *kind != Kind::Text {
                let head = Rect::cell(Pos::new(c as u32, 0));
                table
                    .sheet
                    .restyle(head, |style| style.align = Some(HAlign::Right));
            }
            let column = Rect::new(
                Pos::new(c as u32, 1),
                Pos::new(c as u32, found.rows.len() as u32),
            );
            let numbers = || {
                found
                    .rows
                    .iter()
                    .filter_map(|row| row.get(c)?.value.as_f64())
            };
            let (format, most) = match kind {
                Kind::Number => (Format::Number, 4),
                Kind::Percent => (Format::Percent, 2),
                Kind::Money(sign) => {
                    let format = match sign.as_str() {
                        "$" | "" => Format::Currency,
                        sign => Format::Custom(Pattern::new(&format!("\"{sign}\"#,##0.00"))),
                    };
                    (format, 2)
                }
                Kind::Text | Kind::Plain | Kind::Date => continue,
            };
            let big = matches!(kind, Kind::Money(_)) && numbers().all(|n| n.abs() >= 1000.0);
            let places = decimals(numbers(), if big { 0 } else { most });
            table.sheet.restyle(column, |style| {
                (style.format, style.decimals) = (format, Some(places));
            });
        }
        for (r, facts) in found.rows.iter().enumerate() {
            for (c, fact) in facts.iter().enumerate() {
                let at = Pos::new(c as u32, r as u32 + 1);
                if let Some(note) = &fact.note {
                    table.sheet.set_note(at, Some(note));
                }
                if fact.doubtful {
                    let color = |style: &mut crate::engine::Style| style.color = Some(Tint::Orange);
                    table.sheet.restyle(Rect::cell(at), color);
                }
            }
        }
        table.show_caption = !found.caption.is_empty();
        table.caption = found.caption;
        let id = table.id;
        project.recalculate();
        for col in 0..self.projects[p].tables[i].cols {
            let width = self.projects[p].fitted_width(i, col).clamp(60.0, 320.0);
            self.projects[p].tables[i].sheet.set_width(col, width);
        }
        self.changed();
        self.record();
        self.history.name_agent(NAME);
        tx.instant();
        let mut reply = found.reply;
        (reply["table"], reply["id"]) = (json!(name), json!(id));
        Ok(reply)
    }
}
