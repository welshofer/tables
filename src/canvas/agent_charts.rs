use super::*;
use crate::canvas::charts::{self, Chart, ChartKind, MIN_SIZE};

pub(super) const IMAGE: &str =
    "That id belongs to an image. The person can change it in the inspector.";

pub(super) fn tools() -> Vec<Json> {
    let fields = json!({
        "table": {"type": "string", "description": "Table id or name from list_canvases."},
        "chart": {"type": "string", "description": "Chart id from list_canvases objects."},
        "range": {"type": "string", "description": "One block of cells with the headings, such as A1:D5. Text in its first column names the categories, and every other column with numbers is a series. Default for a new chart: the whole table without a closing total."},
        "kind": {"enum": ["Column", "Bar", "Line", "Area", "Pie", "Donut"], "description": "Default: Column."},
        "stacked": {"type": "boolean", "description": "Column, Bar and Area only. Default: false."},
        "values": {"type": "boolean", "description": "Values beside marks on Column, Bar, Line and Area only. Default: false."},
        "legend": {"type": "boolean", "description": "Column, Bar, Line and Area only. Default: true."},
        "series": {"type": "string", "description": "Numeric column by heading or letter, for pie and donut. Use column:B if a heading conflicts with a letter; reported identifiers can be passed back unchanged. Default: the first visible numeric column."},
        "logarithmic": {"type": "boolean", "description": "Column, Bar, Line and Area only. Equal ratios take equal room on the value axis; values of zero and below aren't shown. Turns stacking off. Default: false."},
        "title": {"type": "string", "description": "Own title; empty uses the table’s name again."},
        "width": {"type": "number", "minimum": MIN_SIZE[0], "maximum": 2000, "description": "In points. Default: enough room for the names of all categories."},
        "height": {"type": "number", "minimum": MIN_SIZE[1], "maximum": 2000}
    });
    // A default is only for a new chart. A change leaves everything else as it is.
    let kept = |mut field: Json| {
        let text = field["description"].as_str().unwrap_or_default();
        let text = text.split(" Default").next().unwrap_or_default().to_owned();
        match text.is_empty() || text.starts_with("Default") {
            true => _ = field.as_object_mut().unwrap().remove("description"),
            false => field["description"] = json!(text),
        }
        field
    };
    [("create_chart", "Add a linked chart in the nearest free place without moving your view or selection.", "table", "table range kind stacked logarithmic values legend series title width height"),
     ("change_chart", "Change a chart by id. Omitted fields stay as they are. A chart without a source needs table to get data again.", "chart", "chart table range kind stacked logarithmic values legend series title width height")]
        .into_iter().map(|(name, description, required, keys)| {
            let field = |key: &str| match name == "change_chart" {
                true => kept(fields[key].clone()),
                false => fields[key].clone(),
            };
            let properties = keys.split_whitespace().map(|key| (key.into(), field(key))).collect::<Map<_, _>>();
            mcp::tool(name, description, false, &[required], Json::Object(properties))
        }).collect()
}

#[derive(Deserialize)]
pub(super) struct Args {
    #[serde(default, deserialize_with = "text")]
    table: Option<String>,
    #[serde(default, deserialize_with = "text")]
    chart: Option<String>,
    #[serde(default, deserialize_with = "text")]
    range: Option<String>,
    #[serde(default, deserialize_with = "text")]
    kind: Option<String>,
    stacked: Option<bool>,
    logarithmic: Option<bool>,
    values: Option<bool>,
    legend: Option<bool>,
    #[serde(default, deserialize_with = "text")]
    series: Option<String>,
    #[serde(default, deserialize_with = "text")]
    title: Option<String>,
    width: Option<f32>,
    height: Option<f32>,
}

/// A size at which every category can have its name.
fn roomy(kind: ChartKind, categories: u32) -> [f32; 2] {
    let [w, h] = charts::SIZE;
    let n = categories as f32;
    match kind {
        ChartKind::Bar => [w.max(520.0), (n * 30.0 + 90.0).clamp(h, 900.0)],
        ChartKind::Pie | ChartKind::Donut => [w, h],
        _ => [(n * 48.0 + 90.0).clamp(w, 1000.0), h.max(300.0)],
    }
}

fn text<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

