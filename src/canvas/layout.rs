//! Table positions are in canvas points. Only the camera moves when panning.
//!
//! A canvas begins in its top left corner, at zero, and goes on without end to the right and down.
//! Nothing can be moved past that corner, and the camera stops there.

mod anchor;
mod gather;
mod way;
mod wheel;

use super::view::{CELL_H, GUTTER, HEAD, PITCH};
use super::{Canvas, MAX_ZOOM, MIN_ZOOM, Project, Table, names};
use crate::engine::refs::MAX_COLS;
use crate::engine::{Cell, Pos};
pub(super) use anchor::Anchor;
use rune::{Drag, Live, Phase, Tx};

pub(super) const GAP: f32 = 32.0;
/// How far the first table is from the window's edges in the corner of the canvas, in points on
/// screen at any zoom: a quarter of an inch.
pub(super) const EDGE: f32 = 18.0;
pub(super) const DRAG_THRESHOLD: f32 = 4.0;
const ZOOM_STEPS: &[f32] = &[
    MIN_ZOOM, 0.0025, 0.005, 0.01, 0.025, 0.05, 0.1, 0.15, 0.2, 0.25, 0.33, 0.5, 0.75, 0.9, 1.0,
    1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, MAX_ZOOM,
];
pub(super) const GRID_ZOOM: f32 = 0.25;

#[derive(Clone, Copy)]
pub(super) enum Zoom {
    Out,
    In,
    Actual,
    Fit,
}

pub(super) const MAX_TABLE_COLS: u32 = 100;
pub(super) const MAX_TABLE_ROWS: u32 = 2_000;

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

impl Arrange {
    /// The action behind an `align-…` or `distribute-…` command.
    pub(super) fn named(id: &str) -> Option<Self> {
        Some(match id {
            "align-left" => Self::Left,
            "align-center" => Self::Center,
            "align-right" => Self::Right,
            "align-top" => Self::Top,
            "align-middle" => Self::Middle,
            "align-bottom" => Self::Bottom,
            "distribute-horizontal" => Self::Horizontal,
            "distribute-vertical" => Self::Vertical,
            _ => return None,
        })
    }
}

/// How far objects at these places can move: the first of them stops at the edge of the canvas.
pub(super) fn held(places: impl Iterator<Item = [f32; 2]>, by: [f32; 2]) -> [f32; 2] {
    places.fold(by, |[dx, dy], [x, y]| [dx.max(-x), dy.max(-y)])
}

/// How far a divider was pulled, or `None` while that is no more than a click: less than a point,
/// or a few for the second one of a double-click.
pub(super) fn pulled(d: &mut Drag, by: f32) -> Option<f32> {
    // A drag that comes back to its origin is still a drag, and nobody can see half a point.
    d.data_xy[0] = d.data_xy[0].max(by.abs());
    let click = d.data_xy[0] < 1.0 || d.clicks == 2 && d.data_xy[0] <= DRAG_THRESHOLD;
    (!click).then_some(if by.abs() < 0.5 { 0.0 } else { by })
}

impl Table {
    pub(super) fn size(&self) -> [f32; 2] {
        // Without a visible row, one stays blank.
        let rows = Some(self.y(self.rows)).filter(|h| *h > 0.0);
        [
            GUTTER + self.x(self.cols),
            self.title_height() + HEAD + rows.unwrap_or(CELL_H) + self.caption_height(),
        ]
    }
}

impl Project {
    // Keep the cheap live-offset path for small canvases. Larger ones only
    // build the cells near the viewport, so panning must update that set.
    pub(super) fn culls_cells(&self) -> bool {
        self.tables.iter().map(|t| t.rows * t.cols).sum::<u32>() > 1_024
    }

    pub(super) fn redraw_on_pan(&self) -> bool {
        // In the overview, names have room as far as the edge of the window. Images are only read
        // when they come near it.
        self.zoom < GRID_ZOOM
            || self.has_frozen()
            || self.culls_cells()
            || self.images().next().is_some()
    }

