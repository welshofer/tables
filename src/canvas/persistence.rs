//! One atomic snapshot per workspace. Tables on a canvas can depend on each
//! other, so a rename and the formulas that follow it must land together.

mod atomic;
pub(super) mod copies;
mod recovery;
mod sandbox;
mod save;

#[cfg(test)]
pub(super) use atomic::{Barrier, fail_sync, store as store_with, sync as sync_barrier};
#[cfg(test)]
pub(super) use sandbox::bring;

use super::charts::{self, Chart, ChartKind, curves::Curves};
use super::layout::{EDGE, MAX_TABLE_COLS, MAX_TABLE_ROWS};
use super::merges::{self, Merges};
use super::{
    Canvas, MAX_ZOOM, MIN_ZOOM, Project, Table, categories::Categories, filters::Filter, google,
    images, images::Image, names, pivot, places::Places, rows,
};
use crate::engine::{Pos, Rect, Style, Tint, refs::MAX_COLS};
use crate::store::SheetData;
use recovery::Repairs;
use rune::{CloseResponse, Live, MessageButton, MessageDialog, QuitResponse, Tx};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Error, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use uuid::Uuid;

pub(super) mod document;
pub(super) use sandbox::sandboxed;

// Keep the same library as Tables Canvas v4, independent of classic document preferences.
pub(super) const CANVAS_ID: &str = "com.github.welshofer.tables.canvas.v4";
// Older builds would silently drop what they don't know: identities and the last sync baseline
// before 4, and notes, hidden rows, row heights, footers, rules and more before 5. Before 6 a
// canvas had no edges, and its objects could be anywhere. Before 7 there were no pivot tables, and
// before 8 their charts didn't grow with them. Before 9 values had five ways to be summed up,
// before 10 there was no choice about completing while typing, and before 11 pivot fields could only
// group unique values.
// Before 12 there were no scatter charts, and before 13 charts and text boxes had no persistent ids.
// Before 14 tables had no captions and always showed their titles, and before 15 no scripts were kept.
// Before 17 values of pivot tables couldn't be shown as shares or comparisons.
// Before 18 chart grid lines could not be hidden.
// Before 21 tables, charts and text boxes had no shared drawing order.
// Before 22 their groups couldn't be sorted, limited or filtered.
// Before 23 chart value-axis steps were always automatic.
// Before 24 tables could not be locked.
// Before 25 column and bar charts had no typed value-axis limits.
// Before 26 charts and text boxes could not be locked.
// Before 27 pivot layout could not be chosen.
// Before 30 charts had no axis titles.
// Before 32 there were no canvas shapes.
// Before 33 there were no plots of math functions.
// Before 35 chart series used only automatic colors.
// Before 36 charts with axes always placed their legends at the top.
// Before 37 individual cells had no borders.
// Before 40 charts could not show linear trend lines.
// Before 41 function plots had no chosen axis ranges.
// Before 42 column charts could not combine columns and lines.
// Before 43 charts had no logarithmic axes.
// Before 44 filters and highlighting had no top and bottom values.
// Before 45 there were no images.
// Before 46 tables had no merged cells.
// Before 47 rows could not be grouped by categories.
// Before 48 pivot tables had no subtotals and always read all rows, and those of Google Sheets came
// as values.
// Before 49 a chart showed all columns of its range.
// Before 50 linked tables had the order of Google Sheets.
pub(super) const VERSION: u32 = 50;
const SAVE_AFTER: f64 = 0.4;
const SAVE_WITHIN: f64 = 5.0;
const RETRY_AFTER: f64 = 3.0;
/// How long quitting waits for images that were just added before it asks.
const LEAVING: Duration = Duration::from_secs(5);
pub(super) const SAVE_FAILED: &str =
    "Tables couldn’t finish saving your changes and will keep trying.";
const LOCK_WAIT: Duration = Duration::from_millis(500);

#[derive(Serialize, Deserialize)]
struct Workspace {
    version: u32,
    window: (f32, f32),
    sidebar: bool,
    inspector: bool,
    #[serde(default = "shown")]
    autocompleting: bool,
    #[serde(default = "shown")]
    spelling: bool,
    current: usize,
    chart_preview: Option<SavedSource>,
    projects: Vec<SavedProject>,
    deleted: Vec<SavedProject>,
    #[serde(default)]
    scripts: Vec<super::scripts::Script>,
}

#[derive(Serialize, Deserialize)]
struct SavedProject {
    #[serde(default)]
    id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    google: Option<google::Link>,
    name: String,
    tables: Vec<SavedTable>,
    #[serde(default)]
    tables_collapsed: bool,
    order: Vec<usize>,
    #[serde(default)]
    stacking: Vec<SavedLayer>,
    pan: [f32; 2],
    #[serde(default = "default_zoom")]
    zoom: f32,
    active: (usize, u32, u32),
    far: Option<(u32, u32)>,
    /// Whether these are whole rows or columns that were chosen by their headings.
    #[serde(default)]
    headed: bool,
    selected: Vec<usize>,
    #[serde(default)]
    charts: Vec<SavedChart>,
    chart: Option<usize>,
}

#[derive(Clone, Copy, Hash, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum SavedLayer {
    Table(usize),
    Chart(usize),
}

fn default_zoom() -> f32 {
    1.0
}

#[derive(Serialize, Deserialize)]
struct SavedChart {
    #[serde(default)]
    shape: Option<super::shapes::Spec>,
    #[serde(default, deserialize_with = "chart_id")]
    id: Uuid,
    #[serde(default)]
    locked: bool,
    #[serde(flatten)]
    source: SavedSource,
    position: [f32; 2],
    #[serde(default = "default_chart_size")]
    size: [f32; 2],
    unlinked: bool,
    #[serde(default)]
    kind: ChartKind,
    series: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(default, skip_serializing_if = "is_plain")]
    style: Style,
    #[serde(default)]
    stacked: bool,
    #[serde(default = "shown")]
    legend: bool,
    #[serde(default)]
    legend_position: charts::legend::Position,
    #[serde(default = "shown")]
    grid_lines: bool,
    #[serde(default)]
    steps: Option<u8>,
    #[serde(default)]
    bounds: [Option<f64>; 2],
    #[serde(default)]
    logarithmic: [bool; 2],
    #[serde(default)]
    axis_titles: [Option<String>; 2],
    #[serde(default)]
    colors: BTreeMap<u32, crate::engine::Tint>,
    #[serde(default)]
    line_series: BTreeSet<u32>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    left_out: BTreeSet<u32>,
    #[serde(default)]
    trend: bool,
    #[serde(default)]
    trend_details: bool,
    #[serde(default)]
    values: bool,
    #[serde(default, skip_serializing_if = "is_partial")]
    whole: [bool; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plot: Option<Curves>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    image: Option<Image>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pivot_labels: Option<Vec<u32>>,
}

