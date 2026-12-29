use super::*;
use crate::canvas::charts::{Chart, ChartKind};

pub(super) fn tools() -> Vec<Json> {
    let fields = json!({
        "canvas": {"type": "string", "description": "Canvas id or name. Default: the open canvas."},
        "text_box": {"type": "string", "description": "Text-box id from list_canvases objects. For a chart, use change_chart."},
        "text": {"type": "string", "description": "Words in the text box."},
        "title": {"type": "string", "description": "The same words; give either text or title, not both."},
        "size": {"type": "integer", "minimum": 6, "maximum": 96, "description": "Text size in points. Default: 20."},
        "bold": {"type": "boolean", "description": "Bold text. Default: false."},
        "x": {"type": "number", "minimum": 0, "description": "Its place in points from the left. Default: the nearest free place."},
        "y": {"type": "number", "minimum": 0, "description": "From the top."},
        "width": {"type": "number", "minimum": 40, "maximum": 4000, "description": "Longer text breaks into lines. Its height follows."}
    });
    [("create_text", "Add a text box for a heading or explanation without moving the person’s view, selection or inspector.", "", "canvas text title size bold x y width"),
     ("change_text", "Change a text box by id. Omitted fields stay as they are; no change is an error. Use change_chart for charts.", "text_box", "text_box text title size bold width")]
        .into_iter().map(|(name, description, required, keys)| {
            let field = |key: &str| {
                let mut field = fields[key].clone();
                if name == "change_text" && let Some(text) = field["description"].as_str() {
                    field["description"] = json!(text.split(" Default").next());
                }
                field
            };
            let properties = keys.split_whitespace().map(|key| (key.into(), field(key))).collect::<Map<_, _>>();
            let required: Vec<_> = (!required.is_empty()).then_some(required).into_iter().collect();
            mcp::tool(name, description, false, &required, Json::Object(properties))
        }).collect()
}

#[derive(Deserialize)]
pub(super) struct Args {
    #[serde(default, deserialize_with = "given")]
    canvas: Option<String>,
    #[serde(default, deserialize_with = "given")]
    text_box: Option<String>,
    #[serde(default, deserialize_with = "given")]
    text: Option<String>,
    #[serde(default, deserialize_with = "given")]
    title: Option<String>,
    #[serde(default, deserialize_with = "given")]
    size: Option<u8>,
    #[serde(default, deserialize_with = "given")]
    bold: Option<bool>,
    x: Option<f32>,
    y: Option<f32>,
    width: Option<f32>,
}

pub(super) fn given<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

pub(super) fn call(s: &mut Canvas, tool: &str, a: Args, who: &str, tx: &mut Tx) -> Reply {
    let mut target = None;
    let p = if tool == "create_text" {
        if a.text.is_none() && a.title.is_none() {
            return Err("Give the text for a text box.".into());
        }
        canvas(s, a.canvas.as_deref())?
    } else {
        let id = a
            .text_box
            .as_deref()
            .ok_or("Give a text-box id from list_canvases objects.")?;
        let (p, i) = super::chart_tools::object(s, id)?;
        if s.projects[p].charts[i].locked {
            return Err(crate::canvas::locks::LOCKED.into());
        }
        if s.projects[p].charts[i].image.is_some() {
            return Err(super::chart_tools::IMAGE.into());
        }
        if s.projects[p].charts[i].kind != ChartKind::Text {
            return Err("That id belongs to a chart. Use change_chart.".into());
        }
        target = Some(i);
        p
    };
    free(s, p, tx)?;
    if target.is_some_and(|i| {
        s.projects[p].charts[i]
            .shape
            .is_some_and(|s| !s.kind.closed())
    }) && (a.text.is_some() || a.title.is_some())
    {
        return Err("This shape doesn’t contain text.".into());
    }
    if a.text.is_some() && a.title.is_some() {
        return Err("Give either text or title for a text box, not both.".into());
    }
    let mut c = match target {
        Some(i) => s.projects[p].charts[i].clone(),
        None => Chart::words([0.0; 2]),
    };
    if let Some(text) = a.text.or(a.title) {
        c.title = Some(text).filter(|s| !s.trim().is_empty());
    }
    if let Some(size) = a.size
        && size != c.style.points()
    {
        c.style.size = (size != crate::engine::TEXT_SIZE).then_some(size);
    }
    if let Some(bold) = a.bold {
        c.style.bold = bold;
    }
    if let Some(width) = a.width {
        c.size[0] = width.clamp(40.0, 4_000.0);
    }
    if target.is_some_and(|i| c.same(&s.projects[p].charts[i])) {
        return Err("Nothing changed. Choose text, size, bold or width.".into());
    }
    c.fit();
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
        None if a.x.is_some() || a.y.is_some() => {
            c.position
                .set([a.x.unwrap_or(0.0), a.y.unwrap_or(0.0)].map(|v| v.max(0.0)));
            project.push_chart(c);
            project.charts.len() - 1
        }
        None => project.place_chart(c, viewport),
    };
    project.pan_to(pan);
    let verb = if target.is_some() { "changed" } else { "added" };
    done(s, format!("{who} {verb} a text box."), before, tx);
    Ok(super::chart_tools::describe(&s.projects[p], i))
}
