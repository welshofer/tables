//! Table positions are in canvas points. Only the camera moves when panning.

use super::view::{CELL_H, GUTTER, HEAD, PITCH, TITLE};
use super::{Canvas, Project, Table, charts, names};
use crate::engine::Cell;
use crate::engine::refs::MAX_COLS;
use rune::{Drag, Live, Phase, Tx};

const GAP: f32 = 32.0;
const DRAG_THRESHOLD: f32 = 4.0;
// The prototype renders the entire grid of each table.
pub(super) const MAX_TABLE_COLS: u32 = 26;
pub(super) const MAX_TABLE_ROWS: u32 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Arrange {
    Left,
    Center,
    Right,
    Top,
    Middle,
    Bottom,
    Horizontal,
    Vertical,
}

impl Table {
    pub(super) fn size(&self) -> [f32; 2] {
        [
            GUTTER + self.x(self.cols),
            TITLE + HEAD + self.row_slot(self.rows).max(1) as f32 * CELL_H,
        ]
    }
}

impl Project {
    pub(super) fn free_columns(&self) -> u32 {
        MAX_COLS - self.tables.iter().map(|t| t.cols).sum::<u32>()
    }

    pub(super) fn pan_to(&self, pos: [f32; 2]) {
        self.pan.set(pos);
        self.dot_offset.set(pos.map(|v| v.rem_euclid(PITCH)));
    }

    fn objects(&self) -> impl Iterator<Item = (&Live<[f32; 2]>, [f32; 2])> {
        self.tables
            .iter()
            .map(|t| (&t.position, t.size()))
            .chain(self.charts.iter().map(|c| (&c.position, charts::SIZE)))
    }

    pub(super) fn arrange(&self, [w, h]: [f32; 2]) {
        let (mut x, mut y, mut row_h, mut width) = (0.0_f32, 0.0, 0.0_f32, 0.0_f32);
        for (position, [tw, th]) in self.objects() {
            if x > 0.0 && x + tw > w - GAP {
                x = 0.0;
                y += row_h + GAP;
                row_h = 0.0;
            }
            position.set([x, y]);
            x += tw + GAP;
            row_h = row_h.max(th);
            width = width.max(x - GAP);
        }
        let center = |room: f32| (room / 2.0).round().max(GAP / 2.0);
        self.pan_to([center(w - width), center(h - y - row_h)]);
    }

    pub(super) fn arrange_selected(&self, action: Arrange) {
        use Arrange::*;
        let axis = match action {
            Left | Center | Right | Horizontal => 0,
            Top | Middle | Bottom | Vertical => 1,
        };
        let distribute = matches!(action, Horizontal | Vertical);
        if self.selected.len() < 2 || (distribute && self.selected.len() < 3) {
            return;
        }
        let mut tables: Vec<_> = self.selected.iter().map(|&i| &self.tables[i]).collect();
        let start = |t: &Table| t.position.get()[axis];
        let size = |t: &Table| t.size()[axis];
        let mut lo = f32::INFINITY;
        let mut hi = f32::NEG_INFINITY;
        for t in &tables {
            lo = lo.min(start(t));
            hi = hi.max(start(t) + size(t));
        }
        let mut gap = 0.0;
        if distribute {
            tables.sort_by(|a, b| start(a).total_cmp(&start(b)));
            // Keep the outer edges fixed when there's room. Spread a stack
            // out from its leading edge when the tables otherwise overlap.
            let occupied: f32 = tables.iter().map(|t| size(t)).sum();
            gap = (hi - lo - occupied) / (tables.len() - 1) as f32;
            if gap < 0.0 {
                gap = GAP;
            }
        }
        let mut next = lo;
        for t in tables {
            let mut pos = t.position.get();
            pos[axis] = match action {
                Left | Top => lo,
                Center | Middle => lo + (hi - lo - size(t)) / 2.0,
                Right | Bottom => hi - size(t),
                Horizontal | Vertical => next,
            };
            t.position.set(pos);
            next += size(t) + gap;
        }
    }

