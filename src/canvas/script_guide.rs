//! The README is the only source for the in-app scripting guide.

use super::Canvas;
use crate::theme::{Theme, font};
use crate::ui;
use rune::{
    Align, El, Key, KeyEvent, LiveRegion, Mods, ScrollSpec, Side, Span, Tx, col, rich, row, text,
};
use rune_kit::ScrollBar;
use uuid::Uuid;

struct Section {
    title: String,
    text: String,
    /// Where names from scripts stand in the text.
    names: Vec<[usize; 2]>,
    code: String,
}

pub(super) struct Panel {
    sections: Vec<Section>,
    focus: Option<(String, bool)>,
    canvas: Uuid,
}

impl Panel {
    fn new(focus: Option<(String, bool)>, canvas: Uuid) -> Self {
        let manual = include_str!("../../README.md")
            .split_once("<!-- scripting-guide:start -->")
            .and_then(|(_, rest)| rest.split_once("<!-- scripting-guide:end -->"))
            .map_or("", |(guide, _)| guide);
        let sections = manual
            .split("#### ")
            .filter_map(|section| {
                let (title, body) = section.split_once('\n')?;
                let (words, example) = body.split_once("```js\n")?;
                let (code, _) = example.split_once("\n```")?;
                let (text, names) = named(words.trim());
                Some(Section {
                    title: title.trim().into(),
                    text,
                    names,
                    code: code.into(),
                })
            })
            .collect();
        Self {
            sections,
            focus,
            canvas,
        }
    }
}

/// Text without its backticks, and what stood between them.
fn named(words: &str) -> (String, Vec<[usize; 2]>) {
    let (mut text, mut names) = (String::new(), vec![]);
    for (i, part) in words.split('`').enumerate() {
        if i % 2 == 1 {
            names.push([text.len(), text.len() + part.len()]);
        }
        text.push_str(part);
    }
    (text, names)
}

impl Canvas {
    pub(super) fn show_script_guide(&mut self, tx: &mut Tx) {
        let focus = self.quick_focus.take().or_else(|| {
            tx.focused()
                .filter(|key| *key != "quick-query")
                .map(str::to_owned)
                .or_else(|| self.editing.map(|place| place.key().into()))
                .map(|key| (key, tx.focus_visible()))
        });
        self.script_guide = Some(Panel::new(focus, self.project().id));
        tx.focus("scripting-guide-list", false);
        tx.instant();
    }
}

fn dismiss(s: &mut Canvas, tx: &mut Tx) {
    let Some(panel) = s.script_guide.take() else {
        return;
    };
    if panel.canvas == s.project().id
        && let Some((focus, ring)) = panel.focus
    {
        tx.focus(focus, ring);
    } else {
        let (i, at) = s.project().active;
        tx.focus(format!("table-{i}-{at}"), true);
    }
    tx.instant();
}

pub(super) fn key(s: &mut Canvas, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key == Key::Escape {
        dismiss(s, tx);
        return true;
    }
    false
}

fn activate(ev: &KeyEvent) -> bool {
    ev.mods == Mods::default() && (ev.key == Key::Enter || ev.key == Key::Text(" ".into()))
}

fn copy(s: &Canvas, i: usize, tx: &mut Tx) {
    if let Some(section) = s.script_guide.as_ref().and_then(|p| p.sections.get(i)) {
        tx.copy(section.code.clone());
        tx.announce(
            format!("Copied the “{}” example.", section.title),
            LiveRegion::Polite,
        );
    }
}

pub(super) fn view(s: &Canvas, t: &Theme, w: f32, h: f32) -> Option<El> {
    let panel = s.script_guide.as_ref()?;
    let mut list = col()
        .key("scripting-guide-list")
        .role("document")
        .label("Scripting Guide Contents")
        .focusable(true)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(8.0)
        .pt(3.0)
        .gap(20.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .on_key(key);
    for (i, section) in panel.sections.iter().enumerate() {
        let copy = ui::button(t, &format!("guide-copy-{i}"), "Copy")
            .label(format!("Copy {} Example", section.title))
            .help("Copy this example without running it")
            .px(10.0)
            .fill(t.field)
            .child(text("Copy").font(font(12.0, 400.0)).color(t.text))
            .on_press(move |s: &mut Canvas, tx: &mut Tx| copy(s, i, tx))
            .on_key(move |s: &mut Canvas, ev: &KeyEvent, tx: &mut Tx| {
                if activate(ev) {
                    copy(s, i, tx);
                    true
                } else {
                    key(s, ev, tx)
                }
            });
        let heading = row()
            .w_full()
            .items_center()
            .gap(8.0)
            .child(
                text(&section.title)
                    .key(format!("guide-heading-{i}"))
                    .role("heading")
                    .font(font(14.0, 600.0))
                    .color(t.text)
                    .grow(1.0)
                    .min_w(0.0)
                    .wrap(),
            )
            .child(copy);
        let name = |[start, end]: [usize; 2]| Span {
            start: start as u32,
            end: end as u32,
            mono: true,
            size: Some(12.0),
            ..Span::default()
        };
        let names = section.names.iter().copied().map(name).collect();
        list = list.child(
            col()
                .w_full()
                .gap(8.0)
                .child(heading)
                .child(
                    rich(&section.text, names)
                        .key(format!("guide-text-{i}"))
                        .font(font(13.0, 400.0))
                        .color(t.text)
                        .w_full(),
                )
                .child(
                    text(&section.code)
                        .key(format!("guide-code-{i}"))
                        .label(format!("{} JavaScript Example", section.title))
                        .font(font(12.0, 400.0).mono())
                        .color(t.text)
                        .w_full()
                        .wrap()
                        .padding(10.0)
                        .fill(t.hover)
                        .radius(6.0),
                ),
        );
    }
    let done = ui::button(t, "guide-done", "Done")
        .px(10.0)
        .min_w(72.0)
        .default_button()
        .fill(t.accent)
        .child(text("Done").font(font(13.0, 600.0)).color(t.on_accent))
        .help("Close Scripting Guide (Escape)")
        .on_press(dismiss)
        .on_key(|s: &mut Canvas, ev: &KeyEvent, tx: &mut Tx| {
            if activate(ev) {
                dismiss(s, tx);
                true
            } else {
                key(s, ev, tx)
            }
        });
    Some(
        ui::panel(t)
            .key("scripting-guide")
            .role("dialog")
            .label("Scripting Guide")
            .anchored("toolbar", Side::Bottom, Align::Center, 6.0)
            .modal_tx(true, dismiss)
            .size(740.0_f32.min(w - 24.0), (h - 112.0).min(600.0))
            .px(8.0)
            .py(16.0)
            .on_key(key)
            .child(
                col()
                    .w_full()
                    .h_full()
                    .gap(12.0)
                    .child(
                        text("Scripting Guide")
                            .font(font(16.0, 600.0))
                            .color(t.text)
                            .px(8.0),
                    )
                    .child(list.scroll_bar(&ui::kit(t)))
                    .child(row().w_full().px(8.0).justify_end().child(done)),
            ),
    )
}
