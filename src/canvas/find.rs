//! Finds text in every table of the canvas, and can put other text in its place.

use super::{Canvas, count};
use crate::engine::{Cell, Pos};
use crate::theme::{Theme, font, icons};
use crate::ui;
use rune::{Align, El, Key, KeyEvent, Side, TextEdit, Tx, col, row, text, text_input};

/// A table and a cell in it.
type Hit = (usize, Pos);

fn place(&(table, at): &Hit) -> (usize, u32, u32) {
    (table, at.row, at.col)
}

pub(super) struct Find {
    pub(super) visible: bool,
    replacing: bool,
    query: TextEdit,
    replacement: TextEdit,
    /// The words the list is for, and every cell with them, table by table in reading order.
    hits: Option<(String, Vec<Hit>)>,
    /// Looking for the same words again goes on from the current cell instead of staying on it.
    last: Option<String>,
    /// The cells where Replace was. It leaves them alone should their new text have the words, too.
    done: Vec<Hit>,
}

impl Default for Find {
    fn default() -> Self {
        Self {
            visible: false,
            replacing: false,
            query: TextEdit::new(""),
            replacement: TextEdit::new(""),
            hits: None,
            last: None,
            done: vec![],
        }
    }
}

impl Find {
    /// Knows the cells again where Replace was after rows went to other places.
    pub(super) fn follow(&mut self, to: impl Fn(usize, Pos) -> Pos) {
        for (table, at) in &mut self.done {
            *at = to(*table, *at);
        }
    }

    /// The cells that Replace has yet to come to.
    fn left(&self) -> Vec<Hit> {
        let hits = self.hits.iter().flat_map(|(_, hits)| hits);
        hits.filter(|hit| !self.done.contains(hit))
            .copied()
            .collect()
    }

    /// Whether to mark a cell while the bar is open.
    pub(super) fn marks(&self, table: usize, at: Pos) -> bool {
        let hits = self
            .hits
            .as_ref()
            .filter(|(words, _)| self.visible && *words == self.query.text);
        hits.is_some_and(|(_, hits)| {
            hits.binary_search_by_key(&place(&(table, at)), place)
                .is_ok()
        })
    }
}

/// Puts `new` in place of every `old`, whatever its capitals. None if there is none.
fn replaced(input: &str, old: &str, new: &str) -> Option<String> {
    let old: Vec<char> = old.chars().flat_map(char::to_lowercase).collect();
    let mut out = String::new();
    let (mut rest, mut found) = (input, false);
    while let Some(first) = rest.chars().next() {
        let mut left = &old[..];
        // How much of the text covers all of `old`, letter by letter.
        let end = rest.char_indices().find_map(|(i, c)| {
            for lower in c.to_lowercase() {
                match left.split_first() {
                    Some((next, more)) if *next == lower => left = more,
                    _ => return Some(None),
                }
            }
            left.is_empty().then_some(Some(i + c.len_utf8()))
        });
        let skip = match end.flatten() {
            Some(end) => {
                found = true;
                out += new;
                end
            }
            None => {
                out.push(first);
                first.len_utf8()
            }
        };
        rest = &rest[skip..];
    }
    found.then_some(out)
}

impl Canvas {
    pub(super) fn show_find(&mut self, replacing: bool, tx: &mut Tx) {
        self.notice = None;
        self.find.visible = true;
        self.find.replacing = replacing;
        self.find.hits = None;
        self.find.last = None;
        self.find.done.clear();
        // A field that was in use when the bar closed would take the words back.
        self.find.replacement.focused = false;
        tx.focus("find-query", false);
        tx.instant();
    }

    fn hide_find(&mut self, tx: &mut Tx) {
        self.find.visible = false;
        self.find.hits = None;
        tx.blur();
        tx.instant();
    }

    /// After something else than the bar has changed the tables, and maybe the selection. Then
    /// what is selected isn't what was found.
    pub(super) fn look_again(&mut self, moved: bool) {
        self.find.last.take_if(|_| moved);
        self.find.done.clear();
        self.look_anew();
    }

    /// The same after rows went to other places, and the selection with them.
    pub(super) fn look_anew(&mut self) {
        self.find.hits = None;
        if self.find.visible {
            self.look();
        }
    }

