//! Text boxes: a heading or an explanation beside the tables. One is selected, moved, copied,
//! lined up and undone like a chart, and only draws and edits differently.

use super::{Canvas, Chart, ChartKind, Grips, button, handles};
use crate::canvas::{Project, images, rows, spoken::At};
use crate::engine::{HAlign, Pos, Rect, Style, Tint};
use crate::theme::{Theme, font, styled_font};
use crate::ui;
use rune::{
    Align, Cursor, DecorationLine, El, Key, KeyEvent, LiveRegion, TextDecoration, TextEdit, Tx,
    col, el, row, text, text_input,
};

const WIDTH: f32 = 280.0;
pub(in crate::canvas) const EDGE: f32 = 8.0;
/// What an empty one shows, so that nobody loses it.
const EMPTY: &str = "Text";
pub(in crate::canvas) const LEAST: f32 = 48.0;

/// Whether this command changes how the words of a text box look.
pub(in crate::canvas) fn styles(id: &str) -> bool {
    let known = [
        "bold",
        "italic",
        "underline",
        "strike",
        "bigger",
        "smaller",
        "left",
        "center",
        "right",
    ];
    let more = ["clear-style", "copy-style", "paste-style"];
    known.contains(&id) || more.contains(&id) || id.starts_with("size:")
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::canvas) enum Part {
    Words,
    Function(usize),
    End(usize),
    /// What VoiceOver reads for an image, the width or height of an object, and where it is.
    Description,
    Side(usize),
    Place(usize),
}

impl Part {
    pub(in crate::canvas) fn key(self) -> &'static str {
        match self {
            Self::Words => "words",
            Self::Function(_) => "function",
            Self::End(_) => "plot-end",
            _ => images::field_keys(self).map_or("", |(typing, _)| typing),
        }
    }

    /// Where Tab goes from here, or Shift-Tab.
    fn next(self, back: bool) -> Option<Self> {
        let all: &[Self] = match self {
            Self::End(_) => &[0, 1, 2, 3].map(Self::End),
            Self::Side(_) | Self::Place(_) => {
                &[Self::Side(0), Self::Side(1), Self::Place(0), Self::Place(1)]
            }
            _ => return None,
        };
        let i = all.iter().position(|part| *part == self)?;
        let i = if back { i.checked_sub(1)? } else { i + 1 };
        all.get(i).copied()
    }
}

pub(in crate::canvas) struct Draft {
    pub(in crate::canvas) chart: uuid::Uuid,
    pub(in crate::canvas) part: Part,
    pub(in crate::canvas) text: TextEdit,
}

fn high(words: &str, style: &Style, width: f32) -> f32 {
    let lines = rows::lines(words, style, width - 2.0 * EDGE - 2.0);
    (lines as f32 * rows::line(style) + 2.0 * EDGE).ceil()
}

impl Chart {
    pub(in crate::canvas) fn words(position: [f32; 2]) -> Self {
        let mut words = Self::new(0, Rect::cell(Pos::new(0, 0)), position);
        words.unlink();
        words.kind = ChartKind::Text;
        words.style.size = Some(20);
        words.size[0] = WIDTH;
        words.fit();
        words
    }

    /// A text box is as high as its lines are at its width.
    pub(in crate::canvas) fn fit(&mut self) {
        if self.kind == ChartKind::Text && self.shape.is_none() {
            let words = self.title.as_deref().unwrap_or_default();
            self.size[1] = high(words, &self.style, self.size[0]);
        }
    }
}

impl Project {
    /// The selected text box.
    pub(in crate::canvas) fn words(&self) -> Option<usize> {
        self.chart
            .filter(|&i| self.charts[i].kind == ChartKind::Text)
    }
}

