//! A disposable, in-memory Rune experiment. Table indices are stable
//! identities, independent of the tables' positions and drawing order.

mod calc;
mod layout;
mod names;
#[cfg(test)]
mod tests;
mod view;

use crate::edit::Place;
use crate::engine::{Cell, Pos, Rect, Sheet};
use crate::grid;
use rune::{AppSpec, Drag, Key, KeyEvent, Live, Phase, TextEdit, Titlebar, Tx};

const INITIAL_COLS: u32 = 4;
const INITIAL_ROWS: u32 = 6;

struct Table {
    name: String,
    sheet: Sheet,
    cols: u32,
    rows: u32,
    position: Live<[f32; 2]>,
}

impl Table {
    fn new(name: &str, sheet: Sheet) -> Self {
        Self {
            name: name.to_owned(),
            sheet,
            cols: INITIAL_COLS,
            rows: INITIAL_ROWS,
            position: Live::new([0.0; 2]),
        }
    }

    fn clamp(&self, p: Pos) -> Pos {
        Pos::new(p.col.min(self.cols - 1), p.row.min(self.rows - 1))
    }
}

pub(super) fn run() {
    build().run();
}

fn build() -> rune::App<Canvas> {
    rune::App::new(AppSpec {
        min_size: Some((740.0, 440.0)),
        families: ("system-ui", "ui-monospace"),
        on_key: Some(Canvas::key),
        ..AppSpec::new("Tables Canvas", (1120.0, 740.0), Canvas::new, view::view)
    })
    .titlebar(Titlebar::new(view::BAR))
}

fn sample(name: &str, rows: [[&str; INITIAL_COLS as usize]; INITIAL_ROWS as usize]) -> Table {
    let mut sheet = Sheet::default();
    for (r, row) in rows.into_iter().enumerate() {
        for (c, input) in row.into_iter().enumerate() {
            sheet.enter(Pos::new(c as u32, r as u32), input);
        }
    }
    // Keep the total row styled even when more rows are added below it.
    let last = INITIAL_ROWS - 1;
    sheet.restyle(
        Rect::new(Pos::new(0, last), Pos::new(INITIAL_COLS - 1, last)),
        |style| style.bold = true,
    );
    Table::new(name, sheet)
}

struct Canvas {
    tables: Vec<Table>,
    order: Vec<usize>,
    viewport: [f32; 2],
    resizing: Option<usize>,
    renaming: Option<usize>,
    title: TextEdit,
    results: calc::Results,
    pan: Live<[f32; 2]>,
    dots: rune::Pixels,
    dot_offset: Live<[f32; 2]>,
    active: (usize, Pos),
    editing: Option<Place>,
    input: TextEdit,
    // A reference being picked with the pointer, and where it starts in the editor.
    picking: Option<(usize, Rect, usize)>,
}

impl Canvas {
    fn new() -> Self {
        let tables = vec![
            sample(
                "Revenue",
                [
                    ["Channel", "Sales", "Costs", "Profit"],
                    ["Online", "$4800", "$1900", "=B2-C2"],
                    ["Retail", "$3200", "$1650", "=B3-C3"],
                    ["Wholesale", "$2400", "$1100", "=B4-C4"],
                    ["Events", "$1600", "$550", "=B5-C5"],
                    ["Total", "=SUM(B2:B5)", "=SUM(C2:C5)", "=B6-C6"],
                ],
            ),
            sample(
                "Summary",
                [
                    ["Metric", "Actual", "Target", "Difference"],
                    ["Revenue", "=SUM(Revenue::B2:B5)", "$11000", "=B2-C2"],
                    ["Costs", "=Revenue::C6", "$5500", "=B3-C3"],
                    ["Avg. sales", "=AVERAGE(Revenue::B2:B5)", "=C2/4", "=B4-C4"],
                    ["Peak sales", "=MAX(Revenue::B2:B5)", "$4500", "=B5-C5"],
                    ["Profit", "=B2-B3", "=C2-C3", "=B6-C6"],
                ],
            ),
        ];
        let mut results = calc::Results::default();
        results.run(&tables);
        Self {
            order: (0..tables.len()).collect(),
            tables,
            viewport: [0.0; 2],
            resizing: None,
            renaming: None,
            title: TextEdit::new(""),
            results,
            pan: Live::new([0.0; 2]),
            dots: view::dot_tile(),
            dot_offset: Live::new([0.0; 2]),
            active: (1, Pos::new(1, 1)),
            editing: None,
            input: TextEdit::new(""),
            picking: None,
        }
    }

