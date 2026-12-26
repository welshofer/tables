//! Times of day, weeks, working days and the time between dates.

use super::date::{self, civil, days_in_month, serial, weekday};
use super::functions::{Args, add_months};
use super::value::{ErrorKind, Value};

type Res<T> = Result<T, ErrorKind>;

fn day(a: &Args<'_, '_>, i: usize) -> Res<f64> {
    let day = a.num(i)?.floor();
    civil(day).map(|_| day).ok_or(ErrorKind::Num)
}

/// The week of the year that starts on `first`, 0 being Sunday, where 1 January is in week 1.
fn week(day: f64, first: i64) -> Option<f64> {
    let (year, _, _) = civil(day)?;
    let start = serial(year, 1, 1);
    let before = (weekday(start) - first).rem_euclid(7) as f64;
    Some(((day - start + before) / 7.0).floor() + 1.0)
}

/// Weeks that start on Monday and belong to the year with most of their days.
fn iso_week(day: f64) -> Option<f64> {
    let thursday = day + 3.0 - (weekday(day) - 1).rem_euclid(7) as f64;
    let (year, _, _) = civil(thursday)?;
    Some(((thursday - serial(year, 1, 1)) / 7.0).floor() + 1.0)
}

/// Whole months from one day to a later one.
fn months(from: f64, to: f64) -> Option<i64> {
    let ((y0, m0, d0), (y1, m1, d1)) = (civil(from)?, civil(to)?);
    Some((y1 - y0) * 12 + m1 - m0 - i64::from(d1 < d0))
}

fn difference(from: f64, to: f64, unit: &str) -> Option<f64> {
    let months = months(from, to)?;
    let (_, m0, d0) = civil(from)?;
    let (y1, _, _) = civil(to)?;
    Some(match unit {
        "D" => to - from,
        "M" => months as f64,
        "Y" => months.div_euclid(12) as f64,
        "YM" => months.rem_euclid(12) as f64,
        // From the same day of the last month, or its end if it is shorter.
        "MD" => to - add_months(from, months).ok()?,
        "YD" => {
            let last = serial(y1, m0, d0);
            to - if last > to {
                serial(y1 - 1, m0, d0)
            } else {
                last
            }
        }
        _ => return None,
    })
}

/// The share of a year between two days, counting the days one of the five usual ways.
fn share_of_year(from: f64, to: f64, basis: f64) -> Option<f64> {
    let ((y0, m0, mut d0), (y1, m1, mut d1)) = (civil(from)?, civil(to)?);
    let days = to - from;
    let leap = |y: i64| f64::from(u8::from(days_in_month(y, 2) == 29));
    match basis as i64 {
        0 | 4 => {
            if basis == 4.0 {
                (d0, d1) = (d0.min(30), d1.min(30));
            } else {
                let last = |y, m, d| m == 2 && d == days_in_month(y, 2);
                if last(y0, m0, d0) {
                    if last(y1, m1, d1) {
                        d1 = 30;
                    }
                    d0 = 30;
                }
                if d1 == 31 && d0 >= 30 {
                    d1 = 30;
                }
                d0 = d0.min(30);
            }
            Some(((y1 - y0) * 360 + (m1 - m0) * 30 + d1 - d0) as f64 / 360.0)
        }
        1 => {
            let within = y0 == y1 || (y1 == y0 + 1 && (m1, d1) <= (m0, d0));
            let year = if !within {
                (y0..=y1).map(|y| 365.0 + leap(y)).sum::<f64>() / (y1 - y0 + 1) as f64
            } else {
                let leap_day = |y| serial(y, 2, 29);
                let has = |y: i64| leap(y) == 1.0 && (from..=to).contains(&leap_day(y));
                365.0
                    + f64::from(u8::from(
                        (y0 == y1 && leap(y0) == 1.0) || has(y0) || has(y1),
                    ))
            };
            Some(days / year)
        }
        2 => Some(days / 360.0),
        3 => Some(days / 365.0),
        _ => None,
    }
}

