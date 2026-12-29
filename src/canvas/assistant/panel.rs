//! The conversation beside the canvas, and the page where someone gives a key.

use super::provider::Provider;
use super::{Access, Canvas, Entry, Setup, Step};
use crate::theme::{Theme, font, icons};
use crate::ui;
use rune::{
    Align, Color, Cursor, El, Icon, Key, KeyEvent, PopupItem, PopupMenu, ScrollSpec, TextEdit, Tx,
    col, el, icon, row, secret_input, text, text_input,
};
use rune_kit::{Markdown, ScrollBar, Spinner};

pub(in crate::canvas) const WIDTH: f32 = 330.0;
const SIDE: f32 = 16.0;
static SPARKLES: Icon = Icon::svg(
    "assistant",
    r#"<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"><path d="M8.5 4.2l1.5 4.1 4.1 1.5-4.1 1.5-1.5 4.1-1.5-4.1-4.1-1.5 4.1-1.5z"/><path d="M15.4 2.6l.7 1.9 1.9.7-1.9.7-.7 1.9-.7-1.9-1.9-.7 1.9-.7z"/></svg>"#,
);
static UP: Icon = Icon::svg(
    "assistant-up",
    r#"<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M8 12.6V3.6M4.2 7.4L8 3.6l3.8 3.8"/></svg>"#,
);
static STOP: Icon = Icon::svg(
    "assistant-stop",
    r#"<svg viewBox="0 0 16 16" fill="currentColor"><rect x="4.5" y="4.5" width="7" height="7" rx="1.5"/></svg>"#,
);
static CHECK: Icon = Icon::svg(
    "assistant-check",
    r#"<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M3.8 8.4l2.8 2.8 5.6-6.2"/></svg>"#,
);
static CROSS: Icon = Icon::svg(
    "assistant-cross",
    r#"<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"><path d="M4.6 4.6l6.8 6.8M11.4 4.6l-6.8 6.8"/></svg>"#,
);

pub(in crate::canvas) fn toggle(s: &Canvas, t: &Theme, compact: bool) -> El {
    let on = s.assistant_shown();
    let ink = if on { t.accent } else { t.text };
    let mut button = row()
        .key("assistant-toggle")
        .role("button")
        .label("Assistant")
        .checked(on)
        .help(s.command_tip("assistant"))
        .focusable(true)
        .tab_always(true)
        .h(30.0)
        .px(7.0)
        .items_center()
        .gap(5.0)
        .radius(7.0)
        .hover(t.hover)
        .press(t.press)
        .preserve_focus_on_press(s.is_typing())
        .child(icon(&SPARKLES, 19.0).color(ink))
        .on_press(Canvas::toggle_assistant);
    if on {
        button = button.fill(t.accent.alpha(0.12));
    }
    if !compact {
        button = button.child(text("Assistant").font(font(13.0, 550.0)).color(ink));
    }
    button
}

impl Canvas {
    /// The inspector takes the same place, and whatever was opened last is there.
    pub(in crate::canvas) fn assistant_shown(&self) -> bool {
        self.assistant.open && !self.inspector
    }

    fn assistant_menu(&mut self, tx: &mut Tx) {
        let p = self.assistant.provider();
        let now = self.assistant.model().id;
        let mut menu = PopupMenu::new();
        for model in p.models() {
            let title = format!("{} — {}", model.name, model.about);
            menu = menu.item(PopupItem::new(model.id, title).checked(model.id == now));
        }
        let menu = menu
            .separator()
            .item(PopupItem::new("settings", "Assistant Settings…"));
        tx.popup_menu(menu, "assistant-model", |s: &mut Canvas, id, tx| match id {
            Some("settings") => s.assistant_settings(tx),
            Some(model) => s.assistant_model(model, tx),
            None => {}
        });
    }

    fn assistant_key_down(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        match ev.key {
            // Shift and Option start a new line, as in Messages.
            Key::Enter if !ev.mods.shift && !ev.mods.alt => self.assistant_send(tx),
            Key::Escape if self.assistant.busy() => self.assistant_stop(tx),
            Key::Escape => {
                tx.blur();
                tx.instant();
            }
            _ => return false,
        }
        true
    }

    /// Puts words into the field for someone to finish.
    fn assistant_draft(&mut self, words: &str, tx: &mut Tx) {
        let mut draft = TextEdit::new(words);
        draft.set_caret(words.len());
        self.assistant.draft = draft;
        tx.focus("assistant-draft", false);
        tx.instant();
    }