impl Canvas {
    pub(in crate::canvas) fn add_text(&mut self, tx: &mut Tx) {
        self.end_rename(true);
        self.finish(true, tx);
        self.chart_data = None;
        let viewport = self.world_viewport();
        let p = self.project_mut();
        let words = Chart::words([0.0; 2]);
        p.selected.clear();
        p.far = None;
        p.chart = Some(p.place_chart(words, viewport));
        self.edit_text(tx);
    }

    /// Starts typing in the selected text box.
    pub(in crate::canvas) fn edit_text(&mut self, tx: &mut Tx) {
        if self.project().chart.is_some_and(|i| {
            self.project().charts[i]
                .shape
                .is_some_and(|s| !s.kind.closed())
        }) {
            self.notice = Some("This shape doesn’t contain text.");
            tx.announce(self.notice.unwrap(), rune::LiveRegion::Assertive);
            return;
        }
        if self.refuse_locked(self.project().locked_selection(), tx) {
            return;
        }
        self.end_rename(true);
        self.finish(true, tx);
        let p = self.project();
        let Some(chart) = p.words() else { return };
        let words = p.charts[chart].title.clone().unwrap_or_default();
        let mut text = TextEdit::new(words);
        text.set_selection(0, text.text.len());
        self.wording = Some(Draft {
            chart: p.charts[chart].id,
            part: Part::Words,
            text,
        });
        tx.focus("words", false);
        tx.instant();
    }

    /// Whether someone types in a text box or shape itself, and not in a field of the inspector.
    pub(in crate::canvas) fn typing_words(&self) -> bool {
        let draft = self.wording.as_ref();
        draft.is_some_and(|draft| draft.part == Part::Words)
    }

    /// Keeps what was typed.
    pub(in crate::canvas) fn end_text(&mut self, tx: &mut Tx) -> bool {
        let Some(draft) = self.wording.take() else {
            return true;
        };
        let (mut wrong, mut step) = (None, None::<String>);
        self.spelling.document = false;
        let charts = &mut self.project_mut().charts;
        if let Some(chart) = charts.iter_mut().find(|c| c.id == draft.chart) {
            let words = draft.text.text.clone();
            match (draft.part, &mut chart.plot) {
                (Part::Function(n), Some(plot)) => plot.set(n, words.trim()),
                (Part::End(n), Some(plot)) => {
                    if !plot.set_end(n, &words, chart.size) {
                        wrong = Some(super::curves::BAD_AXIS.to_owned());
                    }
                }
                (part @ (Part::Description | Part::Side(_) | Part::Place(_)), _) => {
                    step = images::step(chart, part);
                    wrong = chart.set_part(part, &words).err();
                }
                _ => {
                    chart.title = Some(words).filter(|words| !words.trim().is_empty());
                    chart.fit();
                }
            }
        }
        self.changed();
        if let Some(step) = step {
            self.history.name = Some(step);
        }
        // What comes next is a step of its own.
        self.record();
        let valid = wrong.is_none();
        if let Some(why) = wrong {
            self.say(why, tx);
            self.said.as_mut().expect("just said").waits = true;
        }
        valid
    }

    /// Changes how the selected text box looks. Whoever is typing in it can go on.
    pub(in crate::canvas) fn restyle_words(&mut self, change: impl Fn(&mut Style), tx: &mut Tx) {
        if self.refuse_locked(self.project().locked_selection(), tx) {
            return;
        }
        let p = self.project_mut();
        let Some(i) = p.words() else { return };
        change(&mut p.charts[i].style);
        p.charts[i].fit();
        self.changed();
        self.go_on_typing(tx);
        tx.instant();
    }

    /// Gives the keyboard back to a text box or note that is being typed, if there is one.
    pub(in crate::canvas) fn go_on_typing(&self, tx: &mut Tx) -> bool {
        let field = match (&self.wording, &self.noting) {
            (Some(draft), _) => draft.part.key(),
            (_, Some(_)) => "note",
            _ => return false,
        };
        tx.focus(field, false);
        true
    }

