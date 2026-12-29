use super::{
    Canvas, Table,
    commands::Target,
    layout::{DRAG_THRESHOLD, MAX_TABLE_COLS, MAX_TABLE_ROWS},
    sidebar, view,
};
use crate::engine::{Pos, Rect};
use crate::theme::Theme;
use rune::{Cursor, Drag, El, Phase, Tx, el};

pub(super) struct Cells {
    pointer: [f32; 2],
    offset: [f32; 2],
    pan: [f32; 2],
    grab: Pos,
    size: [usize; 2],
    table_size: [f32; 2],
    table_offset: [f32; 2],
    moved: bool,
}

impl Canvas {
    pub(super) fn can_carry(&self) -> bool {
        let p = self.project();
        p.cells_selected()
            && p.active_visible()
            && !p.several()
            && !p.in_pivot()
            && p.google.is_none()
            && p.tables[p.active.0].filter.is_none()
            && !self.is_typing()
            && self.renaming.is_none()
            && self.chart_data.is_none()
            && self.moving.is_none()
    }

    fn canvas_point(&self, mut pointer: [f32; 2]) -> [f32; 2] {
        pointer[0] -= if self.sidebar { sidebar::WIDTH } else { 0.0 };
        pointer[1] -= view::BAR + view::FORMULA + 2.0;
        pointer
    }

    pub(super) fn cell_under(&self, pointer: [f32; 2]) -> Option<(usize, Pos)> {
        let canvas = self.canvas_point(pointer);
        if !(0..2).all(|a| (0.0..self.viewport[a]).contains(&canvas[a])) {
            return None;
        }
        let p = self.project();
        let (point, pan) = (p.logical(canvas), p.pan.get());
        if p.charts.iter().any(|c| {
            let at = c.position.get();
            (0..2).all(|a| (at[a]..at[a] + c.size[a]).contains(&(point[a] - pan[a])))
        }) {
            return None;
        }
        for &i in p.order.iter().rev() {
            let t = &p.tables[i];
            let (at, size) = (t.position.get(), t.size());
            let local = [0, 1].map(|a| point[a] - pan[a] - at[a]);
            let (pin, top) = (t.pinned(pan), t.title_height() + view::HEAD);
            let corner = [size[0], size[1] - t.caption_height()];
            let controls = [
                corner,
                [pin[0] + view::GUTTER / 2.0, corner[1] + 12.0],
                [corner[0] + 12.0, top + pin[1] - view::HEAD / 2.0],
            ];
            let over =
                |c: &[f32; 2]| (0..2).all(|a| (c[a] - 12.0..c[a] + 12.0).contains(&local[a]));
            if t.pivot.is_none() && controls.iter().any(over) {
                return None;
            }
            if !(0..2).all(|a| (0.0..size[a]).contains(&local[a])) {
                continue;
            }
            if local[1] >= corner[1] {
                return None;
            }
            let start = [view::GUTTER + pin[0], top + pin[1]];
            if (0..2).any(|a| local[a] < start[a]) {
                return None;
            }
            let drag = [local[0] - view::GUTTER - pin[0], local[1] - top - pin[1]];
            let at = Target::Cell(Pos::new(0, 0)).endpoints(t, pan, Some(drag)).1;
            return t.in_grid(at).then_some((i, at));
        }
        None
    }

    pub(super) fn carried_to(&self) -> Option<(usize, Rect)> {
        let c = self
            .carrying
            .as_ref()
            .filter(|c| c.moved || c.pan != self.project().pan.get())?;
        self.cell_under(c.pointer)?;
        let (i, mut at) =
            self.cell_under([c.pointer[0] + c.offset[0], c.pointer[1] + c.offset[1]])?;
        let t = &self.project().tables[i];
        if c.size == [1, 1] {
            // A merged cell takes a single one as it is.
            return Some((i, t.area(at)));
        }
        at.col = t.next_col(at.col, -(c.grab.col as i32));
        at.row = t.next_row(at.row, -(c.grab.row as i32));
        let cols = t.landing(at.col, MAX_TABLE_COLS, c.size[0], true);
        let rows = t.landing(at.row, MAX_TABLE_ROWS, c.size[1], false);
        Some((i, Rect::new(at, Pos::new(*cols.last()?, *rows.last()?))))
    }

