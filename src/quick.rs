//! Keyboard access to frequently used commands without leaving the table.

use rune::{Align, El, Key, KeyEvent, Side, TextEdit, Tx, col, icon, row, text, text_input};

use crate::app::App;
use crate::theme::{Theme, font, icons};
use crate::ui::panel;

const ROWS: usize = 6;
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
}

impl Default for Quick {
    fn default() -> Self {
        Self {
            query: TextEdit::new(""),
            cursor: None,
        }
    }
}

impl Quick {
    fn pick(&self) -> usize {
        self.cursor
            .as_ref()
            .filter(|(query, _)| query == &self.query.text)
            .map_or(0, |(_, index)| *index)
    }

    fn matches(&self) -> Vec<(&'static str, &'static str, &'static str)> {
        let query = self.query.text.to_lowercase();
        let mut matches: Vec<_> = ACTIONS
            .iter()
            .copied()
            .filter(|(_, title, _)| {
                let title = title.to_lowercase();
                query.split_whitespace().all(|word| title.contains(word))
            })
            .collect();
        if !query.is_empty() {
            matches.sort_by_key(|(_, title, _)| !title.to_lowercase().starts_with(query.trim()));
        }
        matches
    }
}

fn run(app: &mut App, tx: &mut Tx, id: &str) {
    tx.blur();
    if !app.command(id, tx) {
        tx.announce("This action isn’t available.", rune::LiveRegion::Assertive);
    }
}

fn key(app: &mut App, event: &KeyEvent, tx: &mut Tx) -> bool {
    let matches = app.quick.matches();
    let count = matches.len();
    match event.key {
        Key::Escape => {
            app.popover = None;
            tx.blur();
        }
        Key::Enter => {
            if let Some(&(id, _, _)) = matches.get(app.quick.pick()) {
                run(app, tx, id);
            }
        }
        Key::Up | Key::Down | Key::Tab if count > 0 => {
            let back = event.key == Key::Up || (event.key == Key::Tab && event.mods.shift);
            let step = if back { count - 1 } else { 1 };
            let index = (app.quick.pick() + step) % count;
            app.quick.cursor = Some((app.quick.query.text.clone(), index));
            tx.announce(matches[index].1, rune::LiveRegion::Polite);
        }
        _ => return false,
    }
    true
}

pub fn view(app: &App, t: &Theme) -> El {
    let quick = &app.quick;
    let matches = quick.matches();
    let count = matches.len();
    let pick = quick.pick();
    let first = pick
        .saturating_sub(ROWS / 2)
        .min(count.saturating_sub(ROWS));
    let rows =
        matches
            .into_iter()
            .enumerate()
            .skip(first)
            .take(ROWS)
            .map(|(i, (id, title, shortcut))| {
                let on = i == pick;
                row()
                    .key(format!("quick-{id}"))
                    .role("option")
                    .label(title)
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
                            .grow(1.0),
                    )
                    .child(text(shortcut).font(font(12.0, 500.0)).color(if on {
                        t.on_accent
                    } else {
                        t.muted
                    }))
                    .on_press(move |s: &mut App, tx: &mut Tx| run(s, tx, id))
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
                .single_line()
                .placeholder("Search actions", t.muted)
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .align_y(Align::Center)
                .no_focus_ring()
                .color(t.text)
                .caret(t.accent, t.accent.alpha(0.25))
                .on_edit(|s: &mut App| &mut s.quick.query)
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
        .modal(true, |s: &mut App| s.popover = None)
        .child(
            col()
                .w(368.0)
                .padding(7.0)
                .gap(2.0)
                .child(search)
                .children(rows)
                .children((count == 0).then(|| {
                    text("No matching actions")
                        .key("quick-empty")
                        .font(font(13.0, 400.0))
                        .color(t.muted)
                        .padding(10.0)
                })),
        )
}