    /// Types this key into a text box or note although a button has taken the keyboard.
    pub(in crate::canvas) fn type_on(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.noting.is_some()
            && tx
                .focused()
                .is_some_and(|key| ["note-delete", "note-done"].contains(&key))
            && (matches!(ev.key, Key::Tab | Key::Enter)
                || matches!(&ev.key, Key::Text(text) if text == " "))
        {
            return false;
        }
        if !self.go_on_typing(tx) {
            return false;
        }
        let known = match self.wording {
            Some(_) => self.words_key(ev, tx),
            None => self.note_key(ev, tx),
        };
        let words = self.wording.as_mut().map(|draft| &mut draft.text);
        let field = words.or(self.noting.as_mut().map(|draft| &mut draft.text));
        if let Some(field) = field.filter(|_| !known) {
            field.key(ev, None);
        }
        tx.instant();
        true
    }

    pub(in crate::canvas) fn done_typing(&mut self, tx: &mut Tx) {
        let wrong = self
            .wording
            .as_ref()
            .filter(|d| matches!(d.part, Part::Function(_)))
            .and_then(|d| crate::engine::curve::Math::read(d.text.text.trim()).err());
        self.end_text(tx);
        tx.blur();
        if let Some(why) = wrong {
            tx.announce(why, LiveRegion::Polite);
        }
        tx.instant();
    }

    pub(in crate::canvas) fn words_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if let Some(part) = self.wording.as_ref().map(|d| d.part)
            && part != Part::Words
        {
            // As in a cell, Return takes it and Escape doesn't.
            match ev.key {
                Key::Enter => self.done_typing(tx),
                Key::Escape => {
                    self.wording = None;
                    self.done_typing(tx);
                }
                Key::Tab if matches!(part, Part::End(_) | Part::Side(_) | Part::Place(_)) => {
                    let valid = self.end_text(tx);
                    tx.blur();
                    let chart = self.project().chart.map(|i| &self.project().charts[i]);
                    let mut next = part.next(ev.mods.shift).filter(|_| valid);
                    while let Some(hidden) = next
                        && chart.is_some_and(|chart| !chart.has_part(hidden))
                    {
                        next = hidden.next(ev.mods.shift);
                    }
                    match next {
                        Some(next @ Part::End(_)) => self.edit_part(next, tx),
                        Some(next) => self.edit_object_part(next, tx),
                        None => {}
                    }
                    tx.instant();
                }
                Key::Tab if part == Part::Description => {
                    self.end_text(tx);
                    let next = images::beside_description(ev.mods.shift);
                    tx.scroll_into_view(next);
                    tx.focus(next, true);
                    tx.instant();
                }
                _ => return false,
            }
            return true;
        }
        let style = match (&ev.key, ev.mods.alt) {
            _ if ev.mods.shift => None,
            (Key::Command('b'), false) => Some("bold"),
            (Key::Command('i'), false) => Some("italic"),
            (Key::Command('u'), false) => Some("underline"),
            (Key::Command('c'), true) => Some("copy-style"),
            (Key::Command('v'), true) => Some("paste-style"),
            _ => None,
        };
        if let Some(style) = style {
            self.act(style, tx);
            return true;
        }
        let done = match ev.key {
            Key::Escape => true,
            Key::Enter => ev.mods.cmd && !(ev.mods.ctrl || ev.mods.shift || ev.mods.alt),
            _ => false,
        };
        if done {
            self.done_typing(tx);
        }
        done
    }
}