    /// What someone could ask for right now: what is said, and whether it still needs their words.
    fn ideas(&self) -> Vec<(String, String, bool)> {
        let p = self.project();
        let table = &p.tables[p.active.0];
        let mut out = vec![];
        if table.sheet.used().1 > 1 {
            let name = &table.name;
            out.push((
                format!("Summarize “{name}”"),
                format!("Summarize the table “{name}”: the totals, the highest and lowest values, and what stands out."),
                false,
            ));
            out.push((
                format!("Suggest a chart for “{name}”"),
                format!("Suggest charts that fit the table “{name}”."),
                false,
            ));
        } else {
            out.push((
                "Plan a monthly budget".into(),
                "Make a monthly household budget with example numbers, totals and a chart.".into(),
                false,
            ));
        }
        if self.has_errors() {
            let ask = "Find the formula errors on this canvas, explain them and repair them.";
            out.push(("Repair the formula errors".into(), ask.into(), false));
        }
        let facts = match self.assistant.provider().researches() {
            true => "Look up facts for a new table…",
            false => "Get figures about countries…",
        };
        out.push((facts.into(), "Make a table of ".into(), true));
        out.push((
            "Ask how something is done…".into(),
            "How do I ".into(),
            true,
        ));
        out
    }
}

pub(in crate::canvas) fn view(s: &Canvas, t: &Theme) -> El {
    let a = &s.assistant;
    let page = match &a.setup {
        Some(setup) => setup_page(s, t, setup),
        None if matches!(a.access, Access::Here(_)) => conversation(s, t),
        None => col().grow(1.0),
    };
    let fresh = a.setup.is_none() && !a.chat.is_empty();
    let head = row()
        .w_full()
        .h(48.0)
        .pl(SIDE)
        .pr(10.0)
        .gap(8.0)
        .items_center()
        .child(
            text("Assistant")
                .role("heading")
                .font(font(16.0, 650.0))
                .color(t.text)
                .grow(1.0),
        )
        .children(fresh.then(|| {
            quiet(t, "assistant-new", "New Conversation").on_press(Canvas::new_conversation)
        }));
    row()
        .key("assistant-panel")
        .role("region")
        .label("Assistant")
        .w(WIDTH)
        .h_full()
        .fill(t.bg)
        .child(el().w(1.0).h_full().fill(t.edge))
        .child(col().w(WIDTH - 1.0).h_full().child(head).child(page))
}

fn quiet(t: &Theme, key: &str, label: &str) -> El {
    el().key(key)
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .tab_always(true)
        .press_on_return()
        .h(26.0)
        .px(8.0)
        .center()
        .radius(6.0)
        .hover(t.hover)
        .press(t.press)
        .cursor(Cursor::Pointer)
        .child(
            text(label.to_owned())
                .font(font(12.0, 550.0))
                .color(t.accent),
        )
}

fn words(t: &Theme, said: impl Into<String>) -> El {
    text(said.into())
        .w_full()
        .wrap()
        .font(font(13.0, 400.0))
        .color(t.text)
}

fn conversation(s: &Canvas, t: &Theme) -> El {
    let a = &s.assistant;
    let list = match a.chat.is_empty() {
        true => ideas(s, t),
        false => {
            let going = a.current_step_shown();
            let last = a.chat.len() - 1;
            col()
                .w_full()
                .px(SIDE)
                .pb(12.0)
                .children(a.chat.iter().enumerate().map(|(i, entry)| {
                    let before = i.checked_sub(1).map(|i| &a.chat[i]);
                    entry_view(t, i, entry, before, i == last && !a.busy())
                }))
                .children((a.busy() && !going).then(|| doing(t, "Thinking").mt(10.0)))
        }
    };
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(
            col()
                .key("assistant-chat")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(list)
                .scroll(ScrollSpec { stick_bottom: true })
                .scroll_bar(&ui::kit(t)),
        )
        .child(composer(s, t))
}

impl super::State {
    fn current_step_shown(&self) -> bool {
        self.chat
            .iter()
            .any(|entry| matches!(entry, Entry::Did(step) if step.going))
    }
}

fn doing(t: &Theme, what: &str) -> El {
    row()
        .key("assistant-doing")
        .role("status")
        .label(what.to_owned())
        .w_full()
        .gap(7.0)
        .items_center()
        .child(
            el().size(14.0, 14.0)
                .center()
                .child(Spinner::new().color(t.muted).size(12.0).build(&ui::kit(t))),
        )
        .child(text(what.to_owned()).font(font(12.0, 450.0)).color(t.muted))
}