/// `9:30`, `9:30 PM` or `21:30:15.5` as a share of a day.
fn time(text: &str) -> Option<f64> {
    let text = text.trim().to_ascii_uppercase();
    let half = text.strip_suffix("AM").map(|s| (s, 0.0));
    let half = half.or_else(|| text.strip_suffix("PM").map(|s| (s, 12.0)));
    let clock = half.map_or(&*text, |(s, _)| s).trim_end();
    let mut parts = clock.split(':').enumerate().map(|(i, p)| {
        // Only seconds have decimals.
        let (whole, part) = p.split_once('.').filter(|_| i == 2).unwrap_or((p, "0"));
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        (whole.len() <= 2 && digits(whole) && digits(part)).then(|| p.parse::<f64>().ok())?
    });
    let (mut h, m, s) = (
        parts.next()??,
        parts.next()??,
        parts.next().unwrap_or(Some(0.0))?,
    );
    if parts.next().is_some() || m >= 60.0 || s >= 60.0 || h >= 24.0 {
        return None;
    }
    if let Some((_, later)) = half {
        if !(1.0..=12.0).contains(&h) {
            return None;
        }
        h = h % 12.0 + later;
    }
    Some((h * 3600.0 + m * 60.0 + s) / 86_400.0)
}

/// A date, a time, or both with a space between them.
fn moment(text: &str) -> Option<(f64, f64)> {
    let text = text.trim();
    if let Some(day) = date::parse(text) {
        return Some((day, 0.0));
    }
    if let Some(time) = time(text) {
        return Some((0.0, time));
    }
    // The time begins at the last space before its first colon.
    let (day, clock) = text.split_at(text[..text.find(':')?].rfind(' ')?);
    Some((date::parse(day.trim())?, time(clock)?))
}

/// A date and time, also one written as text.
fn when(a: &Args<'_, '_>) -> Res<f64> {
    match (a.num(0), a.text(0)) {
        (Err(ErrorKind::Value), Ok(text)) => {
            let (day, time) = moment(&text).ok_or(ErrorKind::Value)?;
            Ok(day + time)
        }
        (number, _) => number,
    }
}

/// Whether someone works that day. The holidays are in order.
fn works(day: f64, off: &[f64]) -> bool {
    let holiday = off.binary_search_by(|other| other.total_cmp(&day));
    !matches!(weekday(day), 0 | 6) && holiday.is_err()
}

fn holidays(a: &Args<'_, '_>) -> Res<Vec<f64>> {
    let mut off: Vec<f64> = a
        .last_from(2)
        .nums(0)?
        .into_iter()
        .map(f64::floor)
        .collect();
    off.sort_by(f64::total_cmp);
    off.dedup();
    Ok(off)
}

pub(super) fn call(a: &Args<'_, '_>, name: &str) -> Option<Res<Value>> {
    Some(run(a, name)?.map(Value::num))
}