    // Try the viewport center and spaces beside existing objects, choosing the
    // free spot that takes the least panning to bring fully into view.
    pub(super) fn place_object(&self, [nw, nh]: [f32; 2], [w, h]: [f32; 2]) -> [f32; 2] {
        let [px, py] = self.pan.get();
        let center = [(w - nw) / 2.0 - px, (h - nh) / 2.0 - py];
        let candidates = self.objects().flat_map(|(position, [tw, th])| {
            let [x, y] = position.get();
            [[x, y + th + GAP], [x + tw + GAP, y]]
        });
        let available = |&[x, y]: &[f32; 2]| {
            self.objects().all(|(position, [tw, th])| {
                let [lx, ly] = position.get();
                x + nw + 12.0 <= lx
                    || lx + tw + 12.0 <= x
                    || y + nh + 12.0 <= ly
                    || ly + th + 12.0 <= y
            })
        };
        let reveal = |v: f32, room: f32| {
            v.clamp(48.0_f32.min(room / 2.0), (room - 48.0).max(room / 2.0)) - v
        };
        let places = std::iter::once(center)
            .chain(candidates)
            .filter(available)
            .map(|[x, y]| {
                let dx = reveal(x + px, w - nw);
                let dy = reveal(y + py, h - nh);
                (dx.abs() + dy.abs(), [x, y], [px + dx, py + dy])
            });
        // The space to the right of the rightmost edge is always available.
        let (_, position, pan) = places.min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        self.pan_to(pan);
        position
    }

    // Keep explicitly referenced blank cells, too. Whole columns and rows
    // follow the table edge, so only constrain their named axis.
    fn minimum_size(&self, i: usize) -> (u32, u32) {
        let target = &self.tables[i];
        let (mut cols, mut rows) = (1, 1);
        if let Some(filter) = &target.filter {
            cols = cols.max(filter.col + 1);
        }
        for chart in self.charts.iter().filter(|c| c.table == i && !c.unlinked) {
            cols = cols.max(chart.range.max.col + 1);
            rows = rows.max(chart.range.max.row + 1);
        }
        for (p, cell) in target.sheet.cells() {
            if !cell.input.is_empty() {
                cols = cols.max(p.col + 1);
                rows = rows.max(p.row + 1);
            }
        }
        for (owner, table) in self.tables.iter().enumerate() {
            let refs = table
                .sheet
                .cells()
                .values()
                .filter(|cell| cell.is_formula())
                .flat_map(|cell| names::references(&cell.input));
            for r in refs.filter(|r| r.source(&self.tables, owner) == Some(i)) {
                let end = r.reference.rect().max;
                if end.col < target.cols {
                    cols = cols.max(end.col + 1);
                }
                if end.row < target.rows {
                    rows = rows.max(end.row + 1);
                }
            }
        }
        (cols, rows)
    }
}

impl Canvas {
    pub(super) fn reset_layout(&mut self) {
        let viewport = self.viewport;
        self.project_mut().arrange(viewport);
    }

    pub(super) fn drag(&mut self, table: Option<usize>, d: &mut Drag, tx: &mut Tx) {
        let extend = d.press_mods.shift || d.press_mods.cmd;
        if d.phase == Phase::Down {
            self.end_rename(true);
            self.notice = None;
            self.drag_origins.clear();
            d.data_xy = self.project().pan.get();
            if let Some(i) = table {
                self.deselect_chart();
                self.raise(i);
                // A press inside a selection may become a drag of the group.
                // Wait for release before changing which tables are selected.
                let p = &self.projects[self.current];
                let selected = p.selected.contains(&i);
                if selected || extend {
                    self.drag_origins
                        .extend(p.selected.iter().map(|&j| (j, p.tables[j].position.get())));
                }
                if !selected {
                    self.drag_origins.push((i, p.tables[i].position.get()));
                }
            }
            tx.instant();
            return;
        }
        // A drag that comes back to its origin is still a drag.
        d.data = d.data.max(d.dx.hypot(d.dy));
        let moved = d.data > DRAG_THRESHOLD;
        if moved {
            let translate = |[x, y]: [f32; 2]| {
                if d.cancelled() {
                    [x, y]
                } else {
                    [x + d.dx, y + d.dy]
                }
            };
            if table.is_some() {
                for &(i, at) in &self.drag_origins {
                    self.project().tables[i].position.set(translate(at));
                }
            } else {
                self.project().pan_to(translate(d.data_xy));
            }
        }
        if d.phase != Phase::Up {
            if !self.project().has_frozen() {
                tx.live_only();
            }
            return;
        }
        if !d.cancelled() && !moved {
            self.deselect_chart();
            if table.is_some() {
                self.finish(true, tx);
            }
            let p = self.project_mut();
            p.far = None;
            if !extend || table.is_none() {
                p.selected.clear();
            }
            if let Some(i) = table {
                if p.selected.contains(&i) {
                    p.selected.retain(|&j| j != i);
                } else {
                    p.selected.push(i);
                }
                if !extend && d.clicks == 2 {
                    self.begin_rename(i, tx);
                }
            }
        } else if !d.cancelled() && table.is_some() && self.editing.is_none() {
            let p = &mut self.projects[self.current];
            p.far = None;
            p.selected.clear();
            p.selected.extend(self.drag_origins.iter().map(|&(j, _)| j));
        }
        self.drag_origins.clear();
        self.changed();
        tx.instant();
    }

