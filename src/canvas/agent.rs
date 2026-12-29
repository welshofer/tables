//! What a local agent can do with the canvases. The names, ids and addresses it uses are the ones
//! people see, and every answer says enough to go on without guessing. Each call that changes
//! something is one step to undo.

#[path = "agent_arguments.rs"]
mod arguments;
#[path = "agent_batch.rs"]
mod batch;
#[path = "agent_canvases.rs"]
mod canvases;
#[path = "agent_charts.rs"]
mod chart_tools;
#[path = "agent_formats.rs"]
mod formatting;
#[path = "agent_help.rs"]
mod help;
#[path = "agent_inspect.rs"]
mod inspect;
#[path = "agent_merges.rs"]
mod merging;
#[path = "agent_objects.rs"]
mod objects;
#[path = "agent_organize.rs"]
mod organize;
#[path = "agent_plots.rs"]
mod plot_tools;
#[path = "agent_protocol.rs"]
mod protocol;
#[path = "agent_structure.rs"]
mod structural;
#[path = "agent_table_format.rs"]
mod table_format;
#[path = "agent_text.rs"]
mod text_tools;

#[cfg(target_os = "macos")]
pub(super) use formatting::cleared;
#[cfg(target_os = "macos")]
pub(super) use structural::delete as delete_lines;

use super::filters::Keep;
use super::layout::{MAX_TABLE_COLS, MAX_TABLE_ROWS};
use super::pivot::{Every, Group, How, Layout, Measure, Order, Pivot, ShowAs, Source, Top};
use super::{Canvas, Project, Table, calc, count, names, persistence};
use crate::engine::curve::Math;
use crate::engine::pattern::Pattern;
use crate::engine::refs::col_index;
use crate::engine::sheet::DEFAULT_COL_WIDTH;
use crate::engine::value::{editable, parse_literal};
use crate::engine::{Format, Pos, Rect, Sheet, Style, Value, col_name, date, parse};
use crate::mcp::{self, tool};
use rune::Tx;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Map, Value as Json, json};
use std::borrow::Cow;
#[cfg(target_os = "macos")]
#[path = "agent_scripts.rs"]
mod script_tools;
use std::collections::BTreeMap;
#[cfg(target_os = "macos")]
use std::collections::BTreeSet;

/// The most cells one read returns.
const READ_LIMIT: u32 = 5_000;
/// The most results or errors one edit reports.
const REPORT_LIMIT: usize = 100;
const BUSY: &str = "The person is in the middle of something in Tables. Try again in a moment.";
const TYPING: &str = "The person is typing in ";
/// The columns of a new table are as wide as their contents, up to this.
const WIDE: f32 = 320.0;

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
         by side, with charts, text and images between them, as Apple Numbers does. Start with \
         list_canvases. Cells are named as in Excel: B2, A1:C9, A:A. A formula reads another table \
         on the same canvas as Revenue::B2 or 'Net sales'::B2:B9. Use formulas for anything \
         computed, so the tables stay live. A table's name shows above its cells, so leave it out \
         of them. Edits appear in the window at once, and the person can undo each call with \
         Command-Z. Functions: {}.",
        names.join(", ")
    )
}

fn tools() -> Vec<Json> {
    tools_for(&super::agent_settings::Settings::default())
}

pub(super) fn tools_for(settings: &super::agent_settings::Settings) -> Vec<Json> {
    let access = settings
        .access()
        .unwrap_or(super::agent_settings::Access::Off);
    all_tools()
        .into_iter()
        .filter(|tool| access.allows(tool))
        .collect()
}

