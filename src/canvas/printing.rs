//! Print a frozen view of the canvas, independent of its camera and appearance.

mod options;
pub(super) use options::{Panel, view};

use super::{
    Canvas, Project, Table, borders,
    categories::Part,
    charts::{Chart, ChartKind, words},
    controls,
    images::{Digest, Files},
    layers::Layer,
    overflow,
    persistence::write_over,
    view,
    xlsx::rgb,
};
use crate::engine::{Format, HAlign, Pos, Style, VAlign, Value, borders::Line};
use crate::theme::theme;
use base64::{Engine, engine::general_purpose::STANDARD};
use rune::{FileDialogOptions, PrintJob, PrintMargins, PrintOptions, PrintOutcome, Tx};
use serde_json::{Value as Json, json};

/// Pixels per point that make an image sharp on paper, at 300 to an inch.
const SHARP: f32 = 300.0 / 72.0;

fn chart_view(s: &Canvas, _: &mut rune::Cx<Canvas>) -> rune::El {
    let c = &s.project().charts[0];
    // What is behind a shape shows around it.
    let a = if c.shape.is_some() { 0.0 } else { 1.0 };
    rune::el()
        .key("print-chart")
        .size(c.size[0], c.size[1])
        .fill(rune::Color {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a,
        })
        .children(
            super::charts::views(s, &theme(false, false))
                .into_iter()
                .map(|(_, card)| card),
        )
}

pub(super) fn chart_pixels(p: &Project, c: &Chart) -> Result<rune::Pixels, &'static str> {
    let mut copy = Project::bare(p.id, p.name.clone(), p.tables.clone());
    copy.charts = vec![c.clone()];
    copy.charts[0].position.set([0.0, 0.0]);
    copy.results.at(p.results.moment(), &copy.tables);
    let mut s = Canvas::with_projects(vec![copy]);
    s.viewport = c.size;
    let scale = (1600.0 / c.size[0].max(c.size[1])).min(2.0);
    let mut rt = rune::Runtime::new(
        s,
        chart_view,
        (c.size[0], c.size[1]),
        rune::Env::new(false, scale),
    );
    rt.frame(0.0);
    rt.capture_subtree_pixels("print-chart")
        .map_err(|_| "Couldn’t draw a chart for PDF. Nothing was exported.")
}

/// Text in a part of the page, or only that part in a color.
fn ink(
    r: [f32; 4],
    text: String,
    size: f32,
    bold: bool,
    fill: Option<rune::Color>,
    right: bool,
    pad: f32,
) -> Json {
    let fill = fill.map(rgb);
    json!({"r":r,"text":text,"size":size,"bold":bold,"fill":fill,"right":right,"pad":pad})
}

/// Gives text the rest of its look.
fn dress(op: &mut Json, style: &Style, color: rune::Color) {
    op["color"] = json!(rgb(color));
    op["italic"] = json!(style.italic);
    op["underline"] = json!(style.underline);
    op["strike"] = json!(style.strike);
}

/// What a control shows, as signs that can be printed.
fn signs(format: Format, value: &Value) -> Option<String> {
    let stars = |n: f64| {
        let full = n.round().clamp(0.0, 5.0) as usize;
        "★".repeat(full) + &"☆".repeat(5 - full)
    };
    match (format, value) {
        (Format::Checkbox, Value::Bool(true)) => Some("☑".into()),
        (Format::Checkbox, Value::Bool(false) | Value::Empty) => Some("☐".into()),
        (Format::Rating, Value::Num(n)) => Some(stars(*n)),
        (Format::Rating, Value::Empty) => Some(stars(0.0)),
        _ => None,
    }
}

/// What a page break shouldn't go through, from top to bottom.
fn bands(mut intervals: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    intervals.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut bands: Vec<(f32, f32)> = Vec::new();
    for (a, b) in intervals {
        // Touching row edges are valid breaks; only overlapping interiors are merged.
        match bands.last_mut() {
            Some(last) if a < last.1 - 0.01 => last.1 = last.1.max(b),
            _ => bands.push((a, b)),
        }
    }
    bands
}

