//! Keyboard access to every command without leaving the table.

use std::borrow::Cow;

use rune::{Align, El, Key, KeyEvent, Side, TextEdit, Tx, col, icon, row, text, text_input};

use crate::app::App;
use crate::theme::{Theme, font, icons};
use crate::ui::panel;

const ROWS: usize = 8;

/// A command by its id, with its title, its shortcut and the menu it is in.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Action {
    pub(crate) id: Cow<'static, str>,
    pub(crate) title: Cow<'static, str>,
    pub(crate) keys: String,
    pub(crate) menu: &'static str,
}

/// Turns what was typed into an action of its own, such as going to a cell.
pub(crate) type Typed = Box<dyn Fn(&str) -> Option<Action>>;

const ACTIONS: &[(&str, &str, &str)] = &[
    ("find", "Find in Table", "⌘F"),
    ("go-to", "Go to Cell", "⌘L"),
    ("chart", "Show or Hide Chart", "⇧⌘K"),
    ("templates", "New from Template", "⇧⌘N"),
    ("select-data", "Select Data", "⇧⌘A"),
    ("fit-columns", "Fit Selected Columns", ""),
    ("select-rows", "Select Rows", ""),
    ("select-cols", "Select Columns", ""),
    ("header", "Toggle Frozen Header Row", ""),
    ("bands-green", "Alternating Rows: Mint", ""),
    ("bands-blue", "Alternating Rows: Sky", ""),
    ("bands-purple", "Alternating Rows: Lavender", ""),
    ("bands-gray", "Alternating Rows: Graphite", ""),
    ("bands-off", "Alternating Rows: Plain", ""),
    ("bold", "Bold", "⌘B"),
    ("italic", "Italic", "⌘I"),
    ("currency", "Format as Currency", ""),
    ("percent", "Format as Percent", ""),
    ("date", "Format as Date", ""),
    ("zoom-in", "Zoom In", "⌘+"),
    ("zoom-out", "Zoom Out", "⌘−"),
    ("zoom-reset", "Zoom: Actual Size", "⌘0"),
    ("sidebar", "Show or Hide Sidebar", "⌘\\"),
];

pub struct Quick {
    query: TextEdit,
    cursor: Option<(String, usize)>,
    actions: Vec<Action>,
    typed: Typed,
    otherwise: Typed,
}

impl Default for Quick {
    fn default() -> Self {
        let action = |&(id, title, keys): &(&'static str, &'static str, &str)| Action {
            id: id.into(),
            title: title.into(),
            keys: keys.into(),
            menu: "",
        };
        Self::new(ACTIONS.iter().map(action).collect(), Box::new(|_| None))
    }
}

impl Quick {
    pub(crate) fn new(actions: Vec<Action>, typed: Typed) -> Self {
        Self {
            query: TextEdit::new(""),
            cursor: None,
            actions,
            typed,
            otherwise: Box::new(|_| None),
        }
    }

    /// What to do with words that are no command.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn or_else(mut self, otherwise: Typed) -> Self {
        self.otherwise = otherwise;
        self
    }

    fn pick(&self) -> usize {
        self.cursor
            .as_ref()
            .filter(|(query, _)| query == &self.query.text)
            .map_or(0, |(_, index)| *index)
    }

    fn matches(&self) -> Vec<Action> {
        let query = self.query.text.to_lowercase();
        let fits = |action: &&Action| {
            let title = format!("{} {}", action.title, action.menu).to_lowercase();
            query.split_whitespace().all(|word| title.contains(word))
        };
        let mut matches: Vec<_> = self.actions.iter().filter(fits).cloned().collect();
        if !query.is_empty() {
            matches.sort_by_key(|a| !a.title.to_lowercase().starts_with(query.trim()));
        }
        let words = self.query.text.trim();
        let typed = (self.typed)(words);
        // Longer sentences rarely mean a command, even if all their words are in one.
        let other = (typed.is_none() && (matches.is_empty() || words.split(' ').count() > 2))
            .then(|| (self.otherwise)(words))
            .flatten();
        typed.into_iter().chain(matches).chain(other).collect()
    }
}

pub fn view(app: &App, t: &Theme) -> El {
    palette(
        &app.quick,
        t,
        |s: &mut App| Some(&mut s.quick),
        |s, id, tx| {
            s.popover = None;
            if let Some(id) = id
                && !s.command(id, tx)
            {
                tx.announce("This action isn’t available.", rune::LiveRegion::Assertive);
            }
        },
    )
}

