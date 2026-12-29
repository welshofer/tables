//! Error navigation uses calculated results, never a search of displayed text.

use super::{Canvas, names, references};
use crate::engine::Value;
use crate::theme::{Theme, font};
use rune::{El, Tx, col, text};

pub(super) fn local_error(
    expr: &crate::engine::parse::Expr,
    env: &crate::engine::eval::Env<'_>,
    error: crate::engine::value::ErrorKind,
    contains_error: &impl Fn(crate::engine::Rect) -> bool,
) -> bool {
    use crate::engine::parse::Expr;
    let mut reads_error = false;
    expr.each_ref(&mut |r| {
        reads_error |= contains_error(r.rect());
    });
    let many = |expr: &Expr| match env.arg(expr) {
        crate::engine::eval::Arg::Range(range) => !range.is_single(),
        crate::engine::eval::Arg::Grid(grid) => grid.cells.len() > 1,
        _ => false,
    };
    let several = match expr {
        Expr::Binary(_, a, b) => many(a) || many(b),
        Expr::Neg(a) | Expr::Plus(a) | Expr::Percent(a) => many(a),
        _ => false,
    };
    if several {
        return true;
    }
    if !reads_error && env.eval(expr) == Value::Err(error) {
        return true;
    }
    match expr {
        Expr::Err(_) => true,
        Expr::Neg(a) | Expr::Plus(a) | Expr::Percent(a) => {
            local_error(a, env, error, contains_error)
        }
        Expr::Binary(_, a, b) => {
            local_error(a, env, error, contains_error) || local_error(b, env, error, contains_error)
        }
        Expr::Call(_, args) => args.iter().any(|a| {
            matches!(a, Expr::Str(_)) && env.eval(a).as_num().is_err()
                || local_error(a, env, error, contains_error)
        }),
        _ => false,
    }
}

impl Canvas {
    pub(super) fn has_errors(&self) -> bool {
        let p = self.project();
        p.results.errors().any(|(i, at, _)| p.tables[i].visible(at))
    }

    pub(super) fn next_error(&mut self, back: bool, tx: &mut Tx) {
        let p = self.project();
        let place = |(i, at): (usize, crate::engine::Pos)| (i, at.row, at.col);
        let here = place(p.active);
        let mut hits: Vec<_> = p
            .results
            .errors()
            .filter(|&(i, at, _)| p.tables[i].visible(at))
            .collect();
        hits.sort_by_key(|&(i, at, _)| place((i, at)));
        let hit = if back {
            hits.iter()
                .rfind(|&&(i, at, _)| place((i, at)) < here)
                .or_else(|| hits.last())
        } else {
            hits.iter()
                .find(|&&(i, at, _)| place((i, at)) > here)
                .or_else(|| hits.first())
        };
        let Some(&(i, at, error)) = hit else {
            self.say("There are no visible errors on this canvas.".into(), tx);
            return;
        };
        let message = format!(
            "{}{}: {}",
            names::qualifier(&p.tables[i].name),
            at,
            error.explain()
        );
        self.deselect_chart(tx);
        self.raise(i);
        let p = self.project_mut();
        p.active = (i, at);
        p.far = None;
        p.selected.clear();
        p.leave_overview();
        self.reveal_cell(i, at);
        tx.blur();
        self.say(message, tx);
        tx.instant();
    }
}

pub(super) fn panel(s: &Canvas, t: &Theme) -> Option<El> {
    let p = s.project();
    let (i, at) = (p.active.0, p.cell());
    if p.tables[i].clamp(at) != at {
        return None;
    }
    let Value::Err(error) = p.results.value(i, at) else {
        return None;
    };
    let mut panel = col().key("cell-error").w_full().gap(6.0).child(
        text(error.explain())
            .key("error-explanation")
            .role("status")
            .label(error.explain())
            .font(font(12.0, 450.0))
            .color(t.danger)
            .w_full(),
    );
    if let Some((source, cell)) = p.results.error_source(&p.tables, i, at, error) {
        let name = format!("{}{}", names::qualifier(&p.tables[source].name), cell);
        let link = references::Link::cell(p.tables[source].id, cell);
        let owner = (p.tables[i].id, at);
        let canvas = p.id;
        panel = panel.child(
            text(format!("Go to {name}"))
                .key("error-source")
                .role("button")
                .label(format!("Go to the error in {name}"))
                .focusable(true)
                .tab_always(true)
                .press_on_return()
                .preserve_focus_on_press(s.is_typing() || s.renaming.is_some() || s.link_draft)
                .h(28.0)
                .w_full()
                .font(font(12.0, 450.0))
                .color(t.accent)
                .on_press(move |s: &mut Canvas, tx: &mut Tx| {
                    s.visit_connection(canvas, owner, &link, tx)
                }),
        );
    }
    Some(panel)
}