/// “Added a chart” that didn’t work, as “Couldn’t add a chart”.
fn couldnt(done: &str) -> String {
    let (verb, rest) = done.split_once(' ').unwrap_or((done, ""));
    let verb = match verb {
        "Found" => "find",
        "Got" => "get",
        "Made" => "make",
        "Read" => "read",
        "Summed" => "sum",
        "Researching" => "research",
        "Asking" => "ask",
        "Formatted" => "format",
        "Arranged" | "Changed" | "Deleted" | "Duplicated" | "Renamed" => {
            &verb[..verb.len() - 1].to_lowercase()
        }
        _ => &verb.strip_suffix("ed").unwrap_or(verb).to_lowercase(),
    };
    format!("Couldn’t {verb} {rest}").trim_end().into()
}

fn step(t: &Theme, step: &Step) -> El {
    if step.going {
        return doing(t, &step.title);
    }
    let (glyph, ink) = match step.failed {
        true => (&CROSS, t.danger),
        false => (&CHECK, t.muted),
    };
    let title = match step.failed {
        true => couldnt(&step.title),
        false => step.title.clone(),
    };
    row()
        .w_full()
        .gap(7.0)
        .items_start()
        .child(icon(glyph, 14.0).color(ink).mt(1.0))
        .child(
            text(title)
                .wrap()
                .min_w(0.0)
                .grow(1.0)
                .font(font(12.0, 450.0))
                .color(t.muted),
        )
}

fn entry_view(t: &Theme, i: usize, entry: &Entry, before: Option<&Entry>, last: bool) -> El {
    let steps = matches!(entry, Entry::Did(_)) && matches!(before, Some(Entry::Did(_)));
    let gap = match before {
        None => 4.0,
        _ if steps => 5.0,
        _ => 12.0,
    };
    let content = match entry {
        Entry::Asked(said) => row().w_full().child(el().grow(1.0)).child(
            col()
                .px(12.0)
                .py(8.0)
                .radius(14.0)
                .fill(t.accent.alpha(if t.dark { 0.28 } else { 0.16 }))
                .child(
                    text(said.clone())
                        .wrap()
                        .max_w(WIDTH - 94.0)
                        .font(font(13.0, 400.0))
                        .color(t.text),
                ),
        ),
        Entry::Said(said) => {
            let kit = ui::kit(t);
            col().w_full().child(
                Markdown::new(said.as_str())
                    .key(format!("assistant-said-{i}"))
                    .selectable(true)
                    .build(&kit),
            )
        }
        Entry::Did(done) => step(t, done),
        Entry::Choice {
            question,
            options,
            taken,
            open,
        } => {
            let buttons = options.iter().enumerate().map(|(n, option)| {
                let chosen = *taken == Some(n);
                let detail = (!option.detail.is_empty()).then(|| {
                    text(option.detail.clone())
                        .w_full()
                        .wrap()
                        .font(font(12.0, 400.0))
                        .color(t.secondary)
                });
                let label = format!("{}. {}", option.title, option.detail);
                let card = col()
                    .key(format!("assistant-option-{i}-{n}"))
                    .role("button")
                    .label(label)
                    .w_full()
                    .px(12.0)
                    .py(9.0)
                    .gap(2.0)
                    .radius(9.0)
                    .fill(t.field)
                    .border(1.0, if chosen { t.accent } else { Color::TRANSPARENT })
                    .child(
                        text(option.title.clone())
                            .w_full()
                            .wrap()
                            .font(font(13.0, 550.0))
                            .color(if chosen { t.accent } else { t.text }),
                    )
                    .children(detail);
                match open {
                    true => card
                        .focusable(true)
                        .tab_always(true)
                        .press_on_return()
                        .hover(t.hover)
                        .press(t.press)
                        .cursor(Cursor::Pointer)
                        .on_press(move |s: &mut Canvas, tx: &mut Tx| s.assistant_pick(n, tx)),
                    false => card.disabled(true).opacity(if chosen { 1.0 } else { 0.55 }),
                }
            });
            col()
                .w_full()
                .gap(7.0)
                .child(words(t, question.clone()).font(font(13.0, 550.0)))
                .children(buttons)
        }
        Entry::Trouble(why) => col()
            .w_full()
            .gap(6.0)
            .items_start()
            .child(words(t, why.clone()).role("alert").color(t.danger))
            .children(last.then(|| {
                row()
                    .gap(4.0)
                    .ml(-8.0)
                    .child(
                        quiet(t, "assistant-again", "Try Again").on_press(Canvas::assistant_again),
                    )
                    .children(why.contains("key").then(|| {
                        quiet(t, "assistant-change-key", "Change Key…")
                            .on_press(Canvas::assistant_settings)
                    }))
            })),
    };
    content.mt(gap)
}

