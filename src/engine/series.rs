//! What comes next when someone fills more cells, worked out from the ones they chose: numbers,
//! dates, days, months, quarters, letters, and names with a number in them.

use super::date;
use super::refs::col_name;
use super::sheet::{Cell, hours_only};
use super::value::{self, Format, Value};

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
/// Other ways to shorten a name.
const SHORTER: [(&str, &str); 4] = [
    ("Sept", "Sep"),
    ("Tues", "Tue"),
    ("Thur", "Thu"),
    ("Thurs", "Thu"),
];
/// What can be a year rather than any other number.
const YEARS: std::ops::Range<i64> = 1900..2200;

pub(super) enum Series {
    Numbers {
        start: f64,
        step: f64,
    },
    /// The same day of some months, or the last one where a month is too short for it. Months
    /// are counted from the year 0 on.
    Months {
        start: i64,
        step: i64,
        day: i64,
        time: f64,
    },
    Names {
        form: Form,
        start: i64,
        step: i64,
    },
    /// After Z they go on as the names of columns do.
    Letters {
        small: bool,
        start: i64,
        step: i64,
    },
    /// Texts and the numbers between them.
    Numbered {
        texts: Vec<String>,
        numbers: Vec<Counter>,
    },
}

/// Names that begin again after the last one.
#[derive(Clone, Copy, PartialEq)]
enum List {
    Months,
    Days,
    Quarters,
    /// 01 to 12, which are only months together with a year.
    Numerals,
}

#[derive(Clone, Copy, PartialEq)]
enum Case {
    Title,
    Upper,
    Lower,
}

/// How a name is written, with what is between it and its year, and whether that comes first.
#[derive(Clone, PartialEq)]
pub(super) struct Form {
    list: List,
    short: bool,
    case: Case,
    year: Option<(String, bool)>,
}

pub(super) struct Counter {
    start: i64,
    step: i64,
    /// Filled up with zeros to so many digits.
    width: usize,
    /// As in 1st, 2nd, 3rd.
    nth: bool,
    /// The year after the number before it, as in 2025/26.
    follows: bool,
}

/// The step between numbers that are evenly spaced.
fn even(numbers: &[i64]) -> Option<i64> {
    let step = numbers.get(1)? - numbers[0];
    numbers
        .windows(2)
        .all(|w| w[1] - w[0] == step)
        .then_some(step)
}

/// One name goes on with the next.
fn step(numbers: &[i64]) -> Option<i64> {
    match numbers {
        [_] => Some(1),
        _ => even(numbers),
    }
}

impl Series {
    pub(super) fn detect(cells: &[Cell]) -> Option<Self> {
        if cells.is_empty() || cells.iter().any(Cell::is_formula) {
            return None;
        }
        // What looks like a number in a cell for text isn't one.
        let text = cells.iter().any(|c| c.style.format == Format::Text);
        if !text && let Some(found) = Self::numbers(cells) {
            return found;
        }
        let texts: Vec<&str> = cells.iter().map(|c| &*c.input).collect();
        Self::names(&texts)
            .or_else(|| Self::letters(&texts))
            .or_else(|| Self::numbered(&texts))
    }

    /// If these are all numbers, dates or times, how they go on.
    fn numbers(cells: &[Cell]) -> Option<Option<Self>> {
        let (mut numbers, mut dates) = (vec![], vec![]);
        for cell in cells {
            let (Value::Num(n), typed) = value::parse_literal(&cell.input) else {
                return None;
            };
            numbers.push(n);
            // What shows is what counts, also if it is less than what was typed.
            let mut formats = [cell.style.format, typed].into_iter();
            dates.push(formats.find(|format| format.kind() == Format::Date));
        }
        let start = numbers[0];
        let dates: Option<Vec<Format>> = dates.into_iter().collect();
        Some(match (&numbers[..], dates) {
            // One number repeats. One date goes on by the smallest part of it that shows.
            ([_], None) => None,
            ([_], Some(dates)) => match dates[0] {
                Format::Custom(own) => date::months_apart(own.text()),
                _ => None,
            }
            .and_then(|months| Self::months(&numbers, Some(months)))
            .or(Some(Self::Numbers {
                start,
                step: if hours_only(dates[0]) {
                    1.0 / 24.0
                } else {
                    1.0
                },
            })),
            (_, dates) => {
                let days = dates.is_some_and(|dates| !dates.into_iter().any(hours_only));
                let months = days.then(|| Self::months(&numbers, None)).flatten();
                months.or_else(|| {
                    let step = numbers[1] - start;
                    let even = numbers
                        .windows(2)
                        .all(|w| (w[1] - w[0] - step).abs() < 1e-9 * step.abs().max(1.0));
                    even.then_some(Self::Numbers { start, step })
                })
            }
        })
    }

