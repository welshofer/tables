//! Row geometry in table-local points, starting just below the column letters. A row is as high as
//! someone made it, or else as its wrapped text needs. Hidden rows take no room, and the summary
//! rows of categories take room above the first row of their group.

use super::view::CELL_H;
use super::{Canvas, Project, Table, layout::pulled};
use crate::engine::{Pos, Style, TEXT_SIZE};
use crate::theme::styled_width;
use rune::{Drag, Phase, Tx};
use std::collections::BTreeMap;

/// How much one more line of text of the usual size adds.
const LINE: f32 = 17.0;
const LOWEST: f32 = 20.0;
const HIGHEST: f32 = 1_000.0;

pub(super) fn line(style: &Style) -> f32 {
    LINE * f32::from(style.points()) / f32::from(TEXT_SIZE)
}

/// How many lines fit into a row, at least one.
pub(super) fn room(height: f32, style: &Style) -> usize {
    ((height - CELL_H + LINE) / line(style)).round().max(1.0) as usize
}

/// How high a row with this many lines is.
pub(super) fn height(lines: usize, style: &Style) -> f32 {
    CELL_H - LINE + lines as f32 * line(style)
}

/// How many lines text takes at this width, broken between words where it can be.
pub(super) fn lines(text: &str, style: &Style, width: f32) -> usize {
    let mut lines = 0;
    for paragraph in text.split('\n') {
        lines += 1;
        let mut used = 0.0;
        for word in paragraph.split_inclusive(' ') {
            let long = styled_width(word, style);
            // A space at the end of a line may hang over.
            if used > 0.0 && used + styled_width(word.trim_end(), style) > width {
                lines += 1;
                used = 0.0;
            }
            let more = ((long / width.max(1.0)).ceil() - 1.0).max(0.0);
            lines += more as usize;
            used += long - more * width;
        }
    }
    lines
}

/// Heights from a file, without those that no one could have made.
pub(super) fn sound(heights: BTreeMap<u32, f32>, rows: u32) -> BTreeMap<u32, f32> {
    let heights = heights
        .into_iter()
        .filter(|(row, h)| *row < rows && h.is_finite());
    heights
        .map(|(row, h)| (row, h.clamp(LOWEST, HIGHEST)))
        .collect()
}

impl Table {
    pub(super) fn height(&self, row: u32) -> f32 {
        if self.hidden_rows.contains(&row) {
            return 0.0;
        }
        let height = self.heights.get(&row).or_else(|| self.fitted.get(&row));
        height.copied().unwrap_or(CELL_H)
    }

    /// The top of a row, or the bottom of the table for the one past its end.
    pub(super) fn y(&self, row: u32) -> f32 {
        let fitted = self.fitted.keys().filter(|r| !self.heights.contains_key(r));
        let unusual = self.heights.keys().chain(fitted).copied();
        let unusual = unusual.filter(|&r| r < row && self.row_visible(r));
        let more: f32 = unusual.map(|r| self.height(r) - CELL_H).sum();
        self.row_slot(row) as f32 * CELL_H + self.summaries(row) + more
    }

    /// The bottom of a row, or where it would be if it can't be seen. The next row is further down
    /// if a group begins with it.
    pub(super) fn bottom(&self, row: u32) -> f32 {
        let height = match self.row_visible(row) {
            true => self.height(row),
            false => 0.0,
        };
        self.y(row) + height
    }

    /// The row at this height, or the nearest one.
    pub(super) fn row_at(&self, y: f32) -> u32 {
        let (mut last, mut bottom, mut before) = (0, f32::NEG_INFINITY, 0.0);
        let mut rows = 0.0;
        for row in self.visible_rows() {
            let summaries = self.summaries(row);
            let top = rows + summaries;
            // Each half of a summary row belongs to the row next to it.
            if summaries > before && y < (bottom + top) / 2.0 {
                break;
            }
            (last, before) = (row, summaries);
            rows += self.height(row);
            bottom = rows + summaries;
            if y < bottom {
                break;
            }
        }
        last
    }

    /// How much a row adds to the height of the table, with the summary rows it comes with.
    pub(super) fn span(&self, row: u32) -> f32 {
        let above = row
            .checked_sub(1)
            .map_or(0.0, |above| self.summaries(above));
        let new = match row == self.rows {
            true => self.blank_summaries(),
            false => 0.0,
        };
        self.height(row) + self.summaries(row) - above + new
    }

    // The corner handle snaps to the nearest row line, also of rows that a filter hides.
    pub(super) fn rows_for_height(&self, height: f32, limit: u32) -> u32 {
        let mut bottom = self.span(0);
        for row in 1..limit {
            let more = self.span(row);
            if height < bottom + more / 2.0 {
                return row;
            }
            bottom += more;
        }
        limit.max(1)
    }
}