/// The least width and height of an object, in points.
fn least(kind: ChartKind) -> [f32; 2] {
    match kind {
        ChartKind::Text => [charts::words::LEAST; 2],
        ChartKind::Image => [images::LEAST; 2],
        _ => charts::MIN_SIZE,
    }
}

fn chart_id<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Uuid, D::Error> {
    let id = serde_json::Value::deserialize(d)?;
    Ok(id
        .as_str()
        .and_then(|s| Uuid::parse_str(s).ok())
        .unwrap_or_default())
}

fn is_partial(whole: &[bool; 2]) -> bool {
    *whole == [false; 2]
}

fn shown() -> bool {
    true
}

fn is_plain(style: &Style) -> bool {
    *style == Style::default()
}

fn default_chart_size() -> [f32; 2] {
    charts::SIZE
}

#[derive(Serialize, Deserialize)]
struct SavedSource {
    table: usize,
    range: [u32; 4],
}

impl SavedSource {
    fn new(table: usize, range: Rect) -> Self {
        Self {
            table,
            range: [range.min.col, range.min.row, range.max.col, range.max.row],
        }
    }

    fn restore(self, p: &Project) -> io::Result<(usize, Rect)> {
        let [left, top, right, bottom] = self.range;
        if self.table >= p.tables.len()
            || left > right
            || top > bottom
            || right >= p.tables[self.table].cols
            || bottom >= p.tables[self.table].rows
        {
            return Err(invalid("Invalid chart data range."));
        }
        Ok((
            self.table,
            Rect::new(Pos::new(left, top), Pos::new(right, bottom)),
        ))
    }
}

#[derive(Serialize, Deserialize)]
struct SavedTable {
    #[serde(default)]
    id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    sheet_id: Option<i32>,
    name: String,
    #[serde(default)]
    locked: bool,
    sheet: SheetData,
    #[serde(default = "shown")]
    show_title: bool,
    #[serde(default)]
    show_caption: bool,
    #[serde(default)]
    caption: String,
    cols: u32,
    rows: u32,
    position: [f32; 2],
    tint: Tint,
    #[serde(default)]
    design: super::table_styles::Design,
    #[serde(default)]
    header_col: bool,
    #[serde(default)]
    footer: bool,
    banded: bool,
    gridlines: bool,
    #[serde(default)]
    freeze_row: bool,
    #[serde(default)]
    freeze_col: bool,
    filter: Option<Filter>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    rules: Vec<super::rules::Rule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    sort: Vec<(u32, bool)>,
    #[serde(default, skip_serializing_if = "Categories::is_empty")]
    categories: Categories,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    heights: BTreeMap<u32, f32>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    hidden_rows: BTreeSet<u32>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    hidden_cols: BTreeSet<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    merges: Vec<[u32; 4]>,
    #[serde(default, skip_serializing_if = "Places::is_usual")]
    places: Places,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pivot: Option<pivot::Pivot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    grouped: Option<[[u32; 3]; 2]>,
}

impl From<&Project> for SavedProject {
    fn from(p: &Project) -> Self {
        Self::from_content(p, &p.name, &p.tables, &p.charts)
    }
}

impl SavedProject {
    fn from_content(p: &Project, name: &str, tables: &[Table], charts: &[Chart]) -> Self {
        let tables = tables
            .iter()
            .map(|t| SavedTable {
                id: t.id,
                sheet_id: t.sheet_id,
                name: t.name.clone(),
                locked: t.locked,
                show_title: t.show_title,
                show_caption: t.show_caption,
                caption: t.caption.clone(),
                sheet: SheetData::of(&t.sheet),
                cols: t.cols,
                rows: t.rows,
                position: t.position.get(),
                tint: t.tint,
                design: t.design,
                header_col: t.header_col,
                footer: t.footer,
                banded: t.banded,
                gridlines: t.gridlines,
                freeze_row: t.freeze_row,
                freeze_col: t.freeze_col,
                filter: t.filter.clone(),
                rules: t.rules.clone(),
                sort: t.sort.clone(),
                categories: t.categories.clone(),
                heights: t.heights.clone(),
                hidden_rows: t.hidden_rows.clone(),
                hidden_cols: t.hidden_cols.clone(),
                merges: t.merges.saved(),
                places: t.places.clone(),
                pivot: t.pivot.clone(),
                grouped: t.grouped,
            })
            .collect();
        let (i, cell) = p.active;
        let indexed: HashMap<_, _> = p
            .tables
            .iter()
            .enumerate()
            .map(|(i, t)| (super::layers::Layer::Table(t.id), SavedLayer::Table(i)))
            .chain(
                p.charts
                    .iter()
                    .enumerate()
                    .map(|(i, c)| (super::layers::Layer::Chart(c.id), SavedLayer::Chart(i))),
            )
            .collect();
        Self {
            id: p.id,
            google: p.google.clone(),
            name: name.into(),
            tables,
            tables_collapsed: !p.tables_expanded,
            order: p.order.clone(),
            stacking: p.layer_order().iter().map(|layer| indexed[layer]).collect(),
            pan: p.pan.get(),
            zoom: p.zoom,
            active: (i, cell.col, cell.row),
            far: p.far.map(|pos| (pos.col, pos.row)),
            headed: p.by_heading(),
            selected: p.selected.clone(),
            charts: charts
                .iter()
                .map(|c| SavedChart {
                    shape: c.shape,
                    id: c.id,
                    locked: c.locked,
                    source: SavedSource::new(c.table, c.range),
                    position: c.position.get(),
                    size: c.size,
                    unlinked: c.unlinked,
                    kind: c.kind,
                    series: c.series,
                    title: c.title.clone(),
                    style: c.style,
                    stacked: c.stacked,
                    legend: c.legend,
                    legend_position: c.legend_position,
                    grid_lines: c.grid_lines,
                    steps: c.steps,
                    bounds: c.bounds,
                    logarithmic: c.logarithmic,
                    axis_titles: c.axis_titles.clone(),
                    colors: c.colors.clone(),
                    line_series: c.line_series.clone(),
                    left_out: c.left_out.clone(),
                    trend: c.trend,
                    trend_details: c.trend_details,
                    values: c.values,
                    whole: c.whole,
                    plot: c.plot.clone(),
                    image: c.image.clone(),
                    pivot_labels: c.pivot_labels.clone(),
                })
                .collect(),
            chart: p.chart,
        }
    }
}

