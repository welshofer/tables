//! Where a value axis begins and ends, and round numbers for its lines.

/// How many intervals an axis has.
#[derive(Clone, Copy)]
pub(super) enum Count {
    /// As many as fit well.
    About(usize),
    /// As someone chose.
    Exactly(usize),
}

/// What makes a step round.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Measure {
    Plain,
    /// Things that are counted: never halves of them.
    Whole,
    /// Days, in which hours and minutes are round.
    Time,
}

pub(super) struct Axis {
    pub(super) low: f64,
    pub(super) high: f64,
    pub(super) ticks: Vec<f64>,
}

const DAY: f64 = 86_400.0;
/// The first digits of a step, each with what speaks against it.
const PARTS: [(f64, f64); 8] = [
    (1.0, 0.0),
    (2.0, 0.0),
    (5.0, 0.0),
    (2.5, 0.02),
    (4.0, 0.05),
    (3.0, 0.05),
    (6.0, 0.08),
    (8.0, 0.1),
];
const SECONDS: [f64; 19] = [
    1.0, 2.0, 5.0, 10.0, 15.0, 20.0, 30.0, 60.0, 120.0, 300.0, 600.0, 900.0, 1200.0, 1800.0,
    3600.0, 7200.0, 10_800.0, 21_600.0, 43_200.0,
];

/// `part` times a power of ten, in seconds or not. Kept apart, because three times 0.1 isn't 0.3.
#[derive(Clone, Copy)]
struct Step {
    part: f64,
    power: i32,
    dislike: f64,
    seconds: bool,
}

impl Step {
    fn times(self, k: f64) -> f64 {
        let n = k * self.part;
        let n = match self.power {
            power if power < 0 => n / 10_f64.powi(-power),
            power => n * 10_f64.powi(power),
        };
        if self.seconds { n / DAY } else { n }
    }

    /// Those around `raw`, the smaller ones of each power first.
    fn near(raw: f64, measure: Measure, chosen: bool) -> Vec<Self> {
        let seconds = measure == Measure::Time && raw < 1.0;
        if seconds {
            let times = SECONDS.iter().chain([DAY].iter());
            return times
                .map(|&part| Self {
                    part,
                    power: 0,
                    dislike: 0.0,
                    seconds,
                })
                .collect();
        }
        let power = raw.log10().floor() as i32;
        let finer = [(1.25, 0.0), (1.5, 0.0)];
        let finer = if chosen { &finer[..] } else { &[] };
        (power - 1..=power + 1)
            .flat_map(|power| {
                PARTS.iter().chain(finer).map(move |&(part, dislike)| Self {
                    part,
                    power,
                    dislike,
                    seconds,
                })
            })
            .filter(|step| measure == Measure::Plain || step.times(1.0).fract() == 0.0)
            .collect()
    }
}

/// Where a logarithmic axis for values from `low` to `high` begins and ends, if someone typed an end
/// on the wrong side of all of them, ten times as far.
pub(super) fn positive(low: f64, high: f64, bounds: [Option<f64>; 2]) -> (f64, f64) {
    match bounds.map(|n| n.filter(|n| *n > 0.0)) {
        [Some(from), None] => (from, if high > from { high } else { from * 10.0 }),
        [None, Some(to)] => (if low < to { low } else { to / 10.0 }, to),
        [from, to] => (from.unwrap_or(low), to.unwrap_or(high)),
    }
}

/// How far `n` is on the way from `low` to `high` where equal ratios take equal room.
pub(super) fn part(n: f64, low: f64, high: f64) -> f64 {
    if n > 0.0 {
        (n.ln() - low.ln()) / (high.ln() - low.ln())
    } else {
        0.0
    }
}

/// Round numbers from below `low` to above `high`: 1, 2 and 5 times the powers of ten, or only
/// every so many of the powers.
fn marks(low: f64, high: f64, every: Option<i32>) -> Vec<f64> {
    let power = |n: f64| n.log10().floor() as i32;
    let every_power = every.unwrap_or(1);
    let first = (power(low) - every_power).div_euclid(every_power) * every_power;
    let parts: &[f64] = if every.is_some() {
        &[1.0]
    } else {
        &[1.0, 2.0, 5.0]
    };
    (first..=power(high) + every_power)
        .step_by(every_power as usize)
        .flat_map(|power| {
            parts.iter().map(move |&part| {
                let (dislike, seconds) = (0.0, false);
                Step {
                    part,
                    power,
                    dislike,
                    seconds,
                }
                .times(1.0)
            })
        })
        .filter(|n| *n > 0.0 && n.is_finite())
        .collect()
}