    pub(super) fn free_columns(&self) -> u32 {
        MAX_COLS - self.tables.iter().map(|t| t.cols).sum::<u32>()
    }

    pub(super) fn pan_to(&self, pos: [f32; 2]) {
        let pos = pos.map(|v| v.min(EDGE / self.zoom));
        self.zoomed_here.set(false);
        self.pan.set(pos);
        self.dot_offset
            .set(pos.map(|v| (v * self.zoom).rem_euclid(PITCH)));
    }

    /// Goes to 100% from the overview, where cells can't be read.
    pub(super) fn leave_overview(&mut self) {
        if self.zoom < GRID_ZOOM {
            self.zoom = 1.0;
            // At this size, the camera stops closer to the corner.
            self.pan_to(self.pan.get());
        }
    }

    // Geometry, including pan, stays in canvas points. Rune supplies pointer
    // positions in local points but reports travel and viewport size on screen.
    pub(super) fn logical(&self, screen: [f32; 2]) -> [f32; 2] {
        screen.map(|v| v / self.zoom)
    }

    pub(super) fn objects(&self) -> impl Iterator<Item = (&Live<[f32; 2]>, [f32; 2])> {
        self.tables
            .iter()
            .map(|t| (&t.position, t.size()))
            .chain(self.charts.iter().map(|c| (&c.position, c.size)))
    }

    pub(super) fn bounds(&self) -> [f32; 4] {
        let (mut left, mut top) = (f32::INFINITY, f32::INFINITY);
        let (mut right, mut bottom) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
        for (position, [width, height]) in self.objects() {
            let [x, y] = position.get();
            left = left.min(x);
            top = top.min(y);
            right = right.max(x + width);
            bottom = bottom.max(y + height);
        }
        [left, top, right, bottom]
    }

    pub(super) fn arrange(&self, [w, _]: [f32; 2]) {
        let (mut x, mut y, mut row_h) = (0.0_f32, 0.0, 0.0_f32);
        let edge = EDGE / self.zoom;
        for (position, [tw, th]) in self.objects() {
            if x > 0.0 && x + tw > w - 2.0 * edge {
                x = 0.0;
                y += row_h + GAP;
                row_h = 0.0;
            }
            position.set([x, y]);
            x += tw + GAP;
            row_h = row_h.max(th);
        }
        self.pan_to([edge; 2]);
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
        let center = [(w - nw) / 2.0 - px, (h - nh) / 2.0 - py].map(|v| v.max(0.0));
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
        let edge = EDGE / self.zoom;
        let reveal =
            |v: f32, room: f32| v.clamp(edge.min(room / 2.0), (room - edge).max(room / 2.0)) - v;
        let places = std::iter::once(center)
            .chain(candidates)
            .filter(available)
            .map(|[x, y]| {
                let to_x = (px + reveal(x + px, w - nw)).min(edge);
                let to_y = (py + reveal(y + py, h - nh)).min(edge);
                ((to_x - px).abs() + (to_y - py).abs(), [x, y], [to_x, to_y])
            });
        // The space to the right of the rightmost edge is always available.
        let (_, position, pan) = places.min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        self.pan_to(pan);
        position
    }

