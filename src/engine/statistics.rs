//! Sample statistics and normal and Student’s t distributions.

use super::curve::gamma;
use super::functions::{Args, center, mean, sorted};
use super::maths::line;
use super::value::{ErrorKind, Value};
use std::f64::consts::{FRAC_1_SQRT_2, PI, TAU};

type Res<T> = Result<T, ErrorKind>;

fn polynomial(x: f64, coefficients: &[f64]) -> f64 {
    coefficients.iter().fold(0.0, |sum, c| sum * x + c)
}

// Cody’s rational approximations to erfc, without subtracting a tiny tail from one.
fn erfc(x: f64) -> f64 {
    let y = x.abs();
    let result = if y <= 0.46875 {
        let z = y * y;
        let a = [
            0.18577770618460315,
            3.1611237438705656,
            113.86415415105016,
            377.485237685302,
            3209.3775891384695,
        ];
        let b = [
            1.0,
            23.60129095234412,
            244.02463793444417,
            1282.6165260773723,
            2844.2368334391706,
        ];
        1.0 - y * polynomial(z, &a) / polynomial(z, &b)
    } else if y <= 4.0 {
        let a = [
            2.1531153547440385e-8,
            0.5641884969886701,
            8.883149794388376,
            66.11919063714163,
            298.63513819740013,
            881.9522212417691,
            1712.0476126340706,
            2051.0783778260715,
            1230.3393547979972,
        ];
        let b = [
            1.0,
            15.744926110709835,
            117.6939508913125,
            537.1811018620099,
            1621.3895745666902,
            3290.7992357334596,
            4362.619090143247,
            3439.3676741437216,
            1230.3393548037494,
        ];
        (-y * y).exp() * polynomial(y, &a) / polynomial(y, &b)
    } else {
        let z = 1.0 / (y * y);
        let a = [
            0.016315387137302098,
            0.30532663496123234,
            0.36034489994980444,
            0.12578172611122925,
            0.016083785148742277,
            0.0006587491615298378,
        ];
        let b = [
            1.0,
            2.5685201922898224,
            1.8729528499234605,
            0.5279051029514284,
            0.06051834131244132,
            0.002335204976268692,
        ];
        (-y * y).exp() * (1.0 / PI.sqrt() - z * polynomial(z, &a) / polynomial(z, &b)) / y
    };
    if x < 0.0 { 2.0 - result } else { result }
}

// Lanczos, with reflection for positive arguments below one half.
pub(super) fn log_gamma(x: f64) -> f64 {
    if x < 0.5 {
        return PI.ln() - (PI * x).sin().ln() - log_gamma(1.0 - x);
    }
    let coefficients = [
        676.5203681218851,
        -1259.1392167224028,
        771.3234287776531,
        -176.6150291621406,
        12.507343278686905,
        -0.13857109526572012,
        9.984369578019572e-6,
        1.5056327351493116e-7,
    ];
    let sum = coefficients
        .iter()
        .enumerate()
        .fold(0.9999999999998099, |sum, (i, c)| sum + c / (x + i as f64));
    let t = x + 6.5;
    TAU.ln() / 2.0 + (x - 0.5) * t.ln() - t + sum.ln()
}

fn nonzero(x: f64) -> f64 {
    x.signum() * x.abs().max(1e-300)
}

// Modified Lentz continued fraction, evaluated from the nearer end.
pub(super) fn beta(a: f64, b: f64, x: f64) -> f64 {
    if a == b && x == 0.5 {
        return 0.5;
    }
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let upper = x > (a + 1.0) / (a + b + 2.0);
    let (a, b, x) = if upper { (b, a, 1.0 - x) } else { (a, b, x) };
    let factor =
        (log_gamma(a + b) - log_gamma(a) - log_gamma(b) + a * x.ln() + b * (-x).ln_1p()).exp() / a;
    let (mut c, mut d) = (1.0, 1.0 / nonzero(1.0 - (a + b) * x / (a + 1.0)));
    let mut sum = d;
    for i in 1..10000 {
        let m = i as f64;
        let terms = [
            m * (b - m) * x / ((a + 2.0 * m - 1.0) * (a + 2.0 * m)),
            -(a + m) * (a + b + m) * x / ((a + 2.0 * m) * (a + 2.0 * m + 1.0)),
        ];
        let mut change = 1.0;
        for term in terms {
            c = nonzero(1.0 + term / c);
            d = 1.0 / nonzero(1.0 + term * d);
            change = c * d;
            sum *= change;
        }
        if (change - 1.0).abs() < 4e-15 {
            return if upper {
                1.0 - factor * sum
            } else {
                factor * sum
            };
        }
    }
    f64::NAN
}

