use super::Test;
use crate::engine::Value;

#[cfg(test)]
thread_local! {
    pub(in crate::canvas) static BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[derive(Debug, Default)]
pub(in crate::canvas) struct Population {
    numbers: Vec<f64>,
    pub(in crate::canvas) rows: std::ops::Range<u32>,
}

pub(in crate::canvas) fn count(values: &[String]) -> Option<usize> {
    values
        .first()?
        .parse()
        .ok()
        .filter(|n| (1..=200_000).contains(n))
}

impl Population {
    pub(in crate::canvas) fn size(&self) -> usize {
        self.numbers.len()
    }

    pub(in crate::canvas) fn new(
        values: impl Iterator<Item = Value>,
        rows: std::ops::Range<u32>,
    ) -> Self {
        #[cfg(test)]
        BUILDS.with(|n| n.set(n.get() + 1));
        let mut numbers: Vec<_> = values
            .filter_map(|v| match v {
                Value::Num(n) if n.is_finite() => Some(n),
                _ => None,
            })
            .collect();
        numbers.sort_by(f64::total_cmp);
        Self { numbers, rows }
    }

    pub(in crate::canvas) fn passes(
        &self,
        test: Test,
        count: Option<usize>,
        value: &Value,
    ) -> bool {
        if !matches!(value, Value::Num(n) if n.is_finite()) {
            return false;
        }
        match test {
            Test::Top | Test::Bottom => {
                let Some(count) = count else { return false };
                let count = count.min(self.numbers.len());
                if count == 0 {
                    return false;
                }
                match test {
                    Test::Top => !value
                        .compare(&Value::Num(self.numbers[self.numbers.len() - count]))
                        .is_lt(),
                    _ => !value.compare(&Value::Num(self.numbers[count - 1])).is_gt(),
                }
            }
            _ => false,
        }
    }
}
