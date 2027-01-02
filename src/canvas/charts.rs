//! Linked charts. The card and data selection stay in place when its type changes.
//! Values, visible rows, series names and units always come from the table.

mod axis;
pub(super) mod bounds;
mod cartesian;
mod colors;
pub(super) mod curves;
pub(super) mod legend;
mod menu;
mod picker;
mod radial;
mod resize;
mod scatter;
mod series;
mod steps;
mod temporal;
mod ticks;
mod titles;
pub(super) mod trend;
pub(super) mod words;

use super::{
    Canvas, Project, Rename, Table, commands::Press, images, inspector, names, spoken::At,
};
use crate::engine::refs::{Axis, Corner, Reference};
use crate::engine::{Format, Pos, Rect, Splice, Style, Tint, Value, col_name, value};
use crate::theme::{Theme, font};
use rune::{Align, Color, Cursor, El, Key, KeyEvent, Live, Phase, Tx, col, el, row, text};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub(super) use resize::{Grips, handles};

pub(super) const SIZE: [f32; 2] = [424.0, 260.0];
pub(super) const MIN_SIZE: [f32; 2] = [300.0, 210.0];
pub(super) const MAX_SIZE: [f32; 2] = [8192.0; 2];
const NONE_POSITIVE: &str = "A logarithmic axis needs values above zero";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum ChartKind {
    #[default]
    Column,
    Bar,
    Line,
    Area,
    Scatter,
    Pie,
    Donut,
    /// No chart at all, but words that are placed like one.
    Text,
    /// Curves of math functions, without any cells.
    Function,
    /// A picture from a file, placed like a chart.
    Image,
}

impl ChartKind {
    fn radial(self) -> bool {
        matches!(self, Self::Pie | Self::Donut)
    }

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Column => "Column chart",
            Self::Bar => "Bar chart",
            Self::Line => "Line chart",
            Self::Area => "Area chart",
            Self::Scatter => "Scatter chart",
            Self::Pie => "Pie chart",
            Self::Donut => "Donut chart",
            Self::Text => "Text",
            Self::Function => "Function plot",
            Self::Image => "Image",
        }
    }
}

pub(super) struct Chart {
    pub(super) id: uuid::Uuid,
    pub(super) locked: bool,
    pub(super) shape: Option<super::shapes::Spec>,
    pub(super) kind: ChartKind,
    // Absolute source column for pie and donut. Switching back to a
    // multi-series type keeps this preference without narrowing the range.
    pub(super) series: Option<u32>,
    pub(super) table: usize,
    pub(super) range: Rect,
    /// It shows all columns or all rows of a pivot table, and so it does when there are more.
    pub(super) whole: [bool; 2],
    /// Category columns retained when a pivot becomes an ordinary table.
    pub(super) pivot_labels: Option<Vec<u32>>,
    pub(super) position: Live<[f32; 2]>,
    pub(super) size: [f32; 2],
    pub(super) unlinked: bool,
    /// Its own title, or the table or canvas name. The words of a text box.
    pub(super) title: Option<String>,
    /// How the words of a text box look.
    pub(super) style: Style,
    /// The series stand on top of each other.
    pub(super) stacked: bool,
    pub(super) legend: bool,
    pub(super) legend_position: legend::Position,
    pub(super) grid_lines: bool,
    pub(super) steps: Option<u8>,
    pub(super) bounds: [Option<f64>; 2],
    /// Whether equal ratios take equal room along x, only for scatter charts, and along the values.
    pub(super) logarithmic: [bool; 2],
    pub(super) axis_titles: [Option<String>; 2],
    pub(super) colors: BTreeMap<u32, Tint>,
    pub(super) line_series: BTreeSet<u32>,
    /// Columns within the range that it doesn’t show.
    pub(super) left_out: BTreeSet<u32>,
    pub(super) trend: bool,
    pub(super) trend_details: bool,
    /// Every mark has its value beside it.
    pub(super) values: bool,
    pub(super) plot: Option<curves::Curves>,
    pub(super) image: Option<images::Image>,
}

impl Chart {
    pub(super) fn new(table: usize, range: Rect, position: [f32; 2]) -> Self {
        Self {
            id: uuid::Uuid::new_v4(),
            locked: false,
            shape: None,
            kind: ChartKind::default(),
            series: None,
            table,
            range,
            whole: [false; 2],
            pivot_labels: None,
            position: Live::new(position),
            size: SIZE,
            unlinked: false,
            title: None,
            style: Style::default(),
            stacked: false,
            legend: true,
            legend_position: legend::Position::Top,
            grid_lines: true,
            steps: None,
            bounds: [None; 2],
            logarithmic: [false; 2],
            axis_titles: [None, None],
            colors: BTreeMap::new(),
            line_series: BTreeSet::new(),
            left_out: BTreeSet::new(),
            trend: false,
            trend_details: false,
            values: false,
            plot: None,
            image: None,
        }
    }

    /// Keeps the visual object after its cells are deleted. It must not silently plot
    /// unrelated cells that take their place.
    pub(super) fn unlink(&mut self) {
        self.unlinked = true;
        self.series = None;
        self.pivot_labels = None;
        self.colors.clear();
        self.line_series.clear();
        self.left_out.clear();
        self.table = 0;
        self.range = Rect::cell(Pos::new(0, 0));
    }