    fn raise(&mut self, i: usize) {
        self.order.retain(|id| *id != i);
        self.order.push(i);
    }

    fn add_table(&mut self, tx: &mut Tx) {
        self.end_rename(true);
        self.finish(true, tx);
        if self.free_columns() < INITIAL_COLS {
            return;
        }
        let name = (1..)
            .map(|n| format!("Table{n}"))
            .find(|name| !self.tables.iter().any(|t| names::same(&t.name, name)))
            .unwrap();
        let table = Table::new(&name, Sheet::default());
        self.place_new(&table);
        let i = self.tables.len();
        self.tables.push(table);
        self.order.push(i);
        self.active = (i, Pos::new(0, 0));
        self.results.run(&self.tables);
        tx.instant();
    }

    fn begin_rename(&mut self, i: usize, tx: &mut Tx) {
        self.end_rename(true);
        self.finish(true, tx);
        self.raise(i);
        self.renaming = Some(i);
        self.title = TextEdit::new(self.tables[i].name.clone());
        self.title.set_selection(0, self.title.text.len());
        tx.focus("table-name", false);
        tx.instant();
    }

    fn name_error(&self) -> Option<&'static str> {
        let i = self.renaming?;
        let name = self.title.text.trim();
        if name.is_empty() {
            Some("Enter a table name.")
        } else if self
            .tables
            .iter()
            .enumerate()
            .any(|(j, t)| j != i && names::same(&t.name, name))
        {
            Some("That name is already in use. Choose another name.")
        } else {
            None
        }
    }

    fn end_rename(&mut self, commit: bool) {
        let Some(i) = self.renaming else { return };
        let valid = self.name_error().is_none();
        self.renaming = None;
        let new = self.title.text.trim();
        if !commit || !valid || self.tables[i].name == new {
            return;
        }
        // Rewrite only qualified references, including references in the renamed table.
        let old = std::mem::replace(&mut self.tables[i].name, new.to_owned());
        for table in &mut self.tables {
            let edits: Vec<_> = table
                .sheet
                .cells()
                .iter()
                .filter(|(_, cell)| cell.is_formula())
                .filter_map(|(&p, cell)| {
                    let input = names::renamed(&cell.input, &old, new);
                    (input != *cell.input).then_some((p, input))
                })
                .collect();
            for (p, input) in edits {
                table.sheet.enter(p, &input);
            }
        }
        self.results.run(&self.tables);
    }

    fn rename_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        match ev.key {
            Key::Escape => self.end_rename(false),
            Key::Enter | Key::Tab => {
                if self.name_error().is_some() {
                    self.title.set_selection(0, self.title.text.len());
                    return true;
                }
                self.end_rename(true);
            }
            _ => return false,
        }
        tx.blur();
        tx.instant();
        true
    }

    fn raw(&self) -> &str {
        self.tables[self.active.0].sheet.input(self.active.1)
    }

    fn begin(&mut self, place: Place, typed: Option<&str>, tx: &mut Tx) {
        self.end_rename(true);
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
        if text.is_empty() {
            // Remove any inferred style too, so the cleared cell can be resized away.
            self.tables[i].sheet.put(p, Cell::default());
        } else {
            self.tables[i].sheet.enter(p, text);
        }
        self.results.run(&self.tables);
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
        let (i, p) = self.active;
        self.active.1 = self.tables[i].clamp(Pos::new(
            p.col.saturating_add_signed(dx),
            p.row.saturating_add_signed(dy),
        ));
    }

    fn key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.renaming.is_some()
            || self.editing.is_some()
            || self.resizing.is_some()
            || ev.mods.cmd
            || ev.mods.ctrl
        {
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
            self.end_rename(true);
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
                self.raise(i);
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
        let end = self.tables[i].clamp(Pos::new(
            start
                .col
                .saturating_add_signed((d.x / view::CELL_W).floor() as i32),
            start
                .row
                .saturating_add_signed((d.y / view::CELL_H).floor() as i32),
        ));
        *range = Rect::new(start, end);
        let reference = if i == self.active.0 {
            range.to_string()
        } else {
            format!("{}{range}", names::qualifier(&self.tables[i].name))
        };
        self.input.set_selection(*at, self.input.range().1);
        self.input.insert(&reference);
        tx.focus(place.key(), false);
        if d.phase == Phase::Up {
            self.picking = None;
        }
    }
}