pub(super) fn normal_tail(x: f64) -> f64 {
    erfc(x * FRAC_1_SQRT_2) / 2.0
}
fn normal_density(x: f64) -> f64 {
    (-x * x / 2.0).exp() / TAU.sqrt()
}
fn student_tail(x: f64, d: f64) -> f64 {
    if d == 1.0 {
        return (1.0 / x).atan() / PI;
    }
    // The normal expansion avoids subtracting large log-gammas.
    if d >= 1e9 || d >= 1e7 && x <= 8.0 {
        let x = x.min(40.0);
        let u = x * x;
        return normal_tail(x)
            + normal_density(x)
                * x
                * ((u + 1.0) / (4.0 * d)
                    + (3.0 * u * u * u - 7.0 * u * u - 5.0 * u - 3.0) / (96.0 * d * d));
    }
    if x < 1.0 {
        0.5 - beta(0.5, d / 2.0, x * x / (d + x * x)) / 2.0
    } else {
        beta(d / 2.0, 0.5, d / (d + x * x)) / 2.0
    }
}
fn student_density(x: f64, d: f64) -> f64 {
    if d >= 1e9 || d >= 1e7 && x.abs() <= 8.0 {
        let x = x.clamp(-40.0, 40.0);
        let u = x * x;
        return normal_density(x)
            * (1.0
                + (u * u - 2.0 * u - 1.0) / (4.0 * d)
                + (3.0 * u * u * u * u - 28.0 * u * u * u + 30.0 * u * u + 12.0 * u + 3.0)
                    / (96.0 * d * d));
    }
    (log_gamma((d + 1.0) / 2.0)
        - log_gamma(d / 2.0)
        - (d * PI).ln() / 2.0
        - (d + 1.0) * (x * x / d).ln_1p() / 2.0)
        .exp()
}

// Safeguarded Newton steps preserve a bracket even deep in the tails.
fn inverse(p: f64, tail: impl Fn(f64) -> f64, density: impl Fn(f64) -> f64) -> Res<f64> {
    let (mut low, mut high) = (0.0, 1.0);
    if p == 0.5 {
        return Ok(0.0);
    }
    while tail(high) > p && high.is_finite() {
        high *= 2.0;
    }
    let mut x = high / 2.0;
    for _ in 0..200 {
        let error = tail(x) - p;
        if error == 0.0 {
            return Ok(x);
        }
        if error > 0.0 {
            low = x;
        } else {
            high = x;
        }
        let step = x + error / density(x);
        let margin = (high - low) / 10.0;
        let next = if step > low + margin && step < high - margin {
            step
        } else {
            (low + high) / 2.0
        };
        if (next - x).abs() <= 4.0 * f64::EPSILON * x.abs() {
            return Ok(next);
        }
        x = next;
    }
    Err(ErrorKind::Num)
}

pub(super) fn quantile(p: f64, degrees: Option<f64>) -> Res<f64> {
    if !(0.0 < p && p < 1.0) {
        return Err(ErrorKind::Num);
    }
    let q = p - 0.5;
    if q.abs() < 1e-4 {
        let z = q / degrees.map_or_else(|| normal_density(0.0), |d| student_density(0.0, d));
        return Ok(z + degrees.map_or(1.0, |d| (d + 1.0) / d) * z.powi(3) / 6.0);
    }
    if degrees == Some(1.0) {
        return Ok(q.signum() / (PI * p.min(1.0 - p)).tan());
    }
    let tail = |x| degrees.map_or_else(|| normal_tail(x), |d| student_tail(x, d));
    let density = |x| degrees.map_or_else(|| normal_density(x), |d| student_density(x, d));
    Ok(q.signum() * inverse(p.min(1.0 - p), tail, density)?)
}

