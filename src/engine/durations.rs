//! Durations use the same day unit as time arithmetic, without wrapping at midnight.
use super::{
    eval::Res,
    functions::Args,
    value::{ErrorKind, Value},
};

pub(super) fn call(a: &Args<'_, '_>, name: &str) -> Option<Res<Value>> {
    let factor = match name {
        "DURATION" => None,
        "DUR2DAYS" | "STRIPDURATION" => Some(1.0),
        "DUR2HOURS" => Some(24.0),
        "DUR2MINUTES" => Some(1440.0),
        "DUR2SECONDS" => Some(86400.0),
        "DUR2MILLISECONDS" => Some(86400000.0),
        "DUR2WEEKS" => Some(1.0 / 7.0),
        _ => return None,
    };
    Some((|| {
        let n = if let Some(factor) = factor {
            if a.len() != 1 {
                return Err(ErrorKind::Value);
            }
            a.num(0)? * factor
        } else {
            if a.len() > 6 {
                return Err(ErrorKind::Value);
            }
            let units = [
                7.0,
                1.0,
                1.0 / 24.0,
                1.0 / 1440.0,
                1.0 / 86400.0,
                1.0 / 86400000.0,
            ];
            let mut n = 0.0;
            for (i, factor) in units.into_iter().enumerate() {
                n += a.num_or(i, 0.0)? * factor;
            }
            n
        };
        Ok(Value::num(n))
    })())
}
