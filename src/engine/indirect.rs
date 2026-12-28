//! Single-cell addresses written as text, in local or another table's coordinates.

use super::{
    eval::{Env, Res},
    functions::Args,
    parse::{self, Expr},
    refs::{MAX_COLS, MAX_ROWS, Pos, Rect},
    value::ErrorKind,
};

fn band(env: &Env<'_>) -> Rect {
    env.references
        .bands
        .iter()
        .find(|r| r.contains(env.at))
        .copied()
        .unwrap_or(Rect::new(
            Pos::new(0, 0),
            Pos::new(MAX_COLS - 1, MAX_ROWS - 1),
        ))
}

fn r1c1(text: &str, at: Pos) -> Res<Pos> {
    let axis = |s: &str, own: u32, limit: u32| {
        let n = if s.is_empty() {
            i64::from(own)
        } else if let Some(s) = s.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            s.parse::<i64>()
                .ok()
                .and_then(|n| n.checked_add(i64::from(own)))
                .ok_or(ErrorKind::Ref)?
        } else {
            s.parse::<i64>()
                .ok()
                .and_then(|n| n.checked_sub(1))
                .ok_or(ErrorKind::Ref)?
        };
        if (0..i64::from(limit)).contains(&n) {
            Ok(n as u32)
        } else {
            Err(ErrorKind::Ref)
        }
    };
    let text = text.to_ascii_uppercase();
    let (row, col) = text
        .strip_prefix('R')
        .and_then(|s| s.split_once('C'))
        .ok_or(ErrorKind::Ref)?;
    Ok(Pos::new(
        axis(col, at.col, MAX_COLS)?,
        axis(row, at.row, MAX_ROWS)?,
    ))
}

pub(super) fn range(env: &Env<'_>, args: &[Expr]) -> Res<Rect> {
    let a = Args { env, args };
    if !(1..=2).contains(&a.len()) {
        return Err(ErrorKind::Value);
    }
    let text = a.text(0)?;
    let text = text.trim();
    let (target, address) = match text.rsplit_once("::").or_else(|| text.rsplit_once('!')) {
        Some((name, address)) => {
            let name = name.trim();
            let name = name
                .strip_prefix('\'')
                .and_then(|s| s.strip_suffix('\''))
                .unwrap_or(name)
                .replace("''", "'");
            let key = name.to_uppercase();
            let (_, target) = env
                .references
                .tables
                .iter()
                .find(|(t, _)| t.to_uppercase() == key)
                .ok_or(ErrorKind::Ref)?;
            (*target, address.trim())
        }
        None => (band(env), text),
    };
    let mut r = if a.has(1) && !a.val(1)?.as_bool()? {
        if address.contains(':') {
            return Err(ErrorKind::Ref);
        }
        let at = Pos::new(env.at.col - band(env).min.col, env.at.row);
        Rect::cell(r1c1(address, at)?)
    } else {
        let Expr::Ref(reference) = parse::parse(address).map_err(|_| ErrorKind::Ref)? else {
            return Err(ErrorKind::Ref);
        };
        if reference.end.is_some() || reference.start.col.is_none() || reference.start.row.is_none()
        {
            return Err(ErrorKind::Ref);
        }
        reference.rect()
    };
    if r.max.col >= target.cols() || r.max.row >= target.rows() {
        return Err(ErrorKind::Ref);
    }
    r.min.col += target.min.col;
    r.max.col += target.min.col;
    Ok(r)
}