/// Up to the next whole number, unless this is one but for its last digits.
fn up(n: f64) -> f64 {
    let whole = n.round();
    if (n - whole).abs() <= whole.abs().max(1.0) * 1e-9 {
        whole
    } else {
        n.ceil()
    }
}

/// Few digits read well.
fn digits(n: f64) -> usize {
    format!("{n:.11e}")
        .split('e')
        .next()
        .unwrap_or_default()
        .trim_end_matches('0')
        .chars()
        .filter(char::is_ascii_digit)
        .count()
}

impl Axis {
    fn even(low: f64, high: f64, count: usize) -> Self {
        let ticks = (0..=count).map(|k| {
            let part = k as f64 / count as f64;
            low * (1.0 - part) + high * part
        });
        Self {
            low,
            high,
            ticks: ticks.collect(),
        }
    }

    /// The axis for positive values on which each power of ten takes the same room. With `room`,
    /// the lowest value isn't at its very beginning, so that its column can be seen.
    pub(super) fn logarithmic(
        low: f64,
        high: f64,
        typed: [bool; 2],
        about: usize,
        room: bool,
    ) -> Option<Self> {
        if !(low >= f64::MIN_POSITIVE && low <= high && high.is_finite()) {
            return None;
        }
        let powers = (high.log10() - low.log10()).max(1.0);
        let every = (powers * 1.6 > about as f64)
            .then(|| (powers / (2.0 * about as f64)).ceil().max(1.0) as i32);
        let marks = marks(low, high, every);
        let near = |a: f64, b: f64| (a / b - 1.0).abs() < 1e-9;
        let below = |n: &&f64| **n < low && !near(**n, low) || !room && near(**n, low);
        let from = match typed[0] {
            true => low,
            false => marks.iter().rfind(below).copied().unwrap_or(low),
        };
        let above = |n: &&f64| (**n > high || near(**n, high)) && **n > from && !near(**n, from);
        let to = match typed[1] {
            true => high,
            false => marks.iter().find(above).copied().unwrap_or(high),
        };
        if from >= to {
            return None;
        }
        // A typed end is always labeled, and round numbers where they don't touch it.
        let close = (to / from).powf(0.4 / about as f64);
        let mut ticks = vec![from];
        ticks.extend(marks.iter().copied().filter(|&n| {
            n > from * if typed[0] { close } else { 1.0 + 1e-9 }
                && n < to / if typed[1] { close } else { 1.0 + 1e-9 }
        }));
        ticks.push(to);
        Some(Self {
            low: from,
            high: to,
            ticks,
        })
    }

