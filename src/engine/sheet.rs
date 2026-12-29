//! A sheet's contents, and the edits people make to them.
//!
//! `Sheet` is cheap to clone: an edit copies only its small shared cell block, so
//! undo keeps sheets instead of inverse operations.

use std::cell::{Cell as StdCell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use serde::{Deserialize, Serialize};

use super::cells::Cells;
use super::date;
use super::eval::{Arg, Computed, Env, Grid, Values};
use super::parse::{self, Expr};
use super::reference_ranges::Trace;
use super::refs::{MAX_COLS, MAX_ROWS, Pos, Rect, Splice};
use super::tailwind::{HUES, STEPS};
use super::value::{self, ErrorKind, Format, Value};

#[path = "cycles.rs"]
mod cycles;
#[path = "incremental.rs"]
mod incremental;
pub(crate) use incremental::targets as implicit_targets;
#[path = "spill.rs"]
mod spill;

/// A cell's colour, saved by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Tint {
    // Palette entries rather than fixed colours, so a table reads well in light and dark.
    Gray,
    Red,
    Orange,
    Yellow,
    Green,
    Teal,
    Blue,
    Purple,
    Pink,
    // Fixed colours, the same in light and dark.
    Black,
    White,
    /// A Tailwind colour, by its place in [`HUES`] and [`STEPS`].
    Shade {
        hue: u8,
        step: u8,
    },
}

impl Tint {
    /// The ones that suit both light and dark.
    pub const ALL: [Self; 9] = [
        Self::Gray,
        Self::Red,
        Self::Orange,
        Self::Yellow,
        Self::Green,
        Self::Teal,
        Self::Blue,
        Self::Purple,
        Self::Pink,
    ];

    /// Every Tailwind shade, one step at a time across the hues.
    pub fn shades() -> impl Iterator<Item = Self> {
        (0..STEPS.len() as u8)
            .flat_map(|step| (0..HUES.len() as u8).map(move |hue| Self::Shade { hue, step }))
    }

    pub fn name(self) -> String {
        match self {
            Self::Shade { hue, step } => {
                format!("{} {}", HUES[hue as usize].0, STEPS[step as usize])
            }
            named => format!("{named:?}"),
        }
    }

    /// The sRGB of a colour that is the same in light and dark.
    pub fn fixed(self) -> Option<u32> {
        match self {
            Self::Black => Some(0x00_0000),
            Self::White => Some(0xFF_FFFF),
            Self::Shade { hue, step } => Some(HUES[hue as usize].1[step as usize]),
            _ => None,
        }
    }
}

impl From<Tint> for String {
    fn from(t: Tint) -> Self {
        t.name()
    }
}

impl TryFrom<String> for Tint {
    type Error = String;

    /// Reads a name, or a Tailwind class's ending such as `sky-400`.
    fn try_from(s: String) -> Result<Self, String> {
        let place = |i: Option<usize>| i.map(|i| i as u8);
        let found = if let Some((hue, step)) = s.split_once([' ', '-']) {
            let hue = place(HUES.iter().position(|h| h.0.eq_ignore_ascii_case(hue)));
            let step = place(STEPS.iter().position(|n| step.parse() == Ok(*n)));
            hue.zip(step).map(|(hue, step)| Self::Shade { hue, step })
        } else {
            (Self::ALL.into_iter().chain([Self::Black, Self::White]))
                .find(|t| t.name().eq_ignore_ascii_case(&s))
        };
        found.ok_or_else(|| format!("{s:?} isn’t a color. Use one like Green or Sky 400."))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VAlign {
    Top,
    Middle,
    Bottom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    #[serde(skip_serializing_if = "is_default")]
    pub bold: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub italic: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub underline: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub strike: bool,
    /// In points, unless it is the usual one.
    #[serde(skip_serializing_if = "is_default")]
    pub size: Option<u8>,
    #[serde(skip_serializing_if = "is_default")]
    pub align: Option<HAlign>,
    #[serde(skip_serializing_if = "is_default")]
    pub color: Option<Tint>,
    #[serde(skip_serializing_if = "is_default")]
    pub fill: Option<Tint>,
    #[serde(skip_serializing_if = "is_default")]
    pub format: Format,
    #[serde(skip_serializing_if = "is_default")]
    pub decimals: Option<u8>,
    #[serde(skip_serializing_if = "is_default")]
    pub wrap: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub valign: Option<VAlign>,
    #[serde(skip_serializing_if = "is_default")]
    pub control: Option<super::NumericControl>,
    #[serde(skip_serializing_if = "is_default")]
    pub borders: [Option<super::borders::Border>; 4],
}

/// The size of text without one of its own.
pub const TEXT_SIZE: u8 = 13;

impl Style {
    pub fn points(&self) -> u8 {
        self.size.unwrap_or(TEXT_SIZE).clamp(6, 96)
    }
}

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub input: Rc<str>,
    pub style: Style,
    pub note: Option<Rc<str>>,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            input: "".into(),
            style: Style::default(),
            note: None,
        }
    }
}

impl Cell {
    fn is_blank(&self) -> bool {
        self.input.is_empty() && self.style == Style::default() && self.note.is_none()
    }

    pub fn is_formula(&self) -> bool {
        self.style.format != Format::Text && self.input.len() > 1 && self.input.starts_with('=')
    }
}

pub const DEFAULT_COL_WIDTH: f32 = 104.0;

pub(crate) fn column_width(width: f32) -> f32 {
    width.clamp(32.0, 800.0).round()
}

const START_COLS: u32 = 26;
const START_ROWS: u32 = 200;

#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    cells: Rc<Cells>,
    widths: Rc<BTreeMap<u32, f32>>,
    /// The first row stays in view while the rest scrolls, and sorting leaves it alone.
    pub header: bool,
    pub bands: Option<Tint>,
    cols: u32,
    rows: u32,
    used_rows: u32,
}

impl Default for Sheet {
    fn default() -> Self {
        Self {
            cells: Rc::default(),
            widths: Rc::default(),
            header: false,
            bands: None,
            cols: START_COLS,
            rows: START_ROWS,
            used_rows: 0,
        }
    }
}

impl Sheet {
    pub fn cols(&self) -> u32 {
        self.cols
    }

    pub fn rows(&self) -> u32 {
        self.rows
    }

