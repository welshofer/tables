//! A live view of the selection. No chart data is stored in the sheet.

#[cfg(not(target_arch = "wasm32"))]
mod svg;

use rune::{Align, El, ScrollSpec, Shape, canvas, col, el, row, text};
use rune_kit::{Kit, ScrollBar};

use crate::app::App;
use crate::engine::{Format, Pos, Rect, Tint, Value, value};
use crate::theme::{Theme, font, icons};
use crate::ui::icon_button;

pub const WIDTH: f32 = 264.0;
const PAD: f32 = 16.0;
const LIMIT: usize = 64;

struct Bar {
    pos: Pos,
    label: String,
    amount: f64,
}

impl App {
    fn chart_range(&self) -> Rect {
        self.chart_pin.unwrap_or_else(|| self.sel().rect())
    }

    pub fn close_chart(&mut self) {
        self.chart_open = false;
        self.chart_pin = None;
    }
}

fn bars(app: &App, r: Rect) -> Result<Vec<Bar>, &'static str> {
    let across = r.rows() == 1;
    if !across && r.cols() > 2 {
        return Err("Select a column of numbers, optionally with labels to its left.");
    }
    let values = app.calc.values();
    let mut bars = Vec::new();
    // A whole column can contain 100,000 rows. Visit only populated cells, up to the limit.
    let from = if across {
        r.min
    } else {
        Pos::new(r.max.col, r.min.row)
    };
    let positions = (from.col..=r.max.col)
        .flat_map(|c| values.range(Pos::new(c, from.row)..=Pos::new(c, r.max.row)));
    for (&pos, cell) in positions {
        let amount = match cell.value {
            Value::Num(n) if cell.format.kind() != Format::Date => n,
            Value::Text(_) if pos == from => continue,
            _ => return Err("Select numbers without dates, text or errors in the value range."),
        };
        if bars.len() == LIMIT {
            return Err("Select up to 64 numbers to compare.");
        }
        let label = if !across && r.cols() == 2 {
            app.calc.display(app.sheet(), Pos::new(r.min.col, pos.row))
        } else {
            String::new()
        };
        bars.push(Bar {
            pos,
            label: if label.trim().is_empty() {
                pos.to_string()
            } else {
                label
            },
            amount,
        });
    }
    if bars.len() < 2 {
        return Err(
            "Select two or more numbers in a row or column. Include the column to the left for labels.",
        );
    }
    Ok(bars)
}

fn line_points(numbers: &[f64], width: f32, height: f32) -> Vec<[f32; 2]> {
    let step = (width - 12.0).max(0.0) / (numbers.len() - 1) as f32;
    value::heights(numbers)
        .into_iter()
        .enumerate()
        .map(|(i, v)| {
            [
                6.0 + i as f32 * step,
                8.0 + (height - 16.0) * (1.0 - v as f32),
            ]
        })
        .collect()
}

fn trend(t: &Theme, numbers: &[f64], width: f32) -> El {
    let height = if width > WIDTH { 88.0 } else { 148.0 };
    let points = line_points(numbers, width, height);
    let step = points[1][0] - points[0][0];
    let guides = [8.0, height / 2.0, height - 8.0]
        .map(|y| el().absolute(0.0, y).size(width, 1.0).fill(t.edge));
    let dots = points
        .iter()
        .enumerate()
        .filter(|(i, _)| step > 10.0 || *i == 0 || *i == points.len() - 1)
        .map(|(i, &[x, y])| {
            el().key(format!("chart-dot-{i}"))
                .absolute(x - 3.5, y - 3.5)
                .size(7.0, 7.0)
                .radius(3.5)
                .fill(t.bg)
                .border(2.0, t.accent)
        });
    el().key("chart-line-plot")
        .label("Trend in selection order")
        .size(width, height)
        .children(guides)
        .child(canvas(Shape::new().stroke(points.clone(), 2.5, t.accent)).size(width, height))
        .children(dots)
}

