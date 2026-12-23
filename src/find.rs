//! Find in the current table, separate from the sidebar's document search.

use rune::{Align, El, Key, TextEdit, Tx, row, text, text_input};

use crate::app::App;
use crate::engine::Pos;
use crate::grid;
use crate::theme::{Theme, font, icons};
use crate::ui::{button, icon_button};

pub struct Find {
    pub visible: bool,
    query: TextEdit,
    pub matches: Option<(String, Vec<Pos>)>,
    pub last_run: Option<String>,
}

impl Default for Find {
    fn default() -> Self {
        Self {
            visible: false,
            query: TextEdit::new(""),
            matches: None,
            last_run: None,
        }
    }
}

fn order(p: &Pos) -> (u32, u32) {
    (p.row, p.col)
}

impl App {
    pub fn show_find(&mut self, tx: &mut Tx) {
        self.find.visible = true;
        self.find.last_run = None;
        self.find.matches = None;
        tx.focus("find-query", false);
    }

    pub fn hide_find(&mut self, tx: &mut Tx) {
        if self.find.query.focused {
            tx.blur();
        }
        self.find.visible = false;
        self.find.matches = None;
    }

    pub fn find_next(&mut self, back: bool, tx: &mut Tx) {
        self.commit(tx);
        let query = &self.find.query.text;
        if query.is_empty() {
            return self.show_find(tx);
        }
        let repeat = self.find.last_run.as_ref() == Some(query);
        if !repeat {
            self.find.last_run = Some(query.clone());
        }
        if self.find.matches.as_ref().is_none_or(|(q, _)| q != query) {
            let needle = query.to_lowercase();
            let mut hits: Vec<_> = self
                .sheet()
                .cells()
                .iter()
                .filter(|(p, cell)| {
                    cell.input.to_lowercase().contains(&needle)
                        || self
                            .calc
                            .display(self.sheet(), **p)
                            .to_lowercase()
                            .contains(&needle)
                })
                .map(|(&p, _)| p)
                .collect();
            hits.sort_unstable_by_key(order);
            self.find.matches = Some((query.clone(), hits));
        }
        let (_, hits) = self.find.matches.as_ref().unwrap();
        if hits.is_empty() {
            return;
        }
        let at = order(&self.sel().active);
        let i = match hits.binary_search_by_key(&at, order) {
            Ok(i) if !repeat => i,
            Ok(i) | Err(i) if back => (i + hits.len() - 1) % hits.len(),
            Ok(i) => (i + 1) % hits.len(),
            Err(i) => i % hits.len(),
        };
        let p = hits[i];
        self.select(p, p);
        self.tab_from = None;
        grid::reveal(self, p, tx);
    }
}

pub fn bar(app: &App, t: &Theme) -> Option<El> {
    let f = &app.find;
    if !f.visible {
        return None;
    }
    let status = f
        .matches
        .as_ref()
        .filter(|(q, _)| q == &f.query.text)
        .map(|(_, hits)| {
            let count = hits.len();
            let label = if count == 0 {
                "No matches".into()
            } else if let Ok(i) = hits.binary_search_by_key(&order(&app.sel().active), order) {
                format!("{} of {count}", i + 1)
            } else {
                format!("{count} found")
            };
            text(label.clone())
                .key("find-count")
                .role("status")
                .label(label)
                .font(font(12.0, 500.0))
                .color(t.muted)
        });
    let step = |key, label, back| {
        button(t, key, label)
            .px(8.0)
            .preserve_focus_on_press(true)
            .child(
                text(label.to_string())
                    .font(font(12.0, 500.0))
                    .color(t.text),
            )
            .on_press(move |s: &mut App, tx: &mut Tx| s.find_next(back, tx))
    };
    Some(
        row()
            .key("find-bar")
            .w_full()
            .h(40.0)
            .px(10.0)
            .items_center()
            .gap(6.0)
            .fill(t.sidebar)
            .child(
                text_input(&f.query, font(13.0, 400.0))
                    .key("find-query")
                    .label("Find in Table")
                    .placeholder("Find in Table", t.muted)
                    .single_line()
                    .select_all_on_focus(true)
                    .align_y(Align::Center)
                    .grow(1.0)
                    .min_w(0.0)
                    .h(28.0)
                    .px(8.0)
                    .radius(7.0)
                    .fill(t.bg)
                    .color(t.text)
                    .on_edit(|s: &mut App| &mut s.find.query)
                    .on_input_key(|s: &mut App, ev, tx| {
                        match ev.key {
                            Key::Enter => s.find_next(ev.mods.shift, tx),
                            Key::Escape => s.hide_find(tx),
                            _ => return false,
                        }
                        true
                    }),
            )
            .children(status)
            .child(step("find-prev", "Previous", true))
            .child(step("find-next", "Next", false))
            .child(
                icon_button(t, "close-find", "Close Find", &icons::CLOSE, false)
                    .preserve_focus_on_press(true)
                    .on_press(App::hide_find),
            ),
    )
}
