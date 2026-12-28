//! Escape leaves cells for objects. Tab visits objects without losing the cell selection.

use super::{Canvas, Key, KeyEvent, Place};
use rune::Tx;

impl Canvas {
    pub(super) fn canvas_keyboard(tx: &Tx) -> bool {
        tx.focused()
            .is_none_or(|key| [Place::Cell.key(), Place::Bar.key(), "words", "note"].contains(&key))
    }

    pub(super) fn focus_inspector(&mut self, tx: &mut Tx) {
        if self.busy() || self.pressing || self.panning {
            return;
        }
        if tx.focus_within("inspector-content") {
            if self
                .wording
                .as_ref()
                .is_some_and(|d| d.part != super::charts::words::Part::Words)
            {
                self.done_typing(tx);
            }
            tx.blur();
        } else {
            self.finish(true, tx);
            self.inspector = true;
            tx.focus("inspector-content", true);
        }
        self.changed();
        tx.instant();
    }

    pub(super) fn object_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if ev.key == Key::Escape {
            if self.notice.take().is_some() || self.said.take().is_some() {
                tx.instant();
                return true;
            }
        }
        let p = self.project();
        let selected = p
            .chart
            .map(|i| p.tables.len() + i)
            .or_else(|| p.selected.last().copied());
        match ev.key {
            Key::Escape if selected.is_none() => {
                let i = p.active.0;
                self.project_mut().selected = vec![i];
            }
            Key::Escape if selected.is_some() && self.chart_data.is_none() => {
                self.deselect_chart(tx);
                self.project_mut().selected.clear();
                let (i, at) = self.project().active;
                self.keep_in_view(i, at);
            }
            Key::Tab if selected.is_some() && self.chart_data.is_none() => {
                let count = p.tables.len() + p.charts.len();
                let from = selected.unwrap();
                let next = if ev.mods.shift {
                    (from + count - 1) % count
                } else {
                    (from + 1) % count
                };
                let p = self.project_mut();
                p.mixed.clear();
                p.selected.clear();
                p.chart = None;
                let (at, size) = if next < p.tables.len() {
                    p.selected.push(next);
                    (p.tables[next].position.get(), p.tables[next].size())
                } else {
                    let i = next - p.tables.len();
                    p.chart = Some(i);
                    (p.charts[i].position.get(), p.charts[i].size)
                };
                let room = self.world_viewport();
                let p = self.project();
                let mut pan = p.pan.get();
                for axis in 0..2 {
                    let start = at[axis] + pan[axis];
                    let end = start + size[axis].min(room[axis] - 32.0);
                    if start < 16.0 {
                        pan[axis] += 16.0 - start;
                    } else if end > room[axis] - 16.0 {
                        pan[axis] -= end - room[axis] + 16.0;
                    }
                }
                p.pan_to(pan);
            }
            Key::Enter if p.chart.is_none() && !p.selected.is_empty() => {
                let i = *p.selected.last().unwrap();
                let p = self.project_mut();
                if p.active.0 != i {
                    p.active = (i, p.tables[i].first_cell());
                    p.far = None;
                }
                p.selected.clear();
                let (i, at) = p.active;
                self.keep_in_view(i, at);
                self.begin(Place::Cell, None, tx);
            }
            _ => return false,
        }
        tx.instant();
        true
    }
}
