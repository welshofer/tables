//! Continuous and counting distributions, with bounded inverse searches.
use super::{
    distributions::{gamma_density, gamma_tail, inverse, positive},
    eval::Res,
    functions::Args,
    statistics::{beta, log_gamma, normal_tail, quantile},
    value::{ErrorKind, Value},
};

fn count(a: &Args<'_, '_>, i: usize) -> Res<f64> {
    let x = a.num(i)?;
    if (0.0..=1e10).contains(&x) {
        Ok(x.trunc())
    } else {
        Err(ErrorKind::Num)
    }
}
fn share(a: &Args<'_, '_>, i: usize) -> Res<f64> {
    let p = a.num(i)?;
    if (0.0..=1.0).contains(&p) {
        Ok(p)
    } else {
        Err(ErrorKind::Num)
    }
}
fn choose(n: f64, k: f64) -> f64 {
    log_gamma(n + 1.0) - log_gamma(k + 1.0) - log_gamma(n - k + 1.0)
}
fn beta_tail(a: f64, b: f64, x: f64, upper: bool) -> f64 {
    let lower = x <= (a + 1.0) / (a + b + 2.0);
    let p = if lower {
        beta(a, b, x)
    } else {
        beta(b, a, 1.0 - x)
    };
    if upper == lower { 1.0 - p } else { p }
}
fn binomial(k: f64, n: f64, p: f64, cumulative: bool) -> f64 {
    if p == 0.0 {
        return f64::from(cumulative || k == 0.0);
    }
    if p == 1.0 {
        return f64::from(k == n);
    }
    if cumulative {
        if k == n {
            1.0
        } else {
            beta(n - k, k + 1.0, 1.0 - p)
        }
    } else {
        (choose(n, k) + k * p.ln() + (n - k) * (-p).ln_1p()).exp()
    }
}

