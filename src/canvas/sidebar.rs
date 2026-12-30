use super::{Canvas, Project, Rename, charts::ChartKind, names, view};
use crate::theme::{Theme, font, icons};
use crate::ui::{deleted_menu, icon_button, kit, selected_fill};
use rune::{
    Align, Current, Cursor, El, GrowthSpec, Icon, PointerPress, ScrollSpec, Tx, col, el, icon, row,
    text, text_input,
};
use rune_kit::ScrollBar;
use std::collections::HashMap;
use std::rc::Rc;
use uuid::Uuid;

pub(super) const WIDTH: f32 = 208.0;
const ROW_HEIGHT: f32 = 28.0;

pub(super) static COLLAPSED: Icon = Icon::svg(
    "project-collapsed",
    r#"<svg viewBox="0 0 12 12" fill="currentColor"><path d="M3 1.5L10 6L3 10.5Z"/></svg>"#,
);
pub(super) static EXPANDED: Icon = Icon::svg(
    "project-expanded",
    r#"<svg viewBox="0 0 12 12" fill="currentColor"><path d="M1.5 3L6 10L10.5 3Z"/></svg>"#,
);

pub(super) fn sidebar(s: &Canvas, t: &Theme, lights: f32) -> El {
    let top = row()
        .w_full()
        .h(view::BAR)
        .items_center()
        .pl(if lights > 0.0 { lights + 8.0 } else { 18.0 })
        .pr(12.0)
        .gap(2.0)
        .window_drag()
        .child(if lights > 0.0 {
            el().grow(1.0)
        } else {
            text("Tables")
                .font(font(15.0, 600.0))
                .color(t.text)
                .grow(1.0)
        })
        .child(
            icon_button(t, "sidebar-toggle", "Hide Sidebar", &icons::SIDEBAR, false)
                .on_press(Canvas::toggle_sidebar),
        )
        .child(
            icon_button(t, "new-canvas", "New Canvas", &icons::COMPOSE, false)
                .on_press(Canvas::new_project),
        );
    let mut list = col()
        .key("canvas-list")
        .on_mount(|s: &mut Canvas, tx: &mut Tx| {
            tx.scroll_key_to(format!("project-{}", s.current), 0.0);
        })
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(10.0)
        .pb(12.0)
        .gap(2.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    let mut matches = matching(s).peekable();
    if matches.peek().is_none() {
        list = list.child(
            text("Nothing matches this search.")
                .key("sidebar-empty-search")
                .font(font(13.0, 400.0))
                .color(t.muted)
                .align(Align::Center)
                .w_full()
                .mt(24.0),
        );
    } else {
        list = list.children(matches.map(|hit| entry(s, t, hit)));
    }

    #[cfg(target_os = "macos")]
    let google = Some(super::google::panel::sidebar(s, t));
    #[cfg(not(target_os = "macos"))]
    let google: Option<El> = None;
    row()
        .key("sidebar")
        .w(WIDTH)
        .h_full()
        .fill(t.sidebar)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .child(top)
                .child(search(s, t))
                .child(
                    text("Canvases")
                        .font(font(12.0, 600.0))
                        .color(t.muted)
                        .mx(20.0)
                        .mt(14.0)
                        .mb(6.0),
                )
                .child(list.scroll_bar(&kit(t)))
                .children((!s.deleted.is_empty()).then(|| recently_deleted(s, t)))
                .children(google),
        )
        .child(el().w(1.0).h_full().fill(t.edge))
}

struct Match {
    project: usize,
    by_name: bool,
    expanded: bool,
    objects: Vec<Object>,
}

#[derive(Clone, Copy)]
enum Object {
    Table(usize),
    Chart(usize),
    Missing(bool, Uuid),
}

struct HeldProject {
    by_name: bool,
    expanded: bool,
    objects: Vec<(bool, Uuid)>,
}

pub(super) struct Hold {
    query: String,
    until: f64,
    projects: HashMap<Uuid, HeldProject>,
}

fn chart_name(s: &Canvas, i: usize, j: usize) -> String {
    if i == s.current {
        if let Some(plot) = s.curves_now(j) {
            return s.projects[i].charts[j]
                .title
                .clone()
                .unwrap_or_else(|| plot.title());
        }
        super::charts::title(s, j).into()
    } else {
        s.projects[i].chart_title(j)
    }
}

