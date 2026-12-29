//! Columns, horizontal bars, lines and areas share a signed value axis.

use super::axis::{Axis, Count, Measure};
use super::{Chart, ChartKind, Plot, SIZE, swatch};
use crate::engine::{Format, Pos, Value, date, value};
use crate::theme::{Theme, font};
use rune::{Align, Color, El, LineCap, Path, Shape, canvas, col, el, row, text};

/// From where to where on the value axis a mark goes, as multiples of `largest`, so that sums stay
/// finite. None where a value is missing.
type Span = Option<(f64, f64)>;

/// The area between two lines from one point to the next, in shapes without a dent. Where the lines
/// cross, there is one on either side.
fn strip([from, to]: [[f32; 2]; 2], [next_from, next_to]: [[f32; 2]; 2]) -> Vec<Vec<[f32; 2]>> {
    let (before, after) = (to[1] - from[1], next_to[1] - next_from[1]);
    if before * after >= 0.0 {
        return vec![vec![from, to, next_to, next_from]];
    }
    let part = before / (before - after);
    let cross = [0, 1].map(|axis| to[axis] + part * (next_to[axis] - to[axis]));
    vec![vec![from, to, cross], vec![cross, next_to, next_from]]
}

impl Plot<'_> {
    pub(super) fn measure(&self, whole: bool) -> Measure {
        match self.unit {
            Format::Custom(own) if own.kind() == Format::Date && date::hours_only(own.text()) => {
                Measure::Time
            }
            unit if whole && !matches!(unit.kind(), Format::Currency | Format::Percent) => {
                Measure::Whole
            }
            _ => Measure::Plain,
        }
    }

    /// About the largest value on either side of zero. A power of two, which divides exactly.
    pub(super) fn largest(&self, bounds: [Option<f64>; 2]) -> f64 {
        let largest = bounds
            .into_iter()
            .flatten()
            .map(f64::abs)
            .fold(self.max.max(-self.min), f64::max);
        match largest {
            0.0 => 1.0,
            // The logarithm of the largest number there is comes out as 1024, one too many.
            largest => largest.log2().floor().min(1023.0).exp2(),
        }
    }

    /// Each value of each series, from zero or on top of the series before it.
    pub(super) fn spans(
        &self,
        rows: &[u32],
        kind: ChartKind,
        stacked: bool,
        scale: f64,
    ) -> Vec<Vec<Span>> {
        let area = kind == ChartKind::Area;
        let mut ends = vec![[0.0_f64; 2]; rows.len()];
        let mut span = |c: u32, k: usize| {
            let n = self.number(Pos::new(c, rows[k])).map(|n| n / scale);
            if !stacked {
                return n.map(|n| (0.0, n));
            }
            // An area goes on where nothing is added.
            let n = if area { Some(n.unwrap_or(0.0)) } else { n }?;
            // Columns below zero hang down from it. Areas follow the running total.
            let end = &mut ends[k][usize::from(n < 0.0 && !area)];
            let from = *end;
            *end += n;
            Some((from, *end))
        };
        let series = self.series.iter();
        series
            .map(|&c| (0..rows.len()).map(|k| span(c, k)).collect())
            .collect()
    }

    // Long series names share the available width. A second row is worth
    // the space only on taller cards. Reserve room for the overflow count.
    pub(super) fn legend(&self, t: &Theme, i: usize, font_size: f32) -> (El, f32, f32) {
        let [w, h] = self.p.charts[i].size;
        let chart = &self.p.charts[i];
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
            let mut line = row().h(line_height.max(24.0)).items_center().gap(gap);
            for &c in cols {
                let name = self.name(c);
                let item = row()
                    .items_center()
                    .gap(6.0)
                    .child(swatch(chart.color(t, self.p, self.table, self.range, c)))
                    .child(
                        text(name.clone())
                            .key(format!("chart-{i}-legend-{c}"))
                            .help(name)
                            .max_w(label_width)
                            .truncate_fade()
                            .font(font(font_size, 500.0))
                            .color(t.text),
                    );
                line = line.child(super::colors::entry(
                    item,
                    self,
                    chart,
                    c,
                    format!("chart-{i}-color-{c}"),
                ));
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
        (
            legend,
            41.0 + (line_height + 5.0) * lines as f32 - 5.0,
            (line_height.max(24.0) + 5.0) * lines as f32 - 5.0,
        )
    }

    pub(super) fn draw_cartesian(&self, card: El, t: &Theme, i: usize, chart: &Chart) -> El {
        let kind = chart.kind;
        let [w, h] = self.p.charts[i].size;
        let zoom = (w / SIZE[0]).min(h / SIZE[1]).sqrt().clamp(1.0, 1.2);
        let legend = super::legend::layout(self, t, i, 12.0 * zoom);
        let legend_end = legend.top;
        let mut card = card.child(legend.element);
        let horizontal = kind == ChartKind::Bar;
        let area = kind == ChartKind::Area;
        let mixed = self.series.iter().any(|&c| self.line_series(chart, c));
        let line = kind == ChartKind::Line || area || mixed;
        let as_line =
            |j: usize| kind == ChartKind::Line || area || self.line_series(chart, self.series[j]);
        let stacked = chart.stacked && kind.stacks() && self.series.len() > 1 && !mixed;

        // Plot::rows omits rows without any numbers. A missing measurement
        // must break a line even if every series is blank at that category.
        // Filtered rows occupy no space in any chart.
        let rows = self.chart_rows(chart);
        let bounds = if super::bounds::supported(kind) {
            chart.bounds
        } else {
            [None; 2]
        };
        let scale = self.largest(bounds);
        let spans = self.spans(&rows, kind, stacked, scale);
        let log = self.positive[1];
        let ends = spans.iter().flatten().flatten().map(|(_, end)| *end);
        let first = if log {
            (f64::INFINITY, 0.0)
        } else {
            (0.0_f64, 0.0_f64)
        };
        let (least, most) = ends.fold(first, |(least, most), n| (least.min(n), most.max(n)));
        if log && most == 0.0 {
            return super::message(card, t, chart.size, super::NONE_POSITIVE);
        }
        let label_left = if chart.axis_titles[1].is_some() {
            28.0
        } else {
            4.0
        };
        let left = (if horizontal {
            (w * 0.21).clamp(74.0, 150.0)
        } else {
            62.0 * zoom
        }) + label_left
            - 4.0;
        let right = (if horizontal {
            // The longest bar has its value behind it as well.
            let room = if chart.values && !stacked { 24.0 } else { 0.0 };
            (32.0 + room) * zoom
        } else {
            (w * 0.038).clamp(14.0, 32.0)
        }) + legend.right;
        let top = legend_end + (h * 0.065).clamp(12.0, 26.0);
        let bottom = h
            - legend.bottom
            - (h * 0.154).clamp(35.0, 56.0)
            - if chart.axis_titles[0].is_some() {
                22.0
            } else {
                0.0
            };
        let width = w - left - right;
        let height = bottom - top;

        let (axis, interval, clearance) = if horizontal {
            (width, 76.0, 56.0)
        } else {
            (height, 36.0, 18.0)
        };
        let original = axis
            + if horizontal {
                label_left - 4.0 + legend.right
            } else if chart.axis_titles[0].is_some() {
                22.0 + legend.bottom - (legend.automatic_top - legend_end)
            } else {
                legend.bottom - (legend.automatic_top - legend_end)
            };
        let steps = chart.steps.map_or_else(
            || (original / (interval * zoom)).round().clamp(2.0, 16.0) as usize,
            usize::from,
        );
        // Keep an axis when all the values are zero.
        let (low, high) = if log {
            super::axis::positive(least, most, bounds.map(|n| n.map(|n| n / scale)))
        } else {
            super::bounds::range(least, most, bounds.map(|n| n.map(|n| n / scale)))
        };
        let whole = spans
            .iter()
            .flatten()
            .flatten()
            .all(|(_, n)| (n * scale).fract() == 0.0);
        let typed = bounds.map(|n| n.is_some_and(|n| n > 0.0 || !log));
        let lines = if log {
            // Whatever isn't a line stands on the axis and needs some height.
            let room = area || (0..self.series.len()).any(|j| !as_line(j));
            Axis::logarithmic(low * scale, high * scale, typed, steps, room)
        } else {
            let count = match chart.steps {
                Some(_) => Count::Exactly(steps),
                None => Count::About(steps),
            };
            Axis::new(low * scale, high * scale, typed, count, self.measure(whole))
        };
        let (low, high, lines) = lines.map_or_else(
            || {
                let line = |step| {
                    let fraction = step as f64 / steps as f64;
                    low * (1.0 - fraction) + high * fraction
                };
                (low, high, (0..=steps).map(line).collect())
            },
            |axis| {
                let lines: Vec<_> = axis.ticks.iter().map(|n| n / scale).collect();
                (axis.low / scale, axis.high / scale, lines)
            },
        );
        let position = |n: f64| {
            let part = if log {
                super::axis::part(n, low, high)
            } else {
                (n - low) / (high - low)
            };
            let fraction = part.clamp(-4096.0, 4096.0) as f32;
            if horizontal {
                left + fraction * width
            } else {
                bottom - fraction * height
            }
        };
        let baseline = position(0.0);
        let axis_label = |label: String| {
            text(label.clone())
                .label(label.clone())
                .help(label)
                .align_y(Align::Center)
                .truncate_fade()
                .font(font(11.0 * zoom, 450.0))
                .color(t.muted)
        };
        let y_label = |label: String, y| {
            axis_label(label)
                .absolute(label_left, y - 8.0 * zoom)
                .size(left - label_left - 8.0, 16.0 * zoom)
                .align(Align::End)
        };
        let x_label = |label: String, x: f32, space: f32| {
            let left = (x - space / 2.0).clamp(4.0, w - space - 4.0);
            axis_label(label)
                .absolute(left, bottom + 7.0)
                .size(space, 18.0 * zoom)
                .align(Align::Center)
        };
        let values: Vec<_> = lines
            .iter()
            .map(|n| n * scale)
            .chain(std::iter::once(0.0))
            .collect();
        let room = if horizontal {
            54.0 * zoom
        } else {
            left - label_left - 8.0
        };
        let date = self.unit.kind() == Format::Date;
        let precise = bounds.iter().any(Option::is_some) && !log;
        // Each power of ten has a unit of its own: $100, $1K.
        let money = || super::ticks::currency(&values, self.unit, room, 11.0 * zoom);
        let axis_labels = if log { None } else { money() }.or_else(|| {
            (precise || date).then(|| {
                let label = |&n: &f64| match date {
                    true => value::display(&Value::Num(n), self.unit, None),
                    false => super::ticks::precise(n, self.unit),
                };
                let labels: Vec<_> = values.iter().map(label).collect();
                let size = super::ticks::fit(&labels, room, 11.0 * zoom);
                (labels, size)
            })
        });
        let value_font = axis_labels.as_ref().map_or(11.0 * zoom, |(_, size)| *size);
        let tick = |at, label| {
            if horizontal {
                (
                    x_label(label, at, 54.0 * zoom).font(font(value_font, 450.0)),
                    el().absolute(at, top).size(1.0, height),
                )
            } else {
                (
                    y_label(label, at).font(font(value_font, 450.0)),
                    el().absolute(left, at).size(width, 1.0),
                )
            }
        };
        let places = if log {
            3
        } else {
            super::ticks::places(&values)
        };
        for (step, &n) in lines.iter().enumerate() {
            let at = position(n);
            let distance = if chart.steps.is_none() {
                (n.abs() / (high - low) * original as f64) as f32
            } else {
                (at - baseline).abs()
            };
            let near_zero = low <= 0.0 && high >= 0.0 && distance < clearance * zoom;
            if near_zero && chart.steps.is_none() {
                continue;
            }
            // A stack can be higher than the largest number there is.
            let n = Some(n * scale).filter(|n| n.is_finite());
            let shown = axis_labels.as_ref().map_or_else(
                || n.map_or_else(String::new, |n| super::tick(self.unit, n, places)),
                |(labels, _)| labels[step].clone(),
            );
            let (label, rule) = tick(at, shown);
            if chart.grid_lines && at != baseline {
                card = card.child(
                    rule.key(format!("chart-{i}-grid-{step}"))
                        .a11y_hidden()
                        .fill(t.line),
                );
            }
            if !near_zero {
                card = card.child(label.key(format!("chart-{i}-tick-{step}")));
            }
        }
        let zero = axis_labels.as_ref().map_or_else(
            || "0".to_owned(),
            |(labels, _)| labels.last().unwrap().clone(),
        );
        let (zero, rule) = tick(baseline, zero);
        let crossed = low <= 0.0 && high >= 0.0;
        if crossed || log {
            card = card
                .child(
                    rule.key(format!("chart-{i}-baseline"))
                        .a11y_hidden()
                        .fill(t.faint),
                )
                .children(crossed.then_some(zero));
        }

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
        let columns: Vec<_> = (0..self.series.len()).filter(|&j| !as_line(j)).collect();
        let beside = if stacked {
            1
        } else if mixed {
            columns.len().max(1)
        } else {
            self.series.len()
        };
        let slot = |j: usize| {
            if mixed {
                columns.iter().position(|&c| c == j).unwrap_or(0)
            } else {
                j
            }
        };
        let step = (group * 0.76 / beside as f32).min(max_step);
        let radius = (group * 0.33).clamp(1.75, 4.0 * zoom);
        let mut lines = Shape::new();
        let (mut marks, mut points, mut labels, mut taken) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let place = |j: usize, k: usize, (from, to): (f64, f64)| {
            let (origin, value) = (position(from), position(to));
            if as_line(j) {
                return [mid(k) - radius, value - radius, 2.0 * radius, 2.0 * radius];
            }
            let j = if stacked { 0.0 } else { slot(j) as f32 };
            let offset = mid(k) + (j + 0.06 - beside as f32 / 2.0) * step;
            let (edge, length) = (value.min(origin), (value - origin).abs());
            match horizontal {
                true => [edge, offset, length, 0.88 * step],
                false => [offset, edge, 0.88 * step, length],
            }
        };
        if chart.values && !stacked {
            // A value on or next to another mark would be read as the value of that one.
            for (j, &c) in self.series.iter().enumerate() {
                for (k, &r) in rows.iter().enumerate() {
                    let mark = spans[j][k].map(|span| place(j, k, span));
                    taken.extend(mark.map(|mark| (Pos::new(c, r), mark)));
                }
            }
        }
        for (j, &c) in self.series.iter().enumerate() {
            let line = as_line(j);
            let ink = chart.color(t, self.p, self.table, self.range, c);
            let name = self.name(c);
            if area {
                // Series that stand on each other don't overlap, so their colors can be solid.
                let paint = match stacked {
                    true => t.bg.mix(ink, 0.55),
                    false => ink.alpha(0.24),
                };
                let ends = |k: usize| {
                    let (from, to) = spans[j].get(k).copied().flatten()?;
                    Some([from, to].map(|n| [mid(k), position(n)]))
                };
                for k in 1..rows.len() {
                    if let (Some(left), Some(mut right)) = (ends(k - 1), ends(k)) {
                        if stacked {
                            // A hair of overlap leaves no gap between two strips.
                            right.iter_mut().for_each(|end| end[0] += 0.5);
                        }
                        for corners in strip(left, right) {
                            let start = Path::new().move_to(corners[0]);
                            let path = corners[1..].iter().copied().fold(start, Path::line_to);
                            lines = lines.fill_path(&path.close(), paint);
                        }
                    }
                }
            }
            let mut previous = None;
            for (k, &r) in rows.iter().enumerate() {
                let at = Pos::new(c, r);
                let Some(span) = spans[j][k] else {
                    previous = None;
                    continue;
                };
                let (origin, value) = (position(span.0), position(span.1));
                let [x, y, wide, tall] = place(j, k, span);
                let mark = if line {
                    let point = [mid(k), value];
                    if let Some(from) = previous {
                        lines = lines.segment(from, point, 2.25 * zoom, LineCap::Round, ink);
                    }
                    previous = Some(point);
                    el().key(format!("chart-{i}-point-{at}"))
                        .radius(radius)
                        .border((radius * 0.35).min(1.5), t.bg)
                } else {
                    el().key(format!("chart-{i}-bar-{at}"))
                        .radius(2.0_f32.min(step * 0.25))
                };
                let mark = mark.absolute(x, y).size(wide, tall).fill(ink);
                if self.number(at).is_none() {
                    // The area only goes on here.
                    continue;
                }
                if let Some(n) = self.number(at).filter(|n| {
                    chart.values
                        && (bounds.iter().all(Option::is_none)
                            || *n / scale >= low && *n / scale <= high)
                }) {
                    let label = if bounds.iter().any(Option::is_some) {
                        self.p.results.display(self.table, at)
                    } else {
                        self.tick(n)
                    };
                    let long = label.chars().count() as f32 * 6.4 * zoom + 4.0;
                    // As high as a digit, with a little room. Next to a point it takes more to tell
                    // which one is meant.
                    let high = if line { 13.0 } else { 9.0 } * zoom;
                    let extent = (value - origin).abs();
                    // Away from zero is up in columns and to the right in bars.
                    let way = if (n < 0.0) == horizontal { -1.0 } else { 1.0 };
                    let across = mid(k) + (slot(j) as f32 + 0.5 - beside as f32 / 2.0) * step;
                    let on = if area { t.text } else { t.bg };
                    // The best place first, then where it could go instead.
                    let places = match (horizontal, stacked) {
                        (true, true) if extent >= long && step >= 13.0 * zoom => {
                            vec![((origin + value) / 2.0, mid(k), on)]
                        }
                        (false, true) if extent >= 13.0 * zoom && (line || step >= long) => {
                            vec![(mid(k), (origin + value) / 2.0, on)]
                        }
                        (true, false) if step >= high => {
                            let away = way * (long / 2.0 + 3.0);
                            let within = extent >= long + 8.0 && tall >= 12.0 * zoom;
                            let within = within.then_some((value - away, across, on));
                            let beyond = std::iter::once((value + away, across, t.text));
                            beyond.chain(within).collect()
                        }
                        (false, false) if line && group >= long => [-11.0, 11.0]
                            .map(|dy| (mid(k), value + dy * zoom, t.text))
                            .to_vec(),
                        // Wider than its column, it can still have room on one side.
                        (false, false) if !line && group >= long => {
                            let away = way * 8.0 * zoom;
                            let aside = ((long - wide) / 2.0).max(0.0);
                            let within = extent >= 19.0 * zoom && wide >= long;
                            let within = within.then_some((across, value - away, on));
                            let beyond = [0.0, -aside, aside];
                            let beyond = beyond.map(|dx| (across + dx, value + away, t.text));
                            beyond.into_iter().chain(within).collect()
                        }
                        _ => vec![],
                    };
                    let clear = |&&(x, y, _): &&(f32, f32, Color)| {
                        let (x, y) = (x - long / 2.0, y - high / 2.0);
                        let others = taken.iter().filter(|(mark, _)| *mark != at);
                        (x >= left - 2.0 && x + long <= w - legend.right - 3.0)
                            && (y >= legend_end - 3.0 && y + high <= bottom + 6.0)
                            && others
                                .map(|(_, taken)| taken)
                                .all(|&[left, top, wide, tall]| {
                                    let beside = x + long <= left || left + wide <= x;
                                    beside || y + high <= top || top + tall <= y
                                })
                    };
                    if let Some(&(x, y, ink)) = places.iter().find(clear) {
                        let x = x - long / 2.0;
                        taken.push((at, [x, y - high / 2.0, long, high]));
                        labels.push(
                            text(label)
                                .key(format!("chart-{i}-value-{at}"))
                                .absolute(x, y - 6.5 * zoom)
                                .size(long, 13.0 * zoom)
                                .align(Align::Center)
                                .align_y(Align::Center)
                                .font(font(10.5 * zoom, 550.0))
                                .color(ink)
                                .inert(),
                        );
                    }
                }
                let val = self.p.results.display(self.table, at);
                let label = format!("{} · {name} · {val}", categories[k]);
                let mark = mark.label(label.clone()).help(label);
                if line {
                    points.push(mark);
                } else {
                    marks.push(mark);
                }
            }
        }
        card = super::titles::draw(card, chart, t, i, [left, top, width, height], legend.bottom);
        let lines = line.then(|| {
            canvas(lines)
                .key(format!("chart-{i}-lines"))
                .absolute(0.0, 0.0)
                .size(w, h)
                .inert()
                .a11y_hidden()
        });
        let card = if bounds.iter().any(Option::is_some) {
            card.child(super::bounds::clip(
                el().children(marks).children(lines).children(points),
                [left, top, width, height],
                [w, h],
                i,
            ))
            .children(labels)
        } else {
            card.children(marks)
                .children(lines)
                .children(points)
                .children(labels)
        };
        card.children(self.draw_trends(
            t,
            i,
            chart,
            &rows,
            |x, y| [start + (x as f32 - 0.5) * group, position(y / scale)],
            [left, top, width, height],
        ))
    }
}
