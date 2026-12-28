//! Chi-square and F probabilities, evaluated from the requested tail.

use super::{
    eval::Res,
    functions::Args,
    statistics::{beta, log_gamma},
    value::{ErrorKind, Value},
};

pub(super) fn positive(a: &Args<'_, '_>, i: usize) -> Res<f64> {
    let n = a.num(i)?;
    if n > 0.0 { Ok(n) } else { Err(ErrorKind::Num) }
}

fn degrees(a: &Args<'_, '_>, i: usize) -> Res<f64> {
    let n = positive(a, i)?.trunc();
    if (1.0..=1e10).contains(&n) {
        Ok(n)
    } else {
        Err(ErrorKind::Num)
    }
}

pub(super) fn gamma_tail(a: f64, x: f64, upper: bool) -> f64 {
    if x == 0.0 {
        return f64::from(upper);
    }
    if x.is_infinite() {
        return f64::from(!upper);
    }
    let factor = (a * x.ln() - x - log_gamma(a)).exp();
    if x < a + 1.0 {
        let (mut term, mut sum) = (1.0 / a, 1.0 / a);
        for i in 1..10000 {
            term *= x / (a + f64::from(i));
            sum += term;
            if term.abs() < sum.abs() * 2e-15 {
                let p = factor * sum;
                return if upper { 1.0 - p } else { p };
            }
        }
    } else {
        let nz = |n: f64| if n.abs() < 1e-300 { 1e-300 } else { n };
        let (mut b, mut c) = (x + 1.0 - a, 1e300);
        let mut d = 1.0 / nz(b);
        let mut h = d;
        for i in 1..10000 {
            let i = f64::from(i);
            let an = -i * (i - a);
            b += 2.0;
            d = 1.0 / nz(an * d + b);
            c = nz(b + an / c);
            let change = d * c;
            h *= change;
            if (change - 1.0).abs() < 2e-15 {
                let q = factor * h;
                return if upper { q } else { 1.0 - q };
            }
        }
    }
    f64::NAN
}

pub(super) fn inverse(
    p: f64,
    upper: bool,
    bounded: bool,
    probability: impl Fn(f64) -> f64,
) -> Res<f64> {
    if p == f64::from(upper) {
        return Ok(0.0);
    }
    let (mut low, mut high) = (0.0, 1.0);
    let below = |q: f64| if upper { q > p } else { q < p };
    if !bounded {
        for _ in 0..1024 {
            if !below(probability(high)) {
                break;
            }
            high *= 2.0;
            if !high.is_finite() {
                return Err(ErrorKind::Num);
            }
        }
    }
    for _ in 0..1200 {
        let mid = low + (high - low) / 2.0;
        let q = probability(mid);
        if !q.is_finite() || mid == 0.0 {
            return Err(ErrorKind::Num);
        }
        if q == p {
            return Ok(mid);
        }
        if below(q) {
            low = mid;
        } else {
            high = mid;
        }
        if high - low <= high * 8.0 * f64::EPSILON {
            return Ok(low + (high - low) / 2.0);
        }
    }
    Err(ErrorKind::Num)
}

pub(super) fn gamma_density(x: f64, a: f64, scale: f64) -> f64 {
    if x == 0.0 {
        return if a == 1.0 {
            1.0 / scale
        } else if a > 1.0 {
            0.0
        } else {
            f64::INFINITY
        };
    }
    let z = x / scale;
    ((a - 1.0) * z.ln() - z - log_gamma(a) - scale.ln()).exp()
}

fn f_tail_log(log_ratio: f64, a: f64, b: f64, upper: bool) -> f64 {
    let ratio = (-log_ratio.abs()).exp();
    let (near, far) = (ratio / (1.0 + ratio), 1.0 / (1.0 + ratio));
    let (x, q) = if log_ratio <= 0.0 {
        (near, far)
    } else {
        (far, near)
    };
    let lower = x <= (a + 1.0) / (a + b + 2.0);
    let p = if lower { beta(a, b, x) } else { beta(b, a, q) };
    if upper == lower { 1.0 - p } else { p }
}

fn f_tail(x: f64, d1: f64, d2: f64, upper: bool) -> f64 {
    if x == 0.0 {
        f64::from(upper)
    } else {
        f_tail_log(x.ln() + d1.ln() - d2.ln(), d1 / 2.0, d2 / 2.0, upper)
    }
}

fn f_density(x: f64, d1: f64, d2: f64) -> f64 {
    if x == 0.0 {
        return if d1 == 2.0 {
            1.0
        } else if d1 > 2.0 {
            0.0
        } else {
            f64::INFINITY
        };
    }
    let (a, b) = (d1 / 2.0, d2 / 2.0);
    let z = x.ln() + d1.ln() - d2.ln();
    let soft = if z > 0.0 {
        z + (-z).exp().ln_1p()
    } else {
        z.exp().ln_1p()
    };
    (a * (d1.ln() - d2.ln()) + (a - 1.0) * x.ln() - (a + b) * soft - log_gamma(a) - log_gamma(b)
        + log_gamma(a + b))
    .exp()
}

