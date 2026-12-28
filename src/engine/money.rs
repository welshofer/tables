//! Loans, savings, returns and depreciation. Money paid out is negative.

use super::functions::Args;
use super::value::{ErrorKind, Value, round_half_up};

type Res<T> = Result<T, ErrorKind>;

/// Payments of the same size, one each period.
#[derive(Clone, Copy)]
struct Plan {
    rate: f64,
    periods: f64,
    payment: f64,
    now: f64,
    later: f64,
    /// Paid at the start of each period, not at its end.
    early: bool,
}

impl Plan {
    fn growth(&self) -> f64 {
        (1.0 + self.rate).powf(self.periods)
    }

    /// What a payment of 1 each period comes to at the end.
    fn each(&self) -> f64 {
        let r = self.rate;
        let sum = match r.abs() < 1e-9 {
            true => self.periods * (1.0 + (self.periods - 1.0) / 2.0 * r),
            false => (self.growth() - 1.0) / r,
        };
        sum * if self.early { 1.0 + r } else { 1.0 }
    }

    fn payment(&self) -> f64 {
        -(self.now * self.growth() + self.later) / self.each()
    }

    fn later(&self) -> f64 {
        -(self.now * self.growth() + self.payment * self.each())
    }

    fn now(&self) -> f64 {
        -(self.later + self.payment * self.each()) / self.growth()
    }

    fn periods(&self) -> f64 {
        let r = self.rate;
        if r == 0.0 {
            return -(self.now + self.later) / self.payment;
        }
        let p = self.payment * if self.early { 1.0 + r } else { 1.0 };
        ((p - self.later * r) / (p + self.now * r)).ln() / (1.0 + r).ln()
    }

    /// The part of one period's payment that is interest.
    fn interest(self, period: f64) -> f64 {
        let payment = self.payment();
        let before = Self {
            periods: period - 1.0,
            payment,
            ..self
        };
        match self.early {
            true if period == 1.0 => 0.0,
            true => before.later() * self.rate / (1.0 + self.rate),
            false => before.later() * self.rate,
        }
    }
}

/// The rate near `guess` at which `value` is zero. Where the numbers get too large to add up,
/// there is none to be found.
fn solve(guess: f64, value: impl Fn(f64) -> f64) -> Res<f64> {
    // Zero can also mean that everything got too small to tell.
    let below = |rate| {
        let at = value(rate);
        (at.is_finite() && at != 0.0).then_some(at < 0.0)
    };
    let apart = |a, b| matches!((below(a), below(b)), (Some(a), Some(b)) if a != b);
    // The value goes through zero here, or touches it.
    let root = |rate: f64| {
        let near = 1e-5 * (1.0 + rate.abs());
        let [low, at, high] = [rate - near, rate, rate + near].map(|r| value(r).abs());
        apart(rate - near, rate + near) || at * 100.0 < low.min(high) && low.max(high).is_finite()
    };
    let mut rate = guess;
    for _ in 0..50 {
        let near = 1e-6 * (1.0 + rate.abs());
        let slope = (value(rate + near) - value(rate - near)) / (2.0 * near);
        let next = rate - value(rate) / slope;
        if !next.is_finite() || next <= -1.0 || next > 1e6 {
            break;
        }
        if (next - rate).abs() < 1e-11 * (1.0 + next.abs()) {
            if root(next) {
                return Ok(next);
            }
            break;
        }
        rate = next;
    }
    // Otherwise halve the first stretch where it changes its sign.
    let steps = [
        -0.999, -0.9, -0.5, -0.2, -0.05, 0.0, 0.05, 0.2, 0.5, 1.0, 3.0, 10.0, 100.0,
    ];
    let stretch = steps.windows(2).find(|s| apart(s[0], s[1]));
    let (mut lo, mut hi) = stretch.map(|s| (s[0], s[1])).ok_or(ErrorKind::Num)?;
    for _ in 0..100 {
        let mid = (lo + hi) / 2.0;
        if value(mid) == 0.0 {
            lo = mid;
            break;
        }
        *(if apart(lo, mid) { &mut hi } else { &mut lo }) = mid;
    }
    root(lo).then_some(lo).ok_or(ErrorKind::Num)
}

/// What payments on some days are worth on the first of them.
fn worth(flows: &[(f64, f64)], rate: f64) -> f64 {
    let first = flows.first().map_or(0.0, |f| f.0);
    let on = |(day, n): &(f64, f64)| n / (1.0 + rate).powf((day - first) / 365.0);
    flows.iter().map(on).sum()
}