    fn look(&mut self) {
        let words = &self.find.query.text;
        // Only while the bar is open does nobody change the tables but it and agents.
        let known = self.find.hits.as_ref().filter(|_| self.find.visible);
        if known.is_some_and(|(known, _)| known == words) {
            return;
        }
        let p = self.project();
        let needle = words.to_lowercase();
        let mut hits: Vec<Hit> = vec![];
        for (i, t) in p.tables.iter().enumerate().filter(|_| !needle.is_empty()) {
            for (&at, cell) in t.sheet.cells() {
                let has = |s: &str| s.to_lowercase().contains(&needle);
                if t.visible(at) && (has(&cell.input) || has(&p.results.display(i, at))) {
                    hits.push((i, at));
                }
            }
        }
        hits.sort_unstable_by_key(place);
        self.find.hits = Some((words.clone(), hits));
    }

    pub(super) fn find_next(&mut self, back: bool, tx: &mut Tx) {
        if self.find.query.text.is_empty() {
            return self.show_find(self.find.replacing, tx);
        }
        self.look();
        let hits = self.find.hits.as_ref().map(|(_, hits)| hits.clone());
        let hits = hits.unwrap_or_default();
        if hits.is_empty() && !self.find.visible {
            let words = &self.find.query.text;
            self.say(format!("“{words}” isn’t in any table on this canvas."), tx);
        }
        self.find_from(self.project().active, &hits, back, tx);
    }

    /// Goes from a cell to the next of these.
    fn find_from(&mut self, from: Hit, hits: &[Hit], back: bool, tx: &mut Tx) {
        let words = self.find.query.text.clone();
        let again = self.find.last.as_ref() == Some(&words);
        let n = hits.len();
        if n == 0 {
            return;
        }
        let i = match hits.binary_search_by_key(&place(&from), place) {
            Ok(i) if !again => i,
            Ok(i) | Err(i) if back => (i + n - 1) % n,
            Ok(i) => (i + 1) % n,
            Err(i) => i % n,
        };
        let (table, at) = hits[i];
        self.deselect_chart(tx);
        self.raise(table);
        let p = self.project_mut();
        p.selected.clear();
        p.active = (table, at);
        p.far = None;
        p.leave_overview();
        self.reveal_cell(table, at);
        self.find.last = Some(words);
        tx.instant();
    }

    /// The cell with the words replaced. Formulas are left alone, and so is a cell that only
    /// shows the words, as in $4,800 typed as 4800.
    fn replacement(&self, (table, at): Hit) -> Option<Cell> {
        let table = &self.project().tables[table];
        let cell = table
            .sheet
            .cell(at)
            .filter(|_| table.pivot.is_none() && !table.locked)?;
        let (old, new) = (&self.find.query.text, &self.find.replacement.text);
        let input = replaced(&cell.input, old, new).filter(|_| !cell.is_formula())?;
        Some(Cell {
            input: input.into(),
            ..cell.clone()
        })
    }

    /// Replaces the words in the current cell and goes on to the next.
    fn replace_one(&mut self, tx: &mut Tx) {
        if self.find.query.text.is_empty() {
            return self.show_find(self.find.replacing, tx);
        }
        self.notice = None;
        self.look();
        let here = self.project().active;
        if self.find.last.as_ref() != Some(&self.find.query.text) {
            self.find.done.clear();
        } else if self.find.left().contains(&here) {
            match self.replacement(here) {
                Some(cell) => self.replace(vec![(here, cell)]),
                None => _ = self.is_fixed(tx),
            }
        }
        self.look();
        let left = self.find.left();
        if left.is_empty() && !self.find.done.is_empty() {
            self.say("Every match has been replaced.".into(), tx);
        }
        // A filter may have hidden the cell and moved the selection.
        self.find_from(here, &left, false, tx);
    }

    fn replace_all(&mut self, tx: &mut Tx) {
        self.notice = None;
        self.look();
        let hits = self.find.left();
        if hits.is_empty() {
            // The bar says that there are no matches.
            return;
        }
        let cells = hits
            .iter()
            .filter_map(|&hit| Some((hit, self.replacement(hit)?)));
        let cells: Vec<_> = cells.collect();
        let (done, left) = (cells.len(), hits.len() - cells.len());
        self.replace(cells);
        let mut said = format!("Replaced text in {}.", count(done, "cell"));
        if left > 0 {
            let left = count(left, "cell");
            said += &format!(
                " Left {left}, where a formula, format or pivot table makes the text, or the table is locked."
            );
        }
        self.hide_find(tx);
        self.say(said, tx);
    }

