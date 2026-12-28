//! Continues the selected cells over more cells: by the dot at the selection's corner, or with
//! Fill Down and Fill Right.

use super::view::{CELL_H, GUTTER, HEAD};
use super::{Canvas, Table, commands::Target, layout::DRAG_THRESHOLD, names};
use crate::engine::{Pos, Rect};
use crate::theme::Theme;
use rune::{Color, Cursor, Drag, El, Phase, Tx, el};

const DOT: f32 = 8.0;
/// Easier to hit than to see.
const HIT: f32 = 18.0;

/// How far the dot has been pulled.
#[derive(Clone, Copy)]
pub(super) struct Pull {
    /// From where it was pressed to where the pointer is, in canvas points.
    by: [f32; 2],
    /// Whether that ever was more than a click.
    moved: bool,
    twice: bool,
}

impl Pull {
    pub(super) fn go(&mut self, [dx, dy]: [f32; 2], zoom: f32) {
        self.by = [self.by[0] + dx, self.by[1] + dy];
        self.moved |= self.by[0].hypot(self.by[1]) * zoom > DRAG_THRESHOLD;
    }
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
    /// What the dot covers when it is pulled this far from the corner of these cells.
    fn pulled(&self, from: Rect, [dx, dy]: [f32; 2], pan: [f32; 2]) -> Rect {
        // Halfway into the next cell is far enough to mean it. One before these only counts when
        // the pointer is over it.
        let [x, y] = [dx, dy].map(|by| match by > 0.0 {
            true => (by - CELL_H / 2.0).max(0.0),
            false => by,
        });
        let Pos { col, row } = from.max;
        let cell = |x: f32, y: f32| {
            let at = [self.width(col) + x, self.height(row) + y];
            Target::Cell(from.max).endpoints(self, pan, Some(at)).1
        };
        let (mut at, over) = (cell(x, y), cell(dx, dy));
        // Halfway back from just beside a frozen row or column is on it already.
        if at.col == 0 {
            at.col = over.col;
        }
        if at.row == 0 {
            at.row = over.row;
        }
        let beside = x != 0.0 && !(from.min.col..=col).contains(&at.col);
        let below = y != 0.0 && !(from.min.row..=row).contains(&at.row);
        let mut to = from;
        // Only one way, which is the longer one.
        if beside && !(below && dy.abs() >= dx.abs()) {
            to.min.col = to.min.col.min(at.col);
            to.max.col = to.max.col.max(at.col);
        } else if below {
            to.min.row = to.min.row.min(at.row);
            to.max.row = to.max.row.max(at.row);
        }
        to
    }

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
            && !p.in_pivot()
            && !p.tables[p.active.0].locked
            && p.tables[p.active.0].filter.is_none()
            && !p.tables[p.active.0].hides(p.range())
            && self.editing.is_none()
            && self.chart_data.is_none()
            && self.carrying.is_none()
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

    /// Where the dot that is being pulled is drawn, from the window's corner on, in canvas points.
    pub(super) fn dot(&self) -> Option<[f32; 2]> {
        let (_, p) = (self.pull?, self.project());
        let (t, pan) = (&p.tables[p.active.0], p.pan.get());
        let ([x, y], _) = corner(t, p.range().max, t.pinned(pan));
        Some([x + pan[0], y + pan[1]])
    }

    /// What would be filled if the dot were let go now.
    pub(super) fn filling(&self) -> Option<Rect> {
        let (pull, p) = (self.pull?, self.project());
        let (from, t) = (p.range(), &p.tables[p.active.0]);
        let to = match pull.moved {
            true => t.pulled(from, pull.by, p.pan.get()),
            false if pull.twice => t.alongside(from),
            false => from,
        };
        Some(t.in_sight(from, to))
    }

    fn drag_fill(&mut self, d: &mut Drag, tx: &mut Tx) {
        if d.phase == Phase::Down {
            self.end_rename(true);
            self.notice = None;
            self.pull = Some(Pull {
                by: [0.0; 2],
                moved: false,
                twice: d.clicks == 2,
            });
        }
        let (from, zoom) = (self.project().range(), self.project().zoom);
        if let Some(pull) = &mut self.pull {
            let [x, y] = pull.by;
            // Seen from the dot, as the canvas may have been scrolled since.
            pull.go([d.x - d.start_x - x, d.y - d.start_y - y], zoom);
        }
        if d.phase == Phase::Up {
            let to = self.filling().filter(|&to| to != from && !d.cancelled());
            self.pull = None;
            if let Some(to) = to {
                self.fill(from, to, true);
                let p = self.project_mut();
                p.active.1 = to.min;
                p.far = Some(to.max);
            }
        }
        tx.instant();
    }
}

/// Where the dot goes for a selection that ends at `end`, in the table's own coordinates, and
/// whether it shows: not while the frozen row or column, moved by `shift`, covers that corner.
pub(super) fn corner(t: &Table, end: Pos, shift: [f32; 2]) -> ([f32; 2], bool) {
    let along = |at: f32, frozen: bool, i: u32, first: f32, shift: f32| match frozen && i == 0 {
        true => (at + shift, true),
        false => (at, !frozen || at > first + shift),
    };
    let ([width, height], top) = (t.size(), t.title_height() + HEAD);
    let height = height - t.caption_height();
    let right = GUTTER + t.x(end.col + 1);
    let bottom = top + t.y(end.row + 1);
    let first = [GUTTER + t.width(0), top + t.height(0)];
    let (x, beside) = along(right, t.freeze_col, end.col, first[0], shift[0]);
    let (y, below) = along(bottom, t.freeze_row, end.row, first[1], shift[1]);
    let [mut x, y] = [x - 1.0, y - 1.0];
    // Keep clear of the grip that resizes the table.
    if x > width - 12.0 && y > height - 12.0 {
        x -= 22.0;
    }
    ([x.min(width - 5.0), y.min(height - 5.0)], beside && below)
}

/// The dot at the corner of the selected cells.
pub(super) fn handle(i: usize, t: &Theme, color: Color, [x, y]: [f32; 2]) -> El {
    el().key(format!("table-{i}-fill"))
        .label("Fill")
        .help("Drag to continue these cells, or double-click to fill down.")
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
        .on_drag(Canvas::drag_fill)
}
