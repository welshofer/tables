//! Full notices and the last ten, kept for this app session without changing saved canvases.

use super::{Canvas, xlsx_read::Workbook};
use crate::theme::{Theme, font};
use crate::ui;
use rune::{El, LiveRegion, ScrollSpec, Tx, col, el, row, text};
use rune_kit::ScrollBar;
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct Notices {
    pub(super) recent: VecDeque<String>,
    seen: Option<&'static str>,
    pub(super) panel: Option<Panel>,
}

pub(super) struct Panel {
    title: &'static str,
    messages: Vec<String>,
    focus: Option<String>,
    calculation: Option<Box<(String, Workbook)>>,
}

pub(super) fn duration(message: &str) -> f64 {
    (4.0 + message.chars().count() as f64 / 18.0).clamp(8.0, 60.0)
}

impl Notices {
    pub(super) fn awaiting_calculation(&self) -> bool {
        self.panel.as_ref().is_some_and(|p| p.calculation.is_some())
    }

    pub(super) fn remember(&mut self, message: String) {
        self.recent.push_front(message);
        self.recent.truncate(10);
    }
}

impl Canvas {
    /// Announce the short version once. Keep the examples behind the info button and in history.
    pub(super) fn say_file(&mut self, message: String, details: String, tx: &mut Tx) {
        self.say(message, tx);
        if !details.is_empty() {
            let full = &mut self.notices.recent[0];
            full.push('\n');
            full.push_str(&details);
        }
    }

    pub(super) fn observe_notice(&mut self, tx: &mut Tx) -> bool {
        let message = self.name_error().or(self.notice);
        if self.notices.seen == message {
            return false;
        }
        self.notices.seen = message;
        if let Some(message) = message {
            self.notices.remember(message.into());
            tx.announce(message, LiveRegion::Assertive);
        }
        true
    }

    fn open_notices(&mut self, title: &'static str, messages: Vec<String>, tx: &mut Tx) {
        if self.pressing
            || self.panning
            || self.resizing.is_some()
            || self.pull.is_some()
            || self.moving.is_some()
            || !self.drag_origins.is_empty()
        {
            return;
        }
        self.observe_notice(tx);
        let focus = tx.focused().map(str::to_owned);
        self.end_rename(true);
        self.finish(true, tx);
        self.end_caption(true);
        self.notices.panel = Some(Panel {
            title,
            messages,
            focus,
            calculation: None,
        });
        tx.instant();
    }

    pub(super) fn recent_notices(&mut self, tx: &mut Tx) {
        self.observe_notice(tx);
        let messages = self.notices.recent.iter().cloned().collect();
        self.open_notices("Recent Notices", messages, tx);
    }

    pub(super) fn offer_calculation(&mut self, base: &str, book: Workbook, tx: &mut Tx) {
        if self.command_blocked() {
            return self.say(
                "Finish the current action before opening this workbook.".into(),
                tx,
            );
        }
        let formulas = super::count(book.missing, "formula");
        let message = format!(
            "“{base}” has {formulas} without saved results. Tables can calculate them in a new canvas using arithmetic and SUM. Results may differ from Excel. The original file won’t change."
        );
        self.notices.panel = Some(Panel {
            title: "Calculate missing results?",
            messages: vec![message.clone(), book.addresses.clone()],
            focus: tx.focused().map(str::to_owned),
            calculation: Some(Box::new((format!("{base} (Calculated)"), book))),
        });
        tx.announce(message, LiveRegion::Polite);
        tx.focus("excel-cancel", true);
        tx.instant();
    }

    fn calculate_copy(&mut self, tx: &mut Tx) {
        let Some(pending) = self
            .notices
            .panel
            .as_mut()
            .and_then(|p| p.calculation.take())
        else {
            return;
        };
        self.close_notices(tx);
        let (name, book) = *pending;
        if let Err(why) = self.open_excel(&name, book, true, tx) {
            self.say(format!("Couldn’t calculate a copy. {why}"), tx);
        }
    }

