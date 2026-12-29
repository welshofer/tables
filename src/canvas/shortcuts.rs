//! A read-only guide to menu shortcuts and moving around the canvas.

use super::{Canvas, menus};
use crate::quick::Action;
use crate::theme::{Theme, font, icons};
use crate::ui;
use rune::{Align, El, Key, KeyEvent, ScrollSpec, Side, TextEdit, Tx, col, row, text, text_input};
use rune_kit::ScrollBar;

pub(super) struct Panel {
    query: TextEdit,
    cursor: usize,
    actions: Vec<Action>,
    focus: Option<(String, bool)>,
}

impl Panel {
    pub(super) fn new(focus: Option<(String, bool)>) -> Self {
        let mut actions = menus::keyboard_shortcuts();
        for (i, (menu, title, keys)) in [
            ("Navigation", "Move Between Canvas and Inspector", "F6"),
            ("Navigation", "Focus the Toolbar", "⌃F5"),
            ("Navigation", "Move Between Cells", "← ↑ → ↓"),
            ("Navigation", "Extend the Selection", "⇧← ↑ → ↓"),
            ("Navigation", "Jump to the Edge of Data", "⌘← ↑ → ↓"),
            ("Navigation", "Extend to the Edge of Data", "⇧⌘← ↑ → ↓"),
            ("Navigation", "Move to the Next Cell", "Tab"),
            ("Navigation", "Move to the Previous Cell", "⇧Tab"),
            (
                "Navigation",
                "Collapse or Expand a Group from Its Summary Row",
                "← / →",
            ),
            (
                "Navigation",
                "Collapse or Expand All Groups of a Level",
                "⌥← / ⌥→",
            ),
            ("Editing", "Edit a Cell or Finish an Entry", "Return"),
            ("Editing", "Finish an Entry and Move Up", "⇧Return"),
            ("Editing", "Edit a Cell", "F2"),
            ("Editing", "Add a Line in a Cell", "⌥Return / ⌘Return"),
            ("Editing", "End Editing or Close a Panel", "Escape"),
            ("Editing", "Clear Cells or Delete Objects", "Delete"),
            ("Editing", "Work a Checkbox or Pop-Up Menu", "Space"),
            ("Editing", "Open the Selection’s Menu", "⇧F10"),
            ("Canvas", "Pan the Canvas", "Scroll"),
            ("Canvas", "Zoom the Canvas", "⌥Scroll / Pinch"),
            ("Objects", "Move Selected Objects", "← ↑ → ↓"),
            ("Objects", "Move Objects by Ten Points", "⇧← ↑ → ↓"),
        ]
        .into_iter()
        .enumerate()
        {
            actions.push(Action {
                id: format!("extra-{i}").into(),
                title: title.into(),
                keys: keys.into(),
                menu,
            });
        }
        Self {
            query: TextEdit::new(""),
            cursor: 0,
            actions,
            focus,
        }
    }

    fn hits(&self) -> Vec<&Action> {
        let query = parts(&self.query.text);
        let modified = query
            .iter()
            .any(|word| matches!(word.as_str(), "command" | "shift" | "option" | "control"));
        self.actions
            .iter()
            .filter(|action| {
                let title = format!("{} {}", action.menu, action.title).to_lowercase();
                (!modified && query.iter().all(|word| title.contains(word)))
                    || action.keys.split('/').any(|keys| {
                        let keys = parts(keys);
                        query.iter().all(|word| keys.contains(word))
                    })
            })
            .collect()
    }
}

fn parts(text: &str) -> Vec<String> {
    let mut text = text.to_lowercase();
    for (symbol, name) in [
        ("⌘", "command "),
        ("⇧", "shift "),
        ("⌥", "option "),
        ("⌃", "control "),
        ("↑", "up "),
        ("↓", "down "),
        ("←", "left "),
        ("→", "right "),
        ("↩", "return "),
        ("⇥", "tab "),
        ("−", "-"),
    ] {
        text = text.replace(symbol, name);
    }
    text.split_whitespace().map(str::to_owned).collect()
}

fn dismiss(s: &mut Canvas, tx: &mut Tx) {
    let focus = s.shortcuts.take().and_then(|panel| panel.focus);
    if let Some((focus, ring)) = focus {
        tx.focus(focus, ring);
    } else {
        tx.blur();
    }
    tx.instant();
}

