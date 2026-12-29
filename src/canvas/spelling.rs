use super::{Canvas, Rename};
use crate::engine::{Pos, Value};
use rune::{El, PopupItem, TextEdit, Tx};
use std::collections::BTreeSet;
use std::ops::Range;
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq)]
enum Hit {
    Title(Uuid),
    Cell(Uuid, Pos),
    Text(Uuid),
    Description(Uuid),
}
pub(super) struct State {
    pub(super) on: bool,
    pub(super) document: bool,
    ignored: BTreeSet<String>,
    last: Option<(Uuid, Hit, usize)>,
}
impl Default for State {
    fn default() -> Self {
        Self {
            on: true,
            document: false,
            ignored: BTreeSet::new(),
            last: None,
        }
    }
}
impl State {
    pub(super) fn skip(&self, text: &str) -> Vec<Range<usize>> {
        if text.trim_start().starts_with('=') {
            return vec![0..text.len()];
        }
        let mut start = 0;
        let mut skipped: Vec<_> = text
            .split_inclusive(char::is_whitespace)
            .filter_map(|part| {
                let range = start..start + part.len();
                start = range.end;
                let word = part
                    .trim()
                    .trim_matches(|c: char| !c.is_alphanumeric() && c != '@');
                let capitals = word.chars().any(char::is_alphabetic)
                    && word
                        .chars()
                        .filter(|c| c.is_alphabetic())
                        .all(char::is_uppercase);
                (capitals
                    || word.chars().any(|c| c.is_numeric())
                    || part.contains('@')
                    || part.contains("://")
                    || part.starts_with("www.")
                    || word.contains('.'))
                .then_some(range)
            })
            .collect();
        start = 0;
        for part in text.split_inclusive(|c: char| !c.is_alphabetic() && c != '\'' && c != '’') {
            let word = part
                .trim_matches(|c: char| !c.is_alphabetic() && c != '\'' && c != '’')
                .trim_matches(['\'', '’']);
            if self.ignored.contains(word) {
                let a = start + part.find(word).unwrap();
                skipped.push(a..a + word.len());
            }
            start += part.len();
        }
        skipped
    }
    fn check(&self, text: &str) -> Vec<(usize, usize)> {
        #[cfg(all(target_os = "macos", not(test)))]
        let mut found = tables_macos_auth::spelling::check(text);
        #[cfg(any(not(target_os = "macos"), test))]
        let mut found = rune::spell::misspelled(text, None).to_vec();
        let skip = self.skip(text);
        found.retain(|&(a, b)| {
            text.get(a..b).is_some() && a < b && !skip.iter().any(|r| r.start < b && a < r.end)
        });
        found
    }
}