fn all_tools() -> Vec<Json> {
    let table = json!({
        "type": "string",
        "description": "The table's id from list_canvases, or its name if it is on the open canvas \
            or no other table has it.",
    });
    let groups = json!({
        "type": "array",
        "description": "Columns to group by, by heading or letter. Use column:B if a heading conflicts with a letter. Use names for unique values, or objects to group dates or number ranges.",
        "items": {"oneOf": [
            {"type": "string"},
            {"type": "object", "properties": {
                "column": {"type": "string"},
                "every": {"oneOf": [
                    {"enum": ["unique", "day", "week", "month", "quarter", "year", "weekday", "month_of_year", "quarter_of_year", "hour"]},
                    {"type": "number", "exclusiveMinimum": 0}
                ]},
                "sort": {"type":"object","properties":{"value":{"type":"integer","minimum":0},"descending":{"type":"boolean"}},
                    "description":"By name unless value is a zero-based position in values. Default: ascending."},
                "top": {"type":"object","properties":{"value":{"type":"integer","minimum":0},"count":{"type":"integer","minimum":1},
                    "bottom":{"type":"boolean"},"other":{"type":"boolean"}},
                    "required":["count"],"description":"Keep count groups by a zero-based position in values (default 0). Default: top, without the rest. other:true gives a clear refusal; combining Other is not available yet."},
                "subtotals": {"type":"boolean","description":"A row or column such as “West Total” for each group of this column. It needs another column to group by after it. Default: false."}
            }, "required": ["column"], "additionalProperties": false}
        ]}
    });
    let rows = json!({
        "type": "array",
        "items": {"type": "array", "items": {"type": ["string", "number", "boolean", "null"]}},
        "description": "Rows of cells, entered as if typed. \"=SUM(B2:B9)\" is a formula; \"$1,200\", \
            \"12%\" and \"2026-03-01\" also set the cell's format. Start text with ' to keep it as \
            text. A JSON number is the value itself: 0.12 is 12% where a cell shows percentages. \
            null leaves a cell as it is and \"\" empties it.",
    });
    let mut tools = vec![
        tool(
            "list_canvases",
            "List every canvas with its tables: ids, names and sizes, and which canvas is open. \
             Its objects are charts, text boxes and images. An image has the description that the \
             person gave it, and its position and size in points.",
            true,
            &[],
            json!({}),
        ),
        tool(
            "read_table",
            "Read a table's cells. `rows` holds what each cell shows. `inputs` holds what was \
             entered, such as the formula, for cells where that differs. With a header row, \
             headings names the whole table and range_headings names the returned columns. \
             `merged` lists cells that are one; what they hold is in the first of them. If rows \
             are grouped, categories has the columns they are grouped by, and the groups with their \
             rows and summaries. hidden_rows includes those of collapsed groups.",
            true,
            &["table"],
            json!({
                "table": table,
                "range": {"type": "string", "description": "Such as A1:D20. Default: every cell in use."},
                "plain": {"type": "boolean", "description": "Return numbers, true or false, null for \
                    empty cells, and dates such as 2026-03-01 instead of the text that shows. \
                    Default: false."},
                "styles": {"type": "boolean", "description": "Also return formatting. Default: false."},
                "all": {"type": "boolean", "description": "Return everything at once, for programs. \
                    Default: false, which returns 5,000 cells at most and says how to go on."},
                "exact": {"type": "boolean", "description": "Return in rows what write_cells takes \
                    with exact, to give other cells the same numbers, text and formulas. Not \
                    together with plain. Default: false."},
            }),
        ),
        tool(
            "summarize_table",
            "Group the rows of a table by what is in some of its columns, and sum up others for each \
             group, as a pivot table does. Nothing changes. A row with totals at the end of the table \
             isn’t counted again, and the answer says which one that is. In rows (or by) and columns, \
             use names for unique values or {\"column\":\"Date\",\"every\":\"month\"} for date groups. \
             Every can be day, week, month, quarter, year, weekday, hour, month_of_year or \
             quarter_of_year (all years together), or a positive number for ranges. Weeks start on \
             Sunday; range borders belong to the higher group.",
            true,
            &["table"],
            json!({
                "table": table,
                "rows": groups,
                "by": groups,
                "columns": groups,
                "calculated": {"type":"array","items":{"type":"string"},"description":"Named arithmetic using aggregates and earlier calculations, such as Profit = Sales - Costs."},
                "filter": {"type":"object","description":"Map column names to {\"Without\":[\"name\"]} to exclude values (new values count), {\"Values\":[\"name\"]} to include only these, or {\"Rule\":[\"More\",[\"10\"]]} for a numeric rule; Less also accepts dates."},
                "layout": {"type":"object","properties":{
                    "grand_totals":{"type":"array","items":{"type":"boolean"},"minItems":2,"maxItems":2,
                        "description":"Row totals at the right, then column totals at the bottom. Default: both."},
                    "repeat_names":{"type":"boolean"},"zero":{"type":"boolean"}},
                    "description":"Default: names once, empty values blank."},
                "values": {
                    "type": "array",
                    "description": "What to work out for each group.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "column": {"type": "string"},
                            "how": {"enum": How::ALL},
                            "show_as": {"enum": ShowAs::ALL, "description": "Default: values. Running totals, differences and ranks use the innermost row field, or columns when there are no rows. Zero denominators give blank cells."},
                        },
                        "required": ["column", "how"],
                        "additionalProperties": false,
                    },
                },
                "plain": {"type": "boolean", "description": "Plain numbers and ISO dates instead of formatted text. Default: false."},
            }),
        ),
        tool(
            "evaluate_function",
            "Work out a function of x for several values of x. Write it as in math: 2x² sin x, \
             e^(-x), |x - 1|, log2(x), sqrt(x). A power comes first, so -x^2 is negative, 1/2x is \
             half of x, 2e-3 is 0.002, and angles are in radians. Give the values of x, or from, to \
             and count for evenly spaced ones. \
             Nothing changes. Returns pairs of x and y, with null where the function has no value.",
            true,
            &["function"],
            json!({
                "function": {"type": "string"},
                "x": {"type": "array", "items": {"type": "number"}},
                "from": {"type": "number"},
                "to": {"type": "number"},
                "count": {"type": "integer", "description": "How many values from the first to the last, 2 to 1000. Default: 21."},
            }),
        ),
        tool(
            "write_cells",
            "Write a block of cells. Cells beyond the last row or column make the table larger. Returns where it wrote, what the formulas there come \
             to, and the errors now on the canvas, up to 100 of each and how many more there are. \
             If the table has categories, rows go to their groups then. moved_rows says from where \
             to where, for each row of the table that moved, and rows_stay why some can’t.",
            false,
            &["table", "start", "rows"],
            json!({
                "table": table,
                "start": {"type": "string", "description": "The block's top left cell, such as B2."},
                "rows": rows,
                "exact": {"type": "boolean", "description": "The rows are what read_table returned \
                    with exact, and mean the same here: 7 isn’t 7% where percentages show, and text \
                    stays text. Default: false."},
            }),
        ),
        tool(
            "add_rows",
            "Add rows at the end of a table: below the last filled one, and above a footer, whose \
             totals then cover them as well. New rows take over the look and the formulas that the \
             rows above share. Leave these cells out, or write \"\" to keep one empty. Returns the \
             same as write_cells.",
            false,
            &["table", "rows"],
            json!({"table": table, "rows": rows}),
        ),
        tool(
            "create_table",
            "Add a table to a canvas, in the nearest free place. Its columns are as wide as their \
             contents need.",
            false,
            &["name"],
            json!({
                "name": {"type": "string", "description": "Unlike the other tables of the canvas, as formulas use it."},
                "canvas": {"type": "string", "description": "A canvas's id or name. Default: the open one."},
                "rows": rows,
                "header_row": {"type": "boolean", "description": "The first row names the columns. Uses Settings when omitted."},
                "header_column": {"type": "boolean", "description": "The first column names the rows. Default: false."},
                "footer_row": {"type": "boolean", "description": "The last row holds totals. Default: false."},
            }),
        ),
    ];
    tools.push(formatting::tool());
    tools.push(merging::tool());
    tools.push(table_format::tool());
    tools.extend(chart_tools::tools());
    tools.push(plot_tools::tool());
    tools.extend(text_tools::tools());
    tools.extend(objects::tools());
    tools.extend(structural::tools());
    tools.extend(organize::tools());
    #[cfg(target_os = "macos")]
    tools.extend(script_tools::tools());
    tools.extend(inspect::tools());
    tools.push(help::tool());
    tools.push(batch::tool());
    tools.extend(canvases::tools());
    #[cfg(target_os = "macos")]
    tools.push(super::agent_picture::tool());
    protocol::describe(tools)
}

/// The tools that the assistant in the app has as well. Scripts could reach beyond the canvases.
#[cfg(target_os = "macos")]
pub(super) fn own_tools() -> Vec<Json> {
    let script = |t: &Json| {
        t["name"]
            .as_str()
            .is_some_and(|name| name.contains("script"))
    };
    let mut tools: Vec<_> = all_tools().into_iter().filter(|t| !script(t)).collect();
    for tool in &mut tools {
        for field in tool["inputSchema"]["properties"]
            .as_object_mut()
            .into_iter()
            .flat_map(|f| f.values_mut())
        {
            // A list of all shades would be paid for with every request. The app names the nearest
            // ones when there is no such color.
            if field["enum"].as_array().is_some_and(|all| all.len() > 60) {
                let about = field["description"].as_str().unwrap_or_default();
                let about = format!(
                    "{about} Such as Red, Orange, Yellow, Green, Teal, Blue, Purple, Pink, Gray, Black or White."
                );
                *field = json!({"type": ["string", "null"], "description": about});
            }
        }
    }
    tools
}

/// Whether a tool only failed because someone is in the middle of something.
#[cfg(target_os = "macos")]
pub(super) fn in_use(why: &str) -> bool {
    why == BUSY || why.starts_with(TYPING)
}

/// Runs one tool for an agent, if this Mac lets it.
pub(super) fn call(
    s: &mut Canvas,
    tool: &str,
    args: Json,
    client: Option<&str>,
    tx: &mut Tx,
) -> Reply {
    let spec = spec(tool)?;
    s.agents.check(&spec)?;
    let reads = spec["annotations"]["readOnlyHint"] == true;
    if client != Some(super::cli::CLIENT) || tool.contains("script") {
        // An agent hears where rows went, and a script in the app keeps them in place by itself.
        s.release_rows(false, tx);
    } else if !reads {
        // What someone does next in Terminal can be about the same row.
        s.hold_rows(tx);
    }
    perform(s, &spec, args, client, tx)
}

fn spec(tool: &str) -> Reply {
    let spec = all_tools().into_iter().find(|t| t["name"] == tool);
    spec.ok_or_else(|| format!("There is no tool named {tool}."))
}

/// Runs one tool for someone else than an agent, whom this Mac let in already.
#[cfg(target_os = "macos")]
pub(super) fn run(s: &mut Canvas, tool: &str, args: Json, who: &str, tx: &mut Tx) -> Reply {
    perform(s, &spec(tool)?, args, Some(who), tx)
}

