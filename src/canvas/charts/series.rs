use super::{Canvas, Chart, ChartKind, Plot, button};
use crate::theme::Theme;
use rune::{El, Key, PopupItem, PopupMenu, Tx};
use uuid::Uuid;

impl Canvas {
    fn choose_series_type(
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
        let p = self.project();
        let Some(chart) = p.chart.and_then(|i| p.charts.get(i)) else {
            return;
        };
        if p.id != project
            || chart.id != id
            || chart.kind != ChartKind::Column
            || chart.locked
            || chart.unlinked
        {
            return;
        }
        let source = (chart.table, chart.range);
        if p.tables[source.0].pivot.is_some() {
            return;
        }
        let current = chart.line_series.contains(&column);
        let menu = PopupMenu::new()
            .item(PopupItem::new("column", "Column").checked(!current))
            .item(PopupItem::new("line", "Line").checked(current));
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
                        || c.kind != ChartKind::Column
                        || c.locked
                        || c.unlinked
                        || (c.table, c.range) != source
                        || c.line_series.contains(&column) != current
                })
                || p.tables[source.0].pivot.is_some()
                || !Plot::for_kind(
                    p,
                    source.0,
                    source.1,
                    ChartKind::Column,
                    chart
                        .map(|c| c.reads(source.0, source.1))
                        .unwrap_or_default(),
                )
                .series
                .contains(&column)
            {
                s.refuse("This series changed. Open its type menu again.", tx);
                return;
            }
            let line = match picked {
                "line" => true,
                "column" => false,
                _ => return,
            };
            if line != current {
                let i = p.chart.unwrap();
                let chart = &mut s.project_mut().charts[i];
                if line {
                    chart.line_series.insert(column);
                    chart.stacked = false;
                } else {
                    chart.line_series.remove(&column);
                }
                s.changed();
                tx.instant();
            }
        });
    }
}

impl Plot<'_> {
    pub(super) fn line_series(&self, chart: &Chart, column: u32) -> bool {
        chart.kind == ChartKind::Column
            && self.table == chart.table
            && self.p.tables[self.table].pivot.is_none()
            && chart.line_series.contains(&column)
    }
}

pub(super) fn control(plot: &Plot<'_>, chart: &Chart, column: u32, preview: bool, t: &Theme) -> El {
    let title = if plot.line_series(chart, column) {
        "Line"
    } else {
        "Column"
    };
    let (project, id) = (plot.p.id, chart.id);
    let key = format!("chart-series-kind-{column}");
    let anchor = key.clone();
    button(t, "chart-series-kind", title, t.text)
        .key(key.clone())
        .label(format!("{} Series Type {title}", plot.name(column)))
        .w(62.0)
        .h(24.0)
        .px(6.0)
        .disabled(preview)
        .help(if preview {
            "Finish editing the data range to change series types."
        } else {
            "Choose Column or Line"
        })
        .on_press(move |s: &mut Canvas, tx: &mut Tx| {
            s.choose_series_type(project, id, column, anchor.clone(), tx)
        })
        .on_key(move |s: &mut Canvas, ev, tx| {
            if ev.mods != Default::default()
                || !(ev.key == Key::Enter || matches!(&ev.key, Key::Text(v) if v == " "))
            {
                return false;
            }
            s.choose_series_type(project, id, column, key.clone(), tx);
            true
        })
}
