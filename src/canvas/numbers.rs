//! A selected stepper changes a number, not its formula or its formatting.

use super::{Canvas, controls};
use crate::engine::{Format, NumericControl, NumericKind, Pos, Value, value};
use crate::theme::{Theme, font};
use rune::{El, Key, KeyEvent, Tx, col, el, text};
use uuid::Uuid;

impl Canvas {
    pub(super) fn add_stepper(&mut self, tx: &mut Tx) {
        self.add_number_control(NumericKind::Stepper, tx);
    }

    pub(super) fn add_slider(&mut self, tx: &mut Tx) {
        self.add_number_control(NumericKind::Slider, tx);
    }

    fn add_number_control(&mut self, kind: NumericKind, tx: &mut Tx) {
        if self.command_blocked() || !self.project().cells_selected() || self.is_fixed(tx) {
            return;
        }
        self.finish(true, tx);
        let p = self.project_mut();
        let (i, range) = (p.active.0, p.range());
        let t = &mut p.tables[i];
        for at in range.iter().filter(|&at| t.visible(at)).collect::<Vec<_>>() {
            if t.sheet.style(at).format == Format::Text && !t.sheet.input(at).is_empty() {
                let mut cell = t.sheet.cell(at).cloned().unwrap_or_default();
                cell.input = value::literal_text(&cell.input).into();
                t.sheet.put(at, cell);
            }
        }
        self.restyle(
            |s| {
                s.format = Format::Number;
                let values = s.control.unwrap_or_default().values();
                s.control = Some(NumericControl::new(kind, values).unwrap());
            },
            tx,
        );
    }

    pub(super) fn number_step(&mut self, id: Uuid, at: Pos, by: i8, tx: &mut Tx) {
        if self.command_blocked() {
            return;
        }
        self.finish(true, tx);
        let p = self.project();
        let Some(i) = p.tables.iter().position(|t| t.id == id) else {
            return;
        };
        let t = &p.tables[i];
        if p.active != (i, at) || !p.cells_selected() || !t.visible(at) {
            return;
        }
        let mut cell = t.sheet.cell(at).cloned().unwrap_or_default();
        let Some(control) = cell.style.control else {
            return;
        };
        let value = p.results.value(i, at);
        let empty = value == Value::Empty;
        let old = match value {
            _ if cell.is_formula() => {
                self.notice = Some("A formula sets this cell.");
                return;
            }
            Value::Num(n) => n,
            Value::Empty => 0.0,
            _ => {
                self.notice = Some("Enter a number in this cell first.");
                return;
            }
        };
        let [min, max, _] = control.values();
        if !empty && (old < min || old > max) {
            self.notice = Some("This value is outside the stepper’s limits.");
            return;
        }
        if (by > 0 && old >= max) || (by < 0 && old <= min) {
            self.number_open = Some((p.id, id, at));
            return;
        }
        let next = if empty && old < min {
            min
        } else if empty && old > max {
            max
        } else {
            control.next(old, by)
        };
        if next == old && !empty {
            self.number_open = Some((p.id, id, at));
            return;
        }
        cell.input = next.to_string().into();
        self.project_mut().leave_overview();
        self.reveal_cell(i, at);
        let p = self.project_mut();
        p.far = None;
        let t = &mut p.tables[i];
        let blank = t.before_entry([at.row]);
        t.sheet.put(at, cell);
        t.after_entry(blank, |_| false);
        p.recalculate();
        self.number_open = Some((p.id, id, at));
        self.notice = None;
        tx.blur();
        tx.instant();
    }

    pub(super) fn number_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.command_blocked() || ev.mods != Default::default() || self.is_typing() {
            return false;
        }
        let p = self.project();
        let (i, at) = (p.active.0, p.cell());
        let id = p.tables[i].id;
        if !p.cells_selected()
            || !p.active_visible()
            || p.style().control.is_none()
            || self.formula_text(i, at).is_some()
        {
            self.number_open = None;
            return false;
        }
        let open = self.number_open == Some((p.id, id, at)) && p.far.is_none();
        let slider = p
            .style()
            .control
            .is_some_and(|c| c.kind() == NumericKind::Slider);
        match ev.key {
            Key::Enter | Key::Text(_)
                if ev.key == Key::Enter || matches!(&ev.key, Key::Text(v) if v == " ") =>
            {
                self.project_mut().leave_overview();
                self.project_mut().select_cell();
                self.reveal_cell(i, at);
                self.number_open = (!open).then_some((self.project().id, id, at));
                tx.blur();
            }
            Key::Escape if open => {
                self.number_open = None;
                tx.blur();
            }
            Key::Up | Key::Down if open => {
                self.number_step(id, at, if ev.key == Key::Up { 1 } else { -1 }, tx)
            }
            Key::Left | Key::Right if open && slider => {
                self.number_step(id, at, if ev.key == Key::Right { 1 } else { -1 }, tx)
            }
            _ => return false,
        }
        tx.instant();
        true
    }
}

pub(super) fn buttons(s: &Canvas, i: usize, at: Pos, [w, h]: [f32; 2], t: &Theme) -> Option<El> {
    let p = s.project();
    if p.active != (i, at) || !p.cells_selected() || s.editing.is_some() {
        return None;
    }
    let table = &p.tables[i];
    let control = table.sheet.style(at).control?;
    if control.kind() != NumericKind::Stepper {
        return None;
    }
    let n = match p.results.value(i, at) {
        Value::Num(n) => n,
        Value::Empty => 0.0,
        _ => return None,
    };
    let [min, max, step] = control.values();
    let id = table.id;
    let height = h.min(32.0);
    let buttons = [1, -1].map(|by| {
        let button = el()
            .role("button")
            .label(if by > 0 {
                "Increase Value"
            } else {
                "Decrease Value"
            })
            .size(24.0, height / 2.0)
            .center()
            .hover(t.hover)
            .disabled(
                table.sheet.cell(at).is_some_and(|c| c.is_formula())
                    || if by > 0 { n >= max } else { n <= min },
            )
            .child(
                text(if by > 0 { "▲" } else { "▼" })
                    .font(font(9.0, 500.0))
                    .color(t.muted),
            )
            .on_press(move |s: &mut Canvas, tx: &mut Tx| s.number_step(id, at, by, tx));
        controls::within(
            button,
            i,
            at,
            [w - 25.0, if by > 0 { 0.0 } else { height / 2.0 }],
        )
    });
    Some(
        col()
            .key(format!("table-{i}-{at}-stepper"))
            .role("group")
            .label(format!("Stepper for {at}, {n}"))
            .help(format!("Values from {min} to {max}, in steps of {step}."))
            .focusable(true)
            .absolute(w - 25.0, (h - height) / 2.0)
            .size(24.0, height)
            .children(buttons)
            .a11y_action("increase", "Increase Value", move |s: &mut Canvas, tx| {
                s.number_step(id, at, 1, tx)
            })
            .a11y_action("decrease", "Decrease Value", move |s: &mut Canvas, tx| {
                s.number_step(id, at, -1, tx)
            })
            .on_key(Canvas::number_key),
    )
}
