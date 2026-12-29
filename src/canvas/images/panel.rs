//! What the inspector offers for an image, and how large any object is and where.

use super::{LEAST, fitting, original, scaled};
use crate::canvas::Canvas;
use crate::canvas::charts::ChartKind;
use crate::canvas::charts::words::{Draft, Part};
use crate::canvas::charts::{Chart, MAX_SIZE, button};
use crate::theme::{Theme, font};
use crate::ui;
use rune::{Align, Cursor, El, TextEdit, Tx, col, el, row, text, text_input};
use rune_kit::{Checkbox, ControlSize, Slider};

const FARTHEST: f32 = 1_000_000.0;

const BAD_PLACE: &str = "Enter a position from 0 to 1,000,000 points.";

/// The key of a field while someone types in it, and while it is only shown.
pub(in crate::canvas) fn field_keys(part: Part) -> Option<(&'static str, &'static str)> {
    Some(match part {
        Part::Description => ("image-description-field", "image-description"),
        Part::Side(0) => ("object-width-field", "object-width"),
        Part::Side(_) => ("object-height-field", "object-height"),
        Part::Place(0) => ("object-x-field", "object-x"),
        Part::Place(_) => ("object-y-field", "object-y"),
        _ => return None,
    })
}

/// Where Tab or Shift-Tab goes from the description, which takes up several lines.
pub(in crate::canvas) fn beside_description(back: bool) -> &'static str {
    if back {
        "image-opacity"
    } else {
        "image-delete"
    }
}

/// What Undo calls a change to one of them.
pub(in crate::canvas) fn step(chart: &Chart, part: Part) -> Option<String> {
    match part {
        Part::Description => Some("Edit Description".into()),
        Part::Side(_) => Some(format!("Resize {}", chart.object_kind())),
        Part::Place(_) => Some(format!("Move {}", chart.object_kind())),
        _ => None,
    }
}

/// As many digits as anyone could see.
fn points(value: f32) -> String {
    ((f64::from(value) * 100.0).round() / 100.0).to_string()
}

fn typed(text: &str, within: std::ops::RangeInclusive<f32>) -> Option<f32> {
    let text = text.trim().trim_end_matches("pt").trim_end();
    let value = text.parse().ok()?;
    within.contains(&value).then_some(value)
}

impl Chart {
    fn part(&self, part: Part) -> String {
        match (part, &self.image) {
            (Part::Description, Some(image)) => image.description.clone(),
            (Part::Side(axis), _) => points(self.size[axis]),
            (Part::Place(axis), _) => points(self.position.get()[axis]),
            _ => String::new(),
        }
    }

    /// A text box is as high as its lines need.
    pub(in crate::canvas) fn has_part(&self, part: Part) -> bool {
        part != Part::Side(1) || self.kind != ChartKind::Text || self.shape.is_some()
    }

    /// Keeps what was typed in one of the fields of an object, or says what belongs there.
    pub(in crate::canvas) fn set_part(&mut self, part: Part, text: &str) -> Result<(), String> {
        if self.part(part) == text.trim() {
            return Ok(());
        }
        match part {
            Part::Description => {
                if let Some(image) = &mut self.image {
                    image.description = text.trim().into();
                }
            }
            Part::Side(axis) => {
                let least = self.least()[axis];
                let side = typed(text, least..=MAX_SIZE[axis]);
                let what = ["width", "height"][axis];
                let side =
                    side.ok_or_else(|| format!("Enter a {what} from {least} to 8,192 points."))?;
                if self.image.as_ref().is_some_and(|image| image.constrained) {
                    self.scale_image(side / self.size[axis]);
                } else {
                    self.size[axis] = side;
                    self.fit();
                }
            }
            Part::Place(axis) => {
                let mut at = self.position.get();
                at[axis] = typed(text, 0.0..=FARTHEST).ok_or(BAD_PLACE)?;
                self.position.set(at);
            }
            _ => {}
        }
        Ok(())
    }

    /// Makes an image this much larger, as far as both of its sides can be.
    fn scale_image(&mut self, scale: f32) {
        let least = LEAST / self.size[0].min(self.size[1]);
        let most = fitting(self.size, MAX_SIZE);
        self.size = scaled(self.size, scale.min(most).max(least));
    }
}