fn matching(s: &Canvas) -> impl Iterator<Item = Match> {
    let q = s.search.text.trim().to_lowercase();
    s.projects
        .iter()
        .enumerate()
        .filter_map(move |(i, project)| {
            if let Some(hold) = s.sidebar_hold.as_ref().filter(|h| h.query == q) {
                let held = hold.projects.get(&project.id)?;
                let objects: HashMap<_, _> = project
                    .tables
                    .iter()
                    .enumerate()
                    .map(|(j, t)| (t.id, Object::Table(j)))
                    .chain(
                        project
                            .charts
                            .iter()
                            .enumerate()
                            .map(|(j, c)| (c.id, Object::Chart(j))),
                    )
                    .collect();
                return Some(Match {
                    project: i,
                    by_name: held.by_name,
                    expanded: held.expanded,
                    objects: held
                        .objects
                        .iter()
                        .map(|&(chart, id)| {
                            objects
                                .get(&id)
                                .copied()
                                .unwrap_or(Object::Missing(chart, id))
                        })
                        .collect(),
                });
            }

            let by_name = q.is_empty() || project.name.to_lowercase().contains(&q);
            // Searching reveals matches without changing saved disclosure state.
            let expanded = if q.is_empty() {
                project.tables_expanded
            } else {
                !s.search_collapsed.contains(&project.id)
            };
            let objects = if !expanded && by_name {
                vec![]
            } else {
                let tables = project
                    .tables
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| by_name || t.name.to_lowercase().contains(&q))
                    .map(|(j, _)| Object::Table(j));
                let indices: HashMap<_, _> = project
                    .charts
                    .iter()
                    .enumerate()
                    .map(|(j, c)| (c.id, j))
                    .collect();
                let charts = project
                    .layer_order()
                    .into_iter()
                    .filter_map(|layer| match layer {
                        super::layers::Layer::Chart(id) => Some(indices[&id]),
                        _ => None,
                    })
                    .filter(|&j| {
                        by_name
                            || chart_name(s, i, j)
                                .replace('\n', " ")
                                .to_lowercase()
                                .contains(&q)
                    })
                    .map(Object::Chart);
                tables.chain(charts).collect()
            };
            (by_name || !objects.is_empty()).then_some(Match {
                project: i,
                by_name,
                expanded,
                objects,
            })
        })
}

pub(super) fn visible_canvases(s: &Canvas) -> Vec<Uuid> {
    matching(s).map(|hit| s.projects[hit.project].id).collect()
}

fn search(s: &Canvas, t: &Theme) -> El {
    let field = text_input(&s.search, font(13.0, 400.0))
        .key("canvas-search")
        .label("Search canvases, tables, charts, text boxes and images")
        .placeholder("Search", t.muted)
        .single_line()
        .color(t.text)
        .caret(t.accent, t.accent.alpha(0.25))
        .align_y(Align::Center)
        .no_focus_ring()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .on_edit(|s: &mut Canvas| &mut s.search)
        .on_input_change(|s: &mut Canvas, tx: &mut Tx| {
            s.sidebar_hold = None;
            s.search_collapsed.clear();
            tx.scroll_to_instant("canvas-list", 0.0, 0.0);
        })
        .on_focus_change(|s: &mut Canvas, on, tx| {
            if on {
                s.focus_search(tx);
            }
        })
        .on_submit(|s: &mut Canvas, tx| {
            let first = matching(s).next();
            if let Some(hit) = first {
                if hit.by_name || !hit.expanded {
                    s.switch_project(hit.project, tx);
                } else {
                    let p = &s.projects[hit.project];
                    let (id, chart) = match hit.objects[0] {
                        Object::Table(j) => (p.tables[j].id, false),
                        Object::Chart(j) => (p.charts[j].id, true),
                        Object::Missing(chart, id) => (id, chart),
                    };
                    s.open_object(p.id, id, chart, tx);
                }
            }
        });
    let search = row()
        .mx(12.0)
        .h(30.0)
        .px(8.0)
        .gap(6.0)
        .items_center()
        .radius(8.0)
        .fill(t.field)
        .child(icon(&icons::SEARCH, 15.0).color(t.muted))
        .child(field);
    if s.search.text.is_empty() {
        return search;
    }
    search.child(
        el().key("clear-search")
            .role("button")
            .label("Clear Search")
            .size(18.0, 18.0)
            .center()
            .radius(9.0)
            .hover(t.hover)
            .preserve_focus_on_press(true)
            .child(icon(&icons::CLOSE, 13.0).color(t.muted))
            .on_press(|s: &mut Canvas, tx: &mut Tx| {
                s.search.clear();
                s.sidebar_hold = None;
                s.search_collapsed.clear();
                tx.scroll_key_to(format!("project-{}", s.current), 0.0);
            }),
    )
}

