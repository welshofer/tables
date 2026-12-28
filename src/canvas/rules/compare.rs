//! Numeric comparisons are prepared once, without formatting each value.

use super::{Test, number, passes};
use crate::engine::Value;

pub(in crate::canvas) struct Comparison<'a> {
    test: Test,
    values: &'a [String],
    numbers: [Option<f64>; 2],
    dates: Option<(f64, f64)>,
}

impl<'a> Comparison<'a> {
    pub(in crate::canvas) fn new(test: Test, values: &'a [String]) -> Self {
        Self {
            test,
            values,
            numbers: [0, 1].map(|i| values.get(i).and_then(|s| number(s))),
            dates: test
                .relative()
                .then(|| super::dates::bounds(test, values, super::dates::now()))
                .flatten(),
        }
    }

    pub(in crate::canvas) fn needs_text(&self) -> bool {
        match self.test {
            Test::Today
            | Test::ThisWeek
            | Test::ThisMonth
            | Test::ThisYear
            | Test::LastDays
            | Test::More
            | Test::AtLeast
            | Test::Less
            | Test::AtMost
            | Test::Between
            | Test::Outside => false,
            Test::Is | Test::IsNot => self.numbers[0].is_none(),
            _ => true,
        }
    }

    pub(in crate::canvas) fn passes(&self, value: &Value, shown: &str) -> bool {
        if self.test.relative() {
            return matches!((value, self.dates), (Value::Num(n), Some((start, end))) if *n >= start && *n < end);
        }
        let n = match value {
            Value::Num(n) => Some(*n),
            _ => None,
        };
        let pair = n.zip(self.numbers[0]);
        let between = pair
            .zip(self.numbers[1])
            .map(|((n, a), b)| (a.min(b)..=a.max(b)).contains(&n));
        match self.test {
            Test::More => pair.is_some_and(|(n, a)| n > a),
            Test::AtLeast => pair.is_some_and(|(n, a)| n >= a),
            Test::Less => pair.is_some_and(|(n, a)| n < a),
            Test::AtMost => pair.is_some_and(|(n, a)| n <= a),
            Test::Between => between == Some(true),
            Test::Outside => between == Some(false),
            Test::Is | Test::IsNot if self.numbers[0].is_some() => {
                pair.map(|(n, a)| Value::Num(n).compare(&Value::Num(a)).is_eq())
                    == Some(self.test == Test::Is)
            }
            _ => passes(self.test, self.values, value, shown),
        }
    }
}
