//! Column geometry in table-local points, starting just after the row numbers.

use super::{Canvas, Project, Table, layout::pulled};
use crate::engine::Pos;
use crate::engine::sheet::{DEFAULT_COL_WIDTH, column_width};
use crate::theme::styled_width;
use rune::{Drag, Phase, Tx};

impl Table {
    pub(super) fn x(&self, col: u32) -> f32 {
        (0..col).map(|c| self.width(c)).sum()
    }

    pub(super) fn column_at(&self, x: f32) -> u32 {
        let mut right = 0.0;
        for c in self.visible_cols() {
            right += self.sheet.width(c);
            if x < right {
                return c;
            }
        }
        self.last_col()
    }

    // The corner handle snaps to the nearest divider. Count columns beyond
    // the current edge too, including any widths set before shrinking.
    pub(super) fn cols_for_width(&self, width: f32, limit: u32) -> u32 {
        let mut right = self.width(0);
        for c in 1..limit {
            let w = self.width(c);
            if width < right + w / 2.0 {
                return c;
            }
            right += w;
        }
        limit.max(1)
    }
}

impl Project {
    pub(super) fn fitted_width(&self, i: usize, c: u32) -> f32 {
        let table = &self.tables[i];
        let widest = table
            .visible_rows()
            .filter_map(|row| table.seen_at(Pos::new(c, row)))
            // Text in a cell that goes over several columns has their room.
            .filter(|p| table.area(*p).cols() == 1)
            .map(|p| styled_width(&self.results.display(i, p), &table.sheet.style(p)))
            .fold(0.0, f32::max);
        if widest == 0.0 {
            DEFAULT_COL_WIDTH
        } else {
            // Cell padding on each side and room for the grid and selection.
            widest + 2.0 * 9.0 + 4.0
        }
    }
}

impl Canvas {
    pub(super) fn fit_columns(&mut self) {
        let p = self.project();
        let (i, taken) = (p.active.0, p.taken(true));
        let cols = p.tables[i].visible_cols().filter(|&c| taken(c));
        let cols: Vec<_> = cols.collect();
        self.set_widths(i, &cols, |p, col| p.fitted_width(i, col));
    }

    /// Gives columns another width. One of a pivot table then keeps it.
    fn set_widths(&mut self, i: usize, cols: &[u32], width: impl Fn(&Project, u32) -> f32) {
        if cols.is_empty() {
            return;
        }
        for &col in cols {
            let width = column_width(width(self.project(), col));
            let table = &mut self.project_mut().tables[i];
            if table.sheet.width(col) == width {
                continue;
            }
            table.sheet.set_width(col, width);
            if let Some(p) = &mut table.pivot {
                p.auto_widths.remove(&col);
            }
        }
        self.project_mut().fit_rows();
    }

    pub(super) fn resize_column(&mut self, i: usize, c: u32, d: &mut Drag, tx: &mut Tx) {
        if self.refuse_locked(self.project().tables[i].locked, tx) {
            self.pressing = d.phase != Phase::Up;
            return;
        }
        if d.phase == Phase::Down {
            self.deselect_chart(tx);
            self.end_rename(true);
            self.finish(true, tx);
            self.raise(i);
            self.resizing = Some(i);
            let sheet = &self.project().tables[i].sheet;
            d.data = sheet.width(c);
            d.data_rect[0] = f32::from(u8::from(sheet.widths().contains_key(&c)));
            tx.instant();
            return;
        }
        let by = pulled(d, d.dx);
        let fits = by.is_none() && d.clicks == 2 && d.phase == Phase::Up;
        let width = column_width(match by {
            _ if d.cancelled() => d.data,
            Some(by) => d.data + by / self.project().zoom,
            None if fits => self.project().fitted_width(i, c),
            None => d.data,
        });
        // As wide as before, it is also as if nobody had touched it.
        let had = d.data_rect[0] > 0.0;
        let width = (had || width != d.data).then_some(width);
        if d.phase == Phase::Up {
            if !d.cancelled()
                && width != Some(d.data)
                && let Some(p) = &mut self.project_mut().tables[i].pivot
            {
                p.auto_widths.remove(&c);
            }
            self.resizing = None;
            self.changed();
        }
        let sheet = &mut self.project_mut().tables[i].sheet;
        if width != sheet.widths().get(&c).copied() {
            match width {
                Some(width) => sheet.set_width(c, width),
                None => sheet.reset_width(c),
            }
            self.project_mut().fit_rows();
        }
        let pulled = by.is_some_and(|by| by != 0.0);
        if d.phase == Phase::Up && !d.cancelled() && (fits || pulled) {
            // With this column, all selected ones get as wide, or each as wide as it needs.
            let mut cols = self.sized_with(i, true, c);
            cols.retain(|&col| col != c);
            let width = self.project().tables[i].sheet.width(c);
            self.set_widths(i, &cols, |p, col| match fits {
                true => p.fitted_width(i, col),
                false => width,
            });
        }
        tx.instant();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Sheet;

    #[test]
    fn hits_use_resized_edges_and_clamp_to_the_table() {
        let mut t = Table::new("Test", Sheet::default());
        t.cols = 3;
        t.sheet.set_width(0, 210.0);
        t.sheet.set_width(1, 45.0);
        assert_eq!(t.x(0), 0.0);
        assert_eq!(t.x(2), 255.0);
        assert_eq!(t.x(3), 255.0 + DEFAULT_COL_WIDTH);
        assert_eq!(t.column_at(-30.0), 0);
        assert_eq!(t.column_at(209.9), 0);
        assert_eq!(t.column_at(210.0), 1);
        assert_eq!(t.column_at(254.9), 1);
        assert_eq!(t.column_at(255.0), 2);
        assert_eq!(t.column_at(1000.0), 2);
    }

    #[test]
    fn corner_resize_snaps_to_nearest_edge_even_when_growing_back() {
        let mut t = Table::new("Test", Sheet::default());
        t.sheet.set_width(0, 200.0);
        t.sheet.set_width(1, 60.0);
        t.sheet.set_width(2, 180.0);
        t.cols = 2;
        assert_eq!(t.cols_for_width(-100.0, 4), 1);
        assert_eq!(t.cols_for_width(229.9, 4), 1);
        assert_eq!(t.cols_for_width(230.0, 4), 2);
        assert_eq!(t.cols_for_width(349.9, 4), 2);
        assert_eq!(t.cols_for_width(350.0, 4), 3);
        assert_eq!(t.cols_for_width(440.0 + DEFAULT_COL_WIDTH / 2.0, 4), 4);
        assert_eq!(t.cols_for_width(1000.0, 2), 2);
    }
}
