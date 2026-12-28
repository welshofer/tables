//! Function plots use chart placement, selection, saving and undo.

use super::{Canvas, Chart, ChartKind, button, message, picker, words::Draft};
use crate::canvas::Project;
use crate::engine::curve::Math;
use crate::engine::trace::{heights, pieces};
use crate::engine::{Pos, Rect, value};
use crate::theme::{Theme, font};
use rune::{
    Align, Cursor, El, LineCap, Shape, TextEdit, Tx, canvas, col, el, row, text, text_input,
};
use serde::{Deserialize, Serialize};

const SIZE: [f32; 2] = [424.0, 340.0];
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
        let text = self.functions.first().map_or("", |f| f.text.as_str());
        match text.contains('=') {
            true => text.into(),
            false => format!("y = {text}"),
        }
    }

    pub(super) fn set(&mut self, n: usize, text: &str) {
        if let Some(function) = self.functions.get_mut(n) {
            function.text = text.into();
        }
    }

    /// The same without what can't be right. A file is no reason to lose all canvases.
    pub(in crate::canvas) fn sound(mut self) -> Self {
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

    pub(super) fn edit_function(&mut self, n: usize, tx: &mut Tx) {
        if self.refuse_locked(self.project().locked_selection(), tx) {
            return;
        }
        self.end_rename(true);
        self.finish(true, tx);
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
}

impl Canvas {
    /// The functions of a plot, with the one that is being typed as it is by now.
    pub(in crate::canvas) fn curves_now(&self, i: usize) -> Option<Curves> {
        let chart = &self.project().charts[i];
        let mut plot = chart.plot.clone()?;
        let draft = self.wording.as_ref().filter(|d| d.chart == chart.id);
        if let Some((n, text)) = draft.and_then(|d| Some((d.function?, &d.text.text))) {
            plot.set(n, text);
        }
        Some(plot)
    }
}

pub(super) fn draw(mut card: El, t: &Theme, [w, h]: [f32; 2], plot: &Curves) -> El {
    let shown = plot.functions.first().map_or("", |f| f.text.as_str());
    let math = match Math::read(shown) {
        Ok(math) => math,
        Err(why) => return message(card, t, [w, h], &why),
    };
    let [left, right, top, bottom] = [14.0, w - 14.0, 44.0, h - 14.0];
    let columns = (right - left).round().clamp(200.0, 700.0) as usize;
    let aspect = f64::from((bottom - top) / (right - left));
    let y = heights(std::slice::from_ref(&math), X, columns, aspect);
    let across = |x: f64| left + ((x - X[0]) / (X[1] - X[0])) as f32 * (right - left);
    let up = |n: f64| bottom - ((n - y[0]) / (y[1] - y[0])) as f32 * (bottom - top);
    // The axes stay at the edge when zero is beyond it, so that their numbers can be read.
    let (axis_x, axis_y) = (across(0.0).clamp(left, right), up(0.0).clamp(top, bottom));
    // A curve can pass behind a number without making it hard to read.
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
            numbers.push(label.absolute(at - wide / 2.0, below).size(wide, 14.0));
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
            numbers.push(label.absolute(x, at - 7.0).size(wide, 14.0));
        }
    }

    let unseen = (y[1] - y[0]) / f64::from(bottom - top) / 2.0;
    let mut lines = Shape::new();
    for piece in pieces(&math, X, columns, y, unseen) {
        if let [[x, n]] = piece[..]
            && (y[0]..=y[1]).contains(&n)
        {
            let dot = [across(x) - 2.5, up(n) - 2.5, 5.0, 5.0];
            lines = lines.rounded_rect(dot, 2.5, t.reference(0));
        }
        for pair in piece.windows(2) {
            if let Some([a, b]) = clip(pair[0], pair[1], y) {
                let [a, b] = [a, b].map(|[x, n]| [across(x), up(n)]);
                lines = lines.segment(a, b, 2.25, LineCap::Round, t.reference(0));
            }
        }
    }
    let lines = canvas(lines).absolute(0.0, 0.0).size(w, h);
    card.child(lines.inert().a11y_hidden()).children(numbers)
}

pub(super) fn controls(s: &Canvas, t: &Theme) -> El {
    let plot = s.project().chart.and_then(|chart| s.curves_now(chart));
    let Some(plot) = plot else { return col() };
    let draft = s.wording.as_ref().filter(|d| d.function == Some(0));
    let shown = plot.functions[0].text.as_str();
    let wrong = Math::read(shown).err();
    let about = wrong
        .iter()
        .fold(format!("Function: {shown}"), |about, why| {
            format!("{about}. {why}")
        });
    let face = font(13.0, 450.0);
    let field = match draft {
        Some(draft) => text_input(&draft.text, face)
            .key("function")
            .label("Function")
            .placeholder("sin(x)", t.muted)
            .single_line()
            .align_y(Align::Center)
            .color(t.text)
            .on_edit_opt(|s: &mut Canvas| s.wording.as_mut().map(|d| &mut d.text))
            .on_input_key(Canvas::words_key),
        None => row()
            .key("function-0")
            .role("button")
            .label(about)
            .help("Change this function")
            .focusable(true)
            .cursor(Cursor::Text)
            .items_center()
            .child(text(shown.to_owned()).font(face).color(t.text).truncate())
            .on_press(|s: &mut Canvas, tx: &mut Tx| s.edit_function(0, tx)),
    };
    let ink = if draft.is_some() { t.muted } else { t.danger };
    let hint = wrong.map(|why| text(why).font(font(11.5, 400.0)).color(ink).w_full().wrap());
    col()
        .w_full()
        .gap(10.0)
        .child(field.w_full().h(28.0).px(8.0).radius(6.0).fill(t.field))
        .children(hint)
        .child(el().w_full().h(1.0).my(6.0).fill(t.edge))
        .child(picker::edit_title(t))
        .child(button(t, "plot-delete", "Remove Plot", t.danger).on_press(Canvas::remove_chart))
}
