//! Linked column charts. A chart owns only a source address and a position.
//! Values, visible rows, series names and units always come from the table.

use super::{Canvas, Project, Table, inspector, names, view};
use crate::engine::refs::{Axis, Corner, Reference};
use crate::engine::{Format, Pos, Rect, Splice, Value, col_name, value};
use crate::theme::{Theme, font};
use rune::{Align, Color, Cursor, Drag, El, Key, KeyEvent, Live, Phase, Tx, col, el, row, text};

pub(super) const SIZE: [f32; 2] = [424.0, 260.0];

pub(super) struct Chart {
    pub(super) table: usize,
    pub(super) range: Rect,
    pub(super) position: Live<[f32; 2]>,
    pub(super) unlinked: bool,
}

impl Chart {
    pub(super) fn new(table: usize, range: Rect, position: [f32; 2]) -> Self {
        Self {
            table,
            range,
            position: Live::new(position),
            unlinked: false,
        }
    }
}

impl Clone for Chart {
    fn clone(&self) -> Self {
        Self {
            position: Live::new(self.position.get()),
            ..*self
        }
    }
}

impl Project {
    pub(super) fn splice_charts(&mut self, target: usize, edit: Splice) {
        let axis = |at| Some(Axis { at, abs: false });
        let corner = |p: Pos| Corner {
            col: axis(p.col),
            row: axis(p.row),
        };
        for chart in self
            .charts
            .iter_mut()
            .filter(|c| c.table == target && !c.unlinked)
        {
            let source = Reference {
                start: corner(chart.range.min),
                end: Some(corner(chart.range.max)),
            };
            if let Some(moved) = source.spliced(edit) {
                chart.range = moved.rect();
            } else {
                // Keep the visual object. Do not silently plot unrelated cells
                // that moved into the deleted range.
                chart.unlinked = true;
                chart.range = Rect::cell(Pos::new(0, 0));
            }
        }
    }
}

fn default_range(table: &Table) -> Rect {
    let mut r = Rect::new(Pos::new(0, 0), Pos::new(table.cols - 1, table.rows - 1));
    // Match the sheet's notion of a closing total for automatic ranges.
    // An explicit selection always includes exactly the rows the user chose.
    if let Some(body) = table.sheet.sort_within(r) {
        r.max.row = body.max.row;
    }
    r
}

impl Canvas {
    pub(super) fn add_chart(&mut self, tx: &mut Tx) {
        self.end_rename(true);
        self.finish(true, tx);
        self.notice = None;
        self.chart_data = None;
        let p = self.project();
        let table = p.selected.first().copied().unwrap_or(p.active.0);
        let range = if p.range().is_single() || !p.selected.is_empty() {
            default_range(&p.tables[table])
        } else {
            p.range()
        };
        // Opening the inspector recenters the world. Place against the
        // narrower viewport now, so the new chart stays on screen.
        let [w, h] = self.viewport;
        let lost = if self.inspector {
            0.0
        } else {
            inspector::WIDTH
        };
        let [x, y] = p.pan.get();
        let dx = (-lost / 2.0).round();
        p.pan_to([x + dx, y]);
        let at = p.place_object(SIZE, [w - lost, h]);
        let [x, y] = p.pan.get();
        p.pan_to([x - dx, y]);
        let p = self.project_mut();
        p.selected.clear();
        p.far = None;
        p.chart = Some(p.charts.len());
        p.charts.push(Chart::new(table, range, at));
        self.inspector = true;
        tx.blur();
        tx.instant();
    }

    pub(super) fn deselect_chart(&mut self) {
        self.chart_data = None;
        if self.project().chart.is_some() {
            self.project_mut().chart = None;
        }
    }