fn entry(s: &Canvas, t: &Theme, hit: Match) -> El {
    let i = hit.project;
    let group = col()
        .key(format!("canvas-group-{}", s.projects[i].id))
        .w_full();
    let header = project_header(s, t, i, hit.expanded);
    if !hit.expanded {
        return group.child(header);
    }
    // Only mount names in and near the sidebar viewport, even when several
    // large spreadsheets are open at the same time.
    let rows = Rc::new(hit.objects);
    let keys = rows.clone();
    let theme = *t;
    let tables = col()
        .key(format!("project-tables-{i}"))
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            rows.len(),
            ROW_HEIGHT,
            move |s: &Canvas, r| match keys[r] {
                Object::Table(j) if i == s.current => format!("jump-table-{j}").into(),
                Object::Table(j) => format!("jump-table-{i}-{j}").into(),
                Object::Chart(j) => format!("jump-chart-{}", s.projects[i].charts[j].id).into(),
                Object::Missing(true, id) => format!("jump-chart-{id}").into(),
                Object::Missing(false, id) => format!("jump-table-removed-{id}").into(),
            },
            move |s: &Canvas, r| match rows[r] {
                Object::Table(j) => table_row(s, &theme, i, j),
                Object::Chart(j) => chart_row(s, &theme, i, j),
                Object::Missing(chart, id) => {
                    let project = s.projects[i].id;
                    el().role("button")
                        .label("This object isn’t there any more.")
                        .h(ROW_HEIGHT)
                        .w_full()
                        .focusable(true)
                        .on_press(move |s: &mut Canvas, tx: &mut Tx| {
                            s.open_object(project, id, chart, tx)
                        })
                }
            },
        );
    group.child(header).child(tables)
}

fn disclosure(s: &Canvas, t: &Theme, i: usize, expanded: bool) -> El {
    let (glyph, action) = if expanded {
        (&EXPANDED, "Hide")
    } else {
        (&COLLAPSED, "Show")
    };
    el().key(format!("project-disclosure-{i}"))
        .role("button")
        .label(format!("{action} objects in {}", s.projects[i].name))
        .help(format!("{action} objects"))
        .expanded(expanded)
        .focusable(true)
        .preserve_focus_on_press(true)
        .size(24.0, 28.0)
        .center()
        .radius(5.0)
        .cursor(Cursor::Pointer)
        .hover(t.hover)
        .press(t.press)
        .child(icon(glyph, 12.0).color(t.secondary))
        .on_press(move |s: &mut Canvas, tx: &mut Tx| {
            s.sidebar_hold = None;
            let project = &mut s.projects[i];
            if s.search.text.trim().is_empty() {
                project.tables_expanded = !expanded;
                s.changed();
            } else if expanded {
                s.search_collapsed.insert(project.id);
            } else {
                s.search_collapsed.remove(&project.id);
            }
            tx.instant();
        })
}