    pub fn cells(&self) -> &Cells {
        &self.cells
    }

    pub fn cell(&self, p: Pos) -> Option<&Cell> {
        self.cells.get(&p)
    }

    pub fn input(&self, p: Pos) -> &str {
        self.cells.get(&p).map_or("", |c| &c.input)
    }

    pub fn style(&self, p: Pos) -> Style {
        self.cells.get(&p).map_or_else(Style::default, |c| c.style)
    }

    /// Whether two sheets hold the same thing. An untouched copy answers without a comparison.
    /// Their size is left out: it only makes room for typing.
    pub fn same(&self, other: &Self) -> bool {
        (Rc::ptr_eq(&self.cells, &other.cells) || self.cells == other.cells)
            && (Rc::ptr_eq(&self.widths, &other.widths) || self.widths == other.widths)
            && self.header == other.header
            && self.bands == other.bands
    }

    pub(crate) fn changed_cells(&self, other: &Self) -> Vec<Pos> {
        if Rc::ptr_eq(&self.cells, &other.cells) {
            return vec![];
        }
        self.cells.changed(&other.cells)
    }

    pub fn width(&self, col: u32) -> f32 {
        self.widths.get(&col).copied().unwrap_or(DEFAULT_COL_WIDTH)
    }

    pub fn widths(&self) -> &BTreeMap<u32, f32> {
        &self.widths
    }

    pub fn set_width(&mut self, col: u32, width: f32) {
        Rc::make_mut(&mut self.widths).insert(col, column_width(width));
    }

    /// As if nobody had given the column a width.
    pub fn reset_width(&mut self, col: u32) {
        Rc::make_mut(&mut self.widths).remove(&col);
    }

    /// One past the last column and row that hold anything.
    pub fn used(&self) -> (u32, u32) {
        let cols = self.cells.last_key_value().map_or(0, |(p, _)| p.col + 1);
        (cols, self.used_rows)
    }

    // Positions are column-major. Only the last key of each occupied column can win.
    fn refresh_used_rows(&mut self) {
        let mut last = self.cells.last_key_value();
        self.used_rows = 0;
        while let Some((p, _)) = last {
            self.used_rows = self.used_rows.max(p.row + 1);
            last = self.cells.range(..Pos::new(p.col, 0)).next_back();
        }
    }

    /// Room to keep going past the last thing entered.
    fn grow(&mut self) {
        let (cols, rows) = self.used();
        self.cols = self.cols.max(cols + 4).min(MAX_COLS);
        self.rows = self.rows.max(rows + 50).min(MAX_ROWS);
    }

    pub fn put(&mut self, p: Pos, cell: Cell) {
        if p.col >= MAX_COLS || p.row >= MAX_ROWS {
            return;
        }
        let cells = Rc::make_mut(&mut self.cells);
        if cell.is_blank() {
            if cells.remove(&p).is_some() && self.used_rows == p.row + 1 {
                self.refresh_used_rows();
            }
        } else {
            cells.insert(p, cell);
            self.used_rows = self.used_rows.max(p.row + 1);
        }
        if p.col + 1 >= self.cols || p.row + 1 >= self.rows {
            self.grow();
        }
    }

    /// Enters text as if typed: `$5` and `10%` also set how the cell shows its number.
    pub fn enter(&mut self, p: Pos, input: &str) {
        let mut cell = self.cells.get(&p).cloned().unwrap_or_default();
        let mut input = input.to_string();
        // What someone types never changes what there is to click.
        let clicked = matches!(
            cell.style.format,
            Format::Menu(_) | Format::Checkbox | Format::Rating
        );
        // Typing one of its choices is choosing it.
        if let Format::Menu(own) = cell.style.format
            && own.text().split('\n').any(|choice| choice == input)
        {
            input = value::as_shown(&input);
        }
        if cell.style.format != Format::Text && !clicked && !input.starts_with('=') {
            let (value, format) = match value::mixed_fraction(&input) {
                Some((n, format)) => {
                    input = n.to_string();
                    (Value::num(n), format)
                }
                None => value::parse_literal(&input),
            };
            if cell.style.format.kind() == Format::Percent
                && format == Format::Auto
                && matches!(value, Value::Num(_))
            {
                input.push('%');
            }
            if cell.style.format == Format::Auto
                || (cell.style.format.is_general() && format != Format::Auto)
                || (format.kind() == Format::Date && !fits(cell.style.format, format))
            {
                cell.style.format = format;
            }
            // Euros typed over dollars stay euros. $5 in a cell for CA$ stays Canadian.
            let (typed, held) = (format.currency(), cell.style.format.currency());
            if !held.is_empty() && !held.contains(&typed) {
                cell.style.format = format;
                cell.style.decimals = None;
            }
        }
        cell.input = input.into();
        self.put(p, cell);
    }

    pub fn clear(&mut self, r: Rect) {
        for p in self.filled(r) {
            let mut cell = self.cells[&p].clone();
            cell.input = "".into();
            self.put(p, cell);
        }
    }

    /// What someone wrote about a cell.
    pub fn note(&self, p: Pos) -> Option<&str> {
        self.cells.get(&p)?.note.as_deref()
    }

    /// Writes or, without text, takes away the note of a cell.
    pub fn set_note(&mut self, p: Pos, note: Option<&str>) {
        let mut cell = self.cells.get(&p).cloned().unwrap_or_default();
        cell.note = note.filter(|note| !note.is_empty()).map(Into::into);
        self.put(p, cell);
    }

    /// The cells in a rect that have a note.
    pub fn noted(&self, r: Rect) -> Vec<Pos> {
        let noted = self
            .cells
            .iter()
            .filter(|(p, cell)| r.contains(**p) && cell.note.is_some());
        noted.map(|(p, _)| *p).collect()
    }

    /// Positions in a rect that hold a cell.
    pub fn filled(&self, r: Rect) -> Vec<Pos> {
        (r.min.col..=r.max.col)
            .flat_map(|c| {
                self.cells
                    .range(Pos::new(c, r.min.row)..=Pos::new(c, r.max.row))
                    .map(|(p, _)| *p)
            })
            .collect()
    }

