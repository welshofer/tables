//! Other apps see the displayed values as TSV. Within Tables we can also
//! preserve the original inputs, formulas and styles.

use super::layout::{MAX_TABLE_COLS, MAX_TABLE_ROWS};
use super::merged_blocks::{Block, flipped, repeated};
use super::merges::Merges;
use super::{Canvas, Project, Table, names};
use crate::actions;
use crate::engine::{Cell, Format, Pos, Rect, Sheet, Splice, Value, delimited, value};
use rune::Tx;
use std::collections::BTreeMap;
use uuid::Uuid;

mod reading;

const CUT_CHANGED: &str = "The cut cells changed. Cut them again to move them.";
const CUT_OFF: &str = "Show and select all of a merged cell to move it.";
const ONE_PLACE: &str = "Select one place to paste this.";
const COVERS: &str =
    "These formats would merge cells that have something in them. Merge the cells first.";

#[derive(Clone, Copy)]
pub(super) enum CellMove {
    Splice(Splice),
    Sorted(Rect),
}

impl CellMove {
    pub(super) fn inverse(self) -> Self {
        match self {
            Self::Splice(edit) => Self::Splice(Splice {
                count: -edit.count,
                ..edit
            }),
            sorted => sorted,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Paste {
    Cells,
    Values,
    Transposed,
    Formats,
}

const RANGE: &str = "Adjust the formula ranges before moving these cells.";
type Rects = Result<Option<Vec<Rect>>, &'static str>;
type Prepared = Result<(Project, [Vec<u32>; 2], Pos), &'static str>;

fn accepts_list(input: &str, span: &std::ops::Range<usize>) -> bool {
    matches!(
        input[..span.start].trim().to_ascii_uppercase().as_str(),
        "=SUM(" | "=AVERAGE(" | "=MIN(" | "=MAX(" | "=COUNT(" | "=COUNTA(" | "=PRODUCT("
    ) && input[span.end..].trim() == ")"
}

fn moved_ref(mut r: crate::engine::refs::Reference, rect: Rect) -> String {
    use crate::engine::refs::{Axis, Corner};
    let end = r.end.unwrap_or(r.start);
    let axis = |a: Option<Axis>, b: Option<Axis>, mut low, mut high| {
        if a.zip(b).is_some_and(|(a, b)| a.at > b.at) {
            (low, high) = (high, low);
        }
        let put = |old: Option<Axis>, at| {
            let abs = old.is_none_or(|a| a.abs);
            Some(Axis { at, abs })
        };
        (put(a, low), put(b, high))
    };
    let (a, b) = axis(r.start.col, end.col, rect.min.col, rect.max.col);
    let (c, d) = axis(r.start.row, end.row, rect.min.row, rect.max.row);
    r.start = Corner { col: a, row: c };
    r.end = Some(Corner { col: b, row: d }).filter(|end| *end != r.start);
    r.to_string()
}

pub(super) struct Clipboard {
    text: String,
    // Empty text alone cannot identify an internal copy.
    blank_copy: Option<Uuid>,
    project: usize,
    table: usize,
    source: (Uuid, Uuid),
    // Keep original numbers so relative references and cuts survive filters and hidden columns.
    cols: Vec<u32>,
    rows: Vec<u32>,
    // A formula may recalculate before Paste Values is requested.
    cells: Vec<(Cell, Value)>,
    /// Where each of them is from. What a partly hidden merged cell shows is in its first cell.
    from: Vec<Pos>,
    /// By their places in the lists.
    merges: Vec<Rect>,
    cut: bool,
    /// Whether some of the cells aren't where they were any more.
    moved: bool,
}

fn positions(cols: &[u32], rows: &[u32]) -> impl Iterator<Item = Pos> {
    rows.iter()
        .flat_map(move |&r| cols.iter().map(move |&c| Pos::new(c, r)))
}

/// A single cell goes into merged ones as they are. For places that belong to one, this has the
/// cell to write to, if it isn't for another place.
type Spots = BTreeMap<Pos, Option<Pos>>;

fn spots(table: &Table, [cols, rows]: Block<'_>) -> Spots {
    let merged = positions(cols, rows).filter(|at| !table.area(*at).is_single());
    merged.map(|at| (at, table.seen_at(at))).collect()
}

fn external_input(sheet: &mut Sheet, at: Pos, input: &str, kind: Paste) {
    if kind == Paste::Transposed && sheet.style(at).format != Format::Text {
        let (value, format) = value::mixed_fraction(input).map_or_else(
            || value::parse_literal(input),
            |(n, format)| (Value::num(n), format),
        );
        let mut cell = actions::constant(value, sheet, at);
        if format != Format::Auto {
            cell.style.format = format;
        }
        sheet.put(at, cell);
    } else {
        actions::paste_input(sheet, at, input, kind == Paste::Values);
    }
}

/// Whether the system clipboard still holds what was copied here.
pub(super) fn same_text(saved: &str, text: &str) -> bool {
    if text == saved {
        return true;
    }
    // The platform may change line endings or append a final newline.
    let text = text.replace("\r\n", "\n");
    let saved = saved.replace("\r\n", "\n");
    text == saved || text.strip_suffix('\n') == Some(saved.as_str())
}

impl Clipboard {
    /// Whether this is only one cell, which may be a merged one.
    fn is_one(&self) -> bool {
        let last = Pos::new(self.cols.len() as u32 - 1, self.rows.len() as u32 - 1);
        let all = Rect::new(Pos::new(0, 0), last);
        all.is_single() || self.merges == [all]
    }

    /// Only the first cell.
    fn first(&self) -> Self {
        Self {
            text: self.text.clone(),
            blank_copy: self.blank_copy,
            cols: vec![self.cols[0]],
            rows: vec![self.rows[0]],
            cells: vec![self.cells[0].clone()],
            from: vec![self.from[0]],
            merges: vec![],
            ..*self
        }
    }

    /// The merged cells of a table once this is in it. A single cell leaves them as they are. The
    /// table already has the rows that it gets above its footer.
    fn merges_in(
        &self,
        table: &Table,
        from_here: bool,
        block: Block<'_>,
        kind: Paste,
    ) -> Result<Merges, &'static str> {
        let merges = match from_here {
            true => table.merges.without(&self.origins()),
            false => table.merges.clone(),
        };
        let size = [self.cols.len(), self.rows.len()];
        if size == [1, 1] {
            return Ok(merges);
        }
        let new = match kind {
            Paste::Transposed => {
                let areas: Vec<_> = self.merges.iter().map(|area| flipped(*area)).collect();
                repeated(&areas, [size[1], size[0]], block)?
            }
            _ => repeated(&self.merges, size, block)?,
        };
        if kind == Paste::Formats {
            let sheet = &table.sheet;
            let covers = |area: &Rect| area.iter().skip(1).any(|at| !sheet.input(at).is_empty());
            if new.iter().any(covers) {
                return Err(COVERS);
            }
        }
        table.replacing(&merges, block, &new)
    }

    /// Where the merged cells of a cut were. They have no gaps.
    fn origins(&self) -> Vec<Rect> {
        let at = |p: Pos| Pos::new(self.cols[p.col as usize], self.rows[p.row as usize]);
        let areas = self.merges.iter();
        areas.map(|r| Rect::new(at(r.min), at(r.max))).collect()
    }

    /// Takes cut cells away.
    fn clear(&self, source: &mut Table) {
        for at in positions(&self.cols, &self.rows) {
            source.sheet.put(at, Cell::default());
        }
        source.merges = source.merges.without(&self.origins());
    }

    fn copied_footer(&self, source: &Table, at: Pos) -> Option<String> {
        let cell = source.sheet.cell(at).filter(|c| c.is_formula())?;
        let expr = names::local_expression(&cell.input, &source.name)?;
        if !crate::engine::closing::above(&expr, at) {
            return None;
        }
        let crate::engine::parse::Expr::Call(name, _) = expr else {
            return None;
        };
        let col = self.cols.binary_search(&at.col).ok()? as u32;
        let mut args = vec![];
        for span in names::references(&cell.input) {
            let r = span.reference.rect();
            let mut rows = self
                .rows
                .iter()
                .enumerate()
                .filter(|(_, row)| (r.min.row..=r.max.row).contains(*row));
            let Some((first, _)) = rows.next() else {
                continue;
            };
            let last = rows.next_back().map_or(first, |(last, _)| last);
            let rect = Rect::new(Pos::new(col, first as u32), Pos::new(col, last as u32));
            let text = moved_ref(span.reference, rect);
            args.push(if rect.is_single() && !text.contains(':') {
                format!("{text}:{text}")
            } else {
                text
            });
        }
        Some(format!(
            "={name}({})",
            if args.is_empty() {
                "#REF!".into()
            } else {
                args.join(",")
            }
        ))
    }

    fn mapped(&self, rect: Rect, [cols, rows]: [&[u32]; 2], size: [usize; 2]) -> Rects {
        let bounds = |old: &[u32], low, high| {
            old.partition_point(|n| *n < low)..old.partition_point(|n| *n <= high)
        };
        let xs = &cols[bounds(&self.cols, rect.min.col, rect.max.col)];
        let ys = &rows[bounds(&self.rows, rect.min.row, rect.max.row)];
        if xs.is_empty() || ys.is_empty() {
            return Ok(None);
        }
        if xs.len() != size[0] || ys.len() != size[1] {
            return Err(RANGE);
        }
        let mut out = vec![];
        for y in ys.chunk_by(|a, b| *a + 1 == *b) {
            for x in xs.chunk_by(|a, b| *a + 1 == *b) {
                out.push(Rect::new(
                    Pos::new(x[0], y[0]),
                    Pos::new(*x.last().unwrap(), *y.last().unwrap()),
                ));
            }
        }
        Ok(Some(out))
    }

    fn following(
        &self,
        p: &Project,
        draft: &mut Project,
        to: (usize, [&[u32]; 2]),
    ) -> Result<(), &'static str> {
        let (target, [cols, rows]) = to;
        let name = draft.tables[target].name.clone();
        for (owner, table) in draft.tables.iter_mut().enumerate() {
            let prefix = if owner == target {
                String::new()
            } else {
                names::qualifier(&name)
            };
            let before = table.sheet.clone();
            for (&at, cell) in before.cells().iter().filter(|(_, c)| c.is_formula()) {
                let input: &str = &cell.input;
                let mut out = input.to_owned();
                let hits = |axis: &[u32], low, high| axis.iter().any(|n| (low..=high).contains(n));
                let reads = p.results.implicit(&p.tables, (owner, self.table), input);
                if reads.iter().any(|r| {
                    hits(&self.cols, r.min.col, r.max.col) && hits(&self.rows, r.min.row, r.max.row)
                }) {
                    return Err("This move needs different formulas for a total or lookup.");
                }
                for r in names::references(input).into_iter().rev() {
                    if r.source(&p.tables, owner) != Some(self.table) {
                        continue;
                    }
                    let raw = r.reference.rect();
                    if !hits(&self.cols, raw.min.col, raw.max.col)
                        || !hits(&self.rows, raw.min.row, raw.max.row)
                    {
                        continue;
                    }
                    let (_, rect) = r.target(&p.tables, owner).ok_or(RANGE)?;
                    let size = [rect.cols() as usize, rect.rows() as usize];
                    let Some(mapped) = self.mapped(rect, [cols, rows], size)? else {
                        continue;
                    };
                    if mapped.len() > 1 && !accepts_list(input, &r.span) {
                        return Err(RANGE);
                    }
                    let list = mapped
                        .into_iter()
                        .map(|rect| format!("{prefix}{}", moved_ref(r.reference, rect)))
                        .collect::<Vec<_>>()
                        .join(",");
                    out.replace_range(r.span, &list);
                }
                let mut cell = cell.clone();
                cell.input = out.into();
                table.sheet.put(at, cell);
            }
        }
        let shadow = &draft.tables[target];
        let source = &p.tables[self.table];
        for c in draft
            .charts
            .iter_mut()
            .filter(|c| c.table == self.table && !c.unlinked)
        {
            let [xs, ys] = source.axes(c.range);
            let Some(mapped) = self
                .mapped(c.range, [cols, rows], [xs.len(), ys.len()])
                .map_err(|_| "Move the chart’s whole plotted range together.")?
            else {
                continue;
            };
            let rect = Rect::new(mapped[0].min, mapped.last().unwrap().max);
            let (first, last) = (ys[0], *ys.last().unwrap());
            let header = first == 0 && source.sheet.header;
            let footer = c.range.rows() > 1 && source.is_footer(last);
            if header != (rect.min.row == 0 && shadow.sheet.header)
                || footer != (rect.rows() > 1 && shadow.is_footer(rect.max.row))
            {
                return Err("Keep chart data in the same kind of rows: headers, body, or footer.");
            }
            let series = c
                .series
                .and_then(|n| self.cols.binary_search(&n).ok().map(|i| cols[i]));
            (c.table, c.range, c.series, c.whole) = (target, rect, series, [false; 2]);
        }
        Ok(())
    }

    fn prepare(&self, p: &Project, to: (usize, Pos), copy: bool) -> Prepared {
        let (i, at) = to;
        let t = &p.tables[i];
        if t.pivot.is_some() || t.filter.is_some() {
            return Err("Choose an editable table without a filter for these cells.");
        }
        let limit = MAX_TABLE_COLS.min(t.cols + p.free_columns());
        let mut cols = t.landing(at.col, limit, self.cols.len(), true);
        let mut rows = t.landing(at.row, MAX_TABLE_ROWS, self.rows.len(), false);
        if self.cells.len() == 1 && !t.area(at).is_single() {
            // One cell goes into the first of a merged one, whether that shows or not.
            let first = t.holder(at);
            (cols, rows) = (vec![first.col], vec![first.row]);
        }
        if cols.len() != self.cols.len() || rows.len() != self.rows.len() {
            return Err("The pasted cells would exceed the table size limit.");
        }
        let last = Pos::new(*cols.last().unwrap(), *rows.last().unwrap());
        if t.is_footer(t.rows - 1) && rows.len() > 1 && last.row >= t.rows - 1 {
            return Err("There isn’t enough room above the footer. Add rows first.");
        }
        let axes = [cols.as_slice(), rows.as_slice()];
        let merges = self.merges_in(t, !copy && self.table == i, axes, Paste::Cells)?;
        let mut draft = Project::bare(p.id, p.name.clone(), p.tables.clone());
        draft.charts = p.charts.clone();
        draft.grow(i, last.col + 1, last.row + 1);
        let blank = draft.tables[i].before_entry(rows.iter().copied());
        if !copy {
            self.clear(&mut draft.tables[self.table]);
        }
        let qualifier =
            (!copy && self.table != i).then(|| names::qualifier(&p.tables[self.table].name));
        let to = &mut draft.tables[i];
        let (sheet, spots) = (&mut to.sheet, Spots::new());
        let qualifier = qualifier.as_deref();
        self.write(sheet, axes, &spots, !copy, qualifier, Paste::Cells);
        to.adopt(merges, axes);
        draft.tables[i].after_entry(blank, |at| {
            cols.binary_search(&at.col).is_ok() && rows.binary_search(&at.row).is_ok()
        });
        if !copy {
            self.following(p, &mut draft, (i, axes))?;
        }
        Ok((draft, [cols, rows], last))
    }

    /// Whether copied cells changed places.
    fn check(&mut self, change: CellMove) {
        match change {
            CellMove::Splice(edit) => {
                let list = if edit.cols { &self.cols } else { &self.rows };
                self.moved |= list.iter().any(|n| edit.moved(*n) != Some(*n));
            }
            CellMove::Sorted(r) => {
                let meets = |list: &[u32], first, last| {
                    list.get(list.partition_point(|&n| n < first))
                        .is_some_and(|&n| n <= last)
                };
                self.moved |= meets(&self.cols, r.min.col, r.max.col)
                    && meets(&self.rows, r.min.row, r.max.row);
            }
        }
    }

    /// Whether cut cells are still there and can be seen.
    fn unchanged(&self, source: &Table) -> bool {
        let blank = Cell::default();
        !self.moved
            && positions(&self.cols, &self.rows).all(|p| source.in_grid(p))
            && self.merges == source.merged_in([&self.cols, &self.rows])
            && positions(&self.cols, &self.rows)
                .map(|p| source.sheet.cell(p).unwrap_or(&blank))
                .eq(self.cells.iter().map(|(cell, _)| cell))
    }

    fn write(
        &self,
        sheet: &mut Sheet,
        [cols, rows]: Block<'_>,
        spots: &Spots,
        moving: bool,
        qualifier: Option<&str>,
        kind: Paste,
    ) {
        let w = self.cols.len();
        let border_order = crate::engine::borders::next_order(sheet);
        let border_first =
            crate::engine::borders::first_order(self.cells.iter().map(|(c, _)| c.style));
        for (index, &row) in rows.iter().enumerate() {
            for (across, &c) in cols.iter().enumerate() {
                let p = Pos::new(c, row);
                let Some(p) = spots.get(&p).copied().unwrap_or(Some(p)) else {
                    continue;
                };
                let (source, col) = match kind {
                    Paste::Transposed => (across % self.rows.len(), index % w),
                    _ => (index % self.rows.len(), across % w),
                };
                let n = source * w + col;
                let (cell, value) = &self.cells[n];
                if kind == Paste::Formats {
                    let mut kept = sheet.cell(p).cloned().unwrap_or_default();
                    if kept.style.format == Format::Text
                        && cell.style.format != Format::Text
                        && !kept.input.is_empty()
                    {
                        kept.input = value::literal_text(&kept.input).into();
                    } else if kept.style.format != Format::Text
                        && cell.style.format == Format::Text
                        && let Some(text) = kept.input.strip_prefix('\'')
                    {
                        kept.input = text.into();
                    }
                    kept.style = cell.style;
                    crate::engine::borders::stamp(&mut kept.style, border_order, border_first);
                    sheet.put(p, kept);
                    continue;
                }
                if kind == Paste::Values {
                    sheet.put(p, actions::constant(value.clone(), sheet, p));
                    continue;
                }
                let mut cell = cell.clone();
                crate::engine::borders::stamp(&mut cell.style, border_order, border_first);
                if cell.is_formula() && !moving {
                    let dc = i64::from(p.col) - i64::from(self.from[n].col);
                    let dr = i64::from(p.row) - i64::from(self.from[n].row);
                    cell.input = names::shifted(&cell.input, dc, dr).into();
                } else if cell.is_formula()
                    && let Some(name) = qualifier
                {
                    // A formula moved into another table still reads its original inputs.
                    let mut input = cell.input.to_string();
                    for r in names::references(&input).into_iter().rev() {
                        if r.name.is_none() {
                            input.insert_str(r.span.start, name);
                        }
                    }
                    cell.input = input.into();
                }
                if cell.note.is_none() {
                    // What someone wrote about this place isn't pasted over by nothing.
                    cell.note = sheet.cell(p).and_then(|cell| cell.note.clone());
                }
                sheet.put(p, cell);
            }
        }
    }
}

impl Canvas {
    pub(super) fn invalidate_move(&mut self, cols: bool, [first, last]: [u32; 2]) {
        self.forget_object_source(self.project().tables[self.project().active.0].id);
        if let Some(c) = &mut self.clip
            && c.cut
            && (c.project, c.table) == (self.current, self.projects[self.current].active.0)
        {
            let list = if cols { &c.cols } else { &c.rows };
            c.moved |= list.iter().any(|n| (first..=last).contains(n));
        }
    }