    // Like Table::same, name every field.
    pub(super) fn same(&self, other: &Self) -> bool {
        let Self {
            id,
            locked,
            shape,
            kind,
            series,
            table,
            range,
            whole,
            pivot_labels,
            position,
            size,
            unlinked,
            title,
            style,
            stacked,
            legend,
            legend_position,
            grid_lines,
            steps,
            bounds,
            logarithmic,
            axis_titles,
            colors,
            line_series,
            left_out,
            trend,
            trend_details,
            values,
            plot,
            image,
        } = self;
        (*id, *kind, *series, *table) == (other.id, other.kind, other.series, other.table)
            && *locked == other.locked
            && *shape == other.shape
            && (*range, *whole) == (other.range, other.whole)
            && *pivot_labels == other.pivot_labels
            && position.get() == other.position.get()
            && *size == other.size
            && *unlinked == other.unlinked
            && (title, plot, image) == (&other.title, &other.plot, &other.image)
            && *style == other.style
            && (*stacked, *legend, *values) == (other.stacked, other.legend, other.values)
            && *grid_lines == other.grid_lines
            && *steps == other.steps
            && (*bounds, *logarithmic) == (other.bounds, other.logarithmic)
            && *axis_titles == other.axis_titles
            && *colors == other.colors
            && *line_series == other.line_series
            && *left_out == other.left_out
            && *legend_position == other.legend_position
            && (*trend, *trend_details) == (other.trend, other.trend_details)
    }

    /// Which axes are logarithmic. Values that stand on each other can't be read on one.
    pub(super) fn logs(&self) -> [bool; 2] {
        let scatter = self.kind == ChartKind::Scatter;
        let stacked = self.stacked && self.kind.stacks();
        [
            self.logarithmic[0] && scatter,
            self.logarithmic[1] && bounds::supported(self.kind) && !stacked,
        ]
    }

    pub(super) fn set_logarithmic(&mut self, axis: usize, on: bool) {
        self.logarithmic[axis] = on;
        if axis == 1 && on {
            self.stacked = false;
            self.bounds = self.bounds.map(|n| n.filter(|n| *n > 0.0));
        }
    }

    /// What it is called without a title and a table to be named after.
    fn own_name(&self) -> &str {
        let image = self.image.as_ref().and_then(|image| image.stem());
        image.unwrap_or(self.kind.title())
    }

    fn series_in(&self, table: usize, range: Rect) -> Option<u32> {
        self.series
            .filter(|col| self.table == table && (range.min.col..=range.max.col).contains(col))
    }

    pub(super) fn set_source(&mut self, table: usize, range: Rect, whole: [bool; 2]) {
        if (self.table, self.range) != (table, range) {
            self.pivot_labels = None;
            self.left_out.clear();
        }
        self.series = self.series_in(table, range);
        self.colors
            .retain(|col, _| self.table == table && (range.min.col..=range.max.col).contains(col));
        self.line_series
            .retain(|col| self.table == table && (range.min.col..=range.max.col).contains(col));
        (self.table, self.range, self.whole, self.unlinked) = (table, range, whole, false);
    }

    /// How it reads these cells, as far as that is about the ones it has now.
    fn reads(&self, table: usize, range: Rect) -> Reads<'_> {
        match (self.table, self.range) == (table, range) {
            true => Reads {
                labels: self.pivot_labels.as_deref(),
                left_out: Some(&self.left_out),
            },
            false => Reads::default(),
        }
    }

    /// Its cells as someone would write them: `A1:A6, D1:D6` if it leaves out those between them.
    pub(super) fn address(&self, table: usize, range: Rect) -> String {
        let reads = self.reads(table, range);
        let cols: Vec<_> = (range.min.col..=range.max.col)
            .filter(|&col| reads.shows(col))
            .collect();
        let parts = cols.chunk_by(|a, b| a + 1 == *b).map(|part| {
            let (first, last) = (part[0], part[part.len() - 1]);
            Rect::new(
                Pos::new(first, range.min.row),
                Pos::new(last, range.max.row),
            )
            .to_string()
        });
        parts.collect::<Vec<_>>().join(", ")
    }

    pub(super) fn color(
        &self,
        t: &Theme,
        p: &Project,
        table: usize,
        range: Rect,
        column: u32,
    ) -> Color {
        self.colors
            .get(&column)
            .filter(|_| self.table == table && p.tables[table].pivot.is_none())
            .map_or_else(|| color(t, range, column), |&tint| t.ink(tint))
    }
}

impl Clone for Chart {
    fn clone(&self) -> Self {
        Self {
            position: Live::new(self.position.get()),
            title: self.title.clone(),
            axis_titles: self.axis_titles.clone(),
            plot: self.plot.clone(),
            image: self.image.clone(),
            pivot_labels: self.pivot_labels.clone(),
            colors: self.colors.clone(),
            line_series: self.line_series.clone(),
            left_out: self.left_out.clone(),
            ..*self
        }
    }
}

/// Where a range goes when rows or columns are added or deleted, if anything is left of it.
pub(super) fn moved(range: Rect, edit: Splice) -> Option<Rect> {
    let axis = |at| Some(Axis { at, abs: false });
    let corner = |p: Pos| Corner {
        col: axis(p.col),
        row: axis(p.row),
    };
    let range = Reference {
        start: corner(range.min),
        end: Some(corner(range.max)),
    };
    range.spliced(edit).map(|moved| moved.rect())
}

impl ChartKind {
    /// Whether several series can stand on top of each other.
    fn stacks(self) -> bool {
        matches!(self, Self::Column | Self::Bar | Self::Area)
    }
}

impl Project {
    pub(super) fn place_chart(&mut self, c: Chart, viewport: [f32; 2]) -> usize {
        let mut room = c.size;
        if c.kind == ChartKind::Text {
            room[1] = room[1].max(140.0);
        }
        c.position.set(self.place_object(room, viewport));
        let i = self.charts.len();
        self.push_chart(c);
        i
    }