    fn drag_chart(&mut self, i: usize, d: &mut Drag, tx: &mut Tx) {
        if d.phase == Phase::Down {
            self.end_rename(true);
            self.finish(true, tx);
            self.notice = None;
            if self.project().chart != Some(i) {
                self.chart_data = None;
            }
            let p = self.project_mut();
            p.far = None;
            p.selected.clear();
            p.chart = Some(i);
            d.data_xy = p.charts[i].position.get();
            self.drag_origins.push((i, d.data_xy));
            tx.blur();
            tx.instant();
            return;
        }
        let [x, y] = d.data_xy;
        let at = if d.cancelled() {
            [x, y]
        } else {
            [x + d.dx, y + d.dy]
        };
        self.project().charts[i].position.set(at);
        if d.phase == Phase::Up {
            self.drag_origins.clear();
            self.changed();
            tx.instant();
        } else {
            tx.live_only();
        }
    }

    fn edit_chart(&mut self, tx: &mut Tx) {
        let p = self.project();
        let Some(i) = p.chart else { return };
        let chart = &p.charts[i];
        let table_id = chart.table;
        let table = &p.tables[table_id];
        let range = if chart.unlinked {
            default_range(table)
        } else {
            chart.range
        };
        // Reveal the source of a chart moved away from its table.
        let [x, y] = table.position.get();
        let [px, py] = p.pan.get();
        let [w, h] = self.viewport;
        let x = x + px + view::GUTTER + table.x(range.min.col);
        let y =
            y + py + view::TITLE + view::HEAD + view::CELL_H * table.row_slot(range.min.row) as f32;
        if x < 0.0 || x > w - 60.0 || y < 0.0 || y > h - view::CELL_H {
            p.pan_to([px - x + 80.0, py - y + 96.0]);
        }
        self.chart_data = Some((table_id, range));
        self.changed();
        self.notice = None;
        tx.instant();
    }

    pub(super) fn pick_chart_data(
        &mut self,
        i: usize,
        start: Pos,
        end: Pos,
        d: &mut Drag,
        tx: &mut Tx,
    ) -> bool {
        if self.chart_data.is_none() {
            if d.phase == Phase::Down {
                self.deselect_chart();
            }
            return false;
        }
        self.chart_data = (!d.cancelled()).then(|| (i, Rect::new(start, end)));
        self.changed();
        tx.instant();
        true
    }

    fn apply_chart(&mut self, tx: &mut Tx) {
        if let (Some(i), Some((table, range))) = (self.project().chart, self.chart_data.take()) {
            let chart = &mut self.project_mut().charts[i];
            chart.table = table;
            chart.range = range;
            chart.unlinked = false;
        }
        tx.instant();
    }

    fn cancel_chart_preview(&mut self, tx: &mut Tx) {
        self.chart_data = None;
        self.changed();
        tx.instant();
    }

    fn remove_chart(&mut self, tx: &mut Tx) {
        self.chart_data = None;
        let p = self.project_mut();
        if let Some(i) = p.chart.take() {
            p.charts.remove(i);
        }
        tx.instant();
    }

    pub(super) fn chart_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(i) = self.project().chart else {
            return false;
        };
        if ev.mods.ctrl || ev.mods.cmd {
            return false;
        }
        match ev.key {
            Key::Escape if self.chart_data.is_some() => self.cancel_chart_preview(tx),
            Key::Escape => self.deselect_chart(),
            Key::Enter if self.chart_data.is_some() => self.apply_chart(tx),
            Key::Enter => self.edit_chart(tx),
            Key::Backspace | Key::Delete if self.chart_data.is_none() => self.remove_chart(tx),
            _ => {
                let Some((dx, dy)) = crate::grid::arrow(&ev.key) else {
                    return false;
                };
                let step = if ev.mods.shift { 10.0 } else { 1.0 };
                let position = &self.project_mut().charts[i].position;
                let [x, y] = position.get();
                position.set([x + dx as f32 * step, y + dy as f32 * step]);
            }
        }
        tx.instant();
        true
    }
}

pub(super) fn source(s: &Canvas, i: usize) -> Option<(usize, Rect)> {
    let p = s.project();
    if p.chart == Some(i) && s.chart_data.is_some() {
        return s.chart_data;
    }
    let c = &p.charts[i];
    (!c.unlinked).then_some((c.table, c.range))
}

fn color(t: &Theme, r: Rect, c: u32) -> Color {
    t.reference((c - r.min.col) as usize)
}