fn invalid(reason: &str) -> Error {
    Error::new(ErrorKind::InvalidData, reason)
}

impl SavedProject {
    /// Moves everything together so that the first and the topmost object are at the edges of the
    /// canvas. The camera goes along and still shows the same. Only where it showed some space
    /// before them, that is now the whole margin.
    fn move_to_corner(&mut self) {
        let tables = self.tables.iter_mut().map(|t| &mut t.position);
        let charts = self.charts.iter_mut().map(|c| &mut c.position);
        let mut places: Vec<_> = tables.chain(charts).collect();
        for axis in 0..2 {
            let first = places
                .iter()
                .map(|at| at[axis])
                .fold(f32::INFINITY, f32::min);
            places.iter_mut().for_each(|at| at[axis] -= first);
            self.pan[axis] = match self.pan[axis] + first {
                space if space > 0.0 => EDGE / self.zoom,
                pan => pan,
            };
        }
    }

    fn restore(self, eager: bool) -> io::Result<Project> {
        let len = self.tables.len();
        let (i, col, row) = self.active;
        if self.name.trim().is_empty()
            || len > MAX_COLS as usize
            || i >= len
            || self.order.len() != len
            || self
                .chart
                .is_some_and(|j| j >= self.charts.len() || !self.selected.is_empty())
            || !self.pan.into_iter().all(f32::is_finite)
        {
            return Err(invalid("Invalid canvas or table selection."));
        }
        for indices in [&self.order, &self.selected] {
            let mut seen = vec![false; len];
            for &index in indices {
                if index >= len || seen[index] {
                    return Err(invalid("Invalid table order or selection."));
                }
                seen[index] = true;
            }
        }
        let mut tables: Vec<Table> = Vec::with_capacity(len);
        let mut free = MAX_COLS;
        for t in self.tables {
            if !(1..=MAX_TABLE_COLS.min(free)).contains(&t.cols)
                || !(1..=MAX_TABLE_ROWS).contains(&t.rows)
                || t.name.trim().is_empty()
                || tables.iter().any(|other| names::same(&other.name, &t.name))
                || !t.position.into_iter().all(f32::is_finite)
                || (t.filter.iter().flat_map(|f| f.columns())).any(|(col, _)| *col >= t.cols)
                || t.sheet
                    .cells
                    .iter()
                    .any(|(c, r, _, _)| *c >= t.cols || *r >= t.rows)
                || t.sheet
                    .widths
                    .iter()
                    .any(|(c, w)| *c >= MAX_COLS || !w.is_finite())
            {
                return Err(invalid(
                    "Invalid table name, dimensions or cell coordinates.",
                ));
            }
            let grouped = t.grouped.filter(|groups| {
                groups.iter().zip([t.cols, t.rows]).all(|(group, len)| {
                    group[0] <= group[1] && group[1] <= group[2] && group[2] == len
                })
            });
            free -= t.cols;
            let sheet = t.sheet.sheet();
            let filled = sheet
                .cells()
                .iter()
                .filter(|(_, cell)| !merges::is_free(cell));
            let filled = filled.map(|(at, _)| *at);
            let on = [sheet.header, t.header_col, t.footer];
            let parts = merges::Parts::new(on, t.rows);
            let mut merges = Merges::sound(&t.merges, [t.cols, t.rows], parts, filled);
            let categories = t.categories.sound(t.cols);
            if categories.on() {
                // Rows couldn't go to their groups.
                merges.retain(|area| area.rows() == 1);
            }
            tables.push(Table {
                id: t.id,
                sheet_id: t.sheet_id,
                name: t.name,
                locked: t.locked,
                show_title: t.show_title,
                show_caption: t.show_caption,
                caption: t.caption,
                sheet,
                cols: t.cols,
                rows: t.rows,
                // Past the edge nobody could reach it.
                position: Live::new(t.position.map(|v| v.max(0.0))),
                tint: t.tint,
                design: t.design,
                header_col: t.header_col,
                footer: t.footer,
                banded: t.banded,
                gridlines: t.gridlines,
                freeze_row: t.freeze_row,
                freeze_col: t.freeze_col,
                filter: t.filter,
                heights: rows::sound(t.heights, t.rows),
                hidden_rows: t.hidden_rows,
                hidden_cols: t.hidden_cols,
                merges: match t.pivot {
                    Some(_) => Merges::default(),
                    None => merges,
                },
                places: Some(t.places).filter(Places::is_sound).unwrap_or_default(),
                apart: vec![],
                rules: t.rules,
                sort: t.sort.into_iter().filter(|(c, _)| *c < t.cols).collect(),
                categories,
                sections: Default::default(),
                fitted: BTreeMap::new(),
                pivot: t.pivot.map(pivot::Pivot::sound),
                failed: false,
                grouped,
                basis: None,
                data: None,
                ideas: vec![],
            });
        }
        // Everything was saved for pivot tables as they were then. They may have fewer rows today,
        // so nothing is worked out before all of it is there.
        let mut p = Project::bare(self.id, self.name, tables);
        p.google = self.google;
        p.tables_expanded = !self.tables_collapsed;
        p.order = self.order;
        p.zoom = self.zoom;
        p.pan_to(self.pan);
        p.active = (i, p.tables[i].clamp(Pos::new(col, row)));
        p.far = self.far.map(|(c, r)| p.tables[i].clamp(Pos::new(c, r)));
        p.keep_heading(self.headed);
        p.selected = self.selected;
        for c in self.charts {
            let (table, range) = c.source.restore(&p)?;
            if !c.position.into_iter().all(f32::is_finite) {
                return Err(invalid("Invalid chart position."));
            }
            if c.series
                .is_some_and(|col| c.unlinked || !(range.min.col..=range.max.col).contains(&col))
            {
                return Err(invalid("Invalid chart series column."));
            }
            if c.pivot_labels.as_ref().is_some_and(|labels| {
                c.unlinked
                    || labels.iter().any(|&col| col >= p.tables[table].cols)
                    || labels.iter().collect::<HashSet<_>>().len() != labels.len()
            }) {
                return Err(invalid("Invalid chart category columns."));
            }
            if c.steps.is_some_and(|steps| !(2..=16).contains(&steps)) {
                return Err(invalid("Invalid chart value-axis steps."));
            }
            if c.bounds.into_iter().flatten().any(|n| !n.is_finite())
                || c.bounds[0]
                    .zip(c.bounds[1])
                    .is_some_and(|(low, high)| low >= high)
            {
                return Err(invalid("Invalid chart value-axis limits."));
            }
            let mut chart = Chart::new(table, range, c.position.map(|v| v.max(0.0)));
            chart.id = c.id;
            chart.shape = c.shape;
            chart.locked = c.locked;
            chart.size = c.size;
            chart.unlinked = c.unlinked;
            chart.kind = c.kind;
            chart.series = c.series;
            chart.title = c.title.filter(|title| !title.trim().is_empty());
            chart.style = c.style;
            (chart.stacked, chart.legend, chart.values) = (c.stacked, c.legend, c.values);
            chart.legend_position = c.legend_position;
            chart.grid_lines = c.grid_lines;
            chart.steps = c.steps;
            chart.bounds = c.bounds;
            chart.logarithmic = c.logarithmic;
            chart.axis_titles = c
                .axis_titles
                .map(|name| name.filter(|name| !name.trim().is_empty()));
            chart.colors = c
                .colors
                .into_iter()
                .filter(|(col, _)| !c.unlinked && (range.min.col..=range.max.col).contains(col))
                .collect();
            let inside = |col: &u32| !c.unlinked && (range.min.col..=range.max.col).contains(col);
            chart.line_series = c.line_series.into_iter().filter(inside).collect();
            chart.left_out = c.left_out.into_iter().filter(inside).collect();
            chart.trend = c.trend;
            chart.trend_details = c.trend_details;
            chart.whole = c.whole;
            chart.plot = c
                .plot
                .map(Curves::sound)
                .or_else(|| (c.kind == ChartKind::Function).then(|| Curves::default().sound()));
            if chart.plot.is_some() {
                chart.kind = ChartKind::Function;
                chart.unlink();
            }
            // One without its details shows that it is missing.
            let image = c.image.filter(|_| chart.plot.is_none()).map(Image::sound);
            let kept = || (chart.kind == ChartKind::Image).then(Image::default);
            chart.image = image.or_else(kept);
            if chart.image.is_some() {
                chart.kind = ChartKind::Image;
                chart.unlink();
            }
            chart.pivot_labels = c.pivot_labels;
            chart.fit();
            p.charts.push(chart);
        }
        p.chart = self.chart;
        p.stacking = self
            .stacking
            .into_iter()
            .map(|layer| match layer {
                SavedLayer::Table(i) => super::layers::Layer::Table(p.tables[i].id),
                SavedLayer::Chart(i) => super::layers::Layer::Chart(p.charts[i].id),
            })
            .collect();
        for table in &mut p.tables {
            table.keep_some();
        }
        if eager
            || p.google.is_some()
            || p.tables
                .iter()
                .any(|t| t.filter.is_some() || t.pivot.is_some() || t.categorized())
        {
            p.recalculate();
        }
        Ok(p)
    }
}

