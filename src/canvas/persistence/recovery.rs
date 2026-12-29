use super::super::{filters::Keep, rules::Rule};
use super::*;
use serde::de::DeserializeOwned;
use serde_json::Value;
type SavedCell = (u32, u32, String, Style);
#[derive(Default)]
pub(super) struct Repairs {
    unreadable: BTreeMap<&'static str, usize>,
    pub(super) changed: BTreeSet<&'static str>,
}
impl Repairs {
    fn failed(&mut self, what: &'static str, n: usize) {
        if n > 0 {
            *self.unreadable.entry(what).or_default() += n;
        }
    }
    fn set<T: PartialEq>(&mut self, value: &mut T, to: T, what: &'static str) {
        if *value != to {
            *value = to;
            self.changed.insert(what);
        }
    }
    fn id(&mut self, id: &mut Uuid, used: &mut HashSet<Uuid>) {
        if id.is_nil() || !used.insert(*id) {
            self.set(id, Uuid::new_v4(), "canvas and table identities");
            used.insert(*id);
        }
    }
    fn retain<T>(&mut self, values: &mut Vec<T>, what: &'static str, keep: impl FnMut(&T) -> bool) {
        let before = values.len();
        values.retain(keep);
        if before != values.len() {
            self.changed.insert(what);
        }
    }
    pub(super) fn message(&self) -> String {
        let mut parts = vec![];
        for (what, n) in &self.unreadable {
            let who = match (*n, *what) {
                (1, _) => format!("One {what}"),
                (_, "canvas") => format!("{n} canvases"),
                (_, "category") => format!("{n} categories"),
                _ => super::super::count(*n, what),
            };
            let was = if *n == 1 { "was" } else { "were" };
            parts.push(format!("{who} couldn’t be read and {was} left out."));
        }
        if !self.changed.is_empty() {
            parts.push(format!(
                "Some saved details were repaired or left out: {}.",
                self.changed.iter().copied().collect::<Vec<_>>().join(", ")
            ));
        }
        if self.changed.contains("automatic syncing") {
            parts.push("Automatic syncing is off. Review your changes before sending them.".into());
        }
        parts.join(" ")
    }
}

