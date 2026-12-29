//! Adjacent cells that are one, as in Numbers. The top left cell has the content and the look of
//! all of them. The others stay empty, so a formula that reads them sees blanks. They keep a look
//! of their own for when they come apart, and for Google Sheets, where they never became one.

use super::{Canvas, Project, Table, count, locks, names, pivot};
use crate::engine::{
    Cell, Format, Pos, Rect, Splice, Style,
    refs::{Corner, Reference},
    value::literal_text,
};
use rune::{El, Tx, el};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::rc::Rc;

/// Why something that changes only a part of a merged cell doesn't happen.
pub(super) const PART: &str =
    "This would change only a part of a merged cell. Unmerge it first, or include all of it.";
pub(super) const TORN: &str = "This would tear a merged cell apart. Unmerge it first.";
pub(super) const HALF: &str =
    "This would leave a merged cell partly in a header or footer. Unmerge it first.";
const FEW: &str = "Select two or more adjacent cells to merge them.";
const NONE: &str = "There is no merged cell in the selection.";
pub(super) const WHOLE: &str =
    "Whole rows and columns can’t be merged. Select the cells themselves, not the headings.";
pub(super) const MIXED: &str =
    "Header cells, footer cells and body cells can’t be merged with each other. Select one kind.";
const HIDDEN: &str = "Show the rows and columns between these cells before merging them.";
const FILLED: &str =
    "An array formula fills some of these cells. Move it or delete it before merging them.";
const HIDES: &str = "more than one of its cells has something in it now";
const CUT: &str = "it would only partly be in a header or footer";
const GROUPED: &str = "Rows go to their groups in this table, so cells of several rows can’t be \
                       merged. Turn off its categories first.";
const CIRCLE: &str =
    "The formula would move to the top left cell, which it reads. Change it before merging.";

