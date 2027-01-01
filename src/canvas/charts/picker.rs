//! Type and single-series choices in the chart inspector.
use super::{Canvas, Chart, ChartKind, Plot, Rename, swatch};
use crate::engine::{Pos, Rect};
use crate::theme::{Theme, font, icons};
use crate::ui;
use rune::{Cursor, El, Icon, Tx, col, el, icon, row, text};
use rune_kit::Checkbox;

static COLUMN: Icon = Icon::svg(
    "chart-column",
    r#"<svg viewBox="0 0 24 24" fill="currentColor"><rect x="2" y="10" width="5" height="11" rx="1"/><rect x="9.5" y="3" width="5" height="18" rx="1"/><rect x="17" y="7" width="5" height="14" rx="1"/></svg>"#,
);
static BAR: Icon = Icon::svg(
    "chart-bar",
    r#"<svg viewBox="0 0 24 24" fill="currentColor"><rect x="2" y="2" width="12" height="5" rx="1"/><rect x="2" y="9.5" width="20" height="5" rx="1"/><rect x="2" y="17" width="16" height="5" rx="1"/></svg>"#,
);
static LINE: Icon = Icon::svg(
    "chart-line",
    r#"<svg viewBox="0 0 24 24" stroke="currentColor" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round" fill="none"><path d="M2 18l6-8 6 4 8-9"/></svg>"#,
);
static AREA: Icon = Icon::svg(
    "chart-area",
    r#"<svg viewBox="0 0 24 24" fill="currentColor"><path d="M2 21v-5l6-6 6 4 8-9v16z"/></svg>"#,
);
static PIE: Icon = Icon::svg(
    "chart-pie",
    r#"<svg viewBox="0 0 24 24" fill="currentColor"><path d="M11 2a10 10 0 1 0 11 11H11zM13 2v9h9a10 10 0 0 0-9-9z"/></svg>"#,
);
static DONUT: Icon = Icon::svg(
    "chart-donut",
    r#"<svg viewBox="0 0 24 24" stroke="currentColor" stroke-width="5" fill="none"><circle cx="12" cy="12" r="7.5"/></svg>"#,
);
static SCATTER: Icon = Icon::svg(
    "chart-scatter",
    r#"<svg viewBox="0 0 24 24" fill="currentColor"><circle cx="4" cy="18" r="2"/><circle cx="8" cy="12" r="2"/><circle cx="14" cy="15" r="2"/><circle cx="19" cy="5" r="2"/></svg>"#,
);

pub(super) fn types(current: ChartKind, t: &Theme) -> El {
    use ChartKind::*;
    let choice = |kind: ChartKind, name: &'static str, glyph: &'static Icon| {
        let selected = current == kind;
        let ink = if selected { t.accent } else { t.muted };
        col()
            .key(format!("chart-type-{}", name.to_ascii_lowercase()))
            .role("radio")
            .label(kind.title())
            .checked(selected)
            .focusable(true)
            .cursor(Cursor::Pointer)
            .size(64.0, 56.0)
            .center()
            .gap(4.0)
            .radius(7.0)
            .fill(if selected {
                t.accent.alpha(0.11)
            } else {
                t.field
            })
            .border(1.25, ink.alpha(if selected { 0.85 } else { 0.0 }))
            .hover(t.hover)
            .press(t.press)
            .child(icon(glyph, 22.0).color(ink))
            .child(
                text(name)
                    .font(font(11.5, 550.0))
                    .color(if selected { ink } else { t.text }),
            )
            .on_press(move |s: &mut Canvas, tx: &mut Tx| {
                if s.command_blocked() || s.pressing || s.panning {
                    return;
                }
                if let Some(i) = s.project().chart {
                    let chart = &mut s.project_mut().charts[i];
                    chart.kind = kind;
                    if kind == ChartKind::Column && !chart.line_series.is_empty() {
                        chart.stacked = false;
                    }
                    tx.instant();
                }
            })
    };
    col()
        .w_full()
        .role("radiogroup")
        .label("Chart Type")
        .gap(6.0)
        .child(text("Chart Type").font(font(12.0, 550.0)).color(t.muted))
        .child(
            row()
                .gap(6.0)
                .child(choice(Column, "Column", &COLUMN))
                .child(choice(Bar, "Bar", &BAR))
                .child(choice(Line, "Line", &LINE)),
        )
        .child(
            row()
                .gap(6.0)
                .child(choice(Area, "Area", &AREA))
                .child(choice(Pie, "Pie", &PIE))
                .child(choice(Donut, "Donut", &DONUT)),
        )
        .child(row().child(choice(Scatter, "Scatter", &SCATTER)))
}

