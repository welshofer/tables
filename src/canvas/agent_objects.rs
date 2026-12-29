use super::*;
use crate::canvas::charts::{Chart, ChartKind, MIN_SIZE};
use crate::canvas::layers::Layer;
use crate::canvas::layout::GAP;
use crate::canvas::locks::LOCKED;
use crate::canvas::shapes::{Kind, Spec};
use crate::engine::Tint;
use uuid::Uuid;

const LARGEST: f32 = 4_000.0;
const KINDS: [(&str, Kind); 5] = [
    ("rectangle", Kind::Rectangle),
    ("rounded_rectangle", Kind::RoundedRectangle),
    ("oval", Kind::Oval),
    ("line", Kind::Line),
    ("arrow", Kind::Arrow),
];

pub(super) fn tools() -> Vec<Json> {
    let canvas =
        json!({"type": "string", "description": "Canvas id or name. Default: the open canvas."});
    let objects = json!({"type": "array", "minItems": 1, "items": {"type": "string"},
        "description": "Ids from list_canvases, or names of tables. All on one canvas."});
    let mut some = objects.clone();
    some["description"] = json!(
        "Ids from list_canvases, or names of tables. All on one canvas. Default: everything on it."
    );
    let place = json!({"type": "number", "minimum": 0});
    let side = json!({"type": "number", "minimum": 20, "maximum": LARGEST});
    let tint = |what: &str| json!({"enum": Tint::ALL.map(Tint::name), "description": what});
    let width = json!({"type": "integer", "minimum": 1, "maximum": 12, "description": "Of its line, in points."});
    vec![
        mcp::tool(
            "arrange_objects",
            "Move, align, resize, layer or lock tables, charts, text boxes, shapes and images. \
             Every object’s frame in points is in list_canvases; 0,0 is the top left corner, and \
             nothing goes beyond it. Several of these work in one call: first the size, then tidy, \
             align and distribute, then the place. Keep about 32 points between objects.",
            false,
            &[],
            json!({
                "canvas": canvas, "objects": some,
                "tidy": {"type": "boolean", "description": "Put them side by side without overlaps, in the order given. What goes beyond about 1,600 points begins a new row."},
                "columns": {"type": "integer", "minimum": 1, "maximum": 50, "description": "With tidy: exactly so many side by side; 1 puts them below each other."},
                "align": {"enum": ["left", "center", "right", "top", "middle", "bottom"], "description": "Along the edges or the middle of all of them together."},
                "distribute": {"enum": ["horizontally", "vertically"], "description": "The same space between them."},
                "x": {"type": "number", "minimum": 0, "description": "Where the left edge of all of them together goes. They keep their distances."}, "y": place,
                "next_to": {"type": "string", "description": "Instead of x and y: the object to put them beside."},
                "side": {"enum": ["right", "left", "above", "below"], "description": "With next_to. Default: right."},
                "width": side, "height": side,
                "layer": {"enum": ["front", "back"]},
                "locked": {"type": "boolean", "description": "Locked objects can’t be moved or changed until they are unlocked."}
            }),
        ),
        mcp::tool(
            "create_shape",
            "Add a shape, in the nearest free place unless x and y say where. All but lines and arrows can have text in them.",
            false,
            &["kind"],
            json!({
                "canvas": canvas, "kind": {"enum": KINDS.map(|(name, _)| name)},
                "text": {"type": "string"}, "fill": tint("A pale tone of this color. Default: Blue."), "line": tint("Its outline, in the strong tone. Default: Blue."),
                "line_width": width, "x": place, "y": place, "width": side, "height": side
            }),
        ),
        mcp::tool(
            "change_object",
            "Change the look of a shape, a text box or an image. Omitted fields stay as they are. Words change with change_text and charts with change_chart.",
            false,
            &["object"],
            json!({
                "object": {"type": "string", "description": "Id from list_canvases."},
                "fill": tint("For shapes and text boxes."), "no_fill": {"type": "boolean"},
                "color": tint("Of the text."), "line": tint("The outline of a shape."), "line_width": width,
                "description": {"type": "string", "description": "For an image: what it shows, for people who can’t see it."},
                "opacity": {"type": "integer", "minimum": 10, "maximum": 100, "description": "For an image, in percent."}
            }),
        ),
        mcp::tool(
            "delete_objects",
            "Delete tables, charts, text boxes, shapes or images. The reply says what still used a deleted table. Delete only what the person asked to delete.",
            false,
            &["objects"],
            json!({"objects": objects}),
        ),
    ]
}