    pub(super) fn carried_table(&self) -> Option<([f32; 2], [f32; 2])> {
        let c = self
            .carrying
            .as_ref()
            .filter(|c| c.moved || c.pan != self.project().pan.get())?;
        let canvas = self.canvas_point(c.pointer);
        if !(0..2).all(|a| (0.0..self.viewport[a]).contains(&canvas[a])) {
            return None;
        }
        let p = self.project();
        let pan = p.pan.get();
        let pointer = p.logical(canvas);
        if p.objects().any(|(at, size)| {
            let at = at.get();
            (0..2).all(|a| (at[a]..at[a] + size[a]).contains(&(pointer[a] - pan[a])))
        }) {
            return None;
        }
        let corrected = [c.pointer[0] + c.offset[0], c.pointer[1] + c.offset[1]];
        let point = p.logical(self.canvas_point(corrected));
        let at = [0, 1].map(|a| (point[a] - pan[a] - c.table_offset[a]).max(0.0));
        (p.free_columns() >= c.size[0] as u32 && p.table_space(at, c.table_size))
            .then_some((at, c.table_size))
    }

    fn carry_cells(&mut self, d: &mut Drag, tx: &mut Tx) {
        if d.phase == Phase::Down {
            if !self.can_carry() {
                return;
            }
            self.notice = None;
            let p = self.project();
            let (r, t, pan) = (p.range(), &p.tables[p.active.0], p.pan.get());
            let rect = area(t, r, pan);
            if rect[2] <= 0.0 || rect[3] <= 0.0 {
                return;
            }
            let point = p.logical(self.canvas_point(d.window));
            let position = t.position.get();
            let offset = [0, 1].map(|a| {
                let low = position[a] + pan[a] + rect[a];
                let inset = (rect[a + 2] / 2.0).min(0.01);
                (point[a].clamp(low + inset, low + rect[a + 2] - inset) - point[a]) * p.zoom
            });
            let corrected = [d.window[0] + offset[0], d.window[1] + offset[1]];
            let Some((_, at)) = self.cell_under(corrected) else {
                return;
            };
            let [cols, rows] = t.axes(r);
            let grab = Pos::new(
                cols.iter().filter(|&&c| c < at.col).count() as u32,
                rows.iter().filter(|&&r| r < at.row).count() as u32,
            );
            let point = p.logical(self.canvas_point(corrected));
            let pin = t.pinned(pan);
            let cell = [
                view::GUTTER + if at.col == 0 { pin[0] } else { t.x(at.col) },
                t.title_height() + view::HEAD + if at.row == 0 { pin[1] } else { t.y(at.row) },
            ];
            let inset = [0, 1].map(|a| point[a] - position[a] - pan[a] - cell[a]);
            let table_offset = [
                view::GUTTER
                    + cols[..grab.col as usize]
                        .iter()
                        .map(|&c| t.width(c))
                        .sum::<f32>()
                    + inset[0],
                t.title_height()
                    + view::HEAD
                    + rows[..grab.row as usize]
                        .iter()
                        .map(|&r| t.height(r))
                        .sum::<f32>()
                    + inset[1],
            ];
            let table_size = [
                view::GUTTER + cols.iter().map(|&c| t.width(c)).sum::<f32>(),
                t.title_height() + view::HEAD + rows.iter().map(|&r| t.height(r)).sum::<f32>(),
            ];
            self.carrying = Some(Cells {
                pointer: d.window,
                offset,
                pan,
                grab,
                size: [cols.len(), rows.len()],
                table_size,
                table_offset,
                moved: false,
            });
            self.pressing = true;
        }
        if let Some(c) = &mut self.carrying {
            c.pointer = d.window;
            c.moved |= d.dx.hypot(d.dy) > DRAG_THRESHOLD;
        }
        if d.phase == Phase::Up {
            let target = self.carried_to().filter(|_| !d.cancelled());
            let table = self.carried_table().filter(|_| !d.cancelled());
            self.carrying = None;
            self.pressing = false;
            tx.set_cursor(None);
            if let Some((i, r)) = target {
                self.transfer_cells((i, r.min), tx.mods().alt, tx);
            } else if let Some((at, _)) = table {
                self.table_from_selection(Some(at), tx);
            }
        } else {
            tx.set_cursor(Some(Cursor::Grabbing));
        }
        tx.instant();
    }
}

