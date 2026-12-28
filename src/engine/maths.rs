//! Whole numbers, angles and statistics.

use super::functions::{Args, center, mean, sorted};
use super::value::{ErrorKind, Value, round_half_up};

type Res<T> = Result<T, ErrorKind>;

pub(super) fn atanh(n: f64) -> f64 {
    // Keep precision close to either end of the interval.
    if n.abs() < 1.0 {
        (n.ln_1p() - (-n).ln_1p()) / 2.0
    } else {
        f64::NAN
    }
}

/// Rounds away from zero to the next multiple of 2, or to the one after `shift`.
fn next_even(n: f64, shift: f64) -> f64 {
    let whole = n.abs().ceil();
    let up = ((whole - shift) / 2.0).ceil().max(0.0) * 2.0 + shift;
    if n < 0.0 { -up } else { up }
}

fn gcd(mut a: f64, mut b: f64) -> f64 {
    while b > 0.0 {
        (a, b) = (b, a % b);
    }
    a
}

/// How many ways there are to take `k` of `n`, in order or not.
pub(super) fn choices(n: f64, k: f64, ordered: bool) -> Res<f64> {
    if n < 0.0 || k < 0.0 || k > n {
        return Err(ErrorKind::Num);
    }
    let k = if ordered { k } else { k.min(n - k) };
    let mut out = 1.0;
    let mut i = 0.0;
    while i < k && f64::is_finite(out) {
        out *= n - i;
        if !ordered {
            out /= i + 1.0;
        }
        i += 1.0;
    }
    Ok(if ordered { out } else { out.round() })
}

/// The value `share` of the way through sorted data, between its neighbours if need be.
fn percentile(ns: &[f64], share: f64, exclusive: bool) -> Res<f64> {
    if ns.is_empty() || !(0.0..=1.0).contains(&share) {
        return Err(ErrorKind::Num);
    }
    let at = if exclusive {
        share * (ns.len() + 1) as f64 - 1.0
    } else {
        share * (ns.len() - 1) as f64
    };
    let end = (ns.len() - 1) as f64;
    let noise = f64::from(exclusive) * 4.0 * f64::EPSILON * (ns.len() + 1) as f64;
    if at < -noise || at > end + noise {
        return Err(ErrorKind::Num);
    }
    let at = at.clamp(0.0, end);
    let (low, high) = (at.floor() as usize, at.ceil() as usize);
    Ok(ns[low] + (ns[high] - ns[low]) * (at - low as f64))
}

pub(crate) struct Line {
    pub(crate) slope: f64,
    pub(crate) height: f64,
    pub(crate) fit: f64,
    left: f64,
    low: f64,
    mx: f64,
    my: f64,
}

impl Line {
    pub(crate) fn prediction(&self, x: f64) -> f64 {
        self.low + (self.my + self.slope * ((x - self.left) - self.mx))
    }

    pub(super) fn distance(&self, x: f64, y: f64) -> f64 {
        ((y - self.low) - self.my) - self.slope * ((x - self.left) - self.mx)
    }
}

/// Keep the centered fit so predictions do not subtract large offsets.
pub(crate) fn line(points: &[(f64, f64)]) -> Res<Line> {
    // Counted from the first one, so that rounding makes no difference out of equal numbers.
    let &(left, low) = points.first().ok_or(ErrorKind::Div0)?;
    let points = points.iter().map(|(x, y)| (x - left, y - low));
    let (xs, ys): (Vec<_>, Vec<_>) = points.clone().unzip();
    let (mx, my) = (mean(&xs)?, mean(&ys)?);
    let sum = |f: &dyn Fn(f64, f64) -> f64| points.clone().map(|(x, y)| f(x - mx, y - my)).sum();
    let (xx, yy, xy): (f64, f64, f64) =
        (sum(&|x, _| x * x), sum(&|_, y| y * y), sum(&|x, y| x * y));
    if xx == 0.0 {
        return Err(ErrorKind::Div0);
    }
    let slope = xy / xx;
    let height = low + my - slope * (left + mx);
    Ok(Line {
        slope,
        height,
        fit: xy / (xx * yy).sqrt(),
        left,
        low,
        mx,
        my,
    })
}

pub(super) fn call(a: &Args<'_, '_>, name: &str) -> Option<Res<Value>> {
    Some(run(a, name)?.map(Value::num))
}