    // Keep explicitly referenced blank cells, too. Whole columns and rows
    // follow the table edge, so only constrain their named axis.
    pub(super) fn minimum_size(&self, i: usize) -> (u32, u32) {
        let target = &self.tables[i];
        let (mut cols, mut rows) = (1, 1);
        for (col, _) in target.filter.iter().flat_map(|filter| filter.columns()) {
            cols = cols.max(col + 1);
        }
        for level in &target.categories.levels {
            cols = cols.max(level.col + 1);
        }
        for chart in self.charts.iter().filter(|c| c.table == i && !c.unlinked) {
            cols = cols.max(chart.range.max.col + 1);
            if let Some(col) = chart.pivot_labels.as_ref().and_then(|c| c.iter().max()) {
                cols = cols.max(col + 1);
            }
            rows = rows.max(chart.range.max.row + 1);
        }
        for (p, cell) in target.sheet.cells() {
            if !cell.input.is_empty() || cell.note.is_some() {
                let end = target.area(*p).max;
                cols = cols.max(end.col + 1);
                rows = rows.max(end.row + 1);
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
        // The row above an empty footer doesn't take its place.
        let footer = u32::from(target.footer);
        (cols, (rows + footer).min(target.rows))
    }
}

impl Canvas {
    pub(super) fn world_viewport(&self) -> [f32; 2] {
        self.project().logical(self.viewport)
    }

    // A cell's top left corner in the window, and how much there is covered by frozen headers.
    fn cell_place(&self, i: usize, pos: Pos) -> ([f32; 2], [f32; 2]) {
        let p = self.project();
        let table = &p.tables[i];
        let [x, y] = table.position.get();
        let [px, py] = p.pan.get();
        let x = x + px + GUTTER + table.x(pos.col);
        let y = y + py + table.title_height() + HEAD + table.y(pos.row);
        let left = if table.freeze_col && pos.col != 0 {
            GUTTER + table.width(0)
        } else {
            0.0
        };
        let top = if table.freeze_row && pos.row != 0 {
            HEAD + table.height(0)
        } else {
            0.0
        };
        ([x, y], [left, top])
    }

    /// Pans just enough to show a cell the keyboard moved to.
    pub(super) fn keep_in_view(&self, i: usize, pos: Pos) {
        let t = &self.project().tables[i];
        let pos = t.holder(pos);
        self.keep_box(i, pos, t.cell_size(pos));
    }

    pub(super) fn keep_box(&self, i: usize, pos: Pos, size: [f32; 2]) {
        let (at, covered) = self.cell_place(i, pos);
        self.keep_place(at, covered, size);
    }

    /// Pans just enough to show what is there in the window, clear of what covers its edges.
    fn keep_place(&self, at: [f32; 2], covered: [f32; 2], size: [f32; 2]) {
        let p = self.project();
        if p.zoom < GRID_ZOOM {
            return;
        }
        let room = self.world_viewport();
        let mut pan = p.pan.get();
        for axis in 0..2 {
            let margin = ((room[axis] - covered[axis] - size[axis]) / 2.0).clamp(0.0, 16.0);
            // When a cell is larger than the window, its start matters most.
            let past = (at[axis] + size[axis] + margin - room[axis]).max(0.0);
            let short = (covered[axis] + margin - (at[axis] - past)).max(0.0);
            pan[axis] += short - past;
        }
        if pan != p.pan.get() {
            p.pan_to(pan);
        }
    }

    /// The same for the summary row of a group.
    pub(super) fn keep_summary_in_view(&self, i: usize, n: usize) {
        let t = &self.project().tables[i];
        let Some(row) = t
            .heads()
            .find(|(_, other, _)| *other == n)
            .map(|(row, ..)| row)
        else {
            return;
        };
        let below = t
            .heads()
            .filter(|(first, other, _)| *first == row && *other >= n);
        let ([x, y], [_, top]) = self.cell_place(i, Pos::new(t.first_col(), row));
        let y = y - below.count() as f32 * CELL_H;
        // A frozen column stays where it is.
        let (x, width) = match t.freeze_col {
            true => (self.world_viewport()[0] / 2.0, 0.0),
            false => (x, t.width(t.first_col())),
        };
        self.keep_place([x, y], [0.0, top], [width, CELL_H]);
    }

    pub(super) fn reveal_cell(&self, i: usize, pos: Pos) {
        let p = self.project();
        let table = &p.tables[i];
        let [px, py] = p.pan.get();
        let [w, h] = self.world_viewport();
        let ([x, y], [left, top]) = self.cell_place(i, pos);
        let [width, height] = table.cell_size(pos);
        let (right, bottom) = (x + width, y + height);
        if x < left || right > w || y < top || bottom > h {
            p.pan_to([
                px - x + left.max(80.0).min(w / 2.0),
                py - y + top.max(96.0).min(h / 2.0),
            ]);
        }
    }

    /// The inspector or the sidebar took room from the canvas. Pans just enough to keep what is
    /// selected in view, if all of it was and still can be.
    pub(super) fn make_way(&self, before: f32) {
        let p = self.project();
        let [px, py] = p.pan.get();
        let (start, width) = match (p.chart, p.selected.last()) {
            (Some(i), _) => (p.charts[i].position.get()[0] + px, p.charts[i].size[0]),
            (_, Some(&i)) => (p.tables[i].position.get()[0] + px, p.tables[i].size()[0]),
            _ => {
                let (i, at) = p.active;
                (self.cell_place(i, at).0[0], p.tables[i].cell_size(at)[0])
            }
        };
        let [room, before] = [self.viewport[0], before].map(|v| v / p.zoom);
        let hidden = start + width + EDGE / p.zoom - room;
        if hidden > 0.0 && start >= hidden && start + width <= before {
            p.pan_to([px - hidden, py]);
        }
    }

    // Leave the same margin on every side. Shadows and resize handles fit in it.
    fn fit_room(&self) -> [f32; 2] {
        self.viewport.map(|v| (v - 2.0 * EDGE).max(1.0))
    }

    fn dragging(&self) -> bool {
        self.mixed_gesture.is_some()
            || self.panning
            || !self.drag_origins.is_empty()
            || self.resizing.is_some()
            || self.pull.is_some()
            || self.moving.is_some()
            || self.carrying.is_some()
    }

    pub(super) fn zoom_at(&mut self, next: f32, at: [f32; 2], tx: &mut Tx) {
        let next = next.clamp(MIN_ZOOM, MAX_ZOOM);
        // What is being dragged would get away from the pointer.
        if self.dragging() || !next.is_finite() || next == self.project().zoom {
            return;
        }
        // Keep the canvas point under the pointer still, as far as the corner allows.
        let last = self.anchor.take();
        let p = self.project();
        let last = last.filter(|anchor| anchor.holds(p, at));
        let mut anchor = last.unwrap_or_else(|| Anchor::new(p, at));
        let pan = anchor.follow(p.zoom, next, at);
        self.set_camera(next, pan, tx);
        let p = self.project();
        p.zoomed_here.set(true);
        (anchor.pointer, anchor.pan) = (at, p.pan.get());
        self.anchor = Some(anchor);
    }

    fn set_camera(&mut self, zoom: f32, pan: [f32; 2], tx: &mut Tx) {
        let overview = self.project().zoom < GRID_ZOOM;
        let p = self.project_mut();
        p.zoom = zoom;
        p.pan_to(pan);
        if overview
            && zoom >= GRID_ZOOM
            && tx.focused().is_some_and(|key| {
                key.strip_prefix("table-")
                    .is_some_and(|i| i.parse::<usize>().is_ok())
            })
        {
            tx.blur();
        }
        // In the overview the grid editor unmounts. Keep its draft and focus
        // in the full-size formula bar until the user commits or cancels.
        if zoom < GRID_ZOOM && self.editing == Some(super::Place::Cell) {
            self.begin(super::Place::Bar, None, tx);
        } else if zoom < GRID_ZOOM
            && self.project().cells_selected()
            && !self.is_typing()
            && self.renaming.is_none()
            && Self::canvas_keyboard(tx)
        {
            tx.focus(format!("table-{}", self.project().active.0), true);
        }
        tx.request_poll();
        tx.instant();
    }

    pub(super) fn zoom(&mut self, action: Zoom, tx: &mut Tx) {
        if self.dragging() {
            return;
        }
        let p = self.project();
        let next = match action {
            Zoom::Out => ZOOM_STEPS
                .iter()
                .copied()
                .rfind(|&v| v < p.zoom)
                .unwrap_or(MIN_ZOOM),
            Zoom::In => ZOOM_STEPS
                .iter()
                .copied()
                .find(|&v| v > p.zoom)
                .unwrap_or(MAX_ZOOM),
            Zoom::Actual => 1.0,
            Zoom::Fit => {
                let [w, h] = self.fit_room();
                let [left, top, right, bottom] = p.bounds();
                let scale = (w / (right - left))
                    .min(h / (bottom - top))
                    .clamp(MIN_ZOOM, 1.0);
                // From the corner, unless empty space there would push something out of view.
                let start = |first: f32, last: f32, room: f32| match last * scale <= room {
                    true => 0.0,
                    false => first,
                };
                let start = [start(left, right, w), start(top, bottom, h)];
                return self.set_camera(scale, start.map(|v| EDGE / scale - v), tx);
            }
        };
        // About the middle of the window, but what is at an edge of the canvas stays there. Right
        // after another zoom, it goes on from that, unless the inspector covers the place by now.
        let inside = |at: [f32; 2]| (0..2).all(|axis| at[axis] <= self.viewport[axis]);
        let last = self.anchor.as_ref();
        let last = last.filter(|a| inside(a.pointer) && a.holds(p, a.pointer));
        let pan = p.pan.get();
        let middle = [0, 1].map(|axis| match pan[axis] * p.zoom > EDGE - 0.5 {
            true => EDGE,
            false => self.viewport[axis] / 2.0,
        });
        self.zoom_at(next, last.map_or(middle, |anchor| anchor.pointer), tx);
    }

    pub(super) fn reset_layout(&mut self) {
        let viewport = self.world_viewport();
        self.project_mut().arrange(viewport);
    }

    pub(super) fn drag(&mut self, table: Option<usize>, d: &mut Drag, tx: &mut Tx) {
        let layer = table.map(|i| super::layers::Layer::Table(self.project().tables[i].id));
        if self.mixed_drag(layer, d, tx) {
            return;
        }
        let extend = d.press_mods.shift || d.press_mods.cmd;
        if let Some(i) = table {
            let p = self.project();
            let locked = p.tables[i].locked
                || (p.selected.contains(&i) || extend)
                    && p.selected.iter().any(|&j| p.tables[j].locked);
            if locked {
                if d.phase == Phase::Down {
                    self.end_rename(true);
                    self.finish(true, tx);
                    self.deselect_chart(tx);
                    tx.blur();
                }
                self.pressing = d.phase != Phase::Up;
                if d.phase == Phase::Up && !d.cancelled() {
                    self.raise(i);
                    let p = self.project_mut();
                    p.far = None;
                    if !extend {
                        p.selected = vec![i];
                    } else if !p.selected.contains(&i) {
                        p.selected.push(i);
                    } else if d.dx.hypot(d.dy) <= DRAG_THRESHOLD {
                        p.selected.retain(|&j| j != i);
                    }
                }
                self.refuse_locked(true, tx);
                return;
            }
        }
        if d.phase == Phase::Down {
            self.notice = None;
            self.end_rename(true);
            self.end_caption(true);
            self.end_size(true, tx);
            self.end_number_field(true, tx);
            self.drag_origins.clear();
            self.panning = table.is_none();
            d.data_xy = self.project().pan.get();
            if let Some(i) = table {
                self.deselect_chart(tx);
                if !self.is_typing() {
                    tx.blur();
                }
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
        let mut redraw = self.project().redraw_on_pan();
        if moved {
            let by = match d.cancelled() {
                true => [0.0; 2],
                false => self.project().logical([d.dx, d.dy]),
            };
            if table.is_some() {
                let [dx, dy] = held(self.drag_origins.iter().map(|(_, at)| *at), by);
                let p = self.project();
                let mut ends = [
                    f32::INFINITY,
                    f32::INFINITY,
                    f32::NEG_INFINITY,
                    f32::NEG_INFINITY,
                ];
                for &(i, [x, y]) in &self.drag_origins {
                    let ([x, y], [w, h]) = ([x + dx, y + dy], p.tables[i].size());
                    ends = [
                        ends[0].min(x),
                        ends[1].min(y),
                        ends[2].max(x + w),
                        ends[3].max(y + h),
                    ];
                }
                let [x, y, right, bottom] = ends;
                let moving: Vec<_> = self.drag_origins.iter().map(|(i, _)| *i).collect();
                let others = self.areas(&moving, None);
                let free = d.cancelled() || tx.mods().cmd;
                let area = [x, y, right - x, bottom - y];
                let (by, changed) = self.line_up(area, &others, free);
                redraw |= changed;
                for &(i, [x, y]) in &self.drag_origins {
                    let position = &self.project().tables[i].position;
                    position.set([x + dx + by[0], y + dy + by[1]]);
                }
            } else {
                let [x, y] = d.data_xy;
                self.project().pan_to([x + by[0], y + by[1]]);
            }
        }
        if d.phase != Phase::Up {
            if !redraw {
                tx.live_only();
            }
            return;
        }
        self.let_go();
        self.panning = false;
        if !d.cancelled() && !moved {
            if self.custom_format.is_some() {
                self.end_custom_format(true, tx);
                tx.blur();
            }
            self.end_note();
            self.deselect_chart(tx);
            self.end_caption(true);
            if table.is_some() {
                self.finish(true, tx);
                tx.blur();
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

    pub(super) fn add_end(&mut self, i: usize, cols: bool, tx: &mut Tx) {
        if self.refuse_locked(self.project().tables[i].locked, tx) {
            return;
        }
        // A drag that is stopped puts back the size it began with.
        let dragging = self.pressing || self.pull.is_some() || !self.drag_origins.is_empty();
        if dragging || self.resizing.is_some() || self.project().tables[i].pivot.is_some() {
            return;
        }
        self.deselect_chart(tx);
        self.end_rename(true);
        self.finish(true, tx);
        self.raise(i);
        let p = &mut self.projects[self.current];
        p.far = None;
        if cols {
            if p.tables[i].cols >= MAX_TABLE_COLS || p.free_columns() == 0 {
                self.notice = Some("There is no room for another column.");
                return;
            }
            let at = p.tables[i].cols;
            p.tables[i].cols += 1;
            p.tables[i].dress_columns(at, 1);
        } else {
            if p.tables[i].rows >= MAX_TABLE_ROWS {
                self.notice = Some("This table has reached the row limit.");
                return;
            }
            p.add_rows(i, 1);
        }
        p.recalculate();
        self.changed();
        tx.instant();
    }

    pub(super) fn resize(&mut self, i: usize, axis: Option<bool>, d: &mut Drag, tx: &mut Tx) {
        if self.unavailable_mixed(tx) {
            return;
        }
        if self.refuse_locked(self.project().tables[i].locked, tx) {
            self.pressing = d.phase != Phase::Up;
            return;
        }
        if d.phase == Phase::Down {
            self.notice = None;
            self.deselect_chart(tx);
            self.end_rename(true);
            self.finish(true, tx);
            self.project_mut().far = None;
            self.raise(i);
            self.resizing = Some(i);
            let p = &self.projects[self.current];
            let hidden = p.tables.iter();
            let hidden = hidden.map(|t| [t.hidden_rows.clone(), t.hidden_cols.clone()]);
            let t = &p.tables[i];
            self.put_away = (hidden.collect(), p.active, Some(t.clone()));
            d.data = t.x(t.cols);
            d.data_xy = [0.0, (0..t.rows).map(|r| t.span(r)).sum()];
            let (cols, rows) = self.project().minimum_size(i);
            d.data_rect = [t.cols as f32, t.rows as f32, cols as f32, rows as f32];
            tx.instant();
            return;
        }
        d.data_xy[0] = d.data_xy[0].max(d.dx.hypot(d.dy));
        let click = axis.is_some()
            && d.phase == Phase::Up
            && !d.cancelled()
            && d.data_xy[0] <= DRAG_THRESHOLD;
        let footer = self
            .put_away
            .2
            .as_ref()
            .is_some_and(|t| t.is_footer(t.rows - 1));
        let p = &mut self.projects[self.current];
        let [dx, dy] = p.logical([d.dx, d.dy]);
        let limit = MAX_TABLE_COLS.min(p.free_columns() + p.tables[i].cols);
        // For a moment of the preview a filter may leave nothing to see of another table.
        let (hidden, active) = (self.put_away.0.clone(), self.put_away.1);
        for (t, hidden) in p.tables.iter_mut().zip(hidden) {
            [t.hidden_rows, t.hidden_cols] = hidden;
        }
        p.active = active;
        let t = &mut p.tables[i];
        let [x, y, min_cols, min_rows] = d.data_rect;
        let (cols, rows) = if d.cancelled() {
            (x as u32, y as u32)
        } else {
            (
                match axis {
                    Some(false) => x as u32,
                    _ if click => x as u32 + 1,
                    _ => t.cols_for_width(d.data + dx, limit),
                },
                match axis {
                    Some(true) => y as u32,
                    _ if click => y as u32 + 1,
                    _ => self
                        .put_away
                        .2
                        .as_ref()
                        .unwrap()
                        .rows_for_height(d.data_xy[1] + dy, MAX_TABLE_ROWS),
                },
            )
        };
        let size = (
            cols.clamp(min_cols as u32, limit),
            rows.clamp(min_rows as u32, MAX_TABLE_ROWS),
        );
        let changed = (t.cols, t.rows) != size;
        let row_changed = t.rows != size.1;
        (t.cols, t.rows) = size;
        if let Some(before) = &self.put_away.2 {
            t.cut_merges(&before.merges);
        }
        t.keep_some();
        if d.phase == Phase::Up {
            self.resizing = None;
            self.put_away.2 = None;
            if !d.cancelled() && t.cols > x as u32 {
                t.dress_columns(x as u32, t.cols - x as u32);
            }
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
            let added = t.rows.saturating_sub(y as u32);
            if t.footer && added > 0 && !d.cancelled() {
                t.rows -= added;
                p.add_rows(i, added);
            } else if !d.cancelled() {
                p.go_on(i, y as u32, added);
            }
            if i == p.active.0 {
                p.active.1 = p.tables[i].clamp(p.active.1);
            }
        }
        if d.phase == Phase::Up && !d.cancelled() && size != (x as u32, y as u32) {
            p.recalculate();
        } else if changed {
            // The same luck as before, for Escape. Other tables get no larger meanwhile, or this one
            // might not get its room back.
            p.results.again(&p.tables);
            p.refresh_filters();
            p.fit_rows();
            if let Some(source) = self.put_away.2.as_ref().filter(|_| footer) {
                // The footer still stands among the rows, and is no group of its own.
                p.tables[i].sections = source.sections.clone();
            }
        } else if d.phase != Phase::Up {
            tx.live_only();
        }
        if row_changed && tx.system_screen_reader() {
            if let Some(preview) = self.footer_preview(i) {
                tx.announce(preview.message(), rune::LiveRegion::Polite);
            } else if footer && d.cancelled() {
                tx.announce(
                    format!("Resize canceled. Footer row is row {}.", y as u32),
                    rune::LiveRegion::Polite,
                );
            } else if footer && size.1 == y as u32 && d.phase != Phase::Up {
                tx.announce(
                    format!("Footer row stays in row {}.", y as u32),
                    rune::LiveRegion::Polite,
                );
            }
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
        s.tables[2].position.set([100.0, 1900.0]);
        s.selected = vec![1, 0];
        s.pan_to([-17.0, -42.0]);
        for (axis, actions) in [[Left, Center, Right], [Top, Middle, Bottom]]
            .into_iter()
            .enumerate()
        {
            for (action, fraction) in actions.into_iter().zip([0.0, 0.5, 1.0]) {
                s.tables[0].position.set([800.0; 2]);
                s.tables[1].position.set([1300.0; 2]);
                let hi = 1300.0 + s.tables[1].size()[axis];
                s.arrange_selected(action);
                for t in &s.tables[..2] {
                    let edge = t.position.get()[axis] + t.size()[axis] * fraction;
                    assert_eq!(edge, 800.0 + (hi - 800.0) * fraction);
                }
                assert_eq!(s.tables[0].position.get()[1 - axis], 800.0);
                assert_eq!(s.tables[1].position.get()[1 - axis], 1300.0);
                assert_eq!(s.tables[2].position.get(), [100.0, 1900.0]);
                assert_eq!(s.pan.get(), [-17.0, -42.0]);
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