#[cfg(test)]
thread_local! {
    /// How often all of the areas, or all of the selected cells, were gone through.
    pub(super) static WALKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
fn walk() {
    WALKS.with(|walks| walks.set(walks.get() + 1));
}

/// Areas that don't overlap. Each of their columns has an entry for its top, so the last one at or
/// above a cell is the only one that can have the cell in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Merges(Rc<BTreeMap<Pos, Rect>>);

pub(super) fn inside(all: Rect, part: Rect) -> bool {
    all.contains(part.min) && all.contains(part.max)
}

fn around(a: Rect, b: Rect) -> Rect {
    Rect {
        min: Pos::new(a.min.col.min(b.min.col), a.min.row.min(b.min.row)),
        max: Pos::new(a.max.col.max(b.max.col), a.max.row.max(b.max.row)),
    }
}

/// Leaves out single cells and whatever overlaps an area that came before.
impl FromIterator<Rect> for Merges {
    fn from_iter<T: IntoIterator<Item = Rect>>(areas: T) -> Self {
        let mut all = Self::default();
        for area in areas {
            if !area.is_single() && all.touching(area).next().is_none() {
                all.add(area);
            }
        }
        all
    }
}

impl Merges {
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = Rect> + '_ {
        #[cfg(test)]
        walk();
        let first = self.0.iter().filter(|(top, area)| **top == area.min);
        first.map(|(_, area)| *area)
    }

    fn at(&self, at: Pos) -> Option<Rect> {
        let (_, area) = self.0.range(..=at).next_back()?;
        area.contains(at).then_some(*area)
    }

    /// All the cells that are one with this one.
    pub(super) fn area(&self, at: Pos) -> Rect {
        self.at(at).unwrap_or(Rect::cell(at))
    }

    /// Those that have a part in `r`.
    pub(super) fn touching(&self, r: Rect) -> impl Iterator<Item = Rect> + '_ {
        let cols = match self.is_empty() {
            true => 0..0,
            false => r.min.col..r.max.col + 1,
        };
        cols.flat_map(move |col| {
            let above = self.0.range(Pos::new(col, 0)..=Pos::new(col, r.max.row));
            above
                .rev()
                .map(|(_, area)| *area)
                .take_while(move |area| area.max.row >= r.min.row)
                .filter(move |area| col == area.min.col.max(r.min.col))
        })
    }

    /// `r` with all of every area that it has a part of.
    pub(super) fn grown(&self, r: Rect) -> Rect {
        let more = self.touching(r).fold(r, around);
        if more == r { r } else { self.grown(more) }
    }

    pub(super) fn add(&mut self, area: Rect) {
        let tops = Rc::make_mut(&mut self.0);
        for col in area.min.col..=area.max.col {
            tops.insert(Pos::new(col, area.min.row), area);
        }
    }

    pub(super) fn retain(&mut self, keep: impl Fn(Rect) -> bool) {
        if !self.iter().all(&keep) {
            Rc::make_mut(&mut self.0).retain(|_, area| keep(*area));
        }
    }

    /// Makes room for areas that take the place of everything in `r`.
    pub(super) fn clear(&mut self, r: Rect) {
        self.retain(|area| !inside(r, area));
    }

    pub(super) fn map(&self, to: impl Fn(Rect) -> Option<Rect>) -> Self {
        self.iter().filter_map(to).collect()
    }

    /// Areas from a file, by their left, top, right and bottom. Those that nobody could have made
    /// are left out: outside of their table, over each other, partly in a header or footer, or with
    /// something under them.
    pub(super) fn sound(
        saved: &[[u32; 4]],
        [cols, rows]: [u32; 2],
        parts: Parts,
        filled: impl Iterator<Item = Pos>,
    ) -> Self {
        let areas = saved.iter().filter(|[left, top, right, bottom]| {
            left <= right && top <= bottom && *right < cols && *bottom < rows
        });
        let mut all: Self = areas
            .map(|&[left, top, right, bottom]| {
                Rect::new(Pos::new(left, top), Pos::new(right, bottom))
            })
            .filter(|area| parts.keep(*area))
            .collect();
        let under = filled.filter_map(|at| all.at(at).filter(|area| area.min != at));
        let bad: BTreeSet<_> = under.map(|area| area.min).collect();
        all.retain(|area| !bad.contains(&area.min));
        all
    }

    pub(super) fn saved(&self) -> Vec<[u32; 4]> {
        let areas = self
            .iter()
            .map(|Rect { min, max }| [min.col, min.row, max.col, max.row]);
        areas.collect()
    }

    /// What is left of them in a table of this size.
    pub(super) fn clipped(&self, cols: u32, rows: u32) -> Self {
        self.map(|area| {
            let last = Pos::new(area.max.col.min(cols - 1), area.max.row.min(rows - 1));
            let left = area.min.col < cols && area.min.row < rows;
            left.then(|| Rect::new(area.min, last))
        })
    }
}

/// Which part of a table a cell belongs to. The corner is a part of the header and of the footer.
#[derive(PartialEq)]
enum Part {
    Header,
    HeaderColumn,
    Body,
    Footer,
}

/// Which rows and columns of a table are its headers and its footer.
#[derive(Clone, Copy)]
pub(super) struct Parts {
    header: bool,
    header_col: bool,
    footer: Option<u32>,
}

impl Parts {
    pub(super) fn new([header, header_col, footer]: [bool; 3], rows: u32) -> Self {
        Self {
            header,
            header_col,
            footer: (footer && rows > 1).then(|| rows - 1),
        }
    }

    fn of(self, at: Pos) -> Part {
        match at.row {
            0 if self.header => Part::Header,
            row if self.footer == Some(row) => Part::Footer,
            _ if self.header_col && at.col == 0 => Part::HeaderColumn,
            _ => Part::Body,
        }
    }

    /// Whether all of an area is of one kind.
    pub(super) fn keep(self, area: Rect) -> bool {
        self.of(area.min) == self.of(area.max)
    }
}

