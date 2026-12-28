//! Agents and scripts create the same saved function plots as the inspector.

use super::text_tools::given;
use super::*;
use crate::canvas::charts::{Chart, curves::Function};

pub(super) fn tool() -> Json {
    mcp::tool(
        "create_plot",
        "Add a plot of one to six math functions without moving the person’s view or selection. All functions and ranges must be valid.",
        false,
        &["functions"],
        json!({
            "canvas": {"type":"string", "description":"Canvas id or name. Default: the open canvas."},
            "functions": {"type":"array", "minItems":1, "maxItems":6, "items":{"type":"string","maxLength":500}, "description":"Functions of x, as in evaluate_function: sin(x), x^2 or |x|."},
            "x_range": {"type":"array", "minItems":2, "maxItems":2, "items":{"type":"number","minimum":-1e100,"maximum":1e100}, "description":"Increasing x limits. Default: [-10,10]."},
            "y_range": {"type":"array", "minItems":2, "maxItems":2, "items":{"type":["number","null"],"minimum":-1e100,"maximum":1e100}, "description":"Increasing y limits; null keeps that end automatic. Default: [null,null]."},
            "title": {"type":"string", "description":"Own title; an empty title uses the functions."}
        }),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Args {
    functions: Vec<String>,
    #[serde(default, deserialize_with = "given")]
    canvas: Option<String>,
    #[serde(default, deserialize_with = "given")]
    x_range: Option<[f64; 2]>,
    #[serde(default, deserialize_with = "given")]
    y_range: Option<[Option<f64>; 2]>,
    #[serde(default, deserialize_with = "given")]
    title: Option<String>,
}

fn axis(ends: [Option<f64>; 2]) -> Result<(), String> {
    if ends
        .iter()
        .flatten()
        .any(|v| !v.is_finite() || v.abs() > 1e100)
        || ends[0]
            .zip(ends[1])
            .is_some_and(|(a, b)| b - a <= 1e-9 * a.abs().max(b.abs()))
    {
        return Err(
            "Use an increasing axis range from −1e100 to 1e100, or null for an automatic y end."
                .into(),
        );
    }
    Ok(())
}

pub(super) fn create(s: &mut Canvas, a: Args, who: &str, tx: &mut Tx) -> Reply {
    if !(1..=6).contains(&a.functions.len()) {
        return Err("Give one to six functions of x.".into());
    }
    for text in &a.functions {
        Math::read(text)?;
    }
    if let Some(x) = a.x_range {
        axis(x.map(Some))?;
    }
    if let Some(y) = a.y_range {
        axis(y)?;
    }
    let p = canvas(s, a.canvas.as_deref())?;
    free(s, p, tx)?;
    let mut chart = Chart::curves([0.0; 2]);
    let plot = chart.plot.as_mut().expect("function plot");
    plot.functions = a
        .functions
        .into_iter()
        .map(|text| Function {
            text: text.trim().into(),
        })
        .collect();
    if let Some(x) = a.x_range {
        plot.x = x;
    }
    if let Some(y) = a.y_range {
        plot.y = y;
    }
    chart.title = a.title.filter(|s| !s.trim().is_empty());
    let before = s.project().active;
    s.record();
    let viewport = s.projects[p].logical(s.viewport);
    let project = &mut s.projects[p];
    let pan = project.pan.get();
    let i = project.place_chart(chart, viewport);
    project.pan_to(pan);
    done(s, format!("{who} added a function plot."), before, tx);
    Ok(super::chart_tools::describe(&s.projects[p], i))
}