/// Amounts and their days from two ranges, none before the first.
fn flows(a: &Args<'_, '_>, i: usize) -> Res<Vec<(f64, f64)>> {
    let mut flows = a.pairs(i, true)?;
    flows.iter_mut().for_each(|f| f.0 = f.0.floor());
    match flows.first() {
        Some(first) if flows.iter().all(|f| f.0 >= first.0) => Ok(flows),
        _ => Err(ErrorKind::Num),
    }
}

/// A return needs money that goes out and money that comes back.
fn both_ways(mut amounts: impl Iterator<Item = f64> + Clone) -> Res<()> {
    let ways = amounts.clone().any(|n| n > 0.0) && amounts.any(|n| n < 0.0);
    ways.then_some(()).ok_or(ErrorKind::Num)
}

/// Cost, salvage value, life and period of something that loses value.
fn asset(a: &Args<'_, '_>, extra: u32) -> Res<[f64; 4]> {
    let asset = [a.num(0)?, a.num(1)?, a.num(2)?, a.num(3)?];
    let [cost, salvage, life, period] = asset;
    let fits = cost >= 0.0
        && salvage >= 0.0
        && life > 0.0
        && (1.0..=life.ceil() + f64::from(extra)).contains(&period);
    (fits && life <= 1e5).then_some(asset).ok_or(ErrorKind::Num)
}

pub(super) fn call(a: &Args<'_, '_>, name: &str) -> Option<Res<Value>> {
    Some(run(a, name)?.map(Value::num))
}