fn ideas(s: &Canvas, t: &Theme) -> El {
    let rows = s
        .ideas()
        .into_iter()
        .enumerate()
        .map(|(i, (title, ask, draft))| {
            row()
                .key(format!("assistant-idea-{i}"))
                .role("button")
                .label(title.clone())
                .focusable(true)
                .tab_always(true)
                .press_on_return()
                .w_full()
                .min_h(34.0)
                .px(12.0)
                .py(7.0)
                .items_center()
                .radius(9.0)
                .fill(t.field)
                .hover(t.hover)
                .press(t.press)
                .cursor(Cursor::Pointer)
                .child(
                    text(title)
                        .wrap()
                        .min_w(0.0)
                        .grow(1.0)
                        .font(font(13.0, 500.0))
                        .color(t.text),
                )
                .on_press(move |s: &mut Canvas, tx: &mut Tx| match draft {
                    true => s.assistant_draft(&ask, tx),
                    false => s.ask_assistant(ask.clone(), tx),
                })
        });
    let company = s.assistant.provider().company();
    col()
        .w_full()
        .px(SIDE)
        .pt(6.0)
        .pb(12.0)
        .gap(8.0)
        .child(
            words(t, "Ask about your tables, or say what you want done. One Undo takes back everything that a request changed.")
                .color(t.secondary)
                .mb(6.0),
        )
        .children(rows)
        .child(
            words(t, format!("Your words and the cells needed for them go to {company}."))
                .font(font(11.5, 400.0))
                .color(t.muted)
                .mt(6.0),
        )
}

fn composer(s: &Canvas, t: &Theme) -> El {
    let a = &s.assistant;
    let busy = a.busy();
    let ready = busy || !a.draft.text.trim().is_empty();
    let field = text_input(&a.draft, font(13.0, 400.0))
        .key("assistant-draft")
        .label("Message to the assistant")
        .placeholder("Ask or say what to do", t.muted)
        .grow(1.0)
        .min_w(0.0)
        .min_h(34.0)
        .max_h(150.0)
        .pl(11.0)
        .py(9.0)
        .color(t.text)
        .caret(t.accent, t.accent.alpha(0.25))
        .no_focus_ring()
        .on_edit(|s: &mut Canvas| &mut s.assistant.draft)
        .on_input_key(Canvas::assistant_key_down);
    let (key, label, glyph) = match busy {
        true => ("assistant-stop", "Stop", &STOP),
        false => ("assistant-send", "Send", &UP),
    };
    let button = el()
        .key(key)
        .role("button")
        .label(label)
        .help(if busy {
            "Stop (Escape)"
        } else {
            "Send (Return)"
        })
        .focusable(true)
        .tab_always(true)
        .press_on_return()
        .size(26.0, 26.0)
        .center()
        .radius(13.0)
        .fill(if ready { t.accent } else { t.muted.alpha(0.35) })
        .child(icon(glyph, 15.0).color(t.on_accent));
    let button = match ready {
        true => button
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut Canvas, tx: &mut Tx| match busy {
                true => s.assistant_stop(tx),
                false => s.assistant_send(tx),
            }),
        false => button.disabled(true),
    };
    let spent = match a.spent {
        s if s <= 0.0 => String::new(),
        s if s < 0.01 => "under 1¢".into(),
        s => format!("about ${s:.2}"),
    };
    let model = row()
        .key("assistant-model")
        .role("button")
        .label(format!("Model: {}", a.model().name))
        .help("Choose a Model")
        .focusable(true)
        .tab_always(true)
        .press_on_return()
        .h(24.0)
        .px(6.0)
        .gap(3.0)
        .items_center()
        .radius(6.0)
        .hover(t.hover)
        .press(t.press)
        .child(
            text(a.model().name)
                .font(font(11.5, 500.0))
                .color(t.secondary),
        )
        .child(icon(&icons::CHEVRON, 10.0).color(t.muted))
        .on_press(Canvas::assistant_menu);
    col()
        .w_full()
        .px(SIDE - 4.0)
        .pt(8.0)
        .pb(8.0)
        .gap(4.0)
        .child(
            row()
                .w_full()
                .pr(5.0)
                .pb(4.0)
                .items_end()
                .radius(13.0)
                .fill(t.field)
                .border(1.0, t.edge)
                .child(field)
                .child(button),
        )
        .child(
            row()
                .w_full()
                .items_center()
                .child(model)
                .child(el().grow(1.0))
                .children((!spent.is_empty()).then(|| {
                    text(spent)
                        .help("What this conversation has cost so far, at list prices")
                        .font(font(11.5, 400.0))
                        .color(t.muted)
                        .mr(6.0)
                })),
        )
}