    pub(super) fn cut_from(&self, table: usize) -> bool {
        self.clip
            .as_ref()
            .is_some_and(|c| c.cut && c.project == self.current && c.table == table)
    }

    pub(super) fn check_cut_moves(&mut self, edits: impl Iterator<Item = (Uuid, Uuid, CellMove)>) {
        if let Some(clip) = &mut self.clip {
            for (p, t, edit) in edits {
                if clip.source == (p, t) {
                    clip.check(edit);
                }
            }
        }
    }

    pub(super) fn copied_pivot_values(&self, table: usize) -> Clipboard {
        let project = self.project();
        let t = &project.tables[table];
        let cols: Vec<_> = if t.failed {
            vec![0]
        } else {
            t.visible_cols().collect()
        };
        let rows: Vec<_> = if t.failed {
            vec![0]
        } else {
            t.visible_rows().collect()
        };
        let cells = positions(&cols, &rows)
            .map(|p| {
                (
                    t.sheet.cell(p).cloned().unwrap_or_default(),
                    project.results.value(table, p),
                )
            })
            .collect();
        Clipboard {
            text: project.table_text(table, '\t'),
            blank_copy: None,
            project: self.current,
            table,
            source: (project.id, t.id),
            from: positions(&cols, &rows).collect(),
            cols,
            rows,
            cells,
            merges: vec![],
            cut: false,
            moved: false,
        }
    }