fn project_header(s: &Canvas, t: &Theme, i: usize, expanded: bool) -> El {
    let project = &s.projects[i];
    let id = project.id;
    let current = i == s.current;
    let mut count = match project.tables.len() {
        1 => "1 table".to_string(),
        n => format!("{n} tables"),
    };
    let words = ChartKind::Text;
    let charts = project.charts.iter();
    let charts = charts.filter(|c| c.kind != words && c.image.is_none());
    match charts.count() {
        0 => {}
        1 => count.push_str(" · 1 chart"),
        n => count.push_str(&format!(" · {n} charts")),
    }
    match project
        .charts
        .iter()
        .filter(|c| c.kind == words && c.shape.is_none())
        .count()
    {
        0 => {}
        1 => count.push_str(" · 1 text box"),
        n => count.push_str(&format!(" · {n} text boxes")),
    }
    let shapes = project.charts.iter().filter(|c| c.shape.is_some()).count();
    if shapes > 0 {
        count.push_str(&format!(" · {}", super::count(shapes, "shape")));
    }
    let images = project.images().count();
    if images > 0 {
        count.push_str(&format!(" · {}", super::count(images, "image")));
    }
    let item = row()
        .key(format!("project-{i}"))
        .w_full()
        .h(50.0)
        .items_center()
        .radius(8.0);
    let item = if current {
        item.fill(selected_fill(t))
    } else {
        item.hover(t.hover)
    };
    if current && s.renaming == Some(Rename::Project) {
        return item.px(6.0).child(view::name_field(s, t, Rename::Project));
    }
    let item = item
        .on_secondary_press(move |s: &mut Canvas, at: PointerPress, tx: &mut Tx| {
            s.canvas_menu(id, at, tx);
        })
        .on_payload_drop_as(move |s: &mut Canvas, source: &super::canvas_order::Dragged, point, tx| {
            s.pressing = false;
            s.move_canvas(source.0, id, point.y < 25.0, tx);
        })
        .pl(3.0)
        .child(disclosure(s, t, i, expanded))
        .child(
            col()
                .key(format!("canvas-open-{id}"))
                .role("button")
                .label(format!("{}, {count}", project.name))
                .help(&project.name)
                .focusable(true)
                .grow(1.0)
                .min_w(0.0)
                .pr(4.0)
                .py(8.0)
                .gap(2.0)
                .on_press(move |s: &mut Canvas, tx: &mut Tx| {
                    s.end_range(false, tx);
                    s.switch_project(i, tx);
                })
                .on_double_press(Canvas::rename_project)
                .preserve_focus_on_press(s.is_typing() || s.editing.is_some())
                .a11y_action("menu", "Menu for Canvas", move |s: &mut Canvas, tx: &mut Tx| {
                    s.canvas_menu(id, format!("canvas-open-{id}"), tx);
                })
                .draggable(move |s: &Canvas| {
                    (!s.pressing && !s.panning && !s.command_blocked() && s.projects.len() > 1)
                        .then(|| rune::DragPayload::new(super::canvas_order::Dragged(id)))
                })
                .drag_preview_label(project.name.clone())
                .on_payload_drag_start(|s: &mut Canvas, _, _| s.pressing = true)
                .on_payload_drag_end(move |s: &mut Canvas, _, tx| {
                    s.pressing = false;
                    s.restore_canvas_focus(id, tx);
                    tx.instant();
                })
                .child(
                    text(&project.name)
                        .font(font(13.0, 600.0))
                        .color(t.text)
                        .truncate(),
                )
                .child(
                    row()
                        .items_center()
                        .gap(4.0)
                        .children(project.google.as_ref().map(|_| {
                            icon(&icons::CLOUD, 14.0)
                                .key(format!("project-google-{i}"))
                                .label("Imported from Google Sheets")
                                .help("Linked to Google Sheets. Your edits stay on this Mac until you send them.")
                                .color(t.muted)
                        }))
                        .child(
                            text(count)
                                .shrink()
                                .truncate_fade()
                                .font(font(12.0, 400.0))
                                .color(if current { t.secondary } else { t.muted }),
                        ),
                ),
        );
    if !current {
        return item;
    }
    item.pr(6.0).child(
        icon_button(t, "rename-canvas", "Rename Canvas", &icons::PENCIL, false)
            .on_press(Canvas::rename_project),
    )
}

impl Project {
    /// Whether a table is selected, or has the cell being edited when none is.
    pub(super) fn marks_table(&self, i: usize) -> bool {
        match self.selected.as_slice() {
            [] => self.active.0 == i && self.chart.is_none(),
            selected => selected.contains(&i),
        }
    }
}

fn table_row(s: &Canvas, t: &Theme, i: usize, j: usize) -> El {
    let project = &s.projects[i];
    let table = &project.tables[j];
    let (project_id, id) = (project.id, table.id);
    let active = i == s.current && project.marks_table(j);
    let item = row();
    let item = match active {
        true => item.current(Current::True),
        false => item,
    };
    item.role("button")
        .label(format!("Go to {} in {}", table.name, project.name))
        .help(&table.name)
        .focusable(true)
        .press_on_return()
        .h(ROW_HEIGHT)
        .w_full()
        .pl(26.0)
        .pr(8.0)
        .gap(8.0)
        .items_center()
        .radius(6.0)
        .cursor(Cursor::Pointer)
        .hover(t.hover)
        .press(t.press)
        .child(el().size(7.0, 7.0).radius(3.5).fill(t.ink(table.tint)))
        .child(
            text(&table.name)
                .grow(1.0)
                .min_w(0.0)
                .truncate()
                .font(font(12.5, if active { 600.0 } else { 400.0 }))
                .color(if active { t.text } else { t.secondary }),
        )
        .on_press(move |s: &mut Canvas, tx: &mut Tx| s.open_object(project_id, id, false, tx))
        .on_secondary_press(move |s: &mut Canvas, at, tx| {
            if let Some((p, j)) = s.object_at(project_id, id, false, tx) {
                if p != s.current {
                    s.switch_project(p, tx);
                }
                s.table_menu(j, at, tx);
            }
        })
}