    pub(super) fn chart_title(&self, i: usize) -> String {
        let chart = &self.charts[i];
        let table = self.tables.get(chart.table).filter(|_| !chart.unlinked);
        let named = || match (&chart.plot, chart.shape) {
            (Some(plot), _) => plot.title(),
            (None, Some(shape)) => shape.kind.title().into(),
            (None, None) => table
                .map_or(chart.own_name(), |_| self.chart_table_name(chart.table))
                .into(),
        };
        chart.title.clone().unwrap_or_else(named)
    }

    fn chart_table_name(&self, i: usize) -> &str {
        let name = &self.tables[i].name;
        if self.tables.len() == 1 && name == "Table1" {
            &self.name
        } else {
            name
        }
    }

    pub(super) fn splice_charts(&mut self, target: usize, edit: Splice) {
        for chart in self
            .charts
            .iter_mut()
            .filter(|c| c.table == target && !c.unlinked)
        {
            if let Some(moved) = moved(chart.range, edit) {
                chart.range = moved;
                if edit.cols {
                    chart.series = chart.series.and_then(|c| edit.moved(c));
                    if let Some(labels) = &mut chart.pivot_labels {
                        *labels = labels.iter().filter_map(|&c| edit.moved(c)).collect();
                    }
                    chart.colors = std::mem::take(&mut chart.colors)
                        .into_iter()
                        .filter_map(|(col, tint)| edit.moved(col).map(|col| (col, tint)))
                        .collect();
                    for cols in [&mut chart.line_series, &mut chart.left_out] {
                        let moved = std::mem::take(cols).into_iter();
                        *cols = moved.filter_map(|col| edit.moved(col)).collect();
                    }
                }
            } else {
                chart.unlink();
            }
        }
    }
}

pub(super) fn default_range(table: &Table) -> Rect {
    let mut r = Rect::new(Pos::new(0, 0), Pos::new(table.cols - 1, table.rows - 1));
    if table.pivot.is_some() {
        // Totals would dwarf the groups they are made of.
        let [cols, rows] = table.groups();
        let end = if table.header_col {
            rows[1]
        } else {
            table.rows
        };
        r.max = Pos::new(cols[1] - 1, end.saturating_sub(1));
        return r;
    }
    // Match the sheet's notion of a closing total for automatic ranges.
    // An explicit selection always includes exactly the rows the user chose.
    if table.footer {
        return r;
    }
    if let Some(total) = table.closing_row() {
        r.max.row = total.saturating_sub(1);
    } else if let Some(body) = table.sort_within(r) {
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
        let (parts, taken) = (p.ranges(), p.taken(true));
        // It has one range, and can leave out columns of it.
        let hull = Rect::new(parts[0].min, parts[parts.len() - 1].max);
        let cols = hull.min.col..=hull.max.col;
        let left_out: BTreeSet<_> = cols.filter(|col| !taken(*col)).collect();
        if parts.len() > 1 && (left_out.is_empty() || p.in_pivot()) {
            let why = "Only columns of an ordinary table can be apart in a chart.";
            return self.refuse(why, tx);
        }
        let table = p.selected.first().copied().unwrap_or(p.active.0);
        let left_out = match p.selected.is_empty() {
            true => left_out,
            false => BTreeSet::new(),
        };
        let range = if p.one_cell() || !p.selected.is_empty() {
            default_range(&p.tables[table])
        } else {
            hull
        };
        // The inspector opens and takes some of the room.
        let [w, h] = self.world_viewport();
        let lost = if self.inspector {
            0.0
        } else {
            inspector::WIDTH / p.zoom
        };
        let p = self.project_mut();
        p.selected.clear();
        p.far = None;
        let mut chart = Chart::new(table, range, [0.0; 2]);
        chart.whole = p.tables[table].covered(range);
        chart.left_out = left_out;
        p.chart = Some(p.place_chart(chart, [w - lost, h]));
        self.inspector = true;
        tx.blur();
        tx.instant();
    }

    pub(super) fn deselect_chart(&mut self, tx: &mut Tx) {
        self.project_mut().mixed.clear();
        self.end_text(tx);
        self.chart_data = None;
        if self.project().chart.is_some() {
            self.project_mut().chart = None;
        }
    }

    pub(in crate::canvas) fn edit_chart(&mut self, tx: &mut Tx) {
        if self.refuse_locked(self.project().locked_selection(), tx) {
            return;
        }
        if self.project().curves().is_some() {
            self.edit_plot(tx);
            return;
        }
        if self.project().image().is_some() {
            self.edit_image(tx);
            return;
        }
        self.project_mut().leave_overview();
        let p = self.project();
        let Some(i) = p.chart else { return };
        if let Some((table, range)) = self.chart_data {
            if !p.has_cells((table, range)) {
                self.refuse("This data range isn’t there any more.", tx);
                return;
            }
            self.reveal_cell(table, range.min);
            self.changed();
            self.notice = None;
            tx.instant();
            return;
        }
        let chart = &p.charts[i];
        let table_id = chart.table;
        let table = &p.tables[table_id];
        let range = if chart.unlinked {
            default_range(table)
        } else {
            chart.range
        };
        self.reveal_cell(table_id, range.min);
        self.chart_data = Some((table_id, range));
        self.changed();
        self.notice = None;
        tx.instant();
    }

    pub(super) fn pick_chart_data(&mut self, i: usize, range: Rect, d: Press, tx: &mut Tx) -> bool {
        if self.chart_data.is_none() {
            if d.phase == Phase::Down {
                self.deselect_chart(tx);
            }
            return false;
        }
        self.chart_data = (!d.cancelled).then_some((i, range));
        self.changed();
        tx.instant();
        true
    }

    pub(in crate::canvas) fn apply_chart(&mut self, tx: &mut Tx) {
        if self.refuse_locked(self.project().locked_selection(), tx) {
            return;
        }
        let data = self.chart_data.take();
        let data = data.filter(|data| self.project().has_cells(*data));
        if let (Some(i), Some((table, range))) = (self.project().chart, data) {
            let p = self.project_mut();
            let whole = p.tables[table].covered(range);
            let chart = &mut p.charts[i];
            chart.set_source(table, range, whole);
        }
        tx.instant();
    }

    fn cancel_chart_preview(&mut self, tx: &mut Tx) {
        self.chart_data = None;
        self.changed();
        tx.instant();
    }

    pub(super) fn add_chart_of(&mut self, kind: ChartKind, tx: &mut Tx) {
        let before = self.project().charts.len();
        self.add_chart(tx);
        let added = self.project_mut().charts.get_mut(before);
        if let Some(chart) = added {
            chart.kind = kind;
        }
    }

    pub(super) fn remove_chart(&mut self, tx: &mut Tx) {
        if !self.project().mixed.is_empty() {
            self.delete_mixed(tx);
            return;
        }
        if self.refuse_locked(self.project().locked_selection(), tx) {
            return;
        }
        // Axis titles are canceled; other edits are kept for Undo.
        self.end_rename(!matches!(self.renaming, Some(Rename::AxisTitle(..))));
        self.end_text(tx);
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
        if ev.key != Key::Escape && self.refuse_locked(self.project().charts[i].locked, tx) {
            return true;
        }
        match ev.key {
            Key::Text(ref key) if key == " " && !ev.mods.alt => {
                let id = self.project().charts[i].id;
                return self.step_series(id, !ev.mods.shift, tx);
            }
            Key::Enter if self.project().words().is_some() => self.edit_text(tx),
            Key::Enter if self.project().curves().is_some() => self.edit_plot(tx),
            Key::Escape if self.chart_data.is_some() => self.cancel_chart_preview(tx),
            Key::Escape => self.deselect_chart(tx),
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
                let at = [x + dx as f32 * step, y + dy as f32 * step];
                position.set(at.map(|v| v.max(0.0)));
            }
        }
        tx.instant();
        true
    }

    fn can_step_series(&self, i: usize) -> bool {
        let p = self.project();
        let chart = &p.charts[i];
        p.chart == Some(i)
            && p.mixed.is_empty()
            && p.selected.is_empty()
            && chart.kind.radial()
            && !chart.locked
            && !chart.unlinked
            && self.chart_data.is_none()
            && self.renaming.is_none()
            && p.zoom >= super::layout::GRID_ZOOM
            && p.tables.get(chart.table).is_some_and(|t| t.pivot.is_none())
    }

    fn step_series(&mut self, id: uuid::Uuid, next: bool, tx: &mut Tx) -> bool {
        let p = self.project();
        let Some(i) = p.chart else { return false };
        let chart = &p.charts[i];
        if chart.id != id || self.command_blocked() || !self.can_step_series(i) {
            return false;
        }
        let plot = Plot::of(p, chart, chart.kind);
        let Some([before, _, after]) = plot.adjacent_series(chart) else {
            return false;
        };
        let column = if next { after } else { before };
        let name = plot.name(column);
        self.project_mut().charts[i].series = Some(column);
        tx.announce(format!("Showing {name}"), rune::LiveRegion::Polite);
        tx.instant();
        true
    }
}