fn chi_test(a: &Args<'_, '_>) -> Res<f64> {
    let (actual, expected) = (a.grid(0)?, a.grid(1)?);
    if (actual.cols, actual.rows()) != (expected.cols, expected.rows()) {
        return Err(ErrorKind::NA);
    }
    let d = if actual.cols == 1 || actual.rows() == 1 {
        actual.cells.len() - 1
    } else {
        (actual.cols - 1) as usize * (actual.rows() - 1) as usize
    };
    if d == 0 {
        return Err(ErrorKind::Num);
    }
    let mut statistic = 0.0;
    for (x, y) in actual.cells.iter().zip(expected.cells.iter()) {
        let (x, y) = (x.value.as_num()?, y.value.as_num()?);
        if y == 0.0 {
            return Err(ErrorKind::Div0);
        }
        if x < 0.0 || y < 0.0 {
            return Err(ErrorKind::Num);
        }
        statistic += (x - y) * ((x - y) / y);
    }
    Ok(gamma_tail(d as f64 / 2.0, statistic / 2.0, true))
}

fn f_test(a: &Args<'_, '_>) -> Res<f64> {
    let sample = |i| -> Res<(f64, f64)> {
        let g = a.grid(i)?;
        let mut ns = Vec::new();
        for c in g.cells.iter() {
            match c.value {
                Value::Num(n) => ns.push(n),
                Value::Err(e) => return Err(e),
                _ => {}
            }
        }
        let n = ns.len() as f64;
        if n < 2.0 {
            return Err(ErrorKind::Div0);
        }
        let scale = ns.iter().map(|x| x.abs()).fold(0.0, f64::max).max(1e-300);
        let xs: Vec<_> = ns.iter().map(|x| x / scale).collect();
        let variance = super::functions::variance(&xs)?;
        if variance == 0.0 {
            return Err(ErrorKind::Div0);
        }
        Ok((n - 1.0, variance.ln() + 2.0 * scale.ln()))
    };
    let ((d1, v1), (d2, v2)) = (sample(0)?, sample(1)?);
    let ratio = v1 - v2 + d1.ln() - d2.ln();
    Ok((2.0
        * f_tail_log(ratio, d1 / 2.0, d2 / 2.0, false).min(f_tail_log(
            ratio,
            d1 / 2.0,
            d2 / 2.0,
            true,
        )))
    .min(1.0))
}

pub(super) fn call(a: &Args<'_, '_>, name: &str) -> Option<Res<Value>> {
    let (name, count) = match name {
        "CHIDIST" => ("CHISQ.DIST.RT", 2),
        "CHIINV" => ("CHISQ.INV.RT", 2),
        "CHITEST" => ("CHISQ.TEST", 2),
        "FDIST" => ("F.DIST.RT", 3),
        "FINV" => ("F.INV.RT", 3),
        "FTEST" => ("F.TEST", 2),
        "CHISQ.DIST" | "F.DIST" => (name, if name.starts_with('F') { 4 } else { 3 }),
        "CHISQ.DIST.RT" | "CHISQ.INV" | "CHISQ.INV.RT" | "CHISQ.TEST" | "F.TEST" => (name, 2),
        "F.DIST.RT" | "F.INV" | "F.INV.RT" => (name, 3),
        _ => return None,
    };
    Some((|| {
        if a.len() != count {
            return Err(ErrorKind::Value);
        }
        let n = if name == "CHISQ.TEST" {
            chi_test(a)?
        } else if name == "F.TEST" {
            f_test(a)?
        } else {
            let (x, d1) = (a.num(0)?, degrees(a, 1)?);
            let f = name.starts_with('F');
            let d2 = if f { degrees(a, 2)? } else { 0.0 };
            let upper = name.ends_with(".RT");
            let tail = |x, upper| {
                if f {
                    f_tail(x, d1, d2, upper)
                } else {
                    gamma_tail(d1 / 2.0, x / 2.0, upper)
                }
            };
            if name.contains(".INV") {
                if x < 0.0 || x > 1.0 || x == f64::from(!upper) {
                    return Err(ErrorKind::Num);
                }
                let (p, upper) = if x > 0.5 {
                    (1.0 - x, !upper)
                } else {
                    (x, upper)
                };
                inverse(p, upper, false, |x| tail(x, upper))?
            } else {
                if x < 0.0 {
                    return Err(ErrorKind::Num);
                }
                if upper || a.val(if f { 3 } else { 2 })?.as_bool()? {
                    tail(x, upper)
                } else if f {
                    f_density(x, d1, d2)
                } else {
                    gamma_density(x, d1 / 2.0, 2.0)
                }
            }
        };
        Ok(Value::num(n))
    })())
}
