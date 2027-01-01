//! Small shared blocks keep editing and undo from copying a whole table.

use super::{Cell, Pos};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::{Bound, Index, RangeBounds},
    sync::Arc,
};

fn block(p: Pos) -> (u32, u32) {
    (p.col, p.row / 256)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cells {
    pub(super) blocks: BTreeMap<(u32, u32), Arc<BTreeMap<Pos, Cell>>>,
    len: usize,
}

impl Cells {
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn get(&self, at: &Pos) -> Option<&Cell> {
        self.blocks.get(&block(*at))?.get(at)
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = (&Pos, &Cell)> {
        self.blocks.values().flat_map(|cells| cells.iter())
    }

    pub fn keys(&self) -> impl DoubleEndedIterator<Item = &Pos> {
        self.iter().map(|(at, _)| at)
    }

    pub fn values(&self) -> impl DoubleEndedIterator<Item = &Cell> {
        self.iter().map(|(_, cell)| cell)
    }

    pub fn last_key_value(&self) -> Option<(&Pos, &Cell)> {
        self.blocks.last_key_value()?.1.last_key_value()
    }

    pub fn range(
        &self,
        range: impl RangeBounds<Pos>,
    ) -> impl DoubleEndedIterator<Item = (&Pos, &Cell)> {
        let owned = |b: Bound<&Pos>| b.map(|p| *p);
        let (start, end) = (owned(range.start_bound()), owned(range.end_bound()));
        let edge = |b: Bound<Pos>| match b {
            Bound::Included(p) | Bound::Excluded(p) => Bound::Included(block(p)),
            Bound::Unbounded => Bound::Unbounded,
        };
        self.blocks
            .range((edge(start), edge(end)))
            .flat_map(move |(_, cells)| cells.range((start, end)))
    }

    pub(super) fn insert(&mut self, at: Pos, cell: Cell) -> Option<Cell> {
        let cells = self.blocks.entry(block(at)).or_default();
        let previous = Arc::make_mut(cells).insert(at, cell);
        self.len += usize::from(previous.is_none());
        previous
    }

    pub(super) fn remove(&mut self, at: &Pos) -> Option<Cell> {
        let key = block(*at);
        let cells = self.blocks.get_mut(&key)?;
        let previous = Arc::make_mut(cells).remove(at);
        self.len -= usize::from(previous.is_some());
        if cells.is_empty() {
            self.blocks.remove(&key);
        }
        previous
    }

    pub(super) fn changed(&self, other: &Self) -> Vec<Pos> {
        let blocks: BTreeSet<_> = self
            .blocks
            .keys()
            .chain(other.blocks.keys())
            .copied()
            .collect();
        let empty = BTreeMap::new();
        let mut changed = Vec::new();
        for key in blocks {
            let (a, b) = (self.blocks.get(&key), other.blocks.get(&key));
            if a.zip(b).is_some_and(|(a, b)| Arc::ptr_eq(a, b)) {
                continue;
            }
            let (a, b) = (a.map_or(&empty, Arc::as_ref), b.map_or(&empty, Arc::as_ref));
            let (mut a, mut b) = (a.iter().peekable(), b.iter().peekable());
            while a.peek().is_some() || b.peek().is_some() {
                match (a.peek(), b.peek()) {
                    (Some((p, x)), Some((q, y))) if p == q => {
                        if x != y {
                            changed.push(**p);
                        }
                        a.next();
                        b.next();
                    }
                    (Some((p, _)), Some((q, _))) if p < q => {
                        changed.push(**p);
                        a.next();
                    }
                    (_, Some((q, _))) => {
                        changed.push(**q);
                        b.next();
                    }
                    (Some((p, _)), None) => {
                        changed.push(**p);
                        a.next();
                    }
                    (None, None) => break,
                }
            }
        }
        changed
    }
}

impl Index<&Pos> for Cells {
    type Output = Cell;

    fn index(&self, at: &Pos) -> &Cell {
        self.get(at).expect("the cell exists")
    }
}

impl<'a> IntoIterator for &'a Cells {
    type Item = (&'a Pos, &'a Cell);
    type IntoIter = Box<dyn DoubleEndedIterator<Item = Self::Item> + 'a>;

    fn into_iter(self) -> Self::IntoIter {
        Box::new(self.iter())
    }
}

impl IntoIterator for Cells {
    type Item = (Pos, Cell);
    type IntoIter = Box<dyn Iterator<Item = Self::Item>>;

    fn into_iter(self) -> Self::IntoIter {
        Box::new(self.blocks.into_values().flat_map(|cells| {
            Arc::try_unwrap(cells)
                .unwrap_or_else(|cells| (*cells).clone())
                .into_iter()
        }))
    }
}

impl FromIterator<(Pos, Cell)> for Cells {
    fn from_iter<T: IntoIterator<Item = (Pos, Cell)>>(iter: T) -> Self {
        let mut cells = Self::default();
        for (at, cell) in iter {
            cells.insert(at, cell);
        }
        cells
    }
}
