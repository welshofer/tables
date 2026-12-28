use crate::engine::{Format, value};

pub(super) fn precise(n: f64, format: Format) -> String {
    let (n, suffix) = if format.kind() == Format::Percent && (n * 100.0).is_finite() {
        (n * 100.0, "%")
    } else {
        (n, "")
    };
    format!("{}{suffix}", value::general(n, 12))
}

/// How many digits labels need so that a step shows in each of them.
pub(super) fn places(values: &[f64]) -> usize {
    let power = |n: f64| n.abs().log10().floor();
    let step = values.windows(2).map(|n| (n[1] - n[0]).abs());
    let step = step
        .filter(|n| *n > 0.0 && n.is_finite())
        .fold(f64::INFINITY, f64::min);
    let most = values
        .iter()
        .map(|n| n.abs())
        .filter(|n| n.is_finite())
        .fold(0.0, f64::max);
    if step.is_finite() && most > 0.0 {
        (power(most) - power(step) + 3.0).clamp(3.0, 12.0) as usize
    } else {
        3
    }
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
    let labels = |divisor: f64, suffix: &str, cents: bool| {
        let places = if step.is_finite() {
            (-step.log10()).ceil().clamp(0.0, 12.0) as usize
        } else {
            2
        }
        .max(2);
        let places = (places + divisor.log10() as usize).min(12);
        let short = |n: f64| {
            let number = value::grouped(n / divisor, places);
            number
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_owned()
        };
        let plain = |n: f64| n.is_finite() && (n / divisor).abs() < 1e15;
        let decimals = |s: String| s.split_once('.').map_or(0, |(_, part)| part.len());
        // Cents have two digits, in every label or in none, where there is room.
        let cents = values
            .iter()
            .filter(|n| cents && plain(**n))
            .map(|&n| decimals(short(n)))
            .max()
            .filter(|n| *n > 0)
            .map(|n| n.max(2));
        values
            .iter()
            .map(|&n| {
                if !n.is_finite() {
                    return String::new();
                }
                let number = match cents {
                    _ if !plain(n) => value::general(n / divisor, 12),
                    Some(cents) => value::grouped(n, cents),
                    None => short(n),
                };
                let suffix = if n == 0.0 { "" } else { suffix };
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
    let mut shown = labels(1.0, "", true);
    if width(&shown) > room {
        shown = labels(1.0, "", false);
    }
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
        let compact = labels(divisor, suffix, false);
        if width(&compact) < width(&shown) {
            shown = compact;
        }
    }
    // Close balances need their interval precision even on a narrow axis.
    let fitted = fit(&shown, room, size);
    Some((shown, fitted))
}
