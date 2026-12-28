//! Unit conversions, number systems and bitwise operations.

use super::functions::{Args, find};
use super::units;
use super::value::{ErrorKind, Value};

type Res<T> = Result<T, ErrorKind>;
const MAX_BITS: u64 = (1 << 48) - 1;

fn roman(mut n: i32, form: usize) -> String {
    let symbols = ['M', 'D', 'C', 'L', 'X', 'V', 'I'];
    let values = [1000, 500, 100, 50, 10, 5, 1];
    let mut text = String::new();
    for i in 0..7 {
        while n >= values[i] {
            text.push(symbols[i]);
            n -= values[i];
        }
        let first = i + if i % 2 == 0 { 2 } else { 1 };
        if first >= 7 {
            continue;
        }
        for j in (first..=(first + form).min(6)).rev() {
            if n >= values[i] - values[j] {
                text.push(symbols[j]);
                text.push(symbols[i]);
                n -= values[i] - values[j];
                break;
            }
        }
    }
    text
}

fn arabic(text: &str) -> Res<f64> {
    if text.len() > 255 || text.trim() == "-" {
        return Err(ErrorKind::Value);
    }
    let text = text.trim();
    let negative = text.starts_with('-');
    let ns = text
        .strip_prefix('-')
        .unwrap_or(text)
        .chars()
        .map(|c| match c.to_ascii_uppercase() {
            'M' => Ok(1000),
            'D' => Ok(500),
            'C' => Ok(100),
            'L' => Ok(50),
            'X' => Ok(10),
            'V' => Ok(5),
            'I' => Ok(1),
            _ => Err(ErrorKind::Value),
        })
        .collect::<Res<Vec<i32>>>()?;
    let sum: i32 = ns
        .iter()
        .enumerate()
        .map(|(i, n)| {
            if ns.get(i + 1).is_some_and(|next| next > n) {
                -n
            } else {
                *n
            }
        })
        .sum();
    Ok(if negative { -sum as f64 } else { sum as f64 })
}

fn radix(name: &str) -> Option<u32> {
    match name {
        "BIN" => Some(2),
        "OCT" => Some(8),
        "HEX" => Some(16),
        "DEC" => Some(10),
        _ => None,
    }
}

