//! Paired numbers on two independently scaled axes.
use super::{Chart, Plot, color};
use crate::engine::{Format, Pos, value};
use crate::theme::{Theme, font};
use rune::{Align, El, el, text};

pub(super) fn round_step(raw: f64) -> f64 {
    let power = 10.0_f64.powi(raw.log10().floor() as i32);
    let part = raw / power;
    [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .find(|&n| n >= part)
        .unwrap()
        * power
}

pub(super) struct Scale {
    pub(super) low: f64,
    pub(super) high: f64,
    pub(super) unit: f64,
    step: f64,
    first: f64,
    count: usize,
}

impl Scale {
    pub(super) fn new(mut low: f64, mut high: f64, steps: usize, step: Option<f64>) -> Self {
        if low == high
            && let Some(step) = step
        {
            low -= step;
            high += step;
        }
        let largest = low.abs().max(high.abs());
        let unit = if largest == 0.0 {
            1.0
        } else {
            10.0_f64.powi((largest.log10().floor() as i32).clamp(-308, 308))
        };
        let (mut low, mut high) = (low / unit, high / unit);
        if high - low <= low.abs().max(high.abs()) * f64::EPSILON * 64.0 {
            let room = if low == 0.0 { 0.5 } else { low.abs() * 0.1 };
            let room = room.max(f64::from_bits(1) / unit);
            low -= room;
            high += room;
        }
        let raw = (high - low) / steps as f64;
        let step = step
            .map_or_else(|| round_step(raw), |step| step / unit)
            .max(f64::from_bits(1) / unit);
        let limit = f64::MAX / unit;
        let (first, last) = ((low / step).floor(), (high / step).ceil());
        low = (first * step).min(low).max(-limit);
        high = (last * step).max(high).min(limit);
        Self {
            low,
            high,
            unit,
            step,
            first,
            count: (last - first).round().clamp(0.0, 32.0) as usize,
        }
    }

    pub(super) fn fraction(&self, n: f64) -> f32 {
        ((n / self.unit - self.low) / (self.high - self.low)) as f32
    }

    pub(super) fn ticks(&self) -> impl Iterator<Item = f64> + '_ {
        (0..=self.count)
            .map(|i| (self.first + i as f64) * self.step)
            .filter(|&n| n >= self.low && n <= self.high)
            .map(|n| n * self.unit)
            .filter(|n| n.is_finite())
    }

    fn label(&self, n: f64, labels: &super::temporal::Labels) -> String {
        if let Some(label) = labels.date(n) {
            return label;
        }
        let unit = labels.format;
        let power = self.step.log10().floor();
        let digits = ((n / self.unit).abs().max(self.step).log10().floor() - power + 2.0)
            .clamp(3.0, 16.0) as usize;
        let number = |n: f64| {
            let places = digits as f64 - 1.0 - n.abs().log10().floor();
            if n != 0.0 && (n.abs() < 1e-7 || n.abs() >= 1e15 || places > 15.0) {
                let s = format!("{n:.*e}", digits - 1);
                let (mantissa, exp) = s.split_once('e').unwrap();
                let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
                format!("{mantissa}E{exp}")
            } else {
                value::general(n, digits)
            }
        };
        if unit.kind() == Format::Percent && (n * 100.0).is_finite() {
            return format!("{}%", number(n * 100.0));
        }
        let (before, after) = match unit {
            Format::Currency => ("$".into(), String::new()),
            Format::Custom(own) if own.kind() == Format::Currency => own.around(),
            _ => Default::default(),
        };
        format!("{before}{}{after}", number(n))
    }
}

