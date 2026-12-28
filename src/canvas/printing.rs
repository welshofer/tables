//! Print a frozen view of the canvas, independent of its camera and appearance.

use super::{
    Canvas, Project, charts::ChartKind, controls, overflow, persistence::write_over, view,
};
use crate::engine::{HAlign, Pos, Value};
use rune::{FileDialogOptions, PrintJob, PrintMargins, PrintOptions, PrintOutcome, Tx};
use serde_json::{Value as Json, json};

fn ink(
    r: [f32; 4],
    text: String,
    size: f32,
    bold: bool,
    shade: Option<f32>,
    right: bool,
    pad: f32,
) -> Json {
    json!({"r":r,"text":text,"size":size,"bold":bold,"shade":shade,"right":right,"pad":pad})
}

pub(super) fn pages(p: &Project, options: &PrintOptions, fit: bool) -> Result<Json, &'static str> {
    if p.charts.iter().any(|c| c.kind != ChartKind::Text) {
        return Err(
            "PDF printing for charts isn’t available yet. Use a canvas with tables and text boxes.",
        );
    }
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
    let lines: Vec<_> = p
        .tables
        .iter()
        .map(|t| {
            let mut y = t.position.get()[1] + t.title_height() + view::HEAD;
            t.visible_rows()
                .map(|r| {
                    let h = t.height(r);
                    let line = (r, y, h);
                    y += h;
                    line
                })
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
    let mut intervals: Vec<_> = lines
        .iter()
        .flatten()
        .map(|&(_, y, h)| (y, y + h))
        .collect();
    intervals.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut bands: Vec<(f32, f32)> = Vec::new();
    for (a, b) in intervals {
        // Touching row edges are valid breaks; only overlapping interiors are merged.
        match bands.last_mut() {
            Some(last) if a < last.1 - 0.01 => last.1 = last.1.max(b),
            _ => bands.push((a, b)),
        }
    }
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
        let at = bands.partition_point(|&(a, _)| a < edge);
        let end = at
            .checked_sub(1)
            .and_then(|at| bands.get(at))
            .filter(|&&(a, b)| b > edge + 0.01 && a > start && b - a <= available)
            .map(|&(a, _)| a)
            .unwrap_or(edge);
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
            for &i in &p.order {
                let t = &p.tables[i];
                let [tx, ty] = t.position.get();
                let cells = |row: u32, y: f32, h: f32, into: &mut Vec<Json>| {
                    for col in t.visible_cols() {
                        let cx = tx + view::GUTTER + t.x(col);
                        let w = t.width(col);
                        if cx + w <= x || cx >= x + printable / scale {
                            continue;
                        }
                        let at = Pos::new(col, row);
                        let style = t.sheet.style(at);
                        let value = p.results.value(i, at);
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
                        let heading = row == 0 && t.sheet.header || t.is_footer(row);
                        let right = style.align == Some(HAlign::Right)
                            || style.align.is_none()
                                && matches!(p.results.value(i, at), Value::Num(_));
                        let mut op = ink(
                            [(cx - x) * scale + 36.0, y, w * scale, h * scale],
                            shown,
                            f32::from(style.points()) * scale,
                            style.bold || heading,
                            Some(if heading { 0.94 } else { 1.0 }),
                            right,
                            3.0 * scale,
                        );
                        op["text_r"] =
                            json!([(cx + offset - x) * scale + 36.0, y, room * scale, h * scale]);
                        op["table"] = json!(i);
                        into.push(op);
                    }
                };
                if t.show_title && ty + t.title_height() > start && ty < end {
                    body.push(ink(
                        [
                            (tx - x) * scale + 36.0,
                            (ty - start) * scale + body_y,
                            t.size()[0] * scale,
                            t.title_height() * scale,
                        ],
                        t.name.clone(),
                        14.0 * scale,
                        true,
                        Some(1.0),
                        false,
                        0.0,
                    ));
                }
                for &(row, y, h) in &lines[i] {
                    if y + h > start && y < end {
                        cells(row, (y - start) * scale + body_y, h, &mut body);
                    }
                }
                if let Some((_, h)) = repeated.iter().find(|(table, _)| *table == i) {
                    cells(0, 64.0, *h, &mut header);
                }
                let y = lines[i]
                    .last()
                    .map_or(ty + t.size()[1] - t.caption_height(), |&(_, y, h)| y + h);
                if t.show_caption && y + t.caption_height() > start && y < end {
                    body.push(ink(
                        [
                            (tx - x) * scale + 36.0,
                            (y - start) * scale + body_y,
                            t.size()[0] * scale,
                            t.caption_height() * scale,
                        ],
                        t.caption.clone(),
                        13.0 * scale,
                        false,
                        None,
                        false,
                        0.0,
                    ));
                }
            }
            for c in p.charts.iter().filter(|c| c.kind == ChartKind::Text) {
                let [tx, ty] = c.position.get();
                if ty + c.size[1] > start && ty < end {
                    body.push(ink(
                        [
                            (tx - x) * scale + 36.0,
                            (ty - start) * scale + body_y,
                            c.size[0] * scale,
                            c.size[1] * scale,
                        ],
                        c.title.clone().unwrap_or_default(),
                        f32::from(c.style.points()) * scale,
                        c.style.bold,
                        None,
                        false,
                        0.0,
                    ));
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
    Ok(json!({"media":[0.0,0.0,width,height],"pages":pages}))
}

impl Canvas {
    pub(super) fn show_print(&mut self, printing: bool, tx: &mut Tx) {
        let options = PrintOptions::new()
            .job_name(&self.project().name)
            .margins(PrintMargins::none());
        tx.blur();
        let data = pages(self.project(), &options, true)
            .and_then(|pages| tables_macos_auth::pdf::render(&pages.to_string()));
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
