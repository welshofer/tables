//! One value per category. Keep small parts readable without changing their total.
use super::{Chart, ChartKind, Plot, message, swatch};
use crate::engine::{Format, Pos, Value, value};
use crate::theme::{Theme, font};
use rune::{Align, Color, El, LineCap, Path, Shape, row, text};
use std::f32::consts::{FRAC_PI_2, TAU};

const CENTER: [f32; 2] = [113.0, 147.0];
const RADIUS: f32 = 94.0;
const LIMIT: usize = 8;

struct Slice {
    row: Option<u32>,
    share: f64,
}

struct Breakdown {
    slices: Vec<Slice>,
    total: f64,
    negatives: bool,
}

impl Breakdown {
    fn new(plot: &Plot<'_>, col: u32) -> Self {
        let mut slices = Vec::new();
        let mut max = 0.0_f64;
        let mut negatives = false;
        for &r in &plot.rows {
            let Some(n) = plot.number(Pos::new(col, r)) else {
                continue;
            };
            if n > 0.0 {
                max = max.max(n);
                slices.push(Slice {
                    row: Some(r),
                    share: n,
                });
            } else if n < 0.0 {
                negatives = true;
            }
        }
        // Calculate proportions even when the sum of finite inputs would overflow.
        let scaled: f64 = slices.iter().map(|s| s.share / max).sum();
        for s in &mut slices {
            s.share = (s.share / max) / scaled;
        }
        if slices.len() > LIMIT {
            slices.sort_by(|a, b| b.share.total_cmp(&a.share));
            let share = slices.drain(LIMIT - 1..).map(|s| s.share).sum();
            slices.sort_by_key(|s| s.row);
            slices.push(Slice { row: None, share });
        }
        Self {
            slices,
            total: scaled * max,
            negatives,
        }
    }
}

fn ink(index: usize, t: &Theme) -> Color {
    let palette = if t.dark {
        [
            0x64B5FF, 0x5BDC92, 0xFFAC5A, 0xB79AFF, 0xFF8098, 0x53CED2, 0xF6D058, 0xA6A6B6,
        ]
    } else {
        [
            0x166FDA, 0x128354, 0xBE5409, 0x834DCC, 0xC33465, 0x047E91, 0x90700B, 0x666F81,
        ]
    };
    Color::srgb(palette[index])
}

fn point(angle: f32, radius: f32) -> [f32; 2] {
    [
        CENTER[0] + angle.cos() * radius,
        CENTER[1] + angle.sin() * radius,
    ]
}

