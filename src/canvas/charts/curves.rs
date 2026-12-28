//! Function plots use chart placement, selection, saving and undo.

use super::{
    Canvas, Chart, ChartKind, button, message, picker, swatch,
    words::{Draft, Part},
};
use crate::canvas::Project;
use crate::canvas::rules::remove;
use crate::engine::curve::Math;
use crate::engine::trace::{heights, pieces};
use crate::engine::{Pos, Rect, value};
use crate::theme::{Theme, font};
use rune::{
    Align, Cursor, El, LineCap, Shape, TextEdit, Tx, canvas, col, el, row, text, text_input,
};
use serde::{Deserialize, Serialize};

const SIZE: [f32; 2] = [424.0, 340.0];
const MOST: usize = 6;
const X: [f64; 2] = [-10.0, 10.0];
const LARGEST: f64 = 1e100;
pub(super) const BAD_AXIS: &str =
    "Type a number for the axis, such as 5 or 2pi, between -1e100 and 1e100.";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::canvas) struct Curves {
    pub(in crate::canvas) functions: Vec<Function>,
    #[serde(deserialize_with = "read_x")]
    pub(in crate::canvas) x: [f64; 2],
    #[serde(deserialize_with = "read_ends")]
    pub(in crate::canvas) y: [Option<f64>; 2],
}

fn read_ends<'de, D: serde::Deserializer<'de>>(d: D) -> Result<[Option<f64>; 2], D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    let Some(ends) = value.as_array().filter(|ends| ends.len() == 2) else {
        return Ok([None; 2]);
    };
    Ok([ends[0].as_f64(), ends[1].as_f64()].map(|n| n.filter(|n| n.is_finite())))
}

fn read_x<'de, D: serde::Deserializer<'de>>(d: D) -> Result<[f64; 2], D::Error> {
    read_ends(d).map(|ends| std::array::from_fn(|i| ends[i].unwrap_or(X[i])))
}