pub(super) fn highlight(s: &Canvas, i: usize, at: Pos, t: &Theme) -> Option<Color> {
    let (table, r) = s.chart_data?;
    (i == table && r.contains(at) && s.project().tables[i].row_visible(at.row))
        .then(|| color(t, r, at.col))
}

struct Plot<'a> {
    p: &'a Project,
    table: usize,
    range: Rect,
    series: Vec<u32>,
    rows: Vec<u32>,
    min: f64,
    max: f64,
    unit: Format,
}

impl<'a> Plot<'a> {
    fn new(p: &'a Project, table: usize, range: Rect) -> Self {
        let t = &p.tables[table];
        let mut plot = Self {
            p,
            table,
            range,
            series: vec![],
            rows: vec![],
            min: 0.0,
            max: 0.0,
            unit: Format::Auto,
        };
        let mut unit = None;
        let first = range.min.row.max(u32::from(t.sheet.header));
        for row in (first..=range.max.row).filter(|&r| t.row_visible(r)) {
            let mut any = false;
            for col in range.min.col..=range.max.col {
                let at = Pos::new(col, row);
                let Some(n) = plot.number(at) else { continue };
                let format = p.results.format(table, at);
                unit = match unit {
                    Some(previous) if previous != format => Some(Format::Auto),
                    _ => Some(format),
                };
                plot.min = plot.min.min(n);
                plot.max = plot.max.max(n);
                if !plot.series.contains(&col) {
                    plot.series.push(col);
                }
                any = true;
            }
            if any {
                plot.rows.push(row);
            }
        }
        plot.series.sort_unstable();
        plot.unit = unit.unwrap_or_default();
        plot
    }

    fn number(&self, at: Pos) -> Option<f64> {
        // A leading date column labels categories rather than plotting
        // spreadsheet date serials alongside measurements.
        if at.col == self.range.min.col
            && self.range.cols() > 1
            && self.p.results.format(self.table, at) == Format::Date
        {
            return None;
        }
        match self.p.results.value(self.table, at) {
            Value::Num(n) if n.is_finite() => Some(n),
            _ => None,
        }
    }

    fn name(&self, c: u32) -> String {
        if self.p.tables[self.table].sheet.header {
            let name = self.p.results.display(self.table, Pos::new(c, 0));
            if !name.is_empty() {
                return name;
            }
        }
        format!("Column {}", col_name(c))
    }

    fn category(&self, row: u32) -> String {
        let c = self.range.min.col;
        if !self.series.contains(&c) {
            let name = self.p.results.display(self.table, Pos::new(c, row));
            if !name.is_empty() {
                return name;
            }
        }
        (row + 1).to_string()
    }

    fn tick(&self, n: f64) -> String {
        if self.unit == Format::Percent && (n * 100.0).is_finite() {
            return format!("{}%", value::general(n * 100.0, 3));
        }
        let prefix = if self.unit == Format::Currency {
            "$"
        } else {
            ""
        };
        let (digits, suffix) = match n.abs() {
            x if x >= 1e9 => (n / 1e9, "B"),
            x if x >= 1e6 => (n / 1e6, "M"),
            x if x >= 1e3 => (n / 1e3, "k"),
            _ => (n, ""),
        };
        format!("{prefix}{}{suffix}", value::general(digits, 3))
    }

