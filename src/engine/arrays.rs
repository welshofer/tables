//! Rectangular arguments and the functions that preserve them.
use super::eval::{Arg, Computed, Env, Res, several};
use super::functions::Args;
use super::parse::Expr;
use super::value::{ErrorKind, Format, Value};
use std::{collections::HashMap, sync::Arc};

#[derive(Clone, Debug)]
pub struct Grid {
    pub cols: u32,
    pub cells: Arc<[Computed]>,
}
impl Grid {
    pub fn new(cols: u32, cells: Vec<Computed>) -> Self {
        Self {
            cols,
            cells: cells.into(),
        }
    }
    pub fn size(cols: u32, rows: u32) -> Res<usize> {
        let n = u64::from(cols) * u64::from(rows);
        if n == 0 || n > 1_000_000 {
            Err(ErrorKind::Num)
        } else {
            Ok(n as usize)
        }
    }
    pub fn rows(&self) -> u32 {
        self.cells.len() as u32 / self.cols
    }
    pub fn at(&self, r: u32, c: u32) -> &Computed {
        &self.cells[(r * self.cols + c) as usize]
    }
    pub fn arg(self) -> Arg {
        if self.cells.len() == 1 {
            Arg::One(self.cells[0].clone())
        } else {
            Arg::Grid(self)
        }
    }
    fn transpose(&self) -> Self {
        Self::new(
            self.rows(),
            (0..self.cols)
                .flat_map(|c| (0..self.rows()).map(move |r| self.at(r, c).clone()))
                .collect(),
        )
    }
    fn rows_in(&self, rows: &[u32]) -> Self {
        Self::new(
            self.cols,
            rows.iter()
                .flat_map(|&r| (0..self.cols).map(move |c| self.at(r, c).clone()))
                .collect(),
        )
    }
}

pub(crate) fn known(name: &str) -> bool {
    super::ranges::known(name)
        || matches!(
            name,
            "SEQUENCE" | "FILTER" | "SORT" | "UNIQUE" | "TRANSPOSE"
        )
}
pub(super) fn lazy(name: &str) -> bool {
    matches!(
        name,
        "IF" | "IFERROR" | "IFNA" | "IFS" | "SWITCH" | "CHOOSE"
    )
}

/// What a function passes on. Cells stay cells, so that a blank one doesn't become a zero and
/// others can tell them from values.
fn chosen(env: &Env<'_>, e: &Expr) -> Arg {
    match env.arg(e) {
        Arg::Range(r) => {
            if r.is_single() {
                env.read(r);
            }
            Arg::Range(r)
        }
        a @ Arg::Grid(_) => a,
        a => Arg::One(Computed {
            value: env.scalar(&a),
            format: env.arg_format(&a, e),
        }),
    }
}

