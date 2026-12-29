use super::*;
use crate::canvas::merges;

pub(super) fn tool() -> Json {
    mcp::tool(
        "merge_cells",
        "Make one cell of adjacent cells, or take merged cells apart, as one undo step. The merged cell has the look of the top left one. If only one cell has something in it, that stays with its format, also a formula. Otherwise what the cells show is joined as text. Unmerging leaves the content in the top left cell, and the others look as before. Header, footer and body cells can’t be merged with each other, nor whole rows or columns.",
        false,
        &["table", "range"],
        json!({
            "table": {"type": "string", "description": "Table id or name from list_canvases."},
            "range": {"type": "string", "description": "Adjacent cells such as A1:C1. To unmerge, any cells of the merged ones."},
            "unmerge": {"type": "boolean", "description": "Take the merged cells in the range apart. Default: false."},
        }),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Args {
    table: String,
    range: String,
    #[serde(default)]
    unmerge: bool,
}

pub(super) fn call(s: &mut Canvas, a: Args, who: &str, tx: &mut Tx) -> Reply {
    let (p, i) = open(s, &a.table, tx)?;
    let project = &s.projects[p];
    let range = exact(&project.tables[i], &a.range)?;
    let ends = parse::address(a.range.trim()).map(|r| [r.start, r.end.unwrap_or(r.start)]);
    let whole = |end: crate::engine::refs::Corner| end.col.is_none() || end.row.is_none();
    if !a.unmerge && ends.is_some_and(|ends| ends.into_iter().any(whole)) {
        return Err(merges::WHOLE.into());
    }
    let before = s.project().active;
    s.record();
    let project = &mut s.projects[p];
    let range = project.tables[i].merges.grown(range);
    let said = match a.unmerge {
        true => project.unmerge(i, &[range]),
        false => project.merge(i, range),
    }?;
    let name = project.tables[i].name.clone();
    let verb = if a.unmerge { "unmerged" } else { "merged" };
    done(s, format!("{who} {verb} {range} in “{name}”."), before, tx);
    let mut out = report(s, p, i, None, &[]);
    out["message"] = json!(said);
    out["merged"] = merged(&s.projects[p].tables[i], range);
    Ok(out)
}

/// The merged cells that have a part in a range.
pub(super) fn merged(t: &Table, r: Rect) -> Json {
    t.merges.touching(r).map(|area| area.to_string()).collect()
}

/// Refuses to write something where nobody would see it. What goes below row `body` has rows of
/// its own.
pub(super) fn writable(t: &Table, start: Pos, rows: &Rows, body: u32) -> Result<(), String> {
    for (r, row) in rows.iter().enumerate() {
        for (c, value) in row.iter().enumerate() {
            let at = Pos::new(start.col + c as u32, start.row + r as u32);
            let area = t.area(at);
            let nothing = value.is_null() || value.as_str() == Some("");
            if !nothing && at.row < body && at != area.min {
                return Err(format!(
                    "{at} is a part of the merged cell {area}. Write to {}, or unmerge it with \
                     merge_cells first.",
                    area.min
                ));
            }
        }
    }
    Ok(())
}