impl SavedProject {
    /// As canvases were drawn before 21: tables in their order, then charts, the chosen one last.
    fn usual_stacking(&self) -> Vec<SavedLayer> {
        let charts = (0..self.charts.len())
            .filter(|&i| self.chart != Some(i))
            .chain(self.chart);
        let tables = self.order.iter().copied().map(SavedLayer::Table);
        tables.chain(charts.map(SavedLayer::Chart)).collect()
    }
}

impl Workspace {
    /// What the library is about to mention.
    fn images(&self) -> HashSet<images::Digest> {
        let projects = self.projects.iter().chain(&self.deleted);
        let charts = projects.flat_map(|p| &p.charts);
        charts
            .filter_map(|c| Some(c.image.as_ref()?.hash))
            .collect()
    }

    // IDs were absent through v3. Never infer a connection from a canvas or tab title.
    /// The version it came from, whether charts got new IDs, and whether that was a repair.
    fn migrate(&mut self) -> io::Result<(Option<u32>, bool, bool)> {
        let mut ids = HashSet::new();
        let (mut new_ids, mut repaired) = (false, false);
        for c in self
            .projects
            .iter_mut()
            .chain(&mut self.deleted)
            .flat_map(|p| &mut p.charts)
        {
            if c.id.is_nil() || !ids.insert(c.id) {
                // Charts got their IDs in version 13. Adding them to an older library is no repair.
                repaired |= self.version >= 13 || !c.id.is_nil();
                c.id = Uuid::new_v4();
                ids.insert(c.id);
                new_ids = true;
            }
        }
        match self.version {
            VERSION => return Ok((None, new_ids, repaired)),
            1..VERSION => (),
            _ => {
                return Err(invalid(
                    "This version of Tables can’t read the saved canvas format.",
                ));
            }
        }
        for p in self.projects.iter_mut().chain(&mut self.deleted) {
            if p.stacking.is_empty() {
                p.stacking = p.usual_stacking();
            }
            if self.version < 6 {
                p.move_to_corner();
            }
            if self.version > 3 {
                continue;
            }
            if p.google.is_some() || p.tables.iter().any(|t| t.sheet_id.is_some()) {
                return Err(invalid("Unexpected Google link in a legacy workspace."));
            }
            p.id = Uuid::new_v4();
            for table in &mut p.tables {
                table.id = Uuid::new_v4();
            }
        }
        let from = std::mem::replace(&mut self.version, VERSION);
        Ok((Some(from), new_ids, repaired))
    }

