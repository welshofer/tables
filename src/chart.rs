//! A live view of the selection. No chart data is stored in the sheet.

use rune::{Align, El, ScrollSpec, col, el, row, text};
use rune_kit::{Kit, ScrollBar};

use crate::app::App;
use crate::engine::{Format, Pos, Tint, Value, value};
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

fn bars(app: &App) -> Result<Vec<Bar>, &'static str> {
    let r = app.sel().rect();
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
            Value::Num(n) if cell.format != Format::Date => n,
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

pub fn view(app: &App, t: &Theme, kit: &Kit, width: f32) -> El {
    let header = row()
        .h(44.0)
        .px(12.0)
        .gap(8.0)
        .items_center()
        .child(text("Chart").font(font(14.0, 600.0)).color(t.text))
        .child(
            text(app.sel().rect().to_string())
                .font(font(12.0, 500.0))
                .color(t.muted)
                .truncate()
                .grow(1.0),
        )
        .child(
            icon_button(t, "close-chart", "Close Chart", &icons::CLOSE, false)
                .preserve_focus_on_press(true)
                .on_press(|s: &mut App| s.chart_open = false),
        );
    let panel = col()
        .key("chart-panel")
        .role("group")
        .label("Selection chart")
        .preserve_focus_on_press(true)
        .w(width)
        .fill(t.header)
        .child(header);
    let bars = match bars(app) {
        Ok(bars) => bars,
        Err(message) => {
            return panel.child(
                text(message)
                    .key("chart-help")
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
            .child(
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
                    ),
            )
    });
    panel.child(
        col()
            .key("chart-rows")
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
            .children(rows)
            .scroll_bar(kit)
            .instant_changes(),
    )
}
