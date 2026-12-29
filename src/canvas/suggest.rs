//! While a formula is typed: functions and tables that can finish the word, and inside a function
//! its arguments with the current one marked.

use super::{Canvas, calc, names};
use crate::engine::functions::{self, COMMON, Function};
use crate::engine::parse::{self, Tok};
use crate::engine::{Format, refs::Reference};
use crate::theme::{Theme, font};
use crate::ui;
use rune::{Align, Cursor, El, Key, KeyEvent, Mods, Side, Tx, col, el, row, text};

const MOST: usize = 7;

#[derive(Default)]
pub(super) struct Assist {
    /// The marked suggestion.
    pick: usize,
    /// The formula at which someone put the list away.
    hidden: Option<String>,
}

#[derive(Clone)]
enum Choice {
    /// What `LET` calls something in this formula.
    Name(String),
    Function(&'static Function),
    Table(usize),
}

impl Canvas {
    /// The word at the caret, where a function or a table could go.
    fn typed_word(&self) -> Option<&str> {
        let edit = &self.input;
        let (a, b) = edit.range();
        let formula = self.editing.is_some() && edit.text.starts_with('=');
        if !formula || a != b || self.project().style().format == Format::Text {
            return None;
        }
        let (head, tail) = edit.text.split_at(a);
        let word = head
            .rsplit(|c: char| !c.is_alphanumeric() && !matches!(c, '_' | '.'))
            .next()?;
        let before = head[..head.len() - word.len()].trim_end();
        let fits = word.starts_with(char::is_alphabetic)
            && before.ends_with(|c: char| "=+-−*×/÷^&(,;<>≤≥≠".contains(c))
            && !tail.starts_with(|c: char| c.is_alphanumeric() || "._(:!'".contains(c));
        // A1 is a cell, whatever tables are called.
        let cell = |r: Reference| r.start.col.is_some() && r.start.row.is_some();
        (fits && !names::quoted(head) && !parse::address(word).is_some_and(cell)).then_some(word)
    }

    fn choices(&self) -> Vec<Choice> {
        let hidden = self.assist.hidden.as_ref() == Some(&self.input.text);
        let Some(word) = self.typed_word().filter(|_| !hidden) else {
            return vec![];
        };
        let head = &self.input.text[..self.input.range().1];
        let masked = names::masked(head.strip_prefix('=').unwrap_or_default());
        let mut given = parse::given(&masked);
        // Return ends the formula rather than taking a name that is there already.
        if given.iter().any(|name| names::same(name, word)) {
            return vec![];
        }
        let word = word.to_uppercase();
        given.retain(|name| name.to_uppercase().starts_with(&word));
        given.sort_unstable();
        given.dedup_by(|a, b| names::same(a, b));
        given.truncate(3);
        let tables = self.project().tables.iter().enumerate();
        let tables = tables.filter(|(_, t)| t.name.to_uppercase().starts_with(&word));
        let tables: Vec<_> = tables.map(|(i, _)| Choice::Table(i)).take(3).collect();
        let functions = calc::functions().filter(|f| f.name.starts_with(&word));
        let mut functions: Vec<_> = functions.collect();
        functions.sort_by_key(|f| COMMON.iter().position(|name| *name == f.name).unwrap_or(99));
        functions.truncate(MOST - tables.len() - given.len());
        let given = given.into_iter().map(|name| Choice::Name(name.into()));
        let functions = functions.into_iter().map(Choice::Function);
        given.chain(functions).chain(tables).collect()
    }

    /// The function whose arguments the caret is among, and which of them it is in.
    pub(super) fn call(&self) -> Option<(&'static Function, usize)> {
        let head = self.input.text.get(..self.input.range().1)?;
        let mut open: Vec<(Option<String>, usize)> = vec![];
        let mut last = None;
        for token in parse::tokenize(&names::masked(head.strip_prefix('=')?)).0 {
            let name = last.take();
            match token.tok {
                Tok::Open => open.push((name, 0)),
                Tok::Close => _ = open.pop(),
                Tok::Comma => open.last_mut()?.1 += 1,
                Tok::Name(name) => last = Some(name),
                _ => {}
            }
        }
        let mut calls = open.into_iter().rev();
        let (name, at) = calls.find_map(|(name, at)| Some((name?, at)))?;
        Some((functions::find(&name)?, at))
    }

    fn choose(&mut self, choice: Choice, tx: &mut Tx) {
        let Some(word) = self.typed_word() else {
            return;
        };
        let caret = self.input.range().1;
        let start = caret - word.len();
        let text = match choice {
            Choice::Name(name) => name,
            Choice::Function(f) if f.args.is_empty() => format!("{}()", f.name),
            Choice::Function(f) => format!("{}(", f.name),
            Choice::Table(i) => names::qualifier(&self.project().tables[i].name),
        };
        self.input.set_selection(start, caret);
        self.input.insert(&text);
        self.assist = Assist::default();
        if let Some(place) = self.editing {
            tx.focus(place.key(), false);
        }
        tx.instant();
    }