/// Starts naming the selected chart.
pub(super) fn edit_title(t: &Theme) -> El {
    let rename = |s: &mut Canvas, tx: &mut Tx| {
        if let Some(i) = s.project().chart {
            s.rename(Rename::Chart(i), tx);
        }
    };
    super::button(t, "chart-title-edit", "Edit Title", t.text).on_press(rename)
}

/// The title, and what else a chart shows.
pub(super) fn options(chart: &Chart, series: usize, preview: bool, t: &Theme) -> El {
    let kit = ui::kit(t);
    let toggle = |key: &'static str, label: &'static str, on, set: fn(&mut Chart, bool)| {
        Checkbox::new(on)
            .label(label)
            .on_toggle(move |s: &mut Canvas| {
                if s.command_blocked() || s.pressing || s.panning {
                    return;
                }
                if let Some(i) = s.project().chart {
                    set(&mut s.project_mut().charts[i], !on);
                    s.changed();
                }
            })
            .build(&kit)
            .key(key)
            .w_full()
            .h(24.0)
    };
    let mut list = col().w_full().gap(6.0).child(edit_title(t).mb(4.0));
    if chart.kind.stacks() && series > 1 {
        let set: fn(&mut Chart, bool) = |chart, on| {
            chart.stacked = on;
            chart.logarithmic[1] &= !on;
        };
        list = list.child(
            toggle("chart-stacked", "Stack Series", chart.stacked, set)
                .disabled(chart.kind == ChartKind::Column && !chart.line_series.is_empty())
                .help("Choose Column for every series to turn on stacking."),
        );
    }
    if !chart.kind.radial() {
        let set: fn(&mut Chart, bool) = |chart, on| chart.legend = on;
        list = list.child(
            row()
                .w_full()
                .h(24.0)
                .items_center()
                .gap(6.0)
                .child(toggle("chart-legend", "Legend", chart.legend, set).w(76.0))
                .child(super::legend::control(chart, preview, t)),
        );
        let set: fn(&mut Chart, bool) = |chart, on| chart.grid_lines = on;
        list = list.child(toggle(
            "chart-grid-lines",
            "Gridlines",
            chart.grid_lines,
            set,
        ));
    }
    if !chart.kind.radial() && chart.kind != ChartKind::Scatter {
        let set: fn(&mut Chart, bool) = |chart, on| chart.values = on;
        list = list.child(toggle("chart-values", "Value Labels", chart.values, set));
    }
    if super::trend::supported(chart.kind) {
        let blocked = preview || (chart.kind == ChartKind::Column && chart.stacked && series > 1);
        list = list.child(
            toggle(
                "chart-trend",
                "Linear Trend Line",
                chart.trend,
                |chart, on| chart.trend = on,
            )
            .disabled(blocked)
            .help("Finish Edit Data and turn off stacking to change trend lines."),
        );
        list = list.child(
            toggle(
                "chart-trend-details",
                "Equation and R²",
                chart.trend_details,
                |chart, on| chart.trend_details = on,
            )
            .disabled(blocked || !chart.trend)
            .help(if blocked {
                "Finish Edit Data and turn off stacking to change trend lines."
            } else {
                "Turn on a linear trend line to show its equation and R²."
            }),
        );
    }
    list
}