    fn months(serials: &[f64], alone: Option<i64>) -> Option<Self> {
        let dates = serials.iter().map(|n| date::civil(*n));
        let dates: Vec<_> = dates.collect::<Option<_>>()?;
        let months: Vec<i64> = dates.iter().map(|(y, m, _)| y * 12 + m - 1).collect();
        let step = alone.or_else(|| even(&months)).filter(|step| *step != 0)?;
        let day = dates.iter().map(|date| date.2).max()?;
        let time = serials[0] - serials[0].floor();
        let fits = |(&(y, m, d), n): (&(i64, i64, i64), &f64)| {
            d == day.min(date::days_in_month(y, m)) && (n - n.floor() - time).abs() < 1e-9
        };
        dates.iter().zip(serials).all(fits).then_some(Self::Months {
            start: months[0],
            step,
            day,
            time,
        })
    }

    fn names(texts: &[&str]) -> Option<Self> {
        let lists = [List::Months, List::Days, List::Quarters, List::Numerals];
        let ways = lists
            .into_iter()
            .flat_map(|list| [(list, false), (list, true)]);
        ways.into_iter().find_map(|(list, short)| {
            let names = texts.iter().map(|text| Form::read(list, short, text));
            let names: Vec<(Form, i64)> = names.collect::<Option<_>>()?;
            let form = names[0].0.clone();
            let mut at: Vec<i64> = names.iter().map(|name| name.1).collect();
            if form.year.is_none() {
                // Without a year, December is right before January.
                for i in 1..at.len() {
                    at[i] = at[i - 1] + (at[i] - at[i - 1]).rem_euclid(list.count());
                }
            }
            let start = at[0];
            let step = step(&at)?;
            let same = names.iter().all(|name| name.0 == form);
            same.then_some(Self::Names { form, start, step })
        })
    }

    fn letters(texts: &[&str]) -> Option<Self> {
        let small = texts[0].starts_with(|c: char| c.is_ascii_lowercase());
        let first = if small { b'a' } else { b'A' };
        let at = texts.iter().map(|text| match text.as_bytes() {
            [letter] => letter.checked_sub(first).filter(|n| *n < 26).map(i64::from),
            _ => None,
        });
        let at: Vec<i64> = at.collect::<Option<_>>()?;
        // Y and N are no alphabet, and one letter alone can be a mark.
        let step = even(&at).filter(|step| step.abs() == 1 || at.len() > 2 && *step != 0)?;
        let start = at[0];
        Some(Self::Letters { small, start, step })
    }

    fn numbered(texts: &[&str]) -> Option<Self> {
        let all: Vec<Pieces> = texts.iter().map(|text| Pieces::of(text)).collect();
        let first = &all[0];
        let count = first.numbers.len();
        let nth = |pieces: &Pieces| pieces.numbers.iter().map(|n| n.nth).collect::<Vec<_>>();
        if count == 0
            || all
                .iter()
                .any(|p| p.texts != first.texts || nth(p) != nth(first))
        {
            return None;
        }
        let season = all.iter().all(Pieces::is_season);
        let mut steps = vec![0; count];
        if let [_] = texts {
            let ends = first.texts[count].is_empty();
            // A year stays while there is something else to count, as in 001/2026.
            let year = ends && count > 1 && first.numbers[count - 1].is_year();
            let alone = first.texts.iter().all(String::is_empty) && !first.numbers[0].nth;
            let counts = match count {
                _ if alone => None,
                _ if season || year => Some(count - 2),
                _ if ends => Some(count - 1),
                1 if first.numbers[0].nth => Some(0),
                _ => None,
            };
            steps[counts?] = 1;
        } else {
            for (i, step) in steps.iter_mut().enumerate() {
                if season && i + 1 == count {
                    continue;
                }
                let at: Vec<i64> = all.iter().map(|p| p.numbers[i].value).collect();
                *step = even(&at)?;
            }
            // Times and versions that go over to the next one aren't that simple.
            let mut moving = steps.iter().filter(|step| **step != 0);
            let step = moving.next()?;
            if moving.any(|other| other != step) {
                return None;
            }
        }
        let numbers = steps.into_iter().enumerate().map(|(i, step)| {
            let padded = all.iter().map(|p| &p.numbers[i]).filter(|n| n.padded);
            Counter {
                start: first.numbers[i].value,
                step,
                width: padded.map(|n| n.digits).max().unwrap_or(0),
                nth: first.numbers[i].nth,
                follows: season && i + 1 == count,
            }
        });
        let numbers = numbers.collect();
        let texts = all.into_iter().next()?.texts;
        Some(Self::Numbered { texts, numbers })
    }

