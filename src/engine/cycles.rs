//! Visit dependencies first, keeping every member of a circle together.

use super::{Formula, Pos, Rect, reads_in};
use std::{collections::BTreeMap, collections::HashMap, sync::Arc};

struct Visit {
    index: usize,
    low: usize,
    open: bool,
}

pub(super) fn order(
    formulas: &BTreeMap<Pos, Arc<Formula>>,
    found: &BTreeMap<Pos, Vec<Rect>>,
    used: (u32, u32),
    traced: bool,
) -> Vec<(Pos, bool)> {
    let mut ordered = Vec::with_capacity(formulas.len());
    walk(formulas, found, used, traced, |members, circular| {
        ordered.extend(members.iter().map(|p| (*p, circular)));
    });
    ordered
}

pub(super) fn components(
    formulas: &BTreeMap<Pos, Arc<Formula>>,
    found: &BTreeMap<Pos, Vec<Rect>>,
    used: (u32, u32),
    traced: bool,
) -> Vec<(Vec<Pos>, bool)> {
    let mut ordered = Vec::new();
    walk(formulas, found, used, traced, |members, circular| {
        ordered.push((members.to_vec(), circular));
    });
    ordered
}

fn walk(
    formulas: &BTreeMap<Pos, Arc<Formula>>,
    found: &BTreeMap<Pos, Vec<Rect>>,
    used: (u32, u32),
    traced: bool,
    mut finish: impl FnMut(&[Pos], bool),
) {
    let read = |at: Pos| {
        formulas[&at]
            .reads
            .as_deref()
            .filter(|_| !traced)
            .unwrap_or_else(|| found.get(&at).map_or(&[], |r| &r[..]))
    };
    let mut visits: HashMap<Pos, Visit> = HashMap::with_capacity(formulas.len());
    let mut members = Vec::new();
    let mut stack = Vec::new();
    let enter = |at, visits: &mut HashMap<Pos, Visit>, members: &mut Vec<Pos>| {
        let index = visits.len();
        visits.insert(
            at,
            Visit {
                index,
                low: index,
                open: true,
            },
        );
        members.push(at);
        let reads: Vec<_> = read(at)
            .iter()
            .flat_map(|r| reads_in(formulas, *r, used))
            .collect();
        (at, reads.into_iter())
    };
    for &root in formulas.keys() {
        if visits.contains_key(&root) {
            continue;
        }
        stack.push(enter(root, &mut visits, &mut members));
        while let Some((at, reads)) = stack.last_mut() {
            let at = *at;
            if let Some(next) = reads.next() {
                match visits.get(&next) {
                    None => stack.push(enter(next, &mut visits, &mut members)),
                    Some(visit) if visit.open => {
                        let index = visit.index;
                        let visit = visits.get_mut(&at).unwrap();
                        visit.low = visit.low.min(index);
                    }
                    _ => {}
                }
                continue;
            }
            let low = visits[&at].low;
            if low == visits[&at].index {
                let start = members.iter().rposition(|p| *p == at).unwrap();
                let circular = members.len() - start > 1 || read(at).iter().any(|r| r.contains(at));
                for member in &members[start..] {
                    visits.get_mut(member).unwrap().open = false;
                }
                finish(&members[start..], circular);
                members.truncate(start);
            }
            stack.pop();
            if let Some((parent, _)) = stack.last() {
                let parent = visits.get_mut(parent).unwrap();
                parent.low = parent.low.min(low);
            }
        }
    }
}