pub(super) fn base(mut n: u64, radix: u32, places: usize) -> String {
    let mut digits = vec![];
    loop {
        digits.push(b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ"[(n % radix as u64) as usize]);
        n /= radix as u64;
        if n == 0 {
            break;
        }
    }
    digits.reverse();
    format!("{:0>places$}", String::from_utf8(digits).unwrap())
}

fn decimal(text: &str, radix: u32) -> Res<f64> {
    let text = text.trim();
    if text.len() > 255 {
        return Err(ErrorKind::Num);
    }
    text.chars().try_fold(0.0, |n, c| {
        Ok(n * radix as f64 + c.to_digit(radix).ok_or(ErrorKind::Num)? as f64)
    })
}

fn legacy(a: &Args<'_, '_>, from: u32, to: u32) -> Res<Value> {
    let n = if from == 10 {
        a.num(0)?.trunc()
    } else {
        let raw = a.val(0)?;
        // Check ten digits before formatting can turn a number into an exponent.
        if matches!(raw, Value::Num(n) if n < 0.0 || n >= 1e10 || n != n.trunc()) {
            return Err(ErrorKind::Num);
        }
        let text = raw.as_text()?;
        let text = text.trim();
        if text.len() > 10 {
            return Err(ErrorKind::Num);
        }
        let value = if text.is_empty() {
            0
        } else {
            u64::from_str_radix(text, from).map_err(|_| ErrorKind::Num)?
        };
        let modulus = (from as u64).pow(10);
        if value >= modulus {
            return Err(ErrorKind::Num);
        }
        if value >= modulus / 2 {
            value as f64 - modulus as f64
        } else {
            value as f64
        }
    };
    if to == 10 {
        return Ok(Value::num(n));
    }
    let modulus = (to as u64).pow(10);
    if n < -(modulus as f64) / 2.0 || n >= modulus as f64 / 2.0 {
        return Err(ErrorKind::Num);
    }
    let negative = n < 0.0;
    let places = if negative {
        10
    } else if a.has(1) {
        let places = a.num(1)?.trunc();
        if !(1.0..=10.0).contains(&places) {
            return Err(ErrorKind::Num);
        }
        places as usize
    } else {
        0
    };
    let value = if negative {
        (modulus as i64 + n as i64) as u64
    } else {
        n as u64
    };
    let text = base(value, to, places);
    if !negative && a.has(1) && text.len() > places {
        return Err(ErrorKind::Num);
    }
    Ok(Value::text(text))
}

pub(super) fn call(a: &Args<'_, '_>, name: &str) -> Option<Res<Value>> {
    let pair = name
        .split_once('2')
        .and_then(|(x, y)| Some((radix(x)?, radix(y)?)));
    if pair.is_none()
        && !matches!(
            name,
            "CONVERT"
                | "BASE"
                | "DECIMAL"
                | "BITAND"
                | "BITOR"
                | "BITXOR"
                | "BITLSHIFT"
                | "BITRSHIFT"
                | "ROMAN"
                | "ARABIC"
        )
    {
        return None;
    }
    let f = find(name)?;
    Some((|| {
        let least = f.args.split(',').take_while(|s| !s.contains('[')).count();
        if a.len() < least || a.len() > f.args.split(',').count() {
            return Err(ErrorKind::Value);
        }
        Ok(match name {
            "CONVERT" => Value::num(units::convert(a.num(0)?, &a.text(1)?, &a.text(2)?)?),
            "ARABIC" => Value::num(arabic(&a.text(0)?)?),
            "ROMAN" => {
                let n = a.num(0)?.trunc();
                let form = if a.has(1) {
                    match a.val(1)? {
                        Value::Bool(b) => {
                            if b {
                                0.0
                            } else {
                                4.0
                            }
                        }
                        v => v.as_num()?.trunc(),
                    }
                } else {
                    0.0
                };
                if !(0.0..=3999.0).contains(&n) || !(0.0..=4.0).contains(&form) {
                    return Err(ErrorKind::Value);
                }
                Value::text(roman(n as i32, form as usize))
            }
            "BASE" | "DECIMAL" => {
                let radix = a.num(1)?.trunc();
                if !(2.0..=36.0).contains(&radix) {
                    return Err(ErrorKind::Num);
                }
                if name == "DECIMAL" {
                    Value::num(decimal(&a.text(0)?, radix as u32)?)
                } else {
                    let (n, places) = (a.num(0)?.trunc(), a.num_or(2, 0.0)?.trunc());
                    if !(0.0..9007199254740992.0).contains(&n) || !(0.0..=255.0).contains(&places) {
                        return Err(ErrorKind::Num);
                    }
                    Value::text(base(n as u64, radix as u32, places as usize))
                }
            }
            "BITAND" | "BITOR" | "BITXOR" | "BITLSHIFT" | "BITRSHIFT" => {
                let bits = |i| {
                    a.num(i).and_then(|n| {
                        if n >= 0.0 && n <= MAX_BITS as f64 && n == n.trunc() {
                            Ok(n as u64)
                        } else {
                            Err(ErrorKind::Num)
                        }
                    })
                };
                let n = bits(0)?;
                let result = match name {
                    "BITAND" => n & bits(1)?,
                    "BITOR" => n | bits(1)?,
                    "BITXOR" => n ^ bits(1)?,
                    _ => {
                        let shift = a.num(1)?;
                        if shift.abs() > 53.0 || shift != shift.trunc() {
                            return Err(ErrorKind::Num);
                        }
                        let amount = shift.abs() as u32;
                        if (name == "BITLSHIFT") != (shift < 0.0) {
                            if n > MAX_BITS >> amount {
                                return Err(ErrorKind::Num);
                            }
                            n << amount
                        } else {
                            n >> amount
                        }
                    }
                };
                Value::num(result as f64)
            }
            _ => return legacy(a, pair.unwrap().0, pair.unwrap().1),
        })
    })())
}
