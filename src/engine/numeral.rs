//! Whole numbers written in another base, without changing their values.

use super::{Format, engineering, pattern::Pattern, value::round_half_up};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Numeral {
    pub base: u8,
    pub places: u8,
    pub complement: bool,
}

impl Default for Numeral {
    fn default() -> Self {
        Self {
            base: 2,
            places: 0,
            complement: false,
        }
    }
}

impl Numeral {
    pub fn new(base: u8, places: u8, complement: bool) -> Result<Self, &'static str> {
        if !(2..=36).contains(&base) {
            return Err("Choose a base from 2 to 36.");
        }
        if places > 64 {
            return Err("Choose up to 64 places.");
        }
        if complement && ![2, 8, 16].contains(&base) {
            return Err("Two’s complement is available in bases 2, 8 and 16.");
        }
        Ok(Self {
            base,
            places,
            complement,
        })
    }

    pub fn of(format: Format) -> Option<Self> {
        let Format::Custom(pattern) = format else {
            return None;
        };
        Self::parse(pattern.text())
    }

    pub fn parse(pattern: &str) -> Option<Self> {
        let code = pattern.strip_prefix("[base:")?.strip_suffix("]0")?;
        let mut parts = code.split(':');
        let base = parts.next()?.parse().ok()?;
        let places = parts.next()?.parse().ok()?;
        let complement = match parts.next()? {
            "minus" => false,
            "twos" => true,
            _ => return None,
        };
        if parts.next().is_some() {
            return None;
        }
        Self::new(base, places, complement).ok()
    }

    pub fn format(self) -> Format {
        let negative = if self.complement { "twos" } else { "minus" };
        Format::Custom(Pattern::new(&format!(
            "[base:{}:{}:{negative}]0",
            self.base, self.places
        )))
    }

    pub fn show(self, n: f64) -> String {
        let n = round_half_up(n, 0).round();
        if !n.is_finite() || n.abs() >= 9_007_199_254_740_992.0 {
            return "###".into();
        }
        let magnitude = n.abs() as u64;
        let places = usize::from(self.places);
        if n >= 0.0 || !self.complement {
            let sign = if n < 0.0 { "-" } else { "" };
            return format!(
                "{sign}{}",
                engineering::base(magnitude, u32::from(self.base), places)
            );
        }
        let group = self.base.trailing_zeros() as usize;
        let bits = (64 - (magnitude - 1).leading_zeros()) as usize + 1;
        let width = places.max(bits.div_ceil(group)).max(1);
        let signed = (-(magnitude as i64)) as u64;
        let digits = engineering::base(signed, u32::from(self.base), 0);
        let kept = width.min(64 / group);
        let last = &digits[digits.len() - kept..];
        let sign = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ"[usize::from(self.base - 1)] as char;
        format!("{}{last}", sign.to_string().repeat(width - kept))
    }
}