impl Default for Curves {
    fn default() -> Self {
        Self {
            functions: vec![],
            x: X,
            y: [None; 2],
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::canvas) struct Function {
    /// As it was typed, also if there is something wrong with it.
    pub(in crate::canvas) text: String,
}

fn ticks([from, to]: [f64; 2], count: f32) -> Vec<f64> {
    let rough = (to - from) / f64::from(count.max(1.0));
    let ten = rough.log10().floor();
    let ten = 10f64.powf(ten);
    let steps = [1.0, 2.0, 5.0, 10.0].map(|n| n * ten);
    let step = steps.into_iter().find(|step| *step >= rough);
    let Some(step) = step.filter(|step| step.is_normal()) else {
        return vec![];
    };
    let (first, last) = ((from / step).ceil(), (to / step).floor());
    let count = (last - first).clamp(0.0, 100.0) as u32;
    (0..=count).map(|n| (first + f64::from(n)) * step).collect()
}

fn digits(ticks: &[f64]) -> usize {
    let [first, second, ..] = ticks else {
        return 6;
    };
    let largest = first.abs().max(ticks[ticks.len() - 1].abs());
    let digits = (largest / (second - first)).log10().ceil() + 1.0;
    digits.clamp(6.0, 15.0) as usize
}

fn clip(a: [f64; 2], b: [f64; 2], [low, high]: [f64; 2]) -> Option<[[f64; 2]; 2]> {
    if a[1].max(b[1]) < low || a[1].min(b[1]) > high {
        return None;
    }
    let inside = |from: [f64; 2], to: [f64; 2]| {
        let y = from[1].clamp(low, high);
        match y == from[1] {
            true => from,
            false => [
                from[0] + (y - from[1]) / (to[1] - from[1]) * (to[0] - from[0]),
                y,
            ],
        }
    };
    Some([inside(a, b), inside(b, a)])
}

impl Curves {
    pub(in crate::canvas) fn title(&self) -> String {
        if self.functions.len() > 1 {
            return "Functions".into();
        }
        let text = self.functions.first().map_or("", |f| f.text.as_str());
        match text.contains('=') {
            true => text.into(),
            false => format!("y = {text}").trim_end().to_owned(),
        }
    }

    pub(super) fn set(&mut self, n: usize, text: &str) {
        let text = text.trim();
        let count = self.functions.len();
        match self.functions.get_mut(n) {
            Some(_) if text.is_empty() && count > 1 => {
                self.functions.remove(n);
            }
            Some(function) => function.text = text.into(),
            None if n == count && n < MOST && !text.is_empty() => {
                self.functions.push(Function { text: text.into() });
            }
            _ => {}
        }
    }

    fn end(&self, n: usize) -> Option<f64> {
        [Some(self.x[0]), Some(self.x[1]), self.y[0], self.y[1]][n]
    }
    pub(super) fn set_end(&mut self, n: usize, text: &str, size: [f32; 2]) -> bool {
        let number = Math::number(text).filter(|n| n.abs() <= LARGEST);
        if number.is_none() && !text.trim().is_empty() {
            return false;
        }
        let [low, high] = if n < 2 {
            self.x
        } else {
            let known: Vec<_> = self
                .functions
                .iter()
                .filter_map(|f| Math::read(&f.text).ok())
                .collect();
            self.heights(&known, size)
        };
        self.put_end(n, number);
        let other = n ^ 1;
        if let Some((this, that)) = self.end(n).zip(self.end(other)) {
            let up = if n < other { 1.0 } else { -1.0 };
            let least = 1e-9 * this.abs().max(that.abs());
            if (that - this) * up <= least {
                let moved = this + up * (high - low).max(least);
                self.put_end(other, Some(moved.clamp(-2.0 * LARGEST, 2.0 * LARGEST)));
            }
        }
        true
    }

    fn put_end(&mut self, n: usize, number: Option<f64>) {
        if n < 2 {
            self.x[n] = number.unwrap_or(X[n]);
        } else {
            self.y[n - 2] = number;
        }
    }

    fn scale(&self, [w, h]: [f32; 2]) -> (usize, f64) {
        let top = if self.functions.len() > 1 { 66.0 } else { 44.0 };
        (
            (w - 28.0).round().clamp(200.0, 700.0) as usize,
            f64::from((h - 14.0 - top) / (w - 28.0)),
        )
    }

    fn heights(&self, known: &[Math], size: [f32; 2]) -> [f64; 2] {
        let (columns, aspect) = self.scale(size);
        let [low, high] = heights(known, self.x, columns, aspect);
        match self.y {
            [None, None] => [low, high],
            [Some(from), None] if high > from => [from, high],
            [Some(from), None] => [from, from + (high - low).max(1e-9 * from.abs())],
            [None, Some(to)] if low < to => [low, to],
            [None, Some(to)] => [to - (high - low).max(1e-9 * to.abs()), to],
            [Some(from), Some(to)] => [from, to],
        }
    }

    /// The same without what can't be right. A file is no reason to lose all canvases.
    pub(in crate::canvas) fn sound(mut self) -> Self {
        let fits = |[from, to]: [f64; 2]| {
            let largest = from.abs().max(to.abs());
            largest <= 2.0 * LARGEST && to - from > 1e-12 * largest
        };
        if !fits(self.x) {
            self.x = X;
        }
        self.y = self
            .y
            .map(|n| n.filter(|n| n.is_finite() && n.abs() <= 2.0 * LARGEST));
        if let [Some(from), Some(to)] = self.y
            && !fits([from, to])
        {
            self.y = [None; 2];
        }
        self.functions.truncate(MOST);
        if self.functions.is_empty() {
            self.functions.push(Function::default());
        }
        self
    }
}

impl Chart {
    pub(in crate::canvas) fn curves(position: [f32; 2]) -> Self {
        let mut chart = Self::new(0, Rect::cell(Pos::new(0, 0)), position);
        chart.unlink();
        (chart.kind, chart.size) = (ChartKind::Function, SIZE);
        let text = "sin(x)".into();
        chart.plot = Some(Curves {
            functions: vec![Function { text }],
            ..Curves::default()
        });
        chart
    }
}

impl Project {
    pub(in crate::canvas) fn curves(&self) -> Option<&Curves> {
        self.charts[self.chart?].plot.as_ref()
    }
}

impl Canvas {
    pub(in crate::canvas) fn add_plot(&mut self, tx: &mut Tx) {
        self.end_rename(true);
        self.finish(true, tx);
        self.chart_data = None;
        let mut viewport = self.world_viewport();
        if !self.inspector {
            viewport[0] -= crate::canvas::inspector::WIDTH / self.project().zoom;
        }
        let p = self.project_mut();
        let plot = Chart::curves([0.0; 2]);
        p.selected.clear();
        p.far = None;
        p.chart = Some(p.place_chart(plot, viewport));
        self.edit_function(0, tx);
    }

    fn count_functions(&self) -> usize {
        self.project()
            .curves()
            .map_or(0, |plot| plot.functions.len())
    }

    pub(super) fn edit_plot(&mut self, tx: &mut Tx) {
        if self.pressing
            || self.panning
            || !self.drag_origins.is_empty()
            || self.refuse_locked(self.project().locked_selection(), tx)
        {
            return;
        }
        let shown = self
            .project()
            .chart
            .and_then(|i| self.curves_now(i))
            .map_or(0, |plot| plot.functions.len());
        if shown == 1 {
            self.edit_function(0, tx);
        } else {
            // Without a chosen curve, never select an expression for replacement.
            self.finish(true, tx);
            self.inspector = true;
            tx.focus("inspector-content", true);
            tx.instant();
        }
    }

    fn settle_function(&mut self, n: usize, tx: &mut Tx) -> Option<usize> {
        // An empty draft can remove an earlier row before this action runs.
        let before = self.count_functions();
        let edited = self.wording.as_ref().and_then(|d| match d.part {
            Part::Function(n) => Some(n),
            _ => None,
        });
        self.finish(true, tx);
        let count = self.count_functions();
        let gone = edited.filter(|_| count < before);
        match gone {
            Some(gone) if gone == n => None,
            Some(gone) if gone < n => Some(n - 1),
            _ => Some(n).filter(|n| *n < count),
        }
    }

    pub(super) fn edit_function(&mut self, n: usize, tx: &mut Tx) {
        if self.pressing
            || self.panning
            || !self.drag_origins.is_empty()
            || self.refuse_locked(self.project().locked_selection(), tx)
        {
            return;
        }
        self.end_rename(true);
        let n = self
            .settle_function(n, tx)
            .unwrap_or_else(|| self.count_functions());
        if n >= MOST {
            return;
        }
        self.edit_part(Part::Function(n), tx);
    }

    pub(super) fn edit_part(&mut self, part: Part, tx: &mut Tx) {
        if self.pressing
            || self.panning
            || !self.drag_origins.is_empty()
            || self.refuse_locked(self.project().locked_selection(), tx)
        {
            return;
        }
        self.end_rename(true);
        self.finish(true, tx);
        let p = self.project();
        let (Some(i), Some(plot)) = (p.chart, p.curves()) else {
            return;
        };
        let chart = p.charts[i].id;
        let value = match part {
            Part::Function(n) => plot.functions.get(n).map(|f| f.text.clone()),
            Part::End(n) => plot.end(n).map(|n| n.to_string()),
            Part::Words => None,
        };
        let mut text = TextEdit::new(value.unwrap_or_default());
        text.set_selection(0, text.text.len());
        self.wording = Some(Draft { chart, part, text });
        self.inspector = true;
        tx.scroll_into_view(part.key());
        tx.focus(part.key(), false);
        tx.instant();
    }

    fn reset_axes(&mut self, tx: &mut Tx) {
        if self.pressing
            || self.panning
            || !self.drag_origins.is_empty()
            || self.refuse_locked(self.project().locked_selection(), tx)
        {
            return;
        }
        self.finish(true, tx);
        let p = self.project_mut();
        if let Some(plot) = p.chart.and_then(|i| p.charts[i].plot.as_mut()) {
            (plot.x, plot.y) = (X, [None; 2]);
        }
        self.changed();
        tx.instant();
    }

    fn add_function(&mut self, tx: &mut Tx) {
        if self.pressing
            || self.panning
            || !self.drag_origins.is_empty()
            || self.refuse_locked(self.project().locked_selection(), tx)
        {
            return;
        }
        self.finish(true, tx);
        self.edit_function(self.count_functions(), tx);
    }

    fn remove_function(&mut self, n: usize, tx: &mut Tx) {
        if self.pressing
            || self.panning
            || !self.drag_origins.is_empty()
            || self.refuse_locked(self.project().locked_selection(), tx)
        {
            return;
        }
        let n = self.settle_function(n, tx);
        let p = self.project_mut();
        if let (Some(n), Some(plot)) = (n, p.chart.and_then(|i| p.charts[i].plot.as_mut())) {
            plot.set(n, "");
        }
        self.changed();
        tx.instant();
    }
}

impl Canvas {
    /// The functions of a plot, with the one that is being typed as it is by now.
    pub(in crate::canvas) fn curves_now(&self, i: usize) -> Option<Curves> {
        let chart = &self.project().charts[i];
        let mut plot = chart.plot.clone()?;
        let draft = self.wording.as_ref().filter(|d| d.chart == chart.id);
        match draft.map(|d| (d.part, &d.text.text)) {
            Some((Part::Function(n), text)) if n < MOST => {
                plot.functions
                    .resize(plot.functions.len().max(n + 1), Function::default());
                plot.functions[n].text.clone_from(text);
            }
            Some((Part::End(n), text)) => {
                _ = plot.set_end(n, text, chart.size);
            }
            _ => {}
        }
        Some(plot)
    }
}

pub(super) fn draw(mut card: El, t: &Theme, [w, h]: [f32; 2], plot: &Curves, i: usize) -> El {
    let read: Vec<_> = plot.functions.iter().map(|f| Math::read(&f.text)).collect();
    let known: Vec<_> = read
        .iter()
        .filter_map(|m| m.as_ref().ok().cloned())
        .collect();
    if known.is_empty() {
        return message(
            card,
            t,
            [w, h],
            &read.into_iter().find_map(Result::err).unwrap_or_default(),
        );
    }
    let mut top = 44.0;
    if plot.functions.len() > 1 {
        let names = plot.functions.iter().enumerate().map(|(n, f)| {
            row()
                .gap(6.0)
                .items_center()
                .grow(1.0)
                .min_w(0.0)
                .label(f.text.clone())
                .help(f.text.clone())
                .child(swatch(t.reference(n)))
                .child(
                    text(f.text.clone())
                        .font(font(12.0, 500.0))
                        .color(t.text)
                        .truncate_fade(),
                )
        });
        card = card.child(
            row()
                .absolute(16.0, 40.0)
                .size(w - 32.0, 17.0)
                .gap(14.0)
                .children(names),
        );
        top = 66.0;
    }
    let [left, right, bottom] = [14.0, w - 14.0, h - 14.0];
    let (columns, _) = plot.scale([w, h]);
    let (x, y) = (plot.x, plot.heights(&known, [w, h]));
    let across = |n: f64| left + ((n - x[0]) / (x[1] - x[0])) as f32 * (right - left);
    let up = |n: f64| bottom - ((n - y[0]) / (y[1] - y[0])) as f32 * (bottom - top);
    // The axes stay at the edge when zero is beyond it, so that their numbers can be read.
    let (axis_x, axis_y) = (across(0.0).clamp(left, right), up(0.0).clamp(top, bottom));
    let label = |n: f64, digits: usize| {
        let number = value::general(n, digits);
        let wide = number.chars().count() as f32 * 6.6 + 4.0;
        let label = text(number).font(font(11.0, 450.0)).color(t.muted);
        let label = label.align(Align::Center).align_y(Align::Center);
        (label.fill(t.bg.alpha(0.8)).radius(3.0), wide)
    };
    let ink = |n: f64| if n == 0.0 { t.faint } else { t.line };
    let mut numbers = vec![];
    let xticks = ticks(x, (right - left) / 64.0);
    let precise = digits(&xticks);
    for n in xticks {
        let at = across(n);
        let line = el().absolute(at, top).size(1.0, bottom - top);
        card = card.child(line.fill(ink(n)));
        let (label, wide) = label(n, precise);
        let below = match axis_y + 18.0 > bottom {
            true => axis_y - 17.0,
            false => axis_y + 3.0,
        };
        // Zero is where the axes meet, and the number of the other axis is enough.
        let zero = n == 0.0 && (y[0]..=y[1]).contains(&0.0);
        if !zero && at - wide / 2.0 > left && at + wide / 2.0 < right {
            let rect = [at - wide / 2.0, below, wide, 14.0];
            let key = format!("chart-{i}-x-tick-{}", value::general(n, precise));
            numbers.push((
                label.key(key).absolute(rect[0], rect[1]).size(wide, 14.0),
                rect,
            ));
        }
    }
    let ticks = ticks(y, (bottom - top) / 40.0);
    let digits = digits(&ticks);
    for n in ticks {
        let at = up(n);
        let line = el().absolute(left, at).size(right - left, 1.0);
        card = card.child(line.fill(ink(n)));
        let (label, wide) = label(n, digits);
        let x = match axis_x - wide - 5.0 > left {
            true => axis_x - wide - 3.0,
            false => axis_x + 4.0,
        };
        if at - 7.0 > top && at + 7.0 < bottom {
            let rect = [x, at - 7.0, wide, 14.0];
            let key = format!("chart-{i}-y-tick-{}", value::general(n, digits));
            numbers.push((
                label.key(key).absolute(rect[0], rect[1]).size(wide, 14.0),
                rect,
            ));
        }
    }

    let unseen = (y[1] - y[0]) / f64::from(bottom - top) / 2.0;
    let mut lines = Shape::new();
    let mut segments = Vec::new();
    for (n, math) in read.iter().enumerate() {
        let Ok(math) = math else { continue };
        for piece in pieces(math, x, columns, y, unseen) {
            if let [[x, value]] = piece[..]
                && (y[0]..=y[1]).contains(&value)
            {
                let dot = [across(x) - 2.5, up(value) - 2.5, 5.0, 5.0];
                segments.push([[across(x), up(value)]; 2]);
                lines = lines.rounded_rect(dot, 2.5, t.reference(n));
            }
            for pair in piece.windows(2) {
                if let Some([a, b]) = clip(pair[0], pair[1], y) {
                    let [a, b] = [a, b].map(|[x, n]| [across(x), up(n)]);
                    segments.push([a, b]);
                    lines = lines.segment(a, b, 2.25, LineCap::Round, t.reference(n));
                }
            }
        }
    }
    // Labels cannot erase a curve or sit directly under its stroke.
    let numbers = numbers.into_iter().filter_map(|(label, r)| {
        let crossed = segments.iter().any(|[a, b]| {
            (0..2).all(|axis| {
                a[axis].min(b[axis]) <= r[axis] + r[axis + 2] + 2.0
                    && a[axis].max(b[axis]) >= r[axis] - 2.0
            })
        });
        (!crossed).then_some(label)
    });
    let lines = canvas(lines)
        .key(format!("chart-{i}-curves"))
        .absolute(0.0, 0.0)
        .size(w, h);
    card.children(numbers).child(lines.inert().a11y_hidden())
}

fn end_field(s: &Canvas, t: &Theme, n: usize, name: &str, about: String, shown: String) -> El {
    let id = s.project().charts[s.project().chart.unwrap()].id;
    let part = Part::End(n);
    let face = font(13.0, 450.0);
    let field = match s
        .wording
        .as_ref()
        .filter(|d| d.part == part && d.chart == id)
    {
        Some(draft) => text_input(&draft.text, face)
            .key(part.key())
            .label(name)
            .placeholder("Auto", t.muted)
            .single_line()
            .align_y(Align::Center)
            .color(t.text)
            .on_edit_opt(|s: &mut Canvas| s.wording.as_mut().map(|d| &mut d.text))
            .on_input_key(Canvas::words_key),
        None => {
            let (shown, ink) = if shown.is_empty() {
                ("Auto".into(), t.muted)
            } else {
                (shown, t.text)
            };
            row()
                .role("button")
                .label(about)
                .focusable(true)
                .cursor(Cursor::Text)
                .items_center()
                .child(text(shown).font(face).color(ink).truncate())
                .on_press(move |s: &mut Canvas, tx: &mut Tx| s.edit_part(part, tx))
        }
    };
    field
        .grow(1.0)
        .min_w(0.0)
        .h(28.0)
        .px(8.0)
        .radius(6.0)
        .fill(t.field)
}

fn axes(s: &Canvas, t: &Theme, plot: &Curves) -> El {
    let small = |words: &'static str| text(words).font(font(12.0, 450.0)).color(t.muted);
    let end = |n: usize, name: &str| {
        let shown = plot.end(n).map(|n| value::general(n, 6));
        let about = format!("{name} {}", shown.as_deref().unwrap_or("automatic"));
        let field = end_field(s, t, n, name, about, shown.unwrap_or_default());
        if s.wording.as_ref().is_some_and(|d| d.part == Part::End(n)) {
            field
        } else {
            field.key(format!("plot-end-{n}"))
        }
    };
    let axis = |name: &'static str, from: El, to: El| {
        row()
            .w_full()
            .gap(8.0)
            .items_center()
            .child(small(name).w(10.0))
            .child(from)
            .child(small("to"))
            .child(to)
    };
    let reset = (plot.x != X || plot.y != [None; 2])
        .then(|| button(t, "plot-axes-reset", "Reset Axes", t.text).on_press(Canvas::reset_axes));
    col()
        .w_full()
        .gap(10.0)
        .child(text("Axes").font(font(12.0, 550.0)).color(t.muted))
        .child(axis(
            "x",
            end(0, "x axis begins at"),
            end(1, "x axis ends at"),
        ))
        .child(axis(
            "y",
            end(2, "y axis begins at"),
            end(3, "y axis ends at"),
        ))
        .children(reset)
}

pub(super) fn controls(s: &Canvas, t: &Theme) -> El {
    let plot = s.project().chart.and_then(|chart| s.curves_now(chart));
    let Some(plot) = plot else { return col() };
    let id = s.project().charts[s.project().chart.unwrap()].id;
    let count = plot.functions.len();
    let fields = plot.functions.iter().enumerate().map(|(n, function)| {
        let draft = s
            .wording
            .as_ref()
            .filter(|d| d.part == Part::Function(n) && d.chart == id);
        let shown = function.text.as_str();
        let wrong = Math::read(shown).err();
        let name = if count == 1 {
            "Function".into()
        } else {
            format!("Function {}", n + 1)
        };
        let about = wrong.iter().fold(format!("{name}: {shown}"), |about, why| {
            format!("{about}. {why}")
        });
        let face = font(13.0, 450.0);
        let field = match draft {
            Some(draft) => text_input(&draft.text, face)
                .key("function")
                .label(name)
                .placeholder("sin(x)", t.muted)
                .single_line()
                .align_y(Align::Center)
                .color(t.text)
                .on_edit_opt(|s: &mut Canvas| s.wording.as_mut().map(|d| &mut d.text))
                .on_input_key(Canvas::words_key),
            None => row()
                .key(format!("function-{n}"))
                .role("button")
                .label(about)
                .help("Change this function")
                .focusable(true)
                .cursor(Cursor::Text)
                .items_center()
                .child(text(shown.to_owned()).font(face).color(t.text).truncate())
                .on_press(move |s: &mut Canvas, tx: &mut Tx| s.edit_function(n, tx)),
        };
        let field = field
            .grow(1.0)
            .min_w(0.0)
            .h(28.0)
            .px(8.0)
            .radius(6.0)
            .fill(t.field);
        let line = row()
            .w_full()
            .gap(8.0)
            .items_center()
            .child(swatch(t.reference(n)))
            .child(field);
        let line = line.children((count > 1).then(|| {
            remove(t, format!("function-remove-{n}"), shown, t.muted)
                .on_press(move |s: &mut Canvas, tx: &mut Tx| s.remove_function(n, tx))
        }));
        let ink = if draft.is_some() { t.muted } else { t.danger };
        let hint = wrong.map(|why| text(why).font(font(11.5, 400.0)).color(ink).w_full().wrap());
        col()
            .key(format!("function-row-{n}"))
            .w_full()
            .gap(4.0)
            .child(line)
            .children(hint)
    });
    let add = (count < MOST).then(|| {
        button(t, "function-add", "Add Function", t.accent).on_press(Canvas::add_function)
    });
    col()
        .w_full()
        .gap(10.0)
        .children(fields)
        .children(add)
        .child(el().w_full().h(1.0).my(6.0).fill(t.edge))
        .child(axes(s, t, &plot))
        .child(el().w_full().h(1.0).my(6.0).fill(t.edge))
        .child(picker::edit_title(t))
        .child(button(t, "plot-delete", "Remove Plot", t.danger).on_press(Canvas::remove_chart))
}
