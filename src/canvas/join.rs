//! Join visible values in a fresh column, keeping the original cells.

use super::{Canvas, count, layout::MAX_TABLE_COLS};
use crate::engine::{Format, Pos, Splice, Value};
use rune::Tx;

impl Canvas {
    pub(super) fn join_columns(&mut self, id: &str, tx: &mut Tx) {
        if self.is_typing()
            || self.command_blocked()
            || self.pressing
            || self.panning
            || (tx.text_focused() && tx.focused() != Some("quick-query"))
        {
            return;
        }
        let separator = match id {
            "join-space" => " ",
            "join-comma" => ", ",
            "join-none" => "",
            _ => return,
        };
        let p = self.project();
        let i = p.active.0;
        let t = &p.tables[i];
        let (mut range, taken) = (p.range(), p.taken(true));
        let columns: Vec<_> = t
            .visible_cols()
            .filter(|&c| !(t.header_col && c == 0) && taken(c))
            .collect();
        if let Some(&last) = columns.last().filter(|_| p.several()) {
            range.max.col = last;
        }
        if !p.cells_selected() || columns.len() < 2 {
            self.refuse(
                "Select cells in at least two visible data columns to join.",
                tx,
            );
            return;
        }
        if t.pivot.is_some() {
            self.is_fixed(tx);
            return;
        }
        if t.sheet_id.is_some() {
            self.refuse(
                "Duplicate this Google-linked table before joining columns.",
                tx,
            );
            return;
        }
        if (0..p.tables.len()).any(|i| self.cut_from(i)) {
            self.refuse(
                "Finish the cut-and-paste operation before joining columns.",
                tx,
            );
            return;
        }
        if t.cols >= MAX_TABLE_COLS || p.free_columns() == 0 {
            self.refuse("This table or canvas has no room for a joined column.", tx);
            return;
        }
        let total = t.total_row(&p.results, i);
        let mut skipped = 0;
        let mut rows = vec![];
        // The new column would go through a cell that spans this one and the next.
        let across = |r| t.area(Pos::new(range.max.col, r)).max.col > range.max.col;
        for r in (range.min.row..=range.max.row).filter(|&r| {
            !across(r)
                && t.row_visible(r)
                && !(t.sheet.header && r == 0)
                && !t.is_footer(r)
                && Some(r) != total
        }) {
            let mut parts = vec![];
            let mut bad = false;
            for &c in &columns {
                if matches!(
                    p.results.value(i, Pos::new(c, r)),
                    Value::Err(_) | Value::Spark(_)
                ) {
                    bad = true;
                    break;
                }
                let value = p.results.display(i, Pos::new(c, r));
                if !value.is_empty() {
                    parts.push(value);
                }
            }
            if bad {
                skipped += 1;
            } else if !parts.is_empty() {
                rows.push((r, parts.join(separator)));
            }
        }
        let extra = if skipped == 0 {
            String::new()
        } else {
            format!(" {} with errors or trends skipped.", count(skipped, "row"))
        };
        if rows.is_empty() {
            self.say(
                format!("No values to join in the visible selection.{extra}"),
                tx,
            );
            return;
        }
        let first = rows[0].0;
        let source = t.clone();
        let column = range.max.col + 1;
        let p = self.project_mut();
        p.splice(Splice {
            cols: true,
            at: column,
            count: 1,
        });
        let t = &mut p.tables[i];
        t.cols += 1;
        t.dress_columns(column, 1);
        let heading = Pos::new(column, 0);
        if t.sheet.header && !t.is_covered(heading) {
            t.sheet.enter(heading, "Joined");
        }
        for (r, value) in &rows {
            let mut cell = source
                .sheet
                .cell(Pos::new(columns[0], *r))
                .cloned()
                .unwrap_or_default();
            cell.style.format = Format::Text;
            cell.note = None;
            cell.input = value.clone().into();
            t.sheet.put(Pos::new(column, *r), cell);
        }
        p.active.1 = Pos::new(column, first);
        p.far = None;
        p.recalculate();
        self.keep_in_view(i, Pos::new(column, first));
        self.say(
            format!(
                "{} joined in a new column. The original columns stay.{extra}",
                count(rows.len(), "row")
            ),
            tx,
        );
        tx.instant();
    }
}