    /// Notices when cut cells have gone somewhere else since the last time, whoever added rows or
    /// columns before them. In their old place there could be the same formula by now.
    pub(super) fn check_cut(&mut self) {
        let Some(clip) = &mut self.clip else {
            self.projects.iter_mut().for_each(|p| p.moves.clear());
            return;
        };
        let source = self.projects.iter().enumerate().find_map(|(p, project)| {
            (project.id == clip.source.0)
                .then(|| project.tables.iter().position(|t| t.id == clip.source.1))
                .flatten()
                .map(|t| (p, t))
        });
        let Some((p, table)) = source else {
            self.clip = None;
            self.projects.iter_mut().for_each(|p| p.moves.clear());
            return;
        };
        (clip.project, clip.table) = (p, table);
        for project in &mut self.projects {
            for (table, edit) in project.moves.drain(..) {
                if let Some(clip) = &mut self.clip
                    && clip.source == (project.id, table)
                {
                    clip.check(edit);
                }
            }
        }
    }

    /// Check saved inputs only after content changes, not on every animation frame.
    pub(super) fn check_cut_cells(&mut self, reordered: Option<Uuid>) {
        if let Some(clip) = &mut self.clip
            && clip.cut
            && !clip.moved
        {
            let table = &self.projects[clip.project].tables[clip.table];
            clip.moved = reordered == Some(clip.source.0) || !clip.unchanged(table);
            if clip.moved {
                self.notice = Some(CUT_CHANGED);
            }
        }
    }