fn perform(s: &mut Canvas, spec: &Json, args: Json, client: Option<&str>, tx: &mut Tx) -> Reply {
    let tool = spec["name"].as_str().expect("tool name");
    let fields = spec["inputSchema"]["properties"]
        .as_object()
        .expect("tool fields");
    let args = arguments::spelled(args, fields);
    for (key, value) in args
        .as_object()
        .ok_or("Give the arguments as a JSON object.")?
    {
        let field = fields.get(key).ok_or_else(|| {
            format!(
                "Unknown field “{key}”. Choose from {}.",
                fields.keys().cloned().collect::<Vec<_>>().join(", ")
            )
        })?;
        if field["type"] == "boolean" && !value.is_boolean() {
            return Err(format!("Use true or false for {key}."));
        }
        if let Some(choices) = field["enum"].as_array()
            && !choices.contains(value)
        {
            if matches!(key.as_str(), "color" | "fill")
                && let Some(name) = value.as_str()
            {
                return Err(arguments::color(name, key, choices));
            }
            return Err(format!(
                "For {key}, choose {}.",
                choices
                    .iter()
                    .map(Json::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if let Some(n) = value.as_f64()
            && (field["minimum"].as_f64().is_some_and(|min| n < min)
                || field["maximum"].as_f64().is_some_and(|max| n > max))
        {
            return Err(format!(
                "For {key}, use {} to {}.",
                field["minimum"], field["maximum"]
            ));
        }
    }
    if tool == "summarize_table" {
        arguments::pivot(&args, &spec["inputSchema"])?;
    }
    if tool != "evaluate_function" {
        for p in &mut s.projects {
            if tool != "list_canvases" || !p.charts.is_empty() {
                p.ensure_calculated();
            }
        }
    }
    let who = spoken(client);
    if matches!(
        tool,
        "write_cells"
            | "add_rows"
            | "format_cells"
            | "merge_cells"
            | "format_table"
            | "edit_rows"
            | "edit_columns"
            | "sort_table"
            | "filter_table"
            | "group_table"
    ) && let Some(table) = args["table"].as_str()
    {
        let (p, i) = find(s, table)?;
        if s.projects[p].tables[i].locked {
            return Err(super::locks::LOCKED.into());
        }
    }
    let before = s.history.serial;
    let target = super::agent_changes::target(s, tool, &args);
    let pivots = super::agent_changes::edited_pivots(s, &args);
    let reply = match tool {
        #[cfg(target_os = "macos")]
        "show_canvas" => super::agent_picture::show(s, from(args)?, tx),
        #[cfg(target_os = "macos")]
        "list_scripts" | "run_script" | "run_script_source" | "read_script_output"
        | "stop_script" | "resolve_script" => {
            let reply = script_tools::call(s, tool, args, tx);
            if tool == "run_script" && reply.is_ok() {
                s.scripts.agent_client = Some(who.clone());
            }
            reply
        }
        "list_canvases" => {
            from::<Nothing>(args)?;
            Ok(list(s))
        }
        "read_table" => read(s, from(args)?),
        "summarize_table" if args.get("rows").is_some() && args.get("by").is_some() => {
            Err("Use either “rows” or “by”, not both.".into())
        }
        "summarize_table" => summarize(s, from(args)?),
        "evaluate_function" => evaluate(from(args)?),
        "write_cells" => write(s, from(args)?, &who, tx),
        "add_rows" => append(s, from(args)?, &who, tx),
        "create_table" => create(s, from(args)?, &who, tx),
        "format_cells" => formatting::cells(s, from(args)?, &who, tx),
        "merge_cells" => merging::call(s, from(args)?, &who, tx),
        "format_table" => table_format::apply(s, from(args)?, &who, tx),
        "create_chart" | "change_chart" => chart_tools::call(s, tool, from(args)?, &who, tx),
        "create_plot" => plot_tools::create(s, from(args)?, &who, tx),
        "create_text" | "change_text" => text_tools::call(s, tool, from(args)?, &who, tx),
        "arrange_objects" | "create_shape" | "change_object" | "delete_objects" => {
            objects::call(s, tool, from(args)?, &who, tx)
        }
        "app_help" => help::find(from(args)?),
        "edit_rows" | "edit_columns" => structural::call(s, tool, from(args)?, &who, tx),
        "sort_table" => organize::sort(s, from(args)?, &who, tx),
        "filter_table" => organize::filter(s, from(args)?, &who, tx),
        "group_table" => organize::group(s, from(args)?, &who, tx),
        "check_formula" => inspect::check(s, from(args)?),
        "find_cells" => inspect::search(s, from(args)?),
        "describe_functions" => inspect::describe(from(args)?),
        "edit" => batch::run(s, from(args)?, &who, tx),
        "create_canvas" | "open_canvas" | "rename_canvas" | "duplicate_canvas"
        | "delete_canvas" => canvases::call(s, tool, from(args)?, &who, tx),
        _ => Err(format!("There is no tool named {tool}.")),
    };
    if let Ok(value) = &reply
        && !s.agent_staging
        && s.history.serial != before
    {
        super::agent_changes::changed(s, tool, &who, target, value, &pivots, tx);
    }
    reply
}

fn from<T: DeserializeOwned>(args: Json) -> Result<T, String> {
    serde_json::from_value(args).map_err(|e| e.to_string())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Nothing {}

/// How to speak of an agent: `claude-code` is Claude Code.
pub(super) fn spoken(client: Option<&str>) -> String {
    let name = client.unwrap_or_default().trim();
    let known = name.contains([' ', '.']) || name.chars().any(char::is_uppercase);
    let words = name.split(['-', '_']).filter(|word| !word.is_empty());
    let words = words.map(|word| {
        let mut rest = word.chars();
        let first = rest.next().into_iter().flat_map(char::to_uppercase);
        first.chain(rest.as_str().chars()).collect::<String>()
    });
    let name = match known {
        true => name.into(),
        false => words.collect::<Vec<_>>().join(" "),
    };
    match name.is_empty() {
        true => "An agent".into(),
        false => name.chars().take(40).collect(),
    }
}

/// Whether an agent may change a canvas now. It waits while someone is in the middle of something
/// there, so that what they type, drag or compare stays what they see.
pub(super) fn free(s: &Canvas, p: usize, tx: &Tx) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    if s.history.grouped() && !s.scripts.calling {
        return Err(
            "A script’s changes are still being made or reviewed. Try again when it is finished."
                .into(),
        );
    }
    #[cfg(target_os = "macos")]
    if s.projects[p].google.is_some() && s.google_in_use() {
        return Err("Google Sheets is open or being updated there. Try again in a moment.".into());
    }
    if s.initial_layout {
        return Err("Still opening. Try again in a moment.".into());
    }
    // Undo takes a whole gesture as one step, wherever else something happens meanwhile.
    if !s.settled() || s.pressing || s.pull.is_some() || s.panning {
        return Err(BUSY.into());
    }
    if p != s.current {
        return Ok(());
    }
    if s.editing.is_some() {
        let (i, at) = s.project().active;
        let name = &s.project().tables[i].name;
        return Err(format!(
            "{TYPING}{at} of “{name}”. Try again in a moment, or ask them to press \
             Return or Escape there."
        ));
    }
    #[cfg(target_os = "macos")]
    if s.scripts.calling && !s.panning && !s.pressing && s.pull.is_none() {
        return Ok(());
    }
    // A rule for the selected cells, say. What is found is looked up again, and what someone says to
    // the assistant isn't about to change anything.
    let apart = |key: &str| key.starts_with("find-") || key.starts_with("assistant-");
    let typing = s.is_typing() || (tx.text_focused() && !tx.focused().is_some_and(apart));
    match typing || s.busy() || s.panning || s.chart_data.is_some() {
        false => Ok(()),
        true => Err(BUSY.into()),
    }
}

/// A canvas by its id or name.
pub(super) fn canvas(s: &Canvas, name: Option<&str>) -> Result<usize, String> {
    let Some(name) = name else {
        return Ok(s.current);
    };
    let is = |id: &str| s.projects.iter().position(|p| p.id.to_string() == id);
    let named = |(_, p): &(usize, &Project)| names::same(&p.name, name.trim());
    let mut named = s.projects.iter().enumerate().filter(named).map(|(i, _)| i);
    match (is(name), named.next(), named.next()) {
        (Some(i), ..) | (None, Some(i), None) => Ok(i),
        (None, None, _) => Err(format!(
            "There is no canvas {name:?}. Call list_canvases for names and ids."
        )),
        _ => Err(format!("Several canvases are named {name:?}. Use an id.")),
    }
}

/// A table by its id, or by its name: on the open canvas first, and then on all the others.
pub(super) fn find(s: &Canvas, table: &str) -> Result<(usize, usize), String> {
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

/// A table whose cells an agent may change now.
fn open(s: &Canvas, table: &str, tx: &Tx) -> Result<(usize, usize), String> {
    let (p, i) = find(s, table)?;
    let project = &s.projects[p];
    if project.tables[i].pivot.is_some() {
        let source = project.pivot_source(i).map(|i| &project.tables[i].name);
        return Err(format!(
            "“{}” is a pivot table. Its cells follow the ones of {}, so change those.",
            project.tables[i].name,
            source.map_or("a table that is gone".into(), |name| format!("“{name}”"))
        ));
    }
    free(s, p, tx)?;
    Ok((p, i))
}

/// All cells of a table, also the empty ones.
pub(super) fn all(t: &Table) -> Rect {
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

pub(super) fn exact(t: &Table, range: &str) -> Result<Rect, String> {
    if let Some(r) = parse::address(range.trim()) {
        for corner in [r.start, r.end.unwrap_or(r.start)] {
            if corner.col.is_some_and(|a| a.at >= t.cols)
                || corner.row.is_some_and(|a| a.at >= t.rows)
            {
                return Err(format!("“{}” only has the cells {}.", t.name, all(t)));
            }
        }
    }
    within(t, range)
}

fn list(s: &Canvas) -> Json {
    let canvases = s.projects.iter().enumerate().map(|(p, project)| {
        let tables = project.tables.iter().enumerate().map(|(i, t)| {
            json!({
                "id": t.id,
                "name": t.name,
                "locked": t.locked,
                "size": all(t).to_string(),
                "used": used(t).map(|r| r.to_string()),
                "pivot_of": project.pivot_source(i).map(|i| &project.tables[i].name),
                "frame": objects::describe(project, super::layers::Layer::Table(t.id)),
            })
        });
        json!({
            "id": project.id,
            "name": project.name,
            "open": p == s.current,
            "google": project.google.is_some(),
            "charts": (0..project.charts.len())
                .filter(|&i| {
                    let chart = &project.charts[i];
                    chart.kind != super::charts::ChartKind::Text && chart.image.is_none()
                })
                .map(|i| project.chart_title(i)).collect::<Vec<_>>(),
            "objects": (0..project.charts.len()).map(|i| chart_tools::describe(project, i)).collect::<Vec<_>>(),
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
    #[serde(default)]
    all: bool,
    #[serde(default)]
    exact: bool,
}

/// What was entered, as someone would type it again. Not even a split second gets lost.
pub(super) fn entered(t: &Table, at: Pos) -> Cow<'_, str> {
    let input = t.sheet.input(at);
    let text = editable(input, t.sheet.style(at).format);
    match [input, &text].map(|text| parse_literal(text).0) {
        [Value::Num(a), Value::Num(b)] if (a - b).abs() > 1e-9 => input.into(),
        _ => text,
    }
}

/// What `keep` takes to give another cell the same number, text or formula, whatever its format is.
/// Text that would read as something else has an apostrophe.
fn exactly(t: &Table, at: Pos) -> Cow<'_, str> {
    let input = t.sheet.input(at);
    let format = t.sheet.style(at).format;
    if format == Format::Text {
        let other = input.starts_with(['=', '\'']) || parse_literal(input).0 != Value::text(input);
        return match other && !input.is_empty() {
            true => format!("'{input}").into(),
            false => input.into(),
        };
    }
    let text = editable(input, format);
    match [input, &text].map(|text| parse_literal(text).0) {
        [Value::Num(a), Value::Num(b)] if a != b => input.into(),
        _ => text,
    }
}

/// A date as programs write it, with the time if it has one. A length of time is in hours, as in
/// `26:05:00`.
fn iso(serial: f64, format: Format) -> Option<String> {
    let shown = match format {
        Format::Custom(own) => own.text(),
        _ => "",
    };
    let precise = |pattern| {
        date::pattern(serial, pattern)
            .map(|text| text.trim_end_matches('0').trim_end_matches('.').to_owned())
    };
    if date::elapsed(shown) {
        return precise("[h]:mm:ss.000000");
    }
    let (day, time) = (serial.floor(), "hh:mm:ss");
    match (day == 0.0, serial == day) {
        (true, _) if date::hours_only(shown) => precise("hh:mm:ss.000000"),
        (_, true) => date::pattern(serial, "yyyy-mm-dd"),
        _ => {
            let day = date::pattern(serial, "yyyy-mm-dd")?;
            Some(format!("{day}T{}", date::pattern(serial, time)?))
        }
    }
}

/// Whole numbers without a point, as far as they are exact.
fn number(n: f64) -> Json {
    match n.fract() == 0.0 && n.abs() <= 2f64.powi(53) {
        true => json!(n as i64),
        false => json!(n),
    }
}

pub(super) fn plain(value: &Value, format: Format) -> Json {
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

/// Names the rows and columns of a range that someone hid, or a filter.
fn hidden(t: &Table, r: Rect, out: &mut Json) {
    let rows = (r.min.row..=r.max.row).filter(|row| !t.row_visible(*row));
    let rows: Vec<_> = rows.map(|row| row + 1).collect();
    if !rows.is_empty() {
        out["hidden_rows"] = json!(rows);
    }
    let cols = (r.min.col..=r.max.col).filter(|col| !t.col_visible(*col));
    let cols: Vec<_> = cols.map(col_name).collect();
    if !cols.is_empty() {
        out["hidden_columns"] = json!(cols);
    }
}

fn read(s: &Canvas, a: Read) -> Reply {
    if a.plain && a.exact {
        return Err("Use plain to read values, or exact to copy cells, not both.".into());
    }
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
    if t.sheet.header {
        out["headings"] = (0..t.cols)
            .map(|col| json!(project.results.display(i, Pos::new(col, 0))))
            .collect();
    }
    let asked = a.range.as_deref().map(|range| within(t, range));
    let Some(mut r) = asked.transpose()?.or_else(|| used(t)) else {
        out["rows"] = json!([]);
        return Ok(out);
    };
    let last = r.max.row;
    if !a.all {
        r.max.row = last.min(r.min.row + (READ_LIMIT / r.cols()).max(1) - 1);
    }
    if let Some(headings) = out["headings"].as_array() {
        let matching = json!(&headings[r.min.col as usize..=r.max.col as usize]);
        out["range_headings"] = matching;
    }
    let (mut inputs, mut styles, mut notes) = (Map::new(), Map::new(), Map::new());
    let mut rows = vec![];
    for row in r.min.row..=r.max.row {
        let mut cells = vec![];
        for col in r.min.col..=r.max.col {
            let at = Pos::new(col, row);
            let shown = project.results.display(i, at);
            let input = entered(t, at);
            if input != shown {
                inputs.insert(at.to_string(), json!(input));
            }
            if a.styles && t.sheet.style(at) != Style::default() && !t.is_covered(at) {
                styles.insert(at.to_string(), json!(t.sheet.style(at)));
            }
            if let Some(note) = t.sheet.note(at) {
                notes.insert(at.to_string(), json!(note));
            }
            cells.push(match (a.plain, a.exact) {
                (true, _) => plain(&project.results.value(i, at), project.results.format(i, at)),
                (_, true) => json!(exactly(t, at)),
                _ => json!(shown),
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
    if t.merges.touching(r).next().is_some() {
        out["merged"] = merging::merged(t, r);
    }
    hidden(t, r, &mut out);
    if let Some(categories) = organize::categories(project, i, r) {
        out["categories"] = categories;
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Summarize {
    table: String,
    #[serde(default, alias = "by")]
    rows: Vec<By>,
    #[serde(default)]
    columns: Vec<By>,
    #[serde(default)]
    values: Vec<Wanted>,
    #[serde(default)]
    calculated: Vec<String>,
    #[serde(default)]
    filter: BTreeMap<String, Keep>,
    #[serde(default)]
    layout: Layout,
    #[serde(default)]
    plain: bool,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum By {
    Name(String),
    Group {
        column: String,
        #[serde(default)]
        every: Every,
        #[serde(default)]
        sort: Order,
        #[serde(default)]
        top: Option<Top>,
        #[serde(default)]
        subtotals: bool,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wanted {
    column: String,
    how: How,
    #[serde(default)]
    show_as: ShowAs,
}

/// A column by its heading, or by its letter.
fn column(project: &Project, i: usize, name: &str) -> Result<u32, String> {
    let t = &project.tables[i];
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = name.as_str();
    if let Some(letter) = name.strip_prefix("column:") {
        return col_index(letter)
            .filter(|col| *col < t.cols)
            .ok_or_else(|| "Use a column letter after column:, such as column:B.".into());
    }
    let field = |col| t.field(&project.results, i, col);
    let fields: Vec<_> = (0..t.cols).map(field).collect();
    let letter = col_index(name).filter(|col| *col < t.cols);
    if let Some(letter) = letter
        && fields
            .iter()
            .enumerate()
            .any(|(col, heading)| col as u32 != letter && names::same(heading, name))
    {
        return Err(format!(
            "“{name}” also names a different heading. Use column:{} for the column.",
            col_name(letter)
        ));
    }
    let mut named = (0..t.cols).filter(|col| names::same(&fields[*col as usize], name));
    match (named.next(), named.next(), letter) {
        (Some(col), None, _) | (_, _, Some(col)) => Ok(col),
        (Some(_), Some(_), _) => Err(format!(
            "Several columns of “{}” are headed “{name}”. Use a letter, such as column:B.",
            t.name
        )),
        (None, ..) => Err(format!(
            "“{}” has no column “{name}”. It has {}.",
            t.name,
            fields.join(", ")
        )),
    }
}

fn summarize(s: &Canvas, a: Summarize) -> Reply {
    for (name, keep) in &a.filter {
        if matches!(keep, Keep::Rule(test, _) if test.population()) {
            return Err(
                "Summaries can’t use this condition. Total only the visible rows explicitly."
                    .into(),
            );
        }
        if let Keep::Rule(test, with) = keep {
            let count = test.values();
            if with.len() != count {
                let values = if count == 1 { "value" } else { "values" };
                return Err(format!(
                    "For filter.{name}.Rule[1], use {count} {values} to compare. Use Values to match several names."
                ));
            }
            if let Err(why) = super::rules::Draft::of(*test, with).read() {
                return Err(format!("“{name}”: {why}"));
            }
        }
    }
    let (p, i) = find(s, &a.table)?;
    let project = &s.projects[p];
    let (t, results) = (&project.tables[i], &project.results);
    if t.failed {
        return Err(format!("“{}” can’t be shown right now.", t.name));
    }
    let groups = |names: &[By]| -> Result<Vec<_>, String> {
        names
            .iter()
            .map(|by| {
                let (name, every, sort, top, subtotals) = match by {
                    By::Name(name) => (name, Every::Unique, Order::default(), None, false),
                    By::Group {
                        column,
                        every,
                        sort,
                        top,
                        subtotals,
                    } => (column, *every, *sort, *top, *subtotals),
                };
                Ok(Group {
                    col: column(project, i, name)?,
                    every,
                    sort,
                    top,
                    subtotals,
                })
            })
            .collect()
    };
    let values = a.values.iter().map(|v| {
        let col = column(project, i, &v.column)?;
        Ok::<_, String>(Measure {
            col,
            how: v.how,
            show_as: v.show_as,
        })
    });
    let mut seen = vec![];
    let mut pivot = Pivot {
        source: t.id,
        span: None,
        rows: groups(&a.rows)?,
        cols: groups(&a.columns)?,
        values: values.collect::<Result<_, _>>()?,
        heads: BTreeMap::new(),
        filter: a
            .filter
            .iter()
            .map(|(name, keep)| Ok((organize::col(project, i, name, &mut seen)?, keep.clone())))
            .collect::<Result<_, String>>()?,
        layout: a.layout,
        auto_widths: Default::default(),
        calculated: Default::default(),
        origin: None,
    };
    let cols = pivot.data_fields().collect();
    let source = Source {
        t,
        i,
        results,
        cols,
        span: None,
    };
    for definition in &a.calculated {
        pivot.set_calculation(&source, pivot.values.len(), definition)?;
    }
    let made = pivot.make(&source, MAX_TABLE_COLS, false)?;
    // As if it stood on a canvas of its own.
    let mut table = Table::new("Summary", Sheet::default());
    (table.cols, table.rows) = (made.cols, made.rows);
    for (at, cell) in made.cells {
        table.sheet.put(at, cell);
    }
    let mut results = calc::Results::default();
    results.run(std::slice::from_ref(&table));
    let cell = |at| match a.plain {
        true => plain(&results.value(0, at), results.format(0, at)),
        false => json!(results.display(0, at)),
    };
    let cols: Vec<_> = (0..table.cols)
        .filter(|col| {
            pivot.cols.is_empty()
                || a.layout.grand_totals[0]
                || *col < table.cols - pivot.values.len().max(1) as u32
        })
        .collect();
    let row = |row| cols.iter().map(move |&col| Pos::new(col, row)).map(cell);
    let rows: Vec<Vec<_>> = (0..table.rows)
        .filter(|r| {
            a.layout.grand_totals[1]
                || pivot.rows.is_empty()
                || pivot.values.is_empty()
                || r + 1 < table.rows
        })
        .map(|r| row(r).collect())
        .collect();
    let total = if t.pivot.is_some() && !t.header_col {
        None
    } else {
        t.total_row(&project.results, i).map(|row| row + 1)
    };
    Ok(json!({"id": t.id, "name": t.name, "rows": rows, "left_out_total_row": total}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Evaluate {
    function: String,
    #[serde(default)]
    x: Vec<f64>,
    from: Option<f64>,
    to: Option<f64>,
    count: Option<u32>,
}

fn evaluate(a: Evaluate) -> Reply {
    const MOST: usize = 1000;
    let function = Math::read(&a.function)?;
    let xs = match (a.x.is_empty(), a.from, a.to) {
        (false, None, None) => a.x,
        (true, Some(from), Some(to)) => {
            let last = a.count.unwrap_or(21).clamp(2, MOST as u32) - 1;
            let part = |n: u32| f64::from(n) / f64::from(last);
            let xs = (0..=last).map(|n| from * (1.0 - part(n)) + to * part(n));
            xs.collect()
        }
        _ => return Err("Give either the values of x, or both from and to.".into()),
    };
    if xs.len() > MOST {
        return Err(format!("Give at most {MOST} values of x at a time."));
    }
    let pairs = xs.into_iter().map(|x| {
        let y = function.at(x);
        json!([number(x), y.is_finite().then(|| number(y))])
    });
    Ok(json!({"values": pairs.collect::<Vec<_>>()}))
}

type Rows = Vec<Vec<Json>>;

/// The cells from `start` to the last one that `rows` has something for.
fn block(start: Pos, rows: &Rows) -> Result<Rect, String> {
    if rows.iter().flatten().any(|v| v.is_array() || v.is_object()) {
        return Err("A cell holds text, a number, true, false or null.".into());
    }
    let cells = rows.iter().enumerate().flat_map(|(r, row)| {
        let some = row.iter().enumerate().filter(|(_, v)| !v.is_null());
        some.map(move |(c, _)| Pos::new(c as u32, r as u32))
    });
    let last = cells.reduce(|a, b| Pos::new(a.col.max(b.col), a.row.max(b.row)));
    let last = last.ok_or("There are no cells in rows.")?;
    let (col, row) = (
        start.col.saturating_add(last.col),
        start.row.saturating_add(last.row),
    );
    Ok(Rect::new(start, Pos::new(col, row)))
}

/// A time as programs write it, 2026-03-01T14:05, as someone types it: with a space.
fn spaced(text: &str) -> Cow<'_, str> {
    let typed = text.replacen('T', " ", 1);
    match text.get(10..11) == Some("T") && date::timestamp(&typed).is_some() {
        true => typed.into(),
        false => text.into(),
    }
}

/// Gives a cell what `exactly` said about another one.
fn keep(sheet: &mut Sheet, at: Pos, text: &str) {
    let mut cell = sheet.cell(at).cloned().unwrap_or_default();
    let formula = text.len() > 1 && text.starts_with('=');
    let (value, format) = parse_literal(text);
    let words = match value {
        Value::Text(words) if !formula => Some(words),
        _ => None,
    };
    if cell.style.format == Format::Text {
        // Only text is itself in a cell for text.
        if let Some(words) = words.as_ref().filter(|words| !words.is_empty()) {
            cell.input = (**words).into();
            return sheet.put(at, cell);
        }
        cell.style.format = Format::Auto;
    }
    // $5, 12% and dates bring their look along where there is none yet.
    let plain = formula || words.is_some() || format == Format::Auto;
    let looks = !plain && cell.style.format == Format::Auto;
    // As it is: 7 isn't 7% where percentages show, and what a pop-up menu offers doesn't matter.
    cell.input = text.into();
    sheet.put(at, cell);
    if looks {
        sheet.enter(at, text);
    }
}

/// Only new tool entries use this, so saved text keeps its type.
fn time_value(text: &str) -> Option<(f64, Format)> {
    let text = text.trim();
    let (negative, text) = text.strip_prefix('-').map_or((false, text), |s| (true, s));
    let (head, seconds) = text.rsplit_once(':')?;
    if head.matches(':').count() != 1 {
        return None;
    }
    let (whole, fraction) = seconds.split_once('.').unwrap_or((seconds, "0"));
    if fraction.is_empty() || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (hours, minutes) = head.split_once(':')?;
    let (base, pattern) = if hours.len() > 4 && hours.bytes().all(|b| b.is_ascii_digit()) {
        let h = hours.parse::<f64>().ok()?;
        let (part, _) = date::clock(&format!("00:{minutes}:{whole}"))?;
        (h / 24.0 + part, "[h]:mm:ss")
    } else {
        date::clock(&format!("{head}:{whole}"))?
    };
    let serial = base + format!("0.{fraction}").parse::<f64>().ok()? / 86400.0;
    if !serial.is_finite() {
        return None;
    }
    let pattern = if negative { "[h]:mm:ss" } else { pattern };
    let pattern = if seconds.contains('.') {
        format!("{pattern}.000000")
    } else {
        pattern.into()
    };
    Some((
        if negative { -serial } else { serial },
        Format::Custom(Pattern::new(&pattern)),
    ))
}

/// Puts cells into a sheet and says which of them are formulas. Exact ones are from `exactly`.
fn enter(sheet: &mut Sheet, start: Pos, rows: &Rows, exact: bool) -> Vec<Pos> {
    let mut formulas = vec![];
    for (r, row) in rows.iter().enumerate() {
        for (c, value) in row.iter().enumerate() {
            let at = Pos::new(start.col + c as u32, start.row + r as u32);
            if !exact
                && sheet.style(at).format != Format::Text
                && let Json::String(text) = value
                && let Some((serial, format)) = time_value(text)
            {
                let mut cell = sheet.cell(at).cloned().unwrap_or_default();
                cell.input = if matches!(parse_literal(text).0, Value::Num(_)) {
                    names::tidy(text).into()
                } else {
                    serial.to_string().into()
                };
                let controls = matches!(
                    cell.style.format,
                    Format::Checkbox | Format::Rating | Format::Menu(_)
                );
                if !controls
                    && (cell.style.format == Format::Auto
                        || cell.style.format.is_general()
                        || !crate::engine::sheet::fits(cell.style.format, format))
                {
                    cell.style.format = format;
                }
                sheet.put(at, cell);
                continue;
            }
            let input = match value {
                Json::Null => continue,
                Json::Number(n) if exact => n.to_string(),
                Json::String(text) if exact || sheet.style(at).format == Format::Text => {
                    text.clone()
                }
                Json::String(text) => names::tidy(&spaced(text)),
                Json::Bool(on) => on.to_string().to_uppercase(),
                // The value itself: 0.12 is 12% where percentages show, although someone would
                // type 12.
                number => {
                    let mut cell = sheet.cell(at).cloned().unwrap_or_default();
                    cell.input = number.to_string().into();
                    sheet.put(at, cell);
                    continue;
                }
            };
            match exact {
                _ if input.is_empty() => sheet.clear(Rect::cell(at)),
                true => keep(sheet, at, &input),
                false => sheet.enter(at, &input),
            }
            if sheet.cell(at).is_some_and(|cell| cell.is_formula()) {
                formulas.push(at);
            }
        }
    }
    formulas
}

/// What an agent needs to check an edit: what its formulas came to, and every error on the canvas.
fn report(s: &Canvas, p: usize, i: usize, wrote: Option<Rect>, formulas: &[Pos]) -> Json {
    let project = &s.projects[p];
    let t = &project.tables[i];
    let mut out = json!({"id": t.id, "name": t.name, "size": all(t).to_string()});
    if let Some(r) = wrote {
        let shown = |at: &Pos| (at.to_string(), json!(project.results.display(i, *at)));
        let results: Map<_, _> = formulas.iter().take(REPORT_LIMIT).map(shown).collect();
        out["range"] = json!(r.to_string());
        out["results"] = Json::Object(results);
        if formulas.len() > REPORT_LIMIT {
            out["more_results"] = json!(formulas.len() - REPORT_LIMIT);
        }
        hidden(t, r, &mut out);
    }
    let errors: Vec<_> = project.results.errors().collect();
    let told = errors.iter().take(REPORT_LIMIT).map(|&(table, at, e)| {
        let place = match table == i {
            true => at.to_string(),
            false => names::qualifier(&project.tables[table].name) + &at.to_string(),
        };
        (place, json!(format!("{} {}", e.text(), e.explain())))
    });
    let told: Map<_, _> = told.collect();
    if !told.is_empty() {
        out["errors"] = Json::Object(told);
    }
    if errors.len() > REPORT_LIMIT {
        out["more_errors"] = json!(errors.len() - REPORT_LIMIT);
    }
    out
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Write {
    table: String,
    start: String,
    rows: Rows,
    #[serde(default)]
    exact: bool,
}

/// How far cells can go in a table: the first column and the first row that can't be there.
fn limit(project: &Project, t: &Table) -> (u32, u32) {
    let cols = MAX_TABLE_COLS.min(t.cols + project.free_columns());
    (cols, MAX_TABLE_ROWS)
}

fn beyond(t: &Table, (cols, rows): (u32, u32)) -> String {
    let last = Pos::new(cols - 1, rows - 1);
    format!("“{}” can’t have cells beyond {last}.", t.name)
}

fn write(s: &mut Canvas, a: Write, who: &str, tx: &mut Tx) -> Reply {
    let (p, i) = open(s, &a.table, tx)?;
    let project = &s.projects[p];
    let t = &project.tables[i];
    let start = parse::address(a.start.trim()).map(|r| r.rect());
    let start = start.filter(Rect::is_single).map(|r| r.min);
    let start = start.ok_or_else(|| format!("{:?} isn’t a cell. Write one like B2.", a.start))?;
    let wrote = block(start, &a.rows)?;
    let limit = limit(project, t);
    if wrote.max.col >= limit.0 || wrote.max.row >= limit.1 {
        return Err(beyond(t, limit));
    }
    if t.is_footer(t.rows - 1) && wrote.max.row >= t.rows {
        return Err(format!(
            "Row {} is the footer of “{}”, so nothing goes below it. Use add_rows to add some \
             above it.",
            t.rows, t.name
        ));
    }
    merging::writable(t, start, &a.rows, t.rows)?;
    let before = s.project().active;
    s.record();
    let what = count(filled(&a.rows), "cell");
    Ok(put(
        s,
        (p, i),
        wrote,
        (&a.rows, a.exact),
        before,
        |name| format!("{who} wrote {what} in “{name}”."),
        tx,
    ))
}

/// How many cells an agent has something for.
fn filled(rows: &Rows) -> usize {
    let cells = rows.iter().flatten();
    cells.filter(|value| !value.is_null()).count()
}

/// Enters what an agent wrote and ends the step.
fn put(
    s: &mut Canvas,
    (p, i): (usize, usize),
    wrote: Rect,
    (rows, exact): (&Rows, bool),
    before: (usize, Pos),
    said: impl FnOnce(&str) -> String,
    tx: &mut Tx,
) -> Json {
    let formulas = enter_block(&mut s.projects[p], i, wrote, rows, exact);
    let original = s.history.script_table(s.projects[p].tables[i].id);
    let t = &mut s.projects[p].tables[i];
    if let Some(original) = original {
        for (row, values) in rows.iter().enumerate() {
            for (col, value) in values.iter().enumerate() {
                let at = Pos::new(wrote.min.col + col as u32, wrote.min.row + row as u32);
                let Some(source) = original.sheet.cell(at) else {
                    continue;
                };
                let Some(cell) = t.sheet.cell(at) else {
                    continue;
                };
                if !value.is_null()
                    && exactly(t, at) == exactly(original, at)
                    && cell.style == source.style
                    && cell.note == source.note
                {
                    let mut cell = cell.clone();
                    cell.input = source.input.clone();
                    t.sheet.put(at, cell);
                }
            }
        }
    }
    let said = said(&s.projects[p].tables[i].name);
    s.projects[p].recalculate();
    let since = s.projects[p].shifts.len();
    let stay = done(s, said, before, tx);
    let project = &s.projects[p];
    let follow = |at: &Pos| project.followed(i, *at, since);
    let formulas: Vec<_> = formulas.iter().map(follow).collect();
    let now: Vec<_> = (wrote.min.row..=wrote.max.row)
        .map(|row| follow(&Pos::new(wrote.min.col, row)).row)
        .collect();
    let together = now.windows(2).all(|pair| pair[0] + 1 == pair[1]);
    let place = match together {
        true => Rect::new(
            Pos::new(wrote.min.col, now[0]),
            Pos::new(wrote.max.col, now[now.len() - 1]),
        ),
        false => wrote,
    };
    let mut out = report(s, p, i, Some(place), &formulas);
    let moved = moved(project, &project.tables[i], since);
    if !moved.is_empty() {
        out["moved_rows"] = Json::Object(moved);
    }
    if let Some(why) = stay {
        out["rows_stay"] = json!(why);
    }
    out
}

/// Which rows of a table went to another place since then, by their numbers, and where they are
/// now.
fn moved(p: &Project, t: &Table, since: usize) -> Map<String, Json> {
    let i = p.tables.iter().position(|other| other.id == t.id);
    let i = i.expect("a table of this canvas");
    let now = (0..t.rows).map(|row| (row, p.followed(i, Pos::new(0, row), since).row));
    let moved = now.filter(|(row, now)| row != now);
    moved
        .map(|(row, now)| ((row + 1).to_string(), json!(now + 1)))
        .collect()
}

fn enter_block(project: &mut Project, i: usize, wrote: Rect, rows: &Rows, exact: bool) -> Vec<Pos> {
    // A single row closes nothing, and neither does what now goes below it.
    let t = &mut project.tables[i];
    t.footer = t.is_footer(t.rows - 1);
    let old_cols = t.cols;
    // What goes beside a table doesn't go on with its rows.
    let beside = wrote.min.col >= t.cols;
    project.grow(i, wrote.max.col + 1, wrote.max.row + 1);
    let t = &mut project.tables[i];
    let clearing = exact
        && rows
            .iter()
            .flatten()
            .all(|v| v.is_null() || v.as_str() == Some(""));
    let blank = match beside || clearing {
        true => vec![],
        false => t.before_entry(wrote.min.row..=wrote.max.row),
    };
    // Typed values from scripts keep their types when a new column has a text or date format.
    for (row, values) in rows.iter().enumerate() {
        let typed = values.iter().enumerate().filter(|(_, v)| {
            v.is_number()
                || v.is_boolean()
                || v.as_str()
                    .is_some_and(|text| text.len() > 1 && text.starts_with('='))
        });
        for (col, value) in typed {
            let at = Pos::new(wrote.min.col + col as u32, wrote.min.row + row as u32);
            let format = t.sheet.style(at).format;
            if at.col >= old_cols
                && (format == Format::Text
                    || (value.is_number() || value.is_string()) && format.kind() == Format::Date)
            {
                t.sheet
                    .restyle(Rect::cell(at), |style| style.format = Format::Auto);
            }
        }
    }
    let mut formulas = enter(&mut t.sheet, wrote.min, rows, exact);
    let written = |at: Pos| {
        let col = at.col.checked_sub(wrote.min.col);
        let row = &rows[(at.row - wrote.min.row) as usize];
        let value = col.and_then(|col| row.get(col as usize));
        value.is_some_and(|value| !value.is_null())
    };
    formulas.extend(t.after_entry(blank, written));
    formulas
}

/// Enters what a script has for cells of a table, wherever they are. An empty row goes on like the
/// ones above it, but not because of a cell that is to be empty, and not in such a cell.
#[cfg(target_os = "macos")]
pub(super) fn enter_cells(project: &mut Project, i: usize, cells: BTreeMap<Pos, Json>) {
    if cells.is_empty() {
        return;
    }
    let t = &mut project.tables[i];
    let entries = cells.iter().filter(|(_, value)| *value != "");
    let blank = t.before_entry(entries.map(|(at, _)| at.row).collect::<BTreeSet<_>>());
    for (at, value) in &cells {
        enter(&mut t.sheet, *at, &vec![vec![value.clone()]], false);
    }
    t.after_entry(blank, |at| cells.contains_key(&at));
    project.recalculate();
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Append {
    table: String,
    rows: Rows,
}

/// The row below the last filled one, above a footer.
fn end(t: &Table, body: u32) -> u32 {
    let cells = t.sheet.cells().iter();
    let cells =
        cells.filter(|(at, cell)| at.row < body && at.col < t.cols && !cell.input.is_empty());
    let filled = cells.map(|(at, _)| t.area(*at).max.row + 1);
    let filled = filled.max().unwrap_or(0);
    filled.max(u32::from(t.sheet.header)).min(body)
}

fn append(s: &mut Canvas, a: Append, who: &str, tx: &mut Tx) -> Reply {
    let (p, i) = open(s, &a.table, tx)?;
    if p == s.current && s.pressing {
        // The row under the pointer would become another one.
        return Err(BUSY.into());
    }
    let project = &s.projects[p];
    let t = &project.tables[i];
    let footer = t.is_footer(t.rows - 1);
    let body = t.rows - u32::from(footer);
    let start = Pos::new(0, end(t, body));
    let wrote = block(start, &a.rows)?;
    let added = (wrote.max.row + 1).saturating_sub(body);
    let limit = limit(project, t);
    if wrote.max.col >= limit.0 || t.rows.saturating_add(added) > limit.1 {
        return Err(beyond(t, limit));
    }
    merging::writable(t, start, &a.rows, body)?;
    let before = s.project().active;
    s.record();
    let project = &mut s.projects[p];
    if footer {
        if added > 0 {
            project.make_rows(i, added);
        }
        // Totals take in the new rows, also where there was room for them. Without any row so
        // far, those that begin with the first new one do.
        let none = start.row == u32::from(project.tables[i].sheet.header);
        let below = start.row + u32::from(none);
        project.stretch_footer(i, below, start.row, wrote.rows());
    }
    let what = count(wrote.rows() as usize, "row");
    Ok(put(
        s,
        (p, i),
        wrote,
        (&a.rows, false),
        before,
        |name| format!("{who} added {what} to “{name}”."),
        tx,
    ))
}

/// Ends what is one step to undo. `before` is what was selected when it began. The answer is why
/// some rows didn't go to their group, if any had to and couldn't.
pub(super) fn done(
    s: &mut Canvas,
    said: String,
    before: (usize, Pos),
    tx: &mut Tx,
) -> Option<&'static str> {
    if s.agent_staging {
        return None;
    }
    s.changed();
    // What didn't work a while ago would hide who did this.
    s.notice = None;
    // The rows of a script go to their groups once it is done.
    if !s.history.grouped() {
        s.regroup(false);
    }
    let stay = s.notice;
    s.record();
    s.look_again(s.project().active != before);
    s.notice = None;
    s.say(said, tx);
    tx.instant();
    stay
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Create {
    name: String,
    canvas: Option<String>,
    #[serde(default)]
    rows: Rows,
    header_row: Option<bool>,
    #[serde(default)]
    header_column: bool,
    #[serde(default)]
    footer_row: bool,
}

fn create(s: &mut Canvas, a: Create, who: &str, tx: &mut Tx) -> Reply {
    let p = canvas(s, a.canvas.as_deref())?;
    free(s, p, tx)?;
    let (name, project) = (a.name.trim(), &s.projects[p]);
    if name.is_empty() {
        return Err("A table needs a name.".into());
    }
    if project.tables.iter().any(|t| names::same(&t.name, name)) {
        return Err(format!(
            "“{}” already has a table named “{name}”. Choose another name.",
            project.name
        ));
    }
    let start = Pos::new(0, 0);
    let blank = a.rows.iter().flatten().all(Json::is_null);
    let wrote = match blank {
        true => None,
        false => Some(block(start, &a.rows)?),
    };
    // Empty rows and columns count as well. Someone may want to fill them in.
    let wide = a.rows.iter().map(Vec::len).max().filter(|cols| *cols > 0);
    let last = match wide {
        Some(cols) => Pos::new(cols as u32 - 1, a.rows.len() as u32 - 1),
        None => Pos::new(s.settings.values.cols - 1, s.settings.values.rows - 1),
    };
    if last.col >= MAX_TABLE_COLS || last.row >= MAX_TABLE_ROWS {
        return Err(format!(
            "A table has at most {MAX_TABLE_COLS} columns and {MAX_TABLE_ROWS} rows."
        ));
    }
    if a.footer_row && last.row == 0 {
        return Err("A footer needs rows above it.".into());
    }
    if last.col >= project.free_columns() {
        return Err(format!(
            "“{}” has room for {} more.",
            project.name,
            count(project.free_columns() as usize, "column")
        ));
    }
    let mut table = Table::new(name, Sheet::default());
    (table.cols, table.rows) = (last.col + 1, last.row + 1);
    table.sheet.header = a.header_row.unwrap_or(s.settings.values.header);
    (table.header_col, table.footer) = (a.header_column, a.footer_row);
    let formulas = enter(&mut table.sheet, start, &a.rows, false);
    let before = s.project().active;
    s.record();
    // It comes into view, unless someone is looking at something else there.
    let shows = p == s.current && !(s.in_front)();
    let viewport = s.viewport;
    let project = &mut s.projects[p];
    let i = project.tables.len();
    table.tint = Table::tint_for(i);
    // How wide it gets depends on what its formulas come to.
    project.tables.push(table);
    project.recalculate();
    for col in 0..=last.col {
        let width = project.fitted_width(i, col).min(WIDE);
        if width > DEFAULT_COL_WIDTH {
            project.tables[i].sheet.set_width(col, width);
        }
    }
    project.fit_rows();
    let table = project.tables.pop().expect("the new table");
    let pan = project.pan.get();
    let at = project.place_object(table.size(), project.logical(viewport));
    if !shows {
        project.pan_to(pan);
    }
    table.position.set(at);
    project.push_table(table);
    project.order.push(i);
    done(s, format!("{who} made the table “{name}”."), before, tx);
    Ok(report(s, p, i, wrote, &formulas))
}