pub(super) fn frame(p: &Project, layer: Layer) -> [f32; 4] {
    let ([x, y], [w, h]) = match layer {
        Layer::Table(id) => {
            let t = p.tables.iter().find(|t| t.id == id).expect("table");
            (t.position.get(), t.size())
        }
        Layer::Chart(id) => {
            let c = p.charts.iter().find(|c| c.id == id).expect("object");
            (c.position.get(), c.size)
        }
    };
    [x, y, w, h]
}

pub(super) fn describe(p: &Project, layer: Layer) -> Json {
    let [x, y, width, height] = frame(p, layer).map(f32::round);
    json!({"x": x, "y": y, "width": width, "height": height})
}

fn put(p: &mut Project, layer: Layer, at: [f32; 2]) {
    let at = at.map(|v| v.max(0.0).round());
    match layer {
        Layer::Table(id) => {
            let table = p.tables.iter().find(|t| t.id == id);
            table.expect("table").position.set(at);
        }
        Layer::Chart(id) => {
            let object = p.charts.iter().find(|c| c.id == id);
            object.expect("object").position.set(at);
        }
    }
}

fn locked(p: &Project, layer: Layer) -> bool {
    match layer {
        Layer::Table(id) => p.tables.iter().any(|t| t.id == id && t.locked),
        Layer::Chart(id) => p.charts.iter().any(|c| c.id == id && c.locked),
    }
}

/// An object by its id, or a table by its name.
fn object(s: &Canvas, name: &str) -> Result<(usize, Layer), String> {
    if let Ok(id) = name.parse::<Uuid>()
        && let Some(p) = s
            .projects
            .iter()
            .position(|p| p.charts.iter().any(|c| c.id == id))
    {
        return Ok((p, Layer::Chart(id)));
    }
    let (p, i) = find(s, name)
        .map_err(|_| format!("There is no object {name:?}. Call list_canvases for ids."))?;
    Ok((p, Layer::Table(s.projects[p].tables[i].id)))
}

