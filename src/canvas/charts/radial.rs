//! One value per category. Keep small parts readable without changing their total.
use super::{Chart, ChartKind, Plot, message, swatch};
use crate::engine::{Format, Pos, Value, value};
use crate::theme::{Theme, font, text_width};
use rune::{Align, Color, El, LineCap, Path, Shape, row, text};
use std::f32::consts::{FRAC_PI_2, TAU};

pub(super) const LIMIT: usize = 8;
const TOP: f32 = 40.0;

struct Layout {
    center: [f32; 2],
    radius: f32,
    legend: [f32; 2],
    width: f32,
    columns: usize,
    pitch: f32,
    scale: f32,
}

impl Layout {
    fn new([w, h]: [f32; 2], count: usize, negatives: bool) -> Self {
        let scale = (w / super::SIZE[0])
            .min(h / super::SIZE[1])
            .sqrt()
            .clamp(0.92, 1.32);
        let gap = (w.min(h) * 0.06).round().clamp(12.0, 32.0);
        let width = w - 2.0 * gap;
        let height = h - TOP - gap;
        let lines = |columns| (count.div_ceil(columns) + 1 + usize::from(negatives)) as f32;
        let pitch = 21.0 * scale;
        let inset = 4.0 * scale;

        // Compare the available diameters. Below the plot, split a long
        // legend in two only when that leaves more room for the circle.
        let side = ((width - gap) * 0.47).clamp(130.0, 270.0 * scale);
        let across = (width - gap - side).min(height);
        let spare = height - gap - inset;
        let columns = if count >= 4 && spare - lines(1) * pitch < width {
            2
        } else {
            1
        };
        let below = (spare - lines(columns) * pitch).min(width);
        if below > across + 12.0 {
            let legend_width = width.min(270.0 * columns as f32 * scale);
            let y = TOP + (spare - lines(columns) * pitch - below) * 0.5;
            Self {
                center: [w * 0.5, y + below * 0.5],
                radius: below * 0.5,
                legend: [(w - legend_width) * 0.5, y + below + gap],
                width: legend_width,
                columns,
                pitch,
                scale,
            }
        } else {
            // Even with all eight categories, reserve a full line for the
            // heading and, when needed, the positive-only note.
            let pitch = pitch.min((height - inset) / lines(1));
            let x = (w - across - gap - side) * 0.5;
            let y = TOP + height * 0.5;
            Self {
                center: [x + across * 0.5, y],
                radius: across * 0.5,
                legend: [x + across + gap, y - (pitch * lines(1) + inset) * 0.5],
                width: side,
                columns: 1,
                pitch,
                scale,
            }
        }
    }

    fn row(&self, k: usize) -> [f32; 3] {
        let step = (self.width + 12.0) / self.columns as f32;
        let x = self.legend[0] + (k % self.columns) as f32 * step;
        let y = self.legend[1] + 4.0 * self.scale + (1 + k / self.columns) as f32 * self.pitch;
        [x, y, step - 12.0]
    }

