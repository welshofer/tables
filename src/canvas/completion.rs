//! Text entered in a column can take the rest from a nearby text cell.

use super::{Canvas, completion_match::Prefix};
use crate::engine::{Format, Pos, Value, value};
use rune::InputCause::{Redo, Replace, Undo};
use rune::{Key, KeyEvent, LiveRegion, Tx};

#[derive(Default)]
pub(super) struct Completion {
    offered: Option<(usize, String)>,
    deleting: bool,
}

impl Canvas {
    pub(super) fn complete_text(&mut self, tx: &mut Tx) {
        let deleting = std::mem::take(&mut self.completion.deleting);
        self.completion.offered = None;
        let p = self.project();
        let (i, at) = p.active;
        let t = &p.tables[i];
        let (a, b) = self.input.range();
        let typed = self.input.text.as_str();
        let prefix = typed;
        if deleting
            || !self.autocompleting
            || self.spelling.document
            || matches!(tx.input_cause(), Some(Replace | Undo | Redo))
            || self.editing.is_none()
            || a != b
            || b != typed.len()
            || prefix.is_empty()
            || prefix.starts_with(['=', '\''])
            || !matches!(value::parse_literal(prefix).0, Value::Text(_))
            || (t.sheet.header && at.row == 0)
            || (t.header_col && at.col == 0)
            || t.is_footer(at.row)
            || !t.visible(at)
            || matches!(
                p.style().format,
                Format::Checkbox | Format::Rating | Format::Menu(_)
            )
        {
            return;
        }
        let total = t.total_row(&p.results, i);
        if total == Some(at.row) {
            return;
        }
        let Some(prefix) = Prefix::new(prefix) else {
            return;
        };
        let mut suffix = None;
        let mut above = t.visible_rows().filter(|&row| row < at.row).rev();
        let mut below = t.visible_rows().filter(|&row| row > at.row);
        loop {
            let rows = [above.next(), below.next()];
            if rows == [None, None] {
                break;
            }
            for row in rows.into_iter().flatten() {
                let pos = Pos::new(at.col, row);
                if !t.visible(pos) || (t.sheet.header && row == 0) || total == Some(row) {
                    continue;
                }
                if t.sheet
                    .cell(pos)
                    .is_none_or(|cell| cell.is_formula() || cell.input.starts_with('\''))
                {
                    continue;
                }
                let Value::Text(text) = p.results.value(i, pos) else {
                    continue;
                };
                if text.starts_with('=') || !matches!(value::parse_literal(&text).0, Value::Text(_))
                {
                    continue;
                }
                if let Some(ending) = prefix.suffix(&text) {
                    suffix = Some(ending.to_string());
                    break;
                }
            }
            if suffix.is_some() {
                break;
            }
        }
        drop((above, below));
        if let Some(suffix) = suffix {
            self.input.insert(&suffix);
            self.input.set_selection(b, self.input.text.len());
            self.completion.offered = Some((b, self.input.text.clone()));
            tx.announce(
                format!(
                    "Suggested “{}”. Return or Tab accepts it; Delete declines it.",
                    self.input.text
                ),
                LiveRegion::Polite,
            );
        }
    }

    fn refuse_completion(&mut self) -> bool {
        let Some((start, text)) = self.completion.offered.take() else {
            return false;
        };
        if self.input.text != text || self.input.range() != (start, text.len()) {
            return false;
        }
        self.input.insert("");
        true
    }

    pub(super) fn completion_key(&mut self, ev: &KeyEvent) -> bool {
        self.completion.deleting = matches!(ev.key, Key::Backspace | Key::Delete);
        if self.completion.deleting && self.refuse_completion() {
            self.completion.deleting = false;
            return true;
        }
        false
    }

    pub(super) fn toggle_completion(&mut self, tx: &mut Tx) {
        self.autocompleting = !self.autocompleting;
        if let Err(why) = self.settings.remember_completion(self.autocompleting) {
            self.refuse(why, tx);
        }
        self.changed();
        self.say(
            format!(
                "Automatic text completion is {}.",
                if self.autocompleting { "on" } else { "off" }
            ),
            tx,
        );
    }
}