    /// What to enter so many steps after the first cell, or before it.
    pub(super) fn at(&self, i: i64, format: Format) -> String {
        match self {
            Self::Numbers { start, step } => number(start + step * i as f64, format),
            Self::Months {
                start,
                step,
                day,
                time,
            } => {
                let month = start + step * i;
                let (y, m) = (month.div_euclid(12), month.rem_euclid(12) + 1);
                let day = day.min(&date::days_in_month(y, m)).to_owned();
                number(date::serial(y, m, day) + time, format)
            }
            Self::Names { form, start, step } => form.write(start + step * i),
            Self::Letters { small, start, step } => {
                let name = col_name((start + step * i).max(0) as u32);
                if *small { name.to_lowercase() } else { name }
            }
            Self::Numbered { texts, numbers } => {
                let (mut text, mut before) = (String::new(), 0);
                for (between, n) in texts.iter().zip(numbers) {
                    text.push_str(between);
                    let value = match n.follows {
                        // The second year is as long as it was.
                        true if n.start < 100 => (before + 1) % 100,
                        true => before + 1,
                        false => n.start.saturating_add(n.step.saturating_mul(i)).max(0),
                    };
                    let width = if n.follows && n.start < 100 {
                        2
                    } else {
                        n.width
                    };
                    text.push_str(&format!("{value:0width$}"));
                    if n.nth {
                        text.push_str(nth(value));
                    }
                    before = value;
                }
                text + &texts[numbers.len()]
            }
        }
    }
}

/// A number as it is typed for a cell of this format.
fn number(n: f64, format: Format) -> String {
    let input = value::general(n, 15);
    match format {
        // If nothing gets lost that way.
        _ if format.kind() == Format::Date => {
            let text = value::editable(&input, format);
            match value::parse_literal(&text).0 {
                Value::Num(back) if (back - n).abs() < 1e-9 => text.into_owned(),
                _ => input,
            }
        }
        Format::Percent => format!("{}%", value::general(n * 100.0, 12)),
        _ => value::general(n, 12),
    }
}

impl List {
    fn count(self) -> i64 {
        match self {
            Self::Months | Self::Numerals => 12,
            Self::Days => 7,
            Self::Quarters => 4,
        }
    }

    fn name(self, i: i64, short: bool) -> String {
        let name = match self {
            Self::Months => MONTHS[i as usize],
            Self::Days => DAYS[i as usize],
            Self::Quarters => return format!("Q{}", i + 1),
            Self::Numerals => return format!("{:02}", i + 1),
        };
        if short { &name[..3] } else { name }.into()
    }
}

/// A year at the end or the beginning of a text, what else there is, and what is between them.
fn year(text: &str) -> Option<(&str, &str, i64, bool)> {
    let read = |year: &str| {
        let digits = year.len() == 4 && year.bytes().all(|b| b.is_ascii_digit());
        digits
            .then(|| year.parse().ok())?
            .filter(|y| YEARS.contains(y))
    };
    let between = |c: char| !c.is_alphanumeric();
    let last = text.len().checked_sub(4)?;
    if let Some((rest, end)) = text.split_at_checked(last)
        && let Some(year) = read(end)
    {
        let name = rest.trim_end_matches(between);
        return (name.len() < rest.len()).then(|| (name, &rest[name.len()..], year, false));
    }
    let (start, rest) = text.split_at_checked(4)?;
    let year = read(start)?;
    let name = rest.trim_start_matches(between);
    let gap = rest.len() - name.len();
    (gap > 0).then(|| (name, &rest[..gap], year, true))
}

