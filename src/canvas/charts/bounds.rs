use super::{Canvas, Chart, ChartKind};
use crate::engine::{Value, value};
use rune::{El, el};
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::canvas) enum Side {
    Minimum,
    Maximum,
}

impl Side {
    pub(in crate::canvas) fn index(self) -> usize {
        usize::from(self == Self::Maximum)
    }

    pub(in crate::canvas) fn title(self) -> &'static str {
        match self {
            Self::Minimum => "Minimum",
            Self::Maximum => "Maximum",
        }
    }
}

pub(super) fn supported(kind: ChartKind) -> bool {
    matches!(
        kind,
        ChartKind::Column | ChartKind::Bar | ChartKind::Line | ChartKind::Area | ChartKind::Scatter
    )
}

pub(super) fn clip(
    content: El,
    [left, top, width, height]: [f32; 4],
    [w, h]: [f32; 2],
    i: usize,
) -> El {
    el().key(format!("chart-{i}-plot"))
        .absolute(left, top)
        .size(width, height)
        .clip_rounded(0.0)
        .child(content.absolute(-left, -top).size(w, h))
}

pub(super) fn parse(input: &str) -> Result<Option<f64>, &'static str> {
    let input = input.trim();
    if input.is_empty() || input.eq_ignore_ascii_case("Automatic") {
        return Ok(None);
    }
    if input
        .split_once('.')
        .is_some_and(|(_, fraction)| fraction.contains(','))
    {
        return Err("Use a period for decimals and commas only for thousands.");
    }
    match value::parse_literal(input).0 {
        Value::Num(n) if n.is_finite() => Ok(Some(n)),
        _ => Err("Enter a number, or leave this empty for Automatic."),
    }
}

pub(super) fn range(low: f64, high: f64, bounds: [Option<f64>; 2]) -> (f64, f64) {
    let (low, high) = if low == high && (low == 0.0 || bounds.iter().all(Option::is_none)) {
        (0.0, 1.0)
    } else {
        (low, high)
    };
    let (mut from, mut to) = (bounds[0].unwrap_or(low), bounds[1].unwrap_or(high));
    if from >= to {
        let room = (high - low)
            .max(from.abs().max(to.abs()) * 0.1)
            .max(f64::EPSILON);
        if bounds[0].is_none() {
            from = to - room;
        } else {
            to = from + room;
        }
    }
    (from, to)
}

impl Canvas {
    pub(in crate::canvas) fn axis_chart(&self, id: Uuid) -> Option<&Chart> {
        self.project()
            .chart
            .and_then(|i| self.project().charts.get(i))
            .filter(|c| c.id == id && supported(c.kind))
    }

    pub(in crate::canvas) fn axis_value(&self, id: Uuid, side: Side) -> String {
        self.axis_chart(id)
            .and_then(|c| c.bounds[side.index()])
            .map_or_else(String::new, |n| n.to_string())
    }

    pub(in crate::canvas) fn axis_error(&self, id: Uuid, side: Side) -> Option<&'static str> {
        let Some(chart) = self.axis_chart(id) else {
            return Some("This chart changed. Open its axis settings again.");
        };
        let value = match parse(&self.title.text) {
            Ok(value) => value,
            Err(message) => return Some(message),
        };
        if chart.logs()[1] && value.is_some_and(|n| n <= 0.0) {
            return Some("A logarithmic axis has only values above zero.");
        }
        let mut bounds = chart.bounds;
        bounds[side.index()] = value;
        bounds[0]
            .zip(bounds[1])
            .is_some_and(|(low, high)| low >= high)
            .then_some("Minimum must be less than maximum.")
    }

    pub(in crate::canvas) fn set_axis(&mut self, id: Uuid, side: Side) {
        let Ok(value) = parse(&self.title.text) else {
            return;
        };
        if self.axis_chart(id).is_some() {
            let i = self.project().chart.unwrap();
            self.project_mut().charts[i].bounds[side.index()] = value;
        }
    }
}
