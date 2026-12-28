//! Notes on cells, as in Google Sheets: a mark in the corner, the text when the pointer rests on
//! it, and a card to write it.

use super::Canvas;
use super::view::{GUTTER, HEAD};
use crate::engine::{Pos, Tint};
use crate::theme::{Theme, font};
use rune::{Cursor, El, Icon, Key, KeyEvent, TextEdit, Tx, col, el, icon, row, text, text_input};
use uuid::Uuid;

const WIDTH: f32 = 236.0;
const HEIGHT: f32 = 132.0;

static MARK: Icon = Icon::svg(
    "note",
    r#"<svg viewBox="0 0 8 8" fill="currentColor"><path d="M0 0h8v8z"/></svg>"#,
);

/// The note being written.
pub(super) struct Draft {
    pub(super) table: Uuid,
    pub(super) at: Pos,
    pub(super) text: TextEdit,
}

impl Canvas {
    pub(super) fn begin_note(&mut self, tx: &mut Tx) {
        if !self.finish_command(tx) {
            return;
        }
        let p = self.project_mut();
        p.leave_overview();
        if !p.cells_selected() || !p.active_visible() || self.is_fixed(tx) {
            return;
        }
        let p = self.project_mut();
        let (i, at) = p.active;
        p.far = None;
        let table = &p.tables[i];
        let mut text = TextEdit::new(table.sheet.note(at).unwrap_or_default().to_owned());
        text.set_caret(text.text.len());
        let table = table.id;
        self.noting = Some(Draft { table, at, text });
        self.reveal_cell(i, at);
        tx.focus("note", false);
        tx.instant();
    }

    /// Puts the note that is being written on its cell. An empty one takes the note away.
    pub(super) fn end_note(&mut self) {
        let Some(Draft { table, at, text }) = self.noting.take() else {
            return;
        };
        let p = self.project_mut();
        if let Some(t) = p.tables.iter_mut().find(|t| t.id == table) {
            t.sheet.set_note(at, Some(text.text.trim_end()));
        }
        self.changed();
        // What comes next is a step of its own.
        self.record();
    }

    pub(super) fn delete_notes(&mut self, tx: &mut Tx) {
        self.noting = None;
        let p = self.project_mut();
        let (range, i) = (p.range(), p.active.0);
        for at in p.tables[i].sheet.noted(range) {
            if p.tables[i].visible(at) {
                p.tables[i].sheet.set_note(at, None);
            }
        }
        self.changed();
        tx.instant();
    }

    pub(super) fn note_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if ev.key == Key::Escape {
            self.noting = None;
            tx.blur();
            tx.instant();
            return true;
        }
        let done = match ev.key {
            Key::Enter => ev.mods.cmd && !(ev.mods.ctrl || ev.mods.shift || ev.mods.alt),
            _ => false,
        };
        if done {
            self.close_note(tx);
        }
        done
    }

    fn close_note(&mut self, tx: &mut Tx) {
        self.end_note();
        tx.blur();
        tx.instant();
    }
}

/// The mark in the corner of a cell that has a note.
pub(super) fn mark(t: &Theme, width: f32) -> El {
    let mark = icon(&MARK, 8.0).color(t.ink(Tint::Orange));
    mark.absolute(width - 8.0, 0.0).inert()
}

/// The card beside the cell whose note is being written.
pub(super) fn card(s: &Canvas, t: &Theme) -> Option<El> {
    let Draft {
        table,
        at,
        text: draft,
    } = s.noting.as_ref()?;
    let p = s.project();
    let table = p.tables.iter().find(|t| t.id == *table)?;
    let (pan, [left, top]) = (p.pan.get(), table.position.get());
    let [dx, dy] = table.pinned(pan);
    let x = GUTTER + table.x(at.col) + if at.col == 0 { dx } else { 0.0 };
    let y = table.title_height() + HEAD + table.y(at.row) + if at.row == 0 { dy } else { 0.0 };
    let [width, height] = s.world_viewport();
    // Beside the cell, on the side that has room, and never past the left edge of the window.
    let beside = x + table.sheet.width(at.col) + 6.0;
    let x = match pan[0] + left + beside + WIDTH + 8.0 <= width {
        true => beside,
        false => (x - WIDTH - 6.0).max(8.0 - pan[0] - left),
    };
    let lowest = height - pan[1] - top - HEIGHT - 8.0;
    let button = |key: &'static str, label: &'static str, ink| {
        el().key(key)
            .role("button")
            .label(label)
            .h(24.0)
            .px(8.0)
            .center()
            .radius(5.0)
            .hover(t.hover)
            .press(t.press)
            .cursor(Cursor::Pointer)
            .child(text(label).font(font(12.0, 550.0)).color(ink))
    };
    let field = text_input(draft, font(13.0, 400.0))
        .key("note")
        .label(format!("Note for {at}"))
        .placeholder("Write a note", t.muted)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(10.0)
        .py(8.0)
        .color(t.text)
        .caret(t.accent, t.accent.alpha(0.25))
        .no_focus_ring()
        .on_edit_opt(|s: &mut Canvas| s.noting.as_mut().map(|note| &mut note.text))
        .on_input_key(Canvas::note_key);
    let field = s.spelling_field(field, draft, "note");
    let card = col()
        .key("note-card")
        .absolute(x, y.min(lowest))
        .size(WIDTH, HEIGHT)
        .radius(9.0)
        .fill(t.bg.mix(t.fill(Tint::Yellow), 0.55))
        .border(1.0, t.edge)
        .shadow(6.0, 18.0, t.shadow)
        .child(field)
        .child(
            row()
                .w_full()
                .h(32.0)
                .px(4.0)
                .items_center()
                .child(button("note-delete", "Delete", t.danger).on_press(Canvas::delete_notes))
                .child(el().grow(1.0))
                .child(button("note-done", "Done", t.accent).on_press(Canvas::close_note)),
        );
    // It stays with its table when that is dragged.
    Some(
        el().absolute(0.0, 0.0)
            .live_offset(&table.position)
            .child(card),
    )
}