impl Plot<'_> {
    pub(super) fn draw_scatter(&self, card: El, t: &Theme, i: usize, chart: &Chart) -> El {
        let x = self.x.unwrap();
        let [w, h] = chart.size;
        let (legend, end) = if chart.legend {
            self.legend(t, i, 12.0)
        } else {
            (el(), 34.0)
        };
        let mut card = card.child(legend);
        let (left, right, top, bottom) = (64.0, w - 39.0, end + 16.0, h - 38.0);
        let (width, height) = (right - left, bottom - top);
        let extent = |(low, high): (f64, f64), n: f64| (low.min(n), high.max(n));
        let empty = (f64::INFINITY, f64::NEG_INFINITY);
        let (xlow, xhigh) = self
            .rows
            .iter()
            .filter_map(|&r| self.number(Pos::new(x, r)))
            .fold(empty, extent);
        let (ylow, yhigh) = self
            .series
            .iter()
            .flat_map(|&c| {
                self.rows
                    .iter()
                    .filter_map(move |&r| self.number(Pos::new(c, r)))
            })
            .fold(empty, extent);
        let xunit = self
            .rows
            .iter()
            .map(|&r| {
                let at = Pos::new(x, r);
                super::temporal::unit(
                    self.p.results.format(self.table, at),
                    self.number(at).unwrap(),
                )
            })
            .reduce(super::temporal::common)
            .unwrap();
        let xsteps = (width / 112.0).floor().clamp(1.0, 16.0) as usize;
        let ysteps = (height / 36.0).round().clamp(2.0, 16.0) as usize;
        let xlabels = super::temporal::Labels::new(xunit, xlow, xhigh);
        let ylabels = super::temporal::Labels::new(self.unit, ylow, yhigh);
        let xaxis = Scale::new(xlow, xhigh, xsteps, xlabels.step(xlow, xhigh, xsteps));
        let yaxis = Scale::new(ylow, yhigh, ysteps, ylabels.step(ylow, yhigh, ysteps));
        let xticks: Vec<_> = xaxis.ticks().collect();
        let yticks: Vec<_> = chart.steps.map_or_else(
            || yaxis.ticks().collect(),
            |steps| {
                (0..=steps)
                    .map(|i| {
                        let fraction = f64::from(i) / f64::from(steps);
                        (yaxis.low * (1.0 - fraction) + yaxis.high * fraction) * yaxis.unit
                    })
                    .collect()
            },
        );
        let xmoney = super::ticks::currency(&xticks, xunit, 70.0, 11.0);
        let ymoney = super::ticks::currency(&yticks, self.unit, left - 12.0, 11.0);
        let label = |name: String| {
            text(name.clone())
                .help(name)
                .truncate_fade()
                .font(font(11.0, 450.0))
                .color(t.muted)
        };
        for (k, n) in xticks.into_iter().enumerate() {
            let at = left + xaxis.fraction(n) * width;
            if chart.grid_lines || n == 0.0 {
                let key = if chart.grid_lines {
                    format!("chart-{i}-x-grid-{k}")
                } else {
                    format!("chart-{i}-x-baseline")
                };
                card = card.child(
                    el().key(key)
                        .absolute(at, top)
                        .size(1.0, height)
                        .fill(if n == 0.0 { t.faint } else { t.line }),
                );
            }
            card = card.child(
                label(
                    xmoney
                        .as_ref()
                        .map_or_else(|| xaxis.label(n, &xlabels), |(labels, _)| labels[k].clone()),
                )
                .font(font(xmoney.as_ref().map_or(11.0, |(_, size)| *size), 450.0))
                .key(format!("chart-{i}-x-tick-{k}"))
                .absolute((at - 35.0).clamp(4.0, w - 74.0), bottom + 7.0)
                .size(70.0, 18.0)
                .align(Align::Center),
            );
        }
        if chart.steps.is_some() && yaxis.low <= 0.0 && yaxis.high >= 0.0 && !yticks.contains(&0.0)
        {
            card = card.child(
                el().key(format!("chart-{i}-baseline"))
                    .absolute(left, bottom - yaxis.fraction(0.0) * height)
                    .size(width, 1.0)
                    .fill(t.faint),
            );
        }
        for (k, n) in yticks.into_iter().enumerate() {
            let at = bottom - yaxis.fraction(n) * height;
            if chart.grid_lines || n == 0.0 {
                let key = if chart.grid_lines {
                    format!("chart-{i}-grid-{k}")
                } else {
                    format!("chart-{i}-baseline")
                };
                card = card.child(
                    el().key(key)
                        .absolute(left, at)
                        .size(width, 1.0)
                        .fill(if n == 0.0 { t.faint } else { t.line }),
                );
            }
            card = card.child(
                label(
                    ymoney
                        .as_ref()
                        .map_or_else(|| yaxis.label(n, &ylabels), |(labels, _)| labels[k].clone()),
                )
                .font(font(ymoney.as_ref().map_or(11.0, |(_, size)| *size), 450.0))
                .key(format!("chart-{i}-tick-{k}"))
                .absolute(4.0, at - 8.0)
                .size(left - 12.0, 16.0)
                .align(Align::End),
            );
        }
        for &c in &self.series {
            for &r in &self.rows {
                let at = Pos::new(c, r);
                let Some(y) = self.number(at) else { continue };
                let xv = self.number(Pos::new(x, r)).unwrap();
                let (px, py) = (
                    left + xaxis.fraction(xv) * width,
                    bottom - yaxis.fraction(y) * height,
                );
                let name = format!(
                    "{}: {}; {}: {}",
                    self.name(x),
                    self.p.results.display(self.table, Pos::new(x, r)),
                    self.name(c),
                    self.p.results.display(self.table, at)
                );
                card = card.child(
                    el().key(format!("chart-{i}-point-{at}"))
                        .label(name.clone())
                        .help(name)
                        .absolute(px - 3.5, py - 3.5)
                        .size(7.0, 7.0)
                        .radius(3.5)
                        .border(1.0, t.bg)
                        .fill(color(t, self.range, c)),
                );
            }
        }
        card
    }
}