    /// What was copied from this table, one part for all that has nothing to see between it.
    pub(super) fn copied_ranges(&self, table: usize) -> Vec<Rect> {
        let clip = self
            .clip
            .as_ref()
            .filter(|clip| !clip.moved && (clip.project, clip.table) == (self.current, table));
        let Some(clip) = clip else { return vec![] };
        let t = &self.project().tables[table];
        let cols = |a: &u32, b: &u32| !(a + 1..*b).any(|col| t.col_visible(col));
        let rows = |a: &u32, b: &u32| !(a + 1..*b).any(|row| t.row_visible(row));
        let cols: Vec<_> = clip.cols.chunk_by(cols).collect();
        let parts = clip.rows.chunk_by(rows).flat_map(|rows| {
            cols.iter().map(|cols| {
                Rect::new(
                    Pos::new(cols[0], rows[0]),
                    Pos::new(cols[cols.len() - 1], rows[rows.len() - 1]),
                )
            })
        });
        parts.collect()
    }

    pub(super) fn cancel_copy_key(&mut self, ev: &rune::KeyEvent, tx: &mut Tx) -> bool {
        if ev.key != rune::Key::Escape
            || self.pressing
            || self.panning
            || self.resizing.is_some()
            || self.pull.is_some()
            || self.moving.is_some()
            || !self.drag_origins.is_empty()
        {
            return false;
        }
        let Some(clip) = self.clip.take() else {
            return false;
        };
        tx.announce(
            if clip.cut {
                "Cut cancelled."
            } else {
                "Copy cancelled."
            },
            rune::LiveRegion::Polite,
        );
        tx.instant();
        true
    }

    /// Whether the canvas has the clipboard, rather than a text field or something on top.
    pub(super) fn clipboard_active(&self, tx: &Tx) -> bool {
        #[cfg(target_os = "macos")]
        if self.google.open {
            return false;
        }
        !self.command_blocked()
            && (!tx.text_focused() || tx.focused() == Some("quick-query"))
            && self.editing.is_none()
    }

    fn cell_clipboard_active(&self, tx: &Tx) -> bool {
        self.clipboard_active(tx)
            && self.project().cells_selected()
            && self.project().active_visible()
    }

    fn selection_text(&self, separator: char) -> ([Vec<u32>; 2], String) {
        let project = self.project();
        let table = project.active.0;
        let t = &project.tables[table];
        // Rows or columns with others between them go side by side.
        let [col, row] = [project.taken(true), project.taken(false)];
        let rows: Vec<_> = t.visible_rows().filter(|&r| row(r)).collect();
        let cols: Vec<_> = t.visible_cols().filter(|&c| col(c)).collect();
        let lines = rows.iter().map(|&r| {
            let shown = |&c: &u32| project.shown_at(table, Pos::new(c, r));
            cols.iter().map(shown).collect()
        });
        let text = delimited::write(lines, separator);
        ([cols, rows], text)
    }

    pub(super) fn copy_csv(&mut self, tx: &mut Tx) {
        if self.cell_clipboard_active(tx) {
            self.clip = None;
            self.table_clip = None;
            tx.copy(self.selection_text(',').1);
        }
    }

    pub(super) fn copy(&mut self, cut: bool, tx: &mut Tx) {
        if !self.project().mixed.is_empty() {
            self.copy_mixed(cut, tx);
            return;
        }
        self.copy_cells(cut, true, tx);
    }