fn run(a: &Args<'_, '_>, name: &str) -> Option<Res<f64>> {
    // The arguments from the `i`th on that most loan functions end with.
    let end = |i: usize| Ok((a.num_or(i, 0.0)?, a.num_or(i + 1, 0.0)? != 0.0));
    let nothing = Plan {
        rate: 0.0,
        periods: 0.0,
        payment: 0.0,
        now: 0.0,
        later: 0.0,
        early: false,
    };
    // The four that split up a loan's payments: rate, periods, present and future value.
    let loan = |periods: usize, now: usize, later: f64, early: bool| {
        let (rate, periods, now) = (a.num(0)?, a.num(periods)?, a.num(now)?);
        match rate > -1.0 && periods > 0.0 {
            true => Ok(Plan {
                rate,
                periods,
                now,
                later,
                early,
                ..nothing
            }),
            false => Err(ErrorKind::Num),
        }
    };
    Some(match name {
        "PMT" | "FV" | "PV" | "NPER" => (|| {
            let (later, early) = end(3)?;
            let (rate, second, third) = (a.num(0)?, a.num(1)?, a.num(2)?);
            let plan = Plan {
                rate,
                later,
                early,
                ..nothing
            };
            Ok(match name {
                "PMT" if second == 0.0 => return Err(ErrorKind::Num),
                "PMT" => Plan {
                    periods: second,
                    now: third,
                    ..plan
                }
                .payment(),
                "FV" => Plan {
                    periods: second,
                    payment: third,
                    now: later,
                    ..plan
                }
                .later(),
                "PV" => Plan {
                    periods: second,
                    payment: third,
                    ..plan
                }
                .now(),
                _ => Plan {
                    payment: second,
                    now: third,
                    ..plan
                }
                .periods(),
            })
        })(),
        "IPMT" | "PPMT" => (|| {
            let (later, early) = end(4)?;
            let (plan, period) = (loan(2, 3, later, early)?, a.num(1)?);
            if !(1.0..=plan.periods).contains(&period) {
                return Err(ErrorKind::Num);
            }
            let interest = plan.interest(period);
            Ok(if name == "IPMT" {
                interest
            } else {
                plan.payment() - interest
            })
        })(),
        "CUMIPMT" | "CUMPRINC" => (|| {
            let timing = a.num_or(5, 0.0)?;
            if timing != 0.0 && timing != 1.0 {
                return Err(ErrorKind::Num);
            }
            let plan = loan(1, 2, 0.0, timing == 1.0)?;
            if plan.rate <= 0.0 || plan.now <= 0.0 {
                return Err(ErrorKind::Num);
            }
            let (first, last) = (a.num(3)?.ceil(), a.num(4)?.floor());
            if first < 1.0 || last < first || last > plan.periods || last > 1e5 {
                return Err(ErrorKind::Num);
            }
            let periods = first as i64..=last as i64;
            let interest: f64 = periods.map(|period| plan.interest(period as f64)).sum();
            let paid = plan.payment() * (last - first + 1.0);
            Ok(if name == "CUMIPMT" {
                interest
            } else {
                paid - interest
            })
        })(),
        "RATE" => (|| {
            let (later, early) = end(3)?;
            let (periods, payment, now) = (a.num(0)?, a.num(1)?, a.num(2)?);
            both_ways([payment, now, later].into_iter())?;
            let plan = Plan {
                rate: 0.0,
                periods,
                payment,
                now,
                later,
                early,
            };
            solve(a.num_or(5, 0.1)?, |rate| {
                let plan = Plan { rate, ..plan };
                // From today's side the numbers stay small.
                now - plan.now()
            })
        })(),

        // Returns
        "NPV" => (|| {
            let rate = a.num(0)?;
            if rate == -1.0 {
                return Err(ErrorKind::Div0);
            }
            let flows = a.nums(1)?.into_iter().zip(1..);
            Ok(flows.map(|(n, i)| n / (1.0 + rate).powi(i)).sum())
        })(),
        "IRR" => (|| {
            let mut flows = a.first(1).nums(0)?;
            both_ways(flows.iter().copied())?;
            // Waiting before the first payment changes nothing but the size of the numbers.
            flows.drain(..flows.iter().take_while(|n| **n == 0.0).count());
            solve(a.num_or(1, 0.1)?, |rate| {
                flows
                    .iter()
                    .zip(0..)
                    .map(|(n, i)| n / (1.0 + rate).powi(i))
                    .sum()
            })
        })(),
        "XNPV" => (|| {
            let (rate, flows) = (a.num(0)?, flows(a, 1)?);
            if rate <= -1.0 {
                Err(ErrorKind::Num)
            } else {
                Ok(worth(&flows, rate))
            }
        })(),
        "XIRR" => (|| {
            let mut flows = flows(a, 0)?;
            both_ways(flows.iter().map(|f| f.1))?;
            flows.drain(..flows.iter().take_while(|f| f.1 == 0.0).count());
            solve(a.num_or(2, 0.1)?, |rate| worth(&flows, rate))
        })(),
        "EFFECT" | "NOMINAL" => (|| {
            let (rate, periods) = (a.num(0)?, a.num(1)?.trunc());
            if rate <= 0.0 || periods < 1.0 {
                return Err(ErrorKind::Num);
            }
            Ok(match name {
                "EFFECT" => (1.0 + rate / periods).powf(periods) - 1.0,
                _ => periods * ((1.0 + rate).powf(1.0 / periods) - 1.0),
            })
        })(),

        // Depreciation
        "SLN" => (|| {
            let life = a.num(2)?;
            if life == 0.0 {
                return Err(ErrorKind::Div0);
            }
            Ok((a.num(0)? - a.num(1)?) / life)
        })(),
        "SYD" => asset(a, 0).and_then(|[cost, salvage, life, period]| {
            let left = life - period + 1.0;
            (left >= 0.0)
                .then_some((cost - salvage) * left * 2.0 / (life * (life + 1.0)))
                .ok_or(ErrorKind::Num)
        }),
        "DB" => (|| {
            let months = a.num_or(4, 12.0)?.trunc();
            let [cost, salvage, life, period] = asset(a, u32::from(months < 12.0))?;
            if cost == 0.0 || !(1.0..=12.0).contains(&months) {
                return Err(ErrorKind::Num);
            }
            let rate = round_half_up(1.0 - (salvage / cost).powf(1.0 / life), 3);
            let mut now = cost * rate * months / 12.0;
            let mut lost = now;
            for current in 2..=period as i64 {
                now = (cost - lost) * rate;
                if current as f64 > life.ceil() {
                    now *= (12.0 - months) / 12.0;
                }
                lost += now;
            }
            Ok(now)
        })(),
        "DDB" => (|| {
            let ([cost, salvage, life, period], factor) = (asset(a, 0)?, a.num_or(4, 2.0)?);
            if factor <= 0.0 {
                return Err(ErrorKind::Num);
            }
            let (mut lost, mut now) = (0.0, 0.0);
            for _ in 0..period as i64 {
                let most = (cost - salvage - lost).max(0.0);
                now = ((cost - lost) * (factor / life).min(1.0)).min(most);
                lost += now;
            }
            Ok(now)
        })(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use crate::engine::{Calc, Pos, Sheet};

    fn check(cases: &[(&str, &str)]) {
        let mut s = Sheet::default();
        let flows = [
            ("-10000", "2008-01-01"),
            ("2750", "2008-03-01"),
            ("4250", "2008-10-30"),
            ("3250", "2009-02-15"),
            ("2750", "2009-04-01"),
        ];
        for (row, (amount, day)) in flows.into_iter().enumerate() {
            s.enter(Pos::new(0, row as u32), amount);
            s.enter(Pos::new(1, row as u32), day);
        }
        for (row, amount) in ["-100", "40", "40"].into_iter().enumerate() {
            s.enter(Pos::new(2, row as u32), amount);
        }
        let days = [("-100", "45000"), ("50", "'2023-09-15"), ("110", "45365")];
        for (row, (amount, day)) in days.into_iter().enumerate() {
            s.enter(Pos::new(4, row as u32), amount);
            s.enter(Pos::new(5, row as u32), day);
        }
        // Money that comes and goes after a long time, without a rate that evens it out.
        for (col, zeros) in [(6, 108), (7, 303)] {
            let rows = vec!["0"; zeros].into_iter().chain(["-100", "100", "-100"]);
            for (row, amount) in rows.enumerate() {
                s.enter(Pos::new(col, row as u32), amount);
            }
        }
        let odd = [
            (8, 1, "-100"),
            (8, 2, "110"),
            (9, 0, "=1/0"),
            (9, 1, "45000"),
            (9, 2, "45365"),
        ];
        for (col, row, input) in odd {
            s.enter(Pos::new(col, row), input);
        }
        for (formula, expected) in cases {
            s.enter(Pos::new(3, 0), &format!("=TEXT({formula},\"0.000000\")"));
            let mut calc = Calc::default();
            calc.run(&s, 46_000.0);
            assert_eq!(calc.display(&s, Pos::new(3, 0)), *expected, "{formula}");
        }
    }

    #[test]
    fn a_loan_is_split_into_interest_and_what_is_paid_back() {
        check(&[
            ("PMT(5%/12,360,200000)", "-1073.643246"),
            ("PMT(5%/12,360,200000,0,1)", "-1069.188295"),
            ("PMT(5%/12,60,20000,-5000)", "-303.901838"),
            ("FV(0,10,-100)", "1000.000000"),
            ("PV(5%/12,360,PMT(5%/12,360,200000))", "200000.000000"),
            ("IPMT(5%/12,1,360,200000)", "-833.333333"),
            ("IPMT(5%/12,2,360,200000,0,1)", "-828.878382"),
            ("IPMT(5%/12,1,360,200000,0,1)", "0.000000"),
            ("PPMT(5%/12,1,360,200000)", "-240.309913"),
            ("IPMT(5%/12,361,360,200000)", "#NUM!"),
            ("CUMIPMT(5%/12,360,200000,1,12,0)", "-9932.988261"),
            ("CUMPRINC(5%/12,360,200000,1,12,0)", "-2950.730691"),
            ("NPER(5%/12,-1500,200000)", "195.028436"),
            ("NPER(1%,-100,-1000,10000,1)", "59.673866"),
            ("NPER(0,-100,1000)", "10.000000"),
            ("RATE(360,-1073.643246,200000)*12", "0.050000"),
            ("RATE(12,-100,1200)", "0.000000"),
            ("RATE(12,100,1200)", "#NUM!"),
        ]);
    }

    #[test]
    fn returns_are_found_for_regular_and_dated_payments() {
        check(&[
            ("NPV(10%,A2:A5)", "10332.456799"),
            ("IRR(C1:C3)", "-0.136675"),
            ("IRR(C1:C3,5)", "-0.136675"),
            ("IRR(C2:C3)", "#NUM!"),
            ("XIRR(A1:A5,B1:B5)", "0.373363"),
            ("XNPV(9%,A1:A5,B1:B5)", "2086.647602"),
            // Every flow needs its day, and every day a number.
            ("XNPV(9%,A1:A5,C1:C5)", "#VALUE!"),
            ("XIRR(E1:E3,F1:F3)", "#VALUE!"),
            ("IRR(G1:G111)", "#NUM!"),
            ("IRR(H1:H306,-0.9)", "#NUM!"),
            ("XNPV(9%,I1:I3,J1:J3)", "#DIV/0!"),
            ("EFFECT(5.25%,4)", "0.053543"),
            ("NOMINAL(5.3543%,4)", "0.052500"),
        ]);
    }

    #[test]
    fn things_lose_value_in_the_usual_four_ways() {
        check(&[
            ("SLN(30000,7500,10)", "2250.000000"),
            ("SYD(30000,7500,10,1)", "4090.909091"),
            ("SYD(30000,7500,10,10)", "409.090909"),
            ("DB(1000000,100000,6,1,7)", "186083.333333"),
            ("DB(1000000,100000,6,2,7)", "259639.416667"),
            ("DB(1000000,100000,6,6,7)", "55841.756736"),
            ("DB(1000000,100000,6,7,7)", "15845.098474"),
            ("DDB(2400,300,3650,1)", "1.315068"),
            ("DDB(2400,300,10,2,1.5)", "306.000000"),
            ("DDB(2400,300,10,10)", "22.122547"),
            ("DDB(2400,300,10,11)", "#NUM!"),
        ]);
    }
}
