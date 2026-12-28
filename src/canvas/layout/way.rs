//! Makes room for tables that have grown. What they would cover moves on, and so does whatever that
//! would cover.

use super::GAP;
use crate::canvas::Project;

/// Closer than this, two things look as if they touched.
const CLOSE: f32 = 12.0;

/// Something that has moved or grown: from where to where it goes across, where its far side was,
/// and where that is now.
struct Mover {
    across: [f32; 2],
    was: f32,
    now: f32,
}

impl Project {
    /// Moves what these tables would cover, with the sizes that they had before, and says whether
    /// anything had to.
    pub(in crate::canvas) fn push_aside(&self, grown: &[(usize, [f32; 2])]) -> bool {
        let down = self.push(grown, 1);
        self.push(grown, 0) || down
    }

    /// Goes to the right along axis 0, and down along axis 1.
    fn push(&self, grown: &[(usize, [f32; 2])], axis: usize) -> bool {
        let mut all: Vec<_> = self.objects().enumerate().collect();
        all.sort_by(|(_, a), (_, b)| a.0.get()[axis].total_cmp(&b.0.get()[axis]));
        let mut movers: Vec<Mover> = vec![];
        let mut moved = false;
        for (i, (position, size)) in all {
            if self.tables.get(i).is_some_and(|t| t.locked)
                || i.checked_sub(self.tables.len())
                    .and_then(|i| self.charts.get(i))
                    .is_some_and(|c| c.locked)
            {
                continue;
            }
            let mut at = position.get();
            let here = at[axis];
            let across = [at[1 - axis], at[1 - axis] + size[1 - axis]];
            let needs = movers.iter().filter_map(|mover| {
                let away = here - mover.was;
                let meets = across[0] < mover.across[1] && mover.across[0] < across[1];
                let close = here - mover.now < away.min(CLOSE);
                (away >= 0.0 && meets && close).then_some(mover.now + away.min(GAP))
            });
            if let Some(to) = needs.reduce(f32::max) {
                at[axis] = to;
                position.set(at);
                moved = true;
            }
            let before = grown.iter().find(|(n, _)| *n == i);
            let was = here + before.map_or(size, |(_, was)| *was)[axis];
            let now = at[axis] + size[axis];
            if now > was {
                movers.push(Mover { across, was, now });
            }
        }
        moved
    }
}