impl Table {
    /// Refuses edits if a merged cell would only partly be in a header or footer after them. The
    /// table has these parts and so many rows then.
    pub(super) fn keeps_parts(
        &self,
        edits: &[Splice],
        on: [bool; 3],
        rows: u32,
    ) -> Result<(), &'static str> {
        let parts = Parts::new(on, rows);
        let moved = |area, edit: &Splice| super::charts::moved(area, *edit);
        let cut = |area| {
            let after = edits.iter().try_fold(area, moved);
            after.is_some_and(|area| !parts.keep(area))
        };
        match self.merges.iter().any(cut) {
            true => Err(HALF),
            false => Ok(()),
        }
    }

    /// The parts of this table, once it has at least so many rows.
    pub(super) fn kinds(&self, rows: u32) -> Parts {
        let on = [self.sheet.header, self.header_col, self.footer];
        Parts::new(on, self.rows.max(rows))
    }

    /// Whether a merged cell would only partly be in a header or footer once these are on or off.
    pub(super) fn is_cut_by(&self, settings: &[(&str, bool)]) -> bool {
        let mut parts = self.kinds(0);
        for &(id, on) in settings {
            match id {
                "header" => parts.header = on,
                "header-col" => parts.header_col = on,
                "footer" => {
                    // It gets a row of its own if the last one isn't free.
                    let more = u32::from(self.footer_growth(on) == Ok(true));
                    parts.footer = on.then_some(self.rows - 1 + more);
                }
                _ => {}
            }
        }
        !self.merges.iter().all(|area| parts.keep(area))
    }

    /// Refuses merged cells that would keep rows from going to their groups.
    pub(super) fn lets_rows_part(&self, areas: &[Rect]) -> Result<(), &'static str> {
        match self.categorized() && areas.iter().any(|area| area.rows() > 1) {
            true => Err(GROUPED),
            false => Ok(()),
        }
    }

    pub(super) fn area(&self, at: Pos) -> Rect {
        self.merges.area(at)
    }

    /// The cell that has what is seen here.
    pub(super) fn holder(&self, at: Pos) -> Pos {
        self.area(at).min
    }

    /// Whether this belongs to a merged cell and isn't the one that has its content.
    pub(super) fn is_covered(&self, at: Pos) -> bool {
        self.holder(at) != at
    }

    /// The cell whose content is seen at a place in the grid. Only one place of a merged cell, the
    /// first that shows, has it.
    pub(super) fn seen_at(&self, at: Pos) -> Option<Pos> {
        let area = self.area(at);
        let first = area.is_single()
            || (area.min.col..at.col).all(|col| !self.col_visible(col))
                && (area.min.row..at.row).all(|row| !self.row_visible(row));
        first.then_some(area.min)
    }

    /// How much of an area is left of and above one of its cells, and how large it is.
    pub(super) fn extent(&self, area: Rect, at: Pos) -> [f32; 4] {
        let wide = |cols: Range<u32>| cols.map(|col| self.width(col)).sum();
        let high = |rows: Range<u32>| {
            let rows = rows.filter(|&row| self.row_visible(row));
            rows.map(|row| self.height(row)).sum()
        };
        [
            wide(area.min.col..at.col),
            high(area.min.row..at.row),
            wide(area.min.col..area.max.col + 1),
            high(area.min.row..area.max.row + 1),
        ]
    }

    /// How large a cell is on the canvas. The first of a merged one is as large as all of it.
    pub(super) fn cell_size(&self, at: Pos) -> [f32; 2] {
        let area = self.area(at);
        if area.is_single() || at != area.min {
            return [self.width(at.col), self.height(at.row)];
        }
        let [_, _, width, height] = self.extent(area, at);
        [width, height]
    }

    pub(super) fn merge(&mut self, area: Rect) {
        self.gather(area);
        self.merges.clear(area);
        self.merges.add(area);
    }

    /// Gives the first of these cells the lines around the others and the notes of all, and leaves
    /// the others with nothing but their look.
    pub(super) fn gather(&mut self, area: Rect) {
        let mut cell = self.sheet.cell(area.min).cloned().unwrap_or_default();
        let notes: Vec<_> = area.iter().filter_map(|at| self.sheet.note(at)).collect();
        cell.note = (!notes.is_empty()).then(|| notes.join("\n").into());
        let ends = [
            (1, Pos::new(area.max.col, area.min.row)),
            (2, Pos::new(area.min.col, area.max.row)),
        ];
        for (side, at) in ends {
            let line = self.sheet.style(self.holder(at)).borders[side];
            cell.style.borders[side] = cell.style.borders[side].or(line);
        }
        for at in self.sheet.filled(area) {
            self.sheet.put(at, look(self.sheet.style(at)));
        }
        self.sheet.put(area.min, cell);
    }

    /// Makes the merged cells of a file, but for those that hide something.
    pub(super) fn join_opened(&mut self) {
        let clipped = self.merges.clipped(self.cols, self.rows).saved();
        let filled = self.sheet.cells().iter().filter(|(_, cell)| !is_free(cell));
        let filled = filled.map(|(at, _)| *at);
        self.merges = Merges::sound(&clipped, [self.cols, self.rows], self.kinds(0), filled);
    }

    /// Takes merged cells apart. The first of the cells of each has the content, and the others
    /// look as they did before. The lines around all of them stay where they are.
    pub(super) fn unmerge(&mut self, areas: &[Rect]) {
        self.merges = self.merges.without(areas);
        for (area, at) in areas.iter().flat_map(|r| r.iter().map(move |at| (r, at))) {
            let outer = [
                at.row == area.min.row,
                at.col == area.max.col,
                at.row == area.max.row,
                at.col == area.min.col,
            ];
            let around = self.sheet.style(area.min).borders;
            let mut cell = self.sheet.cell(at).cloned().unwrap_or_default();
            for (side, line) in cell.style.borders.iter_mut().enumerate() {
                *line = match outer[side] {
                    true => around[side],
                    false => line.filter(|_| at != area.min),
                };
            }
            self.sheet.put(at, cell);
        }
    }

    /// Where everything will be once there are more rows above the footer.
    pub(super) fn with_rows(&self, count: u32) -> Self {
        let edit = Splice {
            cols: false,
            at: self.rows - 1,
            count: count.into(),
        };
        let mut t = self.clone();
        t.rows += count;
        t.merges = t.merges.map(|area| super::charts::moved(area, edit));
        let hidden = t.hidden_rows.iter().filter_map(|row| edit.moved(*row));
        t.hidden_rows = hidden.collect();
        t
    }

    /// What is left of merged cells in a table that ends earlier now, above its footer.
    pub(super) fn cut_merges(&mut self, before: &Merges) {
        let (parts, last) = (self.kinds(0), self.rows - 1);
        self.merges = before.clipped(self.cols, self.rows).map(|mut area| {
            if parts.footer == Some(last) && area.max.row == last && area.min.row < last {
                area.max.row -= 1;
            }
            Some(area)
        });
    }

    /// Rows change places only with all of their cells.
    pub(super) fn can_sort(&self, region: Rect) -> Result<(), &'static str> {
        for area in self.merges.touching(region) {
            if area.rows() > 1 {
                return Err("Unmerge the cells that span several rows before sorting.");
            }
            if !inside(region, area) {
                return Err("Unmerge the cells that go beyond these columns before sorting.");
            }
        }
        Ok(())
    }
}

