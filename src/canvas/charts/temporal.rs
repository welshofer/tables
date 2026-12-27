use crate::engine::{Format, Value, date, pattern::Pattern, value};

const DAY: f64 = 86400.0;

fn pattern(text: &str) -> Format {
    Format::Custom(Pattern::new(text))
}

pub(super) fn unit(format: Format, n: f64) -> Format {
    let clock = matches!(format, Format::Custom(own) if own.kind() == Format::Date && date::hours_only(own.text()));
    if !(clock || format.kind() == Format::Date) {
        return format;
    }
    if date::civil(n).is_none() {
        return Format::Auto;
    }
    if clock {
        let elapsed = matches!(format, Format::Custom(own) if date::elapsed(own.text()));
        return pattern(if elapsed { "[h]:mm:ss" } else { "h:mm:ss" });
    }
    let rounded = n.round();
    if (n - rounded).abs() <= n.abs().max(1.0) * f64::EPSILON * 32.0 {
        Format::Date
    } else {
        pattern("mmm d, yyyy h:mm:ss")
    }
}

pub(super) fn common(a: Format, b: Format) -> Format {
    if a == b {
        a
    } else if a.kind() == Format::Date && b.kind() == Format::Date {
        pattern("mmm d, yyyy h:mm:ss")
    } else {
        Format::Auto
    }
}

pub(super) struct Labels {
    pub(super) format: Format,
    offset: f64,
}

impl Labels {
    pub(super) fn new(format: Format, low: f64, high: f64) -> Self {
        let clock = matches!(format, Format::Custom(own)
            if own.kind() == Format::Date && date::hours_only(own.text()) && !date::elapsed(own.text()));
        let same_day = low.floor() == high.floor();
        if clock && (same_day || low.floor() == 0.0) {
            return Self {
                format: pattern("[h]:mm:ss"),
                offset: low.floor(),
            };
        }
        let format = if clock {
            pattern("mmm d, yyyy h:mm:ss")
        } else {
            format
        };
        let calendar_time = matches!(format, Format::Custom(own)
            if own.kind() == Format::Date && !date::hours_only(own.text()));
        if calendar_time && same_day {
            return Self {
                format: pattern("[h]:mm:ss"),
                offset: low.floor(),
            };
        }
        let format = if calendar_time {
            if high - low < 1.0 {
                pattern("d h:mm:ss")
            } else {
                Format::Date
            }
        } else {
            format
        };
        Self {
            format,
            offset: 0.0,
        }
    }

    pub(super) fn step(&self, low: f64, high: f64, count: usize) -> Option<f64> {
        if self.format.kind() != Format::Date {
            return None;
        }
        let raw = ((high - low) / count as f64).max(1.0 / DAY);
        if self.format == Format::Date || raw >= 1.0 {
            return Some(super::scatter::round_step(raw.max(1.0)));
        }
        let seconds = raw * DAY;
        let steps = [
            1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 900.0, 1800.0, 3600.0,
            7200.0, 10800.0, 21600.0, 43200.0, DAY,
        ];
        Some(steps.into_iter().find(|&step| step >= seconds).unwrap() / DAY)
    }

    pub(super) fn date(&self, n: f64) -> Option<String> {
        if self.format.kind() != Format::Date {
            return None;
        }
        let rounded = n.round();
        let n = if (n - rounded).abs() <= n.abs().max(1.0) * f64::EPSILON * 32.0 {
            rounded
        } else {
            n
        };
        Some(value::display(
            &Value::Num(n - self.offset),
            self.format,
            None,
        ))
    }
}
