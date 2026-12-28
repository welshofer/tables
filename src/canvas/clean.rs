//! Change selected text values, leaving formulas and cell formatting alone.

use super::{Canvas, count};
use crate::engine::{Format, Value, functions::proper, value::literal_text};
use rune::Tx;

impl Canvas {
    pub(super) fn clean_text(&mut self, id: &str, tx: &mut Tx) {
        if self.is_typing()
            || self.command_blocked()
            || self.pressing
            || self.panning
            || (tx.text_focused() && tx.focused() != Some("quick-query"))
        {
            return;
        }
        let p = self.project();
        if !p.cells_selected() {
            self.refuse("Select text cells to clean up.", tx);
            return;
        }
        let i = p.active.0;
        let t = &p.tables[i];
        if t.pivot.is_some() {
            self.is_fixed(tx);
            return;
        }
        if (0..p.tables.len()).any(|i| self.cut_from(i)) {
            self.refuse(
                "Finish the cut-and-paste operation before cleaning text.",
                tx,
            );
            return;
        }
        let range = p.range();
        let mut formulas = 0;
        let mut changed = vec![];
        for (&at, cell) in t.sheet.cells() {
            if !(range.min.col..=range.max.col).contains(&at.col)
                || !(range.min.row..=range.max.row).contains(&at.row)
                || !t.col_visible(at.col)
                || !t.row_visible(at.row)
                || (t.sheet.header && at.row == 0)
                || (t.header_col && at.col == 0)
                || t.is_footer(at.row)
            {
                continue;
            }
            if cell.is_formula() {
                formulas += 1;
                continue;
            }
            if cell.style.control.is_some()
                || matches!(
                    cell.style.format,
                    Format::Menu(_) | Format::Checkbox | Format::Rating
                )
            {
                continue;
            }
            let Value::Text(text) = p.results.value(i, at) else {
                continue;
            };
            let next = match id {
                "trim-text" => text
                    .trim()
                    .split(' ')
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" "),
                "upper-text" => text.to_uppercase(),
                "lower-text" => text.to_lowercase(),
                "title-text" => proper(&text),
                _ => return,
            };
            if next != text.as_ref() {
                let input = if next.is_empty() {
                    String::new()
                } else if cell.style.format == Format::Text {
                    next
                } else {
                    literal_text(&next)
                };
                changed.push((at, input));
            }
        }
        let n = changed.len();
        if n > 0 {
            let p = self.project_mut();
            for (at, input) in changed {
                p.tables[i].sheet.enter(at, &input);
            }
            p.recalculate();
            let at = p.active.1;
            self.keep_in_view(i, at);
        }
        self.say(
            format!(
                "{} changed. {} skipped.",
                count(n, "text cell"),
                count(formulas, "formula cell")
            ),
            tx,
        );
        tx.instant();
    }
}