    // Check both directions so an invalid identity, mapping or chart resize
    // cannot replace a good file. Recently Deleted retains its identities.
    fn validate(&self) -> io::Result<()> {
        if self
            .projects
            .iter()
            .chain(&self.deleted)
            .flat_map(|p| &p.charts)
            .any(|c| {
                c.shape
                    .is_some_and(|s| c.kind != ChartKind::Text || !(1..=8).contains(&s.width))
            })
        {
            return Err(invalid("Invalid canvas shape."));
        }
        let mut ids = HashSet::new();
        let mut objects = HashSet::new();
        for (i, script) in self.scripts.iter().enumerate() {
            if script.id.is_nil()
                || script.shortcut > 9
                || !script.deleted
                    && script.shortcut != 0
                    && self.scripts[..i]
                        .iter()
                        .any(|s| !s.deleted && s.shortcut == script.shortcut)
                || !ids.insert(script.id)
                || script.name.trim().is_empty()
                || !script.deleted
                    && self.scripts[..i]
                        .iter()
                        .any(|s| !s.deleted && names::same(&s.name, &script.name))
            {
                return Err(invalid("Invalid or duplicate script name or ID."));
            }
        }
        let mut spreadsheets = HashSet::new();
        for p in self.projects.iter().chain(&self.deleted) {
            let mut seen = HashSet::new();
            if p.stacking.len() != p.tables.len() + p.charts.len()
                || p.stacking.iter().any(|layer| {
                    let valid = match *layer {
                        SavedLayer::Table(i) => i < p.tables.len(),
                        SavedLayer::Chart(i) => i < p.charts.len(),
                    };
                    !valid || !seen.insert(*layer)
                })
            {
                return Err(invalid("Invalid canvas drawing order."));
            }
            if p.id.is_nil() || !ids.insert(p.id) {
                return Err(invalid("Missing or duplicate canvas ID."));
            }
            if !(MIN_ZOOM..=MAX_ZOOM).contains(&p.zoom) {
                return Err(invalid("Invalid canvas zoom."));
            }
            if let Some(link) = &p.google
                && (!spreadsheets.insert(&link.spreadsheet_id) || !link.valid_for(p.id))
            {
                return Err(invalid("Invalid or duplicate Google spreadsheet link."));
            }
            let mut sheets = HashSet::new();
            for t in &p.tables {
                if t.id.is_nil() || !ids.insert(t.id) {
                    return Err(invalid("Missing or duplicate table ID."));
                }
                if let Some(id) = t.sheet_id
                    && (id < 0 || p.google.is_none() || !sheets.insert(id))
                {
                    return Err(invalid("Invalid or duplicate Google sheet ID."));
                }
                if p.google
                    .as_ref()
                    .is_some_and(|link| !link.matches_table(t.id, t.sheet_id))
                {
                    return Err(invalid("Google sheet ID does not match its saved table."));
                }
            }
            for c in &p.charts {
                if c.id.is_nil() || !objects.insert(c.id) {
                    return Err(invalid("Missing or duplicate object ID."));
                }
                for (axis, value) in c.size.iter().enumerate() {
                    // As high as its words are, which is worked out again when it opens.
                    let words = c.kind == ChartKind::Text && c.shape.is_none();
                    if words && axis == 1 && value.is_finite() {
                        continue;
                    }
                    if !(least(c.kind)[axis]..=charts::MAX_SIZE[axis]).contains(value) {
                        return Err(invalid("Invalid chart dimensions."));
                    }
                }
            }
        }
        Ok(())
    }

    fn capture(s: &Canvas) -> Self {
        Self::snapshot(s, false)
    }

    fn snapshot(s: &Canvas, committed: bool) -> Self {
        let mut snapshot = Self {
            version: VERSION,
            window: s.window,
            sidebar: s.sidebar,
            inspector: s.inspector,
            autocompleting: s.autocompleting,
            spelling: s.spelling.on,
            current: s.current,
            chart_preview: s
                .chart_data
                .filter(|data| s.project().has_cells(*data))
                .map(|(i, range)| SavedSource::new(i, range)),
            projects: s
                .projects
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    if committed
                        && i == s.current
                        && let Some((name, tables, charts)) = s.history.committed(p.id)
                    {
                        let mut saved = SavedProject::from_content(p, name, tables, charts);
                        for t in &mut saved.tables {
                            if let Some(current) =
                                p.tables.iter().find(|current| current.id == t.id)
                            {
                                t.sheet_id = current.sheet_id;
                            }
                        }
                        saved
                    } else {
                        SavedProject::from(p)
                    }
                })
                .collect(),
            deleted: s.deleted.iter().map(SavedProject::from).collect(),
            scripts: s.scripts.saved.clone(),
        };
        // A quit can arrive while a shrink preview still keeps out-of-bounds
        // blank styles for Escape. Only store cells inside the visible grid.
        if !committed && let Some(i) = s.resizing {
            let t = &mut snapshot.projects[s.current].tables[i];
            t.sheet
                .cells
                .retain(|(c, r, _, _)| *c < t.cols && *r < t.rows);
        }
        // A shrink keeps these in memory for Undo, but only the remaining part is saved.
        let projects = snapshot.projects.iter_mut().chain(&mut snapshot.deleted);
        for t in projects.flat_map(|p| &mut p.tables) {
            recovery::metadata(t, &mut Repairs::default());
        }
        snapshot
    }

    fn restore(self) -> io::Result<Canvas> {
        self.validate()?;
        if self.current >= self.projects.len()
            || !(1.0..=65536.0).contains(&self.window.0)
            || !(1.0..=65536.0).contains(&self.window.1)
        {
            return Err(invalid("Invalid workspace or window dimensions."));
        }
        let restore = |projects: Vec<SavedProject>, current: Option<usize>| {
            projects
                .into_iter()
                .enumerate()
                .map(|(i, p)| p.restore(current == Some(i)))
                .collect::<io::Result<Vec<_>>>()
        };
        let mut s = Canvas::with_projects(restore(self.projects, Some(self.current))?);
        s.deleted = restore(self.deleted, None)?;
        s.current = self.current;
        // Cancel must still restore the original source after a relaunch.
        if let Some(source) = self.chart_preview {
            if s.project().chart.is_none() {
                return Err(invalid("Chart preview without a selected chart."));
            }
            // It may show cells that a pivot table doesn't have any more.
            let known = source.table < s.project().tables.len();
            s.chart_data = match source.restore(s.project()) {
                Err(_) if known => None,
                source => Some(source?),
            };
        }
        s.sidebar = self.sidebar;
        s.inspector = self.inspector;
        s.autocompleting = self.autocompleting;
        s.spelling.on = self.spelling;
        s.scripts.saved = self.scripts;
        s.window = self.window;
        s.initial_layout = false;
        Ok(s)
    }
}

pub(super) struct Autosave {
    path: PathBuf,
    // Lock a separate file. Replacing the workspace changes its inode.
    _lock: File,
    dirty: bool,
    migrating_from: Option<u32>,
    // Derived from durable edits and baselines, never an independent queue.
    pending: HashSet<Uuid>,
    deadline: Option<f64>,
    failure: Option<Failure>,
    revision: u64,
    first_dirty: Option<f64>,
    after_snapshot: Option<f64>,
    job: Option<save::Job>,
    images: images::Files,
    #[cfg(test)]
    gate: Option<save::Gate>,
    notice: Option<String>,
    force: bool,
}

/// What the last save couldn't do. It is tried again until it works.
struct Failure {
    /// What isn't saved, for the footer and aloud.
    what: String,
    why: String,
    /// Whether that is only images, and everything else is saved.
    images: bool,
}

// A window that just closed can hold the lock a moment longer: a process it
// started keeps the open file until it finishes launching.
fn acquire(lock: &File) -> io::Result<()> {
    let give_up = Instant::now() + LOCK_WAIT;
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(()),
            Err(fs::TryLockError::WouldBlock) if Instant::now() < give_up => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(fs::TryLockError::WouldBlock) => {
                return Err(Error::other(
                    "Your canvases are already open in another window.",
                ));
            }
            Err(fs::TryLockError::Error(err)) => return Err(err),
        }
    }
}