impl Form {
    /// A name of this list, and where it is in there. With a year, that is counted from the year
    /// 0 on.
    fn read(list: List, short: bool, text: &str) -> Option<(Self, i64)> {
        let year = year(text).filter(|_| list != List::Days);
        let name = year.map_or(text, |year| year.0);
        if list == List::Numerals && year.is_none() {
            return None;
        }
        let shorter = SHORTER.iter().find(|s| name.eq_ignore_ascii_case(s.0));
        let known = shorter.filter(|_| short).map_or(name, |s| s.1);
        let mut names = 0..list.count();
        let i = names.find(|i| known.eq_ignore_ascii_case(&list.name(*i, short)))?;
        let has = |letter: fn(&char) -> bool| name.chars().any(|c| letter(&c));
        let case = match (has(char::is_ascii_uppercase), has(char::is_ascii_lowercase)) {
            (true, false) => Case::Upper,
            (false, true) => Case::Lower,
            _ => Case::Title,
        };
        let form = Self {
            list,
            short,
            case,
            year: year.map(|(_, gap, _, first)| (gap.into(), first)),
        };
        Some((form, year.map_or(0, |year| year.2 * list.count()) + i))
    }

    fn write(&self, i: i64) -> String {
        let count = self.list.count();
        let name = self.list.name(i.rem_euclid(count), self.short);
        let name = match self.case {
            Case::Title => name,
            Case::Upper => name.to_uppercase(),
            Case::Lower => name.to_lowercase(),
        };
        let year = i.div_euclid(count);
        match &self.year {
            None => name,
            Some((gap, true)) => format!("{year}{gap}{name}"),
            Some((gap, false)) => format!("{name}{gap}{year}"),
        }
    }
}

/// The ending of 1st, 2nd, 3rd and so on.
fn nth(n: i64) -> &'static str {
    match (n % 100, n % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    }
}

struct Number {
    value: i64,
    digits: usize,
    padded: bool,
    nth: bool,
}

impl Number {
    fn is_year(&self) -> bool {
        self.digits == 4 && YEARS.contains(&self.value)
    }
}

/// A text taken apart: always one text more than there are numbers.
struct Pieces {
    texts: Vec<String>,
    numbers: Vec<Number>,
}

impl Pieces {
    fn of(text: &str) -> Self {
        let (mut texts, mut numbers) = (vec![String::new()], vec![]);
        let mut rest = text;
        while let Some(at) = rest.find(|c: char| c.is_ascii_digit()) {
            let (before, from) = rest.split_at(at);
            let digits = from.bytes().take_while(u8::is_ascii_digit).count();
            let (number, mut after) = from.split_at(digits);
            let last = texts.last_mut().unwrap();
            last.push_str(before);
            // Longer ones are no numbers to count with.
            match number.parse::<i64>() {
                Ok(value) if digits <= 15 => {
                    let ending = after.strip_prefix(nth(value));
                    let ending = ending.filter(|s| !s.starts_with(char::is_alphanumeric));
                    after = ending.unwrap_or(after);
                    numbers.push(Number {
                        value,
                        digits,
                        padded: digits > 1 && number.starts_with('0'),
                        nth: ending.is_some(),
                    });
                    texts.push(String::new());
                }
                _ => last.push_str(number),
            }
            rest = after;
        }
        texts.last_mut().unwrap().push_str(rest);
        Self { texts, numbers }
    }

    /// Whether it ends with two years in a row, as in 2025/26 or 2025–2026.
    fn is_season(&self) -> bool {
        let [.., first, second] = &self.numbers[..] else {
            return false;
        };
        let next = first.value + 1;
        let next = match second.digits {
            2 => next % 100,
            4 => next,
            _ => return false,
        };
        let [.., between, end] = &self.texts[..] else {
            return false;
        };
        first.is_year()
            && second.value == next
            && end.is_empty()
            && ["/", "-", "–"].contains(&between.as_str())
    }
}
