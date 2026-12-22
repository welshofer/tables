//! Grouped columns, horizontal bars and lines share a signed value axis.

use super::{ChartKind, Plot, SIZE, color, swatch};
use crate::engine::Pos;
use crate::theme::{Theme, font};
use rune::{Align, El, LineCap, Shape, canvas, col, el, row, text};

impl Plot<'_> {
    // Long series names share the available width. A second row is worth
    // the space only on taller cards. Reserve room for the overflow count.
    fn legend(&self, t: &Theme, i: usize, font_size: f32) -> (El, f32) {
        let [w, h] = self.p.charts[i].size;
        let gap = (w * 0.03).clamp(10.0, 18.0);
        let room = w - 32.0 + gap;
        let item = gap + 9.0 + 6.0;
        let capacity = ((room / (item + 5.0 * font_size)) as usize).max(1);
        let shown = self
            .series
            .len()
            .min(capacity * if h >= 400.0 { 2 } else { 1 });
        let hidden = self.series.len() - shown;
        let lines = shown.div_ceil(capacity);
        let line_height = font_size + 5.0;
        let mut legend = col().absolute(16.0, 41.0).gap(5.0);
        for (index, cols) in self.series[..shown].chunks(capacity).enumerate() {
            let more = hidden > 0 && index + 1 == lines;
            let reserve = if more { 30.0 + gap } else { 0.0 };
            let label_width = (room - reserve) / cols.len() as f32 - item;
            let mut line = row().h(line_height).items_center().gap(gap);
            for &c in cols {
                let name = self.name(c);
                line = line.child(
                    row()
                        .items_center()
                        .gap(6.0)
                        .child(swatch(color(t, self.range, c)))
                        .child(
                            text(name.clone())
                                .key(format!("chart-{i}-legend-{c}"))
                                .help(name)
                                .max_w(label_width)
                                .truncate_fade()
                                .font(font(font_size, 500.0))
                                .color(t.text),
                        ),
                );
            }
            if more {
                line = line.child(
                    text(format!("+{hidden}"))
                        .font(font(font_size, 500.0))
                        .color(t.muted),
                );
            }
            legend = legend.child(line);
        }
        (legend, 41.0 + (line_height + 5.0) * lines as f32 - 5.0)
    }

    pub(super) fn draw_cartesian(&self, card: El, t: &Theme, i: usize, kind: ChartKind) -> El {
        let [w, h] = self.p.charts[i].size;
        let zoom = (w / SIZE[0]).min(h / SIZE[1]).sqrt().clamp(1.0, 1.2);
        let (legend, legend_end) = self.legend(t, i, 12.0 * zoom);
        let mut card = card.child(legend);
        let horizontal = kind == ChartKind::Bar;
        let line = kind == ChartKind::Line;
        let left = if horizontal {
            (w * 0.21).clamp(74.0, 150.0)
        } else {
            62.0 * zoom
        };
        let right = if horizontal {
            32.0 * zoom
        } else {
            (w * 0.038).clamp(14.0, 32.0)
        };
        let top = legend_end + (h * 0.065).clamp(12.0, 26.0);
        let bottom = h - (h * 0.154).clamp(35.0, 56.0);
        let width = w - left - right;
        let height = bottom - top;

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
                bottom - fraction * height
            }
        };
        let baseline = position(0.0);
        let axis_label = |label: String| {
            text(label.clone())
                .help(label)
                .align_y(Align::Center)
                .truncate_fade()
                .font(font(11.0 * zoom, 450.0))
                .color(t.muted)
        };
        let y_label = |label: String, y| {
            axis_label(label)
                .absolute(4.0, y - 8.0 * zoom)
                .size(left - 12.0, 16.0 * zoom)
                .align(Align::End)
        };
        let x_label = |label: String, x: f32, space: f32| {
            let left = (x - space / 2.0).clamp(4.0, w - space - 4.0);
            axis_label(label)
                .absolute(left, bottom + 7.0)
                .size(space, 18.0 * zoom)
                .align(Align::Center)
        };
        let (axis, interval, clearance) = if horizontal {
            (width, 76.0, 56.0)
        } else {
            (height, 36.0, 18.0)
        };
        let steps = (axis / (interval * zoom)).round().clamp(2.0, 16.0) as usize;
        let tick = |at, label| {
            if horizontal {
                (
                    x_label(label, at, 54.0 * zoom),
                    el().absolute(at, top).size(1.0, height),
                )
            } else {
                (y_label(label, at), el().absolute(left, at).size(width, 1.0))
            }
        };
        for step in 0..=steps {
            let fraction = step as f64 / steps as f64;
            let n = (low * (1.0 - fraction) + high * fraction) * scale;
            let at = position(n);
            if (at - baseline).abs() < clearance * zoom {
                continue;
            }
            let (label, rule) = tick(at, self.tick(n));
            card = card
                .child(rule.fill(t.line))
                .child(label.key(format!("chart-{i}-tick-{step}")));
        }
        let (zero, rule) = tick(baseline, "0".to_owned());
        card = card
            .child(rule.key(format!("chart-{i}-baseline")).fill(t.faint))
            .child(zero);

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
            (top, height, 18.0 * zoom)
        } else {
            (left, width, 48.0 * zoom)
        };
        let group = span / rows.len() as f32;
        let stride = (spacing / group).ceil() as usize;
        let mid = |k: usize| start + (k as f32 + 0.5) * group;
        let categories: Vec<_> = rows.iter().map(|&r| self.category(r)).collect();
        for k in (0..rows.len()).step_by(stride) {
            let label = categories[k].clone();
            let category = if horizontal {
                y_label(label, mid(k))
            } else {
                // Keep the last label centered under its marks when the
                // stride skips categories near the edge.
                let room = (stride as f32 * group - 4.0).min(2.0 * (w - 8.0 - mid(k)));
                x_label(label, mid(k), room)
            };
            card = card.child(category.key(format!("chart-{i}-category-{}", rows[k])));
        }

        let max_step = (span / 7.0).min(axis / 2.0).max(50.0);
        let step = (group * 0.76 / self.series.len() as f32).min(max_step);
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
                        lines = lines.segment(from, point, 2.25 * zoom, LineCap::Round, ink);
                    }
                    previous = Some(point);
                    let radius = (group * 0.33).clamp(1.75, 4.0 * zoom);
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
            card = card.child(canvas(lines).absolute(0.0, 0.0).size(w, h).inert());
        }
        card.children(marks)
    }
}