    /// The axis for values from `low` to `high`, where someone may have typed either end. None if
    /// they can't be divided, as with sums past the largest number there is.
    pub(super) fn new(
        low: f64,
        high: f64,
        typed: [bool; 2],
        count: Count,
        measure: Measure,
    ) -> Option<Self> {
        let (about, chosen) = match count {
            Count::About(n) => (n, false),
            Count::Exactly(n) => (n, true),
        };
        let raw = (high - low) / about as f64;
        if !raw.is_finite() || raw < 1e-290 || raw <= low.abs().max(high.abs()) * 1e-13 {
            return None;
        }
        // Both ends are labeled, with as few digits between them as the room allows.
        if typed == [true; 2] {
            let counts = if chosen {
                about..=about
            } else {
                about.saturating_sub(1).max(2)..=about + 1
            };
            let unit = if measure == Measure::Time { DAY } else { 1.0 };
            let best = counts.min_by_key(|&n| {
                let step = (high - low) * unit / n as f64;
                (digits(step), n.abs_diff(about))
            })?;
            return Some(Self::even(low, high, best));
        }
        let most = if chosen {
            about
        } else {
            about + usize::from(about > 2)
        } as f64;
        let fits = Step::near(raw, measure, chosen)
            .into_iter()
            .filter_map(|step| {
                let one = step.times(1.0);
                let (first, last, low, high) = match typed {
                    [true, _] => {
                        let n = up((high - low) / one).max(1.0);
                        (0.0, n, low, low + step.times(n))
                    }
                    [_, true] => {
                        let n = up((high - low) / one).max(1.0);
                        (-n, 0.0, high - step.times(n), high)
                    }
                    _ => {
                        let (first, last) = (-up(-low / one), up(high / one));
                        // The shorter side of zero ends with its values if they are close to it.
                        let short = |n: f64, end: f64| (n - end.abs() / one) > 0.5;
                        if chosen {
                            (first, last, step.times(first), step.times(last))
                        } else if low < 0.0 && high >= -low && short(-first, low) {
                            (first + 1.0, last, low, step.times(last))
                        } else if high > 0.0 && -low > high && short(last, high) {
                            (first, last - 1.0, step.times(first), high)
                        } else {
                            (first, last, step.times(first), step.times(last))
                        }
                    }
                };
                (last - first <= most).then_some((step, first, last, low, high))
            });
        let anchor = if typed[0] { low } else { high };
        let cost = |&(step, first, last, from, to): &(Step, f64, f64, f64, f64)| {
            if chosen {
                return step.times(1.0);
            }
            let unused = 1.0 - (high - low) / (to - from);
            let count = ((last - first) - about as f64).abs();
            // From an end that someone typed, lines at zero and other round numbers are better.
            let n = anchor / step.times(1.0);
            let odd = match typed {
                [false, false] => 0.0,
                _ if (n - n.round()).abs() <= 1e-9 * n.abs().max(1.0) => 0.0,
                _ => 0.05 + 0.03 * digits(anchor + step.times(1.0)) as f64,
            };
            unused + step.dislike + 0.03 * count + odd
        };
        let (step, first, mut last, low, mut high) =
            fits.min_by(|a, b| cost(a).total_cmp(&cost(b)))?;
        let mut from = low;
        let mut first = first;
        // As many as someone chose, on the side that has more to show.
        while chosen && last - first < about as f64 {
            if typed[1] || (typed == [false; 2] && -low > high) {
                first -= 1.0;
                from = if typed[1] {
                    high + step.times(first)
                } else {
                    step.times(first)
                };
            } else {
                last += 1.0;
                high = if typed[0] {
                    low + step.times(last)
                } else {
                    step.times(last)
                };
            }
        }
        let base = match typed {
            [true, _] => low,
            [_, true] => high,
            _ => 0.0,
        };
        let count = (last - first) as usize;
        let ticks: Vec<_> = (0..=count)
            .map(|k| base + step.times(first + k as f64))
            .collect();
        ticks.iter().all(|n| n.is_finite()).then_some(Self {
            low: from,
            high,
            ticks,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn axis(low: f64, high: f64, typed: [bool; 2], count: Count, measure: Measure) -> Vec<f64> {
        let axis = Axis::new(low, high, typed, count, measure).unwrap();
        assert!(axis.low <= low && axis.high >= high, "{low} to {high}");
        axis.ticks
    }

    #[test]
    fn automatic_axes_have_round_steps_and_show_every_value() {
        let auto = |low, high, n| axis(low, high, [false; 2], Count::About(n), Measure::Plain);
        assert_eq!(auto(0.0, 12_000.0, 4), [0.0, 3e3, 6e3, 9e3, 12e3]);
        assert_eq!(auto(0.0, 4_800.0, 4), [0.0, 1e3, 2e3, 3e3, 4e3, 5e3]);
        assert_eq!(auto(0.0, 0.3, 3), [0.0, 0.1, 0.2, 0.3]);
        assert_eq!(auto(0.0, 1.17e9, 4), [0.0, 3e8, 6e8, 9e8, 1.2e9]);
        assert_eq!(auto(-95.0, 100.0, 4), [-100.0, -50.0, 0.0, 50.0, 100.0]);
        // A small loss beside large profits doesn't take a whole step.
        assert_eq!(auto(-300.0, 12_000.0, 4), [0.0, 3e3, 6e3, 9e3, 12e3]);
        assert_eq!(auto(-164.0, 19.0, 4), [-200.0, -150.0, -100.0, -50.0, 0.0]);
        for n in 1..2_000 {
            let high = f64::from(n) * 0.37;
            for count in [2, 4, 7, 16] {
                let ticks = auto(0.0, high, count);
                assert!((2..=count + 2).contains(&ticks.len()), "{high} in {count}");
                assert!(ticks.iter().all(|&n| digits(n) <= 3), "{ticks:?}");
            }
        }
    }

    #[test]
    fn counted_things_and_times_have_steps_of_their_own() {
        let count = |high| axis(0.0, high, [false; 2], Count::About(4), Measure::Whole);
        assert_eq!(count(3.0), [0.0, 1.0, 2.0, 3.0]);
        assert_eq!(count(1.0), [0.0, 1.0]);
        let hours = |high: f64| {
            let ticks = axis(0.0, high / 24.0, [false; 2], Count::About(4), Measure::Time);
            ticks
                .iter()
                .map(|n| (n * 24.0 * 60.0).round())
                .collect::<Vec<_>>()
        };
        assert_eq!(hours(1.9), [0.0, 30.0, 60.0, 90.0, 120.0]);
        assert_eq!(hours(11.0), [0.0, 180.0, 360.0, 540.0, 720.0]);
    }

    #[test]
    fn logarithmic_axes_have_a_line_for_each_power_or_for_1_2_and_5() {
        let log =
            |low, high, typed, room| Axis::logarithmic(low, high, typed, 4, room).unwrap().ticks;
        let auto = [false; 2];
        assert_eq!(
            log(3.0, 80_000.0, auto, false),
            [1.0, 10.0, 100.0, 1e3, 1e4, 1e5]
        );
        assert_eq!(log(20.0, 80.0, auto, false), [20.0, 50.0, 100.0]);
        // The column for 1 needs room of its own.
        assert_eq!(
            log(1.0, 100.0, auto, false),
            [1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0]
        );
        assert_eq!(
            log(1.0, 1_000.0, auto, true),
            [0.1, 1.0, 10.0, 100.0, 1_000.0]
        );
        assert_eq!(log(0.5, 0.5, auto, false), [0.5, 1.0]);
        assert_eq!(log(1.0, 1e40, auto, false).len(), 9);
        let typed = log(3.0, 700.0, [true; 2], false);
        assert_eq!(typed, [3.0, 10.0, 20.0, 50.0, 100.0, 200.0, 700.0]);
        assert!(Axis::logarithmic(0.0, 5.0, auto, 4, false).is_none());
        for part in [0.0, 0.25, 1.0] {
            let n = 10_f64.powf(1.0 + 4.0 * part);
            assert!((super::part(n, 10.0, 1e5) - part).abs() < 1e-12);
        }
        for (low, high) in [(1e-300, 1e300), (3e-7, 0.2), (1.0, f64::MAX), (7.0, 7.1)] {
            let ticks = log(low, high, auto, true);
            assert!(
                (2..=12).contains(&ticks.len()),
                "{low} to {high}: {ticks:?}"
            );
            assert!(ticks[0] <= low && ticks[ticks.len() - 1] >= high);
        }
    }

    #[test]
    fn chosen_counts_and_typed_ends_are_kept() {
        let exactly = |low, high, n| axis(low, high, [false; 2], Count::Exactly(n), Measure::Plain);
        assert_eq!(exactly(0.0, 12_000.0, 5).last(), Some(&12_500.0));
        assert_eq!(exactly(-200.0, 400.0, 6).first(), Some(&-200.0));
        for n in 2..=16 {
            assert_eq!(exactly(-0.7, 12_345.6, n).len(), n + 1);
            assert_eq!(exactly(-9_876.0, 1.5, n).len(), n + 1);
        }
        let typed = |low, high, typed, n| axis(low, high, typed, Count::About(n), Measure::Plain);
        assert_eq!(
            typed(0.0, 12_300.0, [true; 2], 4),
            [0.0, 4_100.0, 8_200.0, 12_300.0]
        );
        assert_eq!(
            typed(98.0, 102.0, [true, false], 4),
            [98.0, 99.0, 100.0, 101.0, 102.0]
        );
        assert_eq!(typed(-10.0, 87.0, [true, false], 4)[1..3], [10.0, 30.0]);
        assert_eq!(typed(0.0, 50.0, [false, true], 5).last(), Some(&50.0));
        assert!(
            Axis::new(
                0.0,
                f64::INFINITY,
                [false; 2],
                Count::About(4),
                Measure::Plain
            )
            .is_none()
        );
    }
}