// The atomic rename below leaves the original file intact at this second
// name. Never overwrite an existing backup, including on a retry.
fn keep_original(path: &Path, version: u32) -> io::Result<()> {
    let backup = path.with_extension(format!("v{version}.json"));
    match fs::hard_link(path, &backup) {
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            if fs::read(&backup)? == fs::read(path)? {
                return Ok(());
            }
            let suffix = Uuid::new_v4();
            fs::hard_link(
                path,
                path.with_extension(format!("v{version}-{suffix}.json")),
            )
        }
        result => result,
    }
}

fn replace(
    path: &Path,
    mut workspace: Workspace,
    migrating_from: Option<u32>,
    force: bool,
) -> io::Result<()> {
    #[cfg(debug_assertions)]
    workspace.validate()?;
    #[cfg(not(debug_assertions))]
    let _ = workspace.migrate()?;
    let mut repairs = Repairs::default();
    workspace.repair(&mut repairs);
    debug_assert!(repairs.message().is_empty(), "{}", repairs.message());
    workspace.validate()?;
    let bytes = serde_json::to_vec(&workspace)?;
    #[cfg(debug_assertions)]
    assert!(
        serde_json::from_slice::<Workspace>(&bytes)?
            .restore()
            .is_ok()
    );
    if !force && migrating_from.is_none() && fs::read(path).is_ok_and(|old| old == bytes) {
        return Ok(());
    }
    write_over(path, &bytes, || {
        migrating_from.map_or(Ok(()), |version| keep_original(path, version))
    })
}

/// Writes a file beside the old one, which it then replaces, so that no half of either is left.
pub(super) fn write_over(
    path: &Path,
    bytes: &[u8],
    ready: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    atomic::store(path, |file| file.write_all(bytes), ready, atomic::sync)
}

/// The same for a file that someone chose. In a sandbox only the system can write beside it.
pub(super) fn write_chosen(path: &Path, bytes: &[u8]) -> io::Result<()> {
    match write_over(path, bytes, || Ok(())) {
        #[cfg(target_os = "macos")]
        Err(e) if e.kind() == ErrorKind::PermissionDenied => {
            tables_macos_auth::file::write(path, bytes)
        }
        written => written,
    }
}

/// Where agents reach the app while it runs. The system takes no more than 103 bytes, which a long
/// account name nearly fills, so this one is short. The library's folder in a sandbox is too long
/// for anyone.
#[cfg(unix)]
pub(super) fn socket() -> Option<PathBuf> {
    let dirs = rune::dirs::AppDirs::new(CANVAS_ID)?;
    let folder = if sandboxed() {
        dirs.home()?
    } else {
        dirs.data()
    };
    Some(folder.join("mcp"))
}

fn decode(bytes: &[u8]) -> io::Result<(Canvas, Option<u32>, bool, String)> {
    let mut repairs = Repairs::default();
    let mut workspace = Workspace::read(bytes, &mut repairs)?;
    let (from, new_ids, repaired) = workspace.migrate()?;
    if repaired {
        repairs.changed.insert("chart identities");
    }
    workspace.repair(&mut repairs);
    Ok((workspace.restore()?, from, new_ids, repairs.message()))
}

impl Canvas {
    pub(super) fn agent_preview(&self) -> io::Result<Self> {
        let mut s = Workspace::capture(self).restore()?;
        s.initial_layout = self.initial_layout;
        s.viewport = self.viewport;
        s.agent_staging = true;
        s.agents = self.agents.clone();
        s.images = self.images.clone();
        #[cfg(target_os = "macos")]
        {
            s.scripts.calling = self.scripts.calling;
        }
        for (copy, original) in s.projects.iter_mut().zip(&self.projects) {
            copy.reshaped = original.reshaped;
            for (copy, original) in copy.tables.iter_mut().zip(&original.tables) {
                // Some rows may be about to go to other groups.
                copy.sections = original.sections.clone();
            }
            copy.results.at(original.results.moment(), &copy.tables);
            copy.refresh();
        }
        Ok(s)
    }

    pub(super) fn agent_state_valid(&self) -> io::Result<()> {
        Workspace::capture(self).restore().map(|_| ())
    }

    pub(super) fn launch() -> io::Result<Self> {
        let dirs = rune::dirs::AppDirs::new(CANVAS_ID)
            .ok_or_else(|| Error::other("Couldn’t locate your application data directory."))?;
        let path = dirs.data().join("canvases.json");
        let brought = match dirs.home() {
            Some(home) if sandboxed() => sandbox::bring(&path, home),
            _ => Ok(false),
        };
        let mut s = Self::open_for_launch(path.clone(), SystemTime::now(), super::behind(), |copy, when| {
            MessageDialog::new("Your library couldn’t be read.")
                .detail(format!("You can open the last good copy from {when}. The damaged file will be kept beside your library.\n{}", copy.path.display()))
                .button(MessageButton::cancel("Cancel"))
                .button(MessageButton::new("Open Last Good Copy"))
                .try_show().clicked() == Some(1)
        })
            .map_err(|e| Error::new(e.kind(), format!("{}\n{}", path.display(), e)))?;
        let brought = match brought {
            Ok(false) => None,
            Ok(true) => Some("These are copies of the canvases in the other Tables Canvas on this Mac. What you change here stays here.".into()),
            Err(why) => Some(format!("The canvases in the other Tables Canvas on this Mac couldn’t be copied: {why}")),
        };
        if let (Some(storage), Some(brought)) = (&mut s.storage, brought) {
            storage.notice.get_or_insert(brought);
        }
        s.settings =
            super::settings::State::load(rune::prefs::Prefs::open(CANVAS_ID), s.autocompleting);
        s.autocompleting = s.settings.values.complete;
        Ok(s)
    }

    #[cfg(test)]
    pub(super) fn open(path: PathBuf) -> io::Result<Self> {
        Self::open_with_copy(path, SystemTime::now(), |_, _| false)
    }

    pub(super) fn open_for_launch(
        path: PathBuf,
        now: SystemTime,
        background: bool,
        choose: impl FnOnce(&copies::Copy, &str) -> bool,
    ) -> io::Result<Self> {
        Self::open_with_copy(path, now, |copy, when| !background && choose(copy, when))
    }