fn chart_row(s: &Canvas, t: &Theme, i: usize, j: usize) -> El {
    let p = &s.projects[i];
    let chart = &p.charts[j];
    let name = chart_name(s, i, j);
    let (project, id) = (p.id, chart.id);
    let active = i == s.current && p.chart == Some(j);
    let kind = chart.object_kind();
    let glyph = if chart.shape.is_some() {
        &super::shapes::ICON
    } else if chart.kind == ChartKind::Text {
        &view::WORDS
    } else if chart.image.is_some() {
        &super::images::ICON
    } else {
        &icons::CHART
    };
    let item = row()
        .role("button")
        .label(format!("Go to {kind} “{name}” in {}", p.name))
        .help(name.clone())
        .focusable(true)
        .press_on_return()
        .h(ROW_HEIGHT)
        .w_full()
        .pl(26.0)
        .pr(8.0)
        .gap(8.0)
        .items_center()
        .radius(6.0)
        .cursor(Cursor::Pointer)
        .hover(t.hover)
        .press(t.press)
        .child(icon(glyph, 14.0).color(t.secondary))
        .child(
            text(name)
                .grow(1.0)
                .min_w(0.0)
                .truncate()
                .font(font(12.5, if active { 600.0 } else { 400.0 }))
                .color(if active { t.text } else { t.secondary }),
        )
        .on_press(move |s: &mut Canvas, tx: &mut Tx| {
            s.hold_sidebar(tx);
            s.open_object(project, id, true, tx);
        })
        .preserve_focus_on_press(s.renaming.is_some())
        .on_double_press(move |s: &mut Canvas, tx: &mut Tx| {
            s.sidebar_hold = None;
            let Some((p, j)) = s.object_at(project, id, true, tx) else {
                return;
            };
            if p != s.current {
                s.switch_project(p, tx);
            }
            s.open_object(project, id, true, tx);
            if s.project().charts[j].kind == ChartKind::Text {
                s.edit_text(tx);
            } else {
                s.rename(Rename::Chart(j), tx);
            }
        })
        .on_secondary_press(move |s: &mut Canvas, at, tx| s.chart_menu(project, id, at, tx));
    if active {
        return item.current(Current::True);
    }
    item
}

impl Canvas {
    fn hold_sidebar(&mut self, tx: &mut Tx) {
        // A first click can commit a draft or cancel a preview and otherwise move the next target.
        let query = self.search.text.trim().to_lowercase();
        if query.is_empty() {
            return;
        }
        let until = tx.clock() + 2.0 * tx.double_click_interval();
        if let Some(hold) = &mut self.sidebar_hold
            && hold.query == query
            && hold.until >= tx.clock()
        {
            hold.until = until;
        } else {
            self.sidebar_hold = None;
            let projects = matching(self)
                .map(|hit| {
                    let p = &self.projects[hit.project];
                    let objects = hit
                        .objects
                        .iter()
                        .map(|&object| match object {
                            Object::Table(j) => (false, p.tables[j].id),
                            Object::Chart(j) => (true, p.charts[j].id),
                            Object::Missing(chart, id) => (chart, id),
                        })
                        .collect();
                    (
                        p.id,
                        HeldProject {
                            by_name: hit.by_name,
                            expanded: hit.expanded,
                            objects,
                        },
                    )
                })
                .collect();
            self.sidebar_hold = Some(Hold {
                query,
                until,
                projects,
            });
        }
        tx.wake_at(until);
    }

    pub(super) fn release_sidebar(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let Some(hold) = &self.sidebar_hold else {
            return false;
        };
        if clock >= hold.until {
            self.sidebar_hold = None;
            return true;
        }
        tx.wake_at(hold.until);
        false
    }

