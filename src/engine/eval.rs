//! Evaluates one formula against already computed cells, and works out how its result reads.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::sync::Arc;

pub use super::arrays::Grid;
use super::functions;
use super::parse::{Expr, Op};
use super::pattern::Pattern;
use super::reference_ranges::Trace;
use super::refs::{MAX_COLS, Pos, Rect};
use super::value::{ErrorKind, Format, Value};

/// A cell's result and the format it shows in when the user hasn't chosen one.
#[derive(Clone, Debug, PartialEq)]
pub struct Computed {
    pub value: Value,
    pub format: Format,
}

pub type Values = BTreeMap<Pos, Computed>;

#[derive(Clone)]
pub struct Env<'a> {
    pub values: &'a Values,
    /// Lists that formulas work out for an argument, in columns past the last real one.
    pub(crate) scratch: Option<&'a Values>,
    pub(crate) sheet: &'a super::Sheet,
    pub(crate) references: &'a super::indirection::References,
    pub(crate) trace: Option<&'a super::reference_ranges::Trace>,
    /// One past the last row and column holding anything, bounding `A:A`.
    pub used: (u32, u32),
    /// The formula's own cell.
    pub at: Pos,
    /// The local date and time as a serial.
    pub now: f64,
    pub seed: &'a Cell<u64>,
    /// What names mean here, the latest first.
    pub names: Option<Arc<Named>>,
    pub link: &'a RefCell<Option<Arc<str>>>,
    pub(crate) pivots: &'a [super::pivot::Pivot],
    pub(crate) formulas: Option<&'a super::sheet::Parsed>,
    pub(crate) guesses: Option<&'a Guesses>,
}

/// Formats of formulas that aren't needed for a value, as far as they have been looked at.
#[derive(Default)]
pub(crate) struct Guesses(RefCell<Vec<(Pos, Format)>>);

#[derive(Debug)]
pub struct Named {
    name: String,
    /// A range stays one, so `LET(r, A1:A9, SUM(r))` works.
    arg: Arg,
    format: Format,
    rest: Option<Arc<Named>>,
}

/// A function argument: ranges stay ranges so functions can treat blanks and text in them as
/// spreadsheets do.
#[derive(Clone, Debug)]
pub enum Arg {
    Func(Arc<super::lambda::Lambda>),
    Val(Value),
    One(Computed),
    Range(Rect),
    Grid(Grid),
    Missing,
}

pub type Res<T> = Result<T, ErrorKind>;

