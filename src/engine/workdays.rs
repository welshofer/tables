//! International workweeks count full weeks before checking the remainder and holidays.
use super::{
    date::{civil, weekday},
    eval::Res,
    functions::Args,
    value::{ErrorKind, Value},
};

fn weekend(a: &Args<'_, '_>) -> Res<[bool; 7]> {
    let mut mask = [false; 7];
    match if a.has(2) { a.val(2)? } else { Value::Num(1.0) } {
        Value::Text(s) => {
            if s.len() != 7 || !s.bytes().all(|b| matches!(b, b'0' | b'1')) {
                return Err(ErrorKind::Value);
            }
            for (i, b) in s.bytes().enumerate() {
                mask[(i + 1) % 7] = b == b'1';
            }
        }
        v => {
            let code = v.as_num()?.trunc();
            if (1.0..=7.0).contains(&code) {
                let first = (code as usize + 5) % 7;
                mask[first] = true;
                mask[(first + 1) % 7] = true;
            } else if (11.0..=17.0).contains(&code) {
                mask[code as usize - 11] = true;
            } else {
                return Err(ErrorKind::Num);
            }
        }
    }
    Ok(mask)
}
fn span(low: f64, high: f64, mask: &[bool; 7], holidays: &[f64]) -> f64 {
    if high < low {
        return 0.0;
    }
    let days = (high - low + 1.0) as u64;
    let mut n = (days / 7) * (mask.iter().filter(|b| !**b).count() as u64);
    for i in 0..days % 7 {
        n += u64::from(!mask[weekday(low + i as f64) as usize]);
    }
    let from = holidays.partition_point(|d| *d < low);
    let to = holidays.partition_point(|d| *d <= high);
    n as f64
        - holidays[from..to]
            .iter()
            .filter(|d| !mask[weekday(**d) as usize])
            .count() as f64
}
pub(super) fn call(a: &Args<'_, '_>, name: &str) -> Option<Res<Value>> {
    if !matches!(name, "WORKDAY.INTL" | "NETWORKDAYS.INTL") {
        return None;
    }
    Some((|| {
        if !(2..=4).contains(&a.len()) {
            return Err(ErrorKind::Value);
        }
        let start = a.num(0)?.floor();
        if civil(start).is_none() {
            return Err(ErrorKind::Num);
        }
        let mask = weekend(a)?;
        let mut off = a.last_from(3).nums(0)?;
        for d in &mut off {
            *d = d.floor();
            if civil(*d).is_none() {
                return Err(ErrorKind::Num);
            }
        }
        off.sort_by(f64::total_cmp);
        off.dedup();
        let result = if name == "NETWORKDAYS.INTL" {
            let end = a.num(1)?.floor();
            if civil(end).is_none() {
                return Err(ErrorKind::Num);
            }
            span(start.min(end), start.max(end), &mask, &off) * if end < start { -1.0 } else { 1.0 }
        } else {
            let days = a.num(1)?.trunc();
            let per_week = mask.iter().filter(|b| !**b).count() as f64;
            if per_week == 0.0 {
                return Err(ErrorKind::Value);
            }
            if days.abs() > 1e7 {
                return Err(ErrorKind::Num);
            }
            let direction = days.signum();
            let (mut low, mut high) = (
                0.0,
                ((days.abs() + off.len() as f64 + 1.0) / per_week).ceil() * 7.0,
            );
            while low < high {
                let mid = ((low + high) / 2.0).floor();
                let at = start + direction * mid;
                let count = if direction < 0.0 {
                    span(at, start - 1.0, &mask, &off)
                } else {
                    span(start + 1.0, at, &mask, &off)
                };
                if count >= days.abs() {
                    high = mid;
                } else {
                    low = mid + 1.0;
                }
            }
            let end = start + direction * low;
            if civil(end).is_none() {
                return Err(ErrorKind::Num);
            }
            end
        };
        Ok(Value::num(result))
    })())
}