pub(super) fn pages(p: &Project, options: &PrintOptions, fit: bool) -> Result<Json, &'static str> {
    let (width, height) = options.effective_page_points();
    let [left, top, right, bottom] = p.bounds();
    let (wide, tall) = (right - left, bottom - top);
    let printable = width - 72.0;
    let mut scale = if fit {
        (printable / wide).min(1.0)
    } else {
        1.0
    };
    let across = if fit {
        1
    } else {
        (wide * scale / printable).ceil().max(1.0).min(501.0) as usize
    };
    let room = (height - 100.0) / scale;
    if across * (tall / room).ceil().min(501.0) as usize > 500 {
        return Err("This layout needs too many pages. Choose Fit to One Page Wide.");
    }
    let mut picture_bytes = 0_usize;
    let pictures = p
        .charts
        .iter()
        .map(|c| {
            let words = c.kind == ChartKind::Text && c.shape.is_none();
            if words || c.image.is_some() {
                return Ok(None);
            }
            let (w, h, rgba) = chart_pixels(p, c)?
                .to_rgba()
                .ok_or("Couldn’t read the chart picture.")?;
            picture_bytes = picture_bytes.saturating_add(rgba.len());
            if picture_bytes > 64 * 1024 * 1024 {
                return Err("This PDF has too many chart pictures. Use separate canvases.");
            }
            Ok(Some((w, h, STANDARD.encode(rgba))))
        })
        .collect::<Result<Vec<_>, &'static str>>()?;
    let lines: Vec<_> = p
        .tables
        .iter()
        .map(|t| {
            let top = t.position.get()[1] + t.title_height() + view::HEAD;
            let parts = t.parts().into_iter();
            parts
                .map(|(part, y, h)| (part, top + y, h))
                .collect::<Vec<_>>()
        })
        .collect();
    let bottom = lines
        .iter()
        .enumerate()
        .filter_map(|(i, lines)| {
            lines
                .last()
                .map(|&(_, y, h)| y + h + p.tables[i].caption_height())
        })
        .fold(bottom, f32::max);
    // The summary row of a group stays on the page of what it shows below.
    let shown = |t: &Table, part| match part {
        Part::Summary(group, _) => !t.sections.list[group].collapsed,
        Part::Row(_) => false,
    };
    let summaries = p.tables.iter().zip(&lines).flat_map(|(t, lines)| {
        let pairs = lines.windows(2).filter(move |pair| shown(t, pair[0].0));
        pairs.map(|pair| (pair[0].1, pair[1].1 + pair[1].2))
    });
    let edges = lines.iter().flatten().map(|&(_, y, h)| (y, y + h));
    let edges: Vec<_> = edges.chain(summaries).collect();
    let merged = p.tables.iter().zip(&lines).flat_map(|(t, lines)| {
        let rows = lines.iter().filter_map(|&(part, y, h)| match part {
            Part::Row(row) => Some((row, y, h)),
            Part::Summary(..) => None,
        });
        let rows: Vec<_> = rows.collect();
        t.merges.iter().filter_map(move |area| {
            let from = rows.partition_point(|line| line.0 < area.min.row);
            let end = rows.partition_point(|line| line.0 <= area.max.row);
            let within = &rows[from..end];
            let (first, last) = (within.first()?, within.last()?);
            Some((first.1, last.1 + last.2))
        })
    });
    let whole = bands(edges.iter().copied().chain(merged).collect());
    let bands = bands(edges);
    let lead = p
        .tables
        .iter()
        .map(|t| t.title_height() + view::HEAD)
        .fold(0.0, f32::max);
    if fit
        && let Some(&(a, b)) = bands.first()
        && a - top <= lead + 0.01
        && b - a <= room
        && b > top + room
    {
        scale = scale.min((height - 100.0) / (b - top));
    }
    let room = (height - 100.0) / scale;
    let mut images: Vec<(Digest, f32)> = Vec::new();
    for (image, size) in p
        .charts
        .iter()
        .filter_map(|c| Some((c.image.as_ref()?, c.size)))
    {
        let most = (size[0].max(size[1]) * scale * SHARP).ceil().min(8192.0);
        match images.iter_mut().find(|(hash, _)| *hash == image.hash) {
            Some((_, other)) => *other = other.max(most),
            None => images.push((image.hash, most)),
        }
    }
    let layers: Vec<_> = p
        .layer_order()
        .into_iter()
        .filter_map(|layer| match layer {
            Layer::Table(id) => Some((true, p.tables.iter().position(|t| t.id == id)?)),
            Layer::Chart(id) => Some((false, p.charts.iter().position(|c| c.id == id)?)),
        })
        .collect();
    let light = theme(false, false);
    let mut pages = Vec::new();
    let mut start = top;
    while start < bottom - 0.01 {
        if pages.len() + across > 500 {
            return Err("This layout needs too many pages. Choose Fit to One Page Wide.");
        }
        let repeated: Vec<_> = p
            .order
            .iter()
            .filter_map(|&i| {
                let t = &p.tables[i];
                let (_, first, h) = *lines[i].first()?;
                let (_, last, last_h) = *lines[i].last()?;
                (t.sheet.header && t.row_visible(0) && first < start && last + last_h > start)
                    .then_some((i, h))
            })
            .collect();
        let extra = repeated.iter().map(|(_, h)| *h).fold(0.0, f32::max);
        if extra >= room {
            return Err("A heading row is too tall for this paper. Choose Fit to One Page Wide.");
        }
        let available = room - extra;
        let edge = (start + available).min(bottom);
        let before = |bands: &[(f32, f32)]| {
            let at = bands.partition_point(|&(a, _)| a < edge).checked_sub(1)?;
            let &(a, b) = bands.get(at)?;
            (b > edge + 0.01 && a > start && b - a <= available).then_some(a)
        };
        // A merged cell that is higher than a page goes on over the next.
        let end = before(&whole).or_else(|| before(&bands)).unwrap_or(edge);
        for column in 0..across {
            let x = left + column as f32 * printable / scale;
            let body_y = 64.0 + extra * scale;
            let clip = [36.0, body_y, printable, (end - start) * scale];
            let mut header = vec![ink(
                [36.0, 24.0, printable, 24.0],
                p.name.clone(),
                14.0,
                true,
                None,
                false,
                0.0,
            )];
            let mut body = Vec::new();
            let object = |i: usize| {
                let c = &p.charts[i];
                let [tx, ty] = c.position.get();
                if ty + c.size[1] <= start
                    || ty >= end
                    || tx + c.size[0] <= x
                    || tx >= x + printable / scale
                {
                    return None;
                }
                let place = [
                    (tx - x) * scale + 36.0,
                    (ty - start) * scale + body_y,
                    c.size[0] * scale,
                    c.size[1] * scale,
                ];
                if let Some(image) = &c.image {
                    let words = "This image is missing.".into();
                    let mut op = ink(place, words, 12.0 * scale, false, None, false, 8.0 * scale);
                    op["image"] = json!(images.iter().position(|(hash, _)| *hash == image.hash));
                    op["opacity"] = json!(f64::from(image.opacity) / 100.0);
                    return Some(op);
                }
                let style = &c.style;
                let mut op = ink(
                    place,
                    c.title.clone().unwrap_or_default(),
                    f32::from(style.points()) * scale,
                    style.bold,
                    style.fill.map(|f| light.fill(f)),
                    style.align == Some(HAlign::Right),
                    words::EDGE * scale,
                );
                let color = style.color.map(|c| light.ink(c));
                dress(&mut op, style, color.unwrap_or(light.text_on(style.fill)));
                op["center"] = json!(style.align == Some(HAlign::Center));
                if let Some((w, h, picture)) = &pictures[i] {
                    op["fill"] = Json::Null;
                    op["text"] = json!("");
                    op["rgba"] = json!(picture);
                    op["width"] = json!(w);
                    op["height"] = json!(h);
                }
                Some(op)
            };
            for &(table, i) in &layers {
                if !table {
                    body.extend(object(i));
                    continue;
                }
                let t = &p.tables[i];
                let [tx, ty] = t.position.get();
                let palette = t.design.palette(&light, t.tint);
                let line = t.gridlines.then(|| (0.5 * scale, rgb(palette.lines)));
                let neighbors = borders::neighbors(t);
                let highlight = t.highlighter(&p.results, i);
                // `slot` is how many rows are above it.
                type Row = (u32, usize);
                let cells = |(row, slot): Row, above, y: f32, h: f32, into: &mut Vec<Json>| {
                    let mut left = None;
                    for col in t.visible_cols() {
                        let place = [tx + view::GUTTER + t.x(col), 0.0, t.width(col), h];
                        let before = [left.replace(col), above];
                        let at = Pos::new(col, row);
                        let sides = borders::resolved(t, at, &neighbors);
                        let sides = sides.map(|b| b.filter(|b| b.line != Line::None));
                        if sides.iter().any(Option::is_some)
                            && place[0] < x + printable / scale
                            && place[0] + place[2] > x
                        {
                            let [cx, _, w, h] = place;
                            let r = [(cx - x) * scale + 36.0, y, w * scale, h * scale];
                            let mut op = ink(r, String::new(), 1.0, false, None, false, 0.0);
                            op["borders"] = json!(sides.map(|b| b.map(|b| {
                                let width = if b.line == Line::Thick { 3.0 } else { 1.0 };
                                let color = rgb(light.ink(b.color));
                                (width * scale, b.line == Line::Dashed, color)
                            })));
                            op["table"] = json!(i);
                            into.push(op);
                        }
                        let Some(drawn) = t.drawn(at, before, [0, 0], place) else {
                            continue;
                        };
                        let (at, [cx, top, w, h]) = (drawn.at, drawn.place());
                        let y = y + top * scale;
                        let value = p.results.value(i, at);
                        let mut style = t.sheet.style(at);
                        highlight(at, &value, &p.results.display(i, at), &mut style);
                        let mut shown = if t.failed && at != Pos::new(0, 0) {
                            String::new()
                        } else {
                            p.results.display(i, at)
                        };
                        let wraps = style.wrap || t.sheet.input(at).contains('\n');
                        let fitting = if matches!(value, Value::Num(_))
                            || !controls::known(style.format) && !wraps
                        {
                            overflow::fit(p, (i, at), (&value, &shown), &style, &(0..t.cols), None)
                        } else {
                            overflow::Fit::Whole
                        };
                        let (offset, room) = match fitting {
                            overflow::Fit::Short(short) => {
                                shown = short;
                                (0.0, w)
                            }
                            overflow::Fit::Over(offset, room) if p.cell_link(i, at).is_none() => {
                                (offset, room)
                            }
                            _ => (0.0, w),
                        };
                        let mut size = f32::from(style.points());
                        if let Some(signs) = signs(style.format, &value) {
                            shown = signs;
                            // As large as the box on the screen.
                            size = if style.format == Format::Checkbox {
                                19.0
                            } else {
                                15.0
                            };
                        }
                        if cx + offset + room <= x || cx + offset >= x + printable / scale {
                            continue;
                        }
                        let align = match style.format {
                            Format::Checkbox if style.align.is_none() => HAlign::Center,
                            Format::Rating if style.align.is_none() => HAlign::Left,
                            _ => view::alignment(style.align, &value),
                        };
                        let mut op = ink(
                            [(cx - x) * scale + 36.0, y, w * scale, h * scale],
                            shown,
                            size * scale,
                            style.bold,
                            Some(palette.paint(&light, t, at, slot - drawn.above, &style)),
                            align == HAlign::Right,
                            2.0 * scale,
                        );
                        let linked = p.cell_link(i, at).is_some();
                        let color = match (&value, style.color) {
                            (Value::Err(_), _) => light.danger,
                            (_, Some(tint)) => light.ink(tint),
                            _ if linked && style.fill.is_none() => light.accent,
                            _ => light.text_on(style.fill),
                        };
                        dress(&mut op, &style, color);
                        op["underline"] = json!(style.underline || linked);
                        // As far from the sides as on the screen.
                        op["text_r"] = json!([
                            (cx + offset + 7.0 - x) * scale + 36.0,
                            y,
                            (room - 14.0).max(1.0) * scale,
                            h * scale
                        ]);
                        op["line"] = json!(line);
                        op["table"] = json!(i);
                        op["center"] = json!(align == HAlign::Center);
                        op["cut"] = json!(!wraps);
                        op["valign"] = json!(match style.valign {
                            Some(VAlign::Top) => 0.0,
                            Some(VAlign::Bottom) => 1.0,
                            _ => 0.5,
                        });
                        into.push(op);
                    }
                };
                // Paper has no letters over the columns, so the title takes their room.
                let title = t.title_height() + view::HEAD;
                if t.show_title && ty + title > start && ty < end {
                    let mut op = ink(
                        [
                            (tx + view::GUTTER - x) * scale + 36.0,
                            (ty - start) * scale + body_y,
                            (t.size()[0] - view::GUTTER) * scale,
                            title * scale,
                        ],
                        t.name.clone(),
                        15.0 * scale,
                        true,
                        None,
                        false,
                        8.0 * scale,
                    );
                    op["cut"] = json!(true);
                    op["valign"] = json!(1.0);
                    body.push(op);
                }
                let summary = |n: usize, y: f32, h: f32, into: &mut Vec<Json>| {
                    for cell in t.printed_summary(n) {
                        let cx = tx + cell.x;
                        if cx + cell.room <= x || cx >= x + printable / scale {
                            continue;
                        }
                        let mut op = ink(
                            [(cx - x) * scale + 36.0, y, cell.w * scale, h * scale],
                            cell.text,
                            13.0 * scale,
                            true,
                            Some(palette.summary(&light, cell.level)),
                            cell.right,
                            2.0 * scale,
                        );
                        op["text_r"] = json!([
                            (cx + cell.inset + 7.0 - x) * scale + 36.0,
                            y,
                            (cell.room - cell.inset - 14.0).max(1.0) * scale,
                            h * scale
                        ]);
                        op["table"] = json!(i);
                        op["cut"] = json!(true);
                        op["valign"] = json!(0.5);
                        into.push(op);
                    }
                };
                let (mut above, mut slot) = (None, 0);
                for &(part, y, h) in &lines[i] {
                    if y + h > start && y < end {
                        let y = (y - start) * scale + body_y;
                        match part {
                            Part::Row(row) => {
                                cells((row, slot), above.replace(row), y, h, &mut body);
                            }
                            Part::Summary(n, _) => {
                                above = None;
                                summary(n, y, h, &mut body);
                            }
                        }
                    }
                    slot += usize::from(matches!(part, Part::Row(_)));
                }
                if let Some((_, h)) = repeated.iter().find(|(table, _)| *table == i) {
                    cells((0, 0), None, 64.0, *h, &mut header);
                }
                let y = lines[i]
                    .last()
                    .map_or(ty + t.size()[1] - t.caption_height(), |&(_, y, h)| y + h);
                if t.show_caption && y + t.caption_height() > start && y < end {
                    let mut op = ink(
                        [
                            (tx + view::GUTTER - x) * scale + 36.0,
                            (y - start) * scale + body_y,
                            (t.size()[0] - view::GUTTER) * scale,
                            t.caption_height() * scale,
                        ],
                        t.caption.clone(),
                        13.0 * scale,
                        false,
                        None,
                        false,
                        8.0 * scale,
                    );
                    op["valign"] = json!(0.5);
                    body.push(op);
                }
            }
            pages.push(json!({"clip":clip,"header":header,"body":body}));
        }
        start = end;
    }
    let total = pages.len();
    for (i, page) in pages.iter_mut().enumerate() {
        page["header"].as_array_mut().unwrap().push(ink(
            [36.0, height - 36.0, printable, 20.0],
            format!("Page {} of {total}", i + 1),
            10.0,
            false,
            None,
            true,
            0.0,
        ));
    }
    let images: Vec<_> = images
        .into_iter()
        .map(|(hash, most)| json!({"hash":hash,"most":most}))
        .collect();
    Ok(json!({"media":[0.0,0.0,width,height],"pages":pages,"images":images}))
}