pub(super) fn view(s: &Canvas, t: &Theme, i: usize) -> El {
    let chart = &s.project().charts[i];
    let (project, id) = (s.project().id, chart.id);
    let selected = s.project().chart == Some(i)
        || s.project()
            .mixed
            .contains(&crate::canvas::layers::Layer::Chart(chart.id));
    let draft = s.wording.as_ref();
    let draft = draft.filter(|draft| draft.chart == chart.id && draft.part == Part::Words);
    let (style, [w, mut h]) = (&chart.style, chart.size);
    let ink = style
        .color
        .map_or_else(|| t.text_on(style.fill), |tint| t.ink(tint));
    let mut face = styled_font(style);
    face.line_height = rows::line(style);
    let words = match draft {
        Some(draft) => {
            if chart.shape.is_none() {
                h = h.max(high(&draft.text.text, style, w));
            }
            let field = text_input(&draft.text, face)
                .key("words")
                .label("Text")
                .placeholder(EMPTY, ink.alpha(0.45))
                .color(ink)
                .caret(t.accent, t.accent.alpha(0.25))
                .no_focus_ring()
                .on_edit_opt(|s: &mut Canvas| s.wording.as_mut().map(|draft| &mut draft.text))
                .on_input_key(Canvas::words_key);
            s.spelling_field(field, &draft.text, "words")
        }
        None => {
            let ink = if chart.title.is_some() {
                ink
            } else {
                ink.alpha(0.45)
            };
            let words = chart.title.clone().unwrap_or_else(|| {
                if chart.shape.is_some() {
                    String::new()
                } else {
                    EMPTY.into()
                }
            });
            let all = 0..words.len();
            let lines = [
                (style.underline, DecorationLine::Underline),
                (style.strike, DecorationLine::Strikethrough),
            ];
            let lines = lines.into_iter().filter(|(on, _)| *on);
            text(words)
                .font(face)
                .color(ink)
                .wrap()
                .text_decorations(lines.map(|(_, line)| TextDecoration::new(all.clone(), line)))
                .inert()
        }
    };
    let words = words
        .align_y(if chart.shape.is_some() {
            Align::Center
        } else {
            Align::Start
        })
        .align(match style.align {
            Some(HAlign::Center) => Align::Center,
            Some(HAlign::Right) => Align::End,
            _ => Align::Start,
        });
    let words = if chart.shape.is_some() {
        words.wrap_anywhere()
    } else {
        words
    };
    let words = if chart.shape.is_some()
        && let Some(draft) = draft
    {
        col()
            .key("shape-editor-scroll")
            .scroll(rune::ScrollSpec {
                stick_bottom: false,
            })
            .child(
                words
                    .shrink_by(0.0)
                    .w_full()
                    .h(high(&draft.text.text, style, w).max(h - 2.0 * EDGE)),
            )
    } else {
        words
    };
    let mut words = words
        .absolute(EDGE, EDGE)
        .size(w - 2.0 * EDGE, h - 2.0 * EDGE);
    if chart.shape.is_some() {
        words = words.clip_rounded(0.0);
    }
    let card = el()
        .key(format!("chart-{i}"))
        .role("group")
        .label(chart.shape.map_or_else(
            || chart.title.clone().unwrap_or_else(|| "Empty text".into()),
            |s| {
                format!(
                    "{} {}",
                    s.kind.title(),
                    chart.title.as_deref().unwrap_or_default()
                )
            },
        ))
        .absolute(0.0, 0.0)
        .live_offset(&chart.position)
        .size(w, h)
        .radius(5.0)
        .cursor(Cursor::Grab)
        .on_secondary_press(move |s: &mut Canvas, at, tx| s.chart_menu(project, id, at, tx))
        .on_drag(move |s: &mut Canvas, d, tx| s.drag_chart(i, None, d, tx))
        .children(
            super::super::shapes::paint(chart, t)
                .map(|paint| rune::canvas(paint).w_full().h_full().inert().a11y_hidden()),
        )
        .children((!chart.shape.is_some_and(|s| !s.kind.closed())).then_some(words));
    let mut card = s.reachable(card, At::Chart(i)).a11y_action(
        "menu",
        format!("Menu for {}", chart.object_kind()),
        move |s: &mut Canvas, tx| s.object_menu(project, id, true, tx),
    );
    if let Some(fill) = style.fill.filter(|_| chart.shape.is_none()) {
        card = card.fill(t.fill(fill));
    }
    if selected || draft.is_some() {
        card = card.border(1.5, t.accent);
    } else {
        card = card.hover(t.hover);
    }
    let grips = match chart.shape {
        Some(_) => Grips::Chart,
        None => Grips::Words,
    };
    handles(card, t, i, [w, h], selected, grips, chart.locked)
}

