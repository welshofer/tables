//! Pictures use the same table and chart views without saving, editing or opening a window.

use super::{Canvas, agent, charts::ChartKind, layers::Layer, view};
use crate::mcp;
use base64::Engine;
use rune::{Env, Runtime, Tx};
use serde::Deserialize;
use serde_json::{Value as Json, json};
use uuid::Uuid;

#[derive(Clone, Copy)]
pub(super) enum Target {
    Canvas,
    Table(Uuid),
    Chart(Uuid),
}

impl Target {
    pub(super) fn includes(self, layer: Layer) -> bool {
        match (self, layer) {
            (Self::Canvas, _) => true,
            (Self::Table(id), Layer::Table(other)) | (Self::Chart(id), Layer::Chart(other)) => {
                id == other
            }
            _ => false,
        }
    }
}

pub(super) fn tool() -> Json {
    mcp::tool(
        "show_canvas",
        "Show a fitted PNG of a canvas, table, chart or image, using the app’s real views without opening a window or changing data, view or undo. Give at most one selector; omitted selectors use the open canvas. Large canvases use the app’s overview. Width and height are pixels.",
        true,
        &[],
        json!({
            "canvas": {"type":"string","description":"Canvas id or unique name from list_canvases."},
            "table": {"type":"string","description":"Table id or name from list_canvases."},
            "chart": {"type":"string","description":"Chart or image id from list_canvases objects; not a text-box id."},
            "width": {"type":"integer","minimum":200,"maximum":1600,"description":"Default: 1280."},
            "height": {"type":"integer","minimum":200,"maximum":1200,"description":"Default: 720."}
        }),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Args {
    #[serde(default, deserialize_with = "given")]
    canvas: Option<String>,
    #[serde(default, deserialize_with = "given")]
    table: Option<String>,
    #[serde(default, deserialize_with = "given")]
    chart: Option<String>,
    #[serde(default = "width")]
    width: u32,
    #[serde(default = "height")]
    height: u32,
}

fn given<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}
fn width() -> u32 {
    1280
}
fn height() -> u32 {
    720
}

pub(super) fn show(s: &Canvas, a: Args, tx: &Tx) -> Result<Json, String> {
    if [a.canvas.is_some(), a.table.is_some(), a.chart.is_some()]
        .into_iter()
        .filter(|b| *b)
        .count()
        > 1
    {
        return Err("Choose only one canvas, table or chart.".into());
    }
    if !(200..=1600).contains(&a.width) || !(200..=1200).contains(&a.height) {
        return Err("Use a width from 200 to 1600 and a height from 200 to 1200 pixels.".into());
    }
    let (p, target, id, name) = if let Some(table) = a.table {
        let (p, i) = agent::find(s, &table)?;
        let table = &s.projects[p].tables[i];
        (p, Target::Table(table.id), table.id, table.name.clone())
    } else if let Some(chart) = a.chart {
        let id = chart
            .parse::<Uuid>()
            .map_err(|_| "Use a chart id from list_canvases objects.")?;
        let (p, i) = s
            .projects
            .iter()
            .enumerate()
            .find_map(|(p, project)| {
                project
                    .charts
                    .iter()
                    .position(|c| c.id == id)
                    .map(|i| (p, i))
            })
            .ok_or("There is no chart with that id. Read list_canvases again.")?;
        if s.projects[p].charts[i].kind == ChartKind::Text {
            return Err("That is a text box. Show its canvas instead.".into());
        }
        (p, Target::Chart(id), id, s.projects[p].chart_title(i))
    } else {
        let p = agent::canvas(s, a.canvas.as_deref())?;
        (
            p,
            Target::Canvas,
            s.projects[p].id,
            s.projects[p].name.clone(),
        )
    };
    agent::free(s, p, tx)?;
    if s.chart_data.is_some() {
        return Err("Finish or close the chart’s data preview before showing a picture.".into());
    }
    let mut copy = s
        .agent_preview()
        .map_err(|_| "The canvas couldn’t be prepared for a picture.")?;
    copy.current = p;
    copy.chart_data = None;
    copy.picture = Some(target);
    copy.initial_layout = false;
    copy.window = (a.width as f32, a.height as f32);
    copy.viewport = [a.width as f32, a.height as f32];
    let project = copy.project();
    let bounds = project
        .layer_order()
        .into_iter()
        .filter(|layer| target.includes(*layer))
        .map(|layer| match layer {
            Layer::Table(id) => {
                let t = project.tables.iter().find(|t| t.id == id).unwrap();
                (t.position.get(), t.size())
            }
            Layer::Chart(id) => {
                let c = project.charts.iter().find(|c| c.id == id).unwrap();
                (c.position.get(), c.size)
            }
        })
        .fold(
            [
                f32::INFINITY,
                f32::INFINITY,
                f32::NEG_INFINITY,
                f32::NEG_INFINITY,
            ],
            |b, ([x, y], [w, h])| [b[0].min(x), b[1].min(y), b[2].max(x + w), b[3].max(y + h)],
        );
    let [left, top, right, bottom] = bounds;
    let scale = ((a.width as f32 - 32.0) / (right - left).max(1.0))
        .min((a.height as f32 - 32.0) / (bottom - top).max(1.0))
        .min(super::MAX_ZOOM);
    if !bounds.iter().all(|n| n.is_finite()) || scale < super::MIN_ZOOM {
        return Err("These objects are too far apart to fit. Choose a table or chart.".into());
    }
    copy.project_mut().zoom = scale;
    copy.project().pan.set([
        (a.width as f32 / scale - (right - left)) / 2.0 - left,
        (a.height as f32 / scale - (bottom - top)) / 2.0 - top,
    ]);
    // A headless App switches the process’s credential store. A plain Runtime does not.
    let mut rt = Runtime::new(
        copy,
        view::view,
        (a.width as f32, a.height as f32),
        Env::new(false, 1.0),
    );
    s.images.patiently(|| {
        rt.frame(0.0);
        rt.frame(0.1);
    });
    let gpu = rune::render::Gpu::try_new(rune::render::Gpu::instance(), None)
        .map_err(|_| "The graphics device couldn’t make a picture. Try again later.")?;
    let mut renderer = make_renderer(&gpu, rune::render::OFFSCREEN_FORMAT)?;
    let pixels = renderer
        .capture_subtree_pixels(&gpu.device, &gpu.queue, &mut rt, "agent-picture")
        .map_err(|_| "The canvas picture couldn’t be rendered.")?;
    let png = pixels
        .to_png()
        .map_err(|_| "The canvas picture couldn’t be encoded.")?;
    if png.len() > 4 * 1024 * 1024 {
        return Err("The picture is too large. Choose a smaller size.".into());
    }

    Ok(
        json!({"id":id,"name":name,"width":a.width,"height":a.height,
        "overview":scale < super::layout::GRID_ZOOM,"mimeType":"image/png",
        "data":base64::engine::general_purpose::STANDARD.encode(png)}),
    )
}

pub(super) fn make_renderer(
    gpu: &rune::render::Gpu,
    format: rune::wgpu::TextureFormat,
) -> Result<rune::render::Renderer, String> {
    rune::render::Renderer::try_new(&gpu.device, format)
        .map_err(|_| "The picture renderer couldn’t be initialized. Try again later.".into())
}