/// How high rows are because of wrapped or larger text in cells that show this.
pub(super) fn fitted(table: &Table, shown: impl Fn(Pos) -> String) -> BTreeMap<u32, f32> {
    let mut fitted = BTreeMap::new();
    for (&at, cell) in table.sheet.cells() {
        let wraps = cell.style.wrap || cell.input.contains('\n');
        let large = cell.style.points() > TEXT_SIZE && !cell.input.is_empty();
        if !(wraps || large) || at.row >= table.rows || table.is_covered(at) {
            continue;
        }
        // A cell over several rows takes the room that they have.
        let area = table.area(at);
        let cols = (area.min.col..=area.max.col).filter(|&col| table.col_visible(col));
        let room: f32 = cols.map(|col| table.width(col)).sum();
        if room == 0.0 || area.rows() > 1 {
            continue;
        }
        let width = room - 2.0 * 9.0 - 1.0;
        let lines = match wraps {
            true => lines(&shown(at), &cell.style, width),
            false => 1,
        };
        let needs = height(lines, &cell.style);
        if needs > CELL_H {
            let needs = needs.ceil().min(HIGHEST);
            let height = fitted.entry(at.row).or_insert(needs);
            *height = height.max(needs);
        }
    }
    fitted
}

impl Project {
    /// Makes rows as high as their contents need.
    pub(super) fn fit_rows(&mut self) {
        for i in 0..self.tables.len() {
            let shown = |at| self.results.display(i, at);
            self.tables[i].fitted = fitted(&self.tables[i], shown);
        }
    }
}

impl Canvas {
    /// Gives the selected rows the height that their contents need.
    pub(super) fn fit_selected_rows(&mut self) {
        let p = self.project();
        let (i, taken) = (p.active.0, p.taken(false));
        let rows = p.tables[i].visible_rows().filter(|&row| taken(row));
        let rows: Vec<_> = rows.collect();
        self.set_heights(i, &rows, None);
    }

    fn set_heights(&mut self, i: usize, rows: &[u32], height: Option<f32>) {
        let heights = &mut self.project_mut().tables[i].heights;
        for &row in rows {
            match height {
                Some(height) => heights.insert(row, height),
                None => heights.remove(&row),
            };
        }
    }

    pub(super) fn resize_row(&mut self, i: usize, row: u32, d: &mut Drag, tx: &mut Tx) {
        if self.refuse_locked(self.project().tables[i].locked, tx) {
            self.pressing = d.phase != Phase::Up;
            return;
        }
        if d.phase == Phase::Down {
            self.deselect_chart(tx);
            self.end_rename(true);
            let since = self.project().shifts.len();
            self.finish(true, tx);
            self.raise(i);
            if self.project().shifts.len() > since {
                // Another row is under the pointer now.
                return tx.instant();
            }
            self.resizing = Some(i);
            let table = &self.project().tables[i];
            d.data = table.height(row);
            d.data_rect[0] = f32::from(u8::from(table.heights.contains_key(&row)));
            tx.instant();
            return;
        }
        if self.resizing != Some(i) {
            return;
        }
        let by = pulled(d, d.dy);
        let fits = by.is_none() && d.clicks == 2 && d.phase == Phase::Up;
        let height = match by {
            _ if d.cancelled() => Some(d.data),
            Some(by) => Some(d.data + (by / self.project().zoom).round()),
            None if fits => None,
            None => Some(d.data),
        };
        // As high as before, it is also as if nobody had touched it.
        let had = d.data_rect[0] > 0.0;
        let height = height.map(|h| h.clamp(LOWEST, HIGHEST));
        let height = height.filter(|h| had || *h != d.data);
        self.set_heights(i, &[row], height);
        if d.phase == Phase::Up {
            if !d.cancelled() && (fits || by.is_some_and(|by| by != 0.0)) {
                // With this row, all selected ones get as high, or each as high as it needs.
                let mut rows = self.sized_with(i, false, row);
                rows.retain(|&other| other != row);
                let height = self.project().tables[i].height(row);
                self.set_heights(i, &rows, (!fits).then_some(height));
            }
            self.resizing = None;
            self.changed();
        }
        tx.instant();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Sheet;

    #[test]
    fn rows_of_different_heights_are_found_where_they_are_drawn() {
        let mut t = Table::new("Test", Sheet::default());
        t.rows = 5;
        t.fitted = [(1, 68.0), (3, 51.0)].into();
        t.heights = [(3, 20.0)].into();
        let tops: Vec<_> = (0..=5).map(|row| t.y(row)).collect();
        assert_eq!(tops, [0.0, 34.0, 102.0, 136.0, 156.0, 190.0]);
        for row in 0..5 {
            assert_eq!(t.row_at(t.y(row)), row);
            assert_eq!(t.row_at(t.y(row + 1) - 0.1), row);
            assert_eq!(t.rows_for_height(t.y(row + 1), 9), row + 1);
        }
        assert_eq!((t.row_at(-9.0), t.row_at(900.0)), (0, 4));
        assert_eq!(t.rows_for_height(190.0 + 34.0 * 2.0, 9), 7);
        assert_eq!(t.rows_for_height(900.0, 6), 6);
    }

    #[test]
    fn text_breaks_between_words_and_inside_long_ones() {
        let width = styled_width("aaaa aaaa", &Style::default()) + 1.0;
        for (text, expected) in [
            ("", 1),
            ("aaaa aaaa", 1),
            ("aaaa aaaa aaaa", 2),
            ("aaaa aaaa ", 1),
            ("a\nb\n", 3),
            ("aaaaaaaaaaaaaaaaaaaaaaaa", 3),
            ("aaaaaaaaaaaaaaaaaaaaaaaa a", 3),
            ("aaaaaaaaaaaaaaaaaaaaaaaa aaaaaaaaaa", 5),
        ] {
            assert_eq!(lines(text, &Style::default(), width), expected, "{text:?}");
        }
        assert!(lines("wide", &Style::default(), 0.0) > 0);
    }
}
