//! Merged cells in blocks of cells that are copied, moved or filled. They come along, and take the
//! place of others only as a whole.

use super::Table;
use super::merges::{HALF, MIXED, Merges, PART, inside};
use crate::engine::{Pos, Rect};
use std::collections::BTreeSet;

const GAP: &str = "Show what is hidden there before you put merged cells around it.";

/// The part of a list in order that is in a span, by its places in the list.
fn part(list: &[u32], low: u32, high: u32) -> Option<(u32, u32)> {
    let first = list.partition_point(|n| *n < low);
    let end = list.partition_point(|n| *n <= high);
    (first < end).then(|| (first as u32, end as u32 - 1))
}

/// The columns and rows of a block, which leave out what is hidden.
pub(super) type Block<'a> = [&'a [u32]; 2];

fn places([cols, rows]: Block<'_>, area: Rect) -> Option<Rect> {
    let (left, right) = part(cols, area.min.col, area.max.col)?;
    let (top, bottom) = part(rows, area.min.row, area.max.row)?;
    Some(Rect::new(Pos::new(left, top), Pos::new(right, bottom)))
}

fn bounds([cols, rows]: Block<'_>) -> Option<Rect> {
    let ends = |list: &[u32]| Some((*list.first()?, *list.last()?));
    let ((left, right), (top, bottom)) = (ends(cols)?, ends(rows)?);
    Some(Rect::new(Pos::new(left, top), Pos::new(right, bottom)))
}

/// Where merged cells of a block go when it is put into these columns and rows, as often as it fits.
pub(super) fn repeated(
    areas: &[Rect],
    [w, h]: [usize; 2],
    [cols, rows]: Block<'_>,
) -> Result<Vec<Rect>, &'static str> {
    let mut all = vec![];
    for top in (0..rows.len()).step_by(h) {
        for left in (0..cols.len()).step_by(w) {
            for area in areas {
                let at = |p: Pos| {
                    let col = cols.get(left + p.col as usize)?;
                    Some(Pos::new(*col, *rows.get(top + p.row as usize)?))
                };
                // The last time may end within one.
                let Some((min, max)) = at(area.min).zip(at(area.max)) else {
                    continue;
                };
                let place = Rect::new(min, max);
                if (place.cols(), place.rows()) != (area.cols(), area.rows()) {
                    return Err(GAP);
                }
                all.push(place);
            }
        }
    }
    Ok(all)
}

pub(super) fn flipped(area: Rect) -> Rect {
    let flip = |at: Pos| Pos::new(at.row, at.col);
    Rect::new(flip(area.min), flip(area.max))
}

impl Merges {
    /// Those between the ends of a block.
    fn around(&self, block: Block<'_>) -> impl Iterator<Item = Rect> + '_ {
        let all = bounds(block).into_iter();
        all.flat_map(|all| self.touching(all))
    }

    pub(super) fn without(&self, areas: &[Rect]) -> Self {
        let firsts: BTreeSet<_> = areas.iter().map(|area| area.min).collect();
        let mut next = self.clone();
        next.retain(|area| !firsts.contains(&area.min));
        next
    }
}

impl Table {
    /// What `merges` are once a block, which can add rows, has something new in it. One of them
    /// makes way for that if all of it is in the block. The new ones follow the rules of Merge
    /// Cells.
    pub(super) fn replacing(
        &self,
        merges: &Merges,
        block: Block<'_>,
        new: &[Rect],
    ) -> Result<Merges, &'static str> {
        let rows = block[1].last().map_or(0, |last| last + 1);
        let parts = self.kinds(rows);
        if !new.iter().all(|area| parts.keep(*area)) {
            return Err(MIXED);
        }
        self.lets_rows_part(new)?;
        let hit = |area: Rect| places(block, area).is_some();
        let whole = |area| bounds(block).is_some_and(|all| inside(all, area));
        if merges.around(block).any(|area| hit(area) && !whole(area)) {
            return Err(PART);
        }
        let mut next = merges.clone();
        next.retain(|area| !hit(area));
        for area in new {
            next.add(*area);
        }
        if !next.iter().all(|area| parts.keep(area)) {
            return Err(HALF);
        }
        Ok(next)
    }

    /// The merged cells in a block, by their places in it. One that is cut off at its start isn't
    /// among them, as its content isn't there.
    pub(super) fn merged_in(&self, block: Block<'_>) -> Vec<Rect> {
        let areas = self.merges.around(block);
        let areas = areas.filter_map(|area| places(block, area));
        let [cols, rows] = block;
        let first = |area: &Rect| {
            let at = Pos::new(cols[area.min.col as usize], rows[area.min.row as usize]);
            self.seen_at(at).is_some()
        };
        let whole = areas.filter(|area| !area.is_single());
        whole.filter(first).collect()
    }

    /// Whether a block has no merged cell that is partly hidden or goes on outside of it.
    pub(super) fn has_whole_cells(&self, block: Block<'_>) -> bool {
        let mut areas = self.merges.around(block);
        areas.all(|area| {
            places(block, area).is_none_or(|r| (r.cols(), r.rows()) == (area.cols(), area.rows()))
        })
    }

    /// Takes over the merged cells of a block after its cells were written.
    pub(super) fn adopt(&mut self, merges: Merges, block: Block<'_>) {
        self.merges = merges;
        for area in self.merges.around(block).collect::<Vec<_>>() {
            self.gather(area);
        }
    }
}