pub(super) fn describe(p: &Project, i: usize) -> Json {
    let c = &p.charts[i];
    let title = p.chart_title(i);
    let mut out = json!({"id": c.id, "kind": c.kind.title().trim_end_matches(" chart"),
        "title": title, "summary": title.chars().take(80).collect::<String>()});
    if let Some(plot) = &c.plot {
        out["functions"] = json!(plot.functions.iter().map(|f| &f.text).collect::<Vec<_>>());
        out["x_range"] = json!(plot.x);
        out["y_range"] = json!(plot.y);
    } else if let Some(image) = &c.image {
        out["file"] = json!(image.name);
        out["description"] = json!(image.description);
        out["position"] = json!(c.position.get());
        out["size"] = json!(c.size);
        out["pixels"] = json!(image.size);
        out["opacity"] = json!(image.opacity);
    } else if c.kind == ChartKind::Text {
        out["text"] = json!(c.title.as_deref().unwrap_or_default());
        out["size"] = json!(c.style.points());
        out["bold"] = json!(c.style.bold);
    } else if !c.unlinked {
        out["table"] = json!(p.tables[c.table].id);
        out["range"] = json!(c.range.to_string());
        if !c.left_out.is_empty() {
            let columns: Vec<_> = c.left_out.iter().map(|&col| col_name(col)).collect();
            out["left_out"] = json!(columns);
        }
        let radial = matches!(c.kind, ChartKind::Pie | ChartKind::Donut);
        if !radial {
            if c.kind != ChartKind::Line {
                out["stacked"] = json!(c.stacked);
            }
            if c.logs() != [false; 2] {
                out["logarithmic"] = json!(c.logs()[1]);
            }
            out["values"] = json!(c.values);
            out["legend"] = json!(c.legend);
        }
        let series = if radial {
            charts::shown_series(p, c)
        } else {
            c.series
        };
        out["series"] = series.map_or(Json::Null, |col| {
            let letter = col_name(col);
            json!(if column(p, c.table, &letter).ok() == Some(col) {
                letter
            } else {
                format!("column:{letter}")
            })
        });
    } else {
        out["unlinked"] = json!(true);
    }
    out["locked"] = json!(c.locked);
    let layer = crate::canvas::layers::Layer::Chart(c.id);
    out["frame"] = super::objects::describe(p, layer);
    if let Some(shape) = c.shape {
        out["shape"] = json!(shape.kind.title());
    }
    out
}

pub(super) fn object(s: &Canvas, id: &str) -> Result<(usize, usize), String> {
    s.projects
        .iter()
        .enumerate()
        .find_map(|(p, project)| {
            project
                .charts
                .iter()
                .position(|c| c.id.to_string() == id)
                .map(|i| (p, i))
        })
        .ok_or_else(|| {
            "There is no chart or text box with that id. Call list_canvases for ids.".into()
        })
}

