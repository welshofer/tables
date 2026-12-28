use super::{How, Measure, Pivot, Source, Tallies, Tally};
use crate::canvas::names;
use crate::engine::{
    Value,
    parse::{self, Expr, Op},
    value::ErrorKind,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub(super) const FIRST: u32 = u32::MAX - 100;
pub(in crate::canvas) type Calculations = BTreeMap<u32, Calculation>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(in crate::canvas) struct Calculation {
    pub(super) name: String,
    pub(super) expression: String,
    #[serde(default)]
    pub(super) bindings: BTreeMap<String, Option<usize>>,
}

pub(super) struct Calculator {
    expressions: Vec<Option<Expr>>,
    order: Vec<usize>,
}

impl Calculator {
    pub(super) fn new(cols: &[u32], calculated: &Calculations) -> Self {
        let expressions = cols
            .iter()
            .map(|col| {
                calculated.get(col).map(|c| {
                    let mut e = parse::parse(&c.expression).unwrap_or(Expr::Err(ErrorKind::Value));
                    if let Err(error) = each_name(&mut e, 0, &mut |name| {
                        *name = c
                            .bindings
                            .get(name)
                            .and_then(|n| *n)
                            .ok_or(ErrorKind::Name)?
                            .to_string();
                        Ok(())
                    }) {
                        e = Expr::Err(error);
                    }
                    e
                })
            })
            .collect();
        let order = calculated
            .keys()
            .rev()
            .filter_map(|col| cols.iter().position(|c| c == col))
            .collect();
        Self { expressions, order }
    }

    fn of(values: &[&Measure], calculated: &Calculations) -> Self {
        Self::new(
            &values.iter().map(|m| m.col).collect::<Vec<_>>(),
            calculated,
        )
    }

    pub(super) fn values(&self, base: &[Value]) -> Vec<Value> {
        let mut values = base.to_vec();
        let mut ready: Vec<_> = self.expressions.iter().map(Option::is_none).collect();
        for &n in &self.order {
            values[n] = self
                .eval(self.expressions[n].as_ref().unwrap(), &values, &ready, 0)
                .map_or_else(Value::Err, Value::num);
            ready[n] = true;
        }
        values
    }

    fn eval(
        &self,
        e: &Expr,
        base: &[Value],
        ready: &[bool],
        depth: usize,
    ) -> Result<f64, ErrorKind> {
        if depth > 128 {
            return Err(ErrorKind::Num);
        }
        let next = depth + 1;
        match e {
            Expr::Num(n) => Ok(*n),
            Expr::Name(name) | Expr::Str(name) => {
                let n = name.parse::<usize>().map_err(|_| ErrorKind::Name)?;
                if !ready.get(n).copied().unwrap_or(false) {
                    return Err(ErrorKind::Name);
                }
                base[n].as_num()
            }
            Expr::Neg(e) => self.eval(e, base, ready, next).map(|n| -n),
            Expr::Plus(e) => self.eval(e, base, ready, next),
            Expr::Percent(e) => self.eval(e, base, ready, next).map(|n| n / 100.0),
            Expr::Binary(op, a, b) => {
                let a = self.eval(a, base, ready, next)?;
                let b = self.eval(b, base, ready, next)?;
                Ok(match op {
                    Op::Add => a + b,
                    Op::Sub => a - b,
                    Op::Mul => a * b,
                    Op::Div if b == 0.0 => return Err(ErrorKind::Div0),
                    Op::Div => a / b,
                    Op::Pow => a.powf(b),
                    _ => return Err(ErrorKind::Value),
                })
            }
            Expr::Err(error) => Err(*error),
            _ => Err(ErrorKind::Value),
        }
    }
}

pub(super) fn fill(
    _source: &Source,
    values: &[&Measure],
    calculated: &Calculations,
    tallies: &mut Tallies,
) {
    if calculated.is_empty() {
        return;
    }
    let calculator = Calculator::of(values, calculated);
    for all in tallies.values_mut() {
        let base: Vec<_> = all
            .iter()
            .zip(values)
            .map(|(t, m)| t.result(m.how))
            .collect();
        for ((t, m), value) in all.iter_mut().zip(values).zip(calculator.values(&base)) {
            if calculated.contains_key(&m.col) {
                *t = Tally::default();
                t.add(&value, How::Sum);
            }
        }
    }
}

impl Pivot {
    pub(in crate::canvas) fn set_calculation(
        &mut self,
        source: &Source,
        n: usize,
        text: &str,
    ) -> Result<(), &'static str> {
        let (name, expression) = text
            .split_once('=')
            .ok_or("Type a value name and calculation, such as Profit = Sales - Costs.")?;
        let (name, expression) = (name.trim(), expression.trim());
        if name.is_empty() || expression.is_empty() || text.len() > 1024 {
            return Err("Type a value name and a short calculation.");
        }
        let col = match self.values.get(n) {
            Some(m) if self.calculated.contains_key(&m.col) => m.col,
            Some(_) => return Err("Choose a calculated value to edit."),
            None => self
                .calculated
                .keys()
                .next()
                .copied()
                .unwrap_or(u32::MAX)
                .checked_sub(1)
                .filter(|c| *c >= FIRST)
                .ok_or("There are too many calculated values.")?,
        };
        let mut next = self.clone();
        if n == next.values.len() {
            next.values.push(Measure {
                col,
                how: How::Sum,
                show_as: Default::default(),
            });
        } else if n > next.values.len() {
            return Err("Choose a calculated value to edit.");
        }
        next.calculated.insert(
            col,
            Calculation {
                name: name.into(),
                expression: expression.into(),
                bindings: BTreeMap::new(),
            },
        );
        let labels: Vec<_> = next
            .values
            .iter()
            .map(|m| {
                next.calculated.get(&m.col).map_or_else(
                    || {
                        if m.col < source.t.cols {
                            source.t.field(source.results, source.i, m.col)
                        } else {
                            String::new()
                        }
                    },
                    |c| c.name.clone(),
                )
            })
            .collect();
        if labels.iter().filter(|s| names::same(s, name)).count() != 1 {
            return Err("That value name is already used. Choose a different name.");
        }
        let mut e = parse::parse(expression).map_err(|_| "Use a short arithmetic calculation.")?;
        let mut bindings = BTreeMap::new();
        each_name(&mut e, 0, &mut |name| {
            let mut found = labels
                .iter()
                .enumerate()
                .filter(|(_, s)| names::same(s, name));
            let n = found.next().ok_or(ErrorKind::Name)?.0;
            if found.next().is_some() {
                return Err(ErrorKind::Name);
            }
            if next.calculated.contains_key(&next.values[n].col) && next.values[n].col <= col {
                return Err(ErrorKind::Name);
            }
            bindings.insert(name.clone(), Some(n));
            Ok(())
        })
        .map_err(|_| "Use existing value names, earlier calculations and arithmetic.")?;
        next.calculated.get_mut(&col).unwrap().bindings = bindings;
        *self = next;
        Ok(())
    }

    pub(super) fn calculation_text(&self, source: &Source, n: usize) -> String {
        let Some(c) = self.values.get(n).and_then(|m| self.calculated.get(&m.col)) else {
            return String::new();
        };
        let mut expression = c.expression.clone();
        for token in parse::tokenize(&c.expression).0.into_iter().rev() {
            let name = match token.tok {
                parse::Tok::Name(name) | parse::Tok::Str(name) => name,
                _ => continue,
            };
            let Some(m) = c
                .bindings
                .get(&name)
                .and_then(|n| *n)
                .and_then(|n| self.values.get(n))
            else {
                expression.replace_range(token.span, "#REF!");
                continue;
            };
            let label = match self.calculated.get(&m.col) {
                Some(c) => c.name.clone(),
                None if m.col < source.t.cols => source.t.field(source.results, source.i, m.col),
                _ => continue,
            };
            expression.replace_range(token.span, &format!("\"{}\"", label.replace('"', "\"\"")));
        }
        format!("{} = {}", c.name, expression)
    }
}

fn each_name(
    e: &mut Expr,
    depth: usize,
    f: &mut impl FnMut(&mut String) -> Result<(), ErrorKind>,
) -> Result<(), ErrorKind> {
    if depth > 128 {
        return Err(ErrorKind::Num);
    }
    match e {
        Expr::Name(name) | Expr::Str(name) => f(name),
        Expr::Num(_) => Ok(()),
        Expr::Neg(e) | Expr::Plus(e) | Expr::Percent(e) => each_name(e, depth + 1, f),
        Expr::Binary(Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Pow, a, b) => {
            each_name(a, depth + 1, f)?;
            each_name(b, depth + 1, f)
        }
        _ => Err(ErrorKind::Value),
    }
}