pub(crate) fn palette<S: 'static>(
    quick: &Quick,
    t: &Theme,
    state: fn(&mut S) -> Option<&mut Quick>,
    finish: fn(&mut S, Option<&str>, &mut Tx),
) -> El {
    let run = move |s: &mut S, id: Option<&str>, tx: &mut Tx| {
        tx.blur();
        finish(s, id, tx);
    };
    let key = move |s: &mut S, event: &KeyEvent, tx: &mut Tx| {
        let Some(quick) = state(s) else { return false };
        let matches = quick.matches();
        let count = matches.len();
        match event.key {
            Key::Escape => run(s, None, tx),
            Key::Enter => {
                if let Some(action) = matches.get(quick.pick()) {
                    run(s, Some(&action.id), tx);
                }
            }
            Key::Up | Key::Down | Key::Tab if count > 0 => {
                let back = event.key == Key::Up || (event.key == Key::Tab && event.mods.shift);
                let step = if back { count - 1 } else { 1 };
                let index = (quick.pick() + step) % count;
                quick.cursor = Some((quick.query.text.clone(), index));
            }
            _ => return false,
        }
        true
    };
    let matches = quick.matches();
    let count = matches.len();
    let pick = quick.pick();
    let chosen = matches.get(pick);
    let chosen = chosen.map_or_else(String::new, |action| format!("quick-{}", action.id));
    let first = pick
        .saturating_sub(ROWS / 2)
        .min(count.saturating_sub(ROWS));
    let rows =
        matches
            .into_iter()
            .enumerate()
            .skip(first)
            .take(ROWS)
            .map(|(i, action)| {
                let on = i == pick;
                let Action { id, title, keys, menu } = action;
                let aside = if keys.is_empty() { menu.to_owned() } else { keys };
                row()
                    .key(format!("quick-{id}"))
                    .role("option")
                    .label(format!("{title}, {aside}"))
                    .checked(on)
                    .w_full()
                    .h(32.0)
                    .px(10.0)
                    .gap(8.0)
                    .items_center()
                    .radius(7.0)
                    .fill(if on {
                        t.accent
                    } else {
                        rune::Color::TRANSPARENT
                    })
                    .hover(t.hover)
                    .preserve_focus_on_press(true)
                    .child(
                        text(title)
                            .font(font(13.0, 500.0))
                            .color(if on { t.on_accent } else { t.text })
                            .truncate_fade()
                            .min_w(0.0)
                            .grow(1.0),
                    )
                    .child(text(aside).font(font(12.0, 500.0)).color(if on {
                        t.on_accent
                    } else {
                        t.muted
                    }))
                    .on_press(move |s: &mut S, tx: &mut Tx| run(s, Some(&id), tx))
            });
    let search = row()
        .w_full()
        .h(38.0)
        .px(10.0)
        .gap(8.0)
        .items_center()
        .child(icon(&icons::SEARCH, 17.0).color(t.muted))
        .child(
            text_input(&quick.query, font(14.0, 400.0))
                .key("quick-query")
                .label("Search actions")
                .active_descendant(chosen)
                .single_line()
                .placeholder("Search actions", t.muted)
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .align_y(Align::Center)
                .no_focus_ring()
                .color(t.text)
                .caret(t.accent, t.accent.alpha(0.25))
                .on_edit_opt(move |s: &mut S| Some(&mut state(s)?.query))
                .on_input_key(key),
        )
        .children((count > 0).then(|| {
            text(format!("{} / {count}", pick + 1))
                .font(font(11.0, 500.0))
                .color(t.muted)
        }));
    panel(t)
        .key("quick-actions")
        .role("dialog")
        .label("Quick Actions")
        .anchored("toolbar", Side::Bottom, Align::Center, 5.0)
        .modal_tx(true, move |s: &mut S, tx| run(s, None, tx))
        .child(
            col()
                .w(368.0)
                .padding(7.0)
                .gap(2.0)
                .child(search)
                .children((count > 0).then(|| {
                    col()
                        .role("listbox")
                        .label("Actions")
                        .w_full()
                        .gap(2.0)
                        .children(rows)
                }))
                .children((count == 0).then(|| {
                    text("No matching actions")
                        .key("quick-empty")
                        .font(font(13.0, 400.0))
                        .color(t.muted)
                        .padding(10.0)
                })),
        )
}