/// A cell with nothing in it that looks like this.
fn look(style: Style) -> Cell {
    Cell {
        style,
        ..Cell::default()
    }
}

/// Whether a cell has nothing that a merged one would hide.
pub(super) fn is_free(cell: &Cell) -> bool {
    cell.input.is_empty() && cell.note.is_none()
}

/// A cell as the grid draws it. A merged one is drawn once in every pane, together with the first
/// of its parts that is in view, and can begin in one pane and go on in the next.
pub(super) struct Drawn {
    /// The cell that has the content, and all that it goes over.
    pub(super) at: Pos,
    pub(super) area: Rect,
    /// The first of its cells in this pane.
    pub(super) from: Pos,
    corner: [f32; 2],
    /// How much of it is in other panes, left of this one and above it.
    before: [f32; 2],
    /// The size of all of it.
    pub(super) size: [f32; 2],
    /// How many of its visible rows are above the place where it is drawn.
    pub(super) above: usize,
}

impl Table {
    /// What to draw at a place in the grid, if no part of a merged cell that is left of it or above
    /// it was drawn already. `before` is the column and the row that came last in this pane.
    pub(super) fn drawn(
        &self,
        at: Pos,
        before: [Option<u32>; 2],
        pane: [u32; 2],
        [x, y, w, h]: [f32; 4],
    ) -> Option<Drawn> {
        let area = self.area(at);
        if area.is_single() {
            return Some(Drawn {
                at,
                area,
                from: at,
                corner: [x, y],
                before: [0.0; 2],
                size: [w, h],
                above: 0,
            });
        }
        let was = |n: Option<u32>, first| n.is_some_and(|n| n >= first);
        if was(before[0], area.min.col) || was(before[1], area.min.row) {
            return None;
        }
        let from = Pos::new(area.min.col.max(pane[0]), area.min.row.max(pane[1]));
        let [left, above, width, height] = self.extent(area, at);
        let [across, down, ..] = self.extent(area, from);
        let rows = (area.min.row..at.row).filter(|&row| self.row_visible(row));
        Some(Drawn {
            at: area.min,
            area,
            from,
            corner: [x - left + across, y - above + down],
            before: [across, down],
            size: [width, height],
            above: rows.count(),
        })
    }
}

