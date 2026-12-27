//! Evaluates one formula against already computed cells, and works out how its result reads.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use super::functions;
use super::parse::{Expr, Op};
use super::pattern::Pattern;
use super::refs::{Pos, Rect};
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
    pub(crate) sheet: &'a super::Sheet,
    pub(crate) references: &'a super::indirection::References,
    /// One past the last row and column holding anything, bounding `A:A`.
    pub used: (u32, u32),
    /// The formula's own cell.
    pub at: Pos,
    /// The local date and time as a serial.
    pub now: f64,
    pub seed: &'a Cell<u64>,
    /// What names mean here, the latest first.
    pub names: Option<Rc<Named>>,
    pub link: &'a RefCell<Option<Rc<str>>>,
}

pub struct Named {
    name: String,
    /// A range stays one, so `LET(r, A1:A9, SUM(r))` works.
    arg: Arg,
    format: Format,
    rest: Option<Rc<Named>>,
}

/// A function argument: ranges stay ranges so functions can treat blanks and text in them as
/// spreadsheets do.
#[derive(Clone, Debug)]
pub enum Arg {
    Val(Value),
    Range(Rect),
    Missing,
}

pub type Res<T> = Result<T, ErrorKind>;

impl Env<'_> {
    pub fn get(&self, p: Pos) -> Value {
        self.values
            .get(&p)
            .map_or(Value::Empty, |c| c.value.clone())
    }

    pub(super) fn offset(&self, range: Rect, col: u32, row: u32) -> Value {
        let at = Pos::new(range.min.col + col, range.min.row + row);
        if self
            .references
            .bands
            .iter()
            .any(|band| band.contains(range.min) && !band.contains(at))
        {
            return Value::Empty;
        }
        self.get(at)
    }

    /// The rect cut to the part of the sheet in use.
    pub fn clip(&self, r: Rect) -> Option<Rect> {
        let (cols, rows) = self.used;
        (r.min.col < cols && r.min.row < rows).then(|| Rect {
            min: r.min,
            max: Pos::new(r.max.col.min(cols - 1), r.max.row.min(rows - 1)),
        })
    }

    /// The non-empty cells in a rect, column by column.
    pub fn filled(&self, r: Rect) -> impl Iterator<Item = (Pos, &Value)> {
        self.clip(r).into_iter().flat_map(move |r| {
            (r.min.col..=r.max.col).flat_map(move |c| {
                self.values
                    .range(Pos::new(c, r.min.row)..=Pos::new(c, r.max.row))
                    .filter(|(_, v)| v.value != Value::Empty)
                    .map(|(p, v)| (*p, &v.value))
            })
        })
    }

    pub fn eval(&self, e: &Expr) -> Value {
        self.try_eval(e).unwrap_or_else(Value::Err)
    }

    pub fn arg(&self, e: &Expr) -> Arg {
        match e {
            Expr::Missing => Arg::Missing,
            Expr::Ref(r) => Arg::Range(r.rect()),
            Expr::Name(name) => match self.named(name) {
                Some(named) => named.arg.clone(),
                None => Arg::Val(Value::Err(ErrorKind::Name)),
            },
            Expr::Call(name, args) if name == "LET" => {
                match self.naming(args, |env, e| (env.arg(e), Format::Auto)) {
                    Ok((env, result)) => env.arg(result),
                    Err(e) => Arg::Val(Value::Err(e)),
                }
            }
            e => Arg::Val(self.eval(e)),
        }
    }

    /// What can be said about an argument without working it out.
    fn plain(&self, e: &Expr) -> Arg {
        match e {
            Expr::Ref(_) | Expr::Num(_) | Expr::Name(_) => self.arg(e),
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
    fn naming<'e>(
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
            env.names = Some(Rc::new(Named {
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
            Arg::Val(v) => v.clone(),
            Arg::Missing => Value::Empty,
            Arg::Range(r) if r.is_single() => self.get(r.min),
            Arg::Range(_) => Value::Err(ErrorKind::Value),
        }
    }

    fn try_eval(&self, e: &Expr) -> Res<Value> {
        Ok(match e {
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
            Expr::Call(name, _) if name == "LET" => self.scalar(&self.arg(e)),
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
            Op::Concat => Value::text(format!("{}{}", a.as_text()?, b.as_text()?)),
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
        use Format::{Auto, Currency, Date, Percent, Text};
        let or = |a: Format, b: Format| if a == Auto { b } else { a };
        match e {
            Expr::Ref(r) => self.range_format(r.rect()),
            Expr::Name(name) => self.named(name).map_or(Auto, |named| named.format),
            Expr::Call(name, args) if name == "LET" => {
                match self.naming(args, |env, e| (env.plain(e), env.format_of(e))) {
                    Ok((env, result)) => env.format_of(result),
                    Err(_) => Auto,
                }
            }
            Expr::Neg(a) | Expr::Plus(a) => self.format_of(a),
            Expr::Percent(_) => Percent,
            Expr::Binary(op, a, b) => {
                let (a, b) = (self.format_of(a), self.format_of(b));
                match op {
                    Op::Sub if a.kind() == Date && b.kind() == Date => Auto,
                    Op::Add | Op::Sub => or(a, b),
                    Op::Mul if a.kind() == Currency => a,
                    Op::Mul if b.kind() == Currency => b,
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
                    "SUM" | "AVERAGE" | "MIN" | "MAX" | "MEDIAN" | "MODE" | "IFERROR" | "IFNA" => {
                        first(0, args.len())
                    }
                    "ROUND" | "ROUNDUP" | "ROUNDDOWN" | "CEILING" | "FLOOR" | "CEILING.MATH"
                    | "FLOOR.MATH" | "INT" | "TRUNC" | "ABS" | "LARGE" | "SMALL" | "STDEV"
                    | "SUMIFS" | "AVERAGEIFS" | "MINIFS" | "MAXIFS" | "INDEX" => first(0, 1),
                    "SUMIF" | "AVERAGEIF" => first(if args.len() > 2 { 2 } else { 0 }, args.len()),
                    "SUMPRODUCT" if first(0, args.len()) != Auto => {
                        let mut all = args.iter().map(|a| self.format_of(a));
                        all.find(|f| f.kind() == Currency).unwrap_or(Auto)
                    }
                    "IF" => first(1, 3),
                    "CHOOSE" | "IFS" => first(1, 2),
                    "XLOOKUP" => first(2, 3),
                    "VLOOKUP" => match [1, 2].map(|i| args.get(i).map(|a| self.plain(a))) {
                        [Some(Arg::Range(r)), Some(Arg::Val(Value::Num(n)))] if n >= 1.0 => {
                            let col = r.min.col + n as u32 - 1;
                            self.range_format(Rect::new(
                                Pos::new(col, r.min.row),
                                Pos::new(col, r.max.row),
                            ))
                        }
                        _ => Auto,
                    },
                    "TODAY" | "NOW" | "DATE" | "DATEVALUE" | "EDATE" | "EOMONTH" | "WORKDAY" => {
                        Date
                    }

                    "TIME" | "TIMEVALUE" => Format::Custom(Pattern::new("h:mm am/pm")),
                    "PMT" | "FV" | "PV" | "NPV" | "IPMT" | "PPMT" | "CUMIPMT" | "CUMPRINC"
                    | "XNPV" | "SLN" | "SYD" | "DB" | "DDB" => Currency,
                    "RATE" | "IRR" | "XIRR" | "EFFECT" | "NOMINAL" => Percent,
                    _ => Auto,
                }
            }
            _ => Auto,
        }
        .pipe(|f| if f == Text { Auto } else { f })
    }

    /// The first format found near the top of a range, which is enough for a column of like values.
    fn range_format(&self, r: Rect) -> Format {
        self.filled(r)
            .take(8)
            .filter_map(|(p, _)| self.values.get(&p))
            .filter(|c| matches!(c.value, Value::Num(_)))
            .map(|c| c.format)
            .find(|f| *f != Format::Auto)
            .unwrap_or_default()
    }
}

trait Pipe: Sized {
    fn pipe<T>(self, f: impl FnOnce(Self) -> T) -> T {
        f(self)
    }
}
impl Pipe for Format {}