pub fn view(app: &App, t: &Theme, kit: &Kit, width: f32) -> El {
    let range = app.chart_range();
    let pinned = app.chart_pin.is_some();
    let source = bars(app, range);
    let kind = if app.chart_line { "Line" } else { "Bar" };
    let mut address = text(range.to_string())
        .help(range.to_string())
        .font(font(12.0, 500.0))
        .color(t.muted)
        .min_w(0.0)
        .truncate()
        .grow(1.0);
    if pinned {
        address = address
            .key("chart-source")
            .role("button")
            .label(format!("Select chart source {range}"))
            .help(format!("Select {range}"))
            .focusable(true)
            .h(28.0)
            .align_y(Align::Center)
            .color(t.ink(Tint::Green))
            .radius(6.0)
            .hover(t.hover)
            .on_press(move |s: &mut App, tx: &mut rune::Tx| {
                s.settle(tx);
                s.select(range.min, range.max);
                s.tab_from = None;
                tx.blur();
                crate::grid::reveal(s, s.sel().active, tx);
            });
    }
    let mode = |key, label, glyph, line| {
        icon_button(t, key, label, glyph, app.chart_line == line)
            .checked(app.chart_line == line)
            .preserve_focus_on_press(true)
            .on_press(move |s: &mut App| s.chart_line = line)
    };
    let header = row()
        .h(44.0)
        .px(12.0)
        .gap(8.0)
        .items_center()
        .child(text("Chart").font(font(14.0, 600.0)).color(t.text))
        .child(address)
        .children((pinned || source.is_ok()).then(|| {
            icon_button(t, "chart-pin", "Pin Chart Range", &icons::PIN, pinned)
                .help(if pinned {
                    "Unpin Chart Range"
                } else {
                    "Pin Chart Range"
                })
                .checked(pinned)
                .preserve_focus_on_press(true)
                .on_press(|s: &mut App| {
                    s.chart_pin = s.chart_pin.is_none().then(|| s.sel().rect());
                })
        }))
        .child(
            row()
                .radius(7.0)
                .fill(t.field)
                .child(mode("chart-bars", "Bar Chart", &icons::CHART, false))
                .child(mode("chart-line", "Line Chart", &icons::TREND, true)),
        )
        .child(
            icon_button(t, "close-chart", "Close Chart", &icons::CLOSE, false)
                .preserve_focus_on_press(true)
                .on_press(App::close_chart),
        );
    let panel = col()
        .key("chart-panel")
        .role("group")
        .label(format!("{kind} chart of {range}"))
        .preserve_focus_on_press(true)
        .w(width)
        .fill(t.header)
        .child(header);
    let bars = match source {
        Ok(bars) => bars,
        Err(message) => {
            let message = if pinned {
                "This pinned range can’t be plotted. Click the address to edit it or unpin to follow your selection."
            } else {
                message
            };
            return panel.child(
                text(message)
                    .key("chart-help")
                    .label(message)
                    .font(font(13.0, 400.0))
                    .color(t.muted)
                    .px(PAD)
                    .wrap(),
            );
        }
    };
    // Include zero in the scale so the two signs always share a baseline.
    let numbers: Vec<_> = std::iter::once(0.0)
        .chain(bars.iter().map(|b| b.amount))
        .collect();
    let span = (width - 2.0 * PAD).max(1.0);
    let plot = app.chart_line.then(|| trend(t, &numbers[1..], span));
    let heights = value::heights(&numbers);
    let zero = heights[0] as f32 * span;
    let rows = bars.into_iter().zip(&heights[1..]).map(|(bar, &height)| {
        let shown = app.calc.display(app.sheet(), bar.pos);
        let end = height as f32 * span;
        let ink = if bar.amount < 0.0 {
            t.ink(Tint::Purple)
        } else {
            t.accent
        };
        col()
            .key(format!("chart-row-{}", bar.pos))
            .label(format!("{}: {shown}", bar.label))
            .gap(6.0)
            .child(
                row()
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .child(
                        text(bar.label)
                            .font(font(12.0, 500.0))
                            .color(t.text)
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate(),
                    )
                    .child(
                        text(shown)
                            .font(font(12.0, 600.0))
                            .color(t.text)
                            .align(Align::End)
                            .max_w(span * 0.65)
                            .truncate(),
                    ),
            )
            .children((!app.chart_line).then(|| {
                el().size(span, 10.0)
                    .radius(4.0)
                    .fill(t.field)
                    .child(
                        el().key(format!("chart-bar-{}", bar.pos))
                            .absolute(zero.min(end), 0.0)
                            .size((end - zero).abs(), 10.0)
                            .radius(4.0)
                            .fill(ink),
                    )
                    .child(
                        el().absolute(zero.min(span - 1.0), -2.0)
                            .size(1.0, 14.0)
                            .fill(t.muted),
                    )
            }))
    });
    panel.child(
        col()
            .key(if app.chart_line {
                "trend-rows"
            } else {
                "chart-rows"
            })
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .px(PAD)
            .pt(4.0)
            .pb(PAD)
            .gap(16.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .children(plot)
            .children(rows)
            .scroll_bar(kit)
            .instant_changes(),
    )
}