impl Drawn {
    /// Whether this is not just what goes on from another pane.
    pub(super) fn is_whole(&self) -> bool {
        self.from == self.at
    }

    /// Where it is, and its size.
    pub(super) fn place(&self) -> [f32; 4] {
        let ([x, y], [w, h]) = (self.corner, self.size);
        [x, y, w, h]
    }

    /// The cell in a row that begins at `y`.
    pub(super) fn cell(&self, table: usize, y: f32, gap: f32, inside: Vec<El>) -> El {
        let ([x, top], [across, down], [w, h]) = (self.corner, self.before, self.size);
        let cell = el()
            .key(format!("table-{table}-{}", self.from))
            .absolute(x, top - y)
            .size(w - across - gap, h - down - gap);
        if self.is_whole() {
            return cell.children(inside);
        }
        let all = el().absolute(-across, -down).size(w - gap, h - gap);
        cell.role("presentation").child(all.children(inside))
    }
}

/// A look without the way in which a value is shown.
fn plain(style: Style) -> Style {
    Style {
        format: Format::Auto,
        decimals: None,
        control: None,
        ..style
    }
}

/// The selection with all of its merged cells, and what that was worked out for.
pub(super) type Grown = (Merges, (usize, Pos), Option<Pos>, Rect);

/// The cell that stands for rows or columns, and what that was worked out for.
pub(super) struct Stand {
    selected: ((usize, Pos), Option<Pos>),
    merges: Merges,
    size: [u32; 2],
    hidden: [BTreeSet<u32>; 2],
    filtered: Vec<bool>,
    cell: Pos,
}

impl Stand {
    fn is_for(&self, p: &Project) -> bool {
        let table = &p.tables[p.active.0];
        self.selected == (p.active, p.far)
            && self.merges == table.merges
            && self.size == [table.cols, table.rows]
            && self.hidden[0] == table.hidden_cols
            && self.hidden[1] == table.hidden_rows
            && self.filtered == table.filtered()
    }
}

impl Project {
    /// Whether rows or columns are selected that someone chose by their headings, or that a
    /// command took along. They are taken as they are, also where they go through a merged cell.
    pub(super) fn by_heading(&self) -> bool {
        self.headed == Some((self.active, self.far))
    }

    pub(super) fn keep_heading(&mut self, on: bool) {
        self.headed = on.then_some((self.active, self.far));
    }

    /// Changes the ends of a selection. What was chosen by headings stays that.
    pub(super) fn following(&mut self, change: impl FnOnce(&mut Self)) {
        let headed = self.by_heading();
        change(self);
        if headed {
            self.keep_heading(true);
        }
    }

    /// The selected cells, with all of every merged one.
    pub(super) fn range(&self) -> Rect {
        let raw = Rect::new(self.active.1, self.far.unwrap_or(self.active.1));
        let table = self.tables.get(self.active.0);
        let Some(table) = table.filter(|t| !t.merges.is_empty() && !self.by_heading()) else {
            return raw;
        };
        let mut known = self.grown.borrow_mut();
        if let Some((merges, active, far, range)) = &*known
            && (merges, *active, *far) == (&table.merges, self.active, self.far)
        {
            return *range;
        }
        let range = table.merges.grown(raw);
        *known = Some((table.merges.clone(), self.active, self.far, range));
        range
    }

