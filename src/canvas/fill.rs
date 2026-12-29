//! Continues the selected cells over more cells: by the dot at the selection's corner, or with
//! Autofill. Fill Down and Fill Right copy them.

use super::merges::inside;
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

/// Where Autofill goes from the cells that have something in them.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Way {
    Down,
    Right,
    Up,
    Left,
}

impl Way {
    pub(super) fn of(id: &str) -> Option<Self> {
        Some(match id {
            "autofill-down" => Self::Down,
            "autofill-right" => Self::Right,
            "autofill-up" => Self::Up,
            "autofill-left" => Self::Left,
            _ => return None,
        })
    }

    fn vertical(self) -> bool {
        matches!(self, Self::Down | Self::Up)
    }
}

impl Table {
    /// The cells that Autofill goes on from, and with them those it fills: the empty ones that are
    /// selected as well. If there are none, it goes on as far as the column beside does, or else to
    /// the end. It never writes over anything.
    fn autofill(&self, selection: Rect, way: Way) -> Option<(Rect, Rect)> {
        let vertical = way.vertical();
        let (mut low, mut high, end) = match vertical {
            true => (selection.min.row, selection.max.row, self.rows),
            false => (selection.min.col, selection.max.col, self.cols),
        };
        // A heading isn't the first of what is below it, and a total isn't the next.
        let heading = if vertical {
            self.sheet.header
        } else {
            self.header_col
        };
        low += u32::from(heading && low == 0 && high > 0);
        let footer = |line| vertical && self.is_footer(line);
        high -= u32::from(footer(high) && high > low);
        let filled = |line: &u32| {
            let across = match vertical {
                true => selection.min.col..=selection.max.col,
                false => selection.min.row..=selection.max.row,
            };
            across.into_iter().any(|i| {
                let at = match vertical {
                    true => Pos::new(i, *line),
                    false => Pos::new(*line, i),
                };
                !self.sheet.input(self.holder(at)).is_empty()
            })
        };
        let first = (low..=high).find(filled)?;
        let last = (low..=high).rev().find(filled)?;
        let lines = |low, high| {
            let mut area = selection;
            match vertical {
                true => (area.min.row, area.max.row) = (low, high),
                false => (area.min.col, area.max.col) = (low, high),
            }
            area
        };
        let from = lines(first, last);
        let seen = |line: u32| match vertical {
            true => self.row_visible(line),
            false => !self.hidden_cols.contains(&line),
        };
        let free = |line: &u32| seen(*line) && !footer(*line) && !filled(line);
        let ahead = matches!(way, Way::Down | Way::Right);
        let mut to = match ahead {
            true => lines(first, high),
            false => lines(low, last),
        };
        if to == from {
            to = match ahead {
                true => lines(first, (last + 1..end).take_while(free).last()?),
                false => lines(
                    (u32::from(heading)..first).rev().take_while(free).last()?,
                    last,
                ),
            };
            let beside = self.alongside(from).max.row;
            if way == Way::Down && beside > last {
                to.max.row = to.max.row.min(beside);
            }
        }
        Some((from, to))
    }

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
        let input = |col, row| self.sheet.input(self.holder(Pos::new(col, row)));
        let full = |col, row| body(row) && !input(col, row).is_empty();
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

/// The part of `to` that is beyond `from`, on the one side to which it goes, and whether that is
/// above or below.
fn beyond(from: Rect, to: Rect) -> Option<(Rect, bool)> {
    let mut rest = to;
    let down = to.min.row < from.min.row || to.max.row > from.max.row;
    if to.max.row > from.max.row {
        rest.min.row = from.max.row + 1;
    } else if to.min.row < from.min.row {
        rest.max.row = from.min.row - 1;
    } else if to.max.col > from.max.col {
        rest.min.col = from.max.col + 1;
    } else if to.min.col < from.min.col {
        rest.max.col = from.min.col - 1;
    } else {
        return None;
    }
    Some((rest, down))
}

impl Table {
    /// A merged cell that lies along the way is only repeated as a whole, and so are the cells
    /// beside it.
    fn in_whole_steps(&self, from: Rect, mut to: Rect) -> Rect {
        let Some((rest, down)) = beyond(from, to) else {
            return to;
        };
        let long = |area: Rect| if down { area.rows() } else { area.cols() } > 1;
        if !self.merges.touching(from).any(long) {
            return to;
        }
        let (n, step) = match down {
            true => (rest.rows(), from.rows()),
            false => (rest.cols(), from.cols()),
        };
        let less = n % step;
        match down {
            true if rest.min.row > from.max.row => to.max.row -= less,
            true => to.min.row += less,
            false if rest.min.col > from.max.col => to.max.col -= less,
            false => to.min.col += less,
        }
        to
    }

