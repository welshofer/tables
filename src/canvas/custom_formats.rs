//! A pattern is a draft until it is finished, not a formatting step on every keystroke.

use super::{Canvas, formats, menus::Row};
use crate::engine::{
    Format, Rect, Value,
    numeral::Numeral,
    pattern::{self, Pattern},
};
use crate::theme::{Theme, font};
use crate::ui;
use rune::{
    El, Key, KeyEvent, LiveRegion, PopupItem, PopupMenu, TextEdit, Tx, col, text, text_input,
};
use uuid::Uuid;

pub(super) struct Draft {
    target: (Uuid, Uuid, Vec<Rect>),
    format: Format,
    original: String,
    touched: bool,
    pub(super) text: TextEdit,
}

pub(super) fn own(format: Format) -> bool {
    matches!(format, Format::Custom(_))
        && Numeral::of(format).is_none()
        && ![
            formats::NUMBERS,
            formats::MONEY,
            formats::DATES,
            formats::FRACTIONS,
        ]
        .iter()
        .flat_map(|rows| rows.iter())
        .any(|row| matches!(row, Row::Do(_, id, _) if formats::is(format, id)))
}

impl Canvas {
    pub(super) fn begin_custom_format(&mut self, tx: &mut Tx) {
        self.finish(true, tx);
        let p = self.project();
        let current = p.results.format(p.active.0, p.cell());
        let original = match current {
            Format::Custom(pat) if Numeral::of(current).is_none() => pat.text().to_owned(),
            Format::Currency => "\"$\"#,##0.00".into(),
            Format::Percent => "0.##%".into(),
            Format::Date if p.results.display(p.active.0, p.cell()).contains(':') => {
                "mmm d, yyyy h:mm am/pm".into()
            }
            Format::Date => "mmm d, yyyy".into(),
            Format::Number => "#,##0.######".into(),
            Format::Auto if p.style().decimals.is_some() => "0".into(),
            _ => "General".into(),
        };
        let original = p.style().decimals.map_or(original.clone(), |places| {
            Pattern::new(&original)
                .with_decimals(places)
                .text()
                .to_owned()
        });
        let mut edit = TextEdit::new(original.clone());
        edit.set_selection(0, edit.text.len());
        self.custom_format = Some(Draft {
            target: (p.id, p.tables[p.active.0].id, p.ranges()),
            format: p.style().format,
            original,
            touched: false,
            text: edit,
        });
        self.inspector = true;
        self.organizing = false;
        tx.focus("custom-format-input", true);
        tx.instant();
    }

    pub(super) fn end_custom_format(&mut self, commit: bool, tx: &mut Tx) {
        let Some(draft) = self.custom_format.take() else {
            return;
        };
        let (undo, redo) = draft.text.history_len();
        let untouched = draft.text.text == draft.original
            && undo == 0
            && (draft.text.is_pristine() || redo > 0);
        if !commit || (!draft.touched && untouched) {
            return;
        }
        let p = self.project();
        if draft.target != (p.id, p.tables[p.active.0].id, p.ranges())
            || p.style().format != draft.format
        {
            self.notice = Some("The selection changed. Choose Custom Number Format again.");
        } else if let Err(message) = pattern::check(&draft.text.text) {
            self.notice = Some(message);
        } else {
            let format = Format::Custom(Pattern::new(&draft.text.text));
            // This also runs while the pointer that ends the draft is still down.
            self.restyle_selection(
                |style, _| {
                    style.format = format;
                    style.control = None;
                    style.decimals = None;
                },
                tx,
            );
            self.record();
            return;
        }
        tx.announce(self.notice.unwrap(), LiveRegion::Assertive);
    }