fn run(a: &Args<'_, '_>, name: &str) -> Option<Res<f64>> {
    Some(match name {
        "TIME" => (|| {
            let seconds = a.num(0)?.trunc() * 3600.0 + a.num(1)?.trunc() * 60.0 + a.num(2)?.trunc();
            match seconds < 0.0 {
                true => Err(ErrorKind::Num),
                false => Ok((seconds / 86_400.0).fract()),
            }
        })(),
        "HOUR" => when(a).map(|n| (n.rem_euclid(1.0) * 24.0 + 1e-9).floor()),
        "MINUTE" => when(a).map(|n| (n.rem_euclid(1.0) * 1440.0 + 1e-6).floor() % 60.0),
        // A time such as 2:30 PM can lie a hair before its second.
        "SECOND" => when(a).map(|n| (n.rem_euclid(1.0) * 86_400.0 + 1e-3).floor() % 60.0),
        "DATEVALUE" | "TIMEVALUE" => a.text(0).and_then(|text| {
            let (day, time) = moment(&text).ok_or(ErrorKind::Value)?;
            Ok(if name == "DATEVALUE" { day } else { time })
        }),
        "WEEKNUM" => (|| {
            let (day, kind) = (day(a, 0)?, a.num_or(1, 1.0)?);
            let week = match kind as i64 {
                1 | 17 => week(day, 0),
                2 | 11 => week(day, 1),
                kind @ 12..=16 => week(day, kind - 10),
                21 => iso_week(day),
                _ => None,
            };
            week.ok_or(ErrorKind::Num)
        })(),
        "ISOWEEKNUM" => day(a, 0).and_then(|day| iso_week(day).ok_or(ErrorKind::Num)),
        "WORKDAY" => (|| {
            let (mut at, off) = (day(a, 0)?, holidays(a)?);
            let count = a.num(1)?.trunc();
            // Whole weeks first, unless holidays make them uneven.
            let weeks = match off.is_empty() {
                true => (count.abs() / 5.0 - 1.0).floor().max(0.0),
                false => 0.0,
            };
            at += weeks * 7.0 * count.signum();
            let mut left = count.abs() - weeks * 5.0;
            while left > 0.0 {
                at += count.signum();
                civil(at).ok_or(ErrorKind::Num)?;
                left -= f64::from(u8::from(works(at, &off)));
            }
            Ok(at)
        })(),
        "NETWORKDAYS" => (|| {
            let (from, to) = (day(a, 0)?, day(a, 1)?);
            let (first, last) = (from.min(to), from.max(to));
            let days = last - first + 1.0;
            let weeks = (days / 7.0).floor();
            let rest = (0..(days - weeks * 7.0) as i64).map(|i| first + i as f64);
            let rest = rest.filter(|day| works(*day, &[])).count() as f64;
            let off = holidays(a)?
                .into_iter()
                .filter(|day| (first..=last).contains(day));
            let off = off.filter(|day| works(*day, &[])).count() as f64;
            Ok((weeks * 5.0 + rest - off) * if from > to { -1.0 } else { 1.0 })
        })(),
        "DATEDIF" => (|| {
            let (from, to) = (day(a, 0)?, day(a, 1)?);
            let unit = a.text(2)?.to_ascii_uppercase();
            let found = (from <= to).then(|| difference(from, to, &unit)).flatten();
            found.ok_or(ErrorKind::Num)
        })(),
        "YEARFRAC" => (|| {
            let (from, to) = (day(a, 0)?, day(a, 1)?);
            let basis = a.num_or(2, 0.0)?.trunc();
            share_of_year(from.min(to), from.max(to), basis).ok_or(ErrorKind::Num)
        })(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use crate::engine::{Calc, Pos, Sheet};

    /// What a formula comes to with 24 and 25 December 2026 in A1:A2.
    fn shown(formula: &str) -> String {
        let mut s = Sheet::default();
        s.enter(Pos::new(0, 0), "2026-12-24");
        s.enter(Pos::new(0, 1), "2026-12-25");
        s.enter(Pos::new(3, 0), formula);
        let mut calc = Calc::default();
        calc.run(&s, 46_000.0);
        calc.display(&s, Pos::new(3, 0))
    }

    fn check(cases: &[(&str, &str)]) {
        for (formula, expected) in cases {
            assert_eq!(
                shown(&format!("=ROUND({formula},6)")),
                *expected,
                "{formula}"
            );
        }
    }

    #[test]
    fn times_and_weeks_follow_google_sheets() {
        check(&[
            ("TIME(14,30,0)", "2:30 PM"),
            ("N(TIME(25,0,0))", "0.041667"),
            ("SECOND(TIME(1,2,33))", "33"),
            ("SECOND(\"20:49:59\")", "59"),
            ("HOUR(\"2026-12-21 9:30 PM\")", "21"),
            ("MINUTE(\"9:07\")", "7"),
            ("MINUTE(\"noon\")", "#VALUE!"),
            ("N(TIMEVALUE(\"11:59:59.50 PM\"))", "0.999994"),
            ("TIMEVALUE(\"11:59.5\")", "#VALUE!"),
            ("DATEVALUE(REPT(\"x \",16000))", "#VALUE!"),
            ("DATEVALUE(\"2026-12-21 9:30 PM\")", "Dec 21, 2026"),
            ("N(TIMEVALUE(\"2026-12-21 9:30 PM\"))", "0.895833"),
            ("N(TIMEVALUE(\"12:00 AM\"))", "0"),
            ("TIMEVALUE(\"13:00 PM\")", "#VALUE!"),
            ("WEEKNUM(DATE(2026,12,21))", "52"),
            ("WEEKNUM(DATE(2027,1,3))", "2"),
            ("WEEKNUM(DATE(2027,1,3),2)", "1"),
            ("ISOWEEKNUM(DATE(2027,1,3))", "53"),
            ("WEEKNUM(DATE(2027,1,3),21)", "53"),
            ("WEEKNUM(DATE(2027,1,3),5)", "#NUM!"),
        ]);
    }

    #[test]
    fn working_days_leave_out_weekends_and_holidays() {
        check(&[
            // 21 December 2026 is a Monday.
            ("WORKDAY(DATE(2026,12,21),1)", "Dec 22, 2026"),
            ("WORKDAY(DATE(2026,12,21),5)", "Dec 28, 2026"),
            ("WORKDAY(DATE(2026,12,21),-1)", "Dec 18, 2026"),
            ("WORKDAY(DATE(2026,12,21),3,A1:A2)", "Dec 28, 2026"),
            ("WORKDAY(DATE(2026,12,19),0)", "Dec 19, 2026"),
            ("WORKDAY(DATE(2026,12,19),-1)", "Dec 18, 2026"),
            ("WORKDAY(DATE(2026,12,21),1000)", "Oct 21, 2030"),
            ("WORKDAY(DATE(2026,12,19),1001)", "Oct 21, 2030"),
            ("WORKDAY(DATE(2026,12,20),-13)", "Dec 2, 2026"),
            ("NETWORKDAYS(DATE(2026,12,21),DATE(2026,12,31))", "9"),
            ("NETWORKDAYS(DATE(2026,12,21),DATE(2026,12,31),A1:A2)", "7"),
            ("NETWORKDAYS(DATE(2026,12,31),DATE(2026,12,21),A1)", "-8"),
        ]);
    }

    #[test]
    fn time_between_dates_counts_like_google_sheets() {
        let from_to = "DATE(2024,1,31),DATE(2026,3,1)";
        check(&[
            (&format!("DATEDIF({from_to},\"D\")"), "760"),
            (&format!("DATEDIF({from_to},\"m\")"), "25"),
            (&format!("DATEDIF({from_to},\"Y\")"), "2"),
            (&format!("DATEDIF({from_to},\"YM\")"), "1"),
            (&format!("DATEDIF({from_to},\"YD\")"), "29"),
            ("DATEDIF(DATE(2026,1,20),DATE(2026,3,5),\"MD\")", "13"),
            ("DATEDIF(DATE(2026,1,31),DATE(2026,3,1),\"MD\")", "1"),
            ("DATEDIF(DATE(2026,1,5),DATE(2026,3,5),\"MD\")", "0"),
            ("DATEDIF(DATE(2026,3,1),DATE(2026,1,1),\"D\")", "#NUM!"),
            ("DATEDIF(DATE(2026,1,1),DATE(2026,3,1),\"W\")", "#NUM!"),
            ("YEARFRAC(DATE(2026,1,1),DATE(2026,7,1))", "0.5"),
            ("YEARFRAC(DATE(2026,1,31),DATE(2026,3,31))", "0.166667"),
            ("YEARFRAC(DATE(2026,1,1),DATE(2026,7,1),1)", "0.49589"),
            ("YEARFRAC(DATE(2024,1,1),DATE(2024,7,1),1)", "0.497268"),
            ("YEARFRAC(DATE(2026,1,1),DATE(2026,7,1),2)", "0.502778"),
            ("YEARFRAC(DATE(2026,7,1),DATE(2026,1,1),3)", "0.49589"),
            ("YEARFRAC(DATE(2026,1,31),DATE(2026,3,31),4)", "0.166667"),
            ("YEARFRAC(DATE(2026,1,1),DATE(2026,7,1),9)", "#NUM!"),
        ]);
    }
}