pub(super) fn source(s: &Canvas, i: usize) -> Option<(usize, Rect)> {
    let p = s.project();
    let c = &p.charts[i];
    let data = if p.chart == Some(i) && s.chart_data.is_some() {
        s.chart_data
    } else {
        (!c.unlinked).then_some((c.table, c.range))
    };
    data.filter(|(table, _)| *table < p.tables.len())
}

pub(super) fn title(s: &Canvas, i: usize) -> &str {
    let p = s.project();
    let chart = &p.charts[i];
    chart.title.as_deref().unwrap_or_else(|| {
        chart.shape.map_or_else(
            || source(s, i).map_or(chart.own_name(), |(table, _)| p.chart_table_name(table)),
            |s| s.kind.title(),
        )
    })
}

fn color(t: &Theme, r: Rect, c: u32) -> Color {
    t.reference((c - r.min.col) as usize)
}

// Resolve a pie's source once per table, rather than once for every cell.
pub(super) fn highlights<'a>(
    s: &'a Canvas,
    i: usize,
    t: &'a Theme,
) -> impl Fn(Pos) -> Option<Color> + 'a {
    let p = s.project();
    let source = s.chart_data.filter(|&(table, _)| table == i);
    let slices = source.and_then(|(_, range)| {
        let chart = &p.charts[p.chart?];
        if !chart.kind.radial() {
            return None;
        }
        let plot = Plot::for_kind(p, i, range, chart.kind, chart.reads(i, range));
        let column = plot.radial_column(chart)?;
        let labels = !plot.series.contains(&range.min.col) || plot.date_labels;
        Some((column, labels, plot.slice_colors(column, t)))
    });
    let chart = p.chart.and_then(|i| p.charts.get(i));
    let reads = chart
        .zip(source)
        .map(|(chart, (_, range))| chart.reads(i, range));
    let reads = reads.unwrap_or_default();
    move |at: Pos| {
        let (_, range) = source?;
        if !range.contains(at) || !p.tables[i].row_visible(at.row) || !reads.shows(at.col) {
            return None;
        }
        if let Some((column, labels, colors)) = &slices {
            if at.col == *column || (*labels && at.col == range.min.col) {
                return Some(colors[at.row as usize].unwrap_or(t.faint));
            }
            return None;
        }
        Some(chart.map_or_else(
            || color(t, range, at.col),
            |chart| chart.color(t, p, i, range, at.col),
        ))
    }
}

/// What the numbers in a range don’t say about how a chart shows them.
#[derive(Clone, Copy, Default)]
struct Reads<'a> {
    labels: Option<&'a [u32]>,
    left_out: Option<&'a BTreeSet<u32>>,
}