pub(super) fn call(s: &mut Canvas, tool: &str, a: Args, who: &str, tx: &mut Tx) -> Reply {
    let mut target = None;
    let p = if tool == "create_chart" {
        find(s, a.table.as_deref().ok_or("Give the table’s name or id.")?)?.0
    } else {
        let id = a
            .chart
            .as_deref()
            .ok_or("Give a chart id from list_canvases objects.")?;
        let (p, i) = object(s, id)?;
        if s.projects[p].charts[i].locked {
            return Err(crate::canvas::locks::LOCKED.into());
        }
        if s.projects[p].charts[i].kind == ChartKind::Text {
            return Err("That id belongs to a text box. Use change_text.".into());
        }
        if s.projects[p].charts[i].plot.is_some() {
            return Err("That id belongs to a function plot. Edit it in the inspector.".into());
        }
        if s.projects[p].charts[i].image.is_some() {
            return Err(IMAGE.into());
        }
        target = Some(i);
        p
    };
    free(s, p, tx)?;
    let mut c = match target {
        Some(i) => s.projects[p].charts[i].clone(),
        None => {
            let i = find(s, a.table.as_deref().unwrap())?.1;
            Chart::new(i, charts::default_range(&s.projects[p].tables[i]), [0.0; 2])
        }
    };
    if c.unlinked
        && a.table.is_none()
        && (a.range.is_some() || a.series.is_some() || a.kind.is_some())
    {
        return Err("Give a table to choose data for a chart without a source.".into());
    }
    if a.table.is_some() || a.range.is_some() {
        let (owner, table) = match &a.table {
            Some(name) => find(s, name)?,
            None => (p, c.table),
        };
        if owner != p {
            return Err("A chart’s table must be on the same canvas.".into());
        }
        let t = &s.projects[p].tables[table];
        let range = match &a.range {
            Some(range) => exact(t, range)?,
            None if table != c.table || c.unlinked => charts::default_range(t),
            None => c.range,
        };
        c.set_source(table, range, t.covered(range));
    }
    let changing_data = target.is_none()
        || a.table.is_some()
        || a.range.is_some()
        || a.kind.is_some()
        || a.series.is_some();
    if let Some(kind) = &a.kind {
        c.kind = from(json!(kind.to_ascii_lowercase()))?;
    }
    if let Some(series) = &a.series {
        if !matches!(c.kind, ChartKind::Pie | ChartKind::Donut) {
            return Err(
                "Use series only for Pie and Donut charts, where it chooses the values.".into(),
            );
        }
        let available = charts::numeric_series(&s.projects[p], &c);
        if available.is_empty() {
            return Err(
                "There are no visible numbers to show. Choose a range containing numbers.".into(),
            );
        }
        c.series = Some(
            Some(column(&s.projects[p], c.table, series)?)
                .filter(|col| available.contains(col))
                .ok_or_else(|| {
                    format!(
                        "For series, choose {}.",
                        available
                            .iter()
                            .map(|col| col_name(*col))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                })?,
        );
    }
    if c.kind == ChartKind::Function {
        return Err("Use Insert → Function Plot to add a function plot.".into());
    }
    if matches!(c.kind, ChartKind::Pie | ChartKind::Donut)
        && (a.stacked.is_some()
            || a.logarithmic.is_some()
            || a.values.is_some()
            || a.legend.is_some())
    {
        return Err(
            "Pie and Donut charts do not support stacked, logarithmic, values or legend settings."
                .into(),
        );
    }
    if a.stacked == Some(true) && a.logarithmic == Some(true) {
        return Err(
            "Choose stacked or logarithmic. Stacked values can’t be read on a logarithmic axis."
                .into(),
        );
    }
    if c.kind == ChartKind::Line && a.stacked.is_some() {
        return Err("Only Column, Bar and Area charts can be stacked.".into());
    }
    if let Some(on) = a.stacked {
        c.stacked = on;
        c.logarithmic[1] &= !on;
    }
    if let Some(on) = a.logarithmic {
        c.set_logarithmic(1, on);
    }
    if let Some(on) = a.values {
        c.values = on;
    }
    if let Some(on) = a.legend {
        c.legend = on;
    }
    if let Some(title) = a.title {
        c.title = Some(title).filter(|s| !s.trim().is_empty());
    }
    if target.is_none() {
        c.size = roomy(c.kind, c.range.rows().saturating_sub(1));
    }
    if a.width.is_some() || a.height.is_some() {
        c.size = [a.width.unwrap_or(c.size[0]), a.height.unwrap_or(c.size[1])];
    }
    if changing_data && !c.unlinked && !charts::has_numbers(&s.projects[p], &c) {
        return Err(if matches!(c.kind, ChartKind::Pie | ChartKind::Donut) {
            "Pie and Donut charts need positive numbers. Choose another range or series."
        } else {
            "There are no visible numbers to show. Choose a range containing numbers."
        }
        .into());
    }
    if target.is_some_and(|i| c.same(&s.projects[p].charts[i])) {
        return Err("Nothing changed. Choose a title, kind, table, range or chart option.".into());
    }
    let what = if c.unlinked {
        "a chart".into()
    } else {
        format!("a chart of “{}”", s.projects[p].tables[c.table].name)
    };
    let before = s.project().active;
    s.record();
    let viewport = s.projects[p].logical(s.viewport);
    let project = &mut s.projects[p];
    let pan = project.pan.get();
    let i = match target {
        Some(i) => {
            project.charts[i] = c;
            i
        }
        None => project.place_chart(c, viewport),
    };
    project.pan_to(pan);
    let verb = if target.is_some() { "changed" } else { "added" };
    done(s, format!("{who} {verb} {what}."), before, tx);
    Ok(describe(&s.projects[p], i))
}
