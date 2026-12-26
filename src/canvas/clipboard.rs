//! Other apps see the displayed values as TSV. Within Tables we can also
//! preserve the original inputs, formulas and styles.

use super::layout::{MAX_TABLE_COLS, MAX_TABLE_ROWS};
use super::{Canvas, names};
use crate::actions;
use crate::engine::{Cell, Pos, Rect, Sheet, Value, delimited};
use rune::Tx;

pub(super) struct Clipboard {
    text: String,
    project: usize,
    table: usize,
    rect: Rect,
    // Keep original row numbers so relative references and cuts survive filters.
    rows: Vec<u32>,
    // A formula may recalculate before Paste Values is requested.
    cells: Vec<(Cell, Value)>,
    cut: bool,
}

fn positions(rect: Rect, rows: &[u32]) -> impl Iterator<Item = Pos> {
    rows.iter()
        .flat_map(move |&r| (rect.min.col..=rect.max.col).map(move |c| Pos::new(c, r)))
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
    fn unchanged(&self, source: &Sheet) -> bool {
        let blank = Cell::default();
        positions(self.rect, &self.rows)
            .map(|p| source.cell(p).unwrap_or(&blank))
            .eq(self.cells.iter().map(|(cell, _)| cell))
    }

    fn write(
        &self,
        sheet: &mut Sheet,
        dst: Rect,
        rows: &[u32],
        moving: bool,
        qualifier: Option<&str>,
        values_only: bool,
    ) {
        let w = self.rect.cols();
        for (index, &row) in rows.iter().enumerate() {
            let source = index % self.rows.len();
            for c in dst.min.col..=dst.max.col {
                let p = Pos::new(c, row);
                let col = (p.col - dst.min.col) % w;
                let (cell, value) = &self.cells[source * w as usize + col as usize];
                if values_only {
                    sheet.put(p, actions::constant(value.clone(), sheet, p));
                    continue;
                }
                let mut cell = cell.clone();
                if cell.is_formula() && !moving {
                    let dc = i64::from(p.col) - i64::from(self.rect.min.col + col);
                    let dr = i64::from(p.row) - i64::from(self.rows[source]);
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
    /// Whether the canvas has the clipboard, rather than a text field or something on top.
    pub(super) fn clipboard_active(&self, tx: &Tx) -> bool {
        #[cfg(target_os = "macos")]
        if self.google.open {
            return false;
        }
        !self.command_blocked() && !tx.text_focused() && self.editing.is_none()
    }

    fn cell_clipboard_active(&self, tx: &Tx) -> bool {
        self.clipboard_active(tx)
            && self.project().cells_selected()
            && self.project().active_visible()
    }

    fn selection_text(&self, separator: char) -> (Vec<u32>, String) {
        let project = self.project();
        let table = project.active.0;
        let rect = project.range();
        let visible: Vec<_> = (rect.min.row..=rect.max.row)
            .filter(|&r| project.tables[table].row_visible(r))
            .collect();
        let rows = visible.iter().map(|&r| {
            (rect.min.col..=rect.max.col)
                .map(|c| project.results.display(table, Pos::new(c, r)))
                .collect()
        });
        let text = delimited::write(rows, separator);
        (visible, text)
    }

    pub(super) fn copy_csv(&mut self, tx: &mut Tx) {
        if self.cell_clipboard_active(tx) {
            self.clip = None;
            self.table_clip = None;
            tx.copy(self.selection_text(',').1);
        }
    }

    pub(super) fn copy(&mut self, cut: bool, tx: &mut Tx) {
        if !self.cell_clipboard_active(tx) {
            return;
        }
        let project = self.project();
        let table = project.active.0;
        let sheet = &project.tables[table].sheet;
        let rect = project.range();
        let (visible, text) = self.selection_text('\t');
        if visible.is_empty() {
            return;
        }
        tx.copy(text.clone());
        self.clip = Some(Clipboard {
            text,
            project: self.current,
            table,
            rect,
            cells: positions(rect, &visible)
                .map(|p| {
                    (
                        sheet.cell(p).cloned().unwrap_or_default(),
                        project.results.value(table, p),
                    )
                })
                .collect(),
            rows: visible,
            cut,
        });
        self.table_clip = None;
    }

    pub(super) fn paste_values(&mut self, tx: &mut Tx) {
        if !self.cell_clipboard_active(tx) {
            return;
        }
        let destination = |s: &Canvas| {
            let p = s.project();
            (p.id, p.tables[p.active.0].id, p.range())
        };
        let target = destination(self);
        tx.read_clipboard(move |s: &mut Canvas, content, tx| {
            let message = if !s.cell_clipboard_active(tx) || target != destination(s) {
                "Paste cancelled: selection changed."
            } else if content.text().is_empty() {
                "No text to paste."
            } else {
                return s.paste_block(content.text(), true, tx);
            };
            s.notice = Some(message);
            tx.announce(message, rune::LiveRegion::Assertive);
        });
    }

    pub(super) fn paste(&mut self, text: &str, tx: &mut Tx) {
        if self.paste_tables(text, tx) || !self.cell_clipboard_active(tx) {
            return;
        }
        self.paste_block(text, false, tx);
    }

    fn paste_block(&mut self, text: &str, values_only: bool, tx: &mut Tx) {
        if self
            .clip
            .as_ref()
            .is_some_and(|c| !same_text(&c.text, text))
        {
            self.clip = None;
        }
        let clip = self.clip.as_ref();
        let mut rows = Vec::new();
        let (w, h, repeat) = if let Some(c) = clip {
            (c.rect.cols() as usize, c.rows.len(), !c.cut)
        } else {
            rows = delimited::read(text, '\t');
            let width = rows.iter().map(Vec::len).max().unwrap_or(1);
            (width, rows.len(), width == 1 && rows.len() == 1)
        };
        let project = &mut self.projects[self.current];
        let i = project.active.0;
        let selection = project.range();
        let at = selection.min;
        let limit = MAX_TABLE_COLS.min(project.tables[i].cols + project.free_columns());
        // Check the whole destination before resizing or clearing a cut source.
        if w > (limit - at.col) as usize || h > (MAX_TABLE_ROWS - at.row) as usize {
            self.notice = Some("The pasted cells would exceed the table size limit.");
            return;
        }
        let target = &project.tables[i];
        let mut dest_rows: Vec<_> = (at.row..=selection.max.row)
            .filter(|&r| target.row_visible(r))
            .collect();
        let tile = repeat
            && selection.cols().is_multiple_of(w as u32)
            && !dest_rows.is_empty()
            && dest_rows.len().is_multiple_of(h);
        if !tile {
            dest_rows = (at.row..MAX_TABLE_ROWS)
                .filter(|&r| r >= target.rows || target.row_visible(r))
                .take(h)
                .collect();
            if dest_rows.len() != h {
                self.notice = Some("The pasted cells would exceed the table size limit.");
                return;
            }
        }
        // What doesn't fit above a footer moves it down.
        let footer = target.rows - 1;
        let over = dest_rows.iter().filter(|&&r| r >= footer).count() as u32;
        if target.is_footer(footer) && at.row < footer && over > 0 && !tile {
            // Adding rows would change the formulas about to be moved.
            let moving = clip.is_some_and(|c| c.cut && c.project == self.current);
            if moving || target.rows + over > MAX_TABLE_ROWS {
                self.notice = Some("There isn’t enough room above the footer. Add rows first.");
                return;
            }
            project.add_rows(i, over);
        }
        let at = Pos::new(at.col, dest_rows[0]);
        let right = if tile {
            selection.max.col
        } else {
            at.col + w as u32 - 1
        };
        let dst = Rect::new(at, Pos::new(right, *dest_rows.last().unwrap()));
        if let Some(c) = clip {
            // Separate canvases have independent formulas. As with separate
            // documents, pasting into another one leaves the original intact.
            let moving = !values_only && c.cut && c.project == self.current;
            let mut qualifier = None;
            if moving {
                let source = &mut project.tables[c.table];
                if !c.unchanged(&source.sheet) {
                    self.notice = Some("The cut cells changed. Cut them again to move them.");
                    return;
                }
                if i != c.table {
                    qualifier = Some(names::qualifier(&source.name));
                }
                for p in positions(c.rect, &c.rows) {
                    source.sheet.put(p, Cell::default());
                }
            }
            c.write(
                &mut project.tables[i].sheet,
                dst,
                &dest_rows,
                moving,
                qualifier.as_deref(),
                values_only,
            );
        } else {
            let sheet = &mut project.tables[i].sheet;
            if repeat {
                for pos in positions(dst, &dest_rows) {
                    actions::paste_input(sheet, pos, &rows[0][0], values_only);
                }
            } else {
                for (r, row) in rows.iter().enumerate() {
                    for (c, input) in row.iter().enumerate() {
                        let pos = Pos::new(at.col + c as u32, dest_rows[r]);
                        actions::paste_input(sheet, pos, input, values_only);
                    }
                }
            }
        }
        if !values_only && clip.is_some_and(|c| c.cut) {
            self.clip = None;
        }
        let target = &mut project.tables[i];
        target.cols = target.cols.max(dst.max.col + 1);
        target.rows = target.rows.max(dst.max.row + 1);
        project.active = (i, at);
        project.far = (!dst.is_single()).then_some(dst.max);
        project.recalculate();
        self.changed();
        self.notice = None;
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