impl Reads<'_> {
    fn shows(&self, col: u32) -> bool {
        self.left_out.is_none_or(|out| !out.contains(&col))
    }
}

struct Plot<'a> {
    p: &'a Project,
    table: usize,
    range: Rect,
    series: Vec<u32>,
    rows: Vec<u32>,
    categories: Vec<String>,
    labels: Option<&'a [u32]>,
    min: f64,
    max: f64,
    unit: Format,
    /// Whether only values above zero count, along x and along the values.
    positive: [bool; 2],
    x: Option<u32>,
    dates: bool,
    date_labels: bool,
    kind: ChartKind,
}

pub(super) fn numeric_series(p: &Project, c: &Chart) -> Vec<u32> {
    // Explicit Values choices include temporal columns, too.
    Plot::of(p, c, ChartKind::Pie).series
}

pub(super) fn shown_series(p: &Project, c: &Chart) -> Option<u32> {
    Plot::of(p, c, c.kind).radial_column(c)
}

pub(super) struct CategorySource {
    pub(super) categories: Rect,
    pub(super) amounts: Rect,
    pub(super) slices: Option<Vec<Color>>,
}

/// Excel must be able to link to exactly the categories and amounts shown.
pub(super) fn category_source(p: &Project, c: &Chart, theme: &Theme) -> Option<CategorySource> {
    if c.unlinked
        || c.stacked
        || c.trend
        || c.values
        || c.logs()[1]
        || c.steps.is_some()
        || c.bounds != [None; 2]
        || c.axis_titles.iter().any(Option::is_some)
        || !c.line_series.is_empty()
        || !c.left_out.is_empty()
        || c.pivot_labels.is_some()
    {
        return None;
    }
    let t = p.tables.get(c.table)?;
    let r = c.range;
    if t.pivot.is_some()
        || t.failed
        || t.categorized()
        || !t.sheet.header
        || !t.row_visible(0)
        || r.max.col >= t.cols
        || r.max.row >= t.rows
        || r.cols() < 2
        || t.hides(r)
        || (r.min.row..=r.max.row).any(|row| !t.row_shown(row))
        || t.merges.touching(r).next().is_some()
    {
        return None;
    }
    let plot = Plot::of(p, c, c.kind);
    let (first, last) = (*plot.rows.first()?, *plot.rows.last()?);
    if t.is_footer(last)
        || !plot.rows.iter().copied().eq(first..=last)
        || !plot.series.iter().copied().eq(r.min.col + 1..=r.max.col)
    {
        return None;
    }
    let columns = |a, b| Rect::new(Pos::new(a, first), Pos::new(b, last));
    let (amounts, slices) = if c.kind.radial() {
        // Each row must have its own positive slice, not a share of Other.
        if plot.rows.len() > radial::LIMIT {
            return None;
        }
        let col = plot.radial_column(c)?;
        let colors = plot.slice_colors(col, theme);
        let slices = (first..=last)
            .map(|row| colors[row as usize])
            .collect::<Option<Vec<_>>>()?;
        (columns(col, col), Some(slices))
    } else {
        (columns(r.min.col + 1, r.max.col), None)
    };
    Some(CategorySource {
        categories: columns(r.min.col, r.min.col),
        amounts,
        slices,
    })
}

pub(super) fn has_numbers(p: &Project, c: &Chart) -> bool {
    let plot = Plot::of(p, c, c.kind);
    if matches!(c.kind, ChartKind::Pie | ChartKind::Donut) {
        let Some(col) = plot.radial_column(c) else {
            return false;
        };
        plot.rows
            .iter()
            .any(|r| plot.number(Pos::new(col, *r)).is_some_and(|n| n > 0.0))
    } else {
        plot.rows.iter().any(|r| {
            plot.series
                .iter()
                .any(|col| plot.number(Pos::new(*col, *r)).is_some())
        })
    }
}

/// The rows a chart of these cells would show.
#[cfg(test)]
pub(super) fn plotted(p: &Project, table: usize, range: Rect) -> Vec<u32> {
    Plot::new(p, table, range).rows
}

#[cfg(test)]
pub(super) fn categories(p: &Project, i: usize) -> Vec<String> {
    let c = &p.charts[i];
    let plot = Plot::of(p, c, c.kind);
    plot.rows.iter().map(|&row| plot.category(row)).collect()
}

/// Where the values of these cells go on the axis.
#[cfg(test)]
pub(super) fn spans(
    p: &Project,
    table: usize,
    range: Rect,
    kind: ChartKind,
    stacked: bool,
) -> Vec<Vec<Option<(f64, f64)>>> {
    let plot = Plot::new(p, table, range);
    let rows: Vec<_> = (range.min.row..=range.max.row).collect();
    let scale = plot.largest([None; 2]);
    let mut spans = plot.spans(&rows, kind, stacked, scale);
    for (from, to) in spans.iter_mut().flatten().flatten() {
        (*from, *to) = (*from * scale, *to * scale);
    }
    spans
}

impl<'a> Plot<'a> {
    #[cfg(test)]
    fn new(p: &'a Project, table: usize, range: Rect) -> Self {
        Self::for_kind(p, table, range, ChartKind::Column, Reads::default())
    }

    fn of(p: &'a Project, c: &'a Chart, kind: ChartKind) -> Self {
        Self::for_kind(p, c.table, c.range, kind, c.reads(c.table, c.range))
    }