impl Canvas {
    fn object_blocked(&mut self, tx: &mut Tx) -> bool {
        self.pressing
            || self.panning
            || !self.drag_origins.is_empty()
            || self.project().chart.is_none()
            || !self.project().mixed.is_empty()
            || self.refuse_locked(self.project().locked_selection(), tx)
    }

    /// Starts typing in a field of the selected object.
    pub(in crate::canvas) fn edit_object_part(&mut self, part: Part, tx: &mut Tx) {
        if self.object_blocked(tx) {
            return;
        }
        self.end_rename(true);
        self.finish(true, tx);
        let p = self.project();
        let own = |i: &usize| p.charts[*i].has_part(part);
        let own = p
            .chart
            .filter(|i| part != Part::Description || p.image() == Some(*i))
            .filter(own);
        let Some(i) = own else { return };
        let mut text = TextEdit::new(p.charts[i].part(part));
        text.set_selection(0, text.text.len());
        let chart = p.charts[i].id;
        self.wording = Some(Draft { chart, part, text });
        self.inspector = true;
        tx.scroll_into_view(part.key());
        tx.focus(part.key(), false);
        tx.instant();
    }

    /// Opens the inspector where an image is described, as Return does for the selected one.
    pub(in crate::canvas) fn edit_image(&mut self, tx: &mut Tx) {
        self.inspector_arrange[crate::canvas::inspector_pages::Kind::Image as usize] = false;
        self.edit_object_part(Part::Description, tx);
    }

    fn change_image(&mut self, name: &str, change: impl FnOnce(&mut Chart), tx: &mut Tx) {
        self.finish(true, tx);
        if self.object_blocked(tx) {
            return;
        }
        let p = self.project_mut();
        if let Some(i) = p.image() {
            change(&mut p.charts[i]);
            self.history.name = Some(name.into());
            self.changed();
        }
        tx.instant();
    }

    /// One pixel for each point again. Its corner stays where it is.
    fn original_image(&mut self, tx: &mut Tx) {
        let change = |chart: &mut Chart| {
            // Without its pixels in the library, nobody knows.
            let image = chart
                .image
                .as_ref()
                .filter(|image| !image.size.contains(&0));
            if let Some(image) = image {
                chart.size = original(image.size);
            }
        };
        self.change_image("Original Size", change, tx);
    }

    /// The whole drag of the slider is one step.
    fn fade_image(&mut self, percent: f32, done: bool, tx: &mut Tx) {
        if self.fading.is_none() {
            self.finish(true, tx);
        }
        let p = self.project_mut();
        let Some(chart) = p.image().map(|i| &mut p.charts[i]).filter(|c| !c.locked) else {
            self.fading = None;
            return;
        };
        let id = chart.id;
        if let Some(image) = &mut chart.image {
            image.opacity = percent.round().clamp(0.0, 100.0) as u8;
        }
        self.fading = (!done).then_some(id);
        if done {
            self.history.name = Some("Opacity".into());
            self.changed();
        }
        tx.instant();
    }
}

fn heading(t: &Theme, words: &'static str) -> El {
    text(words)
        .role("heading")
        .font(font(12.0, 550.0))
        .color(t.muted)
}

fn rule(t: &Theme) -> El {
    el().w_full().h(1.0).my(6.0).fill(t.edge)
}

/// A field that shows its value until someone presses it.
fn field(s: &Canvas, t: &Theme, chart: &Chart, part: Part, name: &str, empty: &'static str) -> El {
    let Some((typing, shown)) = field_keys(part) else {
        return el();
    };
    let face = font(13.0, 450.0);
    let draft = s.wording.as_ref();
    let several = part == Part::Description;
    let field = match draft.filter(|d| d.part == part && d.chart == chart.id) {
        Some(draft) => {
            let field = text_input(&draft.text, face)
                .key(typing)
                .label(name)
                .placeholder(empty, t.muted)
                .color(t.text)
                .on_edit_opt(|s: &mut Canvas| s.wording.as_mut().map(|d| &mut d.text))
                .on_input_key(Canvas::words_key);
            match several {
                true => s.spelling_field(field, &draft.text, typing),
                false => field.single_line().align_y(Align::Center),
            }
        }
        None => {
            let value = chart.part(part);
            let (label, words) = match value.is_empty() {
                true => (format!("{name}, none"), text(empty).color(t.muted)),
                false => (format!("{name}, {value}"), text(value).color(t.text)),
            };
            let words = words.font(face);
            let words = if several {
                words.wrap()
            } else {
                words.truncate()
            };
            row()
                .key(shown)
                .role("button")
                .label(label)
                .focusable(true)
                .tab_always(true)
                .press_on_return()
                .cursor(Cursor::Text)
                .child(words.grow(1.0).min_w(0.0))
                .on_press(move |s: &mut Canvas, tx: &mut Tx| s.edit_object_part(part, tx))
        }
    };
    let field = field.w_full().px(8.0).radius(6.0).fill(t.field);
    match several {
        true => field.py(6.0).h(84.0).clip_rounded(6.0),
        false => field.h(28.0).items_center(),
    }
}

