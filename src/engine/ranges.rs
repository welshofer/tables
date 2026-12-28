//! Selecting, joining and reshaping rectangular arguments.
use super::eval::{Arg, Computed, Env, Grid, Res};
use super::functions::Args;
use super::parse::Expr;
use super::value::{ErrorKind, Format, Value};

const BAD: ErrorKind = ErrorKind::Value;

pub(super) fn known(name: &str) -> bool {
    matches!(
        name,
        "SORTBY" | "TAKE" | "DROP" | "CHOOSECOLS" | "CHOOSEROWS"
    ) || matches!(name, "HSTACK" | "VSTACK" | "TOCOL" | "TOROW")
}

pub(super) fn select(g: &Grid, rows: &[u32], cols: &[u32]) -> Grid {
    Grid::new(
        cols.len() as u32,
        rows.iter()
            .flat_map(|&r| cols.iter().map(move |&c| g.at(r, c).clone()))
            .collect(),
    )
}

fn part(len: u32, count: i64, drop: bool) -> Vec<u32> {
    let k = count.unsigned_abs().min(u64::from(len)) as u32;
    let (start, end) = match (drop, count < 0) {
        (false, false) => (0, k),
        (false, true) => (len - k, len),
        (true, false) => (k, len),
        (true, true) => (0, len - k),
    };
    (start..end).collect()
}

pub(super) fn call(env: &Env<'_>, name: &str, args: &[Expr]) -> Res<Arg> {
    let a = Args { env, args };
    if matches!(name, "SORT" | "SORTBY") {
        return sort(&a, name).map(Arg::Grid);
    }
    let mut g = if matches!(name, "HSTACK" | "VSTACK") {
        env.grid(&env.arg(args.first().ok_or(BAD)?))?
    } else {
        a.grid(0)?
    };
    let (rows, cols): (Vec<_>, Vec<_>) = ((0..g.rows()).collect(), (0..g.cols).collect());
    match name {
        "TAKE" | "DROP" => {
            if !(2..=3).contains(&a.len()) || (!a.has(1) && !a.has(2)) {
                return Err(BAD);
            }
            let drop = name == "DROP";
            let rows = part(
                g.rows(),
                a.num_or(1, if drop { 0.0 } else { f64::from(g.rows()) })?
                    .trunc() as i64,
                drop,
            );
            let cols = part(
                g.cols,
                a.num_or(2, if drop { 0.0 } else { f64::from(g.cols) })?
                    .trunc() as i64,
                drop,
            );
            if rows.is_empty() || cols.is_empty() {
                return Err(BAD);
            }
            g = select(&g, &rows, &cols);
        }
        "CHOOSECOLS" | "CHOOSEROWS" => {
            if a.len() < 2 {
                return Err(BAD);
            }
            let vertical = name == "CHOOSEROWS";
            let n = if vertical { g.rows() } else { g.cols };
            let picked: Vec<_> = (1..a.len())
                .map(|i| {
                    let k = a.num(i)?.trunc() as i64;
                    if k == 0 || k.unsigned_abs() > u64::from(n) {
                        return Err(BAD);
                    }
                    Ok(if k < 0 {
                        (i64::from(n) + k) as u32
                    } else {
                        k as u32 - 1
                    })
                })
                .collect::<Res<_>>()?;
            Grid::size(
                if vertical {
                    g.cols
                } else {
                    picked.len() as u32
                },
                if vertical {
                    picked.len() as u32
                } else {
                    g.rows()
                },
            )?;
            g = if vertical {
                select(&g, &picked, &cols)
            } else {
                select(&g, &rows, &picked)
            };
        }
        "HSTACK" | "VSTACK" => {
            let mut grids = vec![g];
            grids.extend(
                (1..a.len())
                    .map(|i| env.grid(&env.arg(&args[i])))
                    .collect::<Res<Vec<_>>>()?,
            );
            let horizontal = name == "HSTACK";
            let cols = grids.iter().map(|g| g.cols);
            let rows = grids.iter().map(Grid::rows);
            let (width, height) = if horizontal {
                (cols.sum(), rows.max().unwrap_or(0))
            } else {
                (cols.max().unwrap_or(0), rows.sum())
            };
            let mut cells = vec![
                Computed {
                    value: Value::Err(ErrorKind::NA),
                    format: Format::Auto
                };
                Grid::size(width, height)?
            ];
            let mut offset = 0;
            for g in grids {
                for r in 0..g.rows() {
                    for c in 0..g.cols {
                        let (dr, dc) = if horizontal {
                            (r, c + offset)
                        } else {
                            (r + offset, c)
                        };
                        cells[(dr * width + dc) as usize] = g.at(r, c).clone();
                    }
                }
                offset += if horizontal { g.cols } else { g.rows() };
            }
            g = Grid::new(width, cells);
        }
        "TOCOL" | "TOROW" => {
            if !(1..=3).contains(&a.len()) {
                return Err(BAD);
            }
            let ignore = a.num_or(1, 0.0)?;
            if ![0.0, 1.0, 2.0, 3.0].contains(&ignore) {
                return Err(BAD);
            }
            let by_column = a.has(2) && a.val(2)?.as_bool()?;
            let cells: Vec<_> = (0..g.cells.len())
                .map(|i| {
                    if by_column {
                        g.at(i as u32 % g.rows(), i as u32 / g.rows())
                    } else {
                        &g.cells[i]
                    }
                })
                .filter(|c| {
                    !(ignore as u8 & 1 != 0 && c.value == Value::Empty)
                        && !(ignore as u8 & 2 != 0 && matches!(c.value, Value::Err(_)))
                })
                .map(|c| {
                    let mut c = c.clone();
                    if c.value == Value::Empty {
                        c.value = Value::Num(0.0);
                    }
                    c
                })
                .collect();
            if cells.is_empty() {
                return Err(BAD);
            }
            g = Grid::new(
                if name == "TOROW" {
                    cells.len() as u32
                } else {
                    1
                },
                cells,
            );
        }
        _ => return Err(BAD),
    }
    Ok(Arg::Grid(g))
}

