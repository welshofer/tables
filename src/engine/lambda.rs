//! Named callbacks share a bounded amount of work, including nested callbacks.
use super::eval::{Arg, Computed, Env, Grid, Named, Res, several};
use super::functions::Args;
use super::parse::Expr;
use super::value::{ErrorKind, Value};
use std::{cell::Cell, collections::HashSet, sync::Arc};

#[derive(Debug)]
pub struct Lambda {
    params: Vec<String>,
    body: Expr,
    pub(super) names: Option<Arc<Named>>,
}

thread_local! {
    static WORK: Cell<(usize, usize)> = const { Cell::new((0, 0)) };
}
struct Call;
impl Call {
    fn enter() -> Res<Self> {
        WORK.with(|work| {
            let (depth, left) = work.get();
            let left = if depth == 0 { 100_000 } else { left };
            if depth >= 64 || left == 0 {
                return Err(ErrorKind::Limit);
            }
            work.set((depth + 1, left));
            Ok(Self)
        })
    }
}
impl Drop for Call {
    fn drop(&mut self) {
        WORK.with(|work| {
            let (depth, left) = work.get();
            work.set((depth - 1, left));
        });
    }
}

pub(crate) fn known(name: &str) -> bool {
    matches!(name, "LAMBDA" | "MAP" | "REDUCE" | "SCAN")
        || matches!(name, "BYROW" | "BYCOL" | "MAKEARRAY")
}

pub(super) fn build(env: &Env<'_>, args: &[Expr]) -> Res<Arg> {
    let (body, params) = args.split_last().ok_or(ErrorKind::Value)?;
    fn unsupported(e: &Expr) -> bool {
        match e {
            Expr::Call(n, a) => {
                let named = |i| matches!(a.get(i), Some(Expr::Name(_)));
                (matches!(&**n, "SUMIF" | "AVERAGEIF" | "LOOKUP")
                    && (named(usize::from(n == "LOOKUP")) || named(2)))
                    || a.iter().any(unsupported)
            }
            Expr::Apply(f, a) => unsupported(f) || a.iter().any(unsupported),
            Expr::Binary(_, a, b) => unsupported(a) || unsupported(b),
            Expr::Neg(a) | Expr::Plus(a) | Expr::Percent(a) => unsupported(a),
            _ => false,
        }
    }
    let body = if unsupported(body) {
        Expr::Err(ErrorKind::Callback)
    } else {
        body.clone()
    };
    let params: Vec<_> = params
        .iter()
        .map(|e| match e {
            Expr::Name(name) => Ok(name.clone()),
            _ => Err(ErrorKind::Value),
        })
        .collect::<Res<_>>()?;
    if params.len() > 32 || params.iter().collect::<HashSet<_>>().len() != params.len() {
        return Err(ErrorKind::Value);
    }
    Ok(Arg::Func(Arc::new(Lambda {
        params,
        body,
        names: env.names.clone(),
    })))
}

fn function(arg: Arg) -> Res<Arc<Lambda>> {
    match arg {
        Arg::Func(f) => Ok(f),
        Arg::Val(Value::Err(e)) => Err(e),
        _ => Err(ErrorKind::Value),
    }
}

fn invoke(env: &Env<'_>, f: &Lambda, args: Vec<Arg>) -> Res<Arg> {
    let _call = Call::enter()?;
    if args.len() != f.params.len() {
        return Err(ErrorKind::Value);
    }
    WORK.with(|work| {
        let (depth, left) = work.get();
        work.set((depth, left - 1));
    });
    let mut env = env.clone();
    env.names = f.names.clone();
    for (name, value) in f.params.iter().zip(args) {
        env = env.bound(name.clone(), value);
    }
    Ok(env.arg(&f.body))
}

pub(super) fn apply(env: &Env<'_>, f: Arg, args: &[Expr]) -> Res<Arg> {
    let _call = Call::enter()?;
    let f = function(f)?;
    invoke(env, &f, args.iter().map(|e| env.arg(e)).collect())
}