fn objects(s: &Canvas, names: &[String]) -> Result<(usize, Vec<Layer>), String> {
    let mut out = vec![];
    let mut at = None;
    for name in names {
        let (p, layer) = object(s, name)?;
        if *at.get_or_insert(p) != p {
            return Err("These objects are on different canvases. Use one call for each.".into());
        }
        if !out.contains(&layer) {
            out.push(layer);
        }
    }
    let p = at.ok_or("Give at least one object.")?;
    Ok((p, out))
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Args {
    canvas: Option<String>,
    objects: Vec<String>,
    object: Option<String>,
    tidy: bool,
    columns: Option<usize>,
    align: Option<String>,
    distribute: Option<String>,
    x: Option<f32>,
    y: Option<f32>,
    next_to: Option<String>,
    side: Option<String>,
    width: Option<f32>,
    height: Option<f32>,
    layer: Option<String>,
    locked: Option<bool>,
    kind: Option<String>,
    text: Option<String>,
    fill: Option<String>,
    no_fill: bool,
    color: Option<String>,
    line: Option<String>,
    line_width: Option<u8>,
    description: Option<String>,
    opacity: Option<u8>,
}

fn tint(name: &Option<String>) -> Option<Tint> {
    let name = name.as_deref()?;
    Tint::ALL.into_iter().find(|tint| tint.name() == name)
}

pub(super) fn call(s: &mut Canvas, tool: &str, a: Args, who: &str, tx: &mut Tx) -> Reply {
    match tool {
        "arrange_objects" => arrange(s, a, who, tx),
        "create_shape" => shape(s, a, who, tx),
        "change_object" => change(s, a, who, tx),
        _ => delete(s, a, who, tx),
    }
}

fn resize(c: &mut Chart, width: Option<f32>, height: Option<f32>) {
    let old = c.size;
    let least = match c.kind {
        ChartKind::Text | ChartKind::Image => [20.0; 2],
        _ => MIN_SIZE,
    };
    let given = [width, height];
    for (axis, new) in given.into_iter().enumerate() {
        if let Some(new) = new {
            c.size[axis] = new.clamp(least[axis], LARGEST);
        }
    }
    // One side of an image brings the other one along.
    if c.image.as_ref().is_some_and(|image| image.constrained) {
        match given {
            [Some(_), None] => c.size[1] = old[1] * c.size[0] / old[0],
            [None, Some(_)] => c.size[0] = old[0] * c.size[1] / old[1],
            _ => {}
        }
    }
    if c.kind == ChartKind::Text && c.shape.is_none() {
        c.fit();
    }
}

/// Where frames go. The first two numbers of each are its place, the others its size.
fn arranged(frames: &[[f32; 4]], a: &Args, room: f32) -> Vec<[f32; 2]> {
    let mut at: Vec<[f32; 2]> = frames.iter().map(|f| [f[0], f[1]]).collect();
    let size = |i: usize| [frames[i][2], frames[i][3]];
    let edge = |at: &[[f32; 2]], axis: usize| {
        let low = at.iter().map(|p| p[axis]).fold(f32::INFINITY, f32::min);
        let ends = at.iter().enumerate().map(|(i, p)| p[axis] + size(i)[axis]);
        (low, ends.fold(f32::NEG_INFINITY, f32::max))
    };
    if a.tidy {
        let (left, top) = (edge(&at, 0).0, edge(&at, 1).0);
        let (mut x, mut y, mut tall) = (0.0, top, 0.0_f32);
        for (i, place) in at.iter_mut().enumerate() {
            let full = a
                .columns
                .map_or(x + size(i)[0] > room, |n| i % n.max(1) == 0);
            if x > 0.0 && full {
                (x, y, tall) = (0.0, y + tall + GAP, 0.0);
            }
            *place = [left + x, y];
            x += size(i)[0] + GAP;
            tall = tall.max(size(i)[1]);
        }
    }
    if let Some(how) = a.align.as_deref() {
        let axis = usize::from(matches!(how, "top" | "middle" | "bottom"));
        let (low, high) = edge(&at, axis);
        for (i, place) in at.iter_mut().enumerate() {
            let free = high - low - size(i)[axis];
            place[axis] = low
                + match how {
                    "left" | "top" => 0.0,
                    "center" | "middle" => free / 2.0,
                    _ => free,
                };
        }
    }
    if let Some(how) = a.distribute.as_deref()
        && at.len() > 1
    {
        let axis = usize::from(how == "vertically");
        let (low, high) = edge(&at, axis);
        let taken: f32 = (0..at.len()).map(|i| size(i)[axis]).sum();
        let gap = (high - low - taken) / (at.len() - 1) as f32;
        // Where there isn't room for it, they spread out from the first one.
        let gap = if gap < 0.0 { GAP } else { gap };
        let mut order: Vec<_> = (0..at.len()).collect();
        order.sort_by(|&i, &j| at[i][axis].total_cmp(&at[j][axis]));
        let mut next = low;
        for i in order {
            at[i][axis] = next;
            next += size(i)[axis] + gap;
        }
    }
    at
}

fn arrange(s: &mut Canvas, a: Args, who: &str, tx: &mut Tx) -> Reply {
    let (p, chosen) = match a.objects.is_empty() {
        true => {
            let p = canvas(s, a.canvas.as_deref())?;
            (p, s.projects[p].layer_order())
        }
        false => objects(s, &a.objects)?,
    };
    free(s, p, tx)?;
    let unlocking = a.locked == Some(false);
    if !unlocking && chosen.iter().any(|&layer| locked(&s.projects[p], layer)) {
        return Err(LOCKED.into());
    }
    let beside = match &a.next_to {
        Some(name) => {
            let (other, layer) = object(s, name)?;
            if other != p || chosen.contains(&layer) {
                return Err("next_to names another object on the same canvas.".into());
            }
            Some(frame(&s.projects[p], layer))
        }
        None => None,
    };
    let sized = a.width.is_some() || a.height.is_some();
    if sized && chosen.iter().any(|layer| matches!(layer, Layer::Table(_))) {
        return Err(
            "A table is as large as its cells. Change its widths with format_table.".into(),
        );
    }
    let before = s.project().active;
    s.record();
    let room = s.projects[p].logical(s.viewport)[0].max(1_600.0);
    let project = &mut s.projects[p];
    let was: Vec<_> = chosen.iter().map(|&layer| frame(project, layer)).collect();
    let order = project.layer_order();
    if sized {
        for c in &mut project.charts {
            if chosen.contains(&Layer::Chart(c.id)) {
                resize(c, a.width, a.height);
            }
        }
    }
    let frames: Vec<_> = chosen.iter().map(|&layer| frame(project, layer)).collect();
    let mut places = arranged(&frames, &a, room);
    let low = |axis: usize| places.iter().map(|p| p[axis]).fold(f32::INFINITY, f32::min);
    let (left, top) = (low(0), low(1));
    let far = |axis: usize, from: f32| {
        let ends = places
            .iter()
            .zip(&frames)
            .map(|(p, f)| p[axis] + f[axis + 2]);
        ends.fold(f32::NEG_INFINITY, f32::max) - from
    };
    let target = match beside {
        Some([x, y, w, h]) => match a.side.as_deref().unwrap_or("right") {
            "left" => [x - GAP - far(0, left), y],
            "above" => [x, y - GAP - far(1, top)],
            "below" => [x, y + h + GAP],
            _ => [x + w + GAP, y],
        },
        None => [a.x.unwrap_or(left), a.y.unwrap_or(top)],
    };
    for place in &mut places {
        *place = [place[0] + target[0] - left, place[1] + target[1] - top];
    }
    for (&layer, at) in chosen.iter().zip(places) {
        put(project, layer, at);
    }
    if let Some(layer) = a.layer.as_deref() {
        let mut order = project.layer_order();
        order.sort_by_key(|layer_| chosen.contains(layer_) == (layer == "front"));
        project.stacking = order;
    }
    if let Some(on) = a.locked {
        for t in &mut project.tables {
            t.locked = if chosen.contains(&Layer::Table(t.id)) {
                on
            } else {
                t.locked
            };
        }
        for c in &mut project.charts {
            c.locked = if chosen.contains(&Layer::Chart(c.id)) {
                on
            } else {
                c.locked
            };
        }
    }
    let same = chosen
        .iter()
        .zip(&was)
        .all(|(&layer, was)| frame(project, layer) == *was)
        && order == project.layer_order()
        && a.locked.is_none();
    if same {
        return Err("Everything is there already. Nothing changed.".into());
    }
    done(
        s,
        format!("{who} arranged {}.", count(chosen.len(), "object")),
        before,
        tx,
    );
    let p = &s.projects[p];
    let placed = chosen.iter().map(|&layer| {
        let (id, name) = match layer {
            Layer::Table(id) => (
                id,
                p.tables.iter().find(|t| t.id == id).map(|t| t.name.clone()),
            ),
            Layer::Chart(id) => (id, None),
        };
        json!({"id": id, "name": name, "frame": describe(p, layer)})
    });
    Ok(json!({"objects": placed.collect::<Vec<_>>()}))
}

fn shape(s: &mut Canvas, a: Args, who: &str, tx: &mut Tx) -> Reply {
    let p = canvas(s, a.canvas.as_deref())?;
    free(s, p, tx)?;
    let name = a.kind.as_deref().unwrap_or_default();
    let kind = KINDS
        .iter()
        .find(|(known, _)| *known == name)
        .ok_or("Choose a kind of shape.")?
        .1;
    let mut c = Chart::words([0.0; 2]);
    c.shape = Some(Spec {
        kind,
        stroke: Some(tint(&a.line).unwrap_or(Tint::Blue)),
        width: a.line_width.unwrap_or(2),
    });
    c.style.align = Some(crate::engine::HAlign::Center);
    c.style.fill = kind.closed().then(|| tint(&a.fill).unwrap_or(Tint::Blue));
    c.title = a.text.filter(|text| !text.trim().is_empty());
    if c.title.is_some() && !kind.closed() {
        return Err("Lines and arrows have no text. Add a text box beside it.".into());
    }
    c.size = [a.width.unwrap_or(200.0), a.height.unwrap_or(140.0)];
    let before = s.project().active;
    s.record();
    let viewport = s.projects[p].logical(s.viewport);
    let project = &mut s.projects[p];
    let pan = project.pan.get();
    let i = match (a.x, a.y) {
        (None, None) => project.place_chart(c, viewport),
        (x, y) => {
            c.position.set([x.unwrap_or(0.0), y.unwrap_or(0.0)]);
            project.push_chart(c);
            project.charts.len() - 1
        }
    };
    project.pan_to(pan);
    done(s, format!("{who} added a shape."), before, tx);
    Ok(super::chart_tools::describe(&s.projects[p], i))
}

fn change(s: &mut Canvas, a: Args, who: &str, tx: &mut Tx) -> Reply {
    let id = a.object.as_deref().ok_or("Give the id of an object.")?;
    let (p, i) = super::chart_tools::object(s, id)?;
    free(s, p, tx)?;
    let old = &s.projects[p].charts[i];
    if old.locked {
        return Err(LOCKED.into());
    }
    let mut c = old.clone();
    let wrong = |what: &str| Err(format!("This object has no {what}."));
    if let Some(image) = &mut c.image {
        if a.fill.is_some() || a.no_fill || a.color.is_some() || a.line.is_some() {
            return wrong("fill, text or line");
        }
        if let Some(text) = &a.description {
            image.description = text.trim().into();
        }
        image.opacity = a.opacity.unwrap_or(image.opacity);
    } else if c.kind == ChartKind::Text {
        if a.description.is_some() || a.opacity.is_some() {
            return wrong("description or opacity");
        }
        match &mut c.shape {
            Some(spec) => {
                spec.stroke = tint(&a.line).or(spec.stroke);
                spec.width = a.line_width.unwrap_or(spec.width);
            }
            None if a.line.is_some() || a.line_width.is_some() => return wrong("line"),
            None => {}
        }
        c.style.fill = match a.no_fill {
            true => None,
            false => tint(&a.fill).or(c.style.fill),
        };
        c.style.color = tint(&a.color).or(c.style.color);
    } else {
        return Err("Use change_chart for charts.".into());
    }
    if c.same(old) {
        return Err("Nothing changed. Give at least one new value.".into());
    }
    let before = s.project().active;
    s.record();
    let what = c.object_kind().to_lowercase();
    s.projects[p].charts[i] = c;
    done(s, format!("{who} changed the {what}."), before, tx);
    Ok(super::chart_tools::describe(&s.projects[p], i))
}

fn delete(s: &mut Canvas, a: Args, who: &str, tx: &mut Tx) -> Reply {
    let (p, chosen) = objects(s, &a.objects)?;
    free(s, p, tx)?;
    if chosen.iter().any(|&layer| locked(&s.projects[p], layer)) {
        return Err(LOCKED.into());
    }
    let before = s.project().active;
    s.record();
    let project = &mut s.projects[p];
    let open = project.chart.map(|i| project.charts[i].id);
    project
        .charts
        .retain(|c| !chosen.contains(&Layer::Chart(c.id)));
    project.chart = open.and_then(|id| project.charts.iter().position(|c| c.id == id));
    project.mixed.retain(|layer| !chosen.contains(layer));
    let gone: Vec<_> = (0..project.tables.len())
        .filter(|&i| chosen.contains(&Layer::Table(project.tables[i].id)))
        .collect();
    let told = match gone.is_empty() {
        true => format!("{}.", count(chosen.len(), "object")),
        false => s.drop_tables(p, &gone),
    };
    done(s, format!("{who} deleted {told}"), before, tx);
    Ok(json!({"deleted": chosen.len(), "details": told}))
}