    /// What is selected, as someone would write it: a merged cell by the first of its cells.
    pub(super) fn address(&self) -> String {
        match self.one_cell() {
            true => self.cell().to_string(),
            false => self.range().to_string(),
        }
    }

    /// Whether nothing but one cell is selected, which may be a merged one.
    pub(super) fn one_cell(&self) -> bool {
        self.range() == self.tables[self.active.0].area(self.active.1)
    }

    /// The cell that stands for the selection. A column that is chosen by its heading can begin
    /// within a merged cell of which it is only a part. Then it is the first one after that.
    pub(super) fn cell(&self) -> Pos {
        let (i, at) = self.active;
        let table = &self.tables[i];
        let holder = table.holder(at);
        if holder == at || !self.by_heading() {
            return holder;
        }
        let mut known = self.stand.borrow_mut();
        if let Some(stand) = known.as_ref().filter(|stand| stand.is_for(self)) {
            return stand.cell;
        }
        #[cfg(test)]
        walk();
        let mut cells = self.range().iter();
        let cell = cells.find(|&at| table.visible(at)).unwrap_or(holder);
        *known = Some(Stand {
            selected: (self.active, self.far),
            merges: table.merges.clone(),
            size: [table.cols, table.rows],
            hidden: [table.hidden_cols.clone(), table.hidden_rows.clone()],
            filtered: table.filtered().to_vec(),
            cell,
        });
        cell
    }

    /// Selects only the cell that stands for the selection.
    pub(super) fn select_cell(&mut self) {
        (self.active.1, self.far) = (self.cell(), None);
    }

    /// Whatever was selected, it begins with the first cell of a merged one.
    pub(super) fn anchor(&mut self) {
        let Some(table) = self.tables.get(self.active.0) else {
            return;
        };
        let area = table.area(self.active.1);
        if !area.is_single() && !self.by_heading() {
            self.active.1 = area.min;
            self.far = self.far.filter(|far| !area.contains(*far));
        }
    }

