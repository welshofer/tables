use super::{
    Canvas,
    charts::{Chart, ChartKind, words},
};
use crate::engine::Tint;
use crate::theme::{Theme, font};
use rune::{El, LineCap, Path, Shape, Tx, col, row, text};
use serde::{Deserialize, Serialize};

pub(super) static ICON: rune::Icon = rune::Icon::svg(
    "canvas-shape",
    r#"<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.5"><rect x="3" y="3" width="14" height="14" rx="2"/></svg>"#,
);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Kind {
    Rectangle,
    RoundedRectangle,
    Oval,
    Line,
    Arrow,
}

impl Kind {
    #[cfg(test)]
    pub(super) const ALL: [Self; 5] = [
        Self::Rectangle,
        Self::RoundedRectangle,
        Self::Oval,
        Self::Line,
        Self::Arrow,
    ];
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Rectangle => "Rectangle",
            Self::RoundedRectangle => "Rounded Rectangle",
            Self::Oval => "Oval",
            Self::Line => "Line",
            Self::Arrow => "Arrow",
        }
    }
    pub(super) fn closed(self) -> bool {
        !matches!(self, Self::Line | Self::Arrow)
    }
    fn path(self) -> &'static str {
        match self {
            Self::Rectangle => "M5 5H95V95H5Z",
            Self::RoundedRectangle => {
                "M15 5H85Q95 5 95 15V85Q95 95 85 95H15Q5 95 5 85V15Q5 5 15 5Z"
            }
            Self::Oval => "M95 50A45 45 0 1 1 5 50A45 45 0 1 1 95 50Z",
            Self::Line => "M5 95L95 5",
            Self::Arrow => "M5 95L95 5M70 5H95V30",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Spec {
    pub(super) kind: Kind,
    pub(super) stroke: Option<Tint>,
    pub(super) width: u8,
}

impl Chart {
    pub(super) fn object_kind(&self) -> &'static str {
        self.shape.map_or(
            match self.kind {
                ChartKind::Text => "Text Box",
                ChartKind::Function => "Function Plot",
                ChartKind::Image => "Image",
                _ => "Chart",
            },
            |s| s.kind.title(),
        )
    }
}

pub(super) fn paint(chart: &Chart, t: &Theme) -> Option<Shape> {
    let spec = chart.shape?;
    let path = Path::from_svg(spec.kind.path());
    let mut paint = Shape::new().view_box(100.0, 100.0);
    if spec.kind.closed()
        && let Some(fill) = chart.style.fill
    {
        paint = paint.fill_path(&path, t.fill(fill));
    }
    paint = paint.stroke_path(
        &path,
        f32::from(spec.width),
        LineCap::Round,
        spec.stroke.map_or(t.text, |s| t.ink(s)),
    );
    Some(paint)
}

impl Canvas {
    pub(super) fn clear_shape_text(&mut self, tx: &mut Tx) {
        if self.command_blocked() || self.refuse_locked(self.project().locked_selection(), tx) {
            return;
        }
        self.end_text(tx);
        let p = self.project_mut();
        if let Some(i) = p.chart {
            p.charts[i].title = None;
        }
        tx.blur();
        tx.instant();
    }
    pub(super) fn add_shape(&mut self, kind: Kind, tx: &mut Tx) {
        self.add_text(tx);
        self.wording = None;
        let p = self.project_mut();
        let c = &mut p.charts[p.chart.unwrap()];
        c.shape = Some(Spec {
            kind,
            stroke: Some(Tint::Blue),
            width: 2,
        });
        c.style.align = Some(crate::engine::HAlign::Center);
        c.style.fill = kind.closed().then_some(Tint::Blue);
        c.size = [200.0, 140.0];
        tx.blur();
        tx.instant();
    }
    fn shape_style(&mut self, change: impl FnOnce(&mut Spec), tx: &mut Tx) {
        if self.command_blocked() || self.refuse_locked(self.project().locked_selection(), tx) {
            return;
        }
        let p = self.project_mut();
        if let Some(i) = p.chart
            && let Some(spec) = &mut p.charts[i].shape
        {
            change(spec);
        }
        self.go_on_typing(tx);
        tx.instant();
    }
}

pub(super) fn controls(s: &Canvas, t: &Theme) -> El {
    let spec = s.project().charts[s.project().chart.unwrap()]
        .shape
        .unwrap();
    let colors: Vec<_> = std::iter::once(None).chain(Tint::ALL.map(Some)).collect();
    let swatches = col()
        .role("group")
        .label("Line Color")
        .gap(9.0)
        .children(colors.chunks(5).map(|group| {
            row().gap(16.0).children(group.iter().map(|&tint| {
                crate::ui::tint_button(t, false, spec.stroke, tint)
                    .key(format!(
                        "shape-line-{}",
                        tint.map_or("None".into(), Tint::name)
                    ))
                    .on_press(move |s: &mut Canvas, tx: &mut Tx| {
                        s.shape_style(|spec| spec.stroke = tint, tx)
                    })
            }))
        }));
    col()
        .w_full()
        .gap(10.0)
        .child(
            text("Line Color")
                .role("heading")
                .font(font(12.0, 550.0))
                .color(t.muted),
        )
        .child(swatches)
        .child(row().gap(6.0).children([1, 2, 4, 8].map(|width| {
            crate::ui::button(t, &format!("shape-width-{width}"), &format!("{width} pt"))
                .h(28.0)
                .w(40.0)
                .center()
                .child(
                    text(format!("{width} pt"))
                        .font(font(12.0, 500.0))
                        .color(t.text),
                )
                .checked(spec.width == width)
                .on_press(move |s: &mut Canvas, tx: &mut Tx| {
                    s.shape_style(|spec| spec.width = width, tx)
                })
        })))
        .children(spec.kind.closed().then(|| words::controls(s, t)))
}