fn key(s: &mut Canvas, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key == Key::Escape {
        dismiss(s, tx);
        return true;
    }
    let Some(panel) = &mut s.shortcuts else {
        return false;
    };
    let hits = panel.hits();
    let count = hits.len();
    if count > 0 && matches!(ev.key, Key::Up | Key::Down) {
        let next = (panel.cursor + if ev.key == Key::Up { count - 1 } else { 1 }) % count;
        let id = format!("shortcut-{}", hits[next].id);
        panel.cursor = next;
        tx.scroll_into_view(id);
        return true;
    }
    ev.key == Key::Enter
}

pub(super) fn view(s: &Canvas, t: &Theme, w: f32, h: f32) -> Option<El> {
    let panel = s.shortcuts.as_ref()?;
    let hits = panel.hits();
    let selected = hits
        .get(panel.cursor)
        .map_or_else(String::new, |a| format!("shortcut-{}", a.id));
    let search = text_input(&panel.query, font(13.0, 400.0))
        .key("shortcuts-search")
        .label("Search Keyboard Shortcuts")
        .active_descendant(selected)
        .placeholder("Search commands or keys", t.muted)
        .single_line()
        .h(32.0)
        .w_full()
        .color(t.text)
        .caret(t.accent, t.accent.alpha(0.25))
        .on_edit_opt(|s: &mut Canvas| Some(&mut s.shortcuts.as_mut()?.query))
        .on_input_change(|s: &mut Canvas, tx| {
            s.shortcuts.iter_mut().for_each(|panel| panel.cursor = 0);
            tx.scroll_to_instant("shortcuts-list", 0.0, 0.0);
        })
        .on_input_key(key);
    let mut list = col()
        .key("shortcuts-list")
        .role("listbox")
        .label("Shortcuts by Category")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    let mut group = "";
    let words = |value: String, weight, ink| text(value).font(font(12.0, weight)).color(ink);
    for (i, action) in hits.iter().enumerate() {
        if action.menu != group {
            group = action.menu;
            list = list.child(words(group.into(), 600.0, t.muted).mt(10.0).mb(4.0));
        }
        list = list.child(
            row()
                .key(format!("shortcut-{}", action.id))
                .role("option")
                .label(format!("{}, {}", action.title, action.keys))
                .checked(i == panel.cursor)
                .w_full()
                .min_h(32.0)
                .px(7.0)
                .gap(10.0)
                .items_center()
                .radius(5.0)
                .fill(if i == panel.cursor {
                    t.accent.alpha(0.12)
                } else {
                    rune::Color::TRANSPARENT
                })
                .preserve_focus_on_press(true)
                .child(
                    words(action.title.to_string(), 400.0, t.text)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate_fade(),
                )
                .child(words(action.keys.clone(), 500.0, t.muted))
                .on_press(move |s: &mut Canvas| {
                    s.shortcuts.iter_mut().for_each(|panel| panel.cursor = i);
                }),
        );
    }
    if hits.is_empty() {
        list = list.child(
            words("No shortcuts match your search.".into(), 400.0, t.muted).key("shortcuts-empty"),
        );
    }
    let close = ui::icon_button(t, "close-shortcuts", "Close", &icons::CLOSE, false)
        .help("Close Keyboard Shortcuts (Escape)")
        .on_press(dismiss);
    let heading = row()
        .w_full()
        .items_center()
        .child(
            text("Keyboard Shortcuts")
                .font(font(14.0, 600.0))
                .color(t.text)
                .grow(1.0),
        )
        .child(close);
    let body = col()
        .w_full()
        .h_full()
        .gap(8.0)
        .child(heading)
        .child(search)
        .child(list.scroll_bar(&ui::kit(t)));
    Some(
        ui::panel(t)
            .key("keyboard-shortcuts")
            .role("dialog")
            .label("Keyboard Shortcuts")
            .anchored("toolbar", Side::Bottom, Align::Center, 6.0)
            .modal_tx(true, dismiss)
            .size(490.0_f32.min(w - 24.0), (h - 112.0).min(420.0))
            .padding(12.0)
            .child(body),
    )
}
