use super::{Canvas, Chart, ChartKind, Rename, bounds, button};
use crate::theme::{Theme, font};
use rune::{El, Key, PopupItem, PopupMenu, Tx, text};

impl Canvas {
    fn choose_chart_steps(&mut self, tx: &mut Tx) {
        if self.command_blocked() || self.pressing || self.panning {
            return;
        }
        let p = self.project();
        let Some(chart) = p.chart.and_then(|i| p.charts.get(i)) else {
            return;
        };
        let (project, id, current) = (p.id, chart.id, chart.steps);
        let logs = chart.logs();
        let scatter = chart.kind == ChartKind::Scatter;
        let mut menu = PopupMenu::new();
        if bounds::supported(chart.kind) {
            for (side, key) in [
                (bounds::Side::Minimum, "minimum"),
                (bounds::Side::Maximum, "maximum"),
            ] {
                let value = chart.bounds[side.index()]
                    .map_or_else(|| "Automatic".to_owned(), |n| n.to_string());
                menu = menu.item(PopupItem::new(key, format!("{}: {value}…", side.title())));
            }
            menu = menu
                .item(PopupItem::new("x-title", "X Axis Title…"))
                .item(PopupItem::new("y-title", "Y Axis Title…"));
            menu = menu.separator();
            if scatter {
                menu = menu.item(PopupItem::new("log-x", "Logarithmic X Axis").checked(logs[0]));
            }
            let title = if scatter {
                "Logarithmic Y Axis"
            } else {
                "Logarithmic Value Axis"
            };
            menu = menu
                .item(PopupItem::new("log-y", title).checked(logs[1]))
                .separator();
        }
        let menu = (2..=16).fold(
            menu.item(PopupItem::new("auto", "Automatic Steps").checked(current.is_none())),
            |menu, n| {
                menu.item(PopupItem::new(n.to_string(), n.to_string()).checked(current == Some(n)))
            },
        );
        tx.popup_menu(
            menu,
            "chart-value-steps",
            move |s: &mut Canvas, picked, tx| {
                let Some(picked) = picked else { return };
                if s.pressing
                    || s.panning
                    || s.resizing.is_some()
                    || s.pull.is_some()
                    || s.moving.is_some()
                    || !s.drag_origins.is_empty()
                {
                    return;
                }
                let p = s.project();
                let chart = p.chart.and_then(|i| p.charts.get(i));
                if p.id != project
                    || chart.is_none_or(|c| {
                        c.id != id || c.steps != current || c.logs() != logs || c.kind.radial()
                    })
                {
                    s.notice = Some("This chart changed. Open its menu again.");
                    tx.announce(s.notice.unwrap(), rune::LiveRegion::Assertive);
                    return;
                }
                if let Some(axis) = ["log-x", "log-y"].iter().position(|id| *id == picked) {
                    let i = p.chart.unwrap();
                    s.project_mut().charts[i].set_logarithmic(axis, !logs[axis]);
                    s.changed();
                    tx.instant();
                    return;
                }
                if matches!(picked, "x-title" | "y-title") {
                    if s.axis_chart(id).is_some() {
                        s.rename(Rename::AxisTitle(id, picked == "y-title"), tx);
                    }
                    return;
                }
                if let Some(side) = match picked {
                    "minimum" => Some(bounds::Side::Minimum),
                    "maximum" => Some(bounds::Side::Maximum),
                    _ => None,
                } {
                    if s.axis_chart(id).is_none() {
                        s.notice = Some("Axis limits aren’t available for this chart type.");
                        tx.announce(s.notice.unwrap(), rune::LiveRegion::Assertive);
                    } else {
                        s.rename(Rename::Axis(id, side), tx);
                    }
                    return;
                }
                let value = match picked {
                    "auto" => None,
                    _ => match picked.parse::<u8>() {
                        Ok(n @ 2..=16) => Some(n),
                        _ => return,
                    },
                };
                if value != current {
                    let i = s.project().chart.unwrap();
                    s.project_mut().charts[i].steps = value;
                    s.changed();
                    tx.instant();
                }
            },
        );
    }
}

pub(super) fn control(s: &Canvas, chart: &Chart, t: &Theme) -> El {
    if let Some(target @ Rename::Axis(id, _)) = s.renaming
        && id == chart.id
    {
        return crate::canvas::view::name_field(s, t, target)
            .font(font(12.0, 400.0))
            .placeholder("Automatic", t.muted)
            .help("Leave empty for Automatic. Press Return to finish or Escape to cancel.");
    }
    if let Some(target @ Rename::AxisTitle(id, _)) = s.renaming
        && id == chart.id
    {
        return crate::canvas::view::name_field(s, t, target)
            .font(font(12.0, 400.0))
            .placeholder("None", t.muted)
            .help("Leave empty to remove the title. Press Return to finish or Escape to cancel.");
    }
    let steps = chart
        .steps
        .map_or_else(|| "Automatic".into(), |n| n.to_string());
    let fixed = bounds::supported(chart.kind) && chart.bounds.iter().any(Option::is_some);
    let log = chart.logs().contains(&true);
    let value = if fixed || log || chart.axis_titles.iter().any(Option::is_some) {
        "Custom".to_owned()
    } else {
        steps.clone()
    };
    let title = if bounds::supported(chart.kind) {
        "Axis"
    } else {
        "Steps"
    };
    button(t, "chart-value-steps", title, t.text)
        .label(format!(
            "Value Axis Settings: {}{}{steps} Steps",
            if log { "Logarithmic; " } else { "" },
            if fixed { "Fixed Limits; " } else { "" }
        ))
        .help("Value Axis Settings")
        .grow(1.0)
        .min_w(0.0)
        .px(6.0)
        .gap(5.0)
        .child(text(value).font(font(12.0, 500.0)).color(t.muted))
        .on_press(Canvas::choose_chart_steps)
        .on_key(|s: &mut Canvas, ev, tx| {
            if ev.mods != Default::default()
                || !(ev.key == Key::Enter || matches!(&ev.key, Key::Text(v) if v == " "))
            {
                return false;
            }
            s.choose_chart_steps(tx);
            true
        })
}
