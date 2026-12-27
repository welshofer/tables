//! Continues the selected cells over more cells: by the dot at the selection's corner, or with
//! Fill Down and Fill Right.

use super::view::{CELL_H, GUTTER, HEAD, TITLE};
use super::{Canvas, Table, commands::Target, layout::DRAG_THRESHOLD, names};
use crate::engine::{Pos, Rect};
use crate::theme::Theme;
use rune::{Color, Cursor, Drag, El, Phase, Tx, el};

const DOT: f32 = 8.0;
/// Easier to hit than to see.
const HIT: f32 = 18.0;

/// What a fill covers when its corner is pulled to a cell: across or down, whichever is further.
fn reach(from: Rect, at: Pos) -> Rect {
    let past = |min: u32, max: u32, at: u32| at.saturating_sub(max).max(min.saturating_sub(at));
    let mut to = from;
    if past(from.min.row, from.max.row, at.row) >= past(from.min.col, from.max.col, at.col) {
        to.min.row = to.min.row.min(at.row);
        to.max.row = to.max.row.max(at.row);
    } else {
        to.min.col = to.min.col.min(at.col);
        to.max.col = to.max.col.max(at.col);
    }
    to
}

/// The cells a command copies and where they go: the first row or column of the selection over
/// the rest, or over a single one from the cells before it.
fn source(selection: Rect, right: bool) -> Option<(Rect, Rect)> {
    let (mut from, mut to) = (selection, selection);
    if right {
        if to.cols() == 1 {
            to.min.col = to.min.col.checked_sub(1)?;
        }
        (from.min.col, from.max.col) = (to.min.col, to.min.col);
    } else {
        if to.rows() == 1 {
            to.min.row = to.min.row.checked_sub(1)?;
        }
        (from.min.row, from.max.row) = (to.min.row, to.min.row);
    }
    Some((from, to))
}

impl Table {
    /// As far down as the visible column beside these cells goes on.
    pub(super) fn alongside(&self, from: Rect) -> Rect {
        let body = |row| self.row_visible(row) && !self.is_footer(row);
        let full = |col, row| body(row) && !self.sheet.input(Pos::new(col, row)).is_empty();
        let mut to = from;
        let cols = [
            self.next_col(from.min.col, -1),
            self.next_col(from.max.col, 1),
        ];
        let own = from.min.col..=from.max.col;
        let mut cols = cols.into_iter().filter(|c| !own.contains(c));
        if let Some(col) = cols.find(|&c| full(c, to.max.row + 1)) {
            while full(col, to.max.row + 1) {
                to.max.row += 1;
            }
        }
        to
    }
}

impl Canvas {
    /// Nothing is written to cells that can't be seen.
    pub(super) fn can_fill(&self) -> bool {
        let p = self.project();
        p.cells_selected()
            && p.active_visible()
            && p.tables[p.active.0].filter.is_none()
            && !p.tables[p.active.0].hides(p.range())
            && self.editing.is_none()
            && self.chart_data.is_none()
    }

    pub(super) fn can_fill_selection(&self, right: bool) -> bool {
        let p = self.project();
        let cells = source(p.range(), right);
        self.can_fill() && cells.is_some_and(|(_, to)| !p.tables[p.active.0].hides(to))
    }

    pub(super) fn fill_selection(&mut self, right: bool, tx: &mut Tx) {
        if let Some((from, to)) = source(self.project().range(), right) {
            self.fill(from, to, false);
            tx.instant();
        }
    }

    fn fill(&mut self, from: Rect, to: Rect, series: bool) {
        let p = self.project_mut();
        p.tables[p.active.0]
            .sheet
            .fill_with(from, to, series, names::shifted);
        p.recalculate();
    }

    fn drag_fill(&mut self, i: usize, d: &mut Drag, tx: &mut Tx) {
        let p = self.project();
        let (from, t) = (p.range(), &p.tables[i]);
        let ([dx, dy], pan) = (p.logical([d.dx, d.dy]), p.pan.get());
        let ([right, down], Pos { col, row }) = (t.pinned(pan), from.max);
        // Halfway into the next row is far enough to mean it. A frozen row or column covers others,
        // though, so it is only meant when the pointer is over it.
        let along = |i: u32, start: f32, size: f32, first: f32, shift: f32, by: f32| {
            let at = size - CELL_H / 2.0 + by;
            if i == 0 || shift == 0.0 {
                return at;
            }
            let covered = first + shift - start;
            let edge = covered + ((size - covered) / 2.0).clamp(0.0, 1.0);
            at.max(edge.min(size + by))
        };
        let at = [
            along(col, t.x(col), t.width(col), t.width(0), right, dx),
            along(row, t.y(row), t.height(row), t.height(0), down, dy),
        ];
        let (_, at) = Target::Cell(from.max).endpoints(t, pan, Some(at));
        // Less than this is a click, unless the pointer only came back.
        d.data = d.data.max(d.dx.hypot(d.dy));
        let to = match (d.data > DRAG_THRESHOLD, d.clicks) {
            (true, _) => reach(from, at),
            (false, 2) => t.alongside(from),
            _ => from,
        };
        let to = t.in_sight(from, to);
        match d.phase {
            Phase::Down => {
                self.end_rename(true);
                self.notice = None;
                self.filling = Some(from);
            }
            Phase::Up => {
                self.filling = None;
                if !d.cancelled() && to != from {
                    self.fill(from, to, true);
                    let p = self.project_mut();
                    p.active.1 = to.min;
                    p.far = Some(to.max);
                }
            }
            _ => self.filling = Some(if d.cancelled() { from } else { to }),
        }
        tx.instant();
    }
}

/// Where the dot goes for a selection that ends at `end`, in the table's own coordinates: nowhere
/// while the frozen row or column, moved by `shift`, covers that corner.
pub(super) fn corner(t: &Table, end: Pos, shift: [f32; 2]) -> Option<[f32; 2]> {
    let along = |at: f32, frozen: bool, i: u32, first: f32, shift: f32| match frozen {
        true if i == 0 => Some(at + shift),
        true if at <= first + shift => None,
        _ => Some(at),
    };
    let ([width, height], top) = (t.size(), TITLE + HEAD);
    let right = GUTTER + t.x(end.col + 1);
    let bottom = top + t.y(end.row + 1);
    let first = [GUTTER + t.width(0), top + t.height(0)];
    let mut x = along(right, t.freeze_col, end.col, first[0], shift[0])? - 1.0;
    let y = along(bottom, t.freeze_row, end.row, first[1], shift[1])? - 1.0;
    // Keep clear of the grip that resizes the table.
    if x > width - 12.0 && y > height - 12.0 {
        x -= 22.0;
    }
    Some([x.min(width - 5.0), y.min(height - 5.0)])
}

/// The dot at the corner of the selected cells.
pub(super) fn handle(i: usize, t: &Theme, color: Color, [x, y]: [f32; 2]) -> El {
    el().key(format!("table-{i}-fill"))
        .label("Fill")
        .help("Drag to continue these cells, or double-click to fill down")
        .absolute(x - HIT / 2.0, y - HIT / 2.0)
        .size(HIT, HIT)
        .center()
        .cursor(Cursor::Crosshair)
        .child(
            el().size(DOT, DOT)
                .radius(DOT / 2.0)
                .fill(color)
                .border(1.0, t.bg),
        )
        .on_drag(move |s: &mut Canvas, d, tx| s.drag_fill(i, d, tx))
}
