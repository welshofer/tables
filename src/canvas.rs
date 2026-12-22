//! A disposable, in-memory Rune experiment. The two sheet indices are stable
//! identities, independent of the tables' positions and drawing order.

mod calc;
#[cfg(test)]
mod tests;
mod view;

use crate::edit::Place;
use crate::engine::{Pos, Rect, Sheet};
use crate::grid;
use rune::{AppSpec, Drag, Key, KeyEvent, Live, Phase, TextEdit, Titlebar, Tx};

const NAMES: [&str; 2] = ["Revenue", "Summary"];
const COLS: u32 = 4;
const ROWS: u32 = 6;

pub(super) fn run() {
    build().run();
}

fn build() -> rune::App<Canvas> {
    rune::App::new(AppSpec {
        min_size: Some((740.0, 440.0)),
        families: ("system-ui", "ui-monospace"),
        on_key: Some(Canvas::key),
        ..AppSpec::new("Tables Canvas", (1120.0, 620.0), Canvas::new, view::view)
    })
    .titlebar(Titlebar::new(view::BAR))
}

fn sample(rows: [[&str; COLS as usize]; ROWS as usize]) -> Sheet {
    let mut sheet = Sheet::default();
    for (r, row) in rows.into_iter().enumerate() {
        for (c, input) in row.into_iter().enumerate() {
            sheet.enter(Pos::new(c as u32, r as u32), input);
        }
    }
    sheet
}

struct Canvas {
    sheets: [Sheet; 2],
    results: calc::Results,
    pan: Live<[f32; 2]>,
    dots: rune::Pixels,
    dot_offset: Live<[f32; 2]>,
    offsets: [Live<[f32; 2]>; 2],
    front: usize,
    active: (usize, Pos),
    editing: Option<Place>,
    input: TextEdit,
    // A reference being picked with the pointer, and where it starts in the editor.
    picking: Option<(usize, Rect, usize)>,
}

impl Canvas {
    fn new() -> Self {
        let sheets = [
            sample([
                ["Channel", "Sales", "Costs", "Profit"],
                ["Online", "$4800", "$1900", "=B2-C2"],
                ["Retail", "$3200", "$1650", "=B3-C3"],
                ["Wholesale", "$2400", "$1100", "=B4-C4"],
                ["Events", "$1600", "$550", "=B5-C5"],
                ["Total", "=SUM(B2:B5)", "=SUM(C2:C5)", "=B6-C6"],
            ]),
            sample([
                ["Metric", "Actual", "Target", "Difference"],
                ["Revenue", "=SUM(Revenue::B2:B5)", "$11000", "=B2-C2"],
                ["Costs", "=Revenue::C6", "$5500", "=B3-C3"],
                ["Avg. sales", "=AVERAGE(Revenue::B2:B5)", "=C2/4", "=B4-C4"],
                ["Peak sales", "=MAX(Revenue::B2:B5)", "$4500", "=B5-C5"],
                ["Profit", "=B2-B3", "=C2-C3", "=B6-C6"],
            ]),
        ];
        let mut results = calc::Results::default();
        results.run(&sheets);
        Self {
            sheets,
            results,
            pan: Live::new([0.0; 2]),
            dots: view::dot_tile(),
            dot_offset: Live::new([0.0; 2]),
            offsets: std::array::from_fn(|_| Live::new([0.0; 2])),
            front: 1,
            active: (1, Pos::new(1, 1)),
            editing: None,
            input: TextEdit::new(""),
            picking: None,
        }
    }

    fn pan_to(&self, pos: [f32; 2]) {
        self.pan.set(pos);
        self.dot_offset.set(pos.map(|v| v.rem_euclid(view::PITCH)));
    }

    fn reset_layout(&mut self) {
        self.pan_to([0.0; 2]);
        for offset in &self.offsets {
            offset.set([0.0; 2]);
        }
    }

