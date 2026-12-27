use super::{Canvas, Project, Rename, Table, charts::ChartKind, names, view};
use crate::engine::Sheet;
use crate::theme::{Theme, font, icons};
use crate::ui::{deleted_menu, icon_button, kit, selected_fill};
use rune::{
    Align, Current, Cursor, El, GrowthSpec, Icon, PointerPress, PopupItem, PopupMenu, ScrollSpec,
    Tx, col, el, icon, row, text, text_input,
};
use rune_kit::ScrollBar;
use std::rc::Rc;

pub(super) const WIDTH: f32 = 208.0;
const ROW_HEIGHT: f32 = 28.0;

static COLLAPSED: Icon = Icon::svg(
    "project-collapsed",
    r#"<svg viewBox="0 0 12 12" fill="currentColor"><path d="M3 1.5L10 6L3 10.5Z"/></svg>"#,
);
static EXPANDED: Icon = Icon::svg(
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
            text("No matches")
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
    tables: Vec<usize>,
}

fn matching(s: &Canvas) -> impl Iterator<Item = Match> {
    let q = s.search.text.trim().to_lowercase();
    s.projects
        .iter()
        .enumerate()
        .filter_map(move |(i, project)| {
            let by_name = q.is_empty() || project.name.to_lowercase().contains(&q);
            // Searching reveals matches without changing saved disclosure state.
            let expanded = if q.is_empty() {
                project.tables_expanded
            } else {
                !s.search_collapsed.contains(&project.id)
            };
            let tables = if !expanded && by_name {
                vec![]
            } else if by_name {
                (0..project.tables.len()).collect()
            } else {
                project
                    .tables
                    .iter()
                    .enumerate()
                    .filter_map(|(j, t)| t.name.to_lowercase().contains(&q).then_some(j))
                    .collect()
            };
            (by_name || !tables.is_empty()).then_some(Match {
                project: i,
                by_name,
                expanded,
                tables,
            })
        })
}

fn search(s: &Canvas, t: &Theme) -> El {
    let field = text_input(&s.search, font(13.0, 400.0))
        .key("canvas-search")
        .label("Search canvases and tables")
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
                    s.open_table(hit.project, hit.tables[0], tx);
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
            .label("Clear search")
            .size(18.0, 18.0)
            .center()
            .radius(9.0)
            .hover(t.hover)
            .preserve_focus_on_press(true)
            .child(icon(&icons::CLOSE, 13.0).color(t.muted))
            .on_press(|s: &mut Canvas, tx: &mut Tx| {
                s.search.clear();
                s.search_collapsed.clear();
                tx.scroll_key_to(format!("project-{}", s.current), 0.0);
            }),
    )
}

fn entry(s: &Canvas, t: &Theme, hit: Match) -> El {
    let i = hit.project;
    let header = project_header(s, t, i, hit.expanded);
    if !hit.expanded {
        return header;
    }
    // Only mount names in and near the sidebar viewport, even when several
    // large spreadsheets are open at the same time.
    let rows = Rc::new(hit.tables);
    let keys = rows.clone();
    let theme = *t;
    let tables = col()
        .key(format!("project-tables-{i}"))
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            rows.len(),
            ROW_HEIGHT,
            move |s: &Canvas, r| {
                let j = keys[r];
                if i == s.current {
                    format!("jump-table-{j}").into()
                } else {
                    format!("jump-table-{i}-{j}").into()
                }
            },
            move |s: &Canvas, r| table_row(s, &theme, i, rows[r]),
        );
    col().w_full().child(header).child(tables)
}