    fn draw(&self, mut card: El, t: &Theme, i: usize) -> El {
        if self.series.is_empty() {
            return message(card, t, "Choose cells with visible numbers");
        }
        let mut legend = row().absolute(16.0, 41.0).items_center().gap(14.0);
        for &c in self.series.iter().take(3) {
            legend = legend.child(
                row()
                    .items_center()
                    .gap(6.0)
                    .child(swatch(color(t, self.range, c)))
                    .child(
                        text(self.name(c))
                            .max_w(88.0)
                            .truncate_fade()
                            .font(font(12.0, 500.0))
                            .color(t.text),
                    ),
            );
        }
        if self.series.len() > 3 {
            legend = legend.child(
                text(format!("+{}", self.series.len() - 3))
                    .font(font(12.0, 500.0))
                    .color(t.muted),
            );
        }
        card = card.child(legend);

        // Scale before subtracting to keep finite values at either end of
        // the f64 range from overflowing the axis span.
        let magnitude = self.max.max(-self.min);
        let scale = if magnitude == 0.0 { 1.0 } else { magnitude };
        let high = if magnitude == 0.0 {
            1.0
        } else {
            self.max / scale
        };
        let low = self.min / scale;
        let y = |n: f64| 75.0 + ((high - n / scale) / (high - low)) as f32 * 145.0;
        let baseline = y(0.0);
        let width = SIZE[0] - 78.0;
        for step in 0..=4 {
            let n = (high * (4 - step) as f64 + low * step as f64) * 0.25 * scale;
            if (y(n) - baseline).abs() < 14.0 {
                continue;
            }
            card = card
                .child(el().absolute(62.0, y(n)).size(width, 1.0).fill(t.line))
                .child(tick_label(self.tick(n), y(n), t));
        }
        card = card
            .child(el().absolute(62.0, baseline).size(width, 1.0).fill(t.faint))
            .child(tick_label("0".to_owned(), baseline, t));
        let group = width / self.rows.len() as f32;
        let step = (group * 0.76 / self.series.len() as f32).min(50.0);
        let stride = (44.0 / group).ceil().max(1.0) as usize;
        for (k, &r) in self.rows.iter().enumerate() {
            let category = self.category(r);
            let mid = 62.0 + (k as f32 + 0.5) * group;
            let start = mid - step * self.series.len() as f32 / 2.0;
            for (j, &c) in self.series.iter().enumerate() {
                let at = Pos::new(c, r);
                let Some(n) = self.number(at) else { continue };
                let val = self.p.results.display(self.table, at);
                let label = format!("{category} · {} · {val}", self.name(c));
                card = card.child(
                    el().key(format!("chart-{i}-bar-{at}"))
                        .absolute(start + (j as f32 + 0.06) * step, y(n).min(baseline))
                        .size(0.88 * step, (y(n) - baseline).abs())
                        .fill(color(t, self.range, c))
                        .radius(2.0_f32.min(step * 0.25))
                        .label(label.clone())
                        .help(label),
                );
            }
            if k % stride == 0 {
                let w = stride as f32 * group - 4.0;
                card = card.child(
                    text(category)
                        .absolute((mid - w / 2.0).clamp(48.0, SIZE[0] - w - 6.0), 229.0)
                        .size(w, 18.0)
                        .align(Align::Center)
                        .truncate_fade()
                        .color(t.muted)
                        .font(font(11.0, 450.0)),
                );
            }
        }
        card
    }
}

fn swatch(ink: Color) -> El {
    el().size(9.0, 9.0).radius(2.5).fill(ink)
}

fn tick_label(label: String, y: f32, t: &Theme) -> El {
    text(label)
        .absolute(4.0, y - 8.0)
        .size(51.0, 16.0)
        .align_y(Align::Center)
        .align(Align::End)
        .truncate_fade()
        .font(font(11.0, 450.0))
        .color(t.muted)
}

fn message(card: El, t: &Theme, label: &str) -> El {
    card.child(
        text(label)
            .absolute(16.0, 118.0)
            .size(SIZE[0] - 32.0, 22.0)
            .align(Align::Center)
            .font(font(14.0, 500.0))
            .color(t.muted),
    )
}

pub(super) fn views(s: &Canvas, t: &Theme) -> Vec<El> {
    let p = s.project();
    (0..p.charts.len())
        .filter(|&i| p.chart != Some(i))
        .chain(p.chart)
        .map(|i| {
            let source = source(s, i);
            let title = source.map_or("Column chart", |(table, _)| &p.tables[table].name);
            let selected = p.chart == Some(i);
            let card = el()
                .key(format!("chart-{i}"))
                .absolute(0.0, 0.0)
                .live_offset(&p.charts[i].position)
                .size(SIZE[0], SIZE[1])
                .radius(10.0)
                .shadow(2.0, 12.0, t.shadow)
                .fill(t.bg)
                .cursor(Cursor::Grab)
                .border(
                    if selected { 2.0 } else { 1.0 },
                    if selected { t.accent } else { t.edge },
                )
                .on_drag(move |s: &mut Canvas, d, tx| s.drag_chart(i, d, tx))
                .child(
                    text(title.to_owned())
                        .key(format!("chart-{i}-title"))
                        .absolute(16.0, 12.0)
                        .size(SIZE[0] - 32.0, 22.0)
                        .font(font(16.0, 650.0))
                        .color(t.text)
                        .truncate_fade(),
                );
            match source {
                Some((table, r)) => Plot::new(p, table, r).draw(card, t, i),
                None => message(card, t, "Source deleted. Choose a new data range."),
            }
        })
        .collect()
}