fn sort(a: &Args<'_, '_>, name: &str) -> Res<Grid> {
    let g = a.grid(0)?;
    if name == "SORTBY" && a.len() < 2 {
        return Err(BAD);
    }
    let mut keys = vec![];
    for i in (1..a.len().max(2)).step_by(2) {
        let arg = a
            .args
            .get(i)
            .filter(|e| !matches!(e, Expr::Missing))
            .map(|e| a.env.arg(e));
        let key = match arg {
            Some(arg)
                if name == "SORTBY"
                    || matches!(arg, Arg::Grid(_))
                    || matches!(a.args.get(i), Some(Expr::Ref(r)) if r.end.is_some())
                    || matches!(arg, Arg::Range(r) if !r.is_single() || g.rows() == 1) =>
            {
                let key = a.env.grid(&arg)?;
                if key.cols != 1 || key.rows() != g.rows() {
                    return Err(BAD);
                }
                key
            }
            arg if name == "SORT" => {
                let col = arg
                    .as_ref()
                    .map_or(Ok(1.0), |v| a.env.scalar(v).as_num())?
                    .trunc() as i64;
                if col < 1 || col > i64::from(g.cols) {
                    return Err(BAD);
                }
                select(&g, &(0..g.rows()).collect::<Vec<_>>(), &[col as u32 - 1])
            }
            _ => return Err(BAD),
        };
        let order = a.num_or(i + 1, 1.0)?;
        if ![-1.0, 1.0].contains(&order) && !(name == "SORT" && order == 0.0) {
            return Err(BAD);
        }
        keys.push((key, order > 0.0));
    }
    let mut rows: Vec<_> = (0..g.rows()).collect();
    rows.sort_by(|&r, &s| {
        keys.iter()
            .map(|(key, asc)| {
                let (x, y) = (&key.at(r, 0).value, &key.at(s, 0).value);
                (x == &Value::Empty)
                    .cmp(&(y == &Value::Empty))
                    .then_with(|| if *asc { x.compare(y) } else { y.compare(x) })
            })
            .find(|order| !order.is_eq())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    Ok(select(&g, &rows, &(0..g.cols).collect::<Vec<_>>()))
}