/// Draws the pages with the images that they name. One that is missing says so on paper too.
pub(super) fn render(pages: &Json, files: &Files) -> Result<Vec<u8>, &'static str> {
    let named = pages["images"].as_array().into_iter().flatten();
    let images: Vec<_> = named
        .map(|image| {
            let hash = image["hash"].as_str().and_then(Digest::read);
            let bytes = hash.and_then(|hash| files.read(hash)).unwrap_or_default();
            (bytes, image["most"].as_f64().unwrap_or(1.0) as usize)
        })
        .collect();
    let images: Vec<_> = images.iter().map(|(b, most)| (&b[..], *most)).collect();
    tables_macos_auth::pdf::render_with(&pages.to_string(), &images)
}

impl Canvas {
    fn print_with(&mut self, options: PrintOptions, fit: bool, printing: bool, tx: &mut Tx) {
        tx.blur();
        let data = pages(self.project(), &options, fit)
            .and_then(|pages| render(&pages, &self.images.files));
        let bytes = match data {
            Ok(bytes) => bytes,
            Err(why) => return self.refuse(why, tx),
        };
        if printing {
            match PrintJob::pdf(bytes).options(options).print() {
                Ok(PrintOutcome::Submitted) => self.say("Sent to the printer.".into(), tx),
                Ok(PrintOutcome::Cancelled) => {}
                _ => self.refuse(
                    "Printing isn’t available here. Export the canvas as PDF instead.",
                    tx,
                ),
            }
        } else {
            let name = self.project().name.replace(['/', ':'], "-");
            let options = FileDialogOptions {
                title: "Export as PDF".into(),
                file_name: Some(format!("{name}.pdf")),
                filters: vec![("PDF".into(), vec!["pdf".into()])],
                ..Default::default()
            };
            tx.save_file(options, move |s: &mut Self, picked, tx| match picked {
                Ok(Some(path)) if write_over(&path, &bytes, || Ok(())).is_ok() => {
                    s.say("Exported the canvas as PDF.".into(), tx)
                }
                Ok(None) => {}
                _ => s.refuse("Couldn’t save the PDF. Check the destination.", tx),
            });
        }
    }
}
