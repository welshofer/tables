//! Function plots use chart placement, selection, saving and undo.

use super::{Canvas, Chart, ChartKind, button, message, picker, swatch, words::Draft};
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

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::canvas) struct Curves {
    pub(in crate::canvas) functions: Vec<Function>,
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

    /// The same without what can't be right. A file is no reason to lose all canvases.
    pub(in crate::canvas) fn sound(mut self) -> Self {
        self.functions.truncate(MOST);
        if self.functions.is_empty() {
            self.functions.push(Function::default());
        }
        self
    }
}

impl Chart {
    fn curves(position: [f32; 2]) -> Self {
        let mut chart = Self::new(0, Rect::cell(Pos::new(0, 0)), position);
        chart.unlink();
        (chart.kind, chart.size) = (ChartKind::Function, SIZE);
        let text = "sin(x)".into();
        chart.plot = Some(Curves {
            functions: vec![Function { text }],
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
        let edited = self.wording.as_ref().and_then(|d| d.function);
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
        let p = self.project();
        let (Some(i), Some(plot)) = (p.chart, p.curves()) else {
            return;
        };
        let chart = p.charts[i].id;
        let function = plot.functions.get(n).cloned().unwrap_or_default();
        let mut text = TextEdit::new(function.text);
        text.set_selection(0, text.text.len());
        self.wording = Some(Draft {
            chart,
            function: Some(n),
            text,
        });
        self.inspector = true;
        tx.scroll_into_view("function");
        tx.focus("function", false);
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
        if let Some((n, text)) = draft.and_then(|d| Some((d.function?, &d.text.text))) {
            if n < MOST {
                plot.functions
                    .resize(plot.functions.len().max(n + 1), Function::default());
                plot.functions[n].text.clone_from(text);
            }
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
    let columns = (right - left).round().clamp(200.0, 700.0) as usize;
    let aspect = f64::from((bottom - top) / (right - left));
    let y = heights(&known, X, columns, aspect);
    let across = |x: f64| left + ((x - X[0]) / (X[1] - X[0])) as f32 * (right - left);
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
    for x in ticks(X, (right - left) / 64.0) {
        let at = across(x);
        let line = el().absolute(at, top).size(1.0, bottom - top);
        card = card.child(line.fill(ink(x)));
        let (label, wide) = label(x, 6);
        let below = match axis_y + 18.0 > bottom {
            true => axis_y - 17.0,
            false => axis_y + 3.0,
        };
        // Zero is where the axes meet, and the number of the other axis is enough.
        if x != 0.0 && at - wide / 2.0 > left && at + wide / 2.0 < right {
            let rect = [at - wide / 2.0, below, wide, 14.0];
            let key = format!("chart-{i}-x-tick-{}", value::general(x, 6));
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
        for piece in pieces(math, X, columns, y, unseen) {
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

pub(super) fn controls(s: &Canvas, t: &Theme) -> El {
    let plot = s.project().chart.and_then(|chart| s.curves_now(chart));
    let Some(plot) = plot else { return col() };
    let id = s.project().charts[s.project().chart.unwrap()].id;
    let count = plot.functions.len();
    let fields = plot.functions.iter().enumerate().map(|(n, function)| {
        let draft = s
            .wording
            .as_ref()
            .filter(|d| d.function == Some(n) && d.chart == id);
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
        .child(picker::edit_title(t))
        .child(button(t, "plot-delete", "Remove Plot", t.danger).on_press(Canvas::remove_chart))
}