fn button(t: &Theme, key: &'static str, label: &'static str, ink: Color) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .h(26.0)
        .px(10.0)
        .radius(6.0)
        .center()
        .fill(ink.alpha(0.09))
        .hover(t.hover)
        .press(t.press)
        .child(text(label).font(font(12.0, 560.0)).color(ink))
}

pub(super) fn chart_bar(s: &Canvas, t: &Theme) -> El {
    let p = s.project();
    let description = source(s, p.chart.unwrap()).map_or_else(
        || "Choose a new data range".to_owned(),
        |(i, r)| format!("{}{r}", names::qualifier(&p.tables[i].name)),
    );
    let base = row()
        .w_full()
        .h(36.0)
        .px(14.0)
        .items_center()
        .gap(12.0)
        .child(
            text(if s.chart_data.is_some() {
                "Chart data"
            } else {
                "Column chart"
            })
            .font(font(12.0, 550.0))
            .color(t.accent),
        )
        .child(el().size(1.0, 16.0).fill(t.edge))
        .child(
            text(description)
                .font(font(13.0, 450.0))
                .color(t.text)
                .grow(1.0)
                .min_w(0.0)
                .truncate_fade(),
        );
    if s.chart_data.is_some() {
        base.child(
            button(t, "chart-cancel", "Cancel", t.text).on_press(Canvas::cancel_chart_preview),
        )
        .child(button(t, "chart-apply", "Done", t.accent).on_press(Canvas::apply_chart))
    } else {
        base.child(button(t, "chart-edit", "Edit Data", t.accent).on_press(Canvas::edit_chart))
            .child(button(t, "chart-delete", "Remove", t.danger).on_press(Canvas::remove_chart))
    }
}

pub(super) fn controls(s: &Canvas, t: &Theme) -> El {
    let p = s.project();
    let mut section = col()
        .w_full()
        .gap(10.0)
        .child(text("Column chart").font(font(13.0, 600.0)).color(t.text));
    if s.chart_data.is_some() {
        section = section
            .child(
                text("Drag across cells in one table to choose new data.")
                    .w_full()
                    .wrap()
                    .font(font(12.0, 450.0))
                    .color(t.muted),
            )
            .child(
                button(t, "chart-inspector-apply", "Done", t.accent).on_press(Canvas::apply_chart),
            );
    } else {
        section = section.child(
            button(t, "chart-inspector-edit", "Edit Data", t.accent).on_press(Canvas::edit_chart),
        );
    }
    if let Some((table, r)) = source(s, p.chart.unwrap()) {
        let plot = Plot::new(p, table, r);
        section = section
            .child(el().w_full().h(1.0).my(6.0).fill(t.edge))
            .child(text("Data series").font(font(12.0, 550.0)).color(t.muted));
        for &c in &plot.series {
            let rect = Rect::new(Pos::new(c, r.min.row), Pos::new(c, r.max.row));
            section = section.child(
                row()
                    .w_full()
                    .items_center()
                    .gap(8.0)
                    .child(swatch(color(t, r, c)))
                    .child(
                        text(plot.name(c))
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
                    ),
            );
        }
        if plot.series.is_empty() {
            section = section.child(
                text("No visible numeric values")
                    .font(font(12.0, 450.0))
                    .color(t.muted),
            );
        }
    }
    if s.chart_data.is_none() {
        section = section
            .child(el().w_full().h(1.0).my(6.0).fill(t.edge))
            .child(
                button(t, "chart-inspector-delete", "Remove Chart", t.danger)
                    .on_press(Canvas::remove_chart),
            );
    }
    section
}
