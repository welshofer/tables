//! What a local agent can do with the canvases. The names, ids and addresses it uses are the ones
//! people see, and every answer says enough to go on without guessing.

use super::{Canvas, Table, calc, names, persistence};
use crate::engine::{Format, Pos, Rect, Style, Value, col_name, date, parse};
use crate::mcp::{self, tool};
use rune::Tx;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Map, Value as Json, json};

/// The most cells one read returns.
const READ_LIMIT: u32 = 5_000;

type Reply = Result<Json, String>;

pub(crate) static SERVICE: mcp::Service = mcp::Service {
    name: "tables-canvas",
    title: "Tables Canvas",
    instructions,
    tools,
    socket: persistence::socket,
    open: &["--canvas", mcp::BEHIND],
    // The single-table editor may be open from the same bundle.
    beside: true,
    credits: true,
};

fn instructions() -> String {
    let names: Vec<&str> = calc::functions().map(|f| f.name).collect();
    format!(
        "Tables Canvas is a spreadsheet app on this computer. Each canvas shows several tables side \
         by side, with charts and text between them, as Apple Numbers does. Start with \
         list_canvases. Cells are named as in Excel: B2, A1:C9, A:A. A formula reads another table \
         on the same canvas as Revenue::B2 or 'Net sales'::B2:B9. For now you can read, but not \
         change anything. Functions: {}.",
        names.join(", ")
    )
}

fn tools() -> Vec<Json> {
    let table = json!({
        "type": "string",
        "description": "The table's id from list_canvases, or its name if it is on the open canvas \
            or no other table has it.",
    });
    vec![
        tool(
            "list_canvases",
            "List every canvas with its tables: ids, names and sizes, and which canvas is open.",
            true,
            &[],
            json!({}),
        ),
        tool(
            "read_table",
            "Read a table's cells. `rows` holds what each cell shows. `inputs` holds what was \
             entered, such as the formula, for cells where that differs.",
            true,
            &["table"],
            json!({
                "table": table,
                "range": {"type": "string", "description": "Such as A1:D20. Default: every cell in use."},
                "plain": {"type": "boolean", "description": "Return numbers, true or false, null for \
                    empty cells, and dates such as 2026-03-01 instead of the text that shows. \
                    Default: false."},
                "styles": {"type": "boolean", "description": "Also return formatting. Default: false."},
            }),
        ),
    ]
}

/// Runs one tool.
pub(super) fn call(s: &mut Canvas, tool: &str, args: Json, _: Option<&str>, _: &mut Tx) -> Reply {
    match tool {
        "list_canvases" => {
            from::<Nothing>(args)?;
            Ok(list(s))
        }
        "read_table" => read(s, from(args)?),
        _ => Err(format!("There is no tool named {tool}.")),
    }
}