fn disclosure(s: &Canvas, t: &Theme, i: usize, expanded: bool) -> El {
    let (glyph, action) = if expanded {
        (&EXPANDED, "Hide")
    } else {
        (&COLLAPSED, "Show")
    };
    el().key(format!("project-disclosure-{i}"))
        .role("button")
        .label(format!("{action} tables in {}", s.projects[i].name))
        .help(format!("{action} tables"))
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
    let current = i == s.current;
    let mut count = match project.tables.len() {
        1 => "1 table".to_string(),
        n => format!("{n} tables"),
    };
    let words = ChartKind::Text;
    match project.charts.iter().filter(|c| c.kind != words).count() {
        0 => {}
        1 => count.push_str(" · 1 chart"),
        n => count.push_str(&format!(" · {n} charts")),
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
            let mut menu = PopupMenu::new();
            if s.projects[i].google.is_some() {
                menu = menu
                    .item(PopupItem::new("google-update", "Update from Google Sheets"))
                    .item(PopupItem::new(
                        "google-compare",
                        "Compare with Google Sheets…",
                    ))
                    .item(PopupItem::new("google-visit", "Open in Google Sheets"))
                    .separator();
            }
            let menu = menu
                .item(PopupItem::new("duplicate", "Duplicate"))
                .separator()
                .item(PopupItem::new("delete", "Delete").destructive(true));
            tx.popup_menu(menu, at, move |s: &mut Canvas, picked, tx| {
                project_pick(s, i, picked, tx)
            });
        })
        .pl(3.0)
        .child(disclosure(s, t, i, expanded))
        .child(
            col()
                .role("button")
                .label(format!("{}, {count}", project.name))
                .help(&project.name)
                .focusable(true)
                .grow(1.0)
                .min_w(0.0)
                .pr(4.0)
                .py(8.0)
                .gap(2.0)
                .on_press(move |s: &mut Canvas, tx: &mut Tx| s.switch_project(i, tx))
                .on_double_press(Canvas::rename_project)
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
        .on_press(move |s: &mut Canvas, tx: &mut Tx| s.open_table(i, j, tx))
}

impl Canvas {
    /// Duplicates or deletes the open canvas.
    pub(super) fn canvas_action(&mut self, id: &str, tx: &mut Tx) {
        project_pick(self, self.current, Some(id), tx);
    }

    fn open_table(&mut self, project: usize, table: usize, tx: &mut Tx) {
        if self.current != project {
            self.switch_project(project, tx);
        }
        self.jump_table(table, tx);
    }

    pub(super) fn jump_table(&mut self, index: usize, tx: &mut Tx) {
        self.end_rename(true);
        self.finish(true, tx);
        self.deselect_chart();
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

fn duplicate(source: &Project) -> Project {
    let mut tables = source.tables.clone();
    let ids = tables.iter_mut().map(|t| {
        t.sheet_id = None;
        (std::mem::replace(&mut t.id, uuid::Uuid::new_v4()), t.id)
    });
    let ids: Vec<_> = ids.collect();
    for pivot in tables.iter_mut().filter_map(|t| t.pivot.as_mut()) {
        let new = ids.iter().find(|(old, _)| *old == pivot.source);
        pivot.source = new.map_or(pivot.source, |(_, new)| *new);
    }
    let name = format!("{} copy", source.name);
    let mut copy = Project::bare(uuid::Uuid::new_v4(), name, tables);
    copy.tables_expanded = source.tables_expanded;
    copy.zoom = source.zoom;
    copy.pan_to(source.pan.get());
    copy.order.clone_from(&source.order);
    copy.active = source.active;
    copy.far = source.far;
    copy.selected.clone_from(&source.selected);
    copy.charts.clone_from(&source.charts);
    copy.chart = source.chart;
    copy.recalculate();
    copy
}

fn project_pick(s: &mut Canvas, i: usize, picked: Option<&str>, tx: &mut Tx) {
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
            // Removing a canvas changes the indices held by the internal clipboard.
            s.clip = None;
            let message = format!("Moved “{}” to Recently Deleted.", s.projects[i].name);
            s.deleted.insert(0, s.projects.remove(i));
            if s.projects.is_empty() {
                let blank = Project::new(
                    "Canvas 1".into(),
                    vec![Table::new("Table1", Sheet::default())],
                );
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
