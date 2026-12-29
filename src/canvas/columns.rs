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
        let i = self.project().active.0;
        let range = self.project().range();
        for col in range.min.col..=range.max.col {
            if !self.project().tables[i].col_visible(col) {
                continue;
            }
            let width = column_width(self.project().fitted_width(i, col));
            if self.project().tables[i].sheet.width(col) == width {
                continue;
            }
            self.project_mut().tables[i].sheet.set_width(col, width);
            if let Some(p) = &mut self.project_mut().tables[i].pivot {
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
        let width = column_width(match pulled(d, d.dx) {
            _ if d.cancelled() => d.data,
            Some(by) => d.data + by / self.project().zoom,
            None if d.clicks == 2 && d.phase == Phase::Up => self.project().fitted_width(i, c),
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