    pub(super) fn read_notice(&mut self, tx: &mut Tx) {
        let message = self
            .name_error()
            .or(self.notice)
            .map(str::to_owned)
            .or_else(|| {
                let headline = &self.said.as_ref()?.message;
                let full = self.notices.recent.iter().find(|m| {
                    m.strip_prefix(headline)
                        .is_some_and(|rest| rest.is_empty() || rest.starts_with('\n'))
                });
                Some(full.unwrap_or(headline).clone())
            });
        if let Some(message) = message {
            self.open_notices("Notice", vec![message], tx);
        }
    }

    fn close_notices(&mut self, tx: &mut Tx) {
        let previous = self.notices.panel.take().and_then(|panel| panel.focus);
        if (self.is_typing() || self.renaming.is_some())
            && let Some(key) = previous
        {
            tx.focus(key, false);
        } else {
            tx.blur();
        }
        tx.instant();
    }
}

pub(super) fn detail_button(t: &Theme) -> El {
    el().key("notice-details")
        .role("button")
        .label("Read Full Notice")
        .help("Read the full notice.")
        .focusable(true)
        .size(24.0, 24.0)
        .radius(12.0)
        .border(1.0, t.muted)
        .center()
        .hover(t.hover)
        .press(t.press)
        .preserve_focus_on_press(true)
        .child(text("i").font(font(13.0, 650.0)).color(t.text))
        .on_press(Canvas::read_notice)
}

pub(super) fn panel(s: &Canvas, t: &Theme, w: f32, h: f32) -> Option<El> {
    let panel = s.notices.panel.as_ref()?;
    let calculate = panel.calculation.is_some();
    let (wide, tall) = if calculate {
        (472.0, 246.0)
    } else {
        (580.0, 520.0)
    };
    let (width, height) = ((w - 48.0).min(wide), (h - 48.0).min(tall));
    let close = el()
        .key("notice-close")
        .role("button")
        .label("Close")
        .focusable(true)
        .press_on_return()
        .size(64.0, 28.0)
        .center()
        .radius(6.0)
        .fill(t.field)
        .hover(t.hover)
        .press(t.press)
        .child(text("Close").font(font(13.0, 550.0)).color(t.text))
        .on_press(Canvas::close_notices);
    let messages = panel.messages.iter().enumerate().map(|(i, message)| {
        text(message.clone())
            .key(format!("notice-{i}"))
            .role("listitem")
            .label(message.clone())
            .w_full()
            .wrap_anywhere()
            .font(font(13.0, 400.0))
            .color(t.text)
    });
    let body = col()
        .key("notice-list")
        .role("list")
        .label("Notices")
        .focusable(true)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(18.0)
        .children(messages)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_bar(&ui::kit(t));
    let actions = calculate.then(|| {
        let button = |key, label: &'static str, primary| {
            ui::button(t, key, label)
                .help("")
                .tab_always(true)
                .press_on_return()
                .focus_ring(2.0, 1.0, t.accent)
                .px(14.0)
                .min_w(76.0)
                .fill(if primary { t.accent } else { t.field })
                .child(text(label).font(font(13.0, 550.0)).color(if primary {
                    t.on_accent
                } else {
                    t.text
                }))
        };
        row()
            .w_full()
            .gap(10.0)
            .justify_end()
            .child(button("excel-cancel", "Cancel", false).on_press(Canvas::close_notices))
            .child(
                button("excel-calculate", "Calculate a Copy", true)
                    .on_press(Canvas::calculate_copy),
            )
    });
    let dialog = ui::panel(t)
        .key("notices-panel")
        .role("dialog")
        .label(panel.title)
        .absolute((w - width) / 2.0, (h - height) / 2.0)
        .size(width, height)
        .modal_tx(true, Canvas::close_notices)
        .child(
            col()
                .w_full()
                .h_full()
                .padding(20.0)
                .gap(20.0)
                .child(
                    row()
                        .w_full()
                        .items_center()
                        .gap(16.0)
                        .child(
                            text(panel.title)
                                .font(font(18.0, 650.0))
                                .color(t.text)
                                .grow(1.0),
                        )
                        .children((!calculate).then_some(close)),
                )
                .child(body)
                .children(actions),
        );
    Some(
        el().absolute(0.0, 0.0)
            .size(w, h)
            .child(
                el().absolute(0.0, 0.0)
                    .size(w, h)
                    .fill(t.text.alpha(0.18))
                    .inert(),
            )
            .child(dialog),
    )
}