    /// Column-major storage lets a jump cross a gap without visiting its empty rows.
    pub fn jump_row(&self, at: Pos, down: bool) -> Pos {
        let edge = Pos::new(at.col, if down { self.rows - 1 } else { 0 });
        if at == edge {
            return at;
        }
        let (lo, hi) = if down {
            (Pos::new(at.col, at.row + 1), edge)
        } else {
            (edge, Pos::new(at.col, at.row - 1))
        };
        let mut cells = self
            .cells
            .range(lo..=hi)
            .filter(|(_, c)| !c.input.is_empty());
        let mut next = || {
            let item = if down {
                cells.next()
            } else {
                cells.next_back()
            };
            item.map(|(&p, _)| p)
        };
        let Some(mut p) = next() else { return edge };
        if self.input(at).is_empty() || p.row.abs_diff(at.row) != 1 {
            return p;
        }
        while let Some(q) = next() {
            if q.row.abs_diff(p.row) != 1 {
                break;
            }
            p = q;
        }
        p
    }

    /// Changes the style of every cell in a rect. A rect running to the sheet's edge stops at the
    /// part in use, so colouring a column doesn't create a cell in every row.
    pub fn restyle(&mut self, r: Rect, f: impl Fn(&mut Style)) {
        for p in self.trim(r).iter() {
            let mut cell = self.cells.get(&p).cloned().unwrap_or_default();
            f(&mut cell.style);
            self.put(p, cell);
        }
    }

    /// Whole-column and whole-row selections cut to the part in use.
    pub fn trim(&self, r: Rect) -> Rect {
        let (cols, rows) = self.used();
        let mut r = r;
        if r.min.row == 0 && r.max.row + 1 >= self.rows {
            r.max.row = rows.max(1) - 1;
        }
        if r.min.col == 0 && r.max.col + 1 >= self.cols {
            r.max.col = cols.max(1) - 1;
        }
        r
    }

    /// Inserts or deletes whole rows or columns, and every formula follows the cells it named.
    pub fn splice(&mut self, edit: Splice) {
        self.splice_all(&[edit]);
    }

    /// Makes several edits, one after the other, but goes through the formulas only once.
    pub fn splice_all(&mut self, edits: &[Splice]) {
        let old = std::mem::take(Rc::make_mut(&mut self.cells));
        let cells = old
            .into_iter()
            .filter_map(|(p, mut c)| {
                let p = edits.iter().try_fold(p, |p, edit| edit.moved_pos(p))?;
                if c.is_formula() {
                    c.input = parse::splice_input(&c.input, edits).into();
                }
                (p.col < MAX_COLS && p.row < MAX_ROWS).then_some((p, c))
            })
            .collect();
        self.cells = Rc::new(cells);
        self.refresh_used_rows();
        for edit in edits {
            if edit.cols {
                self.widths = Rc::new(
                    self.widths
                        .iter()
                        .filter_map(|(c, w)| Some((edit.moved(*c)?, *w)))
                        .collect(),
                );
            }
            let resize = |n: u32, min: u32, max: u32| {
                (i64::from(n) + edit.count).clamp(i64::from(min), i64::from(max)) as u32
            };
            if edit.cols {
                self.cols = resize(self.cols, START_COLS, MAX_COLS);
            } else {
                self.rows = resize(self.rows, START_ROWS, MAX_ROWS);
            }
        }
        self.grow();
    }

    pub fn reorder(&mut self, cols: bool, to: impl Fn(u32) -> u32) {
        let cells = self.cells.iter().map(|(&p, cell)| {
            let mut p = p;
            let axis = if cols { &mut p.col } else { &mut p.row };
            *axis = to(*axis);
            (p, cell.clone())
        });
        self.cells = Rc::new(cells.collect());
        if cols {
            let widths = self.widths.iter().map(|(&col, &width)| (to(col), width));
            self.widths = Rc::new(widths.collect());
        }
        self.refresh_used_rows();
        self.grow();
    }
    pub fn closing_row(
        &self,
        area: Rect,
        expression: impl Fn(&str) -> Option<Expr>,
    ) -> Option<u32> {
        super::closing::row(self, area, expression)
    }

    pub(crate) fn closing_total(&self, at: Pos, expression: impl Fn(&str) -> Option<Expr>) -> bool {
        self.cell(at).is_some_and(|cell| cell.is_formula())
            && expression(self.input(at)).is_some_and(|expr| super::closing::above(&expr, at))
    }

    fn own_closing_row(&self) -> Option<u32> {
        let (cols, rows) = self.used();
        let area = Rect::new(
            Pos::new(0, 0),
            Pos::new(cols.saturating_sub(1), rows.saturating_sub(1)),
        );
        self.closing_row(area, |input| parse::parse(input.strip_prefix('=')?).ok())
    }

    /// The part of a selection a sort reorders: its filled rows, without the header or a total
    /// that closes them.
    pub fn sort_within(&self, r: Rect) -> Option<Rect> {
        self.sort_without(r, self.own_closing_row())
    }

    pub fn sort_without(&self, r: Rect, total: Option<u32>) -> Option<Rect> {
        let mut r = self.trim(r);
        if self.header && r.min.row == 0 {
            r.min.row = 1;
        }
        if r.min.row >= r.max.row {
            return None;
        }
        let filled = |row: &u32| {
            (r.min.col..=r.max.col).any(|col| !self.input(Pos::new(col, *row)).trim().is_empty())
        };
        r.max.row = (r.min.row..=r.max.row).rev().find(filled)?;
        if total == Some(r.max.row) {
            r.max.row -= 1;
        }
        (r.max.row > r.min.row).then_some(r)
    }

    /// The rows a sort by `at`'s column would reorder: the run of filled cells around it, leaving
    /// out the header and any total beneath.
    pub fn sort_region(&self, at: Pos) -> Option<Rect> {
        self.region_without(at, self.own_closing_row())
    }

    pub fn region_without(&self, at: Pos, total: Option<u32>) -> Option<Rect> {
        let first = u32::from(self.header);
        let sortable = |row: u32| {
            let p = Pos::new(at.col, row);
            !self.input(p).is_empty() && total != Some(row)
        };
        if at.row < first || !sortable(at.row) {
            return None;
        }
        let mut lo = at.row;
        while lo > first && sortable(lo - 1) {
            lo -= 1;
        }
        let mut hi = at.row;
        while sortable(hi + 1) {
            hi += 1;
        }
        let cols = self.used().0;
        (hi > lo).then(|| Rect::new(Pos::new(0, lo), Pos::new(cols - 1, hi)))
    }