fn scalar(env: &Env<'_>, arg: &Arg) -> Res<Computed> {
    if several(arg) || matches!(arg, Arg::Func(_)) {
        return Err(ErrorKind::Value);
    }
    Ok(env.computed(&Expr::Cached(arg.clone(), None)))
}

pub(super) fn call(env: &Env<'_>, name: &str, args: &[Expr]) -> Res<Arg> {
    if name == "LAMBDA" {
        return build(env, args);
    }
    let _call = Call::enter()?;
    let a = Args { env, args };
    let f = function(env.arg(args.last().ok_or(ErrorKind::Value)?))?;
    let (cols, cells) = match name {
        "MAP" => {
            if args.len() < 2 {
                return Err(ErrorKind::Value);
            }
            let grids = (0..args.len() - 1)
                .map(|i| a.grid(i))
                .collect::<Res<Vec<_>>>()?;
            let g = &grids[0];
            if grids
                .iter()
                .any(|x| (x.cols, x.rows()) != (g.cols, g.rows()))
            {
                return Err(ErrorKind::Value);
            }
            let cells = (0..g.cells.len())
                .map(|i| {
                    let values = grids.iter().map(|g| Arg::One(g.cells[i].clone())).collect();
                    scalar(env, &invoke(env, &f, values)?)
                })
                .collect::<Res<Vec<_>>>()?;
            (g.cols, cells)
        }
        "REDUCE" | "SCAN" => {
            if args.len() != 3 {
                return Err(ErrorKind::Value);
            }
            let g = a.grid(1)?;
            let mut acc = env.arg(&args[0]);
            if !several(&acc) {
                acc = Arg::One(Computed {
                    value: env.scalar(&acc),
                    format: env.arg_format(&acc, &args[0]),
                });
            }
            let mut cells = vec![];
            for c in g.cells.iter() {
                acc = invoke(env, &f, vec![acc, Arg::One(c.clone())])?;
                if name == "SCAN" {
                    cells.push(scalar(env, &acc)?);
                }
            }
            if name == "REDUCE" {
                return Ok(acc);
            }
            (g.cols, cells)
        }
        "BYROW" | "BYCOL" => {
            if args.len() != 2 {
                return Err(ErrorKind::Value);
            }
            let g = a.grid(0)?;
            let vertical = name == "BYROW";
            let cells = (0..if vertical { g.rows() } else { g.cols })
                .map(|i| {
                    let rows = if vertical {
                        vec![i]
                    } else {
                        (0..g.rows()).collect()
                    };
                    let cols = if vertical {
                        (0..g.cols).collect()
                    } else {
                        vec![i]
                    };
                    let value = Arg::Grid(super::ranges::select(&g, &rows, &cols));
                    scalar(env, &invoke(env, &f, vec![value])?)
                })
                .collect::<Res<Vec<_>>>()?;
            if vertical {
                (1, cells)
            } else {
                (g.cols, cells)
            }
        }
        "MAKEARRAY" => {
            if args.len() != 3 {
                return Err(ErrorKind::Value);
            }
            let rows = u32::try_from(a.int(0)?).map_err(|_| ErrorKind::Value)?;
            let cols = u32::try_from(a.int(1)?).map_err(|_| ErrorKind::Value)?;
            let cells = (0..Grid::size(cols, rows)?)
                .map(|i| {
                    let values = [i as u32 / cols + 1, i as u32 % cols + 1]
                        .map(|n| Arg::Val(Value::Num(f64::from(n))))
                        .to_vec();
                    scalar(env, &invoke(env, &f, values)?)
                })
                .collect::<Res<Vec<_>>>()?;
            (cols, cells)
        }
        _ => return Err(ErrorKind::Name),
    };
    Ok(Arg::Grid(Grid::new(cols, cells)))
}