pub(super) fn call(a: &Args<'_, '_>, original: &str) -> Option<Res<Value>> {
    let old = matches!(
        original,
        "BETADIST" | "LOGNORMDIST" | "NEGBINOMDIST" | "HYPGEOMDIST"
    );
    let name = match original {
        "BETADIST" => "BETA.DIST",
        "BETAINV" => "BETA.INV",
        "BINOMDIST" => "BINOM.DIST",
        "EXPONDIST" => "EXPON.DIST",
        "GAMMADIST" => "GAMMA.DIST",
        "GAMMAINV" => "GAMMA.INV",
        "HYPGEOMDIST" => "HYPGEOM.DIST",
        "LOGINV" => "LOGNORM.INV",
        "LOGNORMDIST" => "LOGNORM.DIST",
        "NEGBINOMDIST" => "NEGBINOM.DIST",
        "POISSON" => "POISSON.DIST",
        "WEIBULL" => "WEIBULL.DIST",
        _ => original,
    };
    let (least, most) = match name {
        "BETA.DIST" => {
            if old {
                (3, 5)
            } else {
                (4, 6)
            }
        }
        "BETA.INV" => (3, 5),
        "GAMMA.DIST" | "WEIBULL.DIST" | "BINOM.DIST" => (4, 4),
        "GAMMA.INV" | "LOGNORM.INV" | "POISSON.DIST" | "EXPON.DIST" => (3, 3),
        "LOGNORM.DIST" | "NEGBINOM.DIST" => {
            if old {
                (3, 3)
            } else {
                (4, 4)
            }
        }
        "HYPGEOM.DIST" => {
            if old {
                (4, 4)
            } else {
                (5, 5)
            }
        }
        _ => return None,
    };
    Some((|| {
        if a.len() < least || a.len() > most {
            return Err(ErrorKind::Value);
        }
        let cumulative = |i| a.val(i)?.as_bool();
        let x = a.num(0)?;
        let result = match name {
            "GAMMA.DIST" | "GAMMA.INV" => {
                let (shape, scale) = (positive(a, 1)?, positive(a, 2)?);
                if name.ends_with("INV") {
                    let p = share(a, 0)?;
                    if p == 1.0 {
                        return Err(ErrorKind::Num);
                    }
                    let upper = p > 0.5;
                    inverse(if upper { 1.0 - p } else { p }, upper, false, |n| {
                        gamma_tail(shape, n / scale, upper)
                    })?
                } else {
                    if x < 0.0 {
                        return Err(ErrorKind::Num);
                    }
                    if cumulative(3)? {
                        gamma_tail(shape, x / scale, false)
                    } else {
                        gamma_density(x, shape, scale)
                    }
                }
            }
            "BETA.DIST" | "BETA.INV" => {
                let (alpha, b) = (positive(a, 1)?, positive(a, 2)?);
                let inv = name.ends_with("INV");
                let bounds = if inv || old { 3 } else { 4 };
                let (low, high) = (a.num_or(bounds, 0.0)?, a.num_or(bounds + 1, 1.0)?);
                let width = high - low;
                if width <= 0.0 || !width.is_finite() {
                    return Err(ErrorKind::Num);
                }
                if inv {
                    let p = share(a, 0)?;
                    if p == 1.0 {
                        return Ok(Value::num(high));
                    }
                    let upper = p > 0.5;
                    let z = inverse(if upper { 1.0 - p } else { p }, upper, true, |n| {
                        beta_tail(alpha, b, n, upper)
                    })?;
                    low + width * z
                } else {
                    if x < low || x > high {
                        return Err(ErrorKind::Num);
                    }
                    let z = (x - low) / width;
                    if old || cumulative(3)? {
                        beta_tail(alpha, b, z, false)
                    } else {
                        let density = if z == 0.0 {
                            if alpha == 1.0 {
                                b
                            } else if alpha > 1.0 {
                                0.0
                            } else {
                                f64::INFINITY
                            }
                        } else if z == 1.0 {
                            if b == 1.0 {
                                alpha
                            } else if b > 1.0 {
                                0.0
                            } else {
                                f64::INFINITY
                            }
                        } else {
                            ((alpha - 1.0) * z.ln()
                                + (b - 1.0) * (-z).ln_1p()
                                + log_gamma(alpha + b)
                                - log_gamma(alpha)
                                - log_gamma(b))
                            .exp()
                        };
                        density / width
                    }
                }
            }
            "LOGNORM.DIST" | "LOGNORM.INV" => {
                let (mean, sd) = (a.num(1)?, positive(a, 2)?);
                if name.ends_with("INV") {
                    (mean + sd * quantile(x, None)?).exp()
                } else {
                    if x <= 0.0 {
                        return Err(ErrorKind::Num);
                    }
                    let z = (x.ln() - mean) / sd;
                    if old || cumulative(3)? {
                        if z >= 0.0 {
                            1.0 - normal_tail(z)
                        } else {
                            normal_tail(-z)
                        }
                    } else {
                        (-z * z / 2.0).exp() / (x * sd * std::f64::consts::TAU.sqrt())
                    }
                }
            }
            "EXPON.DIST" | "WEIBULL.DIST" => {
                if x < 0.0 {
                    return Err(ErrorKind::Num);
                }
                let rate = positive(a, 1)?;
                if name == "EXPON.DIST" {
                    if cumulative(2)? {
                        -(-rate * x).exp_m1()
                    } else {
                        rate * (-rate * x).exp()
                    }
                } else {
                    let scale = positive(a, 2)?;
                    let t = (x / scale).powf(rate);
                    if cumulative(3)? {
                        -(-t).exp_m1()
                    } else if x == 0.0 {
                        if rate == 1.0 {
                            1.0 / scale
                        } else if rate > 1.0 {
                            0.0
                        } else {
                            f64::INFINITY
                        }
                    } else {
                        (rate.ln() - scale.ln() + (rate - 1.0) * (x / scale).ln() - t).exp()
                    }
                }
            }
            "BINOM.DIST" => {
                let (k, n, p) = (count(a, 0)?, count(a, 1)?, share(a, 2)?);
                if k > n {
                    return Err(ErrorKind::Num);
                }
                binomial(k, n, p, cumulative(3)?)
            }
            "POISSON.DIST" => {
                let (k, mean) = (count(a, 0)?, a.num(1)?);
                if mean < 0.0 {
                    return Err(ErrorKind::Num);
                }
                if mean == 0.0 {
                    f64::from(cumulative(2)? || k == 0.0)
                } else if cumulative(2)? {
                    gamma_tail(k + 1.0, mean, true)
                } else {
                    (k * mean.ln() - mean - log_gamma(k + 1.0)).exp()
                }
            }
            "NEGBINOM.DIST" => {
                let (k, n, p) = (count(a, 0)?, count(a, 1)?, share(a, 2)?);
                let cumulative = !old && cumulative(3)?;
                if n == 0.0 {
                    return Err(ErrorKind::Num);
                }
                if p == 0.0 {
                    0.0
                } else if p == 1.0 {
                    f64::from(cumulative || k == 0.0)
                } else if cumulative {
                    beta(n, k + 1.0, p)
                } else {
                    (choose(n + k - 1.0, k) + n * p.ln() + k * (-p).ln_1p()).exp()
                }
            }
            "HYPGEOM.DIST" => {
                let (k, n, m, total) = (count(a, 0)?, count(a, 1)?, count(a, 2)?, count(a, 3)?);
                let lower = (n + m - total).max(0.0);
                if total == 0.0
                    || n == 0.0
                    || m == 0.0
                    || n > total
                    || m > total
                    || k < lower
                    || k > n.min(m)
                {
                    return Err(ErrorKind::Num);
                }
                let mass = |i| (choose(m, i) + choose(total - m, n - i) - choose(total, n)).exp();
                if !old && cumulative(4)? {
                    if k == n.min(m) {
                        1.0
                    } else {
                        if k - lower >= 10000.0 {
                            return Err(ErrorKind::Num);
                        }
                        (0..=(k - lower) as usize)
                            .map(|i| mass(lower + i as f64))
                            .sum::<f64>()
                            .min(1.0)
                    }
                } else {
                    mass(k)
                }
            }
            _ => unreachable!(),
        };
        Ok(Value::num(result))
    })())
}