    fn replace(&mut self, cells: Vec<(Hit, Cell)>) {
        if cells.is_empty() {
            return;
        }
        self.find.done.extend(cells.iter().map(|(hit, _)| *hit));
        let p = self.project_mut();
        for ((table, at), cell) in cells {
            p.tables[table].sheet.put(at, cell);
        }
        p.recalculate();
        self.find.hits = None;
    }

    fn find_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        match ev.key {
            Key::Enter | Key::Command('g') => self.find_next(ev.mods.shift, tx),
            Key::Escape => self.hide_find(tx),
            _ => return false,
        }
        true
    }
}

pub(super) fn bar(s: &Canvas, t: &Theme) -> Option<El> {
    let f = &s.find;
    if !f.visible {
        return None;
    }
    let field = |edit: &TextEdit, key: &'static str, label: &'static str| {
        text_input(edit, font(13.0, 400.0))
            .key(key)
            .label(label)
            .placeholder(label, t.muted)
            .single_line()
            .select_all_on_focus(true)
            .align_y(Align::Center)
            .grow(1.0)
            .min_w(0.0)
            .h(28.0)
            .px(8.0)
            .radius(7.0)
            .fill(t.field)
            .color(t.text)
            .on_input_key(Canvas::find_key)
    };
    let action = |key: &str, label: &str, act: fn(&mut Canvas, &mut Tx)| {
        ui::button(t, key, label)
            .px(9.0)
            .fill(t.field)
            .preserve_focus_on_press(true)
            .child(text(label.to_owned()).font(font(12.0, 550.0)).color(t.text))
            .on_press(act)
    };
    let known = f.hits.as_ref().filter(|(words, _)| *words == f.query.text);
    let status = known.map(|(_, hits)| {
        let here = hits.binary_search_by_key(&place(&s.project().active), place);
        let label = match (hits.len(), here) {
            (0, _) => "No matches found.".into(),
            (n, Ok(i)) => format!("{} of {n}", i + 1),
            (n, Err(_)) => format!("{n} found"),
        };
        text(label.clone())
            .key("find-count")
            .role("status")
            .label(label)
            .font(font(12.0, 500.0))
            .color(t.muted)
    });
    let mut first = row()
        .w_full()
        .items_center()
        .gap(6.0)
        .child(
            field(&f.query, "find-query", "Find on This Canvas")
                .on_edit(|s: &mut Canvas| &mut s.find.query),
        )
        .children(status)
        .child(action("find-prev", "Previous", |s, tx| {
            s.find_next(true, tx)
        }))
        .child(action("find-next", "Next", |s, tx| s.find_next(false, tx)));
    if !f.replacing {
        first = first.child(action("find-replacing", "Replace…", |s, tx| {
            s.find.replacing = true;
            tx.focus("find-replacement", false);
            tx.instant();
        }));
    }
    let close = ui::icon_button(t, "close-find", "Close Find", &icons::CLOSE, false);
    let first = first.child(close.on_press(Canvas::hide_find));
    let second = f.replacing.then(|| {
        row()
            .w_full()
            .items_center()
            .gap(6.0)
            .child(
                field(&f.replacement, "find-replacement", "Replace With")
                    .on_edit(|s: &mut Canvas| &mut s.find.replacement),
            )
            .child(action("replace-one", "Replace", Canvas::replace_one))
            .child(action("replace-all", "Replace All", Canvas::replace_all))
    });
    Some(
        ui::panel(t)
            .key("find-bar")
            .role("search")
            .label("Find on This Canvas")
            .w(520.0)
            .anchored("toolbar", Side::Bottom, Align::Center, 5.0)
            .modal_tx(true, Canvas::hide_find)
            .child(
                col()
                    .w_full()
                    .padding(8.0)
                    .gap(6.0)
                    .child(first)
                    .children(second),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::replaced;

    #[test]
    fn replacing_ignores_capitals_and_never_splits_a_letter() {
        let to = |input, old, new| replaced(input, old, new);
        assert_eq!(
            to("Tea, TEA and teapot", "tea", "Coffee").unwrap(),
            "Coffee, Coffee and Coffeepot"
        );
        assert_eq!(to("aaa", "aa", "b").unwrap(), "ba");
        assert_eq!(to("ÉTÉ", "té", "x").unwrap(), "Éx");
        assert_eq!(to("a-b-c", "-", "").unwrap(), "abc");
        // İ is two letters in lower case, and half of it is no match.
        assert_eq!(to("İ", "i", "x"), None);
        assert_eq!(to("abc", "x", "y"), None);
        assert_eq!(to("abc", "abcd", "y"), None);
    }
}