/// How large the selected object is, and where. Not for several, as only one of them would change.
pub(in crate::canvas) fn arrange(s: &Canvas, t: &Theme) -> Option<El> {
    let p = s.project();
    let chart = p.chart.filter(|_| p.mixed.is_empty());
    let chart = &p.charts[chart?];
    let pair = |parts: [(Part, &'static str); 2]| {
        let cell = |(part, name): (Part, &'static str)| {
            let label = text(name).font(font(11.5, 450.0)).color(t.muted);
            let field = field(s, t, chart, part, &format!("{name} in points"), "");
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(field)
                .child(label)
        };
        let parts = parts.into_iter().filter(|(part, _)| chart.has_part(*part));
        row().w_full().gap(8.0).children(parts.map(cell))
    };
    let image = chart.image.as_ref().map(|image| {
        let constrained = image.constrained;
        let constrain = Checkbox::new(constrained)
            .label("Constrain Proportions")
            .on_toggle_tx(move |s: &mut Canvas, tx: &mut Tx| {
                let change = |chart: &mut Chart| {
                    if let Some(image) = &mut chart.image {
                        image.constrained = !constrained;
                    }
                };
                s.change_image("Constrain Proportions", change, tx);
            })
            .build(&ui::kit(t))
            .key("image-constrain")
            .w_full()
            .h(24.0);
        let original = button(t, "image-original", "Original Size", t.text)
            .w_full()
            .on_press(Canvas::original_image);
        [constrain, original]
    });
    let page = col()
        .key("object-size")
        .w_full()
        .gap(8.0)
        .child(rule(t))
        .child(heading(t, "Size"))
        .child(pair([(Part::Side(0), "Width"), (Part::Side(1), "Height")]))
        .children(image.into_iter().flatten())
        .child(rule(t))
        .child(heading(t, "Position"))
        .child(pair([(Part::Place(0), "X"), (Part::Place(1), "Y")]));
    Some(page)
}

/// How the selected image looks, and what VoiceOver says about it.
pub(in crate::canvas) fn controls(s: &Canvas, t: &Theme) -> El {
    let p = s.project();
    let Some((chart, image)) = p.image().and_then(|i| {
        let chart = &p.charts[i];
        Some((chart, chart.image.as_ref()?))
    }) else {
        return el();
    };
    let lost = s.images.missing(image.hash).then(|| {
        text("The file of this image is missing. Replace it to show an image here again.")
            .w_full()
            .wrap()
            .font(font(12.0, 450.0))
            .color(t.muted)
    });
    let percent = format!("{}%", image.opacity);
    let opacity = Slider::new("image-opacity", f32::from(image.opacity))
        .range(0.0..=100.0)
        .step(1.0)
        .control_size(ControlSize::Small)
        .label("Opacity")
        .hide_label()
        .value_text(percent.clone())
        .fill()
        .on_change_tx(Canvas::fade_image)
        .build(&ui::kit(t));
    let percent = text(percent)
        .key("image-opacity-value")
        .w(38.0)
        .align(Align::End)
        .font(font(12.0, 500.0))
        .color(t.text)
        .a11y_hidden();
    let description = "Describe the image for people who use VoiceOver.";
    col()
        .w_full()
        .gap(10.0)
        .children(lost)
        .child(
            button(t, "image-replace", "Replace…", t.accent)
                .w_full()
                .on_press(Canvas::replace_image),
        )
        .child(rule(t))
        .child(heading(t, "Opacity"))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(opacity)
                .child(percent),
        )
        .child(rule(t))
        .child(heading(t, "Description"))
        .child(field(
            s,
            t,
            chart,
            Part::Description,
            "Description",
            description,
        ))
        .child(rule(t))
        .child(
            button(t, "image-delete", "Remove Image", t.danger)
                .w_full()
                .on_press(Canvas::remove_chart),
        )
}
