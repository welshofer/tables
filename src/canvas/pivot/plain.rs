use crate::canvas::{Canvas, Project};
use crate::engine::{Cell, Pos};
use rune::{LiveRegion, Tx};

impl Canvas {
    pub(in crate::canvas) fn convert_pivot(&mut self, tx: &mut Tx) {
        if self.busy() || self.pressing || self.is_typing() {
            return;
        }
        let Some(i) = self.project().chosen_pivot() else {
            return;
        };
        if !self.finish_command(tx) {
            return;
        }
        self.ranging = None;
        let p = self.project();
        if p.has_subtotals(i) && p.is_summarized(i, &[]) {
            return self.refuse(
                "A chart or pivot table reads this one, and would count its subtotals as well. \
                 Turn off Subtotals first.",
                tx,
            );
        }
        let p = self.project_mut();
        p.make_plain(i);
        p.recalculate();
        tx.announce(
            "This is now a plain table. Its values no longer follow the source.",
            LiveRegion::Polite,
        );
        tx.instant();
    }
}

impl Project {
    /// Makes an ordinary table of a pivot table. Names of groups are in every row then, so that
    /// sorting and charts still know them, and charts go on without the totals.
    pub(super) fn make_plain(&mut self, i: usize) {
        let t = &mut self.tables[i];
        let [cols, rows] = t.groups();
        if let Some(basis) = t.basis.as_ref().filter(|_| !t.failed) {
            for chart in &mut self.charts {
                if chart.unlinked || chart.table != i {
                    continue;
                }
                chart.pivot_labels = Some((0..cols[0]).collect());
                if chart.range.min.col < cols[1] {
                    chart.range.max.col = chart.range.max.col.min(cols[1].saturating_sub(1));
                }
                if t.header_col && chart.range.min.row < rows[1] {
                    chart.range.max.row = chart.range.max.row.min(rows[1].saturating_sub(1));
                }
                chart.series = chart
                    .series
                    .filter(|c| (chart.range.min.col..=chart.range.max.col).contains(c));
                chart.whole = [false; 2];
            }
            for col in 0..cols[0] {
                let mut previous = Cell::default();
                for row in rows[0]..rows[1] {
                    let at = Pos::new(col, row);
                    if t.sheet.input(at).is_empty() && basis.repeated(at) {
                        t.sheet.put(at, previous.clone());
                    } else {
                        previous = t.sheet.cell(at).cloned().unwrap_or_default();
                    }
                }
            }
        }
        t.detach();
    }
}
