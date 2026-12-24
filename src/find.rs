//! Find in the current table, separate from the sidebar's document search.

use rune::{Align, El, Key, TextEdit, Tx, row, text, text_input};

use crate::app::App;
use crate::engine::{Cell, Pos};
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

impl Find {
    pub fn show(&mut self, tx: &mut Tx) {
        self.visible = true;
        self.last_run = None;
        self.matches = None;
        tx.focus("find-query", false);
    }

    pub fn hide(&mut self, tx: &mut Tx) {
        if self.query.focused {
            tx.blur();
        }
        self.visible = false;
        self.matches = None;
    }

    pub fn next<'a>(
        &mut self,
        active: Pos,
        back: bool,
        tx: &mut Tx,
        cells: impl Iterator<Item = (&'a Pos, &'a Cell)>,
        display: impl Fn(Pos) -> String,
    ) -> Option<Pos> {
        let query = &self.query.text;
        if query.is_empty() {
            self.show(tx);
            return None;
        }
        let repeat = self.last_run.as_ref() == Some(query);
        if !repeat {
            self.last_run = Some(query.clone());
        }
        if self.matches.as_ref().is_none_or(|(q, _)| q != query) {
            let needle = query.to_lowercase();
            let mut hits: Vec<_> = cells
                .filter(|(p, cell)| {
                    cell.input.to_lowercase().contains(&needle)
                        || display(**p).to_lowercase().contains(&needle)
                })
                .map(|(&p, _)| p)
                .collect();
            hits.sort_unstable_by_key(order);
            self.matches = Some((query.clone(), hits));
        }
        let (_, hits) = self.matches.as_ref().unwrap();
        if hits.is_empty() {
            return None;
        }
        let i = match hits.binary_search_by_key(&order(&active), order) {
            Ok(i) if !repeat => i,
            Ok(i) | Err(i) if back => (i + hits.len() - 1) % hits.len(),
            Ok(i) => (i + 1) % hits.len(),
            Err(i) => i % hits.len(),
        };
        Some(hits[i])
    }
}

impl App {
    pub fn find_next(&mut self, back: bool, tx: &mut Tx) {
        self.commit(tx);
        let doc = &self.docs[self.open];
        let Some(p) = self
            .find
            .next(doc.sel.active, back, tx, doc.sheet.cells().iter(), |p| {
                self.calc.display(&doc.sheet, p)
            })
        else {
            return;
        };
        self.select(p, p);
        self.tab_from = None;
        grid::reveal(self, p, tx);
    }
}

pub fn bar<S: 'static>(
    f: &Find,
    active: Pos,
    t: &Theme,
    state: fn(&mut S) -> &mut Find,
    next: fn(&mut S, bool, &mut Tx),
) -> Option<El> {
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
            } else if let Ok(i) = hits.binary_search_by_key(&order(&active), order) {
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
            .on_press(move |s: &mut S, tx: &mut Tx| next(s, back, tx))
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
                    .on_edit(move |s: &mut S| &mut state(s).query)
                    .on_input_key(move |s: &mut S, ev, tx| {
                        match ev.key {
                            Key::Enter | Key::Command('g') => next(s, ev.mods.shift, tx),
                            Key::Escape => state(s).hide(tx),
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
                    .on_press(move |s: &mut S, tx: &mut Tx| state(s).hide(tx)),
            ),
    )
}