    /// Duplicates or deletes the open canvas.
    pub(super) fn canvas_action(&mut self, id: &str, tx: &mut Tx) {
        project_pick(self, self.current, Some(id), tx);
    }

    pub(super) fn object_at(
        &mut self,
        project: Uuid,
        id: Uuid,
        chart: bool,
        tx: &mut Tx,
    ) -> Option<(usize, usize)> {
        if self.pressing
            || self.panning
            || self.resizing.is_some()
            || self.pull.is_some()
            || !self.drag_origins.is_empty()
        {
            self.refuse("Finish dragging before selecting another object.", tx);
            return None;
        }
        let found = self
            .projects
            .iter()
            .position(|p| p.id == project)
            .and_then(|i| {
                let p = &self.projects[i];
                let j = if chart {
                    p.charts.iter().position(|c| c.id == id)
                } else {
                    p.tables.iter().position(|t| t.id == id)
                };
                j.map(|j| (i, j))
            });
        if found.is_none() {
            self.refuse("This object isn’t there any more.", tx);
        }
        found
    }

    pub(super) fn open_object(&mut self, project: Uuid, id: Uuid, chart: bool, tx: &mut Tx) {
        let Some((p, j)) = self.object_at(project, id, chart, tx) else {
            return;
        };
        if self.current != p {
            self.switch_project(p, tx);
        }
        if !chart {
            return self.jump_table(j, tx);
        }
        self.select_chart(j, tx);
        self.project_mut().leave_overview();
        let [w, h] = self.world_viewport();
        let p = self.project();
        let edge = super::layout::EDGE / p.zoom;
        let [x, y] = p.charts[j].position.get();
        let [width, height] = p.charts[j].size;
        p.pan_to([
            ((w - width) / 2.0).max(edge) - x,
            ((h - height) / 2.0).max(edge) - y,
        ]);
        tx.instant();
    }

    pub(super) fn jump_table(&mut self, index: usize, tx: &mut Tx) {
        self.end_rename(true);
        self.finish(true, tx);
        self.deselect_chart(tx);
        self.raise(index);
        self.project_mut().leave_overview();
        let [w, h] = self.world_viewport();
        let p = self.project_mut();
        let edge = super::layout::EDGE / p.zoom;
        let table = &p.tables[index];
        let [x, y] = table.position.get();
        let [width, height] = table.size();
        p.pan_to([
            ((w - width) / 2.0).max(edge) - x,
            ((h - height) / 2.0).max(edge) - y,
        ]);
        p.active = (index, table.first_cell());
        p.selected.clear();
        p.far = None;
        self.notice = None;
        tx.blur();
        tx.instant();
    }
}