    fn custom_format_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        match ev.key {
            Key::Enter => {
                if let Some(draft) = &self.custom_format
                    && pattern::check(&draft.text.text).is_err()
                {
                    tx.announce(
                        pattern::check(&draft.text.text).unwrap_err(),
                        LiveRegion::Assertive,
                    );
                    return true;
                }
                if let Some(draft) = &mut self.custom_format {
                    draft.touched = true;
                }
                self.end_custom_format(true, tx);
            }
            Key::Escape => self.end_custom_format(false, tx),
            Key::Command('z') => {
                if let Some(draft) = &mut self.custom_format {
                    draft.text.key(ev, None);
                }
                tx.focus("custom-format-input", false);
                tx.instant();
                return true;
            }
            _ => return false,
        }
        tx.blur();
        tx.instant();
        true
    }
}

pub(super) fn panel(s: &Canvas, t: &Theme) -> Option<El> {
    let draft = s.custom_format.as_ref()?;
    let target = draft.target.clone();
    let open = move |s: &Canvas| s.custom_format.as_ref().is_some_and(|d| d.target == target);
    let [of_field, of_presets] = [(); 2].map(|()| open.clone());
    let p = s.project();
    let sample = match p.results.value(p.active.0, p.cell()) {
        Value::Num(n) => n,
        _ => 1234.567,
    };
    let preview = match pattern::check(&draft.text.text) {
        Ok(()) => format!("Example: {}", pattern::text(sample, &draft.text.text)),
        Err(message) => message.to_owned(),
    };
    let field = text_input(&draft.text, font(12.0, 400.0))
        .key("custom-format-input")
        .label("Custom Number Format")
        .single_line()
        .w_full()
        .h(30.0)
        .px(8.0)
        .radius(6.0)
        .fill(t.field)
        .color(t.text)
        .on_edit_opt(|s: &mut Canvas| s.custom_format.as_mut().map(|d| &mut d.text))
        .on_input_key(Canvas::custom_format_key)
        .on_focus_change(move |s: &mut Canvas, on, tx| {
            if !on && !s.reading_panel() && !tx.focus_within("custom-format-group") && of_field(s) {
                s.end_custom_format(true, tx);
            }
        });
    let presets = ui::button(t, "custom-format-examples", "Format Examples")
        .on_key(|s: &mut Canvas, ev, tx| {
            matches!(ev.key, Key::Escape | Key::Command('z')) && s.custom_format_key(ev, tx)
        })
        .on_focus_change(move |s: &mut Canvas, on, tx| {
            if !on && !s.reading_panel() && !tx.focus_within("custom-format-group") && of_presets(s)
            {
                s.end_custom_format(true, tx);
            }
        })
        .preserve_focus_on_press(true)
        .child(
            text("Format Examples")
                .font(font(12.0, 500.0))
                .color(t.text),
        )
        .on_press(move |_s: &mut Canvas, tx: &mut Tx| {
            let open = open.clone();
            let mut menu = PopupMenu::new();
            for (label, rows) in [
                ("Numbers", formats::NUMBERS),
                ("Dates and Times", formats::DATES),
            ] {
                let mut group = PopupMenu::new();
                for row in rows {
                    if let Row::Do(name, id, _) = row {
                        let pat = id.strip_prefix("pattern:").unwrap_or(if *id == "date" {
                            "mmm d, yyyy"
                        } else {
                            "#,##0.00"
                        });
                        group = group.item(PopupItem::new(format!("custom:{pat}"), *name));
                    }
                }
                menu = menu.submenu(label, group);
            }
            tx.popup_menu(
                menu,
                "custom-format-examples",
                move |s: &mut Canvas, id, tx| {
                    if let Some(pat) =
                        id.and_then(|id| id.strip_prefix("custom:").map(str::to_owned))
                        && open(s)
                        && let Some(draft) = &mut s.custom_format
                    {
                        draft.touched = true;
                        draft.text = TextEdit::new(pat);
                        draft.text.set_selection(0, draft.text.text.len());
                        tx.focus("custom-format-input", true);
                    }
                },
            );
        });
    Some(
        col()
            .key("custom-format-group")
            .w_full()
            .gap(6.0)
            .child(field)
            .child(
                text(&preview)
                    .key("custom-format-preview")
                    .label(preview)
                    .font(font(11.0, 400.0))
                    .color(t.muted)
                    .truncate(),
            )
            .child(presets),
    )
}