fn setup_page(s: &Canvas, t: &Theme, setup: &Setup) -> El {
    let p = setup.provider;
    let connected = matches!(s.assistant.access, Access::Here(_));
    let kept = connected && p == s.assistant.provider();
    let small = |said: String| words(t, said).font(font(12.0, 400.0)).color(t.secondary);
    let choices =
        super::super::panel_controls::segments(t, "Service").children(Provider::ALL.map(|of| {
            super::super::panel_controls::segment(
                t,
                &format!("assistant-service-{}", of.id()),
                of.title(),
                of == p,
            )
            .disabled(setup.trying)
            .on_press(move |s: &mut Canvas, tx: &mut Tx| s.assistant_choose(of, tx))
        }));
    let about = match p.researches() {
        true => "Works on your tables and researches facts on the web, with their sources.",
        false => {
            "Works on your tables. It can’t research on the web, because Google’s terms don’t allow keeping what its search finds. With a free key, Google may use what you send to improve its products."
        }
    };
    let field = secret_input(&setup.key, font(13.0, 400.0))
        .key("assistant-key")
        .label(format!("{} API key", p.title()))
        .placeholder(
            if kept {
                "Kept in Keychain"
            } else {
                "Paste your key"
            },
            t.muted,
        )
        .w_full()
        .h(32.0)
        .px(10.0)
        .align_y(Align::Center)
        .radius(7.0)
        .fill(t.field)
        .border(1.0, t.edge)
        .color(t.text)
        .caret(t.accent, t.accent.alpha(0.25))
        .on_secret_edit_opt(|s: &mut Canvas| s.assistant.setup.as_mut().map(|setup| &mut setup.key))
        .on_input_key(|s: &mut Canvas, ev, tx| match ev.key {
            Key::Enter => {
                s.assistant_connect(tx);
                true
            }
            Key::Escape => {
                s.assistant_keep(tx);
                true
            }
            _ => false,
        });
    let company = p.company();
    let title = match setup.trying {
        true => "Connecting…",
        false => "Connect",
    };
    let buttons = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .children(kept.then(|| {
            quiet(t, "assistant-remove", "Remove Key").on_press(Canvas::assistant_remove_key)
        }))
        .child(el().grow(1.0))
        .children(connected.then(|| {
            super::super::panel_controls::button(t, "assistant-cancel", "Cancel", false)
                .on_press(Canvas::assistant_keep)
        }))
        .child(
            super::super::panel_controls::button(t, "assistant-connect", title, true)
                .disabled(setup.trying)
                .on_press(Canvas::assistant_connect),
        );
    col()
        .key("assistant-setup")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(SIDE)
        .pt(4.0)
        .pb(16.0)
        .gap(12.0)
        .child(words(t, "It answers questions about your tables and does the work in them: formulas, charts, layout and research."))
        .child(small("It thinks with a service of your choice and your own key. Tables asks that service directly. There is no server in between.".into()))
        .child(choices)
        .child(small(about.into()))
        .child(
            row()
                .w_full()
                .items_center()
                .child(text("API Key").font(font(13.0, 550.0)).color(t.text).grow(1.0))
                .child(quiet(t, "assistant-get-key", "Get a Key…").on_press(move |s: &mut Canvas, tx: &mut Tx| {
                    if tx.open_url(p.keys()).is_err() {
                        s.refuse("Couldn’t open the browser.", tx);
                    }
                })),
        )
        .child(field)
        .children(setup.trouble.as_ref().map(|why| words(t, why.clone()).role("alert").color(t.danger)))
        .child(small(format!("What you ask, and the cells that the assistant reads for it, go to {company}, which bills your account there. The key stays in your Keychain.")))
        .child(buttons)
        .scroll(ScrollSpec { stick_bottom: false })
        .scroll_bar(&ui::kit(t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_failed_is_said_the_other_way_round() {
        for (done, said) in [
            (
                "Added a chart of “Sales”",
                "Couldn’t add a chart of “Sales”",
            ),
            (
                "Changed cells in “Sales”",
                "Couldn’t change cells in “Sales”",
            ),
            ("Made 3 changes", "Couldn’t make 3 changes"),
            ("Looked at your canvases", "Couldn’t look at your canvases"),
            ("Worked out a formula", "Couldn’t work out a formula"),
            ("Researching", "Couldn’t research"),
        ] {
            assert_eq!(couldnt(done), said);
        }
    }
}