    fn selection_clip(&self, cut: bool) -> Option<Clipboard> {
        let project = self.project();
        let table = project.active.0;
        let source = &project.tables[table];
        let ([cols, rows], text) = self.selection_text('\t');
        if rows.is_empty() || cols.is_empty() {
            return None;
        }
        // Cells under a merged one have nothing but how they look.
        let from = positions(&cols, &rows).map(|p| source.seen_at(p).unwrap_or(p));
        let from: Vec<_> = from.collect();
        let cell = |p: &Pos| {
            let cell = source.sheet.cell(*p).cloned().unwrap_or_default();
            (cell, project.results.value(table, *p))
        };
        let mut clip = Clipboard {
            text,
            blank_copy: None,
            project: self.current,
            table,
            source: (project.id, source.id),
            cells: from.iter().map(cell).collect(),
            from,
            merges: source.merged_in([&cols, &rows]),
            cols,
            rows,
            cut,
            moved: false,
        };
        if project.several() && !cut {
            clip.close_gaps(project);
        }
        Some(clip)
    }

    pub(super) fn selection_table(&self) -> Option<Table> {
        // As with cut cells, all formulas are as they were.
        let clip = self.selection_clip(true)?;
        let p = self.project();
        let source = &p.tables[clip.table];
        let name = p.free_name(&format!("{} Selection", source.name));
        let mut table = Table::new(&name, Sheet::default());
        table.cols = clip.cols.len() as u32;
        table.rows = clip.rows.len() as u32;
        table.sheet.header = source.sheet.header && clip.rows[0] == 0;
        table.header_col = source.header_col && clip.cols[0] == 0;
        table.footer = source.footer && table.rows > 1 && *clip.rows.last()? + 1 == source.rows;
        table.freeze_row = source.freeze_row && clip.rows[0] == 0;
        table.freeze_col = source.freeze_col && clip.cols[0] == 0;
        table.show_title = source.show_title;
        (table.tint, table.design, table.banded, table.gridlines) =
            (source.tint, source.design, source.banded, source.gridlines);
        let cols: Vec<_> = (0..table.cols).collect();
        let rows: Vec<_> = (0..table.rows).collect();
        let block = [&cols[..], &rows[..]];
        let sheet = &mut table.sheet;
        clip.write(sheet, block, &Spots::new(), true, None, Paste::Cells);
        clip.settle(p, &mut table);
        table.adopt(clip.merges.iter().copied().collect(), block);
        // A footer by itself is an ordinary row, where a merged cell can't begin in the header.
        let parts = table.kinds(0);
        table.header_col &= table.merges.iter().all(|area| parts.keep(area));
        if let Some(closing) = source.closing_row()
            && let Ok(row) = clip.rows.binary_search(&closing)
        {
            for (col, &old) in clip.cols.iter().enumerate() {
                if let Some(input) = clip.copied_footer(source, Pos::new(old, closing)) {
                    let at = Pos::new(col as u32, row as u32);
                    let mut cell = table.sheet.cell(at).cloned().unwrap_or_default();
                    cell.input = input.into();
                    table.sheet.put(at, cell);
                }
            }
        }
        for (c, &old) in clip.cols.iter().enumerate() {
            if source.sheet.width(old) != crate::engine::sheet::DEFAULT_COL_WIDTH {
                table.sheet.set_width(c as u32, source.sheet.width(old));
            }
        }
        for (r, &old) in clip.rows.iter().enumerate() {
            if source.heights.contains_key(&old) || source.height(old) != super::view::CELL_H {
                table.heights.insert(r as u32, source.height(old));
            }
        }
        if !source.rules.is_empty() {
            let highlight = source.highlighter(&p.results, clip.table);
            for (n, old) in positions(&clip.cols, &clip.rows).enumerate() {
                let at = Pos::new(n as u32 % table.cols, n as u32 / table.cols);
                let Some(old) = source.seen_at(old) else {
                    continue;
                };
                let mut cell = table.sheet.cell(at).cloned().unwrap_or_default();
                highlight(
                    old,
                    &clip.cells[n].1,
                    &p.results.display(clip.table, old),
                    &mut cell.style,
                );
                table.sheet.put(at, cell);
            }
        }
        Some(table)
    }

    fn copy_cells(&mut self, cut: bool, system: bool, tx: &mut Tx) {
        if !self.cell_clipboard_active(tx) {
            return;
        }
        if cut && self.is_fixed(tx) {
            return;
        }
        // What was added before now has nothing to do with these cells.
        self.check_cut();
        let Some(mut clip) = self.selection_clip(cut) else {
            return;
        };
        let source = &self.project().tables[clip.table];
        if cut && !source.has_whole_cells([&clip.cols, &clip.rows]) {
            return self.refuse(CUT_OFF, tx);
        }
        if system {
            let mut html = self
                .project()
                .table_html(clip.table, &clip.cols, &clip.rows);
            clip.blank_copy = clip.text.is_empty().then(Uuid::new_v4);
            if let Some(id) = clip.blank_copy {
                html = Some(format!(
                    "<div data-tables-copy=\"{id}\">{}</div>",
                    html.unwrap_or_default()
                ));
            }
            tx.copy_text_or_html(clip.text.clone(), html);
        }
        self.clip = Some(clip);
        self.table_clip = None;
    }

    pub(super) fn transfer_cells(&mut self, to: (usize, Pos), copy: bool, tx: &mut Tx) {
        if !self.can_carry() {
            return self.refuse(
                "Clear filters and use a local editable table to move cells.",
                tx,
            );
        }
        let (source, from) = (self.project().active.0, self.project().range());
        if to == (source, from.min) {
            return;
        }
        self.record();
        let (clip, tables) = (self.clip.take(), self.table_clip.take());
        self.copy_cells(!copy, false, tx);
        let captured = self.clip.take();
        (self.clip, self.table_clip) = (clip, tables);
        let Some(c) = captured else {
            return;
        };
        let (i, at) = to;
        let (draft, [cols, rows], last) = match c.prepare(self.project(), to, copy) {
            Ok(plan) => plan,
            Err(message) => return self.refuse(message, tx),
        };
        let p = self.project_mut();
        (p.tables, p.charts) = (draft.tables, draft.charts);
        (p.active, p.far) = ((i, at), (at != last).then_some(last));
        p.recalculate();
        if !copy {
            self.forget_object_source(self.project().tables[source].id);
        }
        if let Some(pending) = &mut self.clip
            && pending.cut
            && pending.project == self.current
        {
            let hits = |table, cols: &[u32], rows: &[u32]| {
                pending.table == table
                    && pending.cols.iter().any(|n| cols.contains(n))
                    && pending.rows.iter().any(|n| rows.contains(n))
            };
            pending.moved |= hits(i, &cols, &rows) || !copy && hits(source, &c.cols, &c.rows);
        }
        self.history.reorder = true;
        self.record();
        self.notice = None;
        tx.instant();
    }

