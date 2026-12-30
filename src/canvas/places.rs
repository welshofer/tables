//! Which row and column of its tab in Google Sheets each one of a linked table is about. As long
//! as nobody changes their order, it is the one at the same place. Undo takes this along with the
//! table, so that it always tells the difference, whatever Google has seen meanwhile.

use super::moving::Order;
use serde::{Deserialize, Serialize};

/// A name for each column and row that stays with it. After the end of a list it is the number.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Places {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    cols: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    rows: Vec<u32>,
}

fn long(list: &[u32], length: usize) -> Vec<u32> {
    let all = 0..length as u32;
    all.map(|n| list.get(n as usize).copied().unwrap_or(n))
        .collect()
}

/// The moves that make `to` of `from`, one after the other.
#[cfg(any(target_os = "macos", test))]
fn moves(cols: bool, from: &[u32], to: &[u32]) -> Vec<Order> {
    let length = from.len().max(to.len());
    let (mut now, to) = (long(from, length), long(to, length));
    let mut out = vec![];
    for at in 0..length {
        let Some(ahead) = now[at..].iter().position(|n| *n == to[at]) else {
            continue;
        };
        if ahead == 0 {
            continue;
        }
        let start = at + ahead;
        let together = now[start..].iter().zip(&to[at..]);
        let count = together.take_while(|(a, b)| a == b).count();
        // Two parts change places. It is the same whichever of them moves, so the smaller one does.
        let after = to[at + count..].starts_with(&now[at..start]);
        let [first, last, target] = match after && ahead < count {
            true => [at, start - 1, at + count],
            false => [start, start + count - 1, at],
        };
        out.push(Order {
            cols,
            block: [first as u32, last as u32],
            to: target as u32,
        });
        now[at..start + count].rotate_left(ahead);
    }
    out
}

impl Places {
    fn axis(&mut self, cols: bool) -> &mut Vec<u32> {
        match cols {
            true => &mut self.cols,
            false => &mut self.rows,
        }
    }

    fn put(&mut self, cols: bool, mut list: Vec<u32>) {
        while list.last().is_some_and(|n| *n as usize + 1 == list.len()) {
            list.pop();
        }
        *self.axis(cols) = list;
    }

    /// Whether every row and column is at its own place, as in most tables.
    pub(super) fn is_usual(&self) -> bool {
        self.cols.is_empty() && self.rows.is_empty()
    }

    /// Whether each name is there once.
    pub(super) fn is_sound(&self) -> bool {
        [&self.cols, &self.rows].into_iter().all(|list| {
            let mut seen = vec![false; list.len()];
            list.iter().all(|n| {
                let new = seen.get_mut(*n as usize);
                new.is_some_and(|seen| !std::mem::replace(seen, true))
            })
        })
    }

    /// Follows rows or columns that change places.
    pub(super) fn turn(&mut self, order: &Order) {
        let (_, end) = order.reach();
        let list = self.axis(order.cols);
        let old = long(list, list.len().max(end as usize + 1));
        let mut new = old.clone();
        for (at, name) in (0..).zip(old) {
            new[order.axis(at) as usize] = name;
        }
        self.put(order.cols, new);
    }

    /// The moves that lead here from how it was `before`.
    #[cfg(any(target_os = "macos", test))]
    pub(super) fn since(&self, before: &Self) -> Vec<Order> {
        let mut out = moves(true, &before.cols, &self.cols);
        out.extend(moves(false, &before.rows, &self.rows));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(first: u32, last: u32, to: u32) -> Order {
        Order {
            cols: false,
            block: [first, last],
            to,
        }
    }

    fn turned(orders: &[Order], start: &Places) -> Places {
        let mut places = start.clone();
        orders.iter().for_each(|order| places.turn(order));
        places
    }

    #[test]
    fn one_move_is_found_again_as_one_and_back() {
        for (first, last, to) in [(1, 1, 4), (4, 4, 1), (2, 5, 1), (1, 3, 6), (0, 0, 9)] {
            let there = turned(&[order(first, last, to)], &Places::default());
            assert!(there.is_sound() && !there.is_usual());
            let found = there.since(&Places::default());
            assert_eq!(found.len(), 1, "{first}-{last} to {to}: {found:?}");
            assert_eq!(turned(&found, &Places::default()), there);
            let back = Places::default().since(&there);
            assert_eq!(back.len(), 1);
            assert!(turned(&back, &there).is_usual());
        }
    }

    #[test]
    fn a_move_stays_the_same_when_others_come_in() {
        for first in 0..6 {
            for last in first..6 {
                for to in (0..6 - (last - first)).filter(|to| *to != first) {
                    let old = order(first, last, to);
                    let names: Vec<_> = (0..6).collect();
                    let after = |order: &Order, names: &[u32]| {
                        let mut out = vec![0; names.len()];
                        for (at, name) in (0..).zip(names) {
                            out[order.axis(at) as usize] = *name;
                        }
                        out
                    };
                    for at in 0..=6 {
                        let (new, there) = old.beside(at, 2);
                        let mut wide = names.clone();
                        wide.splice(at as usize..at as usize, [90, 91]);
                        let mut out = after(&new, &wide);
                        let new: Vec<_> =
                            out.splice(there as usize..there as usize + 2, []).collect();
                        assert_eq!(
                            (new, out),
                            (vec![90, 91], after(&old, &names)),
                            "{old:?} {at}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn any_order_is_reached_from_any_other_one() {
        let mut luck = 7_u32;
        let mut next = |most: u32| {
            luck = luck.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (luck >> 16) % most
        };
        for _ in 0..200 {
            let mut some = || {
                let mut places = Places::default();
                for _ in 0..next(6) {
                    let first = next(8);
                    let last = first + next(3);
                    places.turn(&order(first, last, next(9)));
                }
                places
            };
            let (a, b) = (some(), some());
            let moves = b.since(&a);
            assert_eq!(turned(&moves, &a), b, "{a:?} {b:?} {moves:?}");
        }
        let twice = Places {
            rows: vec![0, 0],
            ..Places::default()
        };
        assert!(!twice.is_sound());
    }
}
