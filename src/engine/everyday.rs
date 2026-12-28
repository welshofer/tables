//! Paired sums, counting choices, series and reciprocal angles.
use super::{
    eval::Res,
    functions::Args,
    maths,
    value::{ErrorKind, Value},
};

fn count(a: &Args<'_, '_>, i: usize) -> Res<f64> {
    let x = a.num(i)?;
    if x < 0.0 || x > 9e15 {
        Err(ErrorKind::Num)
    } else {
        Ok(x.trunc())
    }
}
fn reciprocal(x: f64) -> Res<f64> {
    if x == 0.0 {
        Err(ErrorKind::Div0)
    } else {
        Ok(1.0 / x)
    }
}

pub(crate) fn pole(name: &str, x: f64) -> bool {
    let offset = match name {
        "SEC" => 0.5,
        "CSC" | "COT" => 0.0,
        _ => return false,
    };
    if x == 0.0 {
        return offset == 0.0;
    }
    let turns = x / std::f64::consts::PI;
    if turns.abs() > 1e12 {
        return false;
    }
    let nearest = (turns - offset).round() + offset;
    nearest != 0.0 && (turns - nearest).abs() <= 1e-12
}

pub(super) fn call(a: &Args<'_, '_>, name: &str) -> Option<Res<Value>> {
    let (least, most) = match name {
        "SUMX2MY2" | "SUMX2PY2" | "SUMXMY2" | "COMBINA" | "PERMUTATIONA" => (2, 2),
        "SERIESSUM" => (4, 4),
        "MULTINOMIAL" => (1, usize::MAX),
        "FACTDOUBLE" | "SEC" | "SECH" | "CSC" | "CSCH" | "COT" | "COTH" | "ASEC" | "ASECH"
        | "ACSC" | "ACSCH" | "ACOT" | "ACOTH" => (1, 1),
        _ => return None,
    };
    Some((|| {
        if a.len() < least || a.len() > most {
            return Err(ErrorKind::Value);
        }
        let n = match name {
            "SUMX2MY2" | "SUMX2PY2" | "SUMXMY2" => {
                let (x, y) = (a.grid(0)?, a.grid(1)?);
                if (x.cols, x.rows()) != (y.cols, y.rows()) {
                    return Err(ErrorKind::NA);
                }
                let mut sum = 0.0;
                for (x, y) in x.cells.iter().zip(y.cells.iter()) {
                    match (&x.value, &y.value) {
                        (Value::Err(e), _) | (_, Value::Err(e)) => return Err(*e),
                        (Value::Num(x), Value::Num(y)) => {
                            sum += match name {
                                "SUMX2MY2" => (x - y) * (x + y),
                                "SUMX2PY2" => x * x + y * y,
                                _ => (x - y).powi(2),
                            }
                        }
                        _ => {}
                    }
                }
                sum
            }
            "SERIESSUM" => {
                let (x, n, m) = (a.num(0)?, a.num(1)?, a.num(2)?);
                let coefficients = a.grid(3)?;
                let mut sum = 0.0;
                for (i, c) in coefficients.cells.iter().enumerate() {
                    let coefficient = c.value.as_num()?;
                    if coefficient != 0.0 {
                        sum += coefficient * x.powf(n + i as f64 * m);
                    }
                }
                sum
            }
            "COMBINA" => {
                let (n, k) = (count(a, 0)?, count(a, 1)?);
                if k == 0.0 {
                    1.0
                } else if n == 0.0 {
                    0.0
                } else {
                    maths::choices(n + k - 1.0, k, false)?
                }
            }
            "PERMUTATIONA" => count(a, 0)?.powf(count(a, 1)?),
            "MULTINOMIAL" => {
                let (mut sum, mut result) = (0.0, 1.0);
                for n in a.nums(0)? {
                    if n < 0.0 {
                        return Err(ErrorKind::Num);
                    }
                    let n = n.trunc();
                    sum += n;
                    if sum > 9e15 {
                        return Err(ErrorKind::Num);
                    }
                    result *= maths::choices(sum, n, false)?;
                    if !result.is_finite() {
                        return Err(ErrorKind::Num);
                    }
                }
                result
            }
            "FACTDOUBLE" => {
                let n = count(a, 0)?;
                if n > 300.0 {
                    return Err(ErrorKind::Num);
                }
                (1..=n as u32).rev().step_by(2).map(f64::from).product()
            }
            _ => {
                let x = a.num(0)?;
                if pole(name, x) {
                    return Err(ErrorKind::Div0);
                }
                match name {
                    "SEC" => reciprocal(x.cos())?,
                    "SECH" => reciprocal(x.cosh())?,
                    "CSC" => reciprocal(x.sin())?,
                    "CSCH" => reciprocal(x.sinh())?,
                    "COT" => reciprocal(x.tan())?,
                    "COTH" => reciprocal(x.tanh())?,
                    "ACOT" => 1.0_f64.atan2(x),
                    "ACOTH" => {
                        if x.abs() > 1.0 {
                            maths::atanh(1.0 / x)
                        } else {
                            f64::NAN
                        }
                    }
                    "ASEC" => (1.0 / x).acos(),
                    "ACSC" => (1.0 / x).asin(),
                    "ASECH" => {
                        if x > 0.0 && x <= 1.0 {
                            (1.0 / x).acosh()
                        } else {
                            f64::NAN
                        }
                    }
                    "ACSCH" => {
                        if x != 0.0 {
                            (1.0 / x).asinh()
                        } else {
                            f64::NAN
                        }
                    }
                    _ => unreachable!(),
                }
            }
        };
        Ok(Value::num(n))
    })())
}
