//! Other apps see the displayed values as TSV. Within Tables we can also
//! preserve the original inputs, formulas and styles.

use super::layout::{MAX_TABLE_COLS, MAX_TABLE_ROWS};
use super::{Canvas, names};
use crate::engine::{Cell, Pos, Rect, Sheet, delimited};
use rune::Tx;

pub(super) struct Clipboard {
    text: String,
    project: usize,
    table: usize,
    rect: Rect,
    cells: Vec<Cell>,
    cut: bool,
}

impl Clipboard {
    fn matches(&self, text: &str) -> bool {
        if text == self.text {
            return true;
        }
        // The platform may change line endings or append a final newline.
        let text = text.replace("\r\n", "\n");
        let saved = self.text.replace("\r\n", "\n");
        text == saved || text.strip_suffix('\n') == Some(saved.as_str())
    }

    fn unchanged(&self, source: &Sheet) -> bool {
        let blank = Cell::default();
        self.rect
            .iter()
            .map(|p| source.cell(p).unwrap_or(&blank))
            .eq(&self.cells)
    }

    fn write(&self, sheet: &mut Sheet, dst: Rect, moving: bool, qualifier: Option<&str>) {
        let (w, h) = (self.rect.cols(), self.rect.rows());
        for p in dst.iter() {
            let col = (p.col - dst.min.col) % w;
            let row = (p.row - dst.min.row) % h;
            let mut cell = self.cells[(row * w + col) as usize].clone();
            if cell.is_formula() && !moving {
                let dc = i64::from(p.col) - i64::from(self.rect.min.col + col);
                let dr = i64::from(p.row) - i64::from(self.rect.min.row + row);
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
            sheet.put(p, cell);
        }
    }
}

impl Canvas {
    fn cell_clipboard_active(&self, tx: &Tx) -> bool {
        !tx.text_focused()
            && self.renaming.is_none()
            && self.editing.is_none()
            && self.resizing.is_none()
            && self.drag_origins.is_empty()
            && self.project().selected.is_empty()
    }

    pub(super) fn copy(&mut self, cut: bool, tx: &mut Tx) {
        if !self.cell_clipboard_active(tx) {
            return;
        }
        let project = self.project();
        let table = project.active.0;
        let sheet = &project.tables[table].sheet;
        let rect = project.range();
        let rows = (rect.min.row..=rect.max.row).map(|r| {
            (rect.min.col..=rect.max.col)
                .map(|c| project.results.display(table, Pos::new(c, r)))
                .collect()
        });
        let text = delimited::write(rows, '\t');
        tx.copy(text.clone());
        self.clip = Some(Clipboard {
            text,
            project: self.current,
            table,
            rect,
            cells: rect
                .iter()
                .map(|p| sheet.cell(p).cloned().unwrap_or_default())
                .collect(),
            cut,
        });
    }

    pub(super) fn paste(&mut self, text: &str, tx: &mut Tx) {
        if !self.cell_clipboard_active(tx) {
            return;
        }
        if self.clip.as_ref().is_some_and(|c| !c.matches(text)) {
            self.clip = None;
        }
        let clip = self.clip.as_ref();
        let mut rows = Vec::new();
        let (w, h, repeat) = if let Some(c) = clip {
            (c.rect.cols() as usize, c.rect.rows() as usize, !c.cut)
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
        let (w, h) = (w as u32, h as u32);
        let dst =
            if repeat && selection.cols().is_multiple_of(w) && selection.rows().is_multiple_of(h) {
                selection
            } else {
                Rect::new(at, Pos::new(at.col + w - 1, at.row + h - 1))
            };
        if let Some(c) = clip {
            // Separate canvases have independent formulas. As with separate
            // documents, pasting into another one leaves the original intact.
            let moving = c.cut && c.project == self.current;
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
                for p in c.rect.iter() {
                    source.sheet.put(p, Cell::default());
                }
            }
            c.write(
                &mut project.tables[i].sheet,
                dst,
                moving,
                qualifier.as_deref(),
            );
        } else {
            let sheet = &mut project.tables[i].sheet;
            if repeat {
                for p in dst.iter() {
                    sheet.enter(p, &rows[0][0]);
                }
            } else {
                for (r, row) in rows.iter().enumerate() {
                    for (c, input) in row.iter().enumerate() {
                        sheet.enter(Pos::new(at.col + c as u32, at.row + r as u32), input);
                    }
                }
            }
        }
        if clip.is_some_and(|c| c.cut) {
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