    pub(super) fn open_with_copy(
        path: PathBuf,
        now: SystemTime,
        choose: impl FnOnce(&copies::Copy, &str) -> bool,
    ) -> io::Result<Self> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let lock = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.with_extension("lock"))?;
        acquire(&lock)?;
        // Only a missing workspace starts the sample. Never replace unreadable user data.
        let mut notice = None;
        let mut force = false;
        let known = path.exists();
        let (mut s, migrating_from) = match fs::read(&path) {
            Ok(bytes) => {
                let decoded = decode(&bytes);
                let (s, from, new_ids, message) = match decoded {
                    Ok(decoded) => decoded,
                    Err(error) if serde_json::from_slice::<serde_json::Value>(&bytes).is_err() => {
                        let (state, message) = copies::recover(&path, &bytes, error, choose)?;
                        notice = Some(message);
                        force = true;
                        (state, None, false, String::new())
                    }
                    Err(error) => return Err(error),
                };
                if !message.is_empty() {
                    let backup = path.with_extension(format!("recovered-{}.json", Uuid::new_v4()));
                    fs::hard_link(&path, &backup)?;
                    notice = Some(format!(
                        "{message} A copy of your library as it was is in {}.",
                        backup.display()
                    ));
                    force = true;
                } else if !force && let Err(error) = copies::remember(&path, &bytes, now) {
                    notice = Some(format!(
                        "Your library opened, but its last good copy couldn’t be kept: {error}."
                    ));
                }
                if new_ids {
                    replace(&path, Workspace::capture(&s), from, true)?;
                }
                (s, from.filter(|_| !new_ids))
            }
            Err(err) if err.kind() == ErrorKind::NotFound => (Self::new(), None),
            Err(err) => return Err(err),
        };
        s.images = images::Store::beside(&path).into();
        s.personal.folder = Some(path.with_file_name("templates"));
        if known {
            let images = s
                .projects
                .iter()
                .chain(&s.deleted)
                .flat_map(Project::images);
            let used = images.map(|image| image.hash);
            s.images.files.tidy(&path, used, now);
        }
        s.storage = Some(Autosave {
            images: s.images.files.clone(),
            path,
            _lock: lock,
            dirty: s.initial_layout || migrating_from.is_some() || force,
            migrating_from,
            pending: s.pending_projects(),
            deadline: None,
            failure: None,
            revision: 0,
            first_dirty: None,
            after_snapshot: None,
            job: None,
            #[cfg(test)]
            gate: None,
            force,
            notice,
        });
        Ok(s)
    }

    fn pending_projects(&self) -> HashSet<Uuid> {
        self.projects
            .iter()
            .filter(|p| {
                p.google
                    .as_ref()
                    .is_some_and(|link| link.has_local_changes(p))
            })
            .map(|p| p.id)
            .collect()
    }

    pub(super) fn changed(&mut self) {
        if let Some(store) = &mut self.storage {
            store.dirty = true;
            if store.failure.is_none() {
                store.deadline = None;
            }
            store.revision = store.revision.wrapping_add(1);
        }
    }

    pub(super) fn poll(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let calendar = super::rules::dates::poll(self, clock, tx);
        #[cfg(target_os = "macos")]
        let scripted = self.script_poll(clock, tx);
        #[cfg(not(target_os = "macos"))]
        let scripted = false;
        if let Some(super::Rename::Axis(id, _) | super::Rename::AxisTitle(id, _)) = self.renaming
            && self.axis_chart(id).is_none()
        {
            self.end_rename(false);
            self.notice = Some("The chart changed. The axis edit was canceled.");
            tx.blur();
            tx.instant();
        }
        let p = &self.projects[self.current];
        let _ = self.ranging.take_if(|d| d.at(p).is_none());
        let notice = self.storage.as_mut().and_then(|s| s.notice.take());
        let repaired = notice.is_some();
        if let Some(notice) = notice {
            self.say(notice, tx);
        }
        self.projects[self.current].anchor();
        let apart = self.say_apart(tx);
        let grouped = self.release_rows(true, tx);
        let made_way = self.record_in_view();
        let opened = self.poll_excel(clock, tx);
        #[cfg(target_os = "macos")]
        let scripted = scripted | self.open_waiting(tx);
        let moved = self.say_selection(tx);
        let noticed = self.observe_notice(tx);
        self.refresh_menus(tx);
        #[cfg(target_os = "macos")]
        self.live_start();
        let hushed = self.hush(clock, tx);
        let released = self.release_sidebar(clock, tx);
        let arrived = self.receive_images(tx);
        let pictured = self.images.news();
        self.autosave(clock, tx)
            || hushed
            || moved
            || apart
            || made_way
            || grouped
            || released
            || arrived
            || opened
            || pictured
            || scripted
            || noticed
            || repaired
            || calendar
    }

    fn autosave(&mut self, clock: f64, tx: &mut Tx) -> bool {
        if let Some(store) = &mut self.storage {
            if store.dirty {
                store.first_dirty.get_or_insert(clock);
                if store
                    .job
                    .as_ref()
                    .is_some_and(|job| job.revision() != store.revision)
                {
                    store.after_snapshot.get_or_insert(clock);
                }
            }
        }
        let completed = self.complete_save(false, tx);
        let drafting = self.is_typing() || self.renaming.is_some() || self.captioning.is_some();
        let settled = self.settled();
        let gesturing = !settled && !self.initial_layout;
        let Some(store) = &mut self.storage else {
            return completed;
        };
        if store.job.is_some() {
            tx.wake_at(clock + 0.05);
            return completed;
        }
        if !store.dirty || self.slider_drag.is_some() {
            return completed;
        }
        let limit = store.first_dirty.unwrap_or(clock) + SAVE_WITHIN;
        let quiet = *store.deadline.get_or_insert(clock + SAVE_AFTER);
        let due = if store.failure.is_some() {
            quiet
        } else if drafting || gesturing {
            limit
        } else {
            quiet.min(limit)
        };
        if clock < due {
            tx.wake_at(due);
            return completed;
        }
        let workspace = Workspace::snapshot(self, gesturing);
        let pending = self.pending_projects();
        let store = self.storage.as_mut().unwrap();
        let revision = store.revision;
        store.after_snapshot = None;
        match save::Job::start(workspace, store, pending) {
            Ok(job) => {
                store.job = Some(job);
                tx.wake_at(clock + 0.05);
            }
            Err(err) => self.save_result(revision, HashSet::new(), Err(err), tx),
        }
        true
    }

    pub(super) fn complete_save(&mut self, wait: bool, tx: &mut Tx) -> bool {
        let Some(store) = &mut self.storage else {
            return false;
        };
        let Some(job) = &store.job else { return false };
        if !wait && !job.finished() {
            tx.wake_at(tx.clock() + 0.05);
            return false;
        }
        let (revision, pending, result) = store.job.take().unwrap().join();
        self.save_result(revision, pending, result, tx);
        true
    }

    fn flush_canvas(&mut self, tx: &mut Tx) {
        self.complete_save(true, tx);
        let Some(store) = self.storage.as_ref().filter(|s| s.dirty) else {
            return;
        };
        let revision = store.revision;
        let workspace = Workspace::capture(self);
        let unwritten = store.images.write(&workspace.images());
        let result = replace(&store.path, workspace, store.migrating_from, store.force);
        let result = result.map(|()| unwritten);
        self.save_result(revision, self.pending_projects(), result, tx);
    }

    fn save_result(
        &mut self,
        revision: u64,
        pending: HashSet<Uuid>,
        result: io::Result<images::Unwritten>,
        tx: &mut Tx,
    ) {
        let failure = match &result {
            Ok(unwritten) => self.lost_images(unwritten),
            Err(err) => Some(Failure {
                what: SAVE_FAILED.into(),
                why: err.to_string(),
                images: false,
            }),
        };
        let store = self.storage.as_mut().unwrap();
        match result {
            Ok(_) => {
                store.pending = pending;
                store.migrating_from = None;
                store.force = false;
                store.dirty = store.revision != revision;
                store.first_dirty = if store.dirty {
                    Some(store.after_snapshot.take().unwrap_or(tx.clock()))
                } else {
                    store.after_snapshot = None;
                    None
                };
            }
            Err(_) => store.force = true,
        }
        store.deadline = None;
        if let Some(failure) = &failure {
            let due = tx.clock() + RETRY_AFTER;
            store.dirty = true;
            store.deadline = Some(due);
            let before = store.failure.as_ref().map(|failure| &failure.what);
            if before != Some(&failure.what) {
                tx.announce(failure.what.clone(), rune::LiveRegion::Polite);
            }
            tx.wake_at(due);
        }
        store.failure = failure;
    }

    /// Which images on the canvases aren't saved. One that is gone by now doesn't matter.
    fn lost_images(&self, unwritten: &images::Unwritten) -> Option<Failure> {
        let mut lost: HashSet<_> = unwritten.iter().map(|(hash, _)| *hash).collect();
        let mut names = Vec::new();
        for p in self.projects.iter().chain(&self.deleted) {
            for (i, chart) in p.charts.iter().enumerate() {
                if chart
                    .image
                    .as_ref()
                    .is_some_and(|image| lost.remove(&image.hash))
                {
                    names.push(p.chart_title(i));
                }
            }
        }
        let (_, error) = unwritten.first()?;
        let first = names.first()?;
        let more = match names.len() {
            1 => String::new(),
            2 => " and another image".into(),
            n => format!(" and {} other images", n - 1),
        };
        Some(Failure {
            what: format!(
                "“{first}”{more} couldn’t be saved, and Tables will keep trying. Everything else is saved."
            ),
            why: images::reason(error),
            images: true,
        })
    }

    /// What isn't saved, if the last save failed.
    pub(super) fn save_failure(&self) -> Option<&str> {
        let failure = self.storage.as_ref()?.failure.as_ref()?;
        Some(&failure.what)
    }

    pub(super) fn save_status(&self) -> (&'static str, String, bool) {
        let Some(store) = &self.storage else {
            return (
                "Temporary preview",
                "This preview doesn’t save changes.".into(),
                false,
            );
        };
        if let Some(failure) = &store.failure {
            let status = match failure.images {
                true => "Image not saved · Retrying",
                false => "Save failed · Retrying",
            };
            return (status, failure.why.clone(), true);
        }
        let status = if self.is_typing()
            || self.renaming.is_some()
            || self.captioning.is_some()
            || self.sizing.is_some()
            || self.number_draft.is_some()
        {
            "Editing"
        } else if store.dirty {
            "Saving…"
        } else if store.pending.contains(&self.project().id) {
            "Saved locally"
        } else {
            "Saved"
        };
        (status, store.path.display().to_string(), false)
    }

    pub(super) fn leave(&mut self, tx: &mut Tx) {
        self.script_guide = None;
        self.templates = None;
        self.quick = None;
        self.quick_focus = None;
        if self.scripts.editor.is_some() {
            self.close_script(tx);
        }
        self.end_rename(true);
        self.finish(true, tx);
        self.await_images(LEAVING, tx);
        self.flush_canvas(tx);
    }

    #[cfg(test)]
    pub(super) fn hold_save(
        &mut self,
        began: std::sync::mpsc::Sender<std::thread::ThreadId>,
        go: std::sync::mpsc::Receiver<()>,
    ) {
        self.storage.as_mut().unwrap().gate = Some((began, go));
    }

    #[cfg(test)]
    pub(super) fn saving(&self) -> bool {
        self.storage.as_ref().is_some_and(|s| s.job.is_some())
    }

    pub(super) fn confirm_quit(&mut self, tx: &mut Tx) -> QuitResponse {
        if self.can_leave(tx, "Quit") {
            QuitResponse::Quit
        } else {
            QuitResponse::Defer
        }
    }

    pub(super) fn confirm_close(&mut self, tx: &mut Tx) -> CloseResponse {
        if self.can_leave(tx, "Close") {
            CloseResponse::Close
        } else {
            CloseResponse::Defer
        }
    }

    fn can_leave(&mut self, tx: &mut Tx, leave: &str) -> bool {
        if self.scripts.choice || self.scripts.running() && self.script_changed() {
            #[cfg(target_os = "macos")]
            self.stop_script(tx);
            tx.announce(
                "Choose Keep Changes or Undo Changes before closing.",
                rune::LiveRegion::Polite,
            );
            return false;
        }
        self.leave(tx);
        if !self.arriving.is_empty() {
            let answer = MessageDialog::new("Images are still being added.")
                .detail("They won’t be on your canvas if you don’t wait for them.")
                .button(MessageButton::cancel("Keep Editing"))
                .button(MessageButton::destructive(format!("{leave} Anyway")))
                .try_show();
            if answer.clicked() != Some(1) {
                return false;
            }
            self.arriving.clear();
        }
        if let Some(failure) = self.storage.as_ref().and_then(|s| s.failure.as_ref()) {
            let (title, discard) = match failure.images {
                true => ("An image couldn’t be saved.", "Anyway"),
                false => (
                    "Your latest canvas changes couldn’t be saved.",
                    "Without Saving",
                ),
            };
            let detail = match failure.images {
                true => format!("{}\n{}", failure.what, failure.why),
                false => failure.why.clone(),
            };
            let answer = MessageDialog::new(title)
                .detail(detail)
                .button(MessageButton::cancel("Keep Editing"))
                .button(MessageButton::destructive(format!("{leave} {discard}")))
                .try_show();
            if answer.clicked() != Some(1) {
                return false;
            }
            self.storage = None;
        }
        self.excel.cancel();
        true
    }
}
