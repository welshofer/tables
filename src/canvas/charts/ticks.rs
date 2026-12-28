use crate::engine::{Format, value};

pub(super) fn precise(n: f64, format: Format) -> String {
    let (n, suffix) = if format.kind() == Format::Percent && (n * 100.0).is_finite() {
        (n * 100.0, "%")
    } else {
        (n, "")
    };
    format!("{}{suffix}", value::general(n, 12))
}

pub(super) fn fit(labels: &[String], room: f32, size: f32) -> f32 {
    let width = labels.iter().map(|s| s.chars().count()).max().unwrap_or(1) as f32 * size * 0.64;
    size * (room / width).min(1.0)
}

pub(super) fn currency(
    values: &[f64],
    format: Format,
    room: f32,
    size: f32,
) -> Option<(Vec<String>, f32)> {
    let (before, after) = match format {
        Format::Currency => ("$".into(), String::new()),
        Format::Custom(own) if own.kind() == Format::Currency => own.around(),
        _ => return None,
    };
    let step = values
        .windows(2)
        .map(|ns| (ns[1] - ns[0]).abs())
        .filter(|n| n.is_finite() && *n > 0.0)
        .fold(f64::INFINITY, f64::min);
    let labels = |divisor: f64, suffix: &str| {
        let places = if step.is_finite() {
            (-step.log10()).ceil().clamp(0.0, 12.0) as usize
        } else {
            2
        }
        .max(2);
        let places = (places + divisor.log10() as usize).min(12);
        values
            .iter()
            .map(|&n| {
                if !n.is_finite() {
                    return String::new();
                }
                let amount = n / divisor;
                let number = if amount.abs() >= 1e15 {
                    value::general(amount, 12)
                } else {
                    let number = value::grouped(amount, places);
                    number
                        .trim_end_matches('0')
                        .trim_end_matches('.')
                        .to_owned()
                };
                match number.strip_prefix('-') {
                    Some(number) => format!("-{before}{number}{suffix}{after}"),
                    None => format!("{before}{number}{suffix}{after}"),
                }
            })
            .collect::<Vec<_>>()
    };
    let width = |labels: &[String]| {
        labels.iter().map(|s| s.chars().count()).max().unwrap_or(1) as f32 * size * 0.64
    };
    let mut shown = labels(1.0, "");
    if width(&shown) > room {
        let largest = values
            .iter()
            .filter(|n| n.is_finite())
            .map(|n| n.abs())
            .fold(0.0_f64, f64::max);
        let (divisor, suffix) = match largest {
            n if n >= 1e12 => (1e12, "T"),
            n if n >= 1e9 => (1e9, "B"),
            n if n >= 1e6 => (1e6, "M"),
            n if n >= 1e3 => (1e3, "K"),
            _ => (1.0, ""),
        };
        let compact = labels(divisor, suffix);
        if width(&compact) < width(&shown) {
            shown = compact;
        }
    }
    // Close balances need their interval precision even on a narrow axis.
    let fitted = fit(&shown, room, size);
    Some((shown, fitted))
}
