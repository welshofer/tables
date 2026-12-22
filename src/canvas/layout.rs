//! Table positions are in canvas points. Only the camera moves when panning.

use super::view::{CELL_H, CELL_W, GUTTER, HEAD, PITCH, TITLE};
use super::{Canvas, Table, names};
use crate::engine::refs::MAX_COLS;
use rune::{Drag, Phase, Tx};

const GAP: f32 = 32.0;
// The prototype renders the entire grid of each table.
const MAX_TABLE_COLS: u32 = 26;
const MAX_TABLE_ROWS: u32 = 100;

impl Table {
    pub(super) fn size(&self) -> [f32; 2] {
        [
            GUTTER + self.cols as f32 * CELL_W,
            TITLE + HEAD + self.rows as f32 * CELL_H,
        ]
    }
}

impl Canvas {
    pub(super) fn free_columns(&self) -> u32 {
        MAX_COLS - self.tables.iter().map(|t| t.cols).sum::<u32>()
    }

    pub(super) fn pan_to(&self, pos: [f32; 2]) {
        self.pan.set(pos);
        self.dot_offset.set(pos.map(|v| v.rem_euclid(PITCH)));
    }

    pub(super) fn reset_layout(&mut self) {
        self.arrange(self.viewport);
    }

    pub(super) fn arrange(&self, [w, h]: [f32; 2]) {
        let (mut x, mut y, mut row_h, mut width) = (0.0_f32, 0.0, 0.0_f32, 0.0_f32);
        for table in &self.tables {
            let [tw, th] = table.size();
            if x > 0.0 && x + tw > w - GAP {
                x = 0.0;
                y += row_h + GAP;
                row_h = 0.0;
            }
            table.position.set([x, y]);
            x += tw + GAP;
            row_h = row_h.max(th);
            width = width.max(x - GAP);
        }
        let center = |room: f32| (room / 2.0).round().max(GAP / 2.0);
        self.pan_to([center(w - width), center(h - y - row_h)]);
    }

    // Try the viewport center and spaces beside existing tables, choosing the
    // free spot that takes the least panning to bring fully into view.
    pub(super) fn place_new(&self, new: &Table) {
        let [w, h] = self.viewport;
        let [px, py] = self.pan.get();
        let [nw, nh] = new.size();
        let center = [(w - nw) / 2.0 - px, (h - nh) / 2.0 - py];
        let candidates = self.tables.iter().flat_map(|t| {
            let [x, y] = t.position.get();
            let [tw, th] = t.size();
            [[x, y + th + GAP], [x + tw + GAP, y]]
        });
        let available = |&[x, y]: &[f32; 2]| {
            self.tables.iter().all(|t| {
                let [lx, ly] = t.position.get();
                let [tw, th] = t.size();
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
        new.position.set(position);
        self.pan_to(pan);
    }

    pub(super) fn drag(&mut self, table: Option<usize>, d: &mut Drag, tx: &mut Tx) {
        if d.phase == Phase::Down {
            self.end_rename(true);
            d.data_xy = table.map_or(&self.pan, |i| &self.tables[i].position).get();
            if let Some(i) = table {
                self.raise(i);
                if d.clicks == 2 {
                    self.begin_rename(i, tx);
                }
            }
            tx.instant();
            return;
        }
        let [x, y] = d.data_xy;
        let to = if d.cancelled() {
            [x, y]
        } else {
            [x + d.dx, y + d.dy]
        };
        if let Some(i) = table {
            self.tables[i].position.set(to);
        } else {
            self.pan_to(to);
        }
        tx.live_only();
    }

    // Keep explicitly referenced blank cells, too. Whole columns and rows
    // follow the table edge, so only constrain their named axis.
    fn minimum_size(&self, i: usize) -> (u32, u32) {
        let target = &self.tables[i];
        let (mut cols, mut rows) = target.sheet.used();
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
        (cols.max(1), rows.max(1))
    }

    pub(super) fn resize(&mut self, i: usize, d: &mut Drag, tx: &mut Tx) {
        if d.phase == Phase::Down {
            self.end_rename(true);
            self.finish(true, tx);
            self.raise(i);
            self.resizing = Some(i);
            let t = &self.tables[i];
            let (cols, rows) = self.minimum_size(i);
            d.data_rect = [t.cols as f32, t.rows as f32, cols as f32, rows as f32];
            tx.instant();
            return;
        }
        let limit = MAX_TABLE_COLS.min(self.free_columns() + self.tables[i].cols);
        let t = &mut self.tables[i];
        let [x, y, min_cols, min_rows] = d.data_rect;
        let (cols, rows) = if d.cancelled() {
            (x as u32, y as u32)
        } else {
            (
                (x + d.dx / CELL_W).round() as u32,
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
            if i == self.active.0 {
                self.active.1 = t.clamp(self.active.1);
            }
        }
        if changed {
            self.results.run(&self.tables);
        } else if d.phase != Phase::Up {
            tx.live_only();
        }
        tx.instant();
    }
}