impl Canvas {
    pub(super) fn toggle_spelling(&mut self, tx: &mut Tx) {
        self.spelling.on = !self.spelling.on;
        self.changed();
        let on = if self.spelling.on { "on" } else { "off" };
        self.say(format!("Spelling while typing is {on}."), tx);
    }
    fn spelling_edit(&self, key: &str) -> Option<(&TextEdit, Uuid, Option<Pos>)> {
        let p = self.project();
        match key {
            "words" | "image-description-field" => {
                let draft = self.wording.as_ref().filter(|d| d.part.key() == key);
                draft.map(|d| (&d.text, d.chart, None))
            }
            "note" => self.noting.as_ref().map(|d| (&d.text, d.table, Some(d.at))),
            "cell-input" | "bar-input" => self
                .editing
                .map(|_| (&self.input, p.tables[p.active.0].id, Some(p.active.1))),
            _ => self.renaming.filter(|r| r.key() == key).and_then(|r| {
                let id = match r {
                    Rename::Project => p.id,
                    Rename::Table(i) => p.tables.get(i)?.id,
                    Rename::Chart(i) => p.charts.get(i)?.id,
                    Rename::Axis(..) => return None,
                    Rename::AxisTitle(id, _) => id,
                };
                Some((&self.title, id, None))
            }),
        }
    }
    pub(super) fn spelling_field(&self, field: El, edit: &TextEdit, key: &'static str) -> El {
        let (canvas, expected) = (self.project().id, edit.text.clone());
        let target = self.spelling_edit(key).map(|(_, id, at)| (id, at));
        field
            .spellcheck(self.spelling.on || self.spelling.document)
            .spellcheck_skip(self.spelling.skip(&edit.text))
            .field_menu(
                |_: &mut Canvas, ctx, menu| match ctx.misspelled_word() {
                    Some(_) => menu
                        .separator()
                        .item(PopupItem::new("ignore-spelling", "Ignore")),
                    None => menu,
                },
                move |s: &mut Canvas, id, ctx, tx| {
                    if id != "ignore-spelling"
                        || s.project().id != canvas
                        || !(s.spelling.on || s.spelling.document)
                        || s.pressing
                        || s.panning
                        || s.resizing.is_some()
                        || s.pull.is_some()
                        || s.moving.is_some()
                        || !s.drag_origins.is_empty()
                    {
                        return;
                    }
                    let live = s
                        .spelling_edit(key)
                        .is_some_and(|(e, id, at)| target == Some((id, at)) && e.text == expected);
                    if live
                        && let Some((a, b)) = ctx.misspelled_word()
                        && let Some(word) = expected.get(a..b)
                    {
                        s.spelling.ignored.insert(word.to_owned());
                        s.say(format!("Ignored “{word}” for this session."), tx);
                        tx.instant();
                    }
                },
            )
    }
    pub(super) fn check_spelling(&mut self, tx: &mut Tx) {
        let p = self.project();
        let mut texts = Vec::new();
        for (i, t) in p.tables.iter().enumerate() {
            if t.show_title {
                texts.push((Hit::Title(t.id), t.name.as_str()));
            }
            if t.pivot.is_some() {
                continue;
            }
            let mut cells: Vec<_> = t
                .sheet
                .cells()
                .iter()
                .filter(|(at, cell)| {
                    t.visible(**at)
                        && !cell.is_formula()
                        && matches!(p.results.value(i, **at), Value::Text(_))
                })
                .collect();
            cells.sort_by_key(|(at, _)| (at.row, at.col));
            texts.extend(
                cells
                    .into_iter()
                    .map(|(at, cell)| (Hit::Cell(t.id, *at), cell.input.as_ref())),
            );
        }
        texts.extend(
            p.charts
                .iter()
                .filter_map(|c| Some((Hit::Text(c.id), c.title.as_deref()?))),
        );
        texts.extend(p.charts.iter().filter(|c| !c.locked).filter_map(|c| {
            let image = c.image.as_ref()?;
            Some((Hit::Description(c.id), &*image.description))
        }));
        let last = self
            .spelling
            .last
            .as_ref()
            .filter(|(canvas, _, _)| *canvas == p.id);
        let from = last
            .and_then(|(_, hit, end)| texts.iter().position(|(h, _)| h == hit).map(|i| (i, *end)));
        let hits: Vec<_> = texts
            .iter()
            .enumerate()
            .flat_map(|(i, (hit, text))| {
                self.spelling
                    .check(text)
                    .into_iter()
                    .map(move |range| (i, hit.clone(), range))
            })
            .collect();
        let next = from
            .and_then(|from| hits.iter().position(|(i, _, (a, _))| (*i, *a) >= from))
            .unwrap_or(0);
        let Some((_, hit, (a, b))) = hits.get(next).cloned() else {
            self.say("No misspelled words were found on this canvas.".into(), tx);
            return;
        };
        self.spelling.last = Some((p.id, hit.clone(), b));
        self.deselect_chart(tx);
        self.project_mut().leave_overview();
        match hit {
            Hit::Title(id) => {
                self.open_object(self.project().id, id, false, tx);
                self.rename(Rename::Table(self.project().active.0), tx);
                self.title.set_selection(a, b);
            }
            Hit::Cell(id, at) => {
                let Some((_, i)) = self.object_at(self.project().id, id, false, tx) else {
                    return;
                };
                let p = self.project_mut();
                p.active = (i, at);
                p.selected.clear();
                p.far = None;
                self.reveal_cell(i, at);
                if self.is_fixed(tx) {
                    return;
                }
                self.begin(super::Place::Cell, None, tx);
                self.input.set_selection(a, b);
            }
            Hit::Text(id) => {
                self.open_object(self.project().id, id, true, tx);
                let Some(i) = self.project().chart else {
                    return;
                };
                if self.project().words().is_some() {
                    self.edit_text(tx);
                    if let Some(draft) = &mut self.wording {
                        draft.text.set_selection(a, b);
                    }
                } else {
                    self.rename(Rename::Chart(i), tx);
                    self.title.set_selection(a, b);
                }
            }
            Hit::Description(id) => {
                self.open_object(self.project().id, id, true, tx);
                self.edit_image(tx);
                if let Some(draft) = &mut self.wording {
                    draft.text.set_selection(a, b);
                }
            }
        }
        // Something locked can't be corrected, which was said. The next check goes on after it.
        if self.wording.is_none() && self.renaming.is_none() && self.editing.is_none() {
            tx.instant();
            return;
        }
        self.spelling.document = true;
        self.say(
            "Misspelled word selected. Type a correction or open its menu.".into(),
            tx,
        );
        tx.instant();
    }
}