fn mapped(i: usize, map: &[Option<usize>]) -> Option<usize> {
    map.get(i).copied().flatten()
}
fn readable<T: DeserializeOwned>(
    value: Option<&mut Value>,
    what: &'static str,
    r: &mut Repairs,
) -> Vec<Option<usize>> {
    let Some(value) = value else { return vec![] };
    if !value.is_array() {
        r.failed(what, 1);
        *value = Value::Array(vec![]);
    }
    let mut map = vec![];
    let mut next = 0;
    value.as_array_mut().unwrap().retain(|entry| {
        let good = serde_json::from_value::<T>(entry.clone()).is_ok();
        map.push(good.then_some(next));
        next += usize::from(good);
        r.failed(what, usize::from(!good));
        good
    });
    map
}
fn or_default<T: Serialize + DeserializeOwned>(v: &mut Value, to: T, r: &mut Repairs) {
    if serde_json::from_value::<T>(v.clone()).is_err() {
        *v = serde_json::to_value(to).unwrap();
        r.changed.insert("canvas settings");
    }
}
fn map_json(value: &mut Value, map: &[Option<usize>]) {
    if let Some(i) = value.as_u64() {
        *value = mapped(i as usize, map).unwrap_or(usize::MAX).into();
    }
}
fn empty_project() -> SavedProject {
    SavedProject::from(&Project::new(
        "Canvas".into(),
        vec![Table::new("Table 1", crate::engine::Sheet::default())],
    ))
}
pub(super) fn metadata(t: &mut SavedTable, r: &mut Repairs) {
    let (cols, rows) = (t.cols, t.rows);
    let width_ok = |w: &(u32, f32)| w.0 < cols && w.1.is_finite();
    r.retain(&mut t.sheet.widths, "widths", width_ok);
    let mut rules = t.rules.clone();
    rules.retain(|rule| rule.area[1] < MAX_TABLE_COLS && rule.area[3] < MAX_TABLE_ROWS);
    rules.retain_mut(|rule| {
        let [left, right, top, bottom] = rule.area;
        if left > right || top > bottom || left >= cols || top >= rows {
            return false;
        }
        rule.area = [left, right.min(cols - 1), top, bottom.min(rows - 1)];
        true
    });
    r.set(&mut t.rules, rules, "highlighting rules");
    r.retain(&mut t.sort, "sorting", |(c, _)| *c < cols);
    let inside = |c| (c < cols).then_some(c);
    let filter = t.filter.clone().and_then(|f| f.moved(inside));
    r.set(&mut t.filter, filter, "filters");
    let categories = t.categories.clone().sound(cols);
    r.set(&mut t.categories, categories, "categories");
    let heights = rows::sound(t.heights.clone(), rows);
    r.set(&mut t.heights, heights, "row heights");
    let hidden = t.hidden_rows.range(..rows).copied().collect();
    r.set(&mut t.hidden_rows, hidden, "hidden rows");
    let hidden = t.hidden_cols.range(..cols).copied().collect();
    r.set(&mut t.hidden_cols, hidden, "hidden columns");
    let inputs = t.sheet.cells.iter().filter(|c| !c.2.is_empty());
    let inputs = inputs.map(|c| Pos::new(c.0, c.1));
    let notes = t.sheet.notes.iter().map(|n| Pos::new(n.0, n.1));
    let parts = merges::Parts::new([t.sheet.header, t.header_col, t.footer], rows);
    let sound = Merges::sound(&t.merges, [cols, rows], parts, inputs.chain(notes)).saved();
    let sound: HashSet<_> = sound.into_iter().filter(|_| t.pivot.is_none()).collect();
    r.retain(&mut t.merges, "merged cells", |area| sound.contains(area));
}
impl Workspace {
    pub(super) fn read(bytes: &[u8], r: &mut Repairs) -> io::Result<Self> {
        if let Ok(workspace) = serde_json::from_slice(bytes) {
            return Ok(workspace);
        }
        let mut json: Value = serde_json::from_slice(bytes)?;
        let version = json["version"]
            .as_u64()
            .ok_or_else(|| invalid("Invalid library version."))?;
        if !(1..=u64::from(VERSION)).contains(&version) {
            return Err(invalid("Tables can’t read this library’s format."));
        }
        if !json["current"].is_u64() {
            json["chart_preview"] = Value::Null;
        }
        or_default(&mut json["current"], 0usize, r);
        or_default(&mut json["window"], super::super::WINDOW, r);
        for field in ["sidebar", "inspector", "autocompleting"] {
            or_default(&mut json[field], true, r);
        }
        or_default(&mut json["chart_preview"], None::<SavedSource>, r);
        let current = json["current"].as_u64().unwrap_or(0) as usize;
        let mut current_tables = vec![];
        for key in ["projects", "deleted"] {
            let invalid_list = || invalid("Invalid canvas list.");
            let projects = json[key].as_array_mut().ok_or_else(invalid_list)?;
            for (i, p) in projects.iter_mut().enumerate() {
                if !p.is_object() {
                    continue;
                }
                // Google links keep their existing, strict validation.
                if let Some(link) = p.get("google") {
                    serde_json::from_value::<Option<google::Link>>(link.clone())?;
                }
                or_default(&mut p["id"], Uuid::nil(), r);
                or_default(&mut p["active"], (0usize, 0u32, 0u32), r);
                or_default(&mut p["far"], None::<(u32, u32)>, r);
                if let Some(headed) = p.get_mut("headed") {
                    or_default(headed, false, r);
                }
                or_default(&mut p["chart"], None::<usize>, r);
                or_default(&mut p["pan"], [0.0f32; 2], r);
                or_default(&mut p["zoom"], 1.0f32, r);
                if let Some(tables) = p["tables"].as_array_mut() {
                    for t in tables {
                        if !t.is_object() {
                            continue;
                        }
                        if let Some(id) = t.get("sheet_id") {
                            serde_json::from_value::<Option<i32>>(id.clone())?;
                        }
                        or_default(&mut t["id"], Uuid::nil(), r);
                        if let Some(sheet) = t.get_mut("sheet") {
                            readable::<SavedCell>(sheet.get_mut("cells"), "cell", r);
                            readable::<(u32, f32)>(sheet.get_mut("widths"), "column width", r);
                            readable::<(u32, u32, String)>(sheet.get_mut("notes"), "note", r);
                        }
                        readable::<Rule>(t.get_mut("rules"), "highlighting rule", r);
                        readable::<(u32, bool)>(t.get_mut("sort"), "sort", r);
                        readable::<u32>(t.get_mut("hidden_rows"), "hidden row", r);
                        readable::<u32>(t.get_mut("hidden_cols"), "hidden column", r);
                        readable::<[u32; 4]>(t.get_mut("merges"), "merged cell", r);
                        if let Some(heights) = t.get_mut("heights").and_then(Value::as_object_mut) {
                            let before = heights.len();
                            heights.retain(|row, h| {
                                row.parse::<u32>().is_ok()
                                    && serde_json::from_value::<f32>(h.clone()).is_ok()
                            });
                            r.failed("row height", before - heights.len());
                        }
                        if let Some(columns) = t.pointer_mut("/filter/columns") {
                            readable::<(u32, Keep)>(Some(columns), "filter", r);
                        }
                        if let Some(filter) = t.get_mut("filter")
                            && serde_json::from_value::<Option<Filter>>(filter.clone()).is_err()
                        {
                            *filter = Value::Null;
                            r.failed("filter", 1);
                        }
                        if let Some(categories) = t.get_mut("categories")
                            && serde_json::from_value::<Categories>(categories.clone()).is_err()
                        {
                            *categories = serde_json::json!({});
                            r.failed("category", 1);
                        }
                    }
                }
                let map = readable::<SavedTable>(Some(&mut p["tables"]), "table", r);
                if key == "projects" && i == current {
                    current_tables = map.clone();
                }
                for field in ["order", "selected"] {
                    readable::<usize>(Some(&mut p[field]), "table selection", r);
                    for index in p[field].as_array_mut().unwrap() {
                        map_json(index, &map);
                    }
                }
                map_json(&mut p["active"][0], &map);
                if let Some(charts) = p.get_mut("charts").and_then(Value::as_array_mut) {
                    for chart in charts {
                        if let Some(shape) = chart.get("shape").filter(|v| !v.is_null()) {
                            serde_json::from_value::<crate::canvas::shapes::Spec>(shape.clone())?;
                        }
                        if chart.is_object() {
                            or_default(&mut chart["id"], Uuid::nil(), r);
                        }
                        if let Some(table) = chart.get_mut("table") {
                            map_json(table, &map);
                        }
                    }
                }
                let charts = readable::<SavedChart>(p.get_mut("charts"), "chart", r);
                map_json(&mut p["chart"], &charts);
                if let Some(layers) = p.get_mut("stacking") {
                    or_default(layers, Vec::<SavedLayer>::new(), r);
                    for layer in layers.as_array_mut().unwrap() {
                        for (kind, map) in [("table", &map), ("chart", &charts)] {
                            if let Some(i) = layer.get_mut(kind) {
                                map_json(i, map);
                            }
                        }
                    }
                }
            }
            let map = readable::<SavedProject>(Some(&mut json[key]), "canvas", r);
            if key == "projects" {
                if mapped(current, &map).is_none() {
                    json["chart_preview"] = Value::Null;
                }
                map_json(&mut json["current"], &map)
            }
        }
        if let Some(table) = json["chart_preview"].get_mut("table") {
            map_json(table, &current_tables);
        }
        Ok(serde_json::from_value(json)?)
    }
    pub(super) fn repair(&mut self, r: &mut Repairs) {
        if self.current >= self.projects.len() {
            self.chart_preview = None;
        }
        if self.projects.is_empty() {
            self.projects.push(empty_project());
            r.changed.insert("canvases");
        }
        let current = self.current.min(self.projects.len() - 1);
        r.set(&mut self.current, current, "canvas selection");
        let window = [self.window.0, self.window.1].map(|v| v.max(1.0).min(65536.0));
        r.set(&mut self.window, (window[0], window[1]), "window size");
        let mut ids = HashSet::new();
        let projects = self.projects.iter_mut().chain(&mut self.deleted);
        for (index, p) in projects.enumerate() {
            if p.name.trim().is_empty() {
                r.set(&mut p.name, "Canvas".into(), "canvas names")
            }
            if !(MIN_ZOOM..=MAX_ZOOM).contains(&p.zoom) {
                r.set(&mut p.zoom, 1.0, "zoom");
            }
            let pan = p.pan.map(|v| if v.is_finite() { v } else { 0.0 });
            r.set(&mut p.pan, pan, "canvas position");
            let mut free = MAX_COLS;
            let mut map = vec![];
            let mut next = 0;
            let mut names = HashSet::new();
            p.tables.retain_mut(|t| {
                let good = (1..=MAX_TABLE_COLS.min(free)).contains(&t.cols)
                    && (1..=MAX_TABLE_ROWS).contains(&t.rows)
                    && !t.name.trim().is_empty()
                    && t.position.into_iter().all(f32::is_finite)
                    && names.insert(t.name.to_uppercase());
                map.push(good.then_some(next));
                if !good {
                    r.changed.insert("tables");
                    return false;
                }
                next += 1;
                let (cols, rows) = (t.cols, t.rows);
                free -= cols;
                let sheet = &mut t.sheet;
                r.retain(&mut sheet.cells, "cells", |c| c.0 < cols && c.1 < rows);
                r.retain(&mut sheet.notes, "notes", |c| c.0 < cols && c.1 < rows);
                metadata(t, r);
                true
            });
            if p.tables.is_empty() {
                p.tables = empty_project().tables;
                r.changed.insert("tables");
            }
            let mut sources: BTreeMap<Uuid, Option<Uuid>> = BTreeMap::new();
            r.id(&mut p.id, &mut ids);
            for t in &mut p.tables {
                let old = t.id;
                r.id(&mut t.id, &mut ids);
                sources
                    .entry(old)
                    .and_modify(|id| *id = None)
                    .or_insert((!old.is_nil()).then_some(t.id));
            }
            for t in &mut p.tables {
                if let Some(pivot) = &mut t.pivot {
                    match sources.get(&pivot.source).copied().flatten() {
                        Some(id) if id != t.id => r.set(&mut pivot.source, id, "pivot table links"),
                        _ => {
                            t.pivot = None;
                            r.changed.insert("pivot tables (now ordinary tables)");
                        }
                    }
                }
            }
            if index == self.current
                && let Some(source) = &mut self.chart_preview
            {
                let table = mapped(source.table, &map).unwrap_or(usize::MAX);
                r.set(&mut source.table, table, "chart selection");
            }
            for (indices, complete) in [(&mut p.order, true), (&mut p.selected, false)] {
                let mut seen = vec![false; p.tables.len()];
                let mut fixed: Vec<_> = indices
                    .iter()
                    .filter_map(|&i| mapped(i, &map))
                    .filter(|&i| !std::mem::replace(&mut seen[i], true))
                    .collect();
                if complete {
                    fixed.extend((0..seen.len()).filter(|&i| !seen[i]))
                }
                r.set(indices, fixed, "table order and selection");
            }
            let i = mapped(p.active.0, &map).unwrap_or(0);
            let (cols, rows) = (p.tables[i].cols, p.tables[i].rows);
            let active = (i, p.active.1.min(cols - 1), p.active.2.min(rows - 1));
            r.set(&mut p.active, active, "cell selection");
            let far = p.far.map(|(c, r)| (c.min(cols - 1), r.min(rows - 1)));
            r.set(&mut p.far, far, "cell selection");
            let chart = p
                .chart
                .filter(|&i| i < p.charts.len() && p.selected.is_empty());
            r.set(&mut p.chart, chart, "chart selection");
            let mut seen = HashSet::new();
            let layers = p.stacking.iter().filter_map(|layer| match *layer {
                SavedLayer::Table(i) => mapped(i, &map).map(SavedLayer::Table),
                SavedLayer::Chart(i) => (i < p.charts.len()).then_some(*layer),
            });
            let layers = layers
                .chain(p.usual_stacking())
                .filter(|layer| seen.insert(*layer))
                .collect();
            r.set(&mut p.stacking, layers, "drawing order");
            for c in &mut p.charts {
                let table = mapped(c.source.table, &map).unwrap_or(usize::MAX);
                let [left, top, right, bottom] = c.source.range;
                if p.tables.get(table).is_none_or(|t| {
                    left > right || top > bottom || right >= t.cols || bottom >= t.rows
                }) {
                    c.source = SavedSource::new(0, Rect::cell(Pos::new(0, 0)));
                    c.unlinked = true;
                    r.changed.insert("chart data");
                } else {
                    c.source.table = table
                }
                let inside = c.source.range[0]..=c.source.range[2];
                let series = c.series.filter(|col| !c.unlinked && inside.contains(col));
                r.set(&mut c.series, series, "chart series");
                let labels = c
                    .pivot_labels
                    .as_ref()
                    .filter(|_| !c.unlinked)
                    .map(|labels| {
                        let mut seen = HashSet::new();
                        labels
                            .iter()
                            .copied()
                            .filter(|col| *col < p.tables[c.source.table].cols && seen.insert(*col))
                            .collect()
                    });
                r.set(&mut c.pivot_labels, labels, "chart categories");
                let at = c
                    .position
                    .map(|v| if v.is_finite() { v.max(0.0) } else { 0.0 });
                r.set(&mut c.position, at, "chart positions");
                for (axis, value) in c.size.iter_mut().enumerate() {
                    if c.kind == ChartKind::Text
                        && c.shape.is_none()
                        && axis == 1
                        && value.is_finite()
                    {
                        continue;
                    }
                    let size = value.max(least(c.kind)[axis]);
                    let size = size.min(charts::MAX_SIZE[axis]);
                    r.set(value, size, "chart sizes");
                }
            }
        }
        let p = &self.projects[self.current];
        if self.chart_preview.as_ref().is_some_and(|s| {
            let [left, top, right, bottom] = s.range;
            p.chart.is_none()
                || p.tables.get(s.table).is_none_or(|t| {
                    left > right || top > bottom || right >= t.cols || bottom >= t.rows
                })
        }) {
            self.chart_preview = None;
            r.changed.insert("chart selection");
        }
        if !r.unreadable.is_empty() || !r.changed.is_empty() {
            for p in self.projects.iter_mut().chain(&mut self.deleted) {
                if let Some(link) = &mut p.google
                    && matches!(link.live, google::Auto::Both | google::Auto::Paused)
                {
                    link.live = google::Auto::Off;
                    r.changed.insert("automatic syncing");
                }
            }
        }
    }
}
