//! Limits and steps are applied to the selected controls together, after validation.

use super::{Canvas, Project, Table};
use crate::engine::Rect;
use crate::theme::{Theme, font};
use rune::{El, Key, TextEdit, Tx, col, row, text, text_input};
use uuid::Uuid;

pub(super) struct Draft {
    project: Uuid,
    table: Uuid,
    parts: Vec<Rect>,
    shape: (u32, u32, u64),
    field: usize,
    initial: String,
}

pub(super) struct Cache {
    parts: Vec<Rect>,
    table: Table,
    values: Option<[Option<f64>; 3]>,
}

impl Project {
    fn number_values(&self) -> Option<[Option<f64>; 3]> {
        if !self.cells_selected() {
            return None;
        }
        let (parts, table) = (self.ranges(), &self.tables[self.active.0]);
        let mut cache = self.number_cache.borrow_mut();
        if let Some(c) = cache
            .as_ref()
            .filter(|c| c.parts == parts && c.table.alike(table))
        {
            return c.values;
        }
        let mut values: Option<[Option<f64>; 3]> = None;
        for (&at, cell) in table.sheet.cells() {
            if !(parts.iter().any(|r| r.contains(at)) && table.visible(at)) {
                continue;
            }
            let Some(control) = cell.style.control else {
                continue;
            };
            let next = control.values();
            match values.as_mut() {
                None => values = Some(next.map(Some)),
                Some(values) => {
                    for (value, next) in values.iter_mut().zip(next) {
                        if *value != Some(next) {
                            *value = None;
                        }
                    }
                }
            }
        }
        *cache = Some(Cache {
            parts,
            table: table.clone(),
            values,
        });
        values
    }
}

impl Canvas {
    fn begin_number_field(&mut self, field: usize, tx: &mut Tx) {
        if self.command_blocked() {
            return;
        }
        self.finish(true, tx);
        let p = self.project();
        let t = &p.tables[p.active.0];
        let Some(values) = p.number_values() else {
            return;
        };
        let initial = values[field].map(|v| v.to_string()).unwrap_or_default();
        let draft = Draft {
            project: p.id,
            table: t.id,
            parts: p.ranges(),
            shape: (t.cols, t.rows, p.reshaped),
            field,
            initial: initial.clone(),
        };
        let mut edit = TextEdit::new(initial);
        edit.set_selection(0, edit.text.len());
        self.number_inputs[field] = edit;
        self.number_draft = Some(draft);
        tx.focus(format!("number-field-{field}"), false);
        tx.instant();
    }

    pub(super) fn end_number_field(&mut self, commit: bool, tx: &mut Tx) {
        let Some(d) = self.number_draft.take().filter(|_| commit) else {
            return;
        };
        let input = &self.number_inputs[d.field].text;
        if *input == d.initial {
            self.notice = None;
            return;
        }
        let p = self.project();
        let i = p.active.0;
        let t = &p.tables[i];
        let result = (|| {
            if p.id != d.project
                || t.id != d.table
                || p.ranges() != d.parts
                || (t.cols, t.rows, p.reshaped) != d.shape
            {
                return Err("The selection changed. Enter the setting again.");
            }
            let n = input.trim().parse::<f64>().map_err(|_| "Enter a number.")?;
            let mut changes = Vec::new();
            let cells = d.parts.iter().flat_map(Rect::iter);
            for at in cells.filter(|&at| t.visible(at)) {
                if let Some(control) = t.sheet.style(at).control {
                    let next = control.changed(d.field, n)?;
                    if next != control {
                        changes.push((at, next));
                    }
                }
            }
            Ok(changes)
        })();
        match result {
            Err(message) => {
                self.notice = Some(message);
                tx.announce(message, rune::LiveRegion::Assertive);
            }
            Ok(changes) => {
                self.notice = None;
                if changes.is_empty() {
                    return;
                }
                let p = self.project_mut();
                for (at, control) in changes {
                    let mut cell = p.tables[i].sheet.cell(at).cloned().unwrap_or_default();
                    cell.style.control = Some(control);
                    p.tables[i].sheet.put(at, cell);
                }
                p.recalculate();
                self.notice = None;
                self.record();
            }
        }
        tx.instant();
    }
}

pub(super) fn controls(s: &Canvas, t: &Theme) -> Option<El> {
    let values = s.project().number_values()?;
    let fields = ["Minimum", "Maximum", "Step"]
        .into_iter()
        .enumerate()
        .map(|(field, label)| {
            let fallback = TextEdit::new(values[field].map(|v| v.to_string()).unwrap_or_default());
            let edit = if s.number_draft.as_ref().is_some_and(|d| d.field == field) {
                &s.number_inputs[field]
            } else {
                &fallback
            };
            let input = text_input(edit, font(12.0, 400.0))
                .key(format!("number-field-{field}"))
                .label(label)
                .placeholder("Multiple", t.muted)
                .single_line()
                .w(104.0)
                .h(28.0)
                .px(8.0)
                .radius(5.0)
                .fill(t.field)
                .color(t.text)
                .on_edit(move |s: &mut Canvas| &mut s.number_inputs[field])
                .on_focus_change(move |s: &mut Canvas, on, tx| {
                    if on && !s.number_draft.as_ref().is_some_and(|d| d.field == field) {
                        s.begin_number_field(field, tx)
                    } else if !on && !s.reading_panel() {
                        s.end_number_field(true, tx)
                    }
                })
                .on_input_key(|s: &mut Canvas, ev, tx| {
                    match ev.key {
                        Key::Enter | Key::Escape => s.end_number_field(ev.key == Key::Enter, tx),
                        _ => return false,
                    }
                    tx.blur();
                    true
                });
            row()
                .w_full()
                .items_center()
                .gap(5.0)
                .child(text(label).font(font(12.0, 500.0)).color(t.muted).grow(1.0))
                .child(input)
        });
    Some(
        col()
            .key("number-options")
            .w_full()
            .gap(5.0)
            .children(fields),
    )
}
