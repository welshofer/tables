//! Relative date rules use half-open local calendar days, including timestamps.

use super::Test;
use crate::canvas::{Canvas, filters::Keep};
use crate::engine::date;
use rune::Tx;

#[cfg(test)]
thread_local! {
    static CLOCK: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
}

pub(in crate::canvas) fn now() -> f64 {
    #[cfg(test)]
    if let Some(now) = CLOCK.with(|clock| clock.get()) {
        return now;
    }
    crate::app::now_serial()
}

pub(in crate::canvas) fn days(values: &[String]) -> Option<u32> {
    values
        .first()?
        .parse()
        .ok()
        .filter(|n| (1..=36_500).contains(n))
}

pub(in crate::canvas) fn bounds(test: Test, values: &[String], now: f64) -> Option<(f64, f64)> {
    let today = now.floor();
    let (year, month, _) = date::civil(today)?;
    Some(match test {
        Test::Today => (today, today + 1.0),
        Test::ThisWeek => {
            let start = today - date::weekday(today) as f64;
            (start, start + 7.0)
        }
        Test::ThisMonth => (
            date::serial(year, month, 1),
            date::serial(year, month + 1, 1),
        ),
        Test::ThisYear => (date::serial(year, 1, 1), date::serial(year + 1, 1, 1)),
        Test::LastDays => (today - f64::from(days(values)?) + 1.0, today + 1.0),
        _ => return None,
    })
}

pub(in crate::canvas) fn poll(s: &mut Canvas, clock: f64, tx: &mut Tx) -> bool {
    let uses = s.projects.iter().any(|p| {
        p.tables.iter().any(|t| {
            t.rules.iter().any(|r| r.test.relative())
                || t.filter.as_ref().is_some_and(|f| {
                    f.columns()
                        .iter()
                        .any(|(_, keep)| matches!(keep, Keep::Rule(test, _) if test.relative()))
                })
        })
    });
    if !uses {
        return false;
    }
    let now = now();
    let today = now.floor() as i64;
    tx.wake_at(clock + ((today as f64 + 1.0 - now) * 86_400.0).clamp(0.05, 60.0));
    if s.calendar_day == today {
        return false;
    }
    if s.command_blocked() || s.is_typing() || tx.text_focused() {
        tx.wake_at(clock + 1.0);
        return false;
    }
    s.calendar_day = today;
    for project in &mut s.projects {
        project.recalculate();
    }
    tx.instant();
    true
}

#[cfg(test)]
pub(in crate::canvas) struct Clock(Option<f64>);

#[cfg(test)]
impl Clock {
    pub(in crate::canvas) fn at(now: f64) -> Self {
        Self(CLOCK.with(|clock| clock.replace(Some(now))))
    }
}

#[cfg(test)]
impl Drop for Clock {
    fn drop(&mut self) {
        CLOCK.with(|clock| clock.set(self.0));
    }
}
