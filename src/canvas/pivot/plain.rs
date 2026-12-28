use crate::canvas::Canvas;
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
        let p = self.project_mut();
        let t = &p.tables[i];
        let [cols, rows] = t.groups();
        for chart in p.charts.iter_mut().filter(|c| !c.unlinked && c.table == i) {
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
        let t = &mut p.tables[i];
        if let Some(basis) = &t.basis {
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
        p.tables[i].detach();
        p.recalculate();
        tx.announce(
            "This is now a plain table. Its values no longer follow the source.",
            LiveRegion::Polite,
        );
        tx.instant();
    }
}