pub(super) fn stepper(plot: &Plot<'_>, chart: &Chart, i: usize, t: &Theme) -> Option<(f32, El)> {
    let [before, current, after] = plot.adjacent_series(chart)?;
    let width = (chart.size[0] * 0.42).clamp(132.0, 192.0);
    let id = chart.id;
    let button = |next, col| {
        let (key, label, angle) = if next {
            ("next", "Next", -std::f32::consts::FRAC_PI_2)
        } else {
            ("previous", "Previous", std::f32::consts::FRAC_PI_2)
        };
        ui::button(
            t,
            &format!("chart-{i}-{key}"),
            &format!("{label} series: {}", plot.name(col)),
        )
        .tab_always(true)
        .press_on_return()
        .preserve_focus_on_press(true)
        .cursor(Cursor::Pointer)
        .child(
            icon(&icons::CHEVRON, 18.0)
                .rotate(angle)
                .color(t.accent)
                .inert(),
        )
        .on_press(move |s: &mut Canvas, tx: &mut Tx| {
            s.step_series(id, next, tx);
        })
        .on_key(|s: &mut Canvas, ev, tx| {
            if ev.key == rune::Key::Escape {
                tx.blur();
                return true;
            }
            crate::grid::arrow(&ev.key).is_some() && s.chart_key(ev, tx)
        })
    };
    let name = plot.name(current);
    let controls = row()
        .key(format!("chart-{i}-series-stepper"))
        .absolute(chart.size[0] - width - 16.0, 10.0)
        .size(width, 28.0)
        .items_center()
        .radius(7.0)
        .fill(t.field)
        .child(button(false, before))
        .child(
            text(name.clone())
                .key(format!("chart-{i}-current-series"))
                .font(font(12.0, 550.0))
                .color(t.text)
                .help(name)
                .align(rune::Align::Center)
                .grow(1.0)
                .min_w(0.0)
                .truncate_fade(),
        )
        .child(button(true, after));
    Some((width, controls))
}

pub(super) fn series(plot: &Plot<'_>, chart: &Chart, preview: bool, t: &Theme) -> El {
    let single = chart.kind.radial();
    let selected = plot.radial_column(chart);
    let mut list = col().w_full().gap(6.0).child(
        text(if single { "Values" } else { "Data series" })
            .font(font(12.0, 550.0))
            .color(t.muted),
    );
    let r = plot.range;
    if let Some(x) = plot.x {
        list = list.child(
            text(format!("X Values: {}", plot.name(x)))
                .w_full()
                .wrap()
                .font(font(12.0, 500.0))
                .color(t.muted),
        );
    }
    for &c in &plot.series {
        let rect = Rect::new(Pos::new(c, r.min.row), Pos::new(c, r.max.row));
        let name = plot.name(c);
        let on = selected == Some(c);
        let mut item = row().w_full().items_center().gap(8.0);
        if single {
            let dot = el()
                .size(14.0, 14.0)
                .center()
                .radius(7.0)
                .border(1.5, if on { t.accent } else { t.faint });
            item = item
                .key(format!("chart-series-{c}"))
                .role("radio")
                .label(format!("{name} · {rect}"))
                .checked(on)
                .h(30.0)
                .px(8.0)
                .radius(6.0)
                .fill(if on { t.accent.alpha(0.10) } else { t.field })
                .child(if on {
                    dot.child(el().size(7.0, 7.0).radius(3.5).fill(t.accent))
                } else {
                    dot
                });
            if preview {
                item = item
                    .disabled(true)
                    .help("Finish editing the data range to change series.");
            } else {
                item = item
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .hover(t.hover)
                    .press(t.press)
                    .on_press(move |s: &mut Canvas, tx: &mut Tx| {
                        if let Some(i) = s.project().chart {
                            s.project_mut().charts[i].series = Some(c);
                            tx.instant();
                        }
                    });
            }
        } else {
            item = item.child(swatch(chart.color(t, plot.p, plot.table, r, c)));
        }
        let item = item
            .child(
                text(name)
                    .font(font(13.0, 500.0))
                    .color(t.text)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate_fade(),
            )
            .child(
                text(rect.to_string())
                    .font(font(12.0, 450.0))
                    .color(t.muted),
            );
        let item = if !single && !preview {
            super::colors::entry(item, plot, chart, c, format!("chart-color-{c}"))
        } else {
            item
        };
        let item = if chart.kind == ChartKind::Column && plot.p.tables[plot.table].pivot.is_none() {
            row()
                .w_full()
                .items_center()
                .gap(6.0)
                .child(item.w(136.0))
                .child(super::series::control(plot, chart, c, preview, t))
        } else {
            item
        };
        list = list.child(item);
        list = list.children(plot.trend_text(chart, c, t));
    }
    if plot.series.is_empty() {
        list = list.child(
            text(if chart.kind == ChartKind::Scatter {
                "No valid numeric pairs"
            } else {
                "No visible numeric values"
            })
            .font(font(12.0, 450.0))
            .color(t.muted),
        );
    }
    if !single && plot.p.tables[plot.table].pivot.is_some() {
        list = list.child(
            text("Series colors aren’t available for pivot charts.")
                .w_full()
                .wrap()
                .font(font(12.0, 450.0))
                .color(t.muted),
        );
    }
    list
}