fn from<T: DeserializeOwned>(args: Json) -> Result<T, String> {
    serde_json::from_value(args).map_err(|e| e.to_string())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Nothing {}

/// A table by its id, or by its name: on the open canvas first, and then on all the others.
fn find(s: &Canvas, table: &str) -> Result<(usize, usize), String> {
    let mut named = vec![];
    for (p, project) in s.projects.iter().enumerate() {
        for (i, t) in project.tables.iter().enumerate() {
            if t.id.to_string() == table {
                return Ok((p, i));
            }
            if names::same(&t.name, table.trim()) {
                named.push((p, i));
            }
        }
    }
    let open = named.iter().find(|(p, _)| *p == s.current);
    match (open, &named[..]) {
        (Some(found), _) | (None, [found]) => Ok(*found),
        (None, []) => Err(format!(
            "There is no table {table:?}. Call list_canvases for names and ids."
        )),
        _ => Err(format!(
            "Several canvases have a table named {table:?}. Use its id from list_canvases."
        )),
    }
}

/// All cells of a table, also the empty ones.
fn all(t: &Table) -> Rect {
    Rect::new(Pos::new(0, 0), Pos::new(t.cols - 1, t.rows - 1))
}

/// The cells from A1 to the last one in use.
fn used(t: &Table) -> Option<Rect> {
    let (cols, rows) = t.sheet.used();
    let last = Pos::new(cols.min(t.cols), rows.min(t.rows));
    (last.col > 0 && last.row > 0)
        .then(|| Rect::new(Pos::new(0, 0), Pos::new(last.col - 1, last.row - 1)))
}

/// The part of a range that is in the table.
fn within(t: &Table, range: &str) -> Result<Rect, String> {
    let r = parse::address(range.trim())
        .ok_or_else(|| format!("{range:?} isn’t a range. Write one like B2 or A1:D20."))?
        .rect();
    let all = all(t);
    if !all.contains(r.min) {
        return Err(format!("{} only has the cells {all}.", t.name));
    }
    let max = Pos::new(r.max.col.min(all.max.col), r.max.row.min(all.max.row));
    Ok(Rect::new(r.min, max))
}

fn list(s: &Canvas) -> Json {
    let canvases = s.projects.iter().enumerate().map(|(p, project)| {
        let tables = project.tables.iter().map(|t| {
            json!({
                "id": t.id,
                "name": t.name,
                "size": all(t).to_string(),
                "used": used(t).map(|r| r.to_string()),
            })
        });
        json!({
            "id": project.id,
            "name": project.name,
            "open": p == s.current,
            "tables": tables.collect::<Vec<_>>(),
        })
    });
    json!({"canvases": canvases.collect::<Vec<_>>()})
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Read {
    table: String,
    range: Option<String>,
    #[serde(default)]
    plain: bool,
    #[serde(default)]
    styles: bool,
}

/// A date as programs write it, with the time if it has one. A length of time is in hours, as in
/// `26:05:00`.
fn iso(serial: f64, format: Format) -> Option<String> {
    let shown = match format {
        Format::Custom(own) => own.text(),
        _ => "",
    };
    if date::elapsed(shown) {
        return date::pattern(serial, "[h]:mm:ss");
    }
    let (day, time) = (serial.floor(), "hh:mm:ss");
    match (day == 0.0, serial == day) {
        (true, whole) if !whole || date::hours_only(shown) => date::pattern(serial, time),
        (_, true) => date::pattern(serial, "yyyy-mm-dd"),
        _ => {
            let day = date::pattern(serial, "yyyy-mm-dd")?;
            Some(format!("{day}T{}", date::pattern(serial, time)?))
        }
    }
}

/// Whole numbers without a point.
fn number(n: f64) -> Json {
    match n.fract() == 0.0 && n.abs() < 1e15 {
        true => json!(n as i64),
        false => json!(n),
    }
}

fn plain(value: &Value, format: Format) -> Json {
    match value {
        Value::Empty => Json::Null,
        Value::Bool(on) => json!(on),
        Value::Num(n) if format.kind() == Format::Date => {
            iso(*n, format).map_or(json!(n), Json::from)
        }
        Value::Num(n) => number(*n),
        Value::Spark(ns) => ns.iter().map(|n| number(*n)).collect(),
        Value::Text(text) => json!(&**text),
        Value::Err(e) => json!(e.text()),
    }
}

fn read(s: &Canvas, a: Read) -> Reply {
    let (p, i) = find(s, &a.table)?;
    let (project, t) = (&s.projects[p], &s.projects[p].tables[i]);
    let mut out = json!({
        "id": t.id,
        "name": t.name,
        "canvas": project.name,
        "size": all(t).to_string(),
        "used": used(t).map(|r| r.to_string()),
        "header_row": t.sheet.header,
        "header_column": t.header_col,
        "footer_row": t.footer,
    });
    let asked = a.range.as_deref().map(|range| within(t, range));
    let Some(mut r) = asked.transpose()?.or_else(|| used(t)) else {
        out["rows"] = json!([]);
        return Ok(out);
    };
    let last = r.max.row;
    r.max.row = last.min(r.min.row + (READ_LIMIT / r.cols()).max(1) - 1);
    let (mut inputs, mut styles, mut notes) = (Map::new(), Map::new(), Map::new());
    let mut rows = vec![];
    for row in r.min.row..=r.max.row {
        let mut cells = vec![];
        for col in r.min.col..=r.max.col {
            let at = Pos::new(col, row);
            let (shown, input) = (project.results.display(i, at), t.sheet.input(at));
            if input != shown {
                inputs.insert(at.to_string(), json!(input));
            }
            if a.styles && t.sheet.style(at) != Style::default() {
                styles.insert(at.to_string(), json!(t.sheet.style(at)));
            }
            if let Some(note) = t.sheet.note(at) {
                notes.insert(at.to_string(), json!(note));
            }
            cells.push(match a.plain {
                true => plain(&project.results.value(i, at), project.results.format(i, at)),
                false => json!(shown),
            });
        }
        rows.push(cells);
    }
    out["range"] = json!(r.to_string());
    out["rows"] = json!(rows);
    out["inputs"] = Json::Object(inputs);
    if a.styles {
        out["styles"] = Json::Object(styles);
    }
    if !notes.is_empty() {
        out["notes"] = Json::Object(notes);
    }
    // Hidden by someone, or by a filter.
    let hidden: Vec<_> = (r.min.row..=r.max.row)
        .filter(|row| !t.row_visible(*row))
        .collect();
    if !hidden.is_empty() {
        out["hidden_rows"] = json!(hidden.iter().map(|row| row + 1).collect::<Vec<_>>());
    }
    let hidden: Vec<_> = (r.min.col..=r.max.col)
        .filter(|col| !t.col_visible(*col))
        .collect();
    if !hidden.is_empty() {
        out["hidden_columns"] = json!(hidden.into_iter().map(col_name).collect::<Vec<_>>());
    }
    if r.max.row < last {
        let rest = Rect::new(
            Pos::new(r.min.col, r.max.row + 1),
            Pos::new(r.max.col, last),
        );
        out["more"] = json!(format!("Read {rest} for the rest."));
    }
    Ok(out)
}
