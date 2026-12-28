//! A caption belongs to its table, even when it isn't shown.

use super::{Canvas, Table, view};
use crate::theme::{Theme, font};
use rune::{Align, El, Key, KeyEvent, Phase, TextEdit, Tx, text, text_input};
use uuid::Uuid;

pub(super) struct Draft {
    table: Uuid,
    text: TextEdit,
}

impl Table {
    pub(super) fn title_height(&self) -> f32 {
        if self.show_title { view::TITLE } else { 0.0 }
    }

    pub(super) fn caption_height(&self) -> f32 {
        if self.show_caption { 32.0 } else { 0.0 }
    }
}

impl Canvas {
    pub(super) fn begin_caption(&mut self, id: Uuid, tx: &mut Tx) {
        if self.pressing || self.panning || self.busy() {
            return;
        }
        self.finish(true, tx);
        let p = self.project();
        let Some(i) = p.tables.iter().position(|t| t.id == id && t.show_caption) else {
            return;
        };
        if self.refuse_locked(self.project().tables[i].locked, tx) {
            return;
        }
        self.deselect_chart(tx);
        self.project_mut().leave_overview();
        let room = self.world_viewport();
        let p = self.project_mut();
        p.selected = vec![i];
        p.far = None;
        let t = &p.tables[i];
        let [px, py] = p.pan.get();
        let [x, y] = t.position.get();
        let [w, h] = t.size();
        let left = x + view::GUTTER + px;
        let top = y + h - t.caption_height() + py;
        let wide = (w - view::GUTTER).min(room[0] - 16.0);
        p.pan_to([
            px + (8.0 - left).max(0.0) - (left + wide + 8.0 - room[0]).max(0.0),
            py + (8.0 - top).max(0.0) - (top + t.caption_height() + 8.0 - room[1]).max(0.0),
        ]);
        let mut text = TextEdit::new(p.tables[i].caption.clone());
        text.set_selection(0, text.text.len());
        self.captioning = Some(Draft { table: id, text });
        tx.focus("table-caption", false);
        tx.instant();
    }

    pub(super) fn end_caption(&mut self, commit: bool) {
        let Some(Draft { table, text }) = self.captioning.take() else {
            return;
        };
        if commit {
            let p = self.project_mut();
            if let Some(t) = p.tables.iter_mut().find(|t| t.id == table) {
                t.caption = text.text.replace(['\n', '\r'], " ");
            }
            self.record();
        }
    }

    fn caption_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        match ev.key {
            Key::Enter | Key::Tab | Key::Escape => self.end_caption(ev.key != Key::Escape),
            Key::Command('z') => self.undo(ev.mods.shift, tx),
            _ => return false,
        }
        tx.blur();
        tx.instant();
        true
    }
}

pub(super) fn view(s: &Canvas, i: usize, t: &Theme, width: f32, y: f32) -> Option<El> {
    let table = &s.project().tables[i];
    if !table.show_caption {
        return None;
    }
    let id = table.id;
    let draft = s.captioning.as_ref().filter(|d| d.table == id);
    let width = if draft.is_some() {
        width.min(s.world_viewport()[0] - 16.0 + view::GUTTER)
    } else {
        width
    };
    let words = match draft {
        Some(draft) => text_input(&draft.text, font(13.0, 400.0))
            .key("table-caption")
            .label(format!("Caption for {}", table.name))
            .single_line()
            .caret(t.accent, t.accent.alpha(0.2))
            .no_focus_ring()
            .on_edit_opt(|s: &mut Canvas| s.captioning.as_mut().map(|d| &mut d.text))
            .on_input_key(Canvas::caption_key)
            .on_focus_change(move |s: &mut Canvas, on, _| {
                if !on
                    && s.shortcuts.is_none()
                    && s.settings.panel.is_none()
                    && s.captioning.as_ref().is_some_and(|d| d.table == id)
                {
                    s.end_caption(true);
                }
            }),
        None => {
            let label = if table.caption.is_empty() {
                "Double-click to add a caption"
            } else {
                &table.caption
            };
            text(label)
                .key(format!("table-{i}-caption"))
                .role("button")
                .label(format!("Caption for {}: {label}", table.name))
                .focusable(true)
                .font(font(13.0, 400.0))
                .truncate_fade()
                .a11y_action("edit", "Edit Caption", move |s: &mut Canvas, tx| {
                    s.begin_caption(id, tx)
                })
                .on_key(move |s: &mut Canvas, ev, tx| {
                    if ev.key != Key::Enter {
                        return false;
                    }
                    s.begin_caption(id, tx);
                    true
                })
                .on_drag(move |s: &mut Canvas, d, tx| {
                    if d.phase != Phase::Up || d.cancelled() || d.dx.hypot(d.dy) > 4.0 {
                        return;
                    }
                    if d.clicks == 2 {
                        s.begin_caption(id, tx);
                    } else {
                        s.press_named(&format!("table-{i}-title"), rune::a11y::Action::Click, tx);
                        tx.focus(format!("table-{i}-caption"), true);
                    }
                })
        }
    };
    Some(
        words
            .absolute(view::GUTTER, y)
            .size(width - view::GUTTER, table.caption_height())
            .px(8.0)
            .align_y(Align::Center)
            .color(t.muted),
    )
}
