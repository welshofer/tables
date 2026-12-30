//! Row and column edits live on the canvas because other tables can refer to them.

use super::layout::{MAX_TABLE_COLS, MAX_TABLE_ROWS};
use super::{Canvas, Project, Table, categories::Categories, names};
use crate::engine::{Cell, Pos, Rect, Splice, Value};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};

const LINKED: &str =
    "A table from Google Sheets can’t be sorted here yet. Sort it there, then update this canvas.";

impl Canvas {
    pub(super) fn structure(&mut self, id: &str) {
        self.notice = self.project_mut().change_structure(id).err();
    }
}

impl Table {
    pub(super) fn footer_growth(&self, on: bool) -> Result<bool, &'static str> {
        if self.locked {
            return Err(super::locks::LOCKED);
        }
        if self.pivot.is_some() {
            return Err("A pivot table’s headings and footer follow its fields.");
        }
        let last = self.rows - 1;
        let occupied = self.sheet.cells().iter().any(|(at, cell)| {
            at.row == last
                && at.col < self.cols
                && (!cell.input.is_empty() || self.sheet.note(*at).is_some())
        });
        let occupied = occupied && self.closing_row() != Some(last);
        // A merged cell isn't half a footer.
        let merged = |col| self.area(Pos::new(col, last)).rows() > 1;
        let taken = self.rows < 2 || occupied || (0..self.cols).any(merged);
        let add = on && !self.footer && taken;
        if add && self.rows == MAX_TABLE_ROWS {
            return Err("Adding a footer would exceed this table’s row limit.");
        }
        Ok(add)
    }

    /// The columns to sort by with their place in the list, without those a smaller table lacks.
    pub(super) fn sort_keys(&self) -> impl Iterator<Item = (usize, (u32, bool))> {
        let keys = self.sort.iter().copied().enumerate();
        keys.filter(|(_, (col, _))| *col < self.cols)
    }

    fn sortable(&self, region: Rect) -> impl Iterator<Item = u32> {
        (region.min.row..=region.max.row).filter(|&r| self.row_shown(r) && !self.is_footer(r))
    }
}

