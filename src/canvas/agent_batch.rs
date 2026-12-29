use super::*;
use crate::engine::sheet::DEFAULT_COL_WIDTH;

const EDITS: [&str; 20] = [
    "write_cells",
    "add_rows",
    "create_table",
    "format_cells",
    "merge_cells",
    "format_table",
    "create_chart",
    "create_plot",
    "change_chart",
    "create_text",
    "change_text",
    "create_shape",
    "change_object",
    "arrange_objects",
    "delete_objects",
    "edit_rows",
    "edit_columns",
    "sort_table",
    "filter_table",
    "group_table",
];

pub(super) fn tool() -> Json {
    mcp::tool(
        "edit",
        "Apply 1 to 20 listed editing calls in order, all or nothing, as one undo step. Each reply is returned. A failed or net-unchanged batch leaves data, view, drafts and redo alone. Read-only calls and nested batches are not allowed.",
        false,
        &["calls"],
        json!({
            "calls": {"type": "array", "minItems": 1, "maxItems": 20, "items": {
                "type": "object", "properties": {
                    "tool": {"enum": EDITS},
                    "arguments": {"type": "object", "description": "The same arguments as a direct call. Names can refer to tables created earlier in the batch."}
                }, "required": ["tool", "arguments"], "additionalProperties": false
            }}
        }),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Batch {
    calls: Vec<Call>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Call {
    tool: String,
    arguments: Json,
}

fn same(a: &Project, b: &Project) -> bool {
    a.id == b.id
        && a.name == b.name
        && a.tables.len() == b.tables.len()
        && a.tables.iter().zip(&b.tables).all(|(a, b)| a.same(b))
        && a.charts.len() == b.charts.len()
        && a.charts.iter().zip(&b.charts).all(|(a, b)| a.same(b))
}

pub(super) fn run(s: &mut Canvas, a: Batch, who: &str, tx: &mut Tx) -> Reply {
    if !(1..=20).contains(&a.calls.len()) {
        return Err("Give 1 to 20 editing calls.".into());
    }
    for (n, call) in a.calls.iter().enumerate() {
        if !EDITS.contains(&call.tool.as_str()) {
            return Err(format!(
                "Call {} is not an editing call. Choose {}.",
                n + 1,
                EDITS.join(", ")
            ));
        }
    }
    for p in 0..s.projects.len() {
        free(s, p, tx)?;
    }
    let mut staged = s
        .agent_preview()
        .map_err(|e| format!("Couldn’t prepare the batch: {e}"))?;
    let mut results = vec![];
    for (n, call) in a.calls.into_iter().enumerate() {
        // Whoever asks was let in for the whole batch. AppleScript is, whatever agents may do.
        let reply = super::spec(&call.tool)
            .and_then(|tool| super::perform(&mut staged, &tool, call.arguments, Some(who), tx))
            .map_err(|e| format!("Call {} failed. Nothing changed. {e}", n + 1))?;
        results.push(reply);
    }
    for (old, next) in s.projects.iter().zip(&mut staged.projects) {
        for (old, next) in old.tables.iter().zip(&mut next.tables) {
            let defaults: Vec<_> = next
                .sheet
                .widths()
                .iter()
                .filter(|(col, width)| {
                    **width == DEFAULT_COL_WIDTH && !old.sheet.widths().contains_key(*col)
                })
                .map(|(col, _)| *col)
                .collect();
            for col in defaults {
                next.sheet.reset_width(col);
            }
        }
    }
    staged
        .agent_state_valid()
        .map_err(|e| format!("The batch could not be saved. Nothing changed. {e}"))?;
    if s.projects
        .iter()
        .zip(&staged.projects)
        .all(|(a, b)| same(a, b))
    {
        return Err(
            "The batch leaves the canvases unchanged. Give at least one change to apply.".into(),
        );
    }
    let before = s.project().active;
    s.record();
    let since: Vec<_> = s.projects.iter().map(|p| p.shifts.len()).collect();
    for (p, next) in s.projects.iter_mut().zip(staged.projects) {
        if same(p, &next) {
            continue;
        }
        p.tables = next.tables;
        p.charts = next.charts;
        p.stacking = next.stacking;
        p.results = next.results;
        p.order = next.order;
        p.moves.extend(next.moves);
        p.reshaped = next.reshaped;
        (p.active, p.far, p.selected, p.chart) = (next.active, next.far, next.selected, next.chart);
        p.decimal_cache.set(None);
    }
    let said = format!("{who} applied a batch of {} edits.", results.len());
    let stay = done(s, said, before, tx);
    let mut out = json!({"results": results});
    // The rows of a batch go to their groups once all of it is there.
    for (p, since) in s.projects.iter().zip(since) {
        for t in &p.tables {
            let rows = moved(p, t, since);
            if !rows.is_empty() {
                out["moved_rows"][&t.name] = Json::Object(rows);
            }
        }
    }
    if let Some(why) = stay {
        out["rows_stay"] = json!(why);
    }
    Ok(out)
}