impl Plot<'_> {
    pub(super) fn slice_colors(&self, column: u32, t: &Theme) -> Vec<Option<Color>> {
        let data = Breakdown::new(self, column);
        let mut colors = vec![None; self.p.tables[self.table].rows as usize];
        for &r in &self.rows {
            if self.number(Pos::new(column, r)).is_some_and(|n| n > 0.0) {
                // The last legend entry includes the rows grouped into Other.
                let k = data
                    .slices
                    .iter()
                    .position(|s| s.row == Some(r))
                    .unwrap_or(LIMIT - 1);
                colors[r as usize] = Some(ink(k, t));
            }
        }
        colors
    }

    pub(super) fn draw_radial(&self, mut card: El, t: &Theme, i: usize, chart: &Chart) -> El {
        let column = self.radial_column(chart).unwrap();
        let data = Breakdown::new(self, column);
        if data.slices.is_empty() {
            return message(
                card,
                t,
                &format!("Choose positive values for {}", self.name(column)),
            );
        }
        let donut = chart.kind == ChartKind::Donut;
        let first = data.slices[0].row.unwrap();
        let format = self.p.results.format(self.table, Pos::new(column, first));
        let formatted = |number: f64| value::display(&Value::Num(number), format, None);
        let mut shape = Shape::new();
        let mut start = -FRAC_PI_2;
        let count = data.slices.len();
        let legend_y = CENTER[1]
            - 0.5 * (count as f32 * 21.0 + 26.0)
            - if data.negatives { 10.0 } else { 0.0 };
        card = card.child(
            text(self.name(column))
                .key(format!("chart-{i}-series-{column}"))
                .absolute(226.0, legend_y)
                .size(181.0, 20.0)
                .truncate_fade()
                .font(font(13.0, 600.0))
                .color(t.text),
        );
        for (k, slice) in data.slices.iter().enumerate() {
            let ink = ink(k, t);
            let end = if k + 1 == count {
                TAU - FRAC_PI_2
            } else {
                start + TAU * slice.share as f32
            };
            let label = format!("{:.0}%", 100.0 * slice.share);
            let (category, amount, id) = match slice.row {
                Some(r) => {
                    let pos = Pos::new(column, r);
                    (
                        self.category(r),
                        self.p.results.display(self.table, pos),
                        pos.to_string(),
                    )
                }
                None => (
                    "Other".to_owned(),
                    if data.total.is_finite() {
                        formatted(data.total * slice.share)
                    } else {
                        label.clone()
                    },
                    "other".to_owned(),
                ),
            };
            let tip = format!("{category} · {amount} · {label}");
            card = card.child(
                row()
                    .key(format!("chart-{i}-slice-{id}"))
                    .absolute(226.0, legend_y + 26.0 + k as f32 * 21.0)
                    .size(181.0, 21.0)
                    .gap(6.0)
                    .items_center()
                    .label(tip.clone())
                    .help(tip)
                    .child(swatch(ink))
                    .child(
                        text(category)
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate_fade()
                            .font(font(12.0, 450.0))
                            .color(t.text),
                    )
                    .child(
                        text(amount)
                            .max_w(84.0)
                            .truncate_fade()
                            .font(font(11.5, 500.0))
                            .color(t.muted),
                    ),
            );
            shape = shape.fill_path(
                &Path::arc(CENTER, RADIUS, start, end)
                    .line_to(CENTER)
                    .close(),
                ink,
            );
            if slice.share >= 0.085 {
                let distance = if donut {
                    0.75
                } else if count == 1 {
                    0.0
                } else {
                    0.64
                };
                let [x, y] = point((start + end) / 2.0, RADIUS * distance);
                card = card.child(
                    text(label)
                        .absolute(x - 22.0, y - 9.0)
                        .size(44.0, 18.0)
                        .align(Align::Center)
                        .align_y(Align::Center)
                        .font(font(12.0, 650.0))
                        .color(if t.dark { t.bg } else { Color::WHITE })
                        .inert(),
                );
            }
            start = end;
        }
        if count > 1 {
            let mut angle = -FRAC_PI_2;
            for s in &data.slices {
                shape = shape.line(CENTER, point(angle, RADIUS), 1.4, LineCap::Butt, t.bg);
                angle += TAU * s.share as f32;
            }
        }
        if donut {
            let hole = RADIUS * 0.52;
            shape = shape.rounded_rect(
                [CENTER[0] - hole, CENTER[1] - hole, 2.0 * hole, 2.0 * hole],
                hole,
                t.bg,
            );
            if data.total.is_finite() && format != Format::Date {
                let total = formatted(data.total);
                card = card
                    .child(
                        text("Total")
                            .absolute(CENTER[0] - 44.0, CENTER[1] - 18.0)
                            .size(88.0, 18.0)
                            .align(Align::Center)
                            .font(font(11.0, 500.0))
                            .color(t.muted),
                    )
                    .child(
                        text(total.clone())
                            .key(format!("chart-{i}-total"))
                            .absolute(CENTER[0] - 44.0, CENTER[1])
                            .size(88.0, 20.0)
                            .align(Align::Center)
                            .truncate_fade()
                            .help(total)
                            .font(font(13.0, 650.0))
                            .color(t.text),
                    );
            }
        }
        if data.negatives {
            card = card.child(
                text("Positive values only")
                    .key(format!("chart-{i}-positive-only"))
                    .absolute(226.0, 236.0)
                    .font(font(11.0, 500.0))
                    .color(t.muted),
            );
        }
        card.shape(shape)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::Canvas;
    use crate::engine::Rect;

    #[test]
    fn smallest_categories_share_one_slice_without_losing_value() {
        let mut canvas = Canvas::new();
        let p = canvas.project_mut();
        let table = &mut p.tables[0];
        table.rows = 11;
        for r in 1..=10 {
            table.sheet.enter(Pos::new(1, r), &r.to_string());
        }
        p.recalculate();
        let plot = Plot::new(p, 0, Rect::new(Pos::new(0, 0), Pos::new(1, 10)));
        let data = Breakdown::new(&plot, 1);
        assert_eq!(data.slices.len(), 8);
        let other = data.slices.last().unwrap();
        assert_eq!(other.row, None);
        assert!((data.total - 55.0).abs() < 1e-12);
        assert!((other.share * data.total - 6.0).abs() < 1e-12);
        let colors = plot.slice_colors(1, &crate::theme::theme(false));
        assert_eq!(colors[1], colors[3]);
        assert_ne!(colors[1], colors[4]);
    }
}