fn recently_deleted(s: &Canvas, t: &Theme) -> El {
    let rows = s.deleted.iter().enumerate().map(|(i, project)| {
        let key = format!("deleted-project-{i}");
        let pick =
            move |s: &mut Canvas, picked: Option<&str>, tx: &mut Tx| project_pick(s, i, picked, tx);
        row()
            .key(key.clone())
            .role("button")
            .label(&project.name)
            .focusable(true)
            .w_full()
            .h(32.0)
            .px(10.0)
            .items_center()
            .gap(6.0)
            .radius(7.0)
            .hover(t.hover)
            .child(
                text(&project.name)
                    .font(font(13.0, 400.0))
                    .color(t.text)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            )
            .child(icon(&icons::MORE, 15.0).color(t.muted))
            .on_press(move |_: &mut Canvas, tx: &mut Tx| {
                tx.popup_menu(deleted_menu(), key.clone(), pick)
            })
            .on_secondary_press(move |_: &mut Canvas, at: PointerPress, tx: &mut Tx| {
                tx.popup_menu(deleted_menu(), at, pick)
            })
    });
    col()
        .key("recently-deleted")
        .w_full()
        .pb(10.0)
        .child(el().w_full().h(1.0).fill(t.edge))
        .child(
            row()
                .items_center()
                .gap(6.0)
                .px(20.0)
                .h(34.0)
                .child(icon(&icons::TRASH, 14.0).color(t.muted))
                .child(
                    text("Recently Deleted")
                        .font(font(12.0, 600.0))
                        .color(t.muted),
                ),
        )
        .child(
            col()
                .key("deleted-list")
                .w_full()
                .px(10.0)
                .h(s.deleted.len().min(3) as f32 * 32.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .children(rows)
                .scroll_bar(&kit(t)),
        )
}

pub(super) fn duplicate(source: &Project) -> Project {
    let mut tables = source.tables.clone();
    let ids = tables.iter_mut().map(|t| {
        (t.sheet_id, t.places) = (None, Default::default());
        (std::mem::replace(&mut t.id, uuid::Uuid::new_v4()), t.id)
    });
    let ids: Vec<_> = ids.collect();
    for pivot in tables.iter_mut().filter_map(|t| t.pivot.as_mut()) {
        let new = ids.iter().find(|(old, _)| *old == pivot.source);
        pivot.source = new.map_or(pivot.source, |(_, new)| *new);
        pivot.origin = None;
    }
    let name = format!("{} copy", source.name);
    let mut copy = Project::bare(uuid::Uuid::new_v4(), name, tables);
    copy.tables_expanded = source.tables_expanded;
    copy.zoom = source.zoom;
    copy.pan_to(source.pan.get());
    copy.order.clone_from(&source.order);
    copy.active = source.active;
    copy.far = source.far;
    copy.keep_heading(source.by_heading());
    copy.selected.clone_from(&source.selected);
    copy.charts.clone_from(&source.charts);
    let mut layers: HashMap<_, _> = ids
        .iter()
        .map(|&(old, new)| (super::layers::Layer::Table(old), new))
        .collect();
    for chart in &mut copy.charts {
        let old = std::mem::replace(&mut chart.id, Uuid::new_v4());
        layers.insert(super::layers::Layer::Chart(old), chart.id);
    }
    copy.stacking = source
        .layer_order()
        .into_iter()
        .map(|layer| layer.with_id(layers[&layer]))
        .collect();
    copy.mixed = source
        .object_selection()
        .into_iter()
        .filter(|_| !source.mixed.is_empty())
        .filter_map(|l| layers.get(&l).map(|id| l.with_id(*id)))
        .collect();
    copy.chart = source.chart;
    copy.recalculate();
    copy
}

pub(super) fn project_pick(s: &mut Canvas, i: usize, picked: Option<&str>, tx: &mut Tx) {
    let Some(id) = picked else { return };
    if id == "purge" {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let answer =
                rune::MessageDialog::new("Are you sure you want to delete the canvas permanently?")
                    .detail("You cannot undo this action.")
                    .button(rune::MessageButton::destructive("Delete"))
                    .button(rune::MessageButton::cancel("Cancel"))
                    .try_show();
            if answer.is_supported() && answer.clicked() != Some(0) {
                return;
            }
        }
        let gone = s.deleted.remove(i);
        s.history.forget(gone.id);
        s.changed();
        return;
    }
    s.end_rename(true);
    s.finish(true, tx);
    s.search.clear();
    let mut project = match id {
        "delete" => {
            if s.refuse_locked(s.projects[i].has_locks(), tx) {
                return;
            }
            let message = format!("Moved “{}” to Recently Deleted.", s.projects[i].name);
            s.deleted.insert(0, s.projects.remove(i));
            if s.projects.is_empty() {
                let blank =
                    Project::new("Canvas 1".into(), vec![s.settings.values.blank("Table1")]);
                blank.arrange(s.viewport);
                s.projects.push(blank);
            }
            let next = if i < s.current {
                s.current - 1
            } else {
                s.current.min(s.projects.len() - 1)
            };
            s.switch_project(next, tx);
            s.say(message, tx);
            return;
        }
        "google-update" | "google-compare" | "google-visit" => {
            if i != s.current {
                s.switch_project(i, tx);
            }
            return s.act(id, tx);
        }
        "duplicate" => duplicate(&s.projects[i]),
        "recover" => s.deleted.remove(i),
        _ => return,
    };
    let available = |name: &str| !s.projects.iter().any(|p| names::same(&p.name, name));
    if !available(&project.name) {
        project.name = (2..)
            .map(|n| format!("{} {n}", project.name))
            .find(|n| available(n))
            .unwrap();
    }
    s.projects.push(project);
    s.switch_project(s.projects.len() - 1, tx);
    tx.scroll_key_to(format!("project-{}", s.current), 0.0);
}

#[cfg(test)]
#[path = "sidebar_tests.rs"]
mod tests;
