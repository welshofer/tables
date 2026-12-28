use super::{Chart, ChartKind, Plot};
use crate::engine::{LinearFit, Pos, linear_fit, value};
use crate::theme::{Theme, font};
use rune::{El, LineCap, Shape, canvas, el, text};

pub(super) fn supported(kind: ChartKind) -> bool {
    matches!(
        kind,
        ChartKind::Column | ChartKind::Line | ChartKind::Scatter
    )
}

fn coefficient(n: f64) -> String {
    if n == 0.0 || (1.0..1e15).contains(&n.abs()) {
        return n.to_string();
    }
    let s = format!("{n:.16e}");
    let (mantissa, exp) = s.split_once('e').unwrap();
    format!(
        "{}E{exp}",
        mantissa.trim_end_matches('0').trim_end_matches('.')
    )
}

fn equation(fit: &LinearFit, [low, high]: [f64; 2]) -> String {
    let sign = if fit.height < 0.0 { "−" } else { "+" };
    let r2 = if fit.fit.is_finite() {
        value::general((fit.fit * fit.fit).clamp(0.0, 1.0), 6)
    } else {
        "not available".to_owned()
    };
    let start = fit.prediction(low);
    let terms = if low.abs() > (high - low) * 100.0 && start.is_finite() {
        format!(
            "{} {} {} (x {} {})",
            coefficient(start),
            if fit.slope < 0.0 { "−" } else { "+" },
            coefficient(fit.slope.abs()),
            if low < 0.0 { "+" } else { "−" },
            coefficient(low.abs())
        )
    } else {
        format!(
            "{}x {sign} {}",
            coefficient(fit.slope),
            coefficient(fit.height.abs())
        )
    };
    format!("y = {terms}; R² = {r2}")
}

impl Plot<'_> {
    pub(super) fn chart_rows(&self, chart: &Chart) -> Vec<u32> {
        if matches!(chart.kind, ChartKind::Line | ChartKind::Area)
            || self.series.iter().any(|&c| self.line_series(chart, c))
        {
            (self.rows[0]..=*self.rows.last().unwrap())
                .filter(|&r| self.p.tables[self.table].row_visible(r))
                .collect()
        } else {
            self.rows.clone()
        }
    }

    fn trend_fit(
        &self,
        kind: ChartKind,
        column: u32,
        rows: &[u32],
    ) -> Option<(LinearFit, [f64; 2])> {
        let pairs: Vec<_> = rows
            .iter()
            .enumerate()
            .filter_map(|(k, &r)| {
                let x = if kind == ChartKind::Scatter {
                    self.number(Pos::new(self.x?, r))?
                } else {
                    (k + 1) as f64
                };
                Some((x, self.number(Pos::new(column, r))?))
            })
            .collect();
        let fit = linear_fit(&pairs).ok()?;
        if !fit.slope.is_finite() || !fit.height.is_finite() {
            return None;
        }
        let range = pairs.iter().fold(
            [f64::INFINITY, f64::NEG_INFINITY],
            |[low, high], &(x, _)| [low.min(x), high.max(x)],
        );
        Some((fit, range))
    }

    pub(super) fn draw_trends(
        &self,
        t: &Theme,
        i: usize,
        chart: &Chart,
        rows: &[u32],
        project: impl Fn(f64, f64) -> [f32; 2],
        plot: [f32; 4],
    ) -> Option<El> {
        if !chart.trend
            || (chart.kind == ChartKind::Column && chart.stacked && self.series.len() > 1)
            || !supported(chart.kind)
        {
            return None;
        }
        let mut all = el();
        for &c in &self.series {
            let Some((fit, [low, high])) = self.trend_fit(chart.kind, c, rows) else {
                continue;
            };
            let [a, b] = [low, high].map(|x| project(x, fit.prediction(x)));
            let [log_x, log_y] = self.positive;
            if !(log_x || log_y) && !a.into_iter().chain(b).all(f32::is_finite) {
                continue;
            }
            // Straight only where both axes are linear.
            let bent = |part: f32| {
                let part = f64::from(part);
                let x = match log_x {
                    true => (low.ln() * (1.0 - part) + high.ln() * part).exp(),
                    false => low * (1.0 - part) + high * part,
                };
                let y = fit.prediction(x);
                (y > 0.0 || !log_y).then(|| project(x, y))
            };
            let ink = chart
                .color(t, self.p, self.table, self.range, c)
                .mix(t.bg, 0.35);
            let mut line = Shape::new();
            for k in 0..32 {
                let point = |part: f32| match log_x || log_y {
                    true => bent(part),
                    false => Some([0, 1].map(|axis| a[axis] + (b[axis] - a[axis]) * part)),
                };
                let ends = [k as f32, k as f32 + 0.6].map(|k| point(k / 32.0));
                if let [Some(from), Some(to)] = ends {
                    line = line.segment(from, to, 1.8, LineCap::Butt, ink);
                }
            }
            let label = if chart.trend_details {
                format!(
                    "{}, linear trend. {}",
                    self.name(c),
                    equation(&fit, [low, high])
                )
            } else {
                format!("{}, linear trend", self.name(c))
            };
            all = all.child(
                canvas(line)
                    .key(format!("chart-{i}-trend-{c}"))
                    .absolute(0.0, 0.0)
                    .size(chart.size[0], chart.size[1])
                    .role("img")
                    .label(label.clone())
                    .help(label)
                    .inert(),
            );
        }
        Some(super::bounds::clip(all, plot, chart.size, i).key(format!("chart-{i}-trend-plot")))
    }

    pub(super) fn trend_text(&self, chart: &Chart, column: u32, t: &Theme) -> Option<El> {
        if !chart.trend
            || (chart.kind == ChartKind::Column && chart.stacked && self.series.len() > 1)
            || !supported(chart.kind)
        {
            return None;
        }
        let rows = if self.rows.is_empty() {
            vec![]
        } else {
            self.chart_rows(chart)
        };
        let fit = self.trend_fit(chart.kind, column, &rows);
        let words = match fit {
            Some((fit, range)) if chart.trend_details => equation(&fit, range),
            Some(_) => return None,
            None => "A trend line needs at least two different X values.".to_owned(),
        };
        Some(
            text(words)
                .key(format!("chart-trend-details-{column}"))
                .w_full()
                .wrap()
                .font(font(11.0, 400.0))
                .color(t.muted),
        )
    }
}
