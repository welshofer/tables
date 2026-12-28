//! Formula references and the function picker share the ordinary cell editor.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ops::Range;

use super::{Canvas, calc, names};
use crate::edit::Place;
use crate::engine::functions::{COMMON, Function};
use crate::engine::{Format, Pos, Rect};
use crate::theme::{Theme, cell_font, font, icons};
use crate::ui;
use rune::{
    Align, Color, Cursor, El, Key, KeyEvent, PillStyle, ScrollSpec, Side, TextEdit, TextHighlight,
    Tx, col, icon, row, text, text_input,
};
use rune_kit::ScrollBar;

#[derive(Default)]
pub(super) struct Links<'a> {
    input: Cow<'a, str>,
    chips: Vec<(Range<usize>, Color)>,
    sources: BTreeMap<(usize, Pos, Pos), Color>,
}

impl<'a> Links<'a> {
    pub(super) fn new(s: &'a Canvas, t: &Theme) -> Self {
        let p = s.project();
        let input = if s.editing.is_some() {
            Cow::Borrowed(&*s.input.text)
        } else {
            s.raw()
        };
        let mut links = Self {
            input: input.clone(),
            ..Self::default()
        };
        if !input.starts_with('=')
            || !p.cells_selected()
            || !p.active_visible()
            || !p.range().is_single()
            || p.style().format == Format::Text
        {
            return links;
        }
        for r in names::references(&input) {
            let ink = match r.target(&p.tables, p.active.0) {
                Some((i, rect)) => {
                    // Repeated references, including absolute and qualified spellings,
                    // share one source outline and one color.
                    let next = t.reference(links.sources.len());
                    *links.sources.entry((i, rect.min, rect.max)).or_insert(next)
                }
                None => t.danger,
            };
            links.chips.push((r.span, ink));
        }
        links
    }

    pub(super) fn highlights(&self, i: usize) -> Vec<(Rect, Color)> {
        self.sources
            .iter()
            .filter(|(key, _)| key.0 == i)
            .map(|(&(_, a, b), &ink)| (Rect::new(a, b), ink))
            .collect()
    }

    pub(super) fn outlines(&self, s: &Canvas, i: usize) -> Vec<(Rect, Color)> {
        if s.editing.is_some() || s.references.enabled {
            self.highlights(i)
        } else {
            vec![]
        }
    }

    pub(super) fn preview(&self, t: &Theme) -> El {
        let pills = self.chips.iter().map(|(span, ink)| {
            let style = PillStyle::new()
                .fg(*ink)
                .bg(ink.alpha(0.12))
                .ring(ink.alpha(0.24), 0.75)
                .pad_x(6.0)
                .margin_x(2.0);
            (span.clone(), style)
        });
        text(self.input.to_string())
            .font(cell_font(false, false))
            .color(t.text)
            .align_y(Align::Center)
            .pills(pills)
            .truncate_fade()
    }

    // Paint the same spans during editing without making them atomic. The caret
    // can still move inside a reference, including a quoted table name.
    pub(super) fn editing_chips(&self) -> impl Iterator<Item = TextHighlight> {
        self.chips.iter().map(|(span, ink)| {
            TextHighlight::new(span.clone(), ink.alpha(0.13))
                .color(*ink)
                .ring(ink.alpha(0.24), 0.75)
        })
    }
}

pub(super) struct Browser {
    search: TextEdit,
    selected: usize,
}

impl Browser {
    fn results(&self) -> Vec<&'static Function> {
        let query = self.search.text.trim().to_ascii_uppercase();
        let mut hits = calc::functions()
            .filter(|f| {
                f.name.contains(&query)
                    || f.help.to_ascii_uppercase().contains(&query)
                    || f.args.to_ascii_uppercase().contains(&query)
            })
            .collect::<Vec<_>>();
        hits.sort_by_key(|f| {
            let rank = COMMON
                .iter()
                .position(|&n| n == f.name)
                .unwrap_or(COMMON.len());
            (
                f.name != query,
                !f.name.starts_with(&query),
                !f.name.contains(&query),
                rank,
            )
        });
        hits
    }
}

