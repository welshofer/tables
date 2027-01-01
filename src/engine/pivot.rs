use super::Rect;
use super::eval::{Computed, Env, Res};
use super::parse::Expr;
use super::value::{ErrorKind, Value};
use std::sync::Arc;

pub(crate) trait Source {
    fn get(&self, value: &str, items: &[(String, Value)]) -> Res<Computed>;
}

pub(crate) struct Pivot {
    pub range: Rect,
    pub source: Arc<dyn Source + Send + Sync>,
}

pub(crate) fn get(env: &Env<'_>, args: &[Expr]) -> Res<Computed> {
    if args.len() < 2 || args.len() % 2 != 0 || args.iter().any(|arg| matches!(arg, Expr::Missing))
    {
        return Err(ErrorKind::Value);
    }
    let Expr::Ref(reference) = &args[1] else {
        return Err(ErrorKind::Ref);
    };
    let r = reference.rect();
    let pivot = env
        .pivots
        .iter()
        .find(|p| r.is_single() && p.range.contains(r.min))
        .ok_or(ErrorKind::Ref)?;
    env.read(pivot.range);
    let name = env.eval(&args[0]).as_text()?;
    let mut items = vec![];
    for pair in args[2..].chunks_exact(2) {
        let field = env.eval(&pair[0]).as_text()?.to_string();
        let item = env.eval(&pair[1]);
        if let Value::Err(error) = item {
            return Err(error);
        }
        items.push((field, item));
    }
    pivot.source.get(&name, &items)
}