    pub(super) fn paste_values(&mut self, tx: &mut Tx) {
        self.paste_special(Paste::Values, tx);
    }

    pub(super) fn paste_copied_blank(&mut self, tx: &mut Tx) -> bool {
        if !self.project().cells_selected()
            || !self.clip.as_ref().is_some_and(|c| c.text.is_empty())
        {
            return false;
        }
        self.paste_special(Paste::Cells, tx);
        true
    }

    fn copied_blank(&self, content: &rune::clipboard::ClipboardContent) -> bool {
        self.clip
            .as_ref()
            .and_then(|c| c.blank_copy)
            .is_some_and(|id| {
                content
                    .html()
                    .is_some_and(|html| html.contains(&format!("data-tables-copy=\"{id}\"")))
            })
    }

    pub(super) fn paste_special(&mut self, kind: Paste, tx: &mut Tx) {
        if !self.cell_clipboard_active(tx) {
            return;
        }
        if kind != Paste::Values && (self.pressing || self.panning) {
            return;
        }
        let destination = |s: &Canvas| {
            let p = s.project();
            (p.id, p.tables[p.active.0].id, p.ranges())
        };
        let target = destination(self);
        tx.read_clipboard(move |s: &mut Canvas, content, tx| {
            let blank = s.copied_blank(content);
            let message = if !s.cell_clipboard_active(tx)
                || target != destination(s)
                || (kind != Paste::Values && (s.pressing || s.panning))
            {
                "The selection changed, so nothing was pasted."
            } else if !blank && kind == Paste::Cells && s.paste_images(content, tx) {
                s.clip = None;
                return;
            } else if !blank && content.text().is_empty() {
                s.clip = None;
                "There’s no text to paste."
            } else {
                return s.paste_block(content.text(), kind, tx);
            };
            s.refuse(message, tx);
        });
    }

    /// Pastes copied objects or images from other apps, or else the text.
    pub(super) fn paste_content(
        &mut self,
        content: &rune::clipboard::ClipboardContent,
        tx: &mut Tx,
    ) {
        if self.owns_paste(content.text()) || !self.paste_images(content, tx) {
            self.paste(content.text(), tx);
        }
    }

    pub(super) fn paste(&mut self, text: &str, tx: &mut Tx) {
        if text.is_empty() && self.paste_copied_blank(tx) {
            return;
        }
        if self.paste_tables(text, tx) || !self.cell_clipboard_active(tx) {
            return;
        }
        self.paste_block(text, Paste::Cells, tx);
    }

    /// Pastes into the selection, and into each part of it if there are several.
    fn paste_block(&mut self, text: &str, kind: Paste, tx: &mut Tx) {
        if !self.project().several() {
            return self.paste_part(text, kind, tx);
        }
        if self.is_fixed(tx) {
            return;
        }
        let p = self.project();
        let (i, parts) = (p.active.0, p.ranges());
        let (place, headed) = ((p.active, p.far), p.heading());
        let clip = self.clip.as_ref().filter(|c| same_text(&c.text, text));
        let size = clip.map_or_else(
            || {
                let rows = delimited::read(text, '\t');
                [rows.iter().map(Vec::len).max().unwrap_or(1), rows.len()]
            },
            |c| match kind {
                Paste::Transposed => [c.rows.len(), c.cols.len()],
                _ => [c.cols.len(), c.rows.len()],
            },
        );
        let t = &p.tables[i];
        let fits = |r: &Rect| {
            let cols = (r.min.col..=r.max.col).filter(|&col| t.col_visible(col));
            let rows = (r.min.row..=r.max.row).filter(|&row| t.row_visible(row));
            let room = [cols.count(), rows.count()];
            // Text from elsewhere is only repeated if it is for one cell.
            match clip.is_some() || size == [1, 1] {
                true => (0..2).all(|a| room[a].is_multiple_of(size[a])),
                false => room == size,
            }
        };
        if clip.is_some_and(|c| c.cut) || !parts.iter().all(fits) {
            return self.refuse(ONE_PLACE, tx);
        }
        let before = (p.tables.clone(), p.charts.clone());
        for r in &parts {
            let p = self.project_mut();
            (p.active, p.far) = ((i, r.min), Some(r.max));
            self.paste_part(text, kind, tx);
            if self.notice.is_some() {
                let p = self.project_mut();
                (p.tables, p.charts) = before;
                p.recalculate();
                break;
            }
        }
        let p = self.project_mut();
        ((p.active, p.far), p.headed) = (place, headed);
        if self.notice.is_none() && matches!(kind, Paste::Formats | Paste::Transposed) {
            self.say("Pasted into each part of the selection.".into(), tx);
        }
    }