/// What the inspector offers for a text box.
pub(in crate::canvas) fn controls(s: &Canvas, t: &Theme) -> El {
    let style = s.project().charts[s.project().chart.unwrap()].style;
    let action = |key: &'static str, label: &'static str, width: f32, ink| {
        button(t, key, label, ink)
            .w(width)
            .on_press(move |s: &mut Canvas, tx: &mut Tx| s.act(key, tx))
    };
    let act = |key, label, width, on: bool| {
        let ink = if on { t.accent } else { t.text };
        action(key, label, width, ink).checked(on)
    };
    let section = |label: &'static str| {
        text(label)
            .role("heading")
            .font(font(12.0, 550.0))
            .color(t.muted)
    };
    let align = |at| style.align.unwrap_or(HAlign::Left) == at;
    let swatches = |fill: bool| {
        let now = if fill { style.fill } else { style.color };
        let colors: Vec<_> = std::iter::once(None).chain(Tint::ALL.map(Some)).collect();
        let about = if fill { "Fill" } else { "Text Color" };
        let colors = colors.chunks(5);
        col()
            .role("group")
            .label(about)
            .gap(9.0)
            .children(colors.map(|group| {
                row().gap(16.0).children(group.iter().map(|&tint| {
                    let name = tint.map_or_else(|| "default".to_owned(), Tint::name);
                    let kind = if fill { "fill" } else { "text" };
                    ui::tint_button(t, fill, now, tint)
                        .key(format!("words-{kind}-{name}"))
                        .on_press(move |s: &mut Canvas, tx: &mut Tx| {
                            let paint = |style: &mut Style| match fill {
                                true => style.fill = tint,
                                false => style.color = tint,
                            };
                            s.restyle(paint, tx);
                        })
                }))
            }))
    };
    let size = text(style.points().to_string())
        .key("words-size")
        .w(28.0)
        .align(Align::Center)
        .font(font(12.0, 500.0))
        .color(t.text);
    col()
        .w_full()
        .gap(10.0)
        .child(match s.typing_words() {
            true => button(t, "words-done", "Done", t.accent).on_press(Canvas::done_typing),
            false => button(t, "words-edit", "Edit Text", t.accent).on_press(Canvas::edit_text),
        })
        .child(
            row()
                .gap(6.0)
                .child(act("bold", "Bold", 55.0, style.bold))
                .child(act("italic", "Italic", 55.0, style.italic))
                .child(act("underline", "Underline", 74.0, style.underline)),
        )
        .child(
            row()
                .gap(6.0)
                .child(act("left", "Left", 59.0, align(HAlign::Left)))
                .child(act("center", "Center", 66.0, align(HAlign::Center)))
                .child(act("right", "Right", 59.0, align(HAlign::Right))),
        )
        .child(
            row()
                .items_center()
                .gap(6.0)
                .child(section("Text Size").grow(1.0))
                .child(action("smaller", "−", 34.0, t.text).label("Smaller"))
                .child(size)
                .child(action("bigger", "+", 34.0, t.text).label("Bigger")),
        )
        .child(section("Text Color"))
        .child(swatches(false))
        .child(section("Fill"))
        .child(swatches(true))
        .child(el().w_full().h(1.0).my(6.0).fill(t.edge))
        .child(
            if s.project().charts[s.project().chart.unwrap()]
                .shape
                .is_some()
            {
                button(t, "words-delete", "Clear Text", t.danger).on_press(Canvas::clear_shape_text)
            } else {
                button(t, "words-delete", "Remove Text", t.danger).on_press(Canvas::remove_chart)
            },
        )
}