    /// Merged cells are repeated like others. A single row or column fills those that are there.
    fn fill_merged(&mut self, from: Rect, to: Rect, series: bool) -> Result<(), &'static str> {
        let Some((rest, down)) = beyond(from, to) else {
            return Ok(());
        };
        let list = |low, high| (low..=high).collect::<Vec<u32>>();
        let cols = list(rest.min.col, rest.max.col);
        let rows = list(rest.min.row, rest.max.row);
        let block = [&cols[..], &rows[..]];
        let (step, length) = match down {
            true => (from.rows(), rest.rows()),
            false => (from.cols(), rest.cols()),
        };
        let on = rest.min.row > from.max.row || rest.min.col > from.max.col;
        // An area of the source `n` times further on, or back.
        let again = |area: Rect, n: u32| {
            let go = |at: u32| match on {
                true => Some(at + n * step),
                false => at.checked_sub(n * step),
            };
            let at = |p: Pos| match down {
                true => Some(Pos::new(p.col, go(p.row)?)),
                false => Some(Pos::new(go(p.col)?, p.row)),
            };
            let place = Rect::new(at(area.min)?, at(area.max)?);
            inside(rest, place).then_some(place)
        };
        // A row chosen by its heading can have only a part of one, which isn't repeated.
        let own = self.merges.touching(from);
        let own: Vec<_> = own.filter(|area| inside(from, *area)).collect();
        let times = 1..=length.div_ceil(step);
        let new: Vec<_> = times
            .flat_map(|n| own.iter().filter_map(move |area| again(*area, n)))
            .collect();
        let mut merges = self.replacing(&self.merges, block, &new)?;
        if own.is_empty() && step == 1 {
            merges = self.merges.clone();
        }
        let skip = |at: Pos| merges.area(at).min != at;
        self.sheet.fill_with(from, to, series, skip, names::shifted);
        self.adopt(merges, block);
        Ok(())
    }
}

impl Canvas {
    /// Nothing is written to cells that can't be seen.
    pub(super) fn can_fill(&self) -> bool {
        let p = self.project();
        p.cells_selected()
            && p.active_visible()
            && !p.several()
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
        let cells = self.fill_source(right);
        self.can_fill() && cells.is_some_and(|(_, to)| !p.tables[p.active.0].hides(to))
    }

    fn fill_source(&self, right: bool) -> Option<(Rect, Rect)> {
        let p = self.project();
        let table = &p.tables[p.active.0];
        let (from, to) = source(p.range(), right)?;
        let from = table.merges.grown(from);
        let to = table.in_whole_steps(from, to);
        (inside(to, from) && to != from).then_some((from, to))
    }

    pub(super) fn fill_selection(&mut self, right: bool, tx: &mut Tx) {
        if let Some((from, to)) = self.fill_source(right) {
            self.fill(from, to, false, tx);
            tx.instant();
        }
    }

    fn autofill_source(&self, way: Way) -> Option<(Rect, Rect)> {
        let p = self.project();
        let table = &p.tables[p.active.0];
        let (from, to) = table.autofill(p.range(), way)?;
        let from = table.merges.grown(from);
        let to = table.in_whole_steps(from, to);
        (inside(to, from) && to != from && !table.hides(to)).then_some((from, to))
    }

    pub(super) fn can_autofill(&self, way: Way) -> bool {
        self.can_fill() && self.autofill_source(way).is_some()
    }

    pub(super) fn autofill(&mut self, way: Way, tx: &mut Tx) {
        if let Some((from, to)) = self.autofill_source(way) {
            self.go_on(from, to, tx);
            tx.instant();
        }
    }

    /// Continues these cells and selects all of them.
    fn go_on(&mut self, from: Rect, to: Rect, tx: &mut Tx) {
        if self.fill(from, to, true, tx) {
            let p = self.project_mut();
            p.active.1 = to.min;
            p.far = Some(to.max);
        }
    }

    fn fill(&mut self, from: Rect, to: Rect, series: bool, tx: &mut Tx) -> bool {
        let p = self.project_mut();
        let done = p.tables[p.active.0].fill_merged(from, to, series);
        p.recalculate();
        if let Err(message) = done {
            self.refuse(message, tx);
        }
        done.is_ok()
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
        Some(t.in_whole_steps(from, t.in_sight(from, to)))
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
                self.go_on(from, to, tx);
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
    let bottom = top + t.bottom(end.row);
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
        // VoiceOver can’t drag. Autofill Down and Autofill Right do the same.
        .a11y_hidden()
        .help("Drag to go on with numbers, dates, days or months. Double-click to fill down.")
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