impl Project {
    pub(super) fn set_footers(&mut self, tables: &[usize], on: bool) -> Result<(), &'static str> {
        let growth = tables
            .iter()
            .map(|&i| Ok((i, self.tables[i].footer_growth(on)?)))
            .collect::<Result<Vec<_>, &'static str>>()?;
        let grew = growth.iter().any(|(_, add)| *add);
        for (i, add) in growth {
            if add {
                let (cols, rows) = (self.tables[i].cols, self.tables[i].rows);
                self.grow(i, cols, rows + 1);
                for chart in self
                    .charts
                    .iter_mut()
                    .filter(|c| !c.unlinked && c.table == i && c.range.max.row + 1 == rows)
                {
                    chart.range.max.row = rows;
                }
            }
            self.tables[i].footer = on;
        }
        if grew {
            self.results.again(&self.tables);
        }
        Ok(())
    }

    /// The rows or columns a command adds or deletes, or why it can't. None for other commands.
    /// Where several parts are selected, there is one edit for each, from the last to the first,
    /// so that each part has its numbers until it is its turn.
    pub(super) fn restructuring(&self, id: &str) -> Result<Option<Vec<Splice>>, &'static str> {
        let parts = self.structure_ranges();
        if self.several() && matches!(id, "merge-cells" | "unmerge-cells") {
            let any = parts.iter().map(|r| self.merging(id == "merge-cells", *r));
            let any = any.reduce(Result::or).unwrap_or(Ok(()));
            return match id {
                "merge-cells" => Err("Only cells next to each other can become one."),
                _ => any.map(|()| None),
            };
        }
        let Some(edit) = self.restructuring_range(id, self.structure_range())? else {
            return Ok(None);
        };
        if self.runs(edit.cols).len() < 2 {
            return Ok(Some(vec![edit]));
        }
        let parts = parts.into_iter().rev();
        let edits = parts.map(|r| self.restructuring_range(id, r));
        let edits = edits.filter_map(Result::transpose);
        let edits = edits.collect::<Result<Vec<_>, _>>()?;
        self.has_room(edit.cols, edits.iter().map(|edit| edit.count).sum())?;
        Ok(Some(edits))
    }

    /// Whether the active table can have so many more or fewer rows or columns.
    fn has_room(&self, cols: bool, count: i64) -> Result<(), &'static str> {
        let table = &self.tables[self.active.0];
        let new_length = i64::from(if cols { table.cols } else { table.rows }) + count;
        if new_length < 1 {
            return Err("A table needs at least one row and one column.");
        }
        if cols && new_length > i64::from(MAX_TABLE_COLS) {
            return Err("This table would exceed the column limit.");
        }
        if cols && count > i64::from(self.free_columns()) {
            return Err("This canvas has no room for that many more columns.");
        }
        if !cols && new_length > i64::from(MAX_TABLE_ROWS) {
            return Err("This table would exceed the row limit.");
        }
        Ok(())
    }

    pub(super) fn restructuring_range(
        &self,
        id: &str,
        r: Rect,
    ) -> Result<Option<Splice>, &'static str> {
        let (w, h) = (i64::from(r.cols()), i64::from(r.rows()));
        let table = &self.tables[self.active.0];
        let (cols, at, count) = match id {
            "row-above" => (false, r.min.row, h),
            // Nothing goes under a footer.
            "row-below" if table.is_footer(r.max.row) => (false, r.max.row, h),
            "row-below" => (false, r.max.row + 1, h),
            "col-left" => (true, r.min.col, w),
            "col-right" => (true, r.max.col + 1, w),
            "delete-rows" if self.whole_body(r) => {
                if h == 1 && self.emptied(r).is_empty() {
                    return Err(
                        "One row stays above the totals, so that they have something to add up.",
                    );
                }
                (false, r.min.row + 1, 1 - h)
            }
            "delete-rows" => (false, r.min.row, -h),
            "delete-cols" => (true, r.min.col, -w),
            "move-cols-left" | "move-cols-right" | "move-rows-up" | "move-rows-down" => {
                self.move_destination(id)?;
                return Ok(None);
            }
            "merge-cells" | "unmerge-cells" => {
                self.merging(id == "merge-cells", r)?;
                return Ok(None);
            }
            _ => {
                if let Some((col, _)) = self.sorting(id)? {
                    self.sorted_rows(col)?;
                }
                return Ok(None);
            }
        };
        let hidden = match cols {
            true => table.hidden_cols.range(r.min.col..=r.max.col).next(),
            false => table.hidden_rows.range(r.min.row..=r.max.row).next(),
        };
        if count < 0 && hidden.is_some() {
            return Err("Show what is hidden before deleting a range that contains it.");
        }
        if !cols && count < 0 && (r.min.row..=r.max.row).any(|row| !table.row_shown(row)) {
            return Err("Clear the filter before deleting a range containing hidden rows.");
        }
        if !cols && count < 0 && table.folds(r) {
            return Err("Expand the groups in the selection before deleting its rows.");
        }
        self.has_room(cols, count)?;
        Ok(Some(Splice { cols, at, count }))
    }

    pub(super) fn change_structure(&mut self, id: &str) -> Result<(), &'static str> {
        let edits = match self.several() {
            true => self.restructuring(id)?.unwrap_or_default(),
            false => vec![],
        };
        if edits.len() < 2 {
            return self.change_structure_range(id, self.structure_range());
        }
        let cols = edits[0].cols;
        let (i, runs, parts) = (self.active.0, self.runs(cols), self.structure_ranges());
        let before = (self.tables.clone(), self.charts.clone());
        let place = (self.active, self.far, self.moves.len(), self.heading());
        for r in parts.into_iter().rev() {
            if let Err(message) = self.change_structure_range(id, r) {
                (self.tables, self.charts) = before;
                (self.active, self.far) = (place.0, place.1);
                self.moves.truncate(place.2);
                self.headed = place.3;
                self.results.again(&self.tables);
                self.refresh();
                return Err(message);
            }
        }
        if edits[0].count > 0 {
            // Each part goes down or to the right by what came before it.
            let mut new = 0;
            let parts = runs.iter().map(|&[first, last]| {
                let part = first + new..=last + new;
                new += last - first + 1;
                part
            });
            self.select_parts(i, cols, &parts.collect::<Vec<_>>());
        }
        Ok(())
    }

    pub(super) fn change_structure_range(&mut self, id: &str, r: Rect) -> Result<(), &'static str> {
        if self.tables[self.active.0].locked {
            return Err(super::locks::LOCKED);
        }
        let Some(splice) = self.restructuring_range(id, r)? else {
            if let Some((col, descending)) = self.sorting(id)? {
                self.sort_rows(col, descending)?;
            }
            return Ok(());
        };
        let Splice { cols, at, count } = splice;
        let table = &self.tables[self.active.0];
        let length = if cols { table.cols } else { table.rows };
        let new_length = i64::from(length) + count;
        let above_footer = !cols && count > 0 && table.is_footer(at);
        let above_all = !cols
            && count > 0
            && at == u32::from(table.sheet.header)
            && table.closing_row().is_some_and(|row| row > at);
        let (kept, emptied) = match id == "delete-rows" && self.whole_body(r) {
            true => (Some(r.min.row), self.emptied(r)),
            false => (None, vec![]),
        };
        // New rows are in the same group as the selected one.
        let body = table.body();
        let beside = if id == "row-below" && r.max.row < body.start {
            body.start
        } else if id == "row-below" {
            r.max.row
        } else {
            r.min.row
        };
        let beside = Some(beside).filter(|row| !cols && count > 0 && body.contains(row));
        // The row or column that takes the place of a deleted one is an ordinary one.
        let footer = table.footer && (cols || count > 0 || !table.is_footer(r.max.row));
        let header_col = table.header_col && (!cols || count > 0 || at > 0);
        if count != 0 {
            // Another row can take the place of the header.
            let on = [table.sheet.header, header_col, footer];
            let rows = if cols { table.rows } else { new_length as u32 };
            table.keeps_parts(&[splice], on, rows)?;
            self.splice(splice);
        }
        let table = &mut self.tables[self.active.0];
        for (at, cell) in emptied {
            table.sheet.put(at, cell);
        }
        (table.footer, table.header_col) = (footer, header_col);
        if cols {
            table.cols = new_length as u32;
        } else {
            table.rows = new_length as u32;
        }
        if above_footer {
            self.stretch_footer(self.active.0, at, at, count as u32);
        }
        if above_all {
            let last = self.tables[self.active.0].rows - 2;
            self.rewrite_totals(self.active.0, |input, name| {
                names::stretched_up(input, name, at, count as u32, last)
            });
        }
        if !cols && count > 0 {
            let count = count as u32;
            self.go_on(self.active.0, at, count);
            if let Some(beside) = beside {
                let beside = beside + if beside >= at { count } else { 0 };
                self.tables[self.active.0].join_group(at..at + count, beside);
            }
        }
        let table = &mut self.tables[self.active.0];
        if cols && count > 0 {
            table.dress_columns(at, count as u32);
        }
        if count < 0 || kept.is_some() {
            let mut active = self.active.1;
            if cols {
                active.col = at;
            } else {
                active.row = kept.unwrap_or(at);
            }
            self.active.1 = table.clamp(active);
            self.far = None;
        }
        self.recalculate();
        Ok(())
    }

    /// Whether these are all the rows above the totals. One of them stays when they are deleted:
    /// the totals, a chart and the formulas of new entries need it.
    pub(super) fn whole_body(&self, r: Rect) -> bool {
        let table = &self.tables[self.active.0];
        r.min.row == u32::from(table.sheet.header) && table.closing_row() == Some(r.max.row + 1)
    }

    /// The cells of the row that stays which change: it only keeps the formulas that all rows have.
    fn emptied(&self, r: Rect) -> Vec<(Pos, Cell)> {
        let table = &self.tables[self.active.0];
        let rows: Vec<_> = (r.min.row..=r.max.row).take(2).collect();
        let formulas = table.shared(&rows);
        let cells = (0..table.cols).map(|col| Pos::new(col, r.min.row));
        cells
            .filter_map(|at| {
                let mut cell = table.sheet.cell(at)?.clone();
                let formula = formulas.iter().any(|(p, _)| *p == at);
                let typed = !cell.input.is_empty() && !formula;
                if typed {
                    cell.input = Default::default();
                }
                (typed || cell.note.take().is_some()).then_some((at, cell))
            })
            .collect()
    }

    /// Adds rows at the end of a table, or above its footer, whose totals then cover them.
    pub(super) fn add_rows(&mut self, i: usize, count: u32) {
        let last = self.tables[i].rows - 1;
        if self.make_rows(i, count) {
            self.stretch_footer(i, last, last, count);
        }
    }

    /// Adds rows at the end of a table and says whether a footer went down for them.
    pub(super) fn make_rows(&mut self, i: usize, count: u32) -> bool {
        let table = &self.tables[i];
        let last = table.rows - 1;
        if table.is_footer(last) {
            let active = self.active;
            self.active.0 = i;
            self.splice(Splice {
                cols: false,
                at: last,
                count: count.into(),
            });
            self.active = active;
            self.tables[i].rows += count;
            self.go_on(i, last, count);
            if active.0 == i {
                self.following(|p| {
                    let corners = std::iter::once(&mut p.active.1).chain(&mut p.far);
                    for corner in corners.filter(|corner| corner.row == last) {
                        corner.row += count;
                    }
                });
            }
            return true;
        }
        self.tables[i].rows += count;
        self.go_on(i, last + 1, count);
        false
    }

    /// Totals in a footer also cover `count` new rows from `first` on, if they covered those
    /// above them. `below` is the row below the last one that had something in it.
    pub(super) fn stretch_footer(&mut self, i: usize, below: u32, first: u32, count: u32) {
        self.rewrite_totals(i, |input, name| {
            names::stretched(input, name, below, first, count)
        });
    }

    fn rewrite_totals(&mut self, i: usize, rewrite: impl Fn(&str, &str) -> String) {
        let Table {
            sheet, name, rows, ..
        } = &mut self.tables[i];
        let footer = *rows - 1;
        let row = (0..sheet.used().0).map(|col| Pos::new(col, footer));
        for pos in row.collect::<Vec<_>>() {
            if let Some(cell) = sheet.cell(pos).filter(|cell| cell.is_formula()) {
                let input = rewrite(&cell.input, name);
                sheet.enter(pos, &input);
            }
        }
    }

    pub(super) fn splice(&mut self, edit: Splice) {
        self.splice_all(&[edit]);
    }

    /// Moves what a table has besides its cells.
    fn splice_around(&mut self, edit: Splice) {
        let target = self.active.0;
        self.moves.push((
            self.tables[target].id,
            super::clipboard::CellMove::Splice(edit),
        ));
        self.reshaped += u64::from(edit.cols);
        self.splice_merges(target, edit);
        self.splice_charts(target, edit);
        self.tables[target].splice_rules(edit);
        if !edit.cols {
            let heights = std::mem::take(&mut self.tables[target].heights).into_iter();
            let moved = heights.filter_map(|(row, h)| Some((edit.moved(row)?, h)));
            self.tables[target].heights = moved.collect();
            self.tables[target].carry_groups(|row| edit.moved(row));
        }
        if edit.cols {
            let table = &mut self.tables[target];
            table.filter = (table.filter.take()).and_then(|filter| filter.moved(|c| edit.moved(c)));
            let sort = std::mem::take(&mut table.sort).into_iter();
            let moved = sort.filter_map(|(col, down)| Some((edit.moved(col)?, down)));
            table.sort = moved.collect();
            table.categories.moved(|col| edit.moved(col));
        }
        self.splice_pivots(target, edit);
        let Table {
            hidden_rows,
            hidden_cols,
            ..
        } = &mut self.tables[target];
        let hidden = if edit.cols { hidden_cols } else { hidden_rows };
        *hidden = hidden.iter().filter_map(|&n| edit.moved(n)).collect();
    }

    /// Makes several edits of one table, each of what the ones before it left. It goes through the
    /// formulas only once, which is what takes long.
    pub(super) fn splice_all(&mut self, edits: &[Splice]) {
        for &edit in edits {
            self.splice_around(edit);
        }
        let target = self.active.0;
        let name = self.tables[target].name.clone();
        for (i, table) in self.tables.iter_mut().enumerate() {
            let local = i == target;
            // Sheet::splice_all moves cells, widths and ordinary references. It
            // doesn't know qualifiers, so rewrite those formulas from their
            // original inputs and restore them at their new addresses.
            let qualified: Vec<_> = table
                .sheet
                .cells()
                .iter()
                .filter(|(_, cell)| cell.is_formula() && cell.input.contains("::"))
                .filter_map(|(&pos, cell)| {
                    let pos = match local {
                        true => edits
                            .iter()
                            .try_fold(pos, |pos, edit| edit.moved_pos(pos))?,
                        false => pos,
                    };
                    let input = names::spliced(&cell.input, &name, local, edits);
                    (local || input != *cell.input).then_some((pos, input))
                })
                .collect();
            if local {
                table.sheet.splice_all(edits);
            }
            for (pos, input) in qualified {
                table.sheet.enter(pos, &input);
            }
        }
    }

    /// The column a command sorts by, and whether it is from Z to A. None for other commands.
    fn sorting(&self, id: &str) -> Result<Option<(u32, bool)>, &'static str> {
        let (way, col) = match id.split_once(':') {
            Some((way, col)) => (way, col.parse().map_err(|_| "Choose a column to sort by.")),
            None => (id, Ok(self.active.1.col)),
        };
        match way {
            "sort-up" | "sort-down" => Ok(Some((col?, way == "sort-down"))),
            _ => Ok(None),
        }
    }

    /// The cells a sort by this column puts in order, or why it can't.
    fn sorted_rows(&self, col: u32) -> Result<Rect, &'static str> {
        let (i, active) = self.active;
        let table = &self.tables[i];
        let sheet = &table.sheet;
        let mut r = self.structure_range();
        let [columns, rows] = self.whole();
        if self.several() {
            if !columns {
                return Err("Select rows next to each other to sort them.");
            }
            // It is about whole rows, whatever other columns are selected.
            if self.taken(true)(col) {
                (r.min.col, r.max.col) = (col, col);
            }
        }
        if !(r.min.col..=r.max.col).contains(&col) {
            return Err("Choose a column in the selection.");
        }
        let all = Rect::new(Pos::new(0, r.min.row), Pos::new(table.cols - 1, r.max.row));
        // A single column heading sorts complete rows, and so do row headings, with what is hidden
        // in them. A multi-column rectangle leaves its neighbours in place, as in the original grid.
        let mut region = if rows && r.rows() > 1 {
            table.sort_within(all)
        } else if r.rows() > 1 && r.cols() > 1 {
            table.sort_within(r)
        } else if columns && table.rows > 1 {
            table.sort_within(Rect::new(
                Pos::new(0, 0),
                Pos::new(table.cols - 1, table.rows - 1),
            ))
        } else {
            let row = active.row.max(u32::from(sheet.header));
            table
                .sort_region(Pos::new(col, row))
                .and_then(|r| table.sort_within(r))
        }
        .ok_or("Select at least two rows of data to sort.")?;
        let visible = columns
            && table
                .visible_cols()
                .all(|c| (r.min.col..=r.max.col).contains(&c));
        if rows || r.cols() == 1 || self.far.is_none() || visible {
            region.min.col = 0;
            region.max.col = table.cols - 1;
        }
        match table.sortable(region).nth(1) {
            Some(_) => Ok(region),
            None => Err("Select at least two visible rows of data to sort."),
        }
    }

    fn sort_rows(&mut self, col: u32, descending: bool) -> Result<(), &'static str> {
        let by = [(col, descending)];
        let i = self.active.0;
        if self.tables[i].categorized() && self.category_of(i, col).is_some() {
            return self.sort_groups(i, &by);
        }
        let region = self.sorted_rows(col)?;
        self.reorder(region, &by)
    }

    /// Sorts the rows inside their groups. Where a column is also a category, its groups turn.
    fn sort_groups(&mut self, i: usize, by: &[(u32, bool)]) -> Result<(), &'static str> {
        let turn = |c: &mut Categories| {
            for (col, descending) in by {
                let levels = c.levels.iter_mut().filter(|level| level.col == *col);
                levels.for_each(|level| level.descending = *descending);
            }
        };
        self.categorize_by(i, turn, by)
    }

    /// The cells below the header that a sort of the whole table puts in order.
    pub(super) fn all_rows(&self) -> Option<Rect> {
        let table = &self.tables[self.active.0];
        let last = Pos::new(table.cols - 1, table.rows - 1);
        let mut region = table.sort_within(Rect::new(Pos::new(0, 0), last))?;
        region.min.col = 0;
        region.max.col = table.cols - 1;
        table.sortable(region).nth(1).map(|_| region)
    }

    /// Sorts the table by its list of columns.
    pub(super) fn sort_table(&mut self) -> Result<(), &'static str> {
        let by: Vec<_> = self.tables[self.active.0]
            .sort_keys()
            .map(|(_, key)| key)
            .collect();
        let region = self.all_rows();
        let region = region.ok_or("There are no two rows of data to sort.")?;
        if self.tables[self.active.0].categorized() {
            return self.sort_groups(self.active.0, &by);
        }
        self.reorder(region, &by)
    }

    /// Puts the visible rows of a region in order by its columns, the first one first.
    fn reorder(&mut self, region: Rect, by: &[(u32, bool)]) -> Result<(), &'static str> {
        let i = self.active.0;
        let table = &self.tables[i];
        if self.google.is_some() && table.sheet_id.is_some() {
            return Err(LINKED);
        }
        table.can_sort(region)?;
        // Sort on the calculated values before moving any cells.
        let visible: Vec<_> = table.sortable(region).collect();
        let mut order = visible.clone();
        self.sort_by(i, &mut order, by);
        if table.categorized() {
            // Only among the rows of its group.
            order.sort_by_key(|row| table.group_of(*row).map(|group| group.rows.start));
        }
        let mapping: BTreeMap<_, _> = order.into_iter().zip(visible).collect();
        let changes = self.rewritten(i, |input, local| {
            names::reordered(input, &table.name, local, table.cols, region, &mapping)
        });
        let changes = changes.ok_or(
            "Sorting could separate a formula’s ranges. Select a different range to sort.",
        )?;
        if !self.put_rows(i, region, &mapping, changes) {
            return Err("Sorting would change which rows count as data. Choose a different order.");
        }
        self.recalculate();
        Ok(())
    }

    /// Puts rows in order by the values of some columns, the first one first. Ties stay as they are,
    /// and blanks come last in either direction.
    pub(super) fn sort_by(&self, i: usize, rows: &mut [u32], by: &[(u32, bool)]) {
        let values = |row: &u32| {
            let cells = by.iter().map(|(col, _)| Pos::new(*col, *row));
            let values = cells.map(|at| self.results.value(i, at));
            (*row, values.collect::<Vec<_>>())
        };
        let values: BTreeMap<_, _> = rows.iter().map(values).collect();
        rows.sort_by(|a, b| {
            let empty = |v: &Value| *v == Value::Empty;
            let each = by.iter().zip(values[a].iter().zip(&values[b]));
            let each = each.map(|((_, descending), (a, b))| {
                empty(a).cmp(&empty(b)).then_with(|| match descending {
                    true => b.compare(a),
                    false => a.compare(b),
                })
            });
            each.fold(Ordering::Equal, Ordering::then)
        });
    }

    /// The formulas of each table that change when cells of table `i` do, or none if one of them
    /// can't follow. `rewrite` gets a formula, and whether it is in that table itself.
    pub(super) fn rewritten(
        &self,
        i: usize,
        rewrite: impl Fn(&str, bool) -> Option<String>,
    ) -> Option<Vec<HashMap<Pos, String>>> {
        let tables = self.tables.iter().enumerate();
        let changes = tables.map(|(j, other)| {
            let sheet = &other.sheet;
            sheet.rewritten_formulas(|input| rewrite(input, i == j))
        });
        changes.collect()
    }

    /// Moves the rows of a region to where `mapping` says, with the formulas that follow them. The
    /// canvas has to be recalculated afterwards. False, and nothing changes, if a row of totals
    /// would no longer close the table, or another one would.
    pub(super) fn put_rows(
        &mut self,
        i: usize,
        region: Rect,
        mapping: &BTreeMap<u32, u32>,
        changes: Vec<HashMap<Pos, String>>,
    ) -> bool {
        let table = &self.tables[i];
        let before = table.sheet.clone();
        // Nothing of these rows stays behind.
        let rows = Rect::new(
            Pos::new(0, region.min.row),
            Pos::new(table.cols - 1, region.max.row),
        );
        let whole = before.filled(rows).iter().all(|at| region.contains(*at));
        let heights = table.heights.clone();
        let mut next = table.clone();
        for (&from, &to) in mapping.iter().filter(|(from, to)| from != to) {
            // A row that moves as a whole keeps its height.
            if whole {
                match heights.get(&from) {
                    Some(height) => next.heights.insert(to, *height),
                    None => next.heights.remove(&to),
                };
            }
            for c in region.min.col..=region.max.col {
                let mut cell = before.cell(Pos::new(c, from)).cloned().unwrap_or_default();
                if let Some(input) = changes[i].get(&Pos::new(c, from)) {
                    cell.input = input.clone().into();
                }
                next.sheet.put(Pos::new(c, to), cell);
            }
        }
        next.merges = table.merges.map(|area| {
            let row = |row| mapping.get(&row).copied().unwrap_or(row);
            Some(match region.contains(area.min) {
                true => Rect::new(
                    Pos::new(area.min.col, row(area.min.row)),
                    Pos::new(area.max.col, row(area.max.row)),
                ),
                false => area,
            })
        });
        for (at, input) in &changes[i] {
            if !region.contains(*at) || mapping.get(&at.row).is_none_or(|to| *to == at.row) {
                let mut cell = next.sheet.cell(*at).cloned().unwrap_or_default();
                cell.input = input.clone().into();
                next.sheet.put(*at, cell);
            }
        }
        let closing = table.closing_row();
        if closing.map(|row| *mapping.get(&row).unwrap_or(&row)) != next.closing_row() {
            return false;
        }
        let mut moved = mapping
            .iter()
            .filter(|(from, to)| from != to)
            .map(|(&row, _)| row);
        if let Some(first) = moved.next() {
            let last = moved.next_back().unwrap_or(first);
            let area = Rect::new(
                Pos::new(region.min.col, first),
                Pos::new(region.max.col, last),
            );
            self.moves
                .push((next.id, super::clipboard::CellMove::Sorted(area)));
        }
        next.carry_groups(|row| Some(*mapping.get(&row).unwrap_or(&row)));
        self.tables[i] = next;
        for (j, changes) in changes.into_iter().enumerate().filter(|(j, _)| *j != i) {
            for (at, input) in changes {
                let sheet = &mut self.tables[j].sheet;
                let mut cell = sheet.cell(at).cloned().unwrap_or_default();
                cell.input = input.into();
                sheet.put(at, cell);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::Table;
    use crate::engine::Sheet;
    use crate::engine::sheet::DEFAULT_COL_WIDTH;

    const A1: Pos = Pos::new(0, 0);
    const B2: Pos = Pos::new(1, 1);

    fn pair() -> Project {
        let tables = ["Bob's sales", "A1"].map(|name| Table::new(name, Sheet::default()));
        Project::new("Test".into(), tables.into())
    }

    #[test]
    fn columns_move_widths_and_only_their_own_references() {
        let mut p = pair();
        p.tables[0].sheet.set_width(1, 213.0);
        p.tables[0].sheet.enter(B2, "7");
        p.tables[0].sheet.enter(Pos::new(2, 1), "=B2+A1::B2");
        p.tables[1].sheet.enter(B2, "5");
        p.tables[1].sheet.enter(A1, "='Bob''s sales'::$B$2+B2");
        p.active = (0, B2);
        p.change_structure("col-left").unwrap();
        assert_eq!(p.tables[0].cols, 5);
        assert_eq!(p.tables[0].sheet.width(1), DEFAULT_COL_WIDTH);
        assert_eq!(p.tables[0].sheet.width(2), 213.0);
        assert_eq!(p.tables[0].sheet.input(Pos::new(3, 1)), "=C2+A1::B2");
        assert_eq!(p.tables[1].sheet.input(A1), "='Bob''s sales'::$C$2+B2");
        assert_eq!(p.results.display(1, A1), "12");
        p.active = (0, Pos::new(2, 1));
        p.change_structure("delete-cols").unwrap();
        assert_eq!(p.tables[0].sheet.input(Pos::new(2, 1)), "=#REF!+A1::B2");
        assert_eq!(p.results.display(1, A1), "#REF!");
    }

    #[test]
    fn several_edits_at_once_are_the_same_as_one_after_the_other() {
        let row = |at, count| Splice {
            cols: false,
            at,
            count,
        };
        let edits = [row(7, -2), row(4, -1), row(1, 2), row(2, -2)];
        let formulas = [
            "=SUM(B2:B9)",
            "=B$5+A1::B5",
            "=SUM(B9:B2, 'Bob''s sales'::B8:B9)",
            "=B7&B8&B1",
        ];
        let [mut together, mut each] = [pair(), pair()];
        for p in [&mut together, &mut each] {
            for (n, input) in formulas.iter().enumerate() {
                for (table, row) in [(0, n), (0, n + 6), (1, n)] {
                    p.tables[table].sheet.enter(Pos::new(2, row as u32), input);
                }
            }
        }
        together.splice_all(&edits);
        edits.into_iter().for_each(|edit| each.splice(edit));
        for (a, b) in together.tables.iter().zip(&each.tables) {
            assert_eq!(a.sheet.cells(), b.sheet.cells());
        }
        assert_eq!(together.tables[0].sheet.cells().len(), 5);
    }

    #[test]
    fn merged_cells_follow_when_scattered_rows_go_at_once() {
        // From the last to the first, as scattered rows are deleted.
        let edits = [(7, -2), (4, -1), (1, -1)].map(|(at, count)| Splice {
            cols: false,
            at,
            count,
        });
        let pos = |at: &str| {
            let row: u32 = at[1..].parse().unwrap();
            Pos::new(u32::from(at.as_bytes()[0] - b'A'), row - 1)
        };
        let [mut together, mut each] = [pair(), pair()];
        for p in [&mut together, &mut each] {
            let t = &mut p.tables[0];
            (t.cols, t.rows) = (4, 12);
            for (n, area) in ["B2:C3", "B5:B6", "B7:B9", "C8:C9"].iter().enumerate() {
                let (min, max) = area.split_once(':').unwrap();
                let area = Rect::new(pos(min), pos(max));
                t.sheet.enter(area.min, &format!("merged {n}"));
                t.sheet
                    .enter(Pos::new(3, area.min.row), &format!("={}", area.min));
                t.merge(area);
            }
        }
        together.splice_all(&edits);
        edits.into_iter().for_each(|edit| each.splice(edit));
        let [a, b] = [&together, &each].map(|p| &p.tables[0]);
        assert_eq!((&a.merges, a.sheet.cells()), (&b.merges, b.sheet.cells()));
        let inputs = ["B2", "B4", "B5", "C5"].map(|at| a.sheet.input(pos(at)));
        assert_eq!(inputs, ["merged 0", "merged 1", "merged 2", ""]);
    }

    #[test]
    fn multi_row_edits_follow_ranges_and_clamp_the_selection() {
        let mut p = pair();
        p.tables[1].sheet.enter(A1, "=SUM('Bob''s sales'::B2:B6)");
        p.active = (0, Pos::new(1, 3));
        p.far = Some(B2);
        p.change_structure("row-below").unwrap();
        assert_eq!(p.tables[0].rows, 9);
        assert_eq!(p.tables[1].sheet.input(A1), "=SUM('Bob''s sales'::B2:B9)");
        p.far = Some(Pos::new(1, 8));
        p.change_structure("delete-rows").unwrap();
        assert_eq!(p.tables[0].rows, 3);
        assert_eq!(p.range(), Rect::cell(Pos::new(1, 2)));
        assert_eq!(p.tables[1].sheet.input(A1), "=SUM('Bob''s sales'::B2:B3)");
    }

    #[test]
    fn sort_keeps_header_total_and_neighbouring_columns_in_place() {
        let mut p = pair();
        p.tables[0].sheet.enter(B2, "7");
        let sheet = &mut p.tables[1].sheet;
        for (row, key) in ["Key", "3", "1", "2", "=SUM(B2:B4)"]
            .into_iter()
            .enumerate()
        {
            sheet.enter(Pos::new(1, row as u32), key);
        }
        sheet.enter(Pos::new(0, 1), "fixed");
        sheet.enter(Pos::new(2, 1), "=B2+'Bob''s sales'::$B2");
        p.active = (1, Pos::new(2, 4));
        p.far = Some(Pos::new(1, 0));
        p.recalculate();
        p.change_structure("sort-up:1").unwrap();
        let sheet = &p.tables[1].sheet;
        assert_eq!(sheet.input(Pos::new(1, 0)), "Key");
        assert_eq!(sheet.input(Pos::new(0, 1)), "fixed");
        assert_eq!(sheet.input(B2), "1");
        assert_eq!(sheet.input(Pos::new(2, 3)), "=B4+'Bob''s sales'::$B2");
        assert_eq!(p.results.value(1, Pos::new(2, 3)), Value::Num(10.0));
        assert_eq!(sheet.input(Pos::new(1, 4)), "=SUM(B2:B4)");
        p.active = (1, B2);
        p.far = None;
        p.change_structure("sort-down").unwrap();
        assert_eq!(p.tables[1].sheet.input(B2), "3");
        assert_eq!(
            p.tables[1].sheet.input(Pos::new(2, 1)),
            "=B2+'Bob''s sales'::$B2"
        );
    }

    #[test]
    fn impossible_edits_leave_the_table_intact() {
        let mut p = pair();
        p.tables[0].sheet.enter(A1, "keep");
        p.tables[0].cols = MAX_TABLE_COLS;
        p.tables[0].rows = MAX_TABLE_ROWS;
        p.far = Some(Pos::new(MAX_TABLE_COLS - 1, MAX_TABLE_ROWS - 1));
        for command in ["delete-rows", "delete-cols", "col-right", "row-above"] {
            assert!(p.change_structure(command).is_err());
        }
        assert_eq!(p.tables[0].sheet.input(A1), "keep");
        assert_eq!(p.tables[0].cols, MAX_TABLE_COLS);
        assert_eq!(p.tables[0].rows, MAX_TABLE_ROWS);
    }
}