fn area(t: &Table, r: Rect, pan: [f32; 2]) -> [f32; 4] {
    let pinned = t.pinned(pan);
    let extent = |cols: bool, first: u32, last: u32| {
        let a = usize::from(!cols);
        let frozen = if cols { t.freeze_col } else { t.freeze_row };
        let start = t.axis_at(cols, first).0;
        let (edge, size) = t.axis_at(cols, last);
        let pin = if frozen { pinned[a] } else { 0.0 };
        let first_size = t.axis_at(cols, 0).1;
        let boundary = if frozen { pin + first_size } else { 0.0 };
        let floor = if first > 0 { boundary } else { 0.0 };
        let start = (start + if first == 0 { pin } else { 0.0 }).max(floor);
        let end = (edge + size).max(if first == 0 { boundary } else { 0.0 });
        (start, end - start)
    };
    let (x, w) = extent(true, r.min.col, r.max.col);
    let (y, h) = extent(false, r.min.row, r.max.row);
    [view::GUTTER + x, t.title_height() + view::HEAD + y, w, h]
}

pub(super) fn landing(s: &Canvas, t: &Theme) -> Option<El> {
    if let Some((at, size)) = s.carried_table() {
        return Some(
            el().key("selection-table-preview")
                .absolute(at[0], at[1])
                .size(size[0], size[1])
                .border(2.5 / s.project().zoom, t.accent)
                .fill(t.accent.alpha(if t.dark { 0.2 } else { 0.1 }))
                .inert(),
        );
    }
    let (i, r) = s.carried_to()?;
    let p = s.project();
    let table = &p.tables[i];
    let [x, y, w, h] = area(table, r, p.pan.get());
    let at = table.position.get();
    let ink = t.ink(table.tint);
    Some(
        el().key(format!("table-{i}-cells-landing"))
            .absolute(at[0] + x, at[1] + y)
            .size(w, h)
            .border(2.5 / p.zoom, ink)
            .fill(ink.alpha(if t.dark { 0.2 } else { 0.1 }))
            .inert(),
    )
}

pub(super) fn grips(s: &Canvas, i: usize, r: Rect) -> Vec<El> {
    if !s.can_carry() {
        return vec![];
    }
    let p = s.project();
    let table = &p.tables[i];
    let edge = 4.0 / p.zoom;
    let [x, y, w, h] = area(table, r, p.pan.get());
    let shows = w > 0.0 && h > 0.0;
    if !shows && s.carrying.is_none() {
        return vec![];
    }
    let (w, h) = (w.max(1.0), h.max(1.0));
    [
        ("left", [x - edge, y, edge * 2.0, h]),
        ("right", [x + w - edge, y, edge * 2.0, h]),
        ("top", [x, y - edge, w, edge * 2.0]),
        ("bottom", [x, y + h - edge, w, edge * 2.0]),
    ]
    .into_iter()
    .map(|(side, [x, y, w, h])| {
        let left = x.max(view::GUTTER);
        let top = y.max(table.title_height() + view::HEAD);
        el().key(format!("table-{i}-move-cells-{side}"))
            .label("Move Selected Cells")
            // VoiceOver can’t drag, but cut and paste.
            .a11y_hidden()
            .help("Drag to move these cells. Drop on empty canvas to make a new table. Hold Option to copy within a table.")
            .absolute(left, top)
            .size(x + w - left, y + h - top)
            .opacity(if shows { 1.0 } else { 0.0 })
            .cursor(Cursor::Grab)
            .on_drag(Canvas::carry_cells)
    })
    .collect()
}