    // Rune sends total pointer travel since mouse-down, even as the target moves.
    fn drag(&mut self, table: Option<usize>, d: &mut Drag, tx: &mut Tx) {
        if d.phase == Phase::Down {
            d.data_xy = table.map_or(&self.pan, |i| &self.offsets[i]).get();
            if let Some(i) = table {
                self.front = i;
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
            self.offsets[i].set(to);
        } else {
            self.pan_to(to);
        }
        tx.live_only();
    }

    fn raw(&self) -> &str {
        self.sheets[self.active.0].input(self.active.1)
    }

    fn begin(&mut self, place: Place, typed: Option<&str>, tx: &mut Tx) {
        if self.editing.is_none() {
            self.input = TextEdit::new(typed.unwrap_or_else(|| self.raw()).to_owned());
            self.input.set_caret(self.input.text.len());
        }
        self.editing = Some(place);
        tx.focus(place.key(), false);
        tx.instant();
    }

    fn write(&mut self, text: &str) {
        let (i, p) = self.active;
        self.sheets[i].enter(p, text);
        self.results.run(&self.sheets);
    }

    fn finish(&mut self, commit: bool, tx: &mut Tx) {
        if self.editing.take().is_none() {
            return;
        }
        if commit && self.raw() != self.input.text {
            self.write(&crate::edit::tidy(&self.input.text));
        }
        self.picking = None;
        tx.blur();
        tx.instant();
    }

    fn step(&mut self, (dx, dy): (i32, i32)) {
        let p = &mut self.active.1;
        p.col = p.col.saturating_add_signed(dx).min(COLS - 1);
        p.row = p.row.saturating_add_signed(dy).min(ROWS - 1);
    }

    fn key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.editing.is_some() || ev.mods.cmd || ev.mods.ctrl {
            return false;
        }
        match &ev.key {
            Key::Text(t) if !t.chars().any(char::is_control) => {
                self.begin(Place::Cell, Some(t), tx)
            }
            Key::Enter | Key::Function(2) => self.begin(Place::Cell, None, tx),
            Key::Backspace | Key::Delete => self.write(""),
            Key::Tab => self.step((if ev.mods.shift { -1 } else { 1 }, 0)),
            _ => match grid::arrow(&ev.key) {
                Some(delta) => self.step(delta),
                None => return false,
            },
        }
        true
    }

    fn edit_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let step = if ev.mods.shift { -1 } else { 1 };
        match ev.key {
            Key::Escape => self.finish(false, tx),
            Key::Enter | Key::Tab => {
                self.finish(true, tx);
                self.step(if ev.key == Key::Tab {
                    (step, 0)
                } else {
                    (0, step)
                });
            }
            _ => return false,
        }
        true
    }

    fn cell_drag(&mut self, i: usize, start: Pos, d: &mut Drag, tx: &mut Tx) {
        if d.phase == Phase::Down {
            let (a, b) = self.input.range();
            let before = self.input.text[..a].trim_end();
            if self.editing.is_some()
                && before.starts_with('=')
                && before.ends_with(|c: char| "=+-*/^&(,;<>".contains(c))
            {
                self.picking = Some((i, Rect::cell(start), a));
                self.input.set_selection(a, b);
            } else {
                self.finish(true, tx);
                self.active = (i, start);
                self.front = i;
                if d.clicks == 2 {
                    self.begin(Place::Cell, None, tx);
                }
                return;
            }
        }
        let (Some(place), Some((_, range, at))) = (self.editing, &mut self.picking) else {
            return;
        };
        // Rune reports coordinates local to the pressed cell, including both live offsets.
        let end = Pos::new(
            start
                .col
                .saturating_add_signed((d.x / view::CELL_W).floor() as i32)
                .min(COLS - 1),
            start
                .row
                .saturating_add_signed((d.y / view::CELL_H).floor() as i32)
                .min(ROWS - 1),
        );
        *range = Rect::new(start, end);
        let reference = if i == self.active.0 {
            range.to_string()
        } else {
            format!("{}::{range}", NAMES[i])
        };
        self.input.set_selection(*at, self.input.range().1);
        self.input.insert(&reference);
        tx.focus(place.key(), false);
        if d.phase == Phase::Up {
            self.picking = None;
        }
    }
}