    /// Reorders the rows of `region` by one column. Empty cells always sort last.
    pub fn sort(&mut self, region: Rect, col: u32, descending: bool, values: &Values) {
        let key = |row: u32| {
            values
                .get(&Pos::new(col, row))
                .map_or(Value::Empty, |c| c.value.clone())
        };
        let mut order: Vec<(u32, Value)> = (region.min.row..=region.max.row)
            .map(|r| (r, key(r)))
            .collect();
        order.sort_by(|(_, a), (_, b)| {
            let empty = |v: &Value| *v == Value::Empty;
            empty(a).cmp(&empty(b)).then_with(|| {
                if descending {
                    b.compare(a)
                } else {
                    a.compare(b)
                }
            })
        });
        let rows: BTreeMap<_, _> = order
            .iter()
            .enumerate()
            .map(|(i, (from, _))| (*from, region.min.row + i as u32))
            .collect();
        let Some(changes) = self.rewritten_formulas(|input| parse::reordered(input, region, &rows))
        else {
            return;
        };
        let old = self.cells.clone();
        let mut next = self.clone();
        for (i, (from, _)) in order.iter().enumerate() {
            let to = region.min.row + i as u32;
            for col in region.min.col..=region.max.col {
                let mut cell = old.get(&Pos::new(col, *from)).cloned().unwrap_or_default();
                if let Some(input) = changes.get(&Pos::new(col, *from)) {
                    cell.input = input.clone().into();
                }
                next.put(Pos::new(col, to), cell);
            }
        }
        for (at, input) in changes.into_iter().filter(|(at, _)| !region.contains(*at)) {
            let mut cell = old.get(&at).cloned().unwrap_or_default();
            cell.input = input.into();
            next.put(at, cell);
        }
        if self.own_closing_row() == next.own_closing_row() {
            *self = next;
        }
    }

    pub fn rewritten_formulas(
        &self,
        rewrite: impl Fn(&str) -> Option<String>,
    ) -> Option<HashMap<Pos, String>> {
        let mut changes = HashMap::new();
        for (at, cell) in self.cells.iter().filter(|(_, cell)| cell.is_formula()) {
            let input = rewrite(&cell.input)?;
            if input.as_str() != cell.input.as_ref() {
                changes.insert(*at, input);
            }
        }
        Some(changes)
    }

    /// Extends `src` over `dst` (which contains it) as dragging the fill handle does: formulas
    /// shift, sequences continue, and anything else repeats.
    pub fn fill(&mut self, src: Rect, dst: Rect) {
        self.fill_with(src, dst, true, |_| false, parse::shift_input);
    }

    /// [`Self::fill`] with sequences only if asked for, and with the caller's way to shift a
    /// formula. Cells to `skip` are part of others: they get nothing and are no step on the way.
    pub fn fill_with(
        &mut self,
        src: Rect,
        dst: Rect,
        series: bool,
        skip: impl Fn(Pos) -> bool,
        shift: impl Fn(&str, i64, i64) -> String,
    ) {
        let border_order = super::borders::next_order(self);
        let border_first = super::borders::first_order(src.iter().map(|at| self.style(at)));
        let vertical = dst.min.col == src.min.col && dst.max.col == src.max.col;
        let lanes = if vertical {
            src.min.col..=src.max.col
        } else {
            src.min.row..=src.max.row
        };
        for lane in lanes {
            let at = |i: u32| {
                if vertical {
                    Pos::new(lane, i)
                } else {
                    Pos::new(i, lane)
                }
            };
            let span = |r: Rect| {
                if vertical {
                    (r.min.row, r.max.row)
                } else {
                    (r.min.col, r.max.col)
                }
            };
            let ((s0, s1), (d0, d1)) = (span(src), span(dst));
            let steps = (s0.min(d0)..=s1.max(d1)).filter(|i| !skip(at(*i)));
            let steps: Vec<u32> = steps.collect();
            let own = steps.iter().copied().filter(|i| (s0..=s1).contains(i));
            let (own, cells): (Vec<_>, Vec<_>) = own
                .map(|i| (i, self.cells.get(&at(i)).cloned().unwrap_or_default()))
                .unzip();
            let Some(first) = own.first().and_then(|i| steps.binary_search(i).ok()) else {
                continue;
            };
            let series = series.then(|| Series::detect(&cells)).flatten();
            let new = |i: &u32| (d0..=d1).contains(i) && !(s0..=s1).contains(i);
            for (step, &i) in steps.iter().enumerate().filter(|(_, i)| new(i)) {
                let offset = step as i64 - first as i64;
                let from = offset.rem_euclid(own.len() as i64) as usize;
                let mut cell = cells[from].clone();
                super::borders::stamp(&mut cell.style, border_order, border_first);
                // A note is about its own cell.
                cell.note = self.cells.get(&at(i)).and_then(|cell| cell.note.clone());
                if cell.is_formula() {
                    let d = i64::from(i) - i64::from(own[from]);
                    let (dc, dr) = if vertical { (0, d) } else { (d, 0) };
                    cell.input = shift(&cell.input, dc, dr).into();
                } else if let Some(s) = &series {
                    let format = match cell.style.format {
                        Format::Auto => value::parse_literal(&cell.input).1,
                        held => held,
                    };
                    cell.input = s.at(offset, format).into();
                    // Text from before times could be typed has no format that says it is one.
                    if matches!(format, Format::Custom(_)) {
                        cell.style.format = format;
                    }
                }
                self.put(at(i), cell);
            }
        }
    }
}

/// A run the fill handle can continue.
enum Series {
    Numbers {
        start: f64,
        step: f64,
    },
    /// `Week 1`, `Week 2`, …
    Numbered {
        prefix: String,
        start: i64,
        step: i64,
    },
    /// Month and weekday names, in the list and at the length typed.
    Names {
        list: &'static [&'static str],
        short: bool,
        start: i64,
        step: i64,
    },
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

/// Whether a format shows a time and no day.
fn hours_only(format: Format) -> bool {
    matches!(format, Format::Custom(own) if own.kind() == Format::Date && date::hours_only(own.text()))
}

