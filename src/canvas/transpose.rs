//! Turn a plain table on its side without guessing at dependencies.

use super::{Canvas, layout::MAX_TABLE_COLS, merged_blocks::flipped, merges, names};
use crate::engine::{
    Pos, Sheet,
    parse::{self, Tok},
    sheet::DEFAULT_COL_WIDTH,
};
use rune::Tx;

impl Canvas {
    pub(super) fn transpose_choice(&self) -> Option<usize> {
        let p = self.project();
        if p.chart.is_some() {
            return None;
        }
        match p.selected.as_slice() {
            [] => Some(p.active.0),
            [i] => Some(*i),
            _ => None,
        }
    }

    fn transpose_problem(&self, i: usize) -> Option<&'static str> {
        let p = self.project();
        let t = &p.tables[i];
        if t.pivot.is_some() {
            return Some(
                "Pivot tables cannot be transposed. Their cells come from the source table.",
            );
        }
        if t.sheet_id.is_some() {
            return Some("Duplicate this Google-linked table before transposing its values.");
        }
        if t.footer {
            return Some(
                "Remove the footer before transposing. This app does not have footer columns.",
            );
        }
        if !t.hidden_rows.is_empty() || !t.hidden_cols.is_empty() {
            return Some("Show all rows and columns before transposing this table.");
        }
        if t.filter.is_some() || !t.sort.is_empty() || !t.rules.is_empty() {
            return Some(
                "Clear filters, sorting and highlighting rules before transposing this table.",
            );
        }
        if !t.categories.levels.is_empty() {
            return Some("Remove the categories before transposing this table.");
        }
        if !t.heights.is_empty() || (0..t.cols).any(|c| t.sheet.width(c) != DEFAULT_COL_WIDTH) {
            return Some(
                "Use default row heights and column widths before transposing this table.",
            );
        }
        if t.rows > MAX_TABLE_COLS || t.rows > t.cols + p.free_columns() {
            return Some("The transposed table would exceed the column limit.");
        }
        let parts = merges::Parts::new([t.header_col, t.sheet.header, false], t.cols);
        if t.merges.iter().any(|area| !parts.keep(flipped(area))) {
            return Some(merges::HALF);
        }
        if self.cut_from(i) {
            return Some("Finish the cut-and-paste operation before transposing this table.");
        }
        if p.charts.iter().any(|chart| {
            !chart.unlinked && chart.table == i && chart.kind != super::charts::ChartKind::Text
        }) || p
            .tables
            .iter()
            .enumerate()
            .any(|(j, _)| p.pivot_source(j) == Some(i))
        {
            return Some(
                "This table is used by a chart or pivot table. Transpose a separate copy instead.",
            );
        }
        for (owner, table) in p.tables.iter().enumerate() {
            for cell in table
                .sheet
                .cells()
                .values()
                .filter(|cell| cell.is_formula())
            {
                let reads = names::references(&cell.input).iter().any(|r| {
                    r.name
                        .as_ref()
                        .map_or(owner == i, |name| names::same(name, &t.name))
                });
                let indirect = parse::tokenize(&names::masked(&cell.input))
                    .0
                    .array_windows()
                    .any(|[a, b]| {
                        matches!(&a.tok, Tok::Name(name) if name.eq_ignore_ascii_case("INDIRECT"))
                            && b.tok == Tok::Open
                    });
                if owner == i || reads || indirect {
                    return Some(
                        "Formulas could change meaning when this table is transposed. Transpose a separate copy of its values instead.",
                    );
                }
            }
        }
        None
    }

    pub(super) fn transpose_table(&mut self, tx: &mut Tx) {
        if self.is_typing()
            || self.busy()
            || self.pressing
            || self.panning
            || (tx.text_focused() && tx.focused() != Some("quick-query"))
        {
            return;
        }
        let Some(i) = self.transpose_choice() else {
            self.refuse("Select one table to transpose.", tx);
            return;
        };
        if let Some(problem) = self.transpose_problem(i) {
            self.refuse(problem, tx);
            return;
        }
        let p = self.project_mut();
        let t = &mut p.tables[i];
        let before = t.clone();
        let mut sheet = Sheet::default();
        sheet.header = t.header_col;
        for (&at, cell) in t.sheet.cells() {
            sheet.put(Pos::new(at.row, at.col), cell.clone());
        }
        t.header_col = t.sheet.header;
        t.sheet = sheet;
        let flip = |at: Pos| Pos::new(at.row, at.col);
        t.merges = before.merges.map(|area| Some(flipped(area)));
        std::mem::swap(&mut t.rows, &mut t.cols);
        std::mem::swap(&mut t.freeze_row, &mut t.freeze_col);
        t.fitted.clear();
        if before.same(t) {
            *t = before;
            self.say("The table already has this arrangement.".into(), tx);
            return;
        }
        if p.active.0 == i {
            p.following(|p| {
                p.active.1 = flip(p.active.1);
                p.far = p.far.map(flip);
            });
        }
        p.reshaped += 1;
        p.recalculate();
        let p = self.project();
        if p.active.0 == i && p.cells_selected() {
            self.keep_in_view(i, p.active.1);
        }
        let name = self.project().tables[i].name.clone();
        self.say(format!("Transposed “{name}”."), tx);
        tx.instant();
    }
}
