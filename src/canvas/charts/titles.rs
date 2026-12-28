use super::{Canvas, Chart};
use crate::theme::{Theme, font};
use rune::{Align, El, text};
use uuid::Uuid;

pub(super) fn draw(
    mut card: El,
    chart: &Chart,
    t: &Theme,
    i: usize,
    [left, top, width, height]: [f32; 4],
    bottom: f32,
) -> El {
    let title = |name: &str, y| {
        text(name.to_owned())
            .key(format!("chart-{i}-{}-title", if y { "y" } else { "x" }))
            .label(format!("{} Axis: {name}", if y { "Y" } else { "X" }))
            .help(name.to_owned())
            .font(font(12.0, 500.0))
            .color(t.muted)
            .truncate_fade()
            .align(Align::Center)
            .align_y(Align::Center)
    };
    if let Some(name) = &chart.axis_titles[0] {
        card = card.child(
            title(name, false)
                .absolute(left, chart.size[1] - 24.0 - bottom)
                .size(width, 18.0),
        );
    }
    if let Some(name) = &chart.axis_titles[1] {
        // Center the rotated title in its own strip.
        card = card.child(
            title(name, true)
                .absolute(12.0 - height / 2.0, top + (height - 18.0) / 2.0)
                .size(height, 18.0)
                .rotate(-std::f32::consts::FRAC_PI_2),
        );
    }
    card
}

impl Canvas {
    pub(in crate::canvas) fn axis_title(&self, id: Uuid, y: bool) -> String {
        self.axis_chart(id)
            .and_then(|c| c.axis_titles[usize::from(y)].clone())
            .unwrap_or_default()
    }

    pub(in crate::canvas) fn set_axis_title(&mut self, id: Uuid, y: bool) {
        if self.axis_chart(id).is_some() {
            let name = self.title.text.trim();
            let name = (!name.is_empty()).then(|| name.to_owned());
            let i = self.project().chart.unwrap();
            self.project_mut().charts[i].axis_titles[usize::from(y)] = name;
        }
    }
}