fn run(a: &Args<'_, '_>, name: &str) -> Option<Res<f64>> {
    if name == "CORREL" && a.len() != 2 {
        return Some(Err(ErrorKind::Value));
    }
    if matches!(name, "ACOSH" | "ASINH" | "ATANH" | "SQRTPI") && a.len() != 1 {
        return Some(Err(ErrorKind::Value));
    }
    // The number arguments, cut to whole numbers.
    let whole = |i| a.num(i).map(f64::trunc);
    Some(match name {
        "QUOTIENT" => (|| match a.num(1)? {
            0.0 => Err(ErrorKind::Div0),
            by => Ok(super::functions::division(a.num(0)?, by).0),
        })(),
        "MROUND" => (|| {
            let (n, by) = (a.num(0)?, a.num(1)?);
            if by == 0.0 || n == 0.0 {
                return Ok(0.0);
            }
            if (n < 0.0) != (by < 0.0) {
                return Err(ErrorKind::Num);
            }
            Ok(round_half_up(n / by, 0) * by)
        })(),
        "EVEN" => a.num(0).map(|n| next_even(n, 0.0)),
        "ODD" => a.num(0).map(|n| next_even(n, 1.0)),
        "GCD" | "LCM" => a.nums(0).and_then(|ns| {
            let ns: Vec<f64> = ns.into_iter().map(f64::trunc).collect();
            if ns.is_empty() || ns.iter().any(|n| *n < 0.0 || *n > 9e15) {
                return Err(ErrorKind::Num);
            }
            Ok(match name {
                "GCD" => ns.into_iter().fold(0.0, gcd),
                _ if ns.contains(&0.0) => 0.0,
                _ => {
                    let mut all = 1.0;
                    for n in ns {
                        all *= n / gcd(all, n);
                        if !f64::is_finite(all) {
                            return Err(ErrorKind::Num);
                        }
                    }
                    all
                }
            })
        }),
        "FACT" => whole(0).and_then(|n| choices(n, n, true)),
        "COMBIN" => whole(0).and_then(|n| choices(n, whole(1)?, false)),
        "PERMUT" => whole(0).and_then(|n| choices(n, whole(1)?, true)),
        "SUMSQ" => a.nums(0).map(|ns| ns.iter().map(|n| n * n).sum()),
        "DEGREES" => a.num(0).map(f64::to_degrees),
        "RADIANS" => a.num(0).map(f64::to_radians),
        "ACOS" => a.num(0).map(f64::acos),
        "ACOSH" => a.num(0).map(f64::acosh),
        "ASIN" => a.num(0).map(f64::asin),
        "ASINH" => a.num(0).map(f64::asinh),
        "ATAN" => a.num(0).map(f64::atan),
        "ATANH" => a.num(0).map(atanh),
        "SQRTPI" => a.num(0).map(|n| n.sqrt() * std::f64::consts::PI.sqrt()),
        "ATAN2" => (|| match (a.num(0)?, a.num(1)?) {
            (0.0, 0.0) => Err(ErrorKind::Div0),
            (x, y) => Ok(y.atan2(x)),
        })(),
        "SINH" => a.num(0).map(f64::sinh),
        "COSH" => a.num(0).map(f64::cosh),
        "TANH" => a.num(0).map(f64::tanh),
        "PERCENTILE" | "QUARTILE" | "PERCENTILE.EXC" | "QUARTILE.EXC" => (|| {
            if name.ends_with(".EXC") && a.len() != 2 {
                return Err(ErrorKind::Value);
            }
            let share = match name {
                "PERCENTILE" | "PERCENTILE.EXC" => a.num(1)?,
                _ => whole(1)? / 4.0,
            };
            percentile(&sorted(a.first(1).nums(0)?), share, name.ends_with(".EXC"))
        })(),
        "VARP" | "STDEVP" | "AVEDEV" => a.nums(0).and_then(|ns| {
            let (first, middle) = center(&ns)?;
            let far = |f: fn(f64) -> f64| ns.iter().map(|n| f((n - first) - middle)).sum::<f64>();
            let n = ns.len() as f64;
            Ok(match name {
                "AVEDEV" => far(f64::abs) / n,
                "VARP" => far(|n| n * n) / n,
                _ => (far(|n| n * n) / n).sqrt(),
            })
        }),
        "GEOMEAN" | "HARMEAN" => a.nums(0).and_then(|ns| {
            if ns.is_empty() || ns.iter().any(|n| *n <= 0.0) {
                return Err(ErrorKind::Num);
            }
            let n = ns.len() as f64;
            Ok(match name {
                "GEOMEAN" => (ns.iter().map(|n| n.ln()).sum::<f64>() / n).exp(),
                _ => n / ns.iter().map(|n| 1.0 / n).sum::<f64>(),
            })
        }),
        "CORREL" => a.pairs(0, false).and_then(|p| {
            // Without any spread there is nothing to follow.
            let fit = line(&p)?.fit;
            fit.is_finite().then_some(fit).ok_or(ErrorKind::Div0)
        }),
        "SLOPE" => a.pairs(0, false).and_then(|p| Ok(line(&p)?.slope)),
        "INTERCEPT" => a.pairs(0, false).and_then(|p| Ok(line(&p)?.height)),
        "FORECAST" => a
            .pairs(1, false)
            .and_then(|p| Ok(line(&p)?.prediction(a.num(0)?))),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use crate::engine::{Calc, Pos, Sheet};

    /// What a formula shows with 2, 4, 4, 5 in A1:A4 and 1, 2, 3, 5 in B1:B4.
    fn shown(formula: &str) -> String {
        let mut s = Sheet::default();
        for (c, column) in [["2", "4", "4", "5"], ["1", "2", "3", "5"]]
            .iter()
            .enumerate()
        {
            for (r, input) in column.iter().enumerate() {
                s.enter(Pos::new(c as u32, r as u32), input);
            }
        }
        s.enter(Pos::new(3, 0), formula);
        let mut calc = Calc::default();
        calc.run(&s, 46_000.0);
        calc.display(&s, Pos::new(3, 0))
    }

    #[test]
    fn whole_numbers_follow_google_sheets() {
        for (formula, expected) in [
            ("=QUOTIENT(-7,2)", "-3"),
            ("=QUOTIENT(1,0)", "#DIV/0!"),
            ("=MROUND(7,2)", "8"),
            ("=MROUND(1.3,0.2)", "1.4"),
            ("=MROUND(-5,2)", "#NUM!"),
            ("=EVEN(3)&EVEN(-1)&EVEN(2)&EVEN(0)", "4-220"),
            ("=ODD(2)&ODD(-2)&ODD(1)&ODD(0)", "3-311"),
            ("=GCD(24,A2,36)", "4"),
            ("=LCM(4,6,A1)", "12"),
            ("=GCD(-2)", "#NUM!"),
            ("=MROUND(49999999.91,100000000)", "0"),
            ("=MROUND(6.05,0.1)", "6.1"),
            ("=FACT(5)", "120"),
            ("=FACT(-1)", "#NUM!"),
            ("=FACT(171)", "#NUM!"),
            ("=COMBIN(52,5)", "2598960"),
            ("=COMBIN(3,4)", "#NUM!"),
            ("=PERMUT(10,3)", "720"),
            ("=SUMSQ(A1:A4)", "61"),
        ] {
            assert_eq!(shown(formula), expected, "{formula}");
        }
        // The smallest number that all of these divide has 319 digits.
        let huge: Vec<_> = (0..22)
            .map(|i| format!("{}", 1_000_000_000_000_001_u64 + 2 * i))
            .collect();
        assert_eq!(shown(&format!("=LCM({})", huge.join(","))), "#NUM!");
    }

    #[test]
    fn angles_and_statistics_follow_google_sheets() {
        for (formula, expected) in [
            ("=DEGREES(PI())", "180"),
            ("=ROUND(RADIANS(90),6)", "1.570796"),
            ("=ROUND(ACOS(0.5)+ASIN(0.5)+ATAN(1),6)", "2.356194"),
            ("=ACOS(2)", "#NUM!"),
            ("=ROUND(ATAN2(-1,1),6)", "2.356194"),
            ("=ATAN2(0,0)", "#DIV/0!"),
            ("=ROUND(SINH(1)+COSH(1)+TANH(1),6)", "3.479876"),
            ("=PERCENTILE(A1:A4,0.9)", "4.7"),
            ("=PERCENTILE(A1:A4,1.1)", "#NUM!"),
            ("=QUARTILE(A1:A4,1)", "3.5"),
            ("=ROUND(STDEVP(A1:A4),6)", "1.089725"),
            ("=VARP(A1:A4)", "1.1875"),
            ("=AVEDEV(A1:A4)", "0.875"),
            ("=ROUND(GEOMEAN(A1:A4),6)", "3.556559"),
            ("=ROUND(HARMEAN(A1:A4),6)", "3.333333"),
            ("=GEOMEAN(1,-1)", "#NUM!"),
            ("=ROUND(CORREL(A1:A4,B1:B4),6)", "0.891902"),
            ("=ROUND(SLOPE(A1:A4,B1:B4),6)", "0.657143"),
            ("=ROUND(INTERCEPT(A1:A4,B1:B4),6)", "1.942857"),
            ("=ROUND(FORECAST(10,A1:A4,B1:B4),6)", "8.514286"),
            ("=SLOPE(A1:A4,B1:B3)", "#N/A"),
            ("=CORREL(A1:A1,B1:B1)", "#DIV/0!"),
        ] {
            assert_eq!(shown(formula), expected, "{formula}");
        }
    }
}
