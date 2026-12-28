//! Limits for a numeric cell control. Its cell still holds an ordinary number.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NumericKind {
    Stepper,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Saved")]
pub struct NumericControl {
    kind: NumericKind,
    min: f64,
    max: f64,
    step: f64,
}

// Construction and deserialization both exclude NaN.
impl Eq for NumericControl {}

#[derive(Deserialize)]
struct Saved {
    kind: NumericKind,
    min: f64,
    max: f64,
    step: f64,
}

impl TryFrom<Saved> for NumericControl {
    type Error = &'static str;
    fn try_from(s: Saved) -> Result<Self, Self::Error> {
        Self::new(s.kind, [s.min, s.max, s.step])
    }
}

impl Default for NumericControl {
    fn default() -> Self {
        Self {
            kind: NumericKind::Stepper,
            min: 0.0,
            max: 100.0,
            step: 1.0,
        }
    }
}

impl NumericControl {
    pub fn new(kind: NumericKind, [min, max, step]: [f64; 3]) -> Result<Self, &'static str> {
        if ![min, max, step, max - min].into_iter().all(f64::is_finite) || step <= 0.0 {
            return Err("Enter finite limits and a step greater than zero.");
        }
        if min > max {
            return Err("The minimum must not exceed the maximum.");
        }
        Ok(Self {
            kind,
            min,
            max,
            step,
        })
    }

    pub fn values(self) -> [f64; 3] {
        [self.min, self.max, self.step]
    }
    pub fn kind(self) -> NumericKind {
        self.kind
    }
    pub fn changed(self, field: usize, value: f64) -> Result<Self, &'static str> {
        let mut values = self.values();
        *values
            .get_mut(field)
            .ok_or("Choose Minimum, Maximum or Step.")? = value;
        Self::new(self.kind, values)
    }
    pub fn next(self, value: f64, by: i8) -> f64 {
        let places = |n: f64| {
            n.to_string()
                .split_once('.')
                .map_or(0, |(_, s)| s.len() as i32)
        };
        let next = value + f64::from(by) * self.step;
        let scale = 10f64.powi(places(value).max(places(self.step)));
        let next = if scale.is_finite() && (next * scale).abs() < 2f64.powi(53) {
            (next * scale).round() / scale
        } else {
            next
        };
        next.clamp(self.min, self.max)
    }
}
