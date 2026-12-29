use super::*;
use crate::canvas::menus;
use crate::engine::{Tint, sheet::column_width};
use std::collections::BTreeMap;

pub(super) fn tool() -> Json {
    mcp::tool(
        "format_table",
        "Change a table’s name, headers, footer, alternating rows, gridlines, color, widths or frozen headers. Omitted fields stay as they are. Pivot headings and cells remain fixed; no change is an error.",
        false,
        &["table"],
        json!({
            "table": {"type": "string", "description": "Table id or name from list_canvases."},
            "name": {"type": "string", "description": "Unique on its canvas, ignoring case. Formulas follow the new name."},
            "header_row": {"type": "boolean"}, "header_column": {"type": "boolean"}, "footer_row": {"type": "boolean", "description": "A footer needs at least two rows. Ordinary data in the last row stays; a new empty footer is added below it."},
            "alternating_rows": {"type": "boolean"}, "grid_lines": {"type": "boolean"},
            "freeze_row": {"type": "boolean", "description": "Freeze the first row."},
            "freeze_column": {"type": "boolean", "description": "Freeze the first column."},
            "color": {"enum": Tint::ALL.map(Tint::name)},
            "widths": {"type": "object", "additionalProperties": {"oneOf": [{"type": "number", "minimum": 32, "maximum": 800}, {"enum": ["fit"]}]}, "description": "Widths in points by column heading or letter, 32 to 800, or fit to contents: {\"A\": 180, \"C\": \"fit\"}. Use column:B if a heading conflicts with a letter. Give one width per column."}
        }),
    )
}

#[derive(Deserialize)]
pub(super) struct Settings {
    table: String,
    #[serde(default, deserialize_with = "given_name")]
    name: Option<String>,
    header_row: Option<bool>,
    header_column: Option<bool>,
    footer_row: Option<bool>,
    alternating_rows: Option<bool>,
    grid_lines: Option<bool>,
    freeze_row: Option<bool>,
    freeze_column: Option<bool>,
    color: Option<Tint>,
    #[serde(default)]
    widths: BTreeMap<String, Json>,
}

fn given_name<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

pub(super) fn apply(s: &mut Canvas, a: Settings, who: &str, tx: &mut Tx) -> Reply {
    let (p, i) = find(s, &a.table)?;
    free(s, p, tx)?;
    let project = &s.projects[p];
    let t = &project.tables[i];
    if a.footer_row == Some(true) && t.rows < 2 {
        return Err("A footer needs at least two rows.".into());
    }
    if t.pivot.is_some()
        && (a.header_row.is_some() || a.header_column.is_some() || a.footer_row.is_some())
    {
        return Err("A pivot table’s headings and footer follow its fields.".into());
    }
    if let Some(on) = a.footer_row {
        t.footer_growth(on)?;
    }
    let settings = [
        ("header", a.header_row),
        ("header-col", a.header_column),
        ("footer", a.footer_row),
    ];
    let settings = settings.into_iter().filter_map(|(id, on)| Some((id, on?)));
    if t.is_cut_by(&settings.collect::<Vec<_>>()) {
        return Err(crate::canvas::merges::HALF.into());
    }
    if let Some(name) = &a.name
        && let Some(error) = project.table_name_error(i, name)
    {
        return Err(error.into());
    }
    let mut widths = vec![];
    for (name, width) in a.widths {
        let col = column(project, i, &name)?;
        if widths.iter().any(|(other, _)| *other == col) {
            return Err("Give one width per column; A and a are the same column.".into());
        }
        let width = match (width.as_str(), width.as_f64()) {
            (Some("fit"), _) => None,
            (_, Some(w)) if (32.0..=800.0).contains(&w) => Some(w as f32),
            _ => return Err("A width is 32 to 800 points, or fit.".into()),
        };
        widths.push((col, width));
    }
    let settings = [
        ("header", a.header_row),
        ("header-col", a.header_column),
        ("footer", a.footer_row),
        ("banded", a.alternating_rows),
        ("gridlines", a.grid_lines),
        ("freeze-row", a.freeze_row),
        ("freeze-col", a.freeze_column),
    ];
    let hidden: Vec<_> = widths
        .iter()
        .filter(|(col, _)| !t.col_visible(*col))
        .map(|(col, _)| col_name(*col))
        .collect();
    let changed = a.name.as_deref().is_some_and(|name| name.trim() != t.name)
        || a.color.is_some_and(|color| color != t.tint)
        || settings
            .iter()
            .any(|(id, on)| on.is_some_and(|on| menus::setting(id).unwrap().0(t) != on))
        || widths.iter().any(|&(col, w)| {
            t.col_visible(col)
                && t.sheet.width(col)
                    != column_width(w.unwrap_or_else(|| project.fitted_width(i, col)))
        });
    if !changed {
        if !hidden.is_empty() {
            return Err(format!(
                "Nothing changed. Columns {} are hidden; show them to set their widths.",
                hidden.join(", ")
            ));
        }
        return Err(
            "Nothing changed. Choose a name, table style, widths or frozen headers.".into(),
        );
    }
    let before = s.project().active;
    s.record();
    let project = &mut s.projects[p];
    if let Some(name) = a.name {
        project.rename_table(i, name.trim());
    }
    for (id, on) in settings {
        if let Some(on) = on {
            if id == "footer" {
                project.set_footers(&[i], on)?;
            } else {
                menus::setting(id).unwrap().1(&mut project.tables[i], on);
            }
        }
    }
    if let Some(color) = a.color {
        project.tables[i].tint = color;
    }
    project.refresh();
    for (col, width) in widths {
        if project.tables[i].col_visible(col) {
            let width = width.unwrap_or_else(|| project.fitted_width(i, col));
            project.tables[i].sheet.set_width(col, width);
        }
    }
    project.fit_rows();
    let name = project.tables[i].name.clone();
    done(
        s,
        format!("{who} formatted the table “{name}”."),
        before,
        tx,
    );
    let mut reply = report(s, p, i, None, &[]);
    let t = &s.projects[p].tables[i];
    reply["now"] = json!({"header_row": t.sheet.header, "header_column": t.header_col, "footer_row": t.footer,
        "freeze_row": t.freeze_row, "freeze_column": t.freeze_col, "alternating_rows": t.banded,
        "gridlines": t.gridlines, "color": t.tint.name()});
    if !hidden.is_empty() {
        reply["hidden_columns"] = json!(hidden);
    }
    Ok(reply)
}