    fn for_kind(
        p: &'a Project,
        table: usize,
        range: Rect,
        kind: ChartKind,
        reads: Reads<'a>,
    ) -> Self {
        let t = &p.tables[table];
        let labels = reads.labels;
        let shows = |col: u32| t.col_visible(col) && reads.shows(col);
        let mut plot = Self {
            p,
            table,
            range,
            series: vec![],
            rows: vec![],
            categories: vec![],
            labels,
            min: 0.0,
            max: 0.0,
            unit: Format::Auto,
            x: None,
            dates: true,
            date_labels: false,
            kind,
            positive: [false; 2],
        };
        let mut unit = None;
        if (t.pivot.is_some() && t.header_col) || labels.is_some() {
            let cols: Vec<_> =
                labels.map_or_else(|| (0..t.groups()[0][0]).collect(), |c| c.to_vec());
            let mut names = vec![String::new(); cols.len()];
            for row in 0..t.rows {
                if labels.is_some() {
                    names.fill(String::new());
                }
                let mut changed = false;
                for (&col, name) in cols.iter().zip(&mut names) {
                    let text = p.results.display(table, Pos::new(col, row));
                    if !text.is_empty() {
                        changed |= *name != text;
                        *name = text;
                    } else if changed {
                        name.clear();
                    }
                }
                plot.categories.push(
                    names
                        .iter()
                        .filter(|s| !s.is_empty())
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(" · "),
                );
            }
        }
        let first = range.min.row.max(u32::from(t.sheet.header));
        let shown = |r: &u32| {
            t.row_shown(*r)
                && if t.pivot.is_some() {
                    // Subtotals would count their groups again.
                    (t.subtotal(*r).is_none() || range.rows() == 1)
                        && (!t.header_col
                            || *r < t.groups()[1][1]
                            || range.min.row >= t.groups()[1][1])
                } else {
                    !t.is_footer(*r) || (range.rows() == 1 && kind != ChartKind::Scatter)
                }
        };
        if kind != ChartKind::Scatter {
            plot.date_labels = t.col_visible(range.min.col)
                && (first..=range.max.row).filter(shown).any(|row| {
                    let at = Pos::new(range.min.col, row);
                    p.results.format(table, at).kind() == Format::Date && plot.number(at).is_some()
                })
                && (first..=range.max.row).filter(shown).any(|row| {
                    (range.min.col + 1..=range.max.col)
                        .filter(|&col| shows(col))
                        .any(|col| plot.number(Pos::new(col, row)).is_some())
                });
        }
        if kind != ChartKind::Scatter && !kind.radial() {
            plot.dates = !(first..=range.max.row).filter(shown).any(|row| {
                (range.min.col..=range.max.col)
                    .filter(|&col| shows(col))
                    .any(|col| {
                        let at = Pos::new(col, row);
                        p.results.format(table, at).kind() != Format::Date
                            && plot.number(at).is_some()
                    })
            });
        }
        if kind == ChartKind::Scatter {
            plot.x = (range.min.col..=range.max.col).find(|&col| {
                shows(col)
                    && (first..=range.max.row).filter(shown).any(|row| {
                        let at = Pos::new(col, row);
                        matches!(p.results.value(table, at), Value::Num(n) if n.is_finite())
                    })
            });
            if plot.x.is_none() {
                return plot;
            }
        }
        for row in (first..=range.max.row).filter(shown) {
            if plot
                .x
                .is_some_and(|x| plot.number(Pos::new(x, row)).is_none())
            {
                continue;
            }
            let mut any = false;
            for col in (range.min.col..=range.max.col).filter(|&col| shows(col)) {
                if plot.x.is_some_and(|x| col <= x) {
                    continue;
                }
                let at = Pos::new(col, row);
                let Some(n) = plot.number(at) else { continue };
                let format = p.results.format(table, at);
                let format = if kind == ChartKind::Scatter {
                    temporal::unit(format, n)
                } else {
                    format
                };
                unit = match unit {
                    Some(previous) if previous != format => Some(if kind == ChartKind::Scatter {
                        temporal::common(previous, format)
                    } else {
                        Format::Auto
                    }),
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
        let t = &self.p.tables[self.table];
        if self.x.is_none() && self.labels.is_some_and(|labels| labels.contains(&at.col)) {
            return None;
        }
        if t.pivot.is_some() {
            let [first, end, _] = t.groups()[0];
            if (self.x.is_none() && at.col < first) || (at.col >= end && self.range.min.col < end) {
                return None;
            }
            if t.is_subtotal(at.col) && self.range.cols() > 1 {
                return None;
            }
        }
        if (!self.dates
            || (self.date_labels && at.col == self.range.min.col && !self.kind.radial()))
            && self.p.results.format(self.table, at).kind() == Format::Date
        {
            return None;
        }
        let positive = self.positive[usize::from(self.x != Some(at.col))];
        match self.p.results.value(self.table, at) {
            Value::Num(n) if n.is_finite() && (n > 0.0 || !positive) => Some(n),
            _ => None,
        }
    }

    /// Whether a logarithmic axis leaves out some of the values.
    fn omits(&self, chart: &Chart) -> bool {
        let logs = chart.logs();
        let low = |col: u32| {
            let at = |&row: &u32| self.number(Pos::new(col, row)).is_some_and(|n| n <= 0.0);
            self.rows.iter().any(at)
        };
        logs[1] && self.series.iter().any(|&col| low(col)) || logs[0] && self.x.is_some_and(low)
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
        let t = &self.p.tables[self.table];
        if t.pivot.is_some() || self.labels.is_some() {
            return self
                .categories
                .get(row as usize)
                .cloned()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| {
                    if self.labels.is_some_and(|cols| !cols.is_empty()) {
                        (row + 1).to_string()
                    } else {
                        "Grand Total".into()
                    }
                });
        }
        let c = self.range.min.col;
        if (!self.series.contains(&c) || self.date_labels) && t.col_visible(c) {
            let name = self.p.results.display(self.table, Pos::new(c, row));
            if !name.is_empty() {
                return name;
            }
        }
        (row + 1).to_string()
    }

    fn tick(&self, n: f64) -> String {
        tick(self.unit, n, 3)
    }

    fn radial_column(&self, chart: &Chart) -> Option<u32> {
        chart
            .series_in(self.table, self.range)
            .filter(|col| self.series.contains(col))
            .or_else(|| {
                self.series.iter().copied().find(|&col| {
                    self.rows.iter().any(|&row| {
                        let at = Pos::new(col, row);
                        self.p.results.format(self.table, at).kind() != Format::Date
                            && self.number(at).is_some()
                    })
                })
            })
            .or_else(|| {
                self.series
                    .iter()
                    .copied()
                    .find(|&col| !self.date_labels || col != self.range.min.col)
            })
            .or_else(|| self.series.first().copied())
    }

    fn adjacent_series(&self, chart: &Chart) -> Option<[u32; 3]> {
        let n = self.series.len();
        if n < 2 {
            return None;
        }
        let current = self.radial_column(chart)?;
        let i = self.series.iter().position(|&col| col == current)?;
        Some([
            self.series[(i + n - 1) % n],
            current,
            self.series[(i + 1) % n],
        ])
    }

    fn draw(mut self, card: El, t: &Theme, i: usize) -> El {
        let p = self.p;
        let chart = &p.charts[i];
        self.positive = chart.logs();
        if self.series.is_empty() {
            if chart.kind == ChartKind::Scatter {
                return message(
                    card,
                    t,
                    chart.size,
                    "Choose two columns with paired numbers.",
                );
            }
            return message(card, t, chart.size, "Choose cells with visible numbers");
        }
        if chart.kind == ChartKind::Scatter {
            return self.draw_scatter(card, t, i, chart);
        }
        if chart.kind.radial() {
            self.draw_radial(card, t, i, chart)
        } else {
            self.draw_cartesian(card, t, i, chart)
        }
    }
}

/// A number on an axis, with enough digits to tell it from the next one.
fn tick(unit: Format, n: f64, places: usize) -> String {
    if unit.kind() == Format::Percent && (n * 100.0).is_finite() {
        return format!("{}%", value::general(n * 100.0, places));
    }

    let (before, after) = match unit {
        Format::Currency => ("$".into(), String::new()),
        Format::Custom(own) if own.kind() == Format::Currency => own.around(),
        _ => Default::default(),
    };
    if n.abs() >= 999_500_000_000.0 {
        return format!("{before}{}{after}", value::scientific(n, 3));
    }
    let (digits, suffix) = match n.abs() {
        x if x >= 999_500_000.0 => (n / 1e9, "B"),
        x if x >= 999_500.0 => (n / 1e6, "M"),
        x if x >= 999.5 => (n / 1e3, "K"),
        _ => (n, ""),
    };
    format!("{before}{}{suffix}{after}", value::general(digits, places))
}

fn swatch(ink: Color) -> El {
    el().size(9.0, 9.0).radius(2.5).fill(ink)
}

fn message(card: El, t: &Theme, [w, h]: [f32; 2], label: &str) -> El {
    card.child(
        text(label)
            .label(label)
            .absolute(16.0, h / 2.0 - 11.0)
            .size(w - 32.0, 22.0)
            .truncate_fade()
            .align(Align::Center)
            .font(font(14.0, 500.0))
            .color(t.muted),
    )
}

pub(super) fn views(s: &Canvas, t: &Theme) -> Vec<(uuid::Uuid, El)> {
    views_matching(s, t, |_| true)
        .into_iter()
        .map(|(id, card)| {
            let card = if s.project().zoom < super::layout::GRID_ZOOM {
                card.focusable(true).on_key(|s: &mut Canvas, ev, tx| {
                    matches!(ev.key, rune::Key::Tab | rune::Key::Escape) && s.object_key(ev, tx)
                })
            } else {
                card
            };
            (id, card)
        })
        .collect()
}

pub(super) fn views_matching(
    s: &Canvas,
    t: &Theme,
    include: impl Fn(uuid::Uuid) -> bool,
) -> Vec<(uuid::Uuid, El)> {
    let p = s.project();
    (0..p.charts.len())
        .filter(|&i| include(p.charts[i].id))
        .map(|i| {
            match p.charts[i].kind {
                ChartKind::Text => return (p.charts[i].id, words::view(s, t, i)),
                ChartKind::Image => return (p.charts[i].id, images::view(s, t, i)),
                _ => {}
            }
            let source = source(s, i);
            let chart = &p.charts[i];
            let (project, id) = (p.id, chart.id);
            let [w, h] = chart.size;
            let plot = s.curves_now(i);
            let functions = plot.as_ref().map(curves::Curves::title);
            let named = source.map_or(chart.kind.title(), |(table, _)| p.chart_table_name(table));
            let named = functions.as_deref().unwrap_or(named);
            let title = chart.title.as_deref().unwrap_or(named);
            let selected =
                p.chart == Some(i) || p.mixed.contains(&super::layers::Layer::Chart(chart.id));
            let card = el()
                .key(format!("chart-{i}"))
                .role("group")
                .label(match source {
                    _ if functions.is_some() => format!("{}, {title}", chart.kind.title()),
                    Some(_) => format!("{}, {title}", chart.kind.title()),
                    None => format!("{title}, source changed or deleted"),
                })
                .absolute(0.0, 0.0)
                .live_offset(&chart.position)
                .size(w, h)
                .radius(10.0)
                .shadow(2.0, 12.0, t.shadow)
                .fill(t.bg)
                .cursor(Cursor::Grab)
                .border(
                    if selected { 2.0 } else { 1.0 },
                    if selected { t.accent } else { t.edge },
                )
                .on_secondary_press(move |s: &mut Canvas, at, tx| s.chart_menu(project, id, at, tx))
                .on_drag(move |s: &mut Canvas, d, tx| s.drag_chart(i, None, d, tx));
            let card = s.reachable(card, At::Chart(i)).a11y_action(
                "menu",
                "Menu for Chart",
                move |s: &mut Canvas, tx| s.object_menu(project, id, true, tx),
            );
            let data = source
                .filter(|_| plot.is_none())
                .map(|(table, r)| Plot::for_kind(p, table, r, chart.kind, chart.reads(table, r)));
            let stepper = data
                .as_ref()
                .filter(|_| s.can_step_series(i))
                .and_then(|plot| picker::stepper(plot, chart, i, t));
            let title_width = w - 32.0 - stepper.as_ref().map_or(0.0, |(width, _)| width + 12.0);
            let card = card.child(
                text(title.to_owned())
                    .key(format!("chart-{i}-title"))
                    .absolute(16.0, 12.0)
                    .size(title_width, 24.0)
                    .font(font((16.0 * w / SIZE[0]).clamp(15.0, 19.0), 650.0))
                    .color(t.text)
                    .truncate_fade(),
            );
            let card = card.children(stepper.map(|(_, controls)| controls));
            let card = match (&plot, data) {
                (Some(plot), _) => curves::draw(card, t, chart.size, plot, i),
                (_, Some(data)) => data.draw(card, t, i),
                _ => message(
                    card,
                    t,
                    chart.size,
                    "Source changed or deleted. Choose a new data range.",
                ),
            };
            (
                chart.id,
                handles(card, t, i, chart.size, selected, Grips::Chart, chart.locked),
            )
        })
        .collect()
}

pub(super) fn button(t: &Theme, key: &'static str, label: &'static str, ink: Color) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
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
    if p.words().is_some() {
        let hint = match s.typing_words() {
            _ if p.locked_selection() => super::locks::LOCKED,
            _ if p.charts[p.chart.unwrap()]
                .shape
                .is_some_and(|s| !s.kind.closed()) =>
            {
                "Drag inside to move or drag an edge to resize"
            }
            true => "Press Esc when you are done",
            false => "Double-click the text or press Return to edit it",
        };
        let hint = text(hint).font(font(13.0, 450.0)).color(t.muted);
        let bar = row().w_full().h(36.0).px(14.0).items_center().gap(12.0);
        return bar
            .child(
                text(p.charts[p.chart.unwrap()].object_kind())
                    .font(font(12.0, 550.0))
                    .color(t.accent),
            )
            .child(el().size(1.0, 16.0).fill(t.edge))
            .child(hint);
    }
    let image = p.charts[p.chart.unwrap()].image.as_ref();
    let description = s.curves_now(p.chart.unwrap()).map_or_else(
        || {
            source(s, p.chart.unwrap()).map_or_else(
                || image.map_or("Choose a new data range".to_owned(), images::Image::about),
                |(i, r)| {
                    let cells = p.charts[p.chart.unwrap()].address(i, r);
                    format!("{}{cells}", names::qualifier(&p.tables[i].name))
                },
            )
        },
        |plot| plot.title(),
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
                p.charts[p.chart.unwrap()].kind.title()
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
        let edit = if p.curves().is_some() {
            "Edit Function"
        } else {
            "Edit Data"
        };
        let edit = match image {
            Some(_) => {
                button(t, "chart-replace", "Replace…", t.accent).on_press(Canvas::replace_image)
            }
            None => button(t, "chart-edit", edit, t.accent).on_press(Canvas::edit_chart),
        };
        base.child(edit).child(
            button(t, "chart-delete", "Remove", t.danger)
                .preserve_focus_on_press(matches!(s.renaming, Some(Rename::AxisTitle(..))))
                .on_press(Canvas::remove_chart),
        )
    }
}

pub(super) fn controls(s: &Canvas, t: &Theme) -> El {
    let p = s.project();
    if p.locked_selection() {
        return super::locks::controls(t);
    }
    if p.words().is_some() {
        return if p.charts[p.chart.unwrap()].shape.is_some() {
            super::shapes::controls(s, t)
        } else {
            words::controls(s, t)
        };
    }
    if p.curves().is_some() {
        return curves::controls(s, t);
    }
    if p.image().is_some() {
        return images::controls(s, t);
    }
    let chart = &p.charts[p.chart.unwrap()];
    let mut section = col().w_full().gap(10.0).child(picker::types(chart.kind, t));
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
        let edit =
            button(t, "chart-inspector-edit", "Edit Data", t.accent).on_press(Canvas::edit_chart);
        section = section.child(if chart.kind.radial() {
            edit
        } else {
            row()
                .w_full()
                .gap(6.0)
                .child(edit)
                .child(steps::control(s, chart, t))
        });
    }
    if let Some((table, r)) = source(s, p.chart.unwrap()) {
        let plot = Plot::for_kind(p, table, r, chart.kind, chart.reads(table, r));
        section = section
            .child(el().w_full().h(1.0).my(6.0).fill(t.edge))
            .child(picker::series(&plot, chart, s.chart_data.is_some(), t))
            .child(el().w_full().h(1.0).my(6.0).fill(t.edge))
            .child(picker::options(
                chart,
                plot.series.len(),
                s.chart_data.is_some(),
                t,
            ));
        if plot.omits(chart) {
            section = section.child(
                text("Zero and negative values aren’t shown on a logarithmic axis.")
                    .key("chart-logarithmic-note")
                    .w_full()
                    .wrap()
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
                    .preserve_focus_on_press(matches!(s.renaming, Some(Rename::AxisTitle(..))))
                    .on_press(Canvas::remove_chart),
            );
    }
    section
}
