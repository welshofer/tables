use super::{Canvas, Chart, Plot};
use crate::engine::{Pos, Rect, Tint};
use rune::{Cursor, El, Key, PopupItem, PopupMenu, Tx};
use uuid::Uuid;

impl Canvas {
    fn choose_series_color(
        &mut self,
        project: Uuid,
        id: Uuid,
        column: u32,
        anchor: String,
        tx: &mut Tx,
    ) {
        if self.command_blocked() || self.pressing || self.panning || self.chart_data.is_some() {
            return;
        }
        let Some((p, i)) = self.object_at(project, id, true, tx) else {
            return;
        };
        if p != self.current {
            return;
        }
        if self.project().chart != Some(i) {
            self.select_chart(i, tx);
        }
        let p = self.project();
        let chart = &p.charts[i];
        if p.id != project || chart.id != id || chart.kind.radial() {
            return;
        }
        let Some(source) = super::source(self, i) else {
            return;
        };
        if p.tables[source.0].pivot.is_some() {
            self.refuse("Series colors aren’t available for pivot charts.", tx);
            return;
        }
        let (kind, current) = (chart.kind, chart.colors.get(&column).copied());
        let menu = Tint::ALL.into_iter().fold(
            PopupMenu::new()
                .item(PopupItem::new("automatic", "Automatic").checked(current.is_none())),
            |menu, tint| {
                menu.item(PopupItem::new(tint.name(), tint.name()).checked(current == Some(tint)))
            },
        );
        tx.popup_menu(menu, anchor, move |s: &mut Canvas, picked, tx| {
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
                        || (c.table, c.range) != source
                        || c.unlinked
                        || c.colors.get(&column).copied() != current
                })
                || p.tables[source.0].pivot.is_some()
                || !Plot::for_kind(
                    p,
                    source.0,
                    source.1,
                    kind,
                    chart
                        .map(|c| c.reads(source.0, source.1))
                        .unwrap_or_default(),
                )
                .series
                .contains(&column)
            {
                s.refuse("This series changed. Open its color menu again.", tx);
                return;
            }
            let value = if picked == "automatic" {
                None
            } else {
                let Some(tint) = Tint::ALL.into_iter().find(|tint| tint.name() == picked) else {
                    return;
                };
                Some(tint)
            };
            if value != current {
                let i = p.chart.unwrap();
                let colors = &mut s.project_mut().charts[i].colors;
                if let Some(tint) = value {
                    colors.insert(column, tint);
                } else {
                    colors.remove(&column);
                }
                s.changed();
                tx.instant();
            }
        });
    }
}

pub(super) fn entry(item: El, plot: &Plot<'_>, chart: &Chart, column: u32, key: String) -> El {
    if plot.table != chart.table || plot.p.tables[plot.table].pivot.is_some() {
        return item;
    }
    let (project, id) = (plot.p.id, chart.id);
    let color = chart
        .colors
        .get(&column)
        .map_or_else(|| "Automatic".into(), |tint| tint.name());
    let anchor = key.clone();
    let range = Rect::new(
        Pos::new(column, plot.range.min.row),
        Pos::new(column, plot.range.max.row),
    );
    item.key(key.clone())
        .role("button")
        .label(format!("Color for {} {range}: {color}", plot.name(column)))
        .help("Choose a Series Color")
        .focusable(true)
        .h(24.0)
        .min_w(24.0)
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut Canvas, tx: &mut Tx| {
            s.choose_series_color(project, id, column, anchor.clone(), tx)
        })
        .on_key(move |s: &mut Canvas, ev, tx| {
            if ev.mods != Default::default()
                || !(ev.key == Key::Enter || matches!(&ev.key, Key::Text(v) if v == " "))
            {
                return false;
            }
            s.choose_series_color(project, id, column, key.clone(), tx);
            true
        })
}
