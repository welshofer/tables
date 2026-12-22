use super::{Canvas, Project, Rename, Table, names, view};
use crate::engine::Sheet;
use crate::theme::{Theme, font, icons};
use crate::ui::{deleted_menu, icon_button, kit, selected_fill};
use rune::{
    Align, El, Live, PointerPress, PopupItem, PopupMenu, ScrollSpec, Tx, col, el, icon, row, text,
    text_input,
};
use rune_kit::ScrollBar;

pub(super) const WIDTH: f32 = 208.0;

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
        list = list.children(matches.map(|i| entry(s, t, i)));
    }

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
                .child(list.scroll_bar(&kit(t.dark)))
                .children((!s.deleted.is_empty()).then(|| recently_deleted(s, t))),
        )
        .child(el().w(1.0).h_full().fill(t.edge))
}

fn matching(s: &Canvas) -> impl Iterator<Item = usize> {
    let q = s.search.text.trim().to_lowercase();
    s.projects
        .iter()
        .enumerate()
        .filter_map(move |(i, project)| {
            let matches = |name: &str| name.to_lowercase().contains(&q);
            (q.is_empty()
                || matches(&project.name)
                || project.tables.iter().any(|t| matches(&t.name)))
            .then_some(i)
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
        .on_focus_change(|s: &mut Canvas, on, tx| {
            if on {
                s.focus_search(tx);
            }
        })
        .on_submit(|s: &mut Canvas, tx| {
            let first = matching(s).next();
            if let Some(i) = first {
                s.switch_project(i, tx);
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
            .on_press(|s: &mut Canvas| s.search.clear()),
    )
}

fn entry(s: &Canvas, t: &Theme, i: usize) -> El {
    let project = &s.projects[i];
    let current = i == s.current;
    let mut count = match project.tables.len() {
        1 => "1 table".to_string(),
        n => format!("{n} tables"),
    };
    match project.charts.len() {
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
        .on_secondary_press(move |_: &mut Canvas, at: PointerPress, tx: &mut Tx| {
            let menu = PopupMenu::new()
                .item(PopupItem::new("duplicate", "Duplicate"))
                .separator()
                .item(PopupItem::new("delete", "Delete").destructive(true));
            tx.popup_menu(menu, at, move |s: &mut Canvas, picked, tx| {
                project_pick(s, i, picked, tx)
            });
        })
        .child(
            col()
                .role("button")
                .label(format!("{}, {count}", project.name))
                .focusable(true)
                .grow(1.0)
                .min_w(0.0)
                .px(10.0)
                .py(8.0)
                .gap(2.0)
                .on_press(move |s: &mut Canvas, tx: &mut Tx| s.switch_project(i, tx))
                .child(
                    text(&project.name)
                        .font(font(13.0, 600.0))
                        .color(t.text)
                        .truncate(),
                )
                .child(
                    text(count)
                        .truncate_fade()
                        .font(font(12.0, 400.0))
                        .color(if current { t.secondary } else { t.muted }),
                ),
        );
    if current {
        item.pr(6.0).child(
            icon_button(t, "rename-canvas", "Rename Canvas", &icons::COMPOSE, false)
                .on_press(Canvas::rename_project),
        )
    } else {
        item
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
                .scroll_bar(&kit(t.dark)),
        )
}

fn duplicate(source: &Project) -> Project {
    // Sheets are copy-on-write. The live camera and table positions must be independent.
    let tables = source
        .tables
        .iter()
        .map(|t| Table {
            name: t.name.clone(),
            sheet: t.sheet.clone(),
            cols: t.cols,
            rows: t.rows,
            position: Live::new(t.position.get()),
            tint: t.tint,
            banded: t.banded,
            gridlines: t.gridlines,
            freeze_row: t.freeze_row,
            freeze_col: t.freeze_col,
            filter: t.filter.clone(),
        })
        .collect();
    let mut copy = Project::new(format!("{} copy", source.name), tables);
    copy.pan_to(source.pan.get());
    copy.order.clone_from(&source.order);
    copy.active = source.active;
    copy.far = source.far;
    copy.selected.clone_from(&source.selected);
    copy.charts.clone_from(&source.charts);
    copy.chart = source.chart;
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
                    .button(rune::MessageButton::default_action("Delete"))
                    .button(rune::MessageButton::cancel("Cancel"))
                    .try_show();
            if answer.is_supported() && answer.clicked() != Some(0) {
                return;
            }
        }
        s.deleted.remove(i);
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
            return;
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
    tx.scroll_to_bottom_instant("canvas-list");
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    const FRAME: f64 = 1.0 / 60.0;

    fn choose(rt: &mut Runtime<Canvas>, row: &str, action: &str) {
        let (x, y) = rt.find(row).unwrap();
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        rt.frame(FRAME);
        if rune::popup_menu_supported() {
            rt.resolve_popup(Some(action)).unwrap();
        } else {
            rt.click(&format!("menu-item-{action}"));
        }
        rt.frame(FRAME);
    }

    #[test]
    fn copies_move_independently_and_recovery_avoids_a_name_collision() {
        let mut rt = super::super::build().headless_runtime((1330.0, 740.0), Env::new(false, 2.0));
        rt.frame(FRAME);
        choose(&mut rt, "project-0", "duplicate");
        let source = &rt.state.projects[0];
        let copy = rt.state.project();
        assert_eq!(copy.name, "Sales overview copy");
        let position = source.tables[0].position.get();
        assert_eq!(copy.tables[0].position.get(), position);
        copy.tables[0].position.set([35.0, 95.0]);
        assert_eq!(source.tables[0].position.get(), position);
        choose(&mut rt, "project-1", "delete");
        choose(&mut rt, "project-0", "duplicate");
        choose(&mut rt, "deleted-project-0", "recover");
        assert_eq!(rt.state.project().name, "Sales overview copy 2");
        assert_eq!(rt.state.project().tables[0].position.get(), [35.0, 95.0]);
        assert!(rt.find("recently-deleted").is_none());
    }

    #[test]
    fn deleting_the_only_canvas_leaves_a_blank_canvas_ready_to_use() {
        let mut rt = super::super::build().headless_runtime((1330.0, 740.0), Env::new(false, 2.0));
        rt.frame(FRAME);
        choose(&mut rt, "project-0", "delete");
        assert_eq!(rt.state.projects.len(), 1);
        assert!(rt.state.renaming.is_none());
        assert!(rt.state.project().tables[0].sheet.cells().is_empty());
        assert_eq!(rt.state.deleted[0].tables.len(), 2);
    }
}