pub(super) fn call(env: &Env<'_>, name: &str, args: &[Expr]) -> Res<Arg> {
    if super::ranges::known(name) || name == "SORT" && args.len() != 4 {
        return super::ranges::call(env, name, args);
    }
    let a = Args { env, args };
    let bad = ErrorKind::Value;
    match name {
        "INDEX" => {
            let arg = env.arg(args.first().ok_or(bad)?);
            if !several(&arg)
                && let Value::Err(e) = env.scalar(&arg)
            {
                return Err(e);
            }
            let from = match arg {
                Arg::Range(area) => {
                    // All of it counts as read, not only the part that is passed on. Otherwise
                    // the result of a circle would depend on where the calculation began.
                    env.read(area);
                    Ok(area)
                }
                ref arg => Err(env.grid(arg)?),
            };
            let (cols, rows) = match &from {
                Ok(area) => (area.cols(), area.rows()),
                Err(g) => (g.cols, g.rows()),
            };
            // A column that is left out after a comma stands for all of them, as a row does.
            let (r, c) = match args.len() > 2 || rows > 1 {
                true => (a.int(1)?, if args.len() > 2 { a.int(2)? } else { 1 }),
                false => (1, a.int(1)?),
            };
            if r < 0 || c < 0 || r > i64::from(rows) || c > i64::from(cols) {
                return Err(ErrorKind::Ref);
            }
            let span = |at: i64, all: u32| match at as u32 {
                0 => (0, all - 1),
                at => (at - 1, at - 1),
            };
            let ((top, bottom), (left, right)) = (span(r, rows), span(c, cols));
            return Ok(match from {
                Ok(area) => Arg::Range(area.within([left, top], [right, bottom])),
                Err(g) if r > 0 && c > 0 => Arg::One(g.at(top, left).clone()),
                Err(g) => {
                    let (rows, cols): (Vec<_>, Vec<_>) =
                        ((top..=bottom).collect(), (left..=right).collect());
                    Arg::Grid(super::ranges::select(&g, &rows, &cols))
                }
            });
        }
        "IF" => {
            let yes = args.get(1).ok_or(bad)?;
            let no = args.get(2).unwrap_or(&Expr::Bool(false));
            let yes = env.control(|| a.val(0))?.as_bool()?.then_some(yes);
            return Ok(chosen(env, yes.unwrap_or(no)));
        }
        "IFERROR" | "IFNA" => {
            let e = args.first().ok_or(bad)?;
            let arg = env.arg(e);
            let error =
                |v: &Value| matches!(v, Value::Err(e) if name == "IFERROR" || *e == ErrorKind::NA);
            if !matches!(arg, Arg::Grid(_)) && !several(&arg) {
                return Ok(if error(&env.control(|| Ok(env.scalar(&arg)))?) {
                    chosen(env, args.get(1).ok_or(bad)?)
                } else {
                    Arg::One(Computed {
                        value: env.scalar(&arg),
                        format: env.arg_format(&arg, e),
                    })
                });
            }
            let g = env.grid(&arg)?;
            env.control(|| Ok(()))?;
            if !g.cells.iter().any(|c| error(&c.value)) {
                return Ok(arg);
            }
            let fallback = env.grid(&chosen(env, args.get(1).ok_or(bad)?))?;
            if (fallback.cols != 1 && fallback.cols != g.cols)
                || (fallback.rows() != 1 && fallback.rows() != g.rows())
            {
                return Err(bad);
            }
            let cells = g
                .cells
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    if error(&c.value) {
                        let (r, c) = (i as u32 / g.cols, i as u32 % g.cols);
                        fallback.at(r % fallback.rows(), c % fallback.cols).clone()
                    } else {
                        c.clone()
                    }
                })
                .collect();
            return Ok(Arg::Grid(Grid::new(g.cols, cells)));
        }
        "IFS" => {
            if args.len() < 2 || !args.len().is_multiple_of(2) {
                return Err(bad);
            }
            for pair in args.chunks_exact(2) {
                if env.control(|| Ok(env.eval(&pair[0])))?.as_bool()? {
                    return Ok(chosen(env, &pair[1]));
                }
            }
            return Err(ErrorKind::NA);
        }
        "SWITCH" | "CHOOSE" => {
            if name == "CHOOSE" {
                let i = env.control(|| a.int(0))?;
                if i < 1 || i as usize >= args.len() {
                    return Err(bad);
                }
                return Ok(chosen(env, &args[i as usize]));
            }
            let want = env.control(|| a.val(0))?;
            let mut i = 1;
            while i + 1 < args.len() {
                if env.control(|| a.val(i))?.compare(&want).is_eq() {
                    return Ok(chosen(env, &args[i + 1]));
                }
                i += 2;
            }
            return Ok(chosen(
                env,
                args.get(i).unwrap_or(&Expr::Err(ErrorKind::NA)),
            ));
        }
        _ => {}
    }
    if name == "SEQUENCE" {
        if !(1..=4).contains(&a.len()) {
            return Err(bad);
        }
        let (rows, cols) = (
            u32::try_from(a.int(0)?).map_err(|_| bad)?,
            u32::try_from(if a.has(1) { a.int(1)? } else { 1 }).map_err(|_| bad)?,
        );
        let (start, step) = (a.num_or(2, 1.0)?, a.num_or(3, 1.0)?);
        return Ok(Arg::Grid(Grid::new(
            cols,
            (0..Grid::size(cols, rows)?)
                .map(|i| Computed {
                    value: Value::num(start + i as f64 * step),
                    format: Format::Auto,
                })
                .collect(),
        )));
    }
    let mut g = a.grid(0)?;
    match name {
        "TRANSPOSE" if args.len() == 1 => g = g.transpose(),
        "FILTER" if (2..=3).contains(&a.len()) => {
            let mask = a.grid(1)?;
            let vertical = mask.cols == 1 && mask.rows() == g.rows();
            if !vertical && !(mask.rows() == 1 && mask.cols == g.cols) {
                return Err(bad);
            }
            let mut kept = vec![];
            for (i, c) in mask.cells.iter().enumerate() {
                if c.value.as_bool()? {
                    kept.push(i as u32);
                }
            }
            if kept.is_empty() {
                return if a.has(2) {
                    Ok(Arg::Grid(a.grid(2)?))
                } else {
                    Err(ErrorKind::NA)
                };
            }
            if !vertical {
                g = g.transpose();
            }
            g = g.rows_in(&kept);
            if !vertical {
                g = g.transpose();
            }
        }
        "UNIQUE" | "SORT" => {
            if !(1..=if name == "SORT" { 4 } else { 3 }).contains(&args.len()) {
                return Err(bad);
            }
            let across = a.has(if name == "SORT" { 3 } else { 1 })
                && a.val(if name == "SORT" { 3 } else { 1 })?.as_bool()?;
            if across {
                g = g.transpose();
            }
            let mut rows: Vec<_> = (0..g.rows()).collect();
            if name == "UNIQUE" {
                let mut seen = HashMap::new();
                let keys: Vec<_> = rows
                    .iter()
                    .map(|&r| {
                        let row: Vec<_> = (0..g.cols)
                            .map(|c| match &g.at(r, c).value {
                                Value::Num(n) => Value::Num(n + 0.0),
                                v => v.clone(),
                            })
                            .collect();
                        let key = format!("{row:?}").to_lowercase();
                        let count = seen.entry(key.clone()).or_insert((r, 0));
                        count.1 += 1;
                        key
                    })
                    .collect();
                let once = a.has(2) && a.val(2)?.as_bool()?;
                rows.retain(|r| {
                    let (first, count) = seen[&keys[*r as usize]];
                    *r == first && (!once || count == 1)
                });
            } else {
                let c = if a.has(1) { a.int(1)? } else { 1 };
                if c < 1 || c > i64::from(g.cols) {
                    return Err(bad);
                }
                let order = a.num_or(2, 1.0)?;
                if ![-1.0, 0.0, 1.0].contains(&order) {
                    return Err(bad);
                }
                rows.sort_by(|&r, &s| {
                    let (x, y) = (&g.at(r, c as u32 - 1).value, &g.at(s, c as u32 - 1).value);
                    (x == &Value::Empty)
                        .cmp(&(y == &Value::Empty))
                        .then_with(|| {
                            if order > 0.0 {
                                x.compare(y)
                            } else {
                                y.compare(x)
                            }
                        })
                });
            }
            if rows.is_empty() {
                return Err(ErrorKind::NA);
            }
            g = g.rows_in(&rows);
            if across {
                g = g.transpose();
            }
        }
        _ => return Err(bad),
    }
    Ok(Arg::Grid(g))
}