    fn paste_part(&mut self, text: &str, kind: Paste, tx: &mut Tx) {
        let values_only = kind == Paste::Values;
        let formats_only = kind == Paste::Formats;
        self.check_cut();
        self.check_cut_cells(None);
        if self.is_fixed(tx) {
            return;
        }
        self.history.name = Some(if values_only { "Paste Values" } else { "Paste" }.into());
        if self
            .clip
            .as_ref()
            .is_some_and(|c| !same_text(&c.text, text))
        {
            self.clip = None;
        }
        let clip = self.clip.as_ref().or_else(|| {
            if values_only {
                self.table_clip.as_ref()?.values(text)
            } else {
                None
            }
        });
        if clip.is_some_and(|c| {
            c.cut
                && c.project == self.current
                && !values_only
                && !formats_only
                && self.projects[c.project].tables[c.table].locked
        }) {
            self.refuse(super::locks::LOCKED, tx);
            return;
        }
        if formats_only && clip.is_none() {
            self.refuse("Copy cells in Tables to paste only their formats.", tx);
            return;
        }
        if text.is_empty() && clip.is_none() {
            self.refuse("There’s no text to paste.", tx);
            return;
        }
        if kind == Paste::Transposed
            && clip.is_some_and(|c| c.cut || c.cells.iter().any(|(cell, _)| cell.is_formula()))
        {
            self.refuse(
                "Copy values, not cut cells or formulas, to paste transposed.",
                tx,
            );
            return;
        }
        // One cell stays one in a merged cell, which keeps its shape.
        let merged = self.project().one_cell() && !self.project().range().is_single();
        let one = clip.filter(|c| merged && !c.cut && c.is_one());
        let one = one.map(Clipboard::first);
        let clip = one.as_ref().or(clip);
        let mut rows = Vec::new();
        let (w, h, repeat) = if let Some(c) = clip {
            let (w, h) = match kind {
                Paste::Transposed => (c.rows.len(), c.cols.len()),
                _ => (c.cols.len(), c.rows.len()),
            };
            (w, h, !c.cut || formats_only)
        } else {
            rows = delimited::read(text, '\t');
            if kind == Paste::Transposed
                && rows
                    .iter()
                    .flatten()
                    .any(|text| text.len() > 1 && text.starts_with('='))
            {
                self.refuse("Copy values rather than formulas to paste transposed.", tx);
                return;
            }
            let width = rows.iter().map(Vec::len).max().unwrap_or(1);
            if kind == Paste::Transposed
                && (rows.len() > MAX_TABLE_COLS as usize || width > MAX_TABLE_ROWS as usize)
            {
                self.refuse("The pasted cells would exceed the table size limit.", tx);
                return;
            }
            if kind == Paste::Transposed {
                rows = (0..width)
                    .map(|c| {
                        rows.iter()
                            .map(|row| row.get(c).cloned().unwrap_or_default())
                            .collect()
                    })
                    .collect();
            }
            let width = rows.iter().map(Vec::len).max().unwrap_or(1);
            (width, rows.len(), width == 1 && rows.len() == 1)
        };
        let whole = clip.is_some() || repeat;
        let project = &mut self.projects[self.current];
        let i = project.active.0;
        let selection = project.range();
        let at = selection.min;
        let limit = MAX_TABLE_COLS.min(project.tables[i].cols + project.free_columns());
        // Check the whole destination before resizing or clearing a cut source.
        if w > (limit - at.col) as usize || h > (MAX_TABLE_ROWS - at.row) as usize {
            self.refuse("The pasted cells would exceed the table size limit.", tx);
            return;
        }
        let target = &project.tables[i];
        let before = target.clone();
        let mut dest_rows: Vec<_> = (at.row..=selection.max.row)
            .filter(|&r| target.row_visible(r))
            .collect();
        let mut dest_cols: Vec<_> = (at.col..=selection.max.col)
            .filter(|&c| target.col_visible(c))
            .collect();
        let fits = !dest_cols.is_empty()
            && dest_cols.len().is_multiple_of(w)
            && !dest_rows.is_empty()
            && dest_rows.len().is_multiple_of(h);
        // Several cells begin at the corner of a merged one, which they replace.
        let single = (w, h) == (1, 1);
        let tile =
            (single || !merged) && (formats_only && !selection.is_single() || repeat && fits);
        if !tile {
            dest_rows = target.landing(at.row, MAX_TABLE_ROWS, h, false);
            dest_cols = target.landing(at.col, limit, w, true);
            if dest_rows.len() != h || dest_cols.len() != w {
                self.refuse("The pasted cells would exceed the table size limit.", tx);
                return;
            }
        }
        if formats_only {
            if dest_rows.iter().any(|&r| r >= target.rows)
                || dest_cols.iter().any(|&c| c >= target.cols)
            {
                self.refuse("Paste Formats Only needs room in the existing table. Add rows or columns first.", tx);
                return;
            }
            let c = clip.unwrap();
            for (r, &row) in dest_rows.iter().enumerate() {
                for (col, &column) in dest_cols.iter().enumerate() {
                    let source = &c.cells[(r % c.rows.len()) * c.cols.len() + col % c.cols.len()].0;
                    let at = Pos::new(column, row);
                    let formula = target.sheet.cell(at).is_some_and(|cell| cell.is_formula());
                    let empty_text = target.sheet.input(at) == "'"
                        && target.sheet.style(at).format != Format::Text;
                    if source.style.format == Format::Text
                        && (formula
                            || empty_text
                            || !matches!(
                                project.results.value(i, at),
                                Value::Empty | Value::Text(_)
                            ))
                    {
                        self.refuse("Plain Text formatting would change these values or formulas. Use Copy Style, then Paste Style, to copy only their look.", tx);
                        return;
                    }
                }
            }
        }
        // What doesn't fit above a footer moves it down.
        let footer = target.rows - 1;
        let over = dest_rows.iter().filter(|&&r| r >= footer).count() as u32;
        let adds =
            !formats_only && target.is_footer(footer) && at.row < footer && over > 0 && !tile;
        // Adding rows would change the formulas about to be moved.
        let moving = clip.is_some_and(|c| c.cut && c.project == self.current);
        let from_here = moving && !values_only && !formats_only && clip.unwrap().table == i;
        if adds && (moving || target.rows + over > MAX_TABLE_ROWS) {
            self.refuse(
                "There isn’t enough room above the footer. Add rows first.",
                tx,
            );
            return;
        }
        // Where everything goes is known before the first change, so refusing changes nothing.
        let longer = adds.then(|| target.with_rows(over));
        let table = longer.as_ref().unwrap_or(target);
        if adds {
            dest_rows = table.landing(at.row, MAX_TABLE_ROWS, h, false);
        }
        let block = [&dest_cols[..], &dest_rows[..]];
        let merges = match clip {
            Some(c) => c.merges_in(table, from_here, block, kind),
            None if single => Ok(table.merges.clone()),
            None => table.replacing(&table.merges, block, &[]),
        };
        let merges = match merges {
            Ok(merges) => merges,
            Err(message) => return self.refuse(message, tx),
        };
        let at = Pos::new(dest_cols[0], dest_rows[0]);
        let last = Pos::new(*dest_cols.last().unwrap(), *dest_rows.last().unwrap());
        let dst = Rect::new(at, last);
        // Separate canvases have independent formulas. As with separate documents, pasting into
        // another one leaves the original intact.
        let moving =
            clip.filter(|c| !values_only && !formats_only && c.cut && c.project == self.current);
        if moving.is_some_and(|c| !c.unchanged(&project.tables[c.table])) {
            self.refuse(CUT_CHANGED, tx);
            return;
        }
        if adds {
            project.add_rows(i, over);
        }
        project.grow(i, dst.max.col + 1, dst.max.row + 1);
        let blank = if formats_only {
            vec![]
        } else {
            project.tables[i].before_entry(dest_rows.iter().copied())
        };
        let spots = match single {
            true => spots(&project.tables[i], block),
            false => Spots::new(),
        };
        if let Some(c) = clip {
            let mut qualifier = None;
            if moving.is_some() {
                let source = &mut project.tables[c.table];
                if i != c.table {
                    qualifier = Some(names::qualifier(&source.name));
                }
                c.clear(source);
            }
            c.write(
                &mut project.tables[i].sheet,
                block,
                &spots,
                moving.is_some(),
                qualifier.as_deref(),
                kind,
            );
        } else {
            let sheet = &mut project.tables[i].sheet;
            if repeat {
                for pos in positions(&dest_cols, &dest_rows) {
                    if let Some(pos) = spots.get(&pos).copied().unwrap_or(Some(pos)) {
                        external_input(sheet, pos, &rows[0][0], kind);
                    }
                }
            } else {
                for (r, row) in rows.iter().enumerate() {
                    for (c, input) in row.iter().enumerate() {
                        let pos = Pos::new(dest_cols[c], dest_rows[r]);
                        external_input(sheet, pos, input, kind);
                    }
                }
            }
        }
        project.tables[i].adopt(merges, block);
        if !values_only && !formats_only && clip.is_some_and(|c| c.cut) {
            self.clip = None;
        }
        // A line of text can be shorter than others, and hidden columns are left out.
        let written = |at: Pos| {
            let field = dest_rows.binary_search(&at.row).ok();
            let field = field.zip(dest_cols.binary_search(&at.col).ok());
            field.is_some_and(|(r, c)| whole || c < rows[r].len())
        };
        if !formats_only {
            project.tables[i].after_entry(blank, written);
        }
        project.active = (i, at);
        project.far = (!dst.is_single()).then_some(dst.max);
        let same = before.same(&project.tables[i]);
        if !same || matches!(kind, Paste::Cells | Paste::Values) {
            project.recalculate();
        }
        self.changed();
        self.notice = None;
        if matches!(kind, Paste::Formats | Paste::Transposed) {
            let skipped = spots.values().filter(|spot| spot.is_none()).count();
            let cells = super::count(dest_rows.len() * dest_cols.len() - skipped, "cell");
            let message = if same {
                "The pasted cells already match.".into()
            } else if formats_only {
                format!("Formats pasted into {cells}.")
            } else {
                format!("{cells} pasted transposed.")
            };
            self.say(message, tx);
        }
        tx.instant();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const B2: Pos = Pos::new(1, 1);
    const D2: Pos = Pos::new(3, 1);
    const D3: Pos = Pos::new(3, 2);

    #[test]
    fn filtered_ranges_copy_paste_and_clear_only_visible_cells() {
        let (mut s, mut tx) = (Canvas::new(), Tx::default());
        let p = s.project_mut();
        p.tables[0].sheet.enter(Pos::new(0, 3), "Online");
        p.recalculate();
        p.active = (0, B2);
        p.filter_command("filter:0:1");
        p.active = (0, B2);
        p.far = Some(Pos::new(1, 3));
        s.copy(false, &mut tx);
        assert_eq!(s.clip.as_ref().unwrap().text, "$4,800.00\n$2,400.00");
        s.paste("55\n66", &mut tx);
        let cells = &s.project().tables[0].sheet;
        assert_eq!(cells.input(B2), "55");
        assert_eq!(cells.input(Pos::new(1, 2)), "$3200");
        assert_eq!(cells.input(Pos::new(1, 3)), "66");
        s.write("");
        let cells = &s.project().tables[0].sheet;
        assert_eq!(cells.input(B2), "");
        assert_eq!(cells.input(Pos::new(1, 2)), "$3200");
        assert_eq!(cells.input(Pos::new(1, 3)), "");
    }

    #[test]
    fn rich_copy_tiles_the_selection_and_shifts_only_relative_coordinates() {
        let (mut s, mut tx) = (Canvas::new(), Tx::default());
        s.project_mut().active = (1, D2);
        s.write("=Revenue::$B2+$C$2");
        s.restyle(|style| style.italic = true, &mut tx);
        s.copy(false, &mut tx);
        let text = s.clip.as_ref().unwrap().text.clone();
        assert_eq!(text, "$15,800.00");

        s.project_mut().active = (0, D3);
        let d4 = Pos::new(3, 3);
        s.project_mut().far = Some(d4);
        s.paste(&format!("{text}\r\n"), &mut tx);
        let sheet = &s.project().tables[0].sheet;
        assert_eq!(sheet.input(D3), "=Revenue::$B3+$C$2");
        assert_eq!(sheet.input(d4), "=Revenue::$B4+$C$2");
        assert!(sheet.style(d4).italic);
        assert_eq!(s.project().results.display(0, D3), "$5,100.00");
    }

    #[test]
    fn an_oversized_cut_can_be_retried_without_losing_its_source() {
        let (mut s, mut tx) = (Canvas::new(), Tx::default());
        s.project_mut().active = (0, D2);
        s.project_mut().far = Some(D3);
        s.copy(true, &mut tx);
        let text = s.clip.as_ref().unwrap().text.clone();

        s.project_mut().tables[1].rows = MAX_TABLE_ROWS;
        s.project_mut().active = (1, Pos::new(3, MAX_TABLE_ROWS - 1));
        s.project_mut().far = None;
        s.paste(&text, &mut tx);
        assert!(s.notice.is_some());
        assert_eq!(s.project().tables[0].sheet.input(D2), "=B2-C2");
        assert_eq!(s.raw(), "");

        s.project_mut().active = (1, D2);
        s.paste(&text, &mut tx);
        assert!(s.clip.is_none());
        assert_eq!(s.project().tables[0].sheet.input(D2), "");
        assert_eq!(s.raw(), "=Revenue::B2-Revenue::C2");
        assert_eq!(s.project().results.display(1, D3), "$1,550.00");
    }

    #[test]
    fn a_cut_never_clears_a_newer_edit() {
        let (mut s, mut tx) = (Canvas::new(), Tx::default());
        s.project_mut().active = (0, B2);
        s.copy(true, &mut tx);
        let text = s.clip.as_ref().unwrap().text.clone();
        s.write("5100");
        s.project_mut().active = (1, B2);
        s.paste(&text, &mut tx);
        assert!(s.notice.is_some());
        assert_eq!(s.project().tables[0].sheet.input(B2), "5100");
        assert_eq!(s.raw(), "=SUM(Revenue::B2:B5)");
    }

    #[test]
    fn external_tsv_grows_both_axes_and_a_single_value_fills_the_pasted_area() {
        let (mut s, mut tx) = (Canvas::new(), Tx::default());
        s.project_mut().active = (0, Pos::new(3, 5));
        s.paste("\"Item\tname\"\tQty\r\nPens\t9\r\n", &mut tx);
        let t = &s.project().tables[0];
        assert_eq!((t.cols, t.rows), (5, 7));
        assert_eq!(s.project().range().to_string(), "D6:E7");
        assert_eq!(s.raw(), "Item\tname");
        assert_eq!(t.sheet.input(Pos::new(4, 6)), "9");
        s.paste("8", &mut tx);
        assert!(
            s.project()
                .range()
                .iter()
                .all(|p| s.project().tables[0].sheet.input(p) == "8")
        );
    }
}