impl Env<'_> {
    pub(super) fn bound(&self, name: String, arg: Arg) -> Self {
        let format = match &arg {
            Arg::One(c) => c.format,
            Arg::Grid(g) => g.at(0, 0).format,
            _ => Format::Auto,
        };
        let mut env = self.clone();
        env.names = Some(Arc::new(Named {
            name,
            arg,
            format,
            rest: self.names.clone(),
        }));
        env
    }
    /// Whole columns and rows end with the last one in use.
    pub(super) fn bounded(&self, r: Rect) -> Rect {
        let open = r.rows() >= super::refs::MAX_ROWS || r.cols() >= super::refs::MAX_COLS;
        match open {
            true => self.clip(r).unwrap_or(Rect::cell(r.min)),
            false => r,
        }
    }

    pub fn grid(&self, a: &Arg) -> Res<Grid> {
        match a {
            Arg::Grid(g) => Ok(g.clone()),
            Arg::Range(r) => {
                self.read(*r);
                let r = self.bounded(*r);
                Grid::size(r.cols(), r.rows())?;
                Ok(Grid::new(
                    r.cols(),
                    r.iter()
                        .map(|p| {
                            self.cell(p).cloned().unwrap_or(Computed {
                                value: Value::Empty,
                                format: Format::Auto,
                            })
                        })
                        .collect(),
                ))
            }
            Arg::One(c) => Ok(Grid::new(1, vec![c.clone()])),
            _ => Ok(Grid::new(
                1,
                vec![Computed {
                    value: self.scalar(a),
                    format: Format::Auto,
                }],
            )),
        }
    }

    pub fn computed(&self, e: &Expr) -> Computed {
        let a = self.arg(e);
        Computed {
            value: self.scalar(&a),
            format: self.arg_format(&a, e),
        }
    }

    pub(super) fn arg_format(&self, a: &Arg, e: &Expr) -> Format {
        match a {
            Arg::One(c) => c.format,
            Arg::Grid(g) => g.at(0, 0).format,
            Arg::Range(r) if r.is_single() => self.cell_format(r.min),
            _ => self.format_of(e),
        }
    }

    fn column(&self, col: u32) -> Option<&Values> {
        if col < MAX_COLS {
            Some(self.values)
        } else {
            self.scratch
        }
    }

    pub(super) fn cell(&self, p: Pos) -> Option<&Computed> {
        self.column(p.col)?.get(&p)
    }

    /// The values in part of a column.
    fn down(&self, col: u32, r: Rect) -> impl Iterator<Item = (&Pos, &Computed)> {
        let rows = Pos::new(col, r.min.row)..=Pos::new(col, r.max.row);
        let column = self.column(col).into_iter();
        column.flat_map(move |values| values.range(rows.clone()))
    }

    /// Whether the value of a cell is certain. A formula that isn't needed here can be calculated
    /// and fill other cells before this one or after it.
    fn certain(&self, p: Pos) -> bool {
        let typed = |c: &super::Cell| !c.input.is_empty() && !c.is_formula();
        let known = |trace: &Trace| {
            p.col >= MAX_COLS || self.sheet.cell(p).is_some_and(typed) || trace.has_read(p)
        };
        self.trace.is_none_or(known)
    }

    /// Whether an argument can be worked out for a format, whatever is calculated already.
    pub(super) fn fixed(&self, e: &Expr) -> bool {
        let known = |a: &Arg| match a {
            Arg::Range(r) => r.is_single() && self.certain(r.min),
            _ => true,
        };
        self.trace.is_none()
            || match e {
                Expr::Num(_) | Expr::Str(_) | Expr::Bool(_) | Expr::Err(_) | Expr::Missing => true,
                Expr::Neg(a) | Expr::Plus(a) | Expr::Percent(a) => self.fixed(a),
                Expr::Cached(a, _) => known(a),
                Expr::Ref(r) => known(&Arg::Range(r.rect())),
                Expr::Name(name) => self.named(name).is_some_and(|named| known(&named.arg)),
                _ => false,
            }
    }

    fn cell_format(&self, p: Pos) -> Format {
        if self.certain(p) {
            self.cell(p).map_or(Format::Auto, |c| c.format)
        } else {
            self.expected_format(p)
        }
    }

    /// The format of a formula that isn't needed for the value, from how it is written. It must not
    /// depend on whether that formula happens to be calculated already.
    fn expected_format(&self, p: Pos) -> Format {
        const MOST: usize = 40;
        let chosen = self.sheet.style(p).format;
        if !matches!(chosen, Format::Auto | Format::Menu(_)) {
            return chosen;
        }
        let first = Guesses::default();
        let guesses = self.guesses.unwrap_or(&first);
        let known = guesses.0.borrow().iter().find(|g| g.0 == p).map(|g| g.1);
        let count = guesses.0.borrow().len();
        let formula = self
            .sheet
            .cell(p)
            .zip(self.formulas)
            .and_then(|(cell, formulas)| formulas.get(&cell.input));
        match (known, formula) {
            (Some(format), _) => format,
            (None, Some(formula)) if count < MOST => {
                guesses.0.borrow_mut().push((p, Format::Auto));
                let env = Env {
                    at: p,
                    names: None,
                    guesses: Some(guesses),
                    ..self.clone()
                };
                let format = env.format_of(&formula.expr);
                guesses.0.borrow_mut()[count].1 = format;
                format
            }
            _ => Format::Auto,
        }
    }

    pub(super) fn read(&self, r: Rect) {
        self.read_all(std::slice::from_ref(&r));
    }

    pub(super) fn read_all(&self, ranges: &[Rect]) {
        let Some(trace) = self.trace else { return };
        // Record the whole batch before the first missing value stops the formula.
        let reading = ranges
            .iter()
            .map(|r| trace.read(*r))
            .fold(false, |a, b| a | b);
        if reading {
            for r in ranges {
                for col in r.min.col..=r.max.col.min(self.used.0.max(1) - 1) {
                    for (_, owner) in self
                        .references
                        .owners
                        .range(Pos::new(col, r.min.row)..=Pos::new(col, r.max.row))
                    {
                        if *owner != self.at {
                            trace.read(Rect::cell(*owner));
                            if !self.values.contains_key(owner) {
                                trace.wait();
                            }
                        }
                    }
                }
            }
        }
        if reading
            && ranges.iter().any(|r| {
                let last = r.max.col.min(self.used.0.max(1) - 1);
                (r.min.col..=last).any(|col| {
                    self.sheet
                        .cells()
                        .range(Pos::new(col, r.min.row)..=Pos::new(col, r.max.row))
                        .any(|(p, cell)| cell.is_formula() && !self.values.contains_key(p))
                })
            })
        {
            trace.wait();
        }
    }

    pub(super) fn control<T>(&self, f: impl FnOnce() -> Res<T>) -> Res<T> {
        let result = f();
        if self.trace.is_some_and(|t| t.pending.get() > 0) {
            Err(ErrorKind::Value)
        } else {
            result
        }
    }

    pub(super) fn meets(&self, p: Pos, accept: impl FnOnce(&Value) -> bool) -> bool {
        let before = self.trace.map_or(0, |t| t.pending.get());
        let value = self.get(p);
        self.trace.is_none_or(|t| t.pending.get() == before) && accept(&value)
    }

    pub fn get(&self, p: Pos) -> Value {
        self.read(Rect::cell(p));
        self.cell(p).map_or(Value::Empty, |c| c.value.clone())
    }

    pub(super) fn offset(&self, range: Rect, col: u32, row: u32) -> Value {
        self.offset_pos(range, col, row)
            .map_or(Value::Empty, |at| self.get(at))
    }

    pub(super) fn offset_pos(&self, range: Rect, col: u32, row: u32) -> Option<Pos> {
        let at = Pos::new(range.min.col + col, range.min.row + row);
        if self
            .references
            .bands
            .iter()
            .any(|band| band.contains(range.min) && !band.contains(at))
        {
            return None;
        }
        Some(at)
    }

    /// The rect cut to the part of the sheet in use.
    pub fn clip(&self, r: Rect) -> Option<Rect> {
        let (cols, rows) = self.used;
        (r.min.col < cols && r.min.row < rows).then(|| Rect {
            min: r.min,
            max: Pos::new(r.max.col.min(cols - 1), r.max.row.min(rows - 1)),
        })
    }

    /// Candidate positions without reading values or suspending on a later criterion.
    pub(super) fn occupied(&self, r: Rect) -> Vec<Pos> {
        let mut positions = self.sheet.filled(r);
        positions.retain(|p| self.sheet.cell(*p).is_some_and(|c| !c.input.is_empty()));
        for col in r.min.col..=r.max.col.min(self.used.0.max(1) - 1) {
            let filled = self.down(col, r);
            positions.extend(
                filled
                    .filter(|(_, c)| c.value != Value::Empty)
                    .map(|(p, _)| *p),
            );
        }
        positions.sort_unstable();
        positions.dedup();
        positions
    }

    /// The non-empty cells in a rect, column by column.
    pub fn filled(&self, r: Rect) -> impl Iterator<Item = (Pos, &Value)> {
        self.read(r);
        self.clip(r).into_iter().flat_map(move |r| {
            (r.min.col..=r.max.col).flat_map(move |c| {
                self.down(c, r)
                    .filter(|(_, v)| v.value != Value::Empty)
                    .map(|(p, v)| (*p, &v.value))
            })
        })
    }

    pub fn eval(&self, e: &Expr) -> Value {
        self.scalar(&self.arg(e))
    }

    pub fn arg(&self, e: &Expr) -> Arg {
        match e {
            Expr::Call(name, args) if super::shape_arrays::known(name) => {
                super::shape_arrays::call(self, name, args)
                    .unwrap_or_else(|e| Arg::Val(Value::Err(e)))
            }
            Expr::Apply(f, args) => super::lambda::apply(self, self.arg(f), args)
                .unwrap_or_else(|e| Arg::Val(Value::Err(e))),
            Expr::Call(name, args) if super::lambda::known(name) => {
                super::lambda::call(self, name, args).unwrap_or_else(|e| Arg::Val(Value::Err(e)))
            }
            Expr::Call(name, args)
                if self
                    .named(name)
                    .is_some_and(|n| matches!(n.arg, Arg::Func(_))) =>
            {
                super::lambda::apply(self, self.named(name).unwrap().arg.clone(), args)
                    .unwrap_or_else(|e| Arg::Val(Value::Err(e)))
            }
            Expr::Call(name, args) if super::text_arrays::known(name) => {
                super::text_arrays::call(self, name, args)
                    .unwrap_or_else(|e| Arg::Val(Value::Err(e)))
            }
            Expr::Cached(a, _) => a.clone(),
            Expr::Num(_) | Expr::Str(_) | Expr::Bool(_) | Expr::Err(_) | Expr::Missing => {
                Arg::Val(self.try_eval(e).unwrap_or_else(Value::Err))
            }
            Expr::Ref(r) => Arg::Range(r.rect()),
            Expr::Name(name) => match self.named(name) {
                Some(named) => named.arg.clone(),
                None => Arg::Val(Value::Err(ErrorKind::Name)),
            },
            Expr::Call(name, args) if name == "INDIRECT" => {
                let r = match self.trace {
                    Some(trace) => trace.resolve(self, e, args),
                    None => super::indirect::range(self, args),
                };
                match r {
                    Ok(r) => Arg::Range(r),
                    Err(e) => Arg::Val(Value::Err(e)),
                }
            }
            Expr::Call(name, args) if name == "LET" => {
                match self.naming(args, |env, e| {
                    let a = env.arg(e);
                    // Those of ranges are looked up when somebody asks, and all has been read.
                    let format = match a {
                        Arg::Range(_) => Format::Auto,
                        _ => env.arg_format(&a, e),
                    };
                    (a, format)
                }) {
                    Ok((env, result)) => env.arg(result),
                    Err(e) => Arg::Val(Value::Err(e)),
                }
            }
            Expr::Call(name, args)
                if name == "INDEX" || super::arrays::known(name) || super::arrays::lazy(name) =>
            {
                super::arrays::call(self, name, args).unwrap_or_else(|e| Arg::Val(Value::Err(e)))
            }
            Expr::Call(name, args) => functions::computed(self, name, args)
                .map(Arg::One)
                .unwrap_or_else(|e| Arg::Val(Value::Err(e))),
            Expr::Neg(a) | Expr::Plus(a) | Expr::Percent(a) => self
                .unary_arg(e, self.arg(a))
                .unwrap_or_else(|e| Arg::Val(Value::Err(e))),
            Expr::Binary(op, a, b) => self
                .binary_arg(*op, self.arg(a), self.arg(b))
                .unwrap_or_else(|e| Arg::Val(Value::Err(e))),
        }
    }

    fn unary_arg(&self, e: &Expr, arg: Arg) -> Res<Arg> {
        let array = matches!(arg, Arg::Grid(_));
        let g = self.grid(&arg)?;
        let cells = g
            .cells
            .iter()
            .map(|c| {
                let value = if matches!(e, Expr::Plus(_)) {
                    c.value.clone()
                } else {
                    c.value
                        .as_num()
                        .map(|n| {
                            Value::num(if matches!(e, Expr::Neg(_)) {
                                -n
                            } else {
                                n / 100.0
                            })
                        })
                        .unwrap_or_else(Value::Err)
                };
                let format = if matches!(e, Expr::Percent(_)) {
                    Format::Percent
                } else {
                    c.format
                };
                Computed { value, format }
            })
            .collect();
        let g = Grid::new(g.cols, cells);
        Ok(if array { Arg::Grid(g) } else { g.arg() })
    }

    fn binary_arg(&self, op: Op, a: Arg, b: Arg) -> Res<Arg> {
        let array = matches!(a, Arg::Grid(_)) || matches!(b, Arg::Grid(_));
        let (a, b) = (self.grid(&a)?, self.grid(&b)?);
        let (na, nb) = (a.cells.len(), b.cells.len());
        if na != 1 && nb != 1 && (a.cols, a.rows()) != (b.cols, b.rows()) {
            return Err(ErrorKind::Value);
        }
        let cols = if na == 1 { b.cols } else { a.cols };
        let cells = (0..na.max(nb))
            .map(|i| {
                let (a, b) = (&a.cells[i % na], &b.cells[i % nb]);
                let value = self
                    .binary(op, &a.value, &b.value)
                    .unwrap_or_else(Value::Err);
                let [a, b] = [a, b].map(|c| Box::new(Expr::Cached(Arg::One(c.clone()), None)));
                Computed {
                    value,
                    format: self.format_of(&Expr::Binary(op, a, b)),
                }
            })
            .collect();
        let g = Grid::new(cols, cells);
        Ok(if array { Arg::Grid(g) } else { g.arg() })
    }

    /// What can be said about an argument without working it out.
    fn plain(&self, e: &Expr) -> Arg {
        match e {
            Expr::Cached(_, Some(r)) => Arg::Range(*r),
            Expr::Cached(a, _) => a.clone(),
            Expr::Ref(_) | Expr::Num(_) | Expr::Name(_) => self.arg(e),
            Expr::Call(name, _) if name == "INDIRECT" => self.arg(e),
            Expr::Call(name, args) if name == "LET" => {
                match self.naming(args, |env, e| (env.plain(e), Format::Auto)) {
                    Ok((env, result)) => env.plain(result),
                    Err(_) => Arg::Missing,
                }
            }
            _ => Arg::Missing,
        }
    }

    fn named(&self, name: &str) -> Option<&Named> {
        let mut at = self.names.as_deref();
        while let Some(named) = at.filter(|named| named.name != name) {
            at = named.rest.as_deref();
        }
        at
    }

    /// What `LET` makes of its arguments: names in pairs with what they stand for, each of which
    /// can use those before it, and last the expression that uses them all.
    pub(crate) fn naming<'e>(
        &self,
        args: &'e [Expr],
        means: impl Fn(&Self, &Expr) -> (Arg, Format),
    ) -> Res<(Self, &'e Expr)> {
        let (result, pairs) = args.split_last().ok_or(ErrorKind::Value)?;
        let mut env = self.clone();
        for pair in pairs.chunks(2) {
            let [Expr::Name(name), value] = pair else {
                return Err(ErrorKind::Value);
            };
            let ((arg, format), rest) = (means(&env, value), env.names.take());
            let name = name.clone();
            env.names = Some(Arc::new(Named {
                name,
                arg,
                format,
                rest,
            }));
        }
        Ok((env, result))
    }

    pub fn scalar(&self, a: &Arg) -> Value {
        match a {
            Arg::Func(_) => Value::Err(ErrorKind::Value),
            Arg::Val(v) => v.clone(),
            Arg::One(c) => c.value.clone(),
            Arg::Missing => Value::Empty,
            Arg::Range(r) if r.is_single() => self.get(r.min),
            Arg::Grid(g) if g.cells.len() == 1 => g.cells[0].value.clone(),
            Arg::Range(_) | Arg::Grid(_) => Value::Err(ErrorKind::Array),
        }
    }

    fn try_eval(&self, e: &Expr) -> Res<Value> {
        Ok(match e {
            Expr::Cached(a, _) => self.scalar(a),
            Expr::Num(n) => Value::num(*n),
            Expr::Str(s) => Value::text(s.as_str()),
            Expr::Bool(b) => Value::Bool(*b),
            Expr::Err(e) => Value::Err(*e),
            Expr::Missing => Value::Empty,
            Expr::Ref(_) | Expr::Name(_) => self.scalar(&self.arg(e)),
            Expr::Neg(a) => Value::num(-self.eval(a).as_num()?),
            Expr::Plus(a) => self.eval(a),
            Expr::Percent(a) => Value::num(self.eval(a).as_num()? / 100.0),
            Expr::Binary(op, a, b) => self.binary(*op, &self.eval(a), &self.eval(b))?,
            Expr::Apply(_, _) => self.scalar(&self.arg(e)),
            Expr::Call(name, _) if matches!(name.as_str(), "LET" | "INDIRECT") => {
                self.scalar(&self.arg(e))
            }
            Expr::Call(name, args) => functions::call(self, name, args)?,
        })
    }

    fn binary(&self, op: Op, a: &Value, b: &Value) -> Res<Value> {
        for v in [a, b] {
            if let Value::Err(e) = v {
                return Err(*e);
            }
        }
        Ok(match op {
            Op::Add => Value::num(a.as_num()? + b.as_num()?),
            Op::Sub => Value::num(a.as_num()? - b.as_num()?),
            Op::Mul => Value::num(a.as_num()? * b.as_num()?),
            Op::Div => {
                let d = b.as_num()?;
                if d == 0.0 {
                    a.as_num()?;
                    return Err(ErrorKind::Div0);
                }
                Value::num(a.as_num()? / d)
            }
            Op::Pow => Value::num(a.as_num()?.powf(b.as_num()?)),
            Op::Concat => {
                let (a, b) = (a.as_text()?, b.as_text()?);
                functions::check_len(a.len().saturating_add(b.len()))?;
                Value::text(format!("{a}{b}"))
            }
            Op::Eq => Value::Bool(a.compare(b).is_eq()),
            Op::Ne => Value::Bool(a.compare(b).is_ne()),
            Op::Lt => Value::Bool(a.compare(b).is_lt()),
            Op::Le => Value::Bool(a.compare(b).is_le()),
            Op::Gt => Value::Bool(a.compare(b).is_gt()),
            Op::Ge => Value::Bool(a.compare(b).is_ge()),
        })
    }

    /// The format a formula's result takes from the cells it reads: a sum of dollars is dollars.
    pub fn format_of(&self, e: &Expr) -> Format {
        // Uses up no random numbers that the value needs.
        let seed = self.seed.get();
        let format = match self.trace {
            Some(trace) => trace.formatted(|| self.infer_format(e)),
            None => self.infer_format(e),
        };
        self.seed.set(seed);
        format
    }

    fn infer_format(&self, e: &Expr) -> Format {
        use Format::{Auto, Currency, Date, Percent, Text};
        let or = |a: Format, b: Format| if a == Auto { b } else { a };
        match e {
            Expr::Cached(a, _) => match a {
                Arg::One(c) => c.format,
                Arg::Grid(g) => g.at(0, 0).format,
                Arg::Range(r) => self.range_format(*r),
                _ => Auto,
            },
            Expr::Ref(r) => self.range_format(r.rect()),
            Expr::Call(name, _) if name == "INDIRECT" => match self.arg(e) {
                Arg::Range(r) => self.range_format(r),
                _ => Auto,
            },
            Expr::Name(name) => self.named(name).map_or(Auto, |named| match named.arg {
                Arg::Range(r) => self.range_format(r),
                _ => named.format,
            }),
            Expr::Call(name, args) if name == "LET" => {
                match self.naming(args, |env, e| match env.plain(e) {
                    a @ Arg::Range(_) => (a, Auto),
                    a => (a, env.format_of(e)),
                }) {
                    Ok((env, result)) => env.format_of(result),
                    Err(_) => Auto,
                }
            }
            Expr::Neg(a) | Expr::Plus(a) => self.format_of(a),
            Expr::Percent(_) => Percent,
            Expr::Binary(op, a, b) => {
                let (a, b) = (self.format_of(a), self.format_of(b));
                let [a_time, b_time] = [a, b].map(time_kind);
                use TimeKind::{Clock, Duration};
                match op {
                    Op::Sub if a_time == Clock && b_time == Clock => {
                        Format::Custom(Pattern::new("[h]:mm:ss.000"))
                    }
                    Op::Sub if b_time == Duration && a.kind() == Date => a,
                    Op::Sub if a.kind() == Date && b.kind() == Date => Auto,
                    Op::Add if a_time == Duration && b.kind() == Date && b_time != Duration => b,
                    Op::Add | Op::Sub => or(a, b),
                    Op::Mul if a.kind() == Currency => a,
                    Op::Mul if b.kind() == Currency => b,
                    Op::Mul if a_time == Clock || b_time == Clock => Auto,
                    Op::Mul if a.kind() == Percent => b,
                    Op::Mul if b.kind() == Percent => a,
                    Op::Mul => or(a, b),
                    // Euros in euros are a number, however they are written.
                    Op::Div if a.kind() == b.kind() => Auto,
                    Op::Div | Op::Pow => a,
                    _ => Auto,
                }
            }
            Expr::Call(name, args) => {
                let first = |from: usize, to: usize| {
                    args.iter()
                        .take(to)
                        .skip(from)
                        .map(|a| self.format_of(a))
                        .find(|f| *f != Auto)
                        .unwrap_or(Auto)
                };
                match name.as_str() {
                    "GETPIVOTDATA" if !args.iter().all(|a| self.fixed(a)) => Auto,
                    "GETPIVOTDATA" => super::pivot::get(self, args).map_or(Auto, |c| c.format),
                    "SUM" | "AVERAGE" | "MIN" | "MAX" | "MEDIAN" | "MODE" | "IFERROR" | "IFNA" => {
                        first(0, args.len())
                    }
                    "ROUND" | "ROUNDUP" | "ROUNDDOWN" | "CEILING" | "FLOOR" | "CEILING.MATH"
                    | "FLOOR.MATH" | "INT" | "TRUNC" | "ABS" | "LARGE" | "SMALL" | "STDEV"
                    | "SUMIFS" | "AVERAGEIFS" | "MINIFS" | "MAXIFS" | "INDEX" => first(0, 1),
                    "FILTER" | "UNIQUE" | "SORT" | "TRANSPOSE" => first(0, 1),
                    "SUMIF" | "AVERAGEIF" => first(if args.len() > 2 { 2 } else { 0 }, args.len()),
                    "SUMPRODUCT" if first(0, args.len()) != Auto => {
                        let mut all = args.iter().map(|a| self.format_of(a));
                        all.find(|f| f.kind() == Currency).unwrap_or(Auto)
                    }
                    "IF" => first(1, 3),
                    "CHOOSE" | "IFS" => first(1, 2),
                    "XLOOKUP" => first(2, 3),
                    "VLOOKUP" => {
                        let range = args.get(1).map(|a| self.plain(a));
                        let col = args.get(2).filter(|a| self.fixed(a)).map(|a| self.eval(a));
                        match (range, col) {
                            (Some(Arg::Range(r)), Some(Value::Num(n)))
                                if n >= 1.0 && n < f64::from(r.cols()) + 1.0 =>
                            {
                                let col = r.min.col + n as u32 - 1;
                                self.range_format(Rect::new(
                                    Pos::new(col, r.min.row),
                                    Pos::new(col, r.max.row),
                                ))
                            }
                            _ => Auto,
                        }
                    }
                    "TODAY" | "NOW" | "DATE" | "DATEVALUE" | "EDATE" | "EOMONTH" | "WORKDAY"
                    | "WORKDAY.INTL" => Date,

                    "TIME" | "TIMEVALUE" => Format::Custom(Pattern::new("h:mm am/pm")),
                    "DURATION" => Format::Custom(Pattern::new("[h]:mm:ss.000")),
                    "PMT" | "FV" | "PV" | "NPV" | "IPMT" | "PPMT" | "CUMIPMT" | "CUMPRINC"
                    | "XNPV" | "SLN" | "SYD" | "DB" | "DDB" => Currency,
                    "RATE" | "IRR" | "XIRR" | "EFFECT" | "NOMINAL" => Percent,
                    _ => Auto,
                }
            }
            _ => Auto,
        }
        .pipe(|f| if f == Text || f.is_general() { Auto } else { f })
    }

    /// The first format found near the top of a range, which is enough for a column of like values.
    fn range_format(&self, r: Rect) -> Format {
        const NEAR: usize = 8;
        let own = |f: &Format| *f != Format::Auto && !f.is_general();
        let Some(trace) = self.trace.filter(|_| r.min.col < MAX_COLS) else {
            let formats = self.filled(r).take(NEAR).filter_map(|(p, _)| self.cell(p));
            return formats
                .filter(|c| matches!(c.value, Value::Num(_)))
                .map(|c| c.format)
                .find(own)
                .unwrap_or_default();
        };
        let Some(r) = self.clip(r) else {
            return Format::Auto;
        };
        // The cells that will have a value, and not only those that have one by now.
        let column = |col: u32| {
            let ends = [r.min.row, r.max.row].map(|row| Pos::new(col, row));
            let typed = self.sheet.cells().range(ends[0]..=ends[1]);
            let typed = typed.filter(|(_, c)| !c.input.is_empty()).map(|(p, _)| *p);
            let mut rows: Vec<_> = typed.take(NEAR).collect();
            let full = |p: &Pos| self.cell(*p).is_some_and(|c| c.value != Value::Empty);
            rows.extend(trace.filled(&self.references.owners, ends, NEAR, full));
            rows.sort_unstable();
            rows.dedup();
            rows
        };
        (r.min.col..=r.max.col)
            .flat_map(column)
            .take(NEAR)
            .filter(|&p| {
                let number = |c: &Computed| matches!(c.value, Value::Num(_));
                !self.certain(p) || self.cell(p).is_some_and(number)
            })
            .map(|p| self.cell_format(p))
            .find(own)
            .unwrap_or_default()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TimeKind {
    Clock,
    Duration,
    Other,
}

fn time_kind(format: Format) -> TimeKind {
    if format.kind() != Format::Date {
        return TimeKind::Other;
    }
    match format {
        Format::Custom(p) if super::date::elapsed(p.text()) => TimeKind::Duration,
        Format::Custom(p) if super::date::hours_only(p.text()) => TimeKind::Clock,
        _ => TimeKind::Other,
    }
}

pub(crate) fn several(a: &Arg) -> bool {
    matches!(a, Arg::Grid(g) if g.cells.len() > 1) || matches!(a, Arg::Range(r) if !r.is_single())
}
trait Pipe: Sized {
    fn pipe<T>(self, f: impl FnOnce(Self) -> T) -> T {
        f(self)
    }
}
impl Pipe for Format {}
