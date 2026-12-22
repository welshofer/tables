//! Grouped columns, horizontal bars and lines share a signed value axis.

use super::{ChartKind, Plot, SIZE, color, swatch};
use crate::engine::Pos;
use crate::theme::{Theme, font};
use rune::{Align, El, LineCap, Shape, canvas, el, row, text};

const TOP: f32 = 75.0;
const BOTTOM: f32 = 220.0;

impl Plot<'_> {
    fn legend(&self, t: &Theme) -> El {
        let mut legend = row().absolute(16.0, 41.0).items_center().gap(14.0);
        for &c in self.series.iter().take(3) {
            legend = legend.child(
                row()
                    .items_center()
                    .gap(6.0)
                    .child(swatch(color(t, self.range, c)))
                    .child(
                        text(self.name(c))
                            .max_w(88.0)
                            .truncate_fade()
                            .font(font(12.0, 500.0))
                            .color(t.text),
                    ),
            );
        }
        if self.series.len() > 3 {
            legend = legend.child(
                text(format!("+{}", self.series.len() - 3))
                    .font(font(12.0, 500.0))
                    .color(t.muted),
            );
        }
        legend
    }

    pub(super) fn draw_cartesian(&self, card: El, t: &Theme, i: usize, kind: ChartKind) -> El {
        let mut card = card.child(self.legend(t));
        let horizontal = kind == ChartKind::Bar;
        let line = kind == ChartKind::Line;
        let left = if horizontal { 88.0 } else { 62.0 };
        let width = SIZE[0] - left - if horizontal { 32.0 } else { 16.0 };
        let height = BOTTOM - TOP;

        // Normalize before subtracting so even the span from -f64::MAX to
        // f64::MAX stays finite. Keep an axis when all the values are zero.
        let magnitude = self.max.max(-self.min);
        let (scale, low, high) = if magnitude == 0.0 {
            (1.0, 0.0, 1.0)
        } else {
            (magnitude, self.min / magnitude, self.max / magnitude)
        };
        let position = |n: f64| {
            let fraction = ((n / scale - low) / (high - low)) as f32;
            if horizontal {
                left + fraction * width
            } else {
                BOTTOM - fraction * height
            }
        };
        let baseline = position(0.0);
        let y_label = |label: String, y| {
            axis_label(t, label)
                .absolute(4.0, y - 8.0)
                .size(left - 12.0, 16.0)
                .align(Align::End)
        };
        let x_label = |label: String, x: f32, w: f32| {
            axis_label(t, label)
                .absolute((x - w / 2.0).clamp(4.0, SIZE[0] - w - 4.0), BOTTOM + 7.0)
                .size(w, 18.0)
                .align(Align::Center)
        };
        for n in (0..=4)
            .map(|step| (low * (4 - step) as f64 + high * step as f64) * 0.25 * scale)
            .filter(|&n| (position(n) - baseline).abs() >= if horizontal { 56.0 } else { 16.0 })
            .chain([0.0])
        {
            let at = position(n);
            let ink = if n == 0.0 { t.faint } else { t.line };
            let label = if n == 0.0 {
                "0".to_owned()
            } else {
                self.tick(n)
            };
            card = if horizontal {
                card.child(el().absolute(at, TOP).size(1.0, height).fill(ink))
                    .child(x_label(label, at, 54.0))
            } else {
                card.child(el().absolute(left, at).size(width, 1.0).fill(ink))
                    .child(y_label(label, at))
            };
        }

        // Plot::rows omits rows without any numbers. A missing measurement
        // must break a line even if every series is blank at that category.
        // Filtered rows occupy no space in any chart.
        let rows = if line {
            (self.rows[0]..=*self.rows.last().unwrap())
                .filter(|&r| self.p.tables[self.table].row_visible(r))
                .collect()
        } else {
            self.rows.clone()
        };
        let (start, span, spacing) = if horizontal {
            (TOP, height, 18.0)
        } else {
            (left, width, 48.0)
        };
        let group = span / rows.len() as f32;
        let stride = (spacing / group).ceil() as usize;
        let mid = |k: usize| start + (k as f32 + 0.5) * group;
        let categories: Vec<_> = rows.iter().map(|&r| self.category(r)).collect();
        for k in (0..rows.len()).step_by(stride) {
            let label = categories[k].clone();
            card = card.child(if horizontal {
                y_label(label, mid(k))
            } else {
                x_label(label, mid(k), stride as f32 * group - 4.0)
            });
        }

        let step = (group * 0.76 / self.series.len() as f32).min(50.0);
        let mut lines = Shape::new();
        let mut marks = Vec::new();
        for (j, &c) in self.series.iter().enumerate() {
            let ink = color(t, self.range, c);
            let name = self.name(c);
            let mut previous = None;
            for (k, &r) in rows.iter().enumerate() {
                let at = Pos::new(c, r);
                let Some(n) = self.number(at) else {
                    previous = None;
                    continue;
                };
                let value = position(n);
                let mark = if line {
                    let point = [mid(k), value];
                    if let Some(from) = previous {
                        lines = lines.segment(from, point, 2.25, LineCap::Round, ink);
                    }
                    previous = Some(point);
                    let radius = (group * 0.33).clamp(1.75, 4.0);
                    el().key(format!("chart-{i}-point-{at}"))
                        .absolute(mid(k) - radius, value - radius)
                        .size(2.0 * radius, 2.0 * radius)
                        .radius(radius)
                        .fill(ink)
                        .border((radius * 0.35).min(1.5), t.bg)
                } else {
                    let offset = mid(k) + (j as f32 + 0.06 - self.series.len() as f32 / 2.0) * step;
                    let edge = value.min(baseline);
                    let length = (value - baseline).abs();
                    let thickness = 0.88 * step;
                    let bar = el()
                        .key(format!("chart-{i}-bar-{at}"))
                        .fill(ink)
                        .radius(2.0_f32.min(step * 0.25));
                    if horizontal {
                        bar.absolute(edge, offset).size(length, thickness)
                    } else {
                        bar.absolute(offset, edge).size(thickness, length)
                    }
                };
                let val = self.p.results.display(self.table, at);
                let label = format!("{} · {name} · {val}", categories[k]);
                marks.push(mark.label(label.clone()).help(label));
            }
        }
        if line {
            card = card.child(
                canvas(lines)
                    .absolute(0.0, 0.0)
                    .size(SIZE[0], SIZE[1])
                    .inert(),
            );
        }
        card.children(marks)
    }
}

fn axis_label(t: &Theme, label: String) -> El {
    text(label)
        .align_y(Align::Center)
        .truncate_fade()
        .font(font(11.0, 450.0))
        .color(t.muted)
}
