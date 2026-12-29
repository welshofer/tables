//! Wrapping, padding, frequency counts and lookups that keep complete axes.
use super::eval::{Arg, Computed, Env, Grid, Res};
use super::functions::{self, Args};
use super::parse::Expr;
use super::value::{ErrorKind, Format, Value};

pub(crate) fn known(name: &str) -> bool {
    matches!(
        name,
        "WRAPROWS" | "WRAPCOLS" | "EXPAND" | "FREQUENCY" | "XLOOKUP" | "XMATCH"
    )
}
fn number(n: f64) -> Computed {
    Computed {
        value: Value::Num(n),
        format: Format::Auto,
    }
}

pub(super) fn call(env: &Env<'_>, name: &str, args: &[Expr]) -> Res<Arg> {
    let a = Args { env, args };
    let bad = ErrorKind::Value;
    if matches!(name, "XLOOKUP" | "XMATCH") {
        if !(if name == "XLOOKUP" { 3..=6 } else { 2..=4 }).contains(&args.len()) {
            return Err(bad);
        }
        if name == "XLOOKUP"
            && matches!((&args[1],&args[2]), (Expr::Ref(k),Expr::Ref(r))
            if k.rect().cols() == r.rect().cols() && k.rect().rows() == r.rect().rows())
        {
            return super::words::xlookup(&a);
        }
        if name == "XMATCH"
            && matches!(&args[1], Expr::Ref(_))
            && matches!(&args[0], Expr::Num(_) | Expr::Str(_) | Expr::Bool(_))
        {
            return functions::computed(env, name, args).map(Arg::One);
        }
        let keys = a.grid(1)?;
        let mode = a.num_or(if name == "XLOOKUP" { 4 } else { 2 }, 0.0)?;
        let search = a.num_or(if name == "XLOOKUP" { 5 } else { 3 }, 1.0)?;
        if name == "XMATCH" {
            let query = env.arg(&args[0]);
            let array = matches!(query, Arg::Grid(_))
                || matches!(&args[0], Expr::Ref(r) if r.end.is_some())
                || super::eval::several(&query);
            let queries = env.grid(&query)?;
            let cells = queries
                .cells
                .iter()
                .map(|c| {
                    let value = functions::grid_seek(&c.value, &keys, mode, search)
                        .map(|i| Value::Num(i as f64 + 1.0))
                        .unwrap_or_else(Value::Err);
                    Computed {
                        value,
                        format: Format::Auto,
                    }
                })
                .collect();
            let out = Grid::new(queries.cols, cells);
            return Ok(if array { Arg::Grid(out) } else { out.arg() });
        }
        let results = match env.arg(&args[2]) {
            Arg::Range(area) => {
                env.read(area);
                Ok(env.bounded(area))
            }
            arg => Err(env.grid(&arg)?),
        };
        let (width, height) = match &results {
            Ok(area) => (area.cols(), area.rows()),
            Err(g) => (g.cols, g.rows()),
        };
        let vertical = keys.cols == 1 && keys.rows() == height;
        if !vertical && (keys.rows() != 1 || keys.cols != width) {
            return Err(bad);
        }
        let index = match functions::grid_seek(&a.val(0)?, &keys, mode, search) {
            Ok(i) => i as u32,
            Err(ErrorKind::NA) if a.has(3) => return Ok(env.arg(&args[3])),
            Err(e) => return Err(e),
        };
        let (from, to) = match vertical {
            true => ([0, index], [width - 1, index]),
            false => ([index, 0], [index, height - 1]),
        };
        return Ok(match results {
            Ok(area) => Arg::Range(area.within(from, to)),
            Err(g) => {
                let span = |axis: usize| (from[axis]..=to[axis]).collect::<Vec<_>>();
                super::ranges::select(&g, &span(1), &span(0)).arg()
            }
        });
    }
    let g = a.grid(0)?;
    if name == "FREQUENCY" {
        if args.len() != 2 {
            return Err(bad);
        }
        let bins = a.grid(1)?;
        let mut limits = vec![];
        for c in bins.cells.iter() {
            match c.value {
                Value::Num(n) => limits.push((n, limits.len())),
                Value::Err(e) => return Err(e),
                _ => {}
            }
        }
        let mut counts = vec![0.0; limits.len() + 1];
        limits.sort_by(|a, b| a.0.total_cmp(&b.0));
        for c in g.cells.iter() {
            match c.value {
                Value::Num(n) => {
                    let bin = limits
                        .partition_point(|(v, _)| Value::Num(*v).compare(&Value::Num(n)).is_lt());
                    let index = limits.get(bin).map_or(limits.len(), |x| x.1);
                    counts[index] += 1.0;
                }
                Value::Err(e) => return Err(e),
                _ => {}
            }
        }
        return Ok(Arg::Grid(Grid::new(
            1,
            counts.into_iter().map(number).collect(),
        )));
    }
    if name == "EXPAND" {
        if !(1..=4).contains(&args.len()) {
            return Err(bad);
        }
        let rows = u32::try_from(if a.has(1) {
            a.int(1)?
        } else {
            i64::from(g.rows())
        })
        .map_err(|_| bad)?;
        let cols = u32::try_from(if a.has(2) {
            a.int(2)?
        } else {
            i64::from(g.cols)
        })
        .map_err(|_| bad)?;
        if rows < g.rows() || cols < g.cols {
            return Err(bad);
        }
        let pad = if a.has(3) && (rows > g.rows() || cols > g.cols) {
            env.computed(&args[3])
        } else {
            Computed {
                value: Value::Err(ErrorKind::NA),
                format: Format::Auto,
            }
        };
        let cells = (0..Grid::size(cols, rows)?)
            .map(|i| {
                let (r, c) = (i as u32 / cols, i as u32 % cols);
                if r < g.rows() && c < g.cols {
                    g.at(r, c).clone()
                } else {
                    pad.clone()
                }
            })
            .collect();
        return Ok(Arg::Grid(Grid::new(cols, cells)));
    }
    if !(2..=3).contains(&args.len()) || g.cols != 1 && g.rows() != 1 {
        return Err(bad);
    }
    let count = u32::try_from(a.int(1)?).map_err(|_| bad)?;
    if count == 0 {
        return Err(bad);
    }
    let count = count.min(g.cells.len() as u32);
    let other = (g.cells.len() as u32).div_ceil(count);
    let (cols, rows) = if name == "WRAPROWS" {
        (count, other)
    } else {
        (other, count)
    };
    let pad = if a.has(2) && (cols * rows) as usize > g.cells.len() {
        env.computed(&args[2])
    } else {
        Computed {
            value: Value::Err(ErrorKind::NA),
            format: Format::Auto,
        }
    };
    let cells = (0..Grid::size(cols, rows)?)
        .map(|i| {
            let source = if name == "WRAPROWS" {
                i
            } else {
                i % cols as usize * rows as usize + i / cols as usize
            };
            g.cells.get(source).cloned().unwrap_or_else(|| pad.clone())
        })
        .collect();
    Ok(Arg::Grid(Grid::new(cols, cells)))
}
