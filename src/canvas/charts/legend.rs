use super::{Canvas, Chart, Plot, button, swatch};
use crate::theme::{Theme, font};
use rune::{El, Key, PopupItem, PopupMenu, Tx, col, el, row, text};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(in crate::canvas) enum Position {
    #[default]
    Top,
    Bottom,
    Right,
}

impl Position {
    fn name(self) -> &'static str {
        match self {
            Self::Top => "Top",
            Self::Bottom => "Bottom",
            Self::Right => "Right",
        }
    }
}

pub(super) struct Layout {
    pub(super) element: El,
    pub(super) top: f32,
    pub(super) bottom: f32,
    pub(super) right: f32,
    pub(super) automatic_top: f32,
}

pub(super) fn layout(plot: &Plot<'_>, t: &Theme, i: usize, size: f32) -> Layout {
    let chart = &plot.p.charts[i];
    let mut layout = Layout {
        element: el(),
        top: 34.0,
        bottom: 0.0,
        right: 0.0,
        automatic_top: 34.0,
    };
    if !chart.legend {
        return layout;
    }
    let (legend, end, height) = plot.legend(t, i, size);
    layout.automatic_top = end;
    match chart.legend_position {
        Position::Top => {
            layout.element = legend;
            layout.top = end;
        }
        Position::Bottom => {
            layout.element = legend.absolute(16.0, chart.size[1] - height - 8.0);
            layout.bottom = height + 14.0;
        }
        Position::Right => {
            let width = (chart.size[0] * 0.28).clamp(94.0, 170.0);
            let capacity = ((chart.size[1] - 65.0) / 29.0).floor().max(1.0) as usize;
            let shown = plot
                .series
                .len()
                .min(capacity - usize::from(plot.series.len() > capacity));
            let mut legend = col()
                .absolute(chart.size[0] - width - 14.0, 41.0)
                .w(width)
                .gap(5.0);
            for &c in &plot.series[..shown] {
                let item = row()
                    .w_full()
                    .h(24.0)
                    .items_center()
                    .gap(6.0)
                    .child(swatch(chart.color(t, plot.p, plot.table, plot.range, c)))
                    .child(
                        text(plot.name(c))
                            .key(format!("chart-{i}-legend-{c}"))
                            .max_w(width - 15.0)
                            .truncate_fade()
                            .font(font(size, 500.0))
                            .color(t.text),
                    );
                legend = legend.child(super::colors::entry(
                    item,
                    plot,
                    chart,
                    c,
                    format!("chart-{i}-color-{c}"),
                ));
            }
            if shown < plot.series.len() {
                legend = legend.child(
                    text(format!("+{}", plot.series.len() - shown))
                        .font(font(size, 500.0))
                        .color(t.muted),
                );
            }
            layout.element = legend;
            layout.right = width + 12.0;
        }
    }
    layout
}

impl Canvas {
    fn choose_legend_position(&mut self, tx: &mut Tx) {
        if self.command_blocked() || self.pressing || self.panning || self.chart_data.is_some() {
            return;
        }
        let p = self.project();
        let Some(chart) = p.chart.and_then(|i| p.charts.get(i)) else {
            return;
        };
        let (project, id, kind, shown, current) = (
            p.id,
            chart.id,
            chart.kind,
            chart.legend,
            chart.legend_position,
        );
        let menu = [Position::Top, Position::Bottom, Position::Right]
            .into_iter()
            .fold(
                PopupMenu::new().item(PopupItem::new("none", "None").checked(!shown)),
                |menu, position| {
                    menu.item(
                        PopupItem::new(position.name(), position.name())
                            .checked(shown && current == position),
                    )
                },
            );
        tx.popup_menu(
            menu,
            "chart-legend-place",
            move |s: &mut Canvas, picked, tx| {
                let Some(picked) = picked else { return };
                if s.command_blocked() || s.pressing || s.panning || s.chart_data.is_some() {
                    return;
                }
                let p = s.project();
                let chart = p.chart.and_then(|i| p.charts.get(i));
                if p.id != project
                    || chart.is_none_or(|c| {
                        c.id != id
                            || c.kind != kind
                            || c.legend != shown
                            || c.legend_position != current
                    })
                {
                    s.refuse("This chart changed. Open its legend menu again.", tx);
                    return;
                }
                let position = match picked {
                    "none" => None,
                    "Top" => Some(Position::Top),
                    "Bottom" => Some(Position::Bottom),
                    "Right" => Some(Position::Right),
                    _ => return,
                };
                let i = p.chart.unwrap();
                let chart = &mut s.project_mut().charts[i];
                chart.legend = position.is_some();
                if let Some(position) = position {
                    chart.legend_position = position;
                }
                s.changed();
                tx.instant();
            },
        );
    }
}

pub(super) fn control(chart: &Chart, preview: bool, t: &Theme) -> El {
    let name = if chart.legend {
        chart.legend_position.name()
    } else {
        "None"
    };
    button(t, "chart-legend-place", "Position", t.text)
        .label(format!("Legend Position {name}"))
        .disabled(preview)
        .help(if preview {
            "Finish editing the data range to change the legend’s position."
        } else {
            "Choose the Legend Position"
        })
        .h(24.0)
        .grow(1.0)
        .min_w(0.0)
        .gap(5.0)
        .child(text(name).font(font(12.0, 500.0)).color(t.muted))
        .on_press(Canvas::choose_legend_position)
        .on_key(|s: &mut Canvas, ev, tx| {
            if ev.mods != Default::default()
                || !(ev.key == Key::Enter || matches!(&ev.key, Key::Text(v) if v == " "))
            {
                return false;
            }
            s.choose_legend_position(tx);
            true
        })
}