    /// Whether there is something to merge or to take apart.
    pub(super) fn merging(&self, on: bool, r: Rect) -> Result<(), &'static str> {
        let table = &self.tables[self.active.0];
        match on {
            true if table.area(r.min) == r => Err(FEW),
            false if table.merges.touching(r).next().is_none() => Err(NONE),
            _ => Ok(()),
        }
    }

    /// Why these cells can't be one.
    pub(super) fn can_merge(&self, i: usize, r: Rect) -> Result<(), &'static str> {
        let table = &self.tables[i];
        if table.locked {
            return Err(locks::LOCKED);
        }
        if table.pivot.is_some() {
            return Err(pivot::FIXED);
        }
        if table.area(r.min) == r {
            return Err(FEW);
        }
        if !table.kinds(0).keep(r) {
            return Err(MIXED);
        }
        table.lets_rows_part(&[r])?;
        let cols = (r.min.col..=r.max.col).all(|col| table.col_visible(col));
        if !cols || !(r.min.row..=r.max.row).all(|row| table.row_visible(row)) {
            return Err(HIDDEN);
        }
        if self.results.fills(i, r) {
            return Err(FILLED);
        }
        Ok(())
    }

    /// Makes one cell of these and says so, also what became of their content.
    pub(super) fn merge(&mut self, i: usize, r: Rect) -> Result<String, &'static str> {
        self.can_merge(i, r)?;
        let sheet = &self.tables[i].sheet;
        let filled: Vec<_> = r.iter().filter(|&at| !sheet.input(at).is_empty()).collect();
        let cell = match filled[..] {
            [] => sheet.cell(r.min).cloned().unwrap_or_default(),
            [at] => self.taken_along(i, at, r.min)?,
            _ => self.joined(i, r),
        };
        let note = sheet.cell(r.min).and_then(|cell| cell.note.clone());
        self.tables[i].sheet.put(r.min, Cell { note, ..cell });
        self.tables[i].merge(r);
        self.redirect(i, &filled.iter().map(|&at| (at, r.min)).collect());
        self.recalculate();
        Ok(match filled[..] {
            [at] if at != r.min => format!("Merged {r}. The content of {at} is in {} now.", r.min),
            [] | [_] => format!("Merged {r}."),
            _ => format!(
                "Merged {r}. The texts of {} cells were joined.",
                filled.len()
            ),
        })
    }

    /// The only content of an area with the way it is shown, in the look of the first cell.
    fn taken_along(&self, i: usize, from: Pos, to: Pos) -> Result<Cell, &'static str> {
        let sheet = &self.tables[i].sheet;
        let cell = sheet.cell(from).cloned().unwrap_or_default();
        let reads = |r: names::ReferenceSpan| {
            let read = r.target(&self.tables, i);
            read.is_some_and(|(table, read)| table == i && read.contains(to))
        };
        if from != to && cell.is_formula() && names::references(&cell.input).into_iter().any(reads)
        {
            return Err(CIRCLE);
        }
        let Style {
            format,
            decimals,
            control,
            ..
        } = cell.style;
        Ok(Cell {
            style: Style {
                format,
                decimals,
                control,
                ..sheet.style(to)
            },
            ..cell
        })
    }

    /// What the cells of an area show, as one text in the look of the first cell.
    fn joined(&self, i: usize, r: Rect) -> Cell {
        let sheet = &self.tables[i].sheet;
        let rows = (r.min.row..=r.max.row).map(|row| {
            let cols = r.min.col..=r.max.col;
            let shown = cols.map(|col| self.results.display(i, Pos::new(col, row)));
            shown.filter(|text| !text.is_empty()).collect::<Vec<_>>()
        });
        let rows = rows.filter(|texts| !texts.is_empty());
        let text = rows.map(|texts| texts.join(" ")).collect::<Vec<_>>();
        let text = text.join("\n");
        let look = sheet.style(r.min);
        let (input, style) = match look.format {
            Format::Text => (text, look),
            _ => (literal_text(&text), plain(look)),
        };
        Cell {
            input: input.into(),
            style,
            note: None,
        }
    }

    /// Takes the merged cells that `r` has a part of apart and says so.
    pub(super) fn unmerge(&mut self, i: usize, r: Rect) -> Result<String, &'static str> {
        let table = &mut self.tables[i];
        if table.locked {
            return Err(locks::LOCKED);
        }
        let areas: Vec<_> = table.merges.touching(r).collect();
        if areas.is_empty() {
            return Err(NONE);
        }
        table.unmerge(&areas);
        let said = match areas[..] {
            [area] if table.sheet.input(area.min).is_empty() => format!("Unmerged {area}."),
            [area] => format!("Unmerged {area}. Its content is in {}.", area.min),
            _ => format!(
                "Unmerged {}. Each one’s content is in its top left cell.",
                count(areas.len(), "cell")
            ),
        };
        self.recalculate();
        Ok(said)
    }

    /// Moves what merged cells have to another one of their cells, which gives its look for that.
    /// Formulas that read one of them by itself follow it.
    pub(super) fn carry(&mut self, i: usize, moved: &BTreeMap<Pos, Pos>) {
        let sheet = &mut self.tables[i].sheet;
        for (from, to) in moved {
            let cell = sheet.cell(*from).cloned().unwrap_or_default();
            sheet.put(*from, look(sheet.style(*to)));
            sheet.put(*to, cell);
        }
        self.redirect(i, moved);
    }

    fn redirect(&mut self, i: usize, moved: &BTreeMap<Pos, Pos>) {
        if moved.iter().all(|(from, to)| from == to) {
            return;
        }
        let name = self.tables[i].name.clone();
        for (owner, table) in self.tables.iter_mut().enumerate() {
            names::rewrite_in(&mut table.sheet, |input| {
                names::rewrite(input, |r| {
                    let named = r.name.as_deref();
                    let own = named.map_or(owner == i, |n| names::same(n, &name));
                    let read = r.reference.rect();
                    let to = moved.get(&read.min).filter(|_| own && read.is_single());
                    Some(to.map_or(r.reference, |to| led_to(r.reference, *to)))
                })
            });
        }
    }

    /// Follows rows or columns that are about to come or go. A merged cell that loses its first
    /// ones has its content in the next, for as long as there is one.
    pub(super) fn splice_merges(&mut self, i: usize, edit: Splice) {
        let gone = |at: &Pos| edit.moved_pos(*at).is_none();
        let first = self.tables[i].merges.iter().filter(|area| gone(&area.min));
        let left = first.filter_map(|area| Some((area.min, area.iter().find(|at| !gone(at))?)));
        self.carry(i, &left.collect());
        let table = &mut self.tables[i];
        table.merges = table.merges.map(|area| super::charts::moved(area, edit));
    }

    /// Merged cells are inside their table, of one kind, and whatever a cell has can be seen. An
    /// update from Google Sheets can put something under a merged cell or change where the footer
    /// is. Then it comes apart.
    pub(super) fn settle_merges(&mut self) {
        for table in self.tables.iter_mut().filter(|t| !t.merges.is_empty()) {
            let inside = |area: Rect| area.max.col < table.cols && area.max.row < table.rows;
            if !table.merges.iter().all(inside) {
                table.merges = table.merges.clipped(table.cols, table.rows);
            }
            let (cells, parts) = (table.sheet.cells(), table.kinds(0));
            let hides = |area: Rect| {
                let column = |col| Pos::new(col, area.min.row)..=Pos::new(col, area.max.row);
                let columns = (area.min.col..=area.max.col).map(column);
                let mut under = columns.flat_map(|column| cells.range(column));
                under.any(|(at, cell)| *at != area.min && !is_free(cell))
            };
            let why = |area: Rect| match hides(area) {
                true => Some(HIDES),
                false => (!parts.keep(area)).then_some(CUT),
            };
            let apart = table.merges.iter();
            let apart = apart.filter_map(|area| Some((area, why(area)?)));
            let (areas, reasons): (Vec<_>, Vec<_>) = apart.unzip();
            if !areas.is_empty() {
                table.unmerge(&areas);
                table.apart.extend(areas.into_iter().zip(reasons));
            }
        }
    }
}