pub(super) fn call(a: &Args<'_, '_>, name: &str) -> Option<Res<Value>> {
    let (least, most) = match name {
        "DEVSQ" | "SKEW" | "KURT" => (1, usize::MAX),
        "PERCENTRANK" | "PERCENTRANK.EXC" => (2, 3),
        "COVARIANCE.P" | "COVARIANCE.S" | "RSQ" | "STEYX" | "TRIMMEAN" | "NORM.S.DIST"
        | "T.DIST.2T" | "T.DIST.RT" | "T.INV" | "T.INV.2T" => (2, 2),
        "STANDARDIZE" | "NORM.INV" | "T.DIST" | "CONFIDENCE.NORM" | "CONFIDENCE.T" => (3, 3),
        "NORM.DIST" => (4, 4),
        "NORM.S.INV" | "NORMSDIST" | "GAMMA" | "GAMMALN" => (1, 1),
        _ => return None,
    };
    Some(
        (|| {
            if a.len() < least || a.len() > most {
                return Err(ErrorKind::Value);
            }
            let positive = |i| {
                a.num(i)
                    .and_then(|n| if n > 0.0 { Ok(n) } else { Err(ErrorKind::Num) })
            };
            let degrees = |i| {
                positive(i).and_then(|n| {
                    if n >= 1.0 {
                        Ok(n.trunc())
                    } else {
                        Err(ErrorKind::Num)
                    }
                })
            };
            Ok(match name {
                "COVARIANCE.P" | "COVARIANCE.S" => {
                    let points = a.pairs(0, false)?;
                    let n = points.len() as f64 - f64::from(name.ends_with(".S"));
                    if n <= 0.0 {
                        return Err(ErrorKind::Div0);
                    }
                    let (xs, ys): (Vec<_>, Vec<_>) = points.iter().copied().unzip();
                    let ((x0, mx), (y0, my)) = (center(&xs)?, center(&ys)?);
                    points
                        .iter()
                        .map(|(x, y)| ((x - x0) - mx) * ((y - y0) - my))
                        .sum::<f64>()
                        / n
                }
                "RSQ" | "STEYX" => {
                    let points = a.pairs(0, false)?;
                    if name == "RSQ" && points.is_empty() {
                        return Err(ErrorKind::NA);
                    }
                    let line = line(&points)?;
                    if name == "RSQ" {
                        if !line.fit.is_finite() {
                            return Err(ErrorKind::Div0);
                        }
                        line.fit * line.fit
                    } else {
                        if points.len() < 3 {
                            return Err(ErrorKind::Div0);
                        }
                        (points
                            .iter()
                            .map(|(x, y)| line.distance(*x, *y).powi(2))
                            .sum::<f64>()
                            / (points.len() - 2) as f64)
                            .sqrt()
                    }
                }
                "TRIMMEAN" => {
                    let ns = sorted(a.first(1).nums(0)?);
                    let p = a.num(1)?;
                    if !(0.0..1.0).contains(&p) {
                        return Err(ErrorKind::Num);
                    }
                    // 58% of 100 are 57.99999999999999 in a computer.
                    let share = ns.len() as f64 * p / 2.0;
                    let trim = (share * (1.0 + 4.0 * f64::EPSILON)).floor() as usize;
                    mean(&ns[trim..ns.len() - trim])?
                }
                "DEVSQ" | "SKEW" | "KURT" => {
                    let ns = a.nums(0)?;
                    let (first, m) = center(&ns)?;
                    let n = ns.len() as f64;
                    let squares = ns.iter().map(|x| ((x - first) - m).powi(2)).sum::<f64>();
                    if name == "DEVSQ" {
                        return Ok(squares);
                    }
                    if n < if name == "SKEW" { 3.0 } else { 4.0 } || squares == 0.0 {
                        return Err(ErrorKind::Div0);
                    }
                    let sd = (squares / (n - 1.0)).sqrt();
                    let moment = |k| {
                        ns.iter()
                            .map(|x| (((x - first) - m) / sd).powi(k))
                            .sum::<f64>()
                    };
                    if name == "SKEW" {
                        n * moment(3) / ((n - 1.0) * (n - 2.0))
                    } else {
                        n * (n + 1.0) * moment(4) / ((n - 1.0) * (n - 2.0) * (n - 3.0))
                            - 3.0 * (n - 1.0).powi(2) / ((n - 2.0) * (n - 3.0))
                    }
                }
                "PERCENTRANK" | "PERCENTRANK.EXC" => {
                    let ns = sorted(a.first(1).nums(0)?);
                    let x = a.num(1)?;
                    let digits = a.num_or(2, 3.0)?.trunc();
                    if ns.is_empty() || x < ns[0] || x > ns[ns.len() - 1] || digits < 1.0 {
                        return Err(ErrorKind::Num);
                    }
                    let i = ns.partition_point(|n| *n < x);
                    let at = if ns[i] == x {
                        i as f64
                    } else {
                        i as f64 - 1.0 + (x - ns[i - 1]) / (ns[i] - ns[i - 1])
                    };
                    let exclusive = name.ends_with(".EXC");
                    if !exclusive && ns.len() == 1 {
                        return Err(ErrorKind::Div0);
                    }
                    let rank = if exclusive {
                        (at + 1.0) / (ns.len() + 1) as f64
                    } else {
                        at / (ns.len() - 1) as f64
                    };
                    let scale = 10f64.powi(digits.min(15.0) as i32);
                    (rank * scale + 1e-10).floor() / scale
                }
                "STANDARDIZE" => (a.num(0)? - a.num(1)?) / positive(2)?,
                "NORMSDIST" => normal_tail(-a.num(0)?),
                "NORM.S.DIST" => {
                    let x = a.num(0)?;
                    if a.val(1)?.as_bool()? {
                        normal_tail(-x)
                    } else {
                        normal_density(x)
                    }
                }
                "NORM.S.INV" => quantile(a.num(0)?, None)?,
                "NORM.DIST" | "NORM.INV" => {
                    let (x, m, sd) = (a.num(0)?, a.num(1)?, positive(2)?);
                    if name == "NORM.INV" {
                        m + sd * quantile(x, None)?
                    } else if a.val(3)?.as_bool()? {
                        normal_tail((m - x) / sd)
                    } else {
                        normal_density((x - m) / sd) / sd
                    }
                }
                "T.DIST" | "T.DIST.RT" | "T.DIST.2T" => {
                    let (x, d) = (a.num(0)?, degrees(1)?);
                    if name == "T.DIST.2T" && x < 0.0 {
                        return Err(ErrorKind::Num);
                    }
                    let tail = student_tail(x.abs(), d);
                    if name == "T.DIST.2T" {
                        2.0 * tail
                    } else if name == "T.DIST.RT" {
                        if x < 0.0 { 1.0 - tail } else { tail }
                    } else if !a.val(2)?.as_bool()? {
                        student_density(x, d)
                    } else if x < 0.0 {
                        tail
                    } else {
                        1.0 - tail
                    }
                }
                "T.INV" | "T.INV.2T" => {
                    let (p, d) = (a.num(0)?, degrees(1)?);
                    if name == "T.INV" {
                        quantile(p, Some(d))?
                    } else {
                        if !(0.0 < p && p <= 1.0) {
                            return Err(ErrorKind::Num);
                        }
                        -quantile(p / 2.0, Some(d))?
                    }
                }
                "CONFIDENCE.NORM" | "CONFIDENCE.T" => {
                    let (p, sd, n) = (a.num(0)?, positive(1)?, degrees(2)?);
                    if !(0.0 < p && p < 1.0) {
                        return Err(ErrorKind::Num);
                    }
                    if name == "CONFIDENCE.T" && n == 1.0 {
                        return Err(ErrorKind::Div0);
                    }
                    let d = (name == "CONFIDENCE.T").then_some(n - 1.0);
                    -quantile(p / 2.0, d)? * sd / n.sqrt()
                }
                "GAMMA" => {
                    let x = a.num(0)?;
                    if x <= 0.0 && x == x.trunc() {
                        return Err(ErrorKind::Num);
                    }
                    gamma(x)
                }
                _ => log_gamma(positive(0)?),
            })
        })()
        .map(Value::num),
    )
}
