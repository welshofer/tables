//! Widths and heights of the selected visible columns and rows.

use super::{Canvas, Table};
use crate::engine::{Pos, Rect};
use crate::theme::{Theme, font};
use rune::{Align, El, Key, TextEdit, Tx, col, el, row, text, text_input};
use uuid::Uuid;

pub(super) struct Draft {
    project: Uuid,
    table: Uuid,
    range: Rect,
    shape: (u32, u32, u64),
    cols: bool,
    axes: Vec<u32>,
    initial: String,
}

fn current(t: &Table, axis: u32, cols: bool) -> f32 {
    if cols {
        t.sheet.width(axis)
    } else {
        t.height(axis)
    }
}

impl Canvas {
    pub(super) fn size_selection(&self, cols: bool) -> Option<(usize, Vec<u32>)> {
        let p = self.project();
        if p.chart.is_some() || p.selected.len() > 1 {
            return None;
        }
        let i = p.selected.first().copied().unwrap_or(p.active.0);
        let t = &p.tables[i];
        let r = if p.selected.is_empty() {
            p.structure_range()
        } else {
            Rect::new(Pos::new(0, 0), Pos::new(t.cols - 1, t.rows - 1))
        };
        let axes: Vec<_> = if cols {
            t.visible_cols()
                .filter(|c| (r.min.col..=r.max.col).contains(c))
                .collect()
        } else {
            t.visible_rows()
                .filter(|r0| (r.min.row..=r.max.row).contains(r0))
                .collect()
        };
        (!axes.is_empty()).then_some((i, axes))
    }

    fn size_blocked(&self) -> bool {
        self.command_blocked() || self.pressing || self.panning || self.project().locked_selection()
    }

    fn set_sizes(&mut self, cols: bool, value: Option<f32>, tx: &mut Tx) {
        if self.size_blocked() {
            return;
        }
        let Some((i, axes)) = self.size_selection(cols) else {
            return;
        };
        for axis in axes {
            if cols {
                let width = value.unwrap_or_else(|| self.project().fitted_width(i, axis));
                let width = crate::engine::sheet::column_width(width);
                let table = &mut self.project_mut().tables[i];
                if table.sheet.width(axis) != width
                    && let Some(pivot) = &mut table.pivot
                {
                    pivot.auto_widths.remove(&axis);
                }
                table.sheet.set_width(axis, width);
            } else if let Some(height) = value {
                self.project_mut().tables[i].heights.insert(axis, height);
            } else {
                self.project_mut().tables[i].heights.remove(&axis);
            }
        }
        self.project_mut().fit_rows();
        tx.instant();
    }

    pub(super) fn even_sizes(&mut self, cols: bool, tx: &mut Tx) {
        let Some((i, axes)) = self.size_selection(cols).filter(|(_, axes)| axes.len() > 1) else {
            return;
        };
        let table = &self.project().tables[i];
        let value = axes
            .iter()
            .map(|&axis| current(table, axis, cols))
            .sum::<f32>()
            / axes.len() as f32;
        self.set_sizes(cols, Some(value), tx);
    }

    fn fit_sizes(&mut self, cols: bool, tx: &mut Tx) {
        if self.size_blocked() {
            return;
        }
        self.end_rename(true);
        self.finish(true, tx);
        self.set_sizes(cols, None, tx);
    }

    fn begin_size(&mut self, cols: bool, tx: &mut Tx) {
        if self.size_blocked() {
            return;
        }
        self.finish(true, tx);
        let Some((i, axes)) = self.size_selection(cols) else {
            return;
        };
        let p = self.project();
        let table = &p.tables[i];
        let value = current(table, axes[0], cols);
        let same = axes.iter().all(|&axis| current(table, axis, cols) == value);
        let initial = if same {
            value.to_string()
        } else {
            String::new()
        };
        let mut text = TextEdit::new(initial.clone());
        text.set_selection(0, text.text.len());
        let draft = Draft {
            project: p.id,
            table: table.id,
            range: p.range(),
            shape: (table.cols, table.rows, p.reshaped),
            cols,
            axes,
            initial,
        };
        self.size_inputs[usize::from(!cols)] = text;
        self.sizing = Some(draft);
        tx.focus(if cols { "column-width" } else { "row-height" }, false);
        tx.instant();
    }