fn prefix(edit: &TextEdit) -> &str {
    let (a, b) = edit.range();
    if a != b || !edit.text.starts_with('=') {
        return "";
    }
    let head = &edit.text[..a];
    let word = head
        .rsplit(|c: char| !c.is_ascii_alphanumeric() && c != '.')
        .next()
        .unwrap_or("");
    let before = head[..head.len() - word.len()].trim_end();
    if word.is_empty()
        || !before.ends_with(|c: char| "=+-*/^&(,;<>".contains(c))
        || edit.text[a..].trim_start().starts_with("::")
    {
        return "";
    }
    let query = word.to_ascii_uppercase();
    if calc::functions().any(|f| f.name.starts_with(&query)) {
        word
    } else {
        ""
    }
}

pub(super) fn button(s: &Canvas, t: &Theme) -> El {
    let active = s.functions.is_some();
    let ink = if active { t.accent } else { t.muted };
    let button = row()
        .key("functions")
        .role("button")
        .label("Insert Function")
        .checked(active)
        .items_center()
        .radius(6.0)
        .h(26.0)
        .px(5.0)
        .gap(2.0)
        .child(text("ƒx").font(font(14.0, 550.0)).color(ink))
        .child(icon(&icons::CHEVRON, 12.0).color(ink));
    if s.project().style().format == Format::Text {
        return button
            .disabled(true)
            .opacity(0.6)
            .help("Change the cell format from Plain Text to use formulas.");
    }
    button
        .help("Search for a function and insert it.")
        .cursor(Cursor::Pointer)
        .hover(t.hover)
        .press(t.press)
        .preserve_focus_on_press(true)
        .on_press(Canvas::browse_functions)
}

impl Canvas {
    pub(super) fn browse_functions(&mut self, tx: &mut Tx) {
        self.end_rename(true);
        let query = if self.editing.is_some() {
            prefix(&self.input)
        } else {
            ""
        };
        self.functions = Some(Browser {
            search: TextEdit::new(query),
            selected: 0,
        });
        tx.focus("function-search", true);
        tx.instant();
    }
}

fn dismiss(s: &mut Canvas, tx: &mut Tx) {
    s.functions = None;
    if let Some(place) = s.editing {
        tx.focus(place.key(), false);
    } else {
        tx.blur();
    }
    tx.instant();
}

fn insert(s: &mut Canvas, f: &Function, tx: &mut Tx) {
    s.functions = None;
    s.begin(s.editing.unwrap_or(Place::Bar), Some("="), tx);
    let edit = &mut s.input;
    let (mut start, mut end) = edit.range();
    if !edit.text.starts_with('=') {
        start = 0;
        end = edit.text.len();
    } else {
        start -= prefix(edit).len();
        // A function chosen after a completed expression can take that
        // expression as its argument, e.g. =A1+B1 becomes =ROUND(A1+B1).
        if !f.args.is_empty()
            && start == end
            && end == edit.text.len()
            && edit
                .text
                .trim_end()
                .ends_with(|c: char| c.is_ascii_digit() || matches!(c, ')' | '"' | '%'))
        {
            let wrapped = format!("{}({})", f.name, &edit.text[1..]);
            edit.set_selection(1, end);
            edit.insert(&wrapped);
            edit.set_caret(wrapped.len());
            return;
        }
        if start == 0 && end == 0 {
            start = 1;
            end = 1;
        }
    }
    let equals = if start == 0 { "=" } else { "" };
    let existing = edit.text[end..].starts_with('(');
    let parens = if existing { "" } else { "()" };
    edit.set_selection(start, end);
    edit.insert(&format!("{equals}{}{parens}", f.name));
    if !f.args.is_empty() || existing {
        edit.set_caret(start + equals.len() + f.name.len() + 1);
    }
}

fn search_key(s: &mut Canvas, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(browser) = &mut s.functions else {
        return false;
    };
    if ev.key == Key::Escape {
        dismiss(s, tx);
        return true;
    }
    if !matches!(ev.key, Key::Enter | Key::Up | Key::Down) {
        return false;
    }
    let hits = browser.results();
    if hits.is_empty() {
        return true;
    }
    if ev.key == Key::Enter {
        let f = hits[browser.selected];
        insert(s, f, tx);
    } else {
        let delta = if ev.key == Key::Up { hits.len() - 1 } else { 1 };
        browser.selected = (browser.selected + delta) % hits.len();
        tx.scroll_into_view(format!("function-{}", hits[browser.selected].name));
    }
    true
}