    pub(super) fn resize(&mut self, i: usize, d: &mut Drag, tx: &mut Tx) {
        if d.phase == Phase::Down {
            self.deselect_chart();
            self.end_rename(true);
            self.finish(true, tx);
            self.project_mut().far = None;
            self.raise(i);
            self.resizing = Some(i);
            let t = &self.project().tables[i];
            d.data = t.x(t.cols);
            let (cols, rows) = self.project().minimum_size(i);
            d.data_rect = [t.cols as f32, t.rows as f32, cols as f32, rows as f32];
            tx.instant();
            return;
        }
        let p = &mut self.projects[self.current];
        let limit = MAX_TABLE_COLS.min(p.free_columns() + p.tables[i].cols);
        let t = &mut p.tables[i];
        let [x, y, min_cols, min_rows] = d.data_rect;
        let (cols, rows) = if d.cancelled() {
            (x as u32, y as u32)
        } else {
            (
                t.cols_for_width(d.data + d.dx, limit),
                (y + d.dy / CELL_H).round() as u32,
            )
        };
        let size = (
            cols.clamp(min_cols as u32, limit),
            rows.clamp(min_rows as u32, MAX_TABLE_ROWS),
        );
        let changed = (t.cols, t.rows) != size;
        (t.cols, t.rows) = size;
        if d.phase == Phase::Up {
            self.resizing = None;
            // Keep formatting during the preview so Escape restores it too.
            if !d.cancelled() && (t.cols < x as u32 || t.rows < y as u32) {
                let outside: Vec<_> = t
                    .sheet
                    .cells()
                    .keys()
                    .copied()
                    .filter(|p| p.col >= t.cols || p.row >= t.rows)
                    .collect();
                for p in outside {
                    t.sheet.put(p, Cell::default());
                }
            }
            if i == p.active.0 {
                p.active.1 = t.clamp(p.active.1);
            }
        }
        if changed {
            p.recalculate();
        } else if d.phase != Phase::Up {
            tx.live_only();
        }
        if d.phase == Phase::Up {
            self.changed();
        }
        tx.instant();
    }
}

#[cfg(test)]
mod tests {
    use super::{Arrange::*, *};
    use crate::engine::Sheet;

    #[test]
    fn alignment_uses_the_selection_bounds_and_leaves_the_camera_alone() {
        let mut canvas = Canvas::new();
        let s = canvas.project_mut();
        s.tables[1].cols += 1;
        s.tables[1].rows += 2;
        s.tables.push(Table::new("Other", Sheet::default()));
        s.tables[2].position.set([-900.0, 900.0]);
        s.selected = vec![1, 0];
        s.pan_to([17.0, 42.0]);
        for (axis, actions) in [[Left, Center, Right], [Top, Middle, Bottom]]
            .into_iter()
            .enumerate()
        {
            for (action, fraction) in actions.into_iter().zip([0.0, 0.5, 1.0]) {
                s.tables[0].position.set([-200.0; 2]);
                s.tables[1].position.set([300.0; 2]);
                let hi = 300.0 + s.tables[1].size()[axis];
                s.arrange_selected(action);
                for t in &s.tables[..2] {
                    let edge = t.position.get()[axis] + t.size()[axis] * fraction;
                    assert_eq!(edge, -200.0 + (hi + 200.0) * fraction);
                }
                assert_eq!(s.tables[0].position.get()[1 - axis], -200.0);
                assert_eq!(s.tables[1].position.get()[1 - axis], 300.0);
                assert_eq!(s.tables[2].position.get(), [-900.0, 900.0]);
                assert_eq!(s.pan.get(), [17.0, 42.0]);
            }
        }
    }

    #[test]
    fn distribution_equalizes_edge_gaps_in_spatial_order_and_can_unstack_tables() {
        let mut canvas = Canvas::new();
        let s = canvas.project_mut();
        s.tables.push(Table::new("Third", Sheet::default()));
        s.tables[1].cols += 1;
        s.tables[1].rows += 1;
        s.selected = vec![2, 0, 1];
        for (axis, action) in [Horizontal, Vertical].into_iter().enumerate() {
            for end in [2000.0, 80.0] {
                s.tables[0].position.set([-100.0; 2]);
                s.tables[1].position.set([0.0; 2]);
                s.tables[2].position.set([end; 2]);
                s.arrange_selected(action);
                let gap = |i: usize| {
                    s.tables[i + 1].position.get()[axis]
                        - s.tables[i].position.get()[axis]
                        - s.tables[i].size()[axis]
                };
                assert_eq!(s.tables[0].position.get()[axis], -100.0);
                assert_eq!(gap(0), gap(1));
                if end == 2000.0 {
                    assert_eq!(s.tables[2].position.get()[axis], end);
                } else {
                    assert_eq!(gap(0), GAP);
                }
            }
        }
    }
}
