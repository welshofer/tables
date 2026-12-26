//! Lines that appear while a table or chart is dragged and its edges or middle meet those of
//! another. It snaps to them from a few points away, unless Command is held.

use super::Canvas;
use crate::theme::Theme;
use rune::{El, Mods, Tx, el};

/// How close it has to be, in points on screen.
const NEAR: f32 = 6.0;

/// A line across the canvas, or down if `down`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Guide {
    down: bool,
    at: f32,
    from: f32,
    to: f32,
}

/// Left, top, width and height.
pub(super) type Area = [f32; 4];

/// The start, middle and end of an area along one axis.
fn lines(area: Area, axis: usize) -> [f32; 3] {
    let (start, size) = (area[axis], area[axis + 2]);
    [start, start + size / 2.0, start + size]
}

/// How far to move an area to meet the others, and the lines where it then does. Nothing goes past
/// the edge of the canvas to meet another.
fn meet(moving: Area, others: &[Area], near: f32) -> ([f32; 2], Vec<Guide>) {
    let mut by = [0.0; 2];
    for (axis, by) in by.iter_mut().enumerate() {
        let gaps = others.iter().flat_map(|&other| {
            let theirs = lines(other, axis);
            let mine = lines(moving, axis);
            mine.into_iter().flat_map(move |a| theirs.map(|b| b - a))
        });
        let gaps = gaps.filter(|gap| moving[axis] + gap >= 0.0);
        let nearest = gaps.min_by(|a, b| a.abs().total_cmp(&b.abs()));
        *by = nearest.filter(|gap| gap.abs() <= near).unwrap_or(0.0);
    }
    let [x, y, w, h] = moving;
    let moved = [x + by[0], y + by[1], w, h];
    let mut guides: Vec<Guide> = Vec::new();
    for axis in 0..2 {
        for at in lines(moved, axis) {
            let meets = |other: &&Area| lines(**other, axis).iter().any(|b| (b - at).abs() < 0.5);
            let mut met = others.iter().filter(meets).peekable();
            if met.peek().is_none() {
                continue;
            }
            // From the first to the last of those that share the line.
            let across = 1 - axis;
            let ends = |area: Area| (area[across], area[across] + area[across + 2]);
            let (from, to) = met
                .map(|area| ends(*area))
                .fold(ends(moved), |a, b| (a.0.min(b.0), a.1.max(b.1)));
            let down = axis == 0;
            guides.push(Guide { down, at, from, to });
        }
    }
    (by, guides)
}

impl Canvas {
    /// How far to move what is dragged so that it lines up, and whether the lines are other ones
    /// than before.
    pub(super) fn line_up(
        &mut self,
        moving: Area,
        others: &[Area],
        free: bool,
    ) -> ([f32; 2], bool) {
        let p = self.project();
        let [pan_x, pan_y] = p.pan.get();
        let [w, h] = self.world_viewport();
        // Only what can be seen.
        let seen = |[x, y, width, height]: &Area| {
            let (left, top) = (x + pan_x, y + pan_y);
            left < w && top < h && left + width > 0.0 && top + height > 0.0
        };
        let others: Vec<_> = others.iter().copied().filter(seen).collect();
        let (by, guides) = match free {
            true => ([0.0; 2], Vec::new()),
            false => meet(moving, &others, NEAR / p.zoom),
        };
        let changed = guides != self.guides;
        (self.guides, self.snapped) = (guides, by);
        (by, changed)
    }

    pub(super) fn let_go(&mut self) {
        self.guides.clear();
        self.snapped = [0.0; 2];
    }

    /// Pressing Command in the middle of a drag lets go of the lines at once.
    pub(super) fn modifiers(&mut self, mods: Mods, tx: &mut Tx) {
        if !mods.cmd || self.guides.is_empty() {
            return;
        }
        let ([dx, dy], p) = (self.snapped, self.project());
        for &(i, _) in &self.drag_origins {
            let position = match p.chart {
                Some(_) => &p.charts[i].position,
                None => &p.tables[i].position,
            };
            let [x, y] = position.get();
            position.set([x - dx, y - dy]);
        }
        self.let_go();
        tx.instant();
    }

    /// Where everything is that isn't dragged.
    pub(super) fn areas(&self, tables: &[usize], chart: Option<usize>) -> Vec<Area> {
        let p = self.project();
        let area = |[x, y]: [f32; 2], [w, h]: [f32; 2]| [x, y, w, h];
        let rest = p
            .tables
            .iter()
            .enumerate()
            .filter(|(i, _)| !tables.contains(i));
        let rest = rest.map(|(_, t)| area(t.position.get(), t.size()));
        let charts = p
            .charts
            .iter()
            .enumerate()
            .filter(|(i, _)| chart != Some(*i));
        rest.chain(charts.map(|(_, c)| area(c.position.get(), c.size)))
            .collect()
    }
}

pub(super) fn views(s: &Canvas, t: &Theme) -> Vec<El> {
    let thin = 1.0 / s.project().zoom;
    let line = |g: &Guide| {
        let long = g.to - g.from;
        let (x, y, w, h) = match g.down {
            true => (g.at - thin / 2.0, g.from, thin, long),
            false => (g.from, g.at - thin / 2.0, long, thin),
        };
        el().absolute(x, y).size(w, h).fill(t.accent).inert()
    };
    s.guides.iter().map(line).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_edge_or_middle_wins_and_lines_reach_everything_they_touch() {
        let others = [[0.0, 0.0, 100.0, 50.0], [0.0, 200.0, 90.0, 50.0]];
        // Two points off the left edges of both, nowhere near a line across.
        let (by, guides) = meet([2.0, 90.0, 30.0, 30.0], &others, 6.0);
        assert_eq!(by, [-2.0, 0.0]);
        let (down, at, from, to) = (true, 0.0, 0.0, 250.0);
        assert_eq!(guides, [Guide { down, at, from, to }]);
        // Middles meet as well.
        let (by, guides) = meet([33.0, 100.0, 30.0, 30.0], &others, 6.0);
        assert_eq!((by, guides.len()), ([2.0, 0.0], 1));
        assert_eq!(
            meet([140.0, 90.0, 30.0, 30.0], &others, 6.0),
            ([0.0; 2], vec![])
        );
        assert_eq!(meet([2.0, 90.0, 30.0, 30.0], &[], 6.0), ([0.0; 2], vec![]));
        // The right edges are five points apart, but it is only two from the edge of the canvas.
        let other = [[40.0, 0.0, 57.0, 50.0]];
        let wide = [2.0, 90.0, 100.0, 30.0];
        assert_eq!(meet(wide, &other, 6.0), ([0.0; 2], vec![]));
    }
}