pub(super) fn browser(s: &Canvas, t: &Theme, w: f32, h: f32) -> Option<El> {
    let browser = s.functions.as_ref()?;
    let hits = browser.results();
    let search = text_input(&browser.search, font(13.0, 400.0))
        .key("function-search")
        .label("Search Functions")
        .active_descendant(
            hits.get(browser.selected)
                .map_or_else(String::new, |f| format!("function-{}", f.name)),
        )
        .placeholder("Search by name or description", t.muted)
        .single_line()
        .color(t.text)
        .caret(t.accent, t.accent.alpha(0.25))
        .align_y(Align::Center)
        .no_focus_ring()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .on_edit_opt(|s: &mut Canvas| Some(&mut s.functions.as_mut()?.search))
        .on_input_change(|s: &mut Canvas, tx| {
            if let Some(browser) = &mut s.functions {
                browser.selected = 0;
                tx.scroll_to_instant("function-list", 0.0, 0.0);
            }
        })
        .on_input_key(search_key);
    let mut list = col()
        .key("function-list")
        .role("listbox")
        .label("Functions")
        .w_full()
        .min_h(0.0)
        .grow(1.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    if hits.is_empty() {
        list = list.child(
            text("No functions match this search.")
                .w_full()
                .mt(24.0)
                .align(Align::Center)
                .font(font(13.0, 400.0))
                .color(t.muted),
        );
    }
    for (i, f) in hits.into_iter().enumerate() {
        let selected = i == browser.selected;
        let signature = format!("{}({})", f.name, f.args);
        let item = col()
            .key(format!("function-{}", f.name))
            .role("option")
            .label(format!("{signature}. {}", f.help))
            .checked(selected)
            .help(format!("{signature}\n{}", f.help))
            .w_full()
            .h(48.0)
            .px(9.0)
            .py(7.0)
            .gap(2.0)
            .radius(6.0)
            .cursor(Cursor::Pointer)
            .hover(t.hover)
            .press(t.press)
            .child(
                text(signature)
                    .font(font(13.0, 550.0))
                    .color(t.text)
                    .w_full()
                    .truncate_fade(),
            )
            .child(
                text(f.help)
                    .font(font(12.0, 400.0))
                    .color(t.muted)
                    .w_full()
                    .truncate_fade(),
            )
            .on_press(move |s: &mut Canvas, tx: &mut Tx| insert(s, f, tx));
        list = list.child(if selected {
            item.fill(t.accent.alpha(0.12))
        } else {
            item
        });
    }
    // Keep the last visible result's description entirely above the bottom edge.
    let rows = ((h - 204.0) / 48.0).floor().clamp(3.0, 7.0);
    Some(
        col()
            .key("function-browser")
            .label("Insert Function")
            .anchored("functions", Side::Bottom, Align::Start, 6.0)
            .modal_tx(true, dismiss)
            .size(386.0_f32.min(w - 24.0), 94.0 + 48.0 * rows)
            .padding(10.0)
            .gap(7.0)
            .radius(12.0)
            .fill(t.panel)
            .border(1.0, t.edge)
            .shadow(8.0, 28.0, t.shadow)
            .child(
                row()
                    .w_full()
                    .items_center()
                    .pl(7.0)
                    .child(
                        text("Insert Function")
                            .font(font(14.0, 600.0))
                            .color(t.text)
                            .grow(1.0),
                    )
                    .child(
                        ui::icon_button(t, "close-functions", "Close", &icons::CLOSE, false)
                            .on_press(dismiss),
                    ),
            )
            .child(
                row()
                    .w_full()
                    .h(32.0)
                    .px(8.0)
                    .gap(5.0)
                    .items_center()
                    .fill(t.field)
                    .radius(7.0)
                    .child(icon(&icons::SEARCH, 17.0).color(t.muted))
                    .child(search),
            )
            .child(list.scroll_bar(&ui::kit(t))),
    )
}