    /// The row that Return takes. VoiceOver is there while the list is open.
    pub(super) fn suggested(&self) -> String {
        match self.choices().len() {
            0 => String::new(),
            n => format!("suggest-{}", self.assist.pick.min(n - 1)),
        }
    }

    /// Keys that work the list while it is open.
    pub(super) fn suggest_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let choices = self.choices();
        let n = choices.len();
        if n == 0 || ev.mods != Mods::default() {
            return false;
        }
        let pick = self.assist.pick.min(n - 1);
        match ev.key {
            Key::Down => self.assist.pick = (pick + 1) % n,
            Key::Up => self.assist.pick = (pick + n - 1) % n,
            Key::Enter | Key::Tab => self.choose(choices[pick].clone(), tx),
            Key::Escape => self.assist.hidden = Some(self.input.text.clone()),
            _ => {
                self.assist.pick = 0;
                return false;
            }
        }
        true
    }
}

fn signature(s: &Canvas, t: &Theme) -> Option<El> {
    let (f, at) = s.call()?;
    let small = |s: &str, weight, color| text(s.to_owned()).font(font(12.0, weight)).color(color);
    let args: Vec<_> = f.args.split_terminator(", ").collect();
    let last = args.len().saturating_sub(1);
    let mut line = row().child(small(&format!("{}(", f.name), 600.0, t.text));
    for (i, arg) in args.iter().enumerate() {
        let on = i == at.min(last);
        let ink = if on { t.accent } else { t.muted };
        line = line.child(
            small(arg, if on { 650.0 } else { 400.0 }, ink).key(format!("signature-arg-{i}")),
        );
        if i < last {
            line = line.child(small(",\u{a0}", 400.0, t.muted));
        }
    }
    let line = line.child(small(")", 600.0, t.text));
    let current = args.get(at.min(last)).copied().unwrap_or_default();
    Some(
        col()
            .key("signature")
            .role("status")
            .label(format!(
                "{}({}). Current argument: {current}. {}",
                f.name, f.args, f.help
            ))
            .px(10.0)
            .py(7.0)
            .gap(3.0)
            // The label has all of it, so that VoiceOver says it once.
            .child(line.a11y_hidden())
            .child(
                small(f.help, 400.0, t.muted)
                    .w(330.0)
                    .wrap_anywhere()
                    .a11y_hidden(),
            ),
    )
}

pub(super) fn popup(s: &Canvas, t: &Theme) -> Option<El> {
    let place = s.editing.filter(|_| s.functions.is_none())?;
    let panel = |key: &'static str| {
        ui::panel(t)
            .key(key)
            .anchored(place.key(), Side::Bottom, Align::Start, 6.0)
            .instant_changes()
    };
    let small = |s: &str, weight, color| text(s.to_owned()).font(font(12.0, weight)).color(color);
    let choices = s.choices();
    if choices.is_empty() {
        return Some(panel("signature-panel").child(signature(s, t)?));
    }
    let pick = s.assist.pick.min(choices.len() - 1);
    let rows = choices.into_iter().enumerate().map(|(i, choice)| {
        let on = i == pick;
        let (ink, sub) = match on {
            true => (t.on_accent, t.on_accent.alpha(0.85)),
            false => (t.text, t.muted),
        };
        let (name, help, dot) = match &choice {
            Choice::Name(name) => (name.as_str(), "Named in this formula", None),
            Choice::Function(f) => (f.name, f.help, None),
            Choice::Table(i) => {
                let table = &s.project().tables[*i];
                (table.name.as_str(), "Table", Some(t.ink(table.tint)))
            }
        };
        let item = row()
            .key(format!("suggest-{i}"))
            .role("option")
            .label(format!("{name}. {help}"))
            .checked(on)
            .w_full()
            .h(27.0)
            .px(8.0)
            .gap(7.0)
            .items_center()
            .radius(6.0)
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .children(dot.map(|dot| {
                let dot = if on { t.on_accent } else { dot };
                el().size(7.0, 7.0).radius(3.5).fill(dot)
            }))
            .child(small(name, 600.0, ink))
            .child(
                small(help, 400.0, sub)
                    .truncate()
                    .align(Align::End)
                    .grow(1.0),
            )
            .on_press(move |s: &mut Canvas, tx: &mut Tx| s.choose(choice.clone(), tx));
        match on {
            true => item.fill(t.accent),
            false => item.hover(t.hover),
        }
    });
    Some(
        panel("suggestions")
            .role("listbox")
            .label("Suggestions")
            .child(
                col()
                    .child(
                        col()
                            .key("suggestion-rows")
                            .w(330.0)
                            .padding(5.0)
                            .children(rows),
                    )
                    .children(signature(s, t)),
            ),
    )
}