/// Whether a date or time someone types can keep the format its cell has.
pub(crate) fn fits(held: Format, typed: Format) -> bool {
    held.kind() == Format::Date && hours_only(held) == hours_only(typed)
}

impl Series {
    fn detect(cells: &[Cell]) -> Option<Self> {
        if cells
            .iter()
            .any(|c| c.is_formula() || c.style.format == Format::Text)
        {
            return None;
        }
        let literals: Vec<(Value, Format)> = cells
            .iter()
            .map(|c| value::parse_literal(&c.input))
            .collect();
        let nums: Vec<f64> = literals
            .iter()
            .filter_map(|(v, _)| {
                if let Value::Num(n) = v {
                    Some(*n)
                } else {
                    None
                }
            })
            .collect();
        if nums.len() == cells.len() {
            let start = nums[0];
            return match nums.len() {
                // One number repeats, one date counts on, and one time goes on by the hour.
                1 => [literals[0].1, cells[0].style.format]
                    .into_iter()
                    .find(|format| format.kind() == Format::Date)
                    .map(|format| Self::Numbers {
                        start,
                        step: if hours_only(format) { 1.0 / 24.0 } else { 1.0 },
                    }),
                _ => {
                    let step = nums[1] - nums[0];
                    let even = nums
                        .windows(2)
                        .all(|w| (w[1] - w[0] - step).abs() < 1e-9 * step.abs().max(1.0));
                    even.then_some(Self::Numbers { start, step })
                }
            };
        }
        let step_of = |ns: &[i64]| match ns {
            [_] => Some(1),
            [a, b, ..] if ns.windows(2).all(|w| w[1] - w[0] == b - a) => Some(b - a),
            _ => None,
        };
        for list in [&MONTHS[..], &WEEKDAYS[..]] {
            for short in [false, true] {
                let find = |c: &Cell| {
                    let i = list.iter().position(|n| {
                        c.input
                            .eq_ignore_ascii_case(if short { &n[..3] } else { n })
                    })?;
                    Some(i as i64)
                };
                if let Some(ns) = cells.iter().map(find).collect::<Option<Vec<_>>>()
                    && let Some(step) = step_of(&ns)
                {
                    return Some(Self::Names {
                        list,
                        short,
                        start: ns[0],
                        step,
                    });
                }
            }
        }
        let split = |c: &Cell| {
            let digits = c.input.bytes().rev().take_while(u8::is_ascii_digit).count();
            let (prefix, n) = c.input.split_at(c.input.len() - digits);
            (!prefix.is_empty() && (1..=9).contains(&digits))
                .then(|| Some((prefix.to_string(), n.parse().ok()?)))?
        };
        let parts: Vec<(String, i64)> = cells.iter().map(split).collect::<Option<_>>()?;
        let ns: Vec<i64> = parts.iter().map(|p| p.1).collect();
        let prefix = parts[0].0.clone();
        parts.iter().all(|p| p.0 == prefix).then_some(())?;
        Some(Self::Numbered {
            prefix,
            start: ns[0],
            step: step_of(&ns)?,
        })
    }

    fn at(&self, i: i64, format: Format) -> String {
        match self {
            Self::Numbers { start, step } => {
                let n = start + step * i as f64;
                let input = value::general(n, 15);
                match format {
                    // As it is typed, if nothing gets lost that way.
                    _ if format.kind() == Format::Date => {
                        let text = value::editable(&input, format);
                        match value::parse_literal(&text).0 {
                            Value::Num(back) if (back - n).abs() < 1e-9 => text.into_owned(),
                            _ => input,
                        }
                    }
                    Format::Percent => format!("{}%", value::general(n * 100.0, 12)),
                    _ => value::general(n, 12),
                }
            }
            Self::Numbered {
                prefix,
                start,
                step,
            } => format!("{prefix}{}", (start + step * i).max(0)),
            Self::Names {
                list,
                short,
                start,
                step,
            } => {
                let name = list[(start + step * i).rem_euclid(list.len() as i64) as usize];
                if *short {
                    name[..3].into()
                } else {
                    name.into()
                }
            }
        }
    }
}

/// Computes a sheet's values, keeping parsed formulas between runs.
#[derive(Default)]
pub struct Calc {
    values: Values,
    links: BTreeMap<Pos, Rc<str>>,
    last_summary: StdCell<Option<(Rect, Summary)>>,
    parsed: Parsed,
    seed: StdCell<u64>,
    /// The seed and the moment of the last run.
    began: (u64, f64),
    /// Where the tables begin that share this sheet.
    pub(crate) bands: Vec<u32>,
    pub(crate) pivots: Vec<super::pivot::Pivot>,
    pub(crate) references: super::indirection::References,
    formulas: BTreeMap<Pos, Rc<Formula>>,
    dependencies: incremental::Dependencies,
    fills: spill::Fills,
    /// Whether some formula could fill other cells. Then what a formula reads is found out while
    /// it is calculated.
    spilling: bool,
    /// How many could, and how many read whole columns or rows, which end with the occupied area.
    kinds: [usize; 2],
    occupied: (u32, u32),
    #[cfg(test)]
    pub(crate) evaluated: usize,
}

pub(crate) struct Formula {
    pub(super) expr: Expr,
    reads: Option<Vec<Rect>>,
    watches: Vec<Rect>,
    volatile: bool,
    /// Whether it could fill other cells, and whether it reads whole columns or rows.
    kinds: [bool; 2],
}

/// Formulas by what is typed.
pub(crate) type Parsed = HashMap<Rc<str>, Rc<Formula>>;