    fn point(&self, angle: f32, distance: f32) -> [f32; 2] {
        [
            self.center[0] + angle.cos() * distance,
            self.center[1] + angle.sin() * distance,
        ]
    }
}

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
                chart.size,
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
        let layout = Layout::new(chart.size, count, data.negatives);
        let Layout {
            center,
            radius,
            scale,
            pitch,
            ..
        } = layout;
        let [x, y] = layout.legend;
        card = card.child(
            text(self.name(column))
                .key(format!("chart-{i}-series-{column}"))
                .absolute(x, y)
                .size(layout.width, pitch)
                .align_y(Align::Center)
                .truncate_fade()
                .font(font(13.0 * scale, 600.0))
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
            let [x, y, width] = layout.row(k);
            let amount_size = (11.5 * scale).max(11.0);
            let amount_width = width * 0.49;
            let amount = if text_width(&amount, false) * amount_size / 13.0 > amount_width
                && self.unit == format
                && format != Format::Date
                && data.total.is_finite()
            {
                self.tick(data.total * slice.share)
            } else {
                amount
            };
            card = card.child(
                row()
                    .key(format!("chart-{i}-slice-{id}"))
                    .absolute(x, y)
                    .size(width, pitch)
                    .gap(if width < 160.0 { 4.0 } else { 6.0 })
                    .items_center()
                    .label(tip.clone())
                    .help(tip)
                    .child(swatch(ink))
                    .child(
                        text(category)
                            .grow(1.0)
                            .min_w(0.0)
                            .truncate_fade()
                            .font(font(12.0 * scale, 450.0))
                            .color(t.text),
                    )
                    .child(
                        text(amount)
                            .max_w(amount_width)
                            .truncate_fade()
                            .font(font(amount_size, 500.0))
                            .color(t.muted),
                    ),
            );
            shape = shape.fill_path(
                &Path::arc(center, radius, start, end)
                    .line_to(center)
                    .close(),
                ink,
            );
            // A label has to fit between the two rays as well as inside
            // the ring. Narrow slices keep the percentage in their tooltip.
            let distance = radius
                * if donut {
                    0.76
                } else if count == 1 {
                    0.0
                } else {
                    0.64
                };
            let half_angle = ((end - start) * 0.5).min(FRAC_PI_2);
            let room = (distance * half_angle.sin()).min(radius - distance);
            let font_size = 12.0 * scale;
            let half_width = 0.5 * text_width(&label, true) * font_size / 13.0;
            if count == 1 || room >= half_width.hypot(font_size * 0.6) + 1.0 {
                let [x, y] = layout.point((start + end) / 2.0, distance);
                card = card.child(
                    text(label)
                        .key(format!("chart-{i}-percent-{id}"))
                        .absolute(x - 22.0 * scale, y - 9.0 * scale)
                        .size(44.0 * scale, 18.0 * scale)
                        .align(Align::Center)
                        .align_y(Align::Center)
                        .font(font(font_size, 650.0))
                        .color(if t.dark { t.bg } else { Color::WHITE })
                        .inert(),
                );
            }
            start = end;
        }
        if count > 1 {
            let mut angle = -FRAC_PI_2;
            for s in &data.slices {
                shape = shape.line(
                    center,
                    layout.point(angle, radius),
                    1.4 * scale,
                    LineCap::Butt,
                    t.bg,
                );
                angle += TAU * s.share as f32;
            }
        }
        if donut {
            let [x, y] = center;
            let hole = radius * 0.52;
            shape = shape.rounded_rect([x - hole, y - hole, 2.0 * hole, 2.0 * hole], hole, t.bg);
            if data.total.is_finite() && format != Format::Date {
                let total = formatted(data.total);
                let height = 18.0 * scale;
                let width = 2.0 * (hole * hole - height * height).sqrt() - 4.0;
                let shown = if text_width(&total, true) * scale > width && self.unit == format {
                    self.tick(data.total)
                } else {
                    total.clone()
                };
                card = card
                    .child(
                        text("Total")
                            .absolute(x - width * 0.5, y - height)
                            .size(width, height)
                            .align(Align::Center)
                            .align_y(Align::Center)
                            .font(font(11.0 * scale, 500.0))
                            .color(t.muted),
                    )
                    .child(
                        text(shown)
                            .key(format!("chart-{i}-total"))
                            .absolute(x - width * 0.5, y)
                            .size(width, height)
                            .align(Align::Center)
                            .align_y(Align::Center)
                            .truncate_fade()
                            .help(total)
                            .font(font(13.0 * scale, 650.0))
                            .color(t.text),
                    );
            }
        }
        if data.negatives {
            let [_, last_y, _] = layout.row(count - 1);
            card = card.child(
                text("Positive values only")
                    .key(format!("chart-{i}-positive-only"))
                    .absolute(layout.legend[0], last_y + pitch)
                    .size(layout.width, pitch)
                    .align_y(Align::Center)
                    .font(font((11.0 * scale).max(10.5), 500.0))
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
    fn full_legend_and_note_stay_clear_of_the_disk_and_card_edges() {
        for [w, h] in [
            super::super::MIN_SIZE,
            super::super::SIZE,
            [300.0, 390.0],
            [320.0, 640.0],
            [8192.0, 210.0],
            [300.0, 8192.0],
            super::super::MAX_SIZE,
        ] {
            let layout = Layout::new([w, h], LIMIT, true);
            let [x, y] = layout.center;
            let r = layout.radius;
            assert!(x >= r && x + r <= w && y - r >= TOP && y + r <= h);
            let [left, top] = layout.legend;
            assert!(left >= x + r || top >= y + r);
            assert!(layout.pitch >= 15.0 && top >= TOP);
            for k in 0..LIMIT {
                let [x, y, width] = layout.row(k);
                assert!(x >= 10.0 && x + width <= w - 10.0 && width >= 120.0);
                // Last category, plus room underneath for the note.
                assert!(y + 2.0 * layout.pitch <= h - 10.0);
            }
        }
    }

    #[test]
    fn resize_uses_the_larger_axis_and_reflows_the_legend() {
        let wide = Layout::new([600.0, 330.0], LIMIT, false);
        assert!(wide.legend[0] > wide.center[0] + wide.radius);
        let tall = Layout::new([330.0, 410.0], LIMIT, false);
        assert!(tall.legend[1] > tall.center[1] + tall.radius);
        assert_eq!(tall.columns, 2);
        let taller = Layout::new([330.0, 640.0], LIMIT, false);
        assert!(taller.radius > tall.radius);
        assert_eq!(taller.columns, 1);
    }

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
        let colors = plot.slice_colors(1, &crate::theme::theme(false, false));
        assert_eq!(colors[1], colors[3]);
        assert_ne!(colors[1], colors[4]);
    }
}
