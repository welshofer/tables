use super::{Canvas, Chart, button};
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
        let menu = (2..=16).fold(
            PopupMenu::new().item(PopupItem::new("auto", "Automatic").checked(current.is_none())),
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
                    || chart.is_none_or(|c| c.id != id || c.steps != current || c.kind.radial())
                {
                    s.notice = Some("This chart changed. Open its menu again.");
                    tx.announce(s.notice.unwrap(), rune::LiveRegion::Assertive);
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

pub(super) fn control(chart: &Chart, t: &Theme) -> El {
    let value = chart
        .steps
        .map_or_else(|| "Automatic".into(), |n| n.to_string());
    button(t, "chart-value-steps", "Steps", t.text)
        .label(format!("Value Axis Steps: {value}"))
        .help("Value Axis Steps")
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