/// The same reference, only to another cell.
fn led_to(mut r: Reference, to: Pos) -> Reference {
    let put = |corner: &mut Corner| {
        if let (Some(col), Some(row)) = (&mut corner.col, &mut corner.row) {
            (col.at, row.at) = (to.col, to.row);
        }
    };
    put(&mut r.start);
    r.end.iter_mut().for_each(put);
    r
}

impl Canvas {
    pub(super) fn merge_cells(&mut self, on: bool, tx: &mut Tx) {
        let p = self.project();
        let (i, range, headed) = (p.active.0, p.range(), p.by_heading());
        if on && headed {
            return self.refuse(WHOLE, tx);
        }
        let name = if on { "Merge Cells" } else { "Unmerge Cells" };
        self.history.name = Some(name.into());
        let p = self.project_mut();
        let selected = (p.active, p.far);
        if !headed {
            // What was one cell is selected with all of it that shows.
            (p.active.1, p.far) = (range.min, (!on).then_some(range.max));
        }
        let done = match on {
            true => p.merge(i, range),
            false => p.unmerge(i, range),
        };
        match done {
            Ok(mut said) => {
                if on && p.tables[i].sheet_id.is_some() {
                    said.push_str(" They stay separate cells in Google Sheets.");
                }
                self.say(said, tx);
            }
            Err(message) => {
                (p.active, p.far) = selected;
                self.history.name = None;
                self.refuse(message, tx);
            }
        }
        tx.instant();
    }

    /// Says which merged cells came apart without anybody asking for it.
    pub(super) fn say_apart(&mut self, tx: &mut Tx) -> bool {
        let mut said = self
            .said
            .as_ref()
            .map_or(vec![], |said| vec![said.message.clone()]);
        let before = said.len();
        for table in self.projects.iter_mut().flat_map(|p| &mut p.tables) {
            let areas = std::mem::take(&mut table.apart);
            let name = &table.name;
            said.extend(
                areas
                    .iter()
                    .map(|(area, why)| format!("Unmerged {area} in “{name}”, because {why}.")),
            );
        }
        if said.len() > before {
            self.say(said.join(" "), tx);
        }
        said.len() > before
    }
}