/// Makes numbers that follow each other have nothing in common.
fn scattered(n: u64) -> u64 {
    let n = n.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let n = (n ^ (n >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let n = (n ^ (n >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    n ^ (n >> 31)
}

impl Formula {
    fn new(input: &str, bands: &[Rect]) -> Self {
        let expr = parse::parse(&input[1..]).unwrap_or_else(Expr::Err);
        let mut reads = Vec::new();
        expr.each_ref(&mut |r| reads.push(r.rect()));
        let mut targets = Vec::new();
        let unknown = incremental::targets(&expr, &BTreeMap::new(), &mut targets);
        for mut target in targets {
            if let Some(band) = bands.iter().find(|band| band.contains(target.min)) {
                target.max.col = target.max.col.min(band.max.col);
                target.max.row = target.max.row.min(band.max.row);
            }
            reads.push(target);
        }
        let tokens = parse::tokenize(input).0;
        let mut watches: Vec<_> = tokens
            .iter()
            .filter_map(|t| match t.tok {
                parse::Tok::Ref(r) => Some(r.rect()),
                _ => None,
            })
            .collect();
        watches.extend(reads.iter().copied());
        let dynamic = unknown || super::reference_ranges::dynamic(&expr);
        let reads = (!dynamic).then_some(reads);
        // Subtotals depend on which rows are hidden, too.
        let volatile = dynamic || tokens.array_windows().any(|[a, b]| {
            matches!(&a.tok, parse::Tok::Name(n) if matches!(&**n, "RAND" | "RANDBETWEEN" | "NOW"
                | "TODAY" | "SUBTOTAL" | "AGGREGATE"))
                && b.tok == parse::Tok::Open
        });
        let whole = |r: &Rect| r.rows() >= MAX_ROWS || r.cols() >= MAX_COLS;
        Self {
            kinds: [spill::possible(&expr), watches.iter().any(whole)],
            expr,
            reads,
            watches,
            volatile,
        }
    }
}

impl Calc {
    pub(crate) fn tables(&mut self, bands: &[Rect]) {
        self.bands = bands.iter().map(|band| band.min.col).collect();
        self.references.bands = bands.to_vec();
        self.parsed.clear();
    }

    pub fn values(&self) -> &Values {
        &self.values
    }

    pub(crate) fn link(&self, p: Pos) -> Option<&str> {
        self.links.get(&p).map(|url| &**url)
    }

    fn forget(&mut self, p: Pos) {
        self.values.remove(&p);
        self.links.remove(&p);
        self.references.addresses.remove(&p);
    }

    pub fn value(&self, p: Pos) -> Value {
        self.values
            .get(&p)
            .map_or(Value::Empty, |c| c.value.clone())
    }

    /// Recomputes everything. `now` is the local date and time as a serial.
    ///
    /// Formulas run after the ones they read, off an explicit stack: a column of ten thousand
    /// running totals is ten thousand deep, more than a browser's call stack holds.
    pub fn run(&mut self, sheet: &Sheet, now: f64) {
        self.seed.set(
            self.seed
                .get()
                .wrapping_add(now.to_bits())
                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                | 1,
        );
        self.again(sheet, (self.seed.get(), now));
    }

    /// Classic may contain financial DURATION formulas from old imports.
    pub(crate) fn run_classic(&mut self, sheet: &Sheet, now: f64) {
        self.references.inputs.clear();
        let mut changes = Vec::new();
        for (at, cell) in sheet.cells().iter().filter(|(_, c)| c.is_formula()) {
            if !super::functions::local_duration(&cell.input) {
                continue;
            }
            let mut input = cell.input.to_string();
            let (tokens, _) = parse::tokenize(&input);
            for (i, token) in tokens.iter().enumerate().rev() {
                if matches!(&token.tok, parse::Tok::Name(n) if super::functions::duration_name(n))
                    && tokens.get(i + 1).is_some_and(|t| t.tok == parse::Tok::Open)
                {
                    input.replace_range(token.span.clone(), "_UNSUPPORTED_DURATION");
                }
            }
            if input != cell.input.as_ref() {
                self.references.inputs.insert(*at, cell.input.clone());
                changes.push((*at, input));
            }
        }
        if changes.is_empty() {
            self.run(sheet, now);
        } else {
            let mut copy = sheet.clone();
            for (at, input) in changes {
                copy.enter(at, &input);
            }
            self.run(&copy, now);
        }
    }

    /// The seed and the moment of the last run.
    pub fn moment(&self) -> (u64, f64) {
        self.began
    }

    /// Recomputes everything as at an earlier moment, with the same random numbers.
    pub fn again(&mut self, sheet: &Sheet, moment: (u64, f64)) {
        self.began = moment;
        self.work(sheet, moment.1);
    }

    /// A number for a cell that stays the same when tables before it get wider, so that it has
    /// luck of its own, whatever happens elsewhere.
    fn place(&self, p: Pos) -> u64 {
        let table = self.bands.partition_point(|left| *left <= p.col);
        let left = table.checked_sub(1).map_or(0, |i| self.bands[i]);
        (table as u64) << 48 | u64::from(p.col - left) << 24 | u64::from(p.row)
    }

    fn work(&mut self, sheet: &Sheet, now: f64) {
        let mut formulas: BTreeMap<Pos, Rc<Formula>> = BTreeMap::new();
        let mut parsed = HashMap::with_capacity(self.parsed.len());
        self.values.clear();
        self.links.clear();
        self.references.reads.clear();
        self.references.addresses.clear();
        self.references.owners.clear();
        self.fills = spill::Fills::default();
        self.last_summary.set(None);
        for (p, cell) in sheet.cells() {
            if cell.is_formula() {
                let f = parsed.entry(cell.input.clone()).or_insert_with(|| {
                    self.parsed.get(&cell.input).cloned().unwrap_or_else(|| {
                        Rc::new(Formula::new(&cell.input, &self.references.bands))
                    })
                });
                formulas.insert(*p, f.clone());
            } else if let Some(computed) = Self::literal(cell) {
                self.values.insert(*p, computed);
            }
        }
        self.parsed = parsed;
        self.dependencies = incremental::Dependencies::default();
        self.kinds = [0; 2];
        for (&at, formula) in &formulas {
            self.know(at, formula, true);
        }
        self.spilling = self.kinds[0] > 0;
        self.evaluate(sheet, now, &formulas);
        self.formulas = formulas;
        self.occupied = self.used(sheet);
    }

    fn literal(cell: &Cell) -> Option<Computed> {
        if cell.input.is_empty() || cell.is_formula() {
            return None;
        }
        let (value, typed) = value::parse_literal(&cell.input);
        let (value, format) = match cell.style.format {
            Format::Text => (Value::text(cell.input.clone()), Format::Text),
            Format::Menu(_) => (value, typed),
            Format::Auto if typed.kind() == Format::Date => (value, typed),
            chosen => (value, chosen),
        };
        Some(Computed { value, format })
    }

    fn evaluate(&mut self, sheet: &Sheet, now: f64, formulas: &BTreeMap<Pos, Rc<Formula>>) {
        #[cfg(test)]
        {
            self.evaluated = 0;
        }
        if self.spilling {
            self.fill_from(sheet, now, formulas, formulas.clone());
            return;
        }
        if formulas.values().all(|f| f.reads.is_some()) {
            let ordered = cycles::order(formulas, &self.references.reads, sheet.used(), false);
            for (p, circular) in ordered {
                if circular {
                    self.finish(p, Value::Err(ErrorKind::Circular), Format::Auto, sheet);
                } else {
                    let (computed, link, grid) = self.compute(p, &formulas[&p], sheet, now, None);
                    self.keep_result(p, computed, link, grid, sheet);
                }
            }
            return;
        }
        self.settle(sheet, now, formulas);
    }

    fn reads<'a>(&'a self, p: Pos, formula: &'a Formula) -> &'a [Rect] {
        formula
            .reads
            .as_deref()
            .filter(|_| !self.spilling)
            .unwrap_or_else(|| self.references.reads.get(&p).map_or(&[], |r| &r[..]))
    }

    fn round(
        &mut self,
        sheet: &Sheet,
        now: f64,
        formulas: &BTreeMap<Pos, Rc<Formula>>,
    ) -> BTreeMap<Pos, Rc<Formula>> {
        let mut waiting = BTreeMap::new();
        for (members, circular) in cycles::components(
            formulas,
            &self.references.reads,
            sheet.used(),
            self.spilling,
        ) {
            let blocked = !waiting.is_empty()
                && members.iter().any(|p| {
                    self.reads(*p, &formulas[p])
                        .iter()
                        .any(|r| reads_in(&waiting, *r, sheet.used()).next().is_some())
                });
            if blocked {
                self.defer(&members, formulas, &mut waiting);
                continue;
            }
            if circular {
                self.fills.circles.extend(&members);
                for &p in &members {
                    self.finish(p, Value::Err(ErrorKind::Circular), Format::Auto, sheet);
                }
                // Errors can expose further reads, so a circle is provisional until all are known.
                let mut pending = false;
                let traced = |p: &&Pos| self.spilling || formulas[*p].reads.is_none();
                for p in members.iter().filter(traced).copied().collect::<Vec<_>>() {
                    let trace = Trace::new();
                    self.compute(p, &formulas[&p], sheet, now, Some(&trace));
                    pending |= trace.pending.get() > 0;
                    self.references.addresses.insert(p, trace.addresses());
                    self.references.reads.insert(p, trace.finish());
                }
                if pending {
                    self.defer(&members, formulas, &mut waiting);
                }
                continue;
            }
            let p = members[0];
            let formula = &formulas[&p];
            let trace = (self.spilling || formula.reads.is_none()).then(Trace::new);
            let (computed, link, grid) = self.compute(p, formula, sheet, now, trace.as_ref());
            if let Some(trace) = trace {
                let pending = trace.pending.get() > 0;
                self.references.addresses.insert(p, trace.addresses());
                self.references.reads.insert(p, trace.finish());
                if pending {
                    self.defer(&members, formulas, &mut waiting);
                    continue;
                }
            }
            self.keep_result(p, computed, link, grid, sheet);
        }
        waiting
    }

    fn defer(
        &mut self,
        members: &[Pos],
        formulas: &BTreeMap<Pos, Rc<Formula>>,
        waiting: &mut BTreeMap<Pos, Rc<Formula>>,
    ) {
        for &p in members {
            self.forget(p);
            waiting.insert(p, formulas[&p].clone());
        }
    }

    fn compute(
        &mut self,
        p: Pos,
        formula: &Formula,
        sheet: &Sheet,
        now: f64,
        trace: Option<&Trace>,
    ) -> (Computed, Option<Rc<str>>, Option<Grid>) {
        let link = RefCell::new(None);
        let env = Env {
            values: &self.values,
            scratch: None,
            sheet,
            references: &self.references,
            trace,
            used: self.used(sheet),
            at: p,
            now,
            seed: &self.seed,
            names: None,
            link: &link,
            pivots: &self.pivots,
            formulas: Some(&self.parsed),
            guesses: None,
        };
        self.seed.set(scattered(self.began.0 ^ self.place(p)));
        #[cfg(test)]
        {
            self.evaluated += 1;
        }
        let arg = env.arg(&formula.expr);
        let arg = if matches!(&arg,Arg::Range(r) if !r.is_single()) {
            env.grid(&arg)
                .map(Arg::Grid)
                .unwrap_or_else(|e| Arg::Val(Value::Err(e)))
        } else {
            arg
        };
        let grid = match &arg {
            Arg::Grid(g) if g.cells.len() > 1 => Some(g.clone()),
            _ => None,
        };
        let computed = Computed {
            value: grid
                .as_ref()
                .map_or_else(|| env.scalar(&arg), |g| g.cells[0].value.clone()),
            format: env.arg_format(&arg, &formula.expr),
        };
        let link = if matches!(&formula.expr, Expr::Call(name, _) if name == "HYPERLINK")
            && matches!(computed.value, Value::Text(_))
        {
            link.into_inner()
        } else {
            None
        };
        (computed, link, grid)
    }

    fn keep_result(
        &mut self,
        p: Pos,
        mut computed: Computed,
        link: Option<Rc<str>>,
        grid: Option<Grid>,
        sheet: &Sheet,
    ) {
        self.fills.circles.remove(&p);
        if let Some(grid) = grid {
            if !self.put_fill(p, grid, sheet) {
                computed.value = Value::Err(ErrorKind::Spill);
            }
        } else {
            self.clear_fill(p);
        }
        let value = match computed.value {
            Value::Empty => Value::Num(0.0),
            value => value,
        };
        if let Some(url) = link {
            self.links.insert(p, url);
        }
        self.finish(p, value, computed.format, sheet);
    }

    fn finish(&mut self, p: Pos, value: Value, inferred: Format, sheet: &Sheet) {
        if matches!(value, Value::Err(ErrorKind::Circular)) && self.fills.circles.contains(&p) {
            self.clear_fill(p);
        }
        let chosen = sheet.style(p).format;
        let format = if matches!(chosen, Format::Auto | Format::Menu(_)) {
            inferred
        } else {
            chosen
        };
        self.values.insert(p, Computed { value, format });
    }

    /// What a cell shows.
    pub fn display(&self, sheet: &Sheet, p: Pos) -> String {
        self.values.get(&p).map_or_else(String::new, |c| {
            value::display(&c.value, c.format, sheet.style(p).decimals)
        })
    }

    pub fn summary(&self, r: Rect) -> Summary {
        if let Some((area, summary)) = self.last_summary.get()
            && area == r
        {
            return summary;
        }
        let summary = self.summary_where(r, |_| true);
        self.last_summary.set(Some((r, summary)));
        summary
    }

    // A filter can change without a recalculation, so only unfiltered totals are cached.
    pub(crate) fn summary_where(&self, r: Rect, include: impl Fn(Pos) -> bool) -> Summary {
        let mut s = Summary::default();
        for c in r.min.col..=r.max.col {
            for (pos, v) in self
                .values
                .range(Pos::new(c, r.min.row)..=Pos::new(c, r.max.row))
            {
                if !include(*pos) {
                    continue;
                }
                match v.value {
                    Value::Num(n) => {
                        if s.numbers == 0 {
                            s.min = n;
                            s.max = n;
                        } else {
                            s.min = s.min.min(n);
                            s.max = s.max.max(n);
                        }
                        s.sum += n;
                        s.numbers += 1;
                        if s.format == Format::Auto && !v.format.is_general() {
                            s.format = v.format;
                        }
                    }
                    Value::Empty => continue,
                    _ => {}
                }
                s.filled += 1;
            }
        }
        s
    }
}

/// The formulas inside a rect.
fn reads_in(
    formulas: &BTreeMap<Pos, Rc<Formula>>,
    r: Rect,
    used: (u32, u32),
) -> impl Iterator<Item = Pos> {
    let last = r.max.col.min(used.0.max(1) - 1);
    (r.min.col..=last).flat_map(move |c| {
        formulas
            .range(Pos::new(c, r.min.row)..=Pos::new(c, r.max.row))
            .map(|(p, _)| *p)
    })
}

/// Totals of a selection.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Summary {
    pub sum: f64,
    pub min: f64,
    pub max: f64,
    pub numbers: usize,
    pub filled: usize,
    pub format: Format,
}

#[test]
fn summary_cache_follows_the_range_and_recalculation() {
    let mut sheet = Sheet::default();
    let a = Pos::new(0, 0);
    let b = Pos::new(1, 0);
    sheet.enter(a, "5");
    sheet.enter(b, "=A1*2");
    let mut calc = Calc::default();
    calc.run(&sheet, 0.0);
    let all = Rect::new(a, Pos::new(1, MAX_ROWS - 1));
    let total = calc.summary(all);
    assert_eq!(total.sum, 15.0);
    assert_eq!(calc.last_summary.get(), Some((all, total)));
    assert_eq!(calc.summary(all), total);
    assert_eq!(calc.summary(Rect::cell(b)).sum, 10.0);
    sheet.enter(a, "7");
    calc.run(&sheet, 0.0);
    assert_eq!(calc.summary(Rect::cell(b)).sum, 14.0);
    assert_eq!(calc.summary(all).sum, 21.0);
}

#[test]
fn sp4_undo_snapshots_share_unchanged_cell_blocks() {
    let mut sheet = Sheet::default();
    let cell = Cell {
        input: "1".into(),
        ..Cell::default()
    };
    for col in 0..50 {
        for row in 0..2_000 {
            sheet.put(Pos::new(col, row), cell.clone());
        }
    }
    let mut steps = Vec::new();
    let at = Pos::new(1, 1);
    for n in 0..100 {
        steps.push(sheet.clone());
        sheet.enter(at, &n.to_string());
    }
    let mut retained = HashMap::new();
    for step in steps.iter().chain(std::iter::once(&sheet)) {
        for cells in step.cells.blocks.values() {
            retained.entry(Rc::as_ptr(cells)).or_insert(cells.len());
        }
    }
    assert!(retained.values().sum::<usize>() <= 100_000 + 100 * 256);
    for (n, step) in steps.iter().enumerate().rev() {
        sheet = step.clone();
        assert_eq!(
            sheet.input(at),
            if n == 0 {
                "1".into()
            } else {
                (n - 1).to_string()
            }
        );
        assert_eq!(sheet.input(Pos::new(49, 1_999)), "1");
    }
}

#[test]
fn sp4_chunked_changes_and_ranges_match_a_plain_cell_map() {
    let mut sheet = Sheet::default();
    let mut plain = BTreeMap::new();
    let mut seed = 73_u64;
    let mut snapshots = Vec::new();
    for n in 0..1_000 {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let at = Pos::new((seed >> 32) as u32 % 5, (seed >> 16) as u32 % 700);
        let cell = if n % 7 == 0 {
            Cell::default()
        } else {
            Cell {
                input: n.to_string().into(),
                note: (n % 5 == 0).then(|| "Note".into()),
                ..Cell::default()
            }
        };
        if cell.is_blank() {
            plain.remove(&at);
        } else {
            plain.insert(at, cell.clone());
        }
        sheet.put(at, cell);
        if n % 31 == 0 {
            snapshots.push(sheet.clone());
            let actual: BTreeMap<_, _> =
                sheet.cells().iter().map(|(p, c)| (*p, c.clone())).collect();
            assert_eq!(actual, plain);
            let bounds = Pos::new(0, 250)..=Pos::new(4, 520);
            let actual: Vec<_> = sheet
                .cells()
                .range(bounds.clone())
                .rev()
                .map(|(p, _)| *p)
                .collect();
            assert_eq!(
                actual,
                plain
                    .range(bounds)
                    .rev()
                    .map(|(p, _)| *p)
                    .collect::<Vec<_>>()
            );
            if snapshots.len() > 1 {
                let old = &snapshots[snapshots.len() - 2];
                let keys: std::collections::BTreeSet<_> =
                    plain.keys().chain(old.cells().keys()).copied().collect();
                let expected: Vec<_> = keys
                    .into_iter()
                    .filter(|p| plain.get(p) != old.cell(*p))
                    .collect();
                assert_eq!(sheet.changed_cells(old), expected);
            }
        }
    }
    assert_eq!(sheet.cells().len(), plain.len());
}