    pub(super) fn end_size(&mut self, commit: bool, tx: &mut Tx) {
        let Some(d) = self.sizing.take().filter(|_| commit) else {
            return;
        };
        let input = &self.size_inputs[usize::from(!d.cols)].text;
        if *input == d.initial {
            return;
        }
        let p = self.project();
        let selected = self.size_selection(d.cols);
        let valid = selected.as_ref().is_some_and(|(i, axes)| {
            let t = &p.tables[*i];
            p.id == d.project
                && t.id == d.table
                && p.range() == d.range
                && (t.cols, t.rows, p.reshaped) == d.shape
                && *axes == d.axes
        });
        let value = input.trim().parse::<f32>().ok().filter(|v| {
            v.is_finite()
                && if d.cols {
                    (32.0..=800.0).contains(v)
                } else {
                    (20.0..=1000.0).contains(v)
                }
        });
        if valid && value.is_some() && value == d.initial.parse::<f32>().ok() {
            return;
        }
        self.notice = if !valid {
            Some("The selection changed. Enter the size again.")
        } else if value.is_none() {
            Some(if d.cols {
                "Enter a width from 32 to 800 points."
            } else {
                "Enter a height from 20 to 1,000 points."
            })
        } else {
            None
        };
        if let Some(message) = self.notice {
            tx.announce(message, rune::LiveRegion::Assertive);
        } else {
            self.set_sizes(d.cols, value, tx);
            self.record();
        }
    }
}

pub(super) fn controls(s: &Canvas, t: &Theme) -> Option<El> {
    let field = |cols| {
        let (i, axes) = s.size_selection(cols)?;
        let table = &s.project().tables[i];
        let value = current(table, axes[0], cols);
        let same = axes.iter().all(|&axis| current(table, axis, cols) == value);
        let fallback = TextEdit::new(if same {
            value.to_string()
        } else {
            String::new()
        });
        let draft = s.sizing.as_ref().filter(|d| d.cols == cols);
        let edit = draft.map_or(&fallback, |_| &s.size_inputs[usize::from(!cols)]);
        let (key, title) = if cols {
            ("column-width", "Column Width")
        } else {
            ("row-height", "Row Height")
        };
        let input = text_input(edit, font(12.0, 400.0))
            .key(key)
            .label(format!("{title} in Points"))
            .placeholder("Multiple", t.muted)
            .single_line()
            .size(64.0, 28.0)
            .px(6.0)
            .radius(5.0)
            .fill(t.field)
            .color(t.text)
            .align_y(Align::Center)
            .on_focus_change(move |s: &mut Canvas, on, tx| {
                if on && s.sizing.is_none() {
                    s.begin_size(cols, tx)
                } else if !on && s.settings.panel.is_none() {
                    s.end_size(true, tx)
                }
            })
            .on_edit(move |s: &mut Canvas| &mut s.size_inputs[usize::from(!cols)])
            .on_input_key(|s: &mut Canvas, ev, tx| {
                match ev.key {
                    Key::Enter | Key::Escape => s.end_size(ev.key == Key::Enter, tx),
                    Key::Command('z') => s.undo(ev.mods.shift, tx),
                    _ => return false,
                }
                tx.blur();
                true
            });
        let fit = el()
            .key(if cols { "width-fit" } else { "height-fit" })
            .role("button")
            .label(if cols { "Fit Columns" } else { "Fit Rows" })
            .focusable(true)
            .size(36.0, 28.0)
            .radius(5.0)
            .fill(t.field)
            .hover(t.hover)
            .center()
            .child(text("Fit").font(font(12.0, 500.0)).color(t.text))
            .on_press(move |s: &mut Canvas, tx: &mut Tx| s.fit_sizes(cols, tx))
            .on_key(move |s: &mut Canvas, ev, tx| {
                if ev.mods != Default::default()
                    || !(ev.key == Key::Enter || matches!(&ev.key, Key::Text(v) if v == " "))
                {
                    return false;
                }
                s.fit_sizes(cols, tx);
                true
            });
        Some(
            row()
                .w_full()
                .items_center()
                .gap(5.0)
                .child(text(title).font(font(11.5, 500.0)).color(t.muted).grow(1.0))
                .child(input)
                .child(fit),
        )
    };
    Some(
        col()
            .key("table-dimensions")
            .w_full()
            .gap(8.0)
            .children([field(true), field(false)].into_iter().flatten()),
    )
}
