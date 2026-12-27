use super::*;
use crate::engine::Pos;
use rune::{Env, Key, Runtime};

const FRAME: f64 = 1.0 / 60.0;

fn window() -> Runtime<Canvas> {
    let mut rt = super::super::build().headless_runtime((1330.0, 740.0), Env::new(false, 2.0));
    rt.frame(FRAME);
    rt
}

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
    let mut rt = window();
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
    let mut rt = window();
    choose(&mut rt, "project-0", "delete");
    assert_eq!(rt.state.projects.len(), 1);
    assert!(rt.state.renaming.is_none());
    assert!(rt.state.project().tables[0].sheet.cells().is_empty());
    assert_eq!(rt.state.deleted[0].tables.len(), 2);
}

#[test]
fn disclosures_are_independent_and_never_switch_canvases() {
    let mut rt = window();
    assert!(rt.find("jump-table-0").is_some());
    assert!(rt.find("jump-table-1").is_some());
    let pan = rt.state.project().pan.get();
    rt.click("project-disclosure-0");
    rt.frame(FRAME);
    assert!(rt.find("jump-table-0").is_none());
    assert!(rt.find("jump-table-1").is_none());
    assert_eq!(rt.state.project().pan.get(), pan);

    choose(&mut rt, "project-0", "duplicate");
    assert!(!rt.state.project().tables_expanded);
    rt.click("project-disclosure-0");
    rt.frame(FRAME);
    assert_eq!(rt.state.current, 1);
    assert!(rt.find("jump-table-0-1").is_some());
    assert!(rt.find("jump-table-1").is_none());
    rt.click("project-disclosure-1");
    rt.frame(FRAME);
    assert!(rt.find("jump-table-1").is_some());
    assert!(rt.find("jump-table-0-1").is_some());
}

#[test]
fn a_table_in_another_canvas_commits_the_draft_and_reveals_the_grid() {
    let mut rt = window();
    choose(&mut rt, "project-0", "duplicate");
    let p = &mut rt.state.projects[0];
    p.tables[0].position.set([45_000.0, 8000.0]);
    p.zoom = 0.05;
    p.selected = vec![1];
    rt.click("table-0-B2");
    rt.key(Key::Text("77".into()).into());
    rt.frame(FRAME);
    rt.click("jump-table-0-0");
    rt.frame(FRAME);
    assert_eq!(rt.state.current, 0);
    assert_eq!(
        rt.state.projects[1].tables[0].sheet.input(Pos::new(1, 1)),
        "77"
    );
    let p = rt.state.project();
    assert_eq!(p.active, (0, Pos::new(0, 0)));
    assert!(p.selected.is_empty());
    assert_eq!(p.order.last(), Some(&0));
    assert_eq!(p.zoom, 1.0);
    assert_eq!(p.tables[0].position.get(), [45_000.0, 8000.0]);
    let (x, y) = rt.find("table-0-A1").unwrap();
    assert!((WIDTH..1330.0).contains(&x) && (view::BAR..740.0).contains(&y));

    rt.click("zoom-out");
    rt.frame(FRAME);
    rt.click("jump-table-1");
    rt.frame(FRAME);
    assert_eq!(rt.state.project().active.0, 1);
    assert_eq!(rt.state.project().zoom, 0.9);
    let (x, y) = rt.find("table-1-A1").unwrap();
    assert!((WIDTH..1330.0).contains(&x) && (view::BAR..740.0).contains(&y));
}

#[test]
fn searching_reveals_only_matching_tables_and_preserves_saved_disclosure() {
    let mut rt = window();
    rt.click("project-disclosure-0");
    rt.click("canvas-search");
    rt.key(Key::Text("suMm".into()).into());
    rt.frame(FRAME);
    assert!(rt.find("jump-table-0").is_none());
    assert!(rt.find("jump-table-1").is_some());
    rt.click("project-disclosure-0");
    rt.frame(FRAME);
    assert!(rt.find("jump-table-1").is_none());
    rt.click("project-disclosure-0");
    rt.frame(FRAME);
    rt.key(Key::Enter.into());
    rt.frame(FRAME);
    assert_eq!(rt.state.project().active, (1, Pos::new(0, 0)));
    rt.click("clear-search");
    rt.frame(FRAME);
    assert!(!rt.state.project().tables_expanded);
    assert!(rt.find("jump-table-1").is_none());
}

#[test]
fn a_long_table_list_scrolls_to_the_last_table_and_keeps_new_titles_visible() {
    let mut rt = super::super::build().headless_runtime((740.0, 440.0), Env::new(true, 1.0));
    let p = rt.state.project_mut();
    for j in 2..60 {
        p.tables
            .push(Table::new(&format!("Table {j}"), Sheet::default()));
        p.order.push(j);
    }
    p.recalculate();
    rt.frame(FRAME);
    assert!(rt.find("jump-table-59").is_none());
    rt.update(|_, tx| tx.scroll_to_bottom_instant("canvas-list"));
    rt.frame(FRAME);
    rt.click("jump-table-59");
    rt.frame(FRAME);
    assert_eq!(rt.state.project().active.0, 59);
    rt.click("new-canvas");
    rt.frame(FRAME);
    let (_, y) = rt.find("canvas-name").unwrap();
    assert!((120.0..390.0).contains(&y));
    rt.key(Key::Text("Forecast".into()).into());
    rt.key(Key::Enter.into());
    rt.frame(FRAME);
    assert_eq!(rt.state.project().name, "Forecast");
    rt.click("jump-table-0-59");
    rt.frame(FRAME);
    assert_eq!(rt.state.current, 0);
    assert_eq!(rt.state.project().active.0, 59);
}

#[test]
fn reopening_reveals_the_current_header_below_long_inactive_lists() {
    let mut state = Canvas::with_projects(
        (0..3)
            .map(|i| {
                let tables = (0..22)
                    .map(|j| Table::new(&format!("Table {j}"), Sheet::default()))
                    .collect();
                Project::new(format!("Canvas {i}"), tables)
            })
            .collect(),
    );
    state.current = 2;
    state.initial_layout = false;
    let mut rt = super::super::build()
        .with_state(state)
        .headless_runtime((740.0, 440.0), Env::new(false, 1.0));
    rt.frame(FRAME);
    rt.frame(FRAME);
    let (_, y) = rt.find("project-2").unwrap();
    assert!((120.0..300.0).contains(&y), "Current canvas heading at {y}");
    rt.click("jump-table-2");
    rt.frame(FRAME);
    assert_eq!(rt.state.project().active.0, 2);
    rt.click("sidebar-toggle");
    rt.frame(FRAME);
    rt.click("sidebar-toggle");
    rt.frame(FRAME);
    rt.frame(FRAME);
    assert!((120.0..300.0).contains(&rt.find("project-2").unwrap().1));
}

fn objects_window() -> Runtime<Canvas> {
    let mut rt = window();
    rt.update(|s, tx| {
        s.act("add-chart", tx);
        s.project_mut().charts[0].title = Some("Sales".into());
        s.act("add-text", tx);
    });
    rt.key(Key::Text("Plan".into()).into());
    rt.key(Key::Escape.into());
    rt.frame(FRAME);
    rt
}

fn chart_key(rt: &Runtime<Canvas>, p: usize, i: usize) -> String {
    format!("jump-chart-{}", rt.state.projects[p].charts[i].id)
}

#[test]
fn sidebar_objects_follow_tables_and_search_reaches_text_with_the_keyboard() {
    let mut rt = objects_window();
    let (chart, words) = (chart_key(&rt, 0, 0), chart_key(&rt, 0, 1));
    let y = |rt: &Runtime<Canvas>, key| rt.find(key).unwrap().1;
    assert!(y(&rt, "jump-table-1") < y(&rt, &chart));
    assert!(y(&rt, &chart) < y(&rt, &words));
    rt.click(&chart);
    rt.click("canvas-search");
    rt.key(Key::Text("pLaN".into()).into());
    rt.frame(FRAME);
    assert!(rt.find("jump-table-0").is_none() && rt.find(&chart).is_none());
    assert!(rt.find(&words).is_some());
    rt.key(Key::Enter.into());
    rt.frame(FRAME);
    assert_eq!(rt.state.project().words(), Some(1));
}

#[test]
fn sidebar_objects_in_another_canvas_finish_a_draft_and_reveal_offscreen_charts() {
    let mut rt = objects_window();
    choose(&mut rt, "project-0", "duplicate");
    rt.state.projects[0].charts[0]
        .position
        .set([45_000.0, 8000.0]);
    rt.state.projects[0].zoom = 0.05;
    rt.click("jump-table-0");
    rt.click("table-0-B2");
    rt.key(Key::Text("77".into()).into());
    rt.frame(FRAME);
    rt.click(&chart_key(&rt, 0, 0));
    rt.frame(FRAME);
    assert_eq!(rt.state.current, 0);
    let draft = &rt.state.projects[1].tables[0].sheet;
    assert_eq!(draft.input(Pos::new(1, 1)), "77");
    let p = rt.state.project();
    assert_eq!((p.chart, p.zoom), (Some(0), 1.0));
    let (x, y) = rt.find("chart-0").unwrap();
    assert!((WIDTH..1330.0).contains(&x) && (view::BAR..740.0).contains(&y));
    rt.set_system_screen_reader(true);
    assert!(rt.accessibility_action(&chart_key(&rt, 0, 1), rune::a11y::Action::Click, None));
    rt.frame(FRAME);
    assert_eq!(rt.state.project().words(), Some(1));
}

#[test]
fn sidebar_objects_quick_actions_select_by_name_and_refuse_deleted_targets() {
    let mut rt = objects_window();
    for key in [chart_key(&rt, 0, 0), "jump-table-0".into()] {
        rt.click(&chart_key(&rt, 0, 1));
        rt.update(|_, tx| tx.focus(key.clone(), false));
        rt.frame(FRAME);
        rt.key(Key::Enter.into());
        rt.frame(FRAME);
        assert!(rt.state.wording.is_none());
        assert_eq!(
            rt.state.project().chart,
            (key != "jump-table-0").then_some(0)
        );
    }
    let actions = rt.state.actions();
    let action = actions
        .iter()
        .find(|a| a.title == "Go to Chart “Sales”")
        .unwrap();
    rt.key(Key::Command('k').into());
    rt.frame(FRAME);
    rt.key(Key::Text("Sales".into()).into());
    rt.key(Key::Enter.into());
    rt.frame(FRAME);
    assert_eq!(rt.state.project().chart, Some(0));
    rt.update(|s, tx| {
        s.remove_chart(tx);
        s.act("add-chart", tx);
    });
    let before = rt.state.project().chart;
    rt.update(|s, tx| s.quick_action(Some(&action.id), tx));
    assert_eq!(rt.state.project().chart, before);
    assert_eq!(rt.state.notice, Some("This object isn’t there any more."));
    let id = rt.state.project().charts[0].id;
    let project = rt.state.project().id;
    rt.update(|s, tx| {
        s.pressing = true;
        s.quick_action(Some(&format!("chart:{project}:{id}")), tx);
        s.pressing = false;
    });
    let notice = rt.state.notice;
    assert_eq!(
        notice,
        Some("Finish dragging before selecting another object.")
    );
}

fn preview_window() -> Runtime<Canvas> {
    let mut rt = window();
    rt.click("jump-table-0");
    rt.update(|s, tx| s.act("add-chart", tx));
    rt.frame(FRAME);
    rt.click("chart-edit");
    rt.frame(FRAME);
    let (x, y) = rt.find("table-1-A1").unwrap();
    let (end_x, end_y) = rt.find("table-1-C3").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(end_x, end_y);
    rt.frame(FRAME);
    rt.pointer_up(end_x, end_y);
    rt.frame(FRAME);
    rt
}

#[test]
fn sidebar_objects_preview_names_follow_the_plot() {
    let mut rt = preview_window();
    let before = rt.state.chart_data;
    let key = chart_key(&rt, 0, 0);
    rt.click("canvas-search");
    rt.key(Key::Text("Summary".into()).into());
    rt.frame(FRAME);
    assert!(rt.find(&key).is_some());
    rt.key(Key::Command('k').into());
    rt.frame(FRAME);
    rt.key(Key::Text("chart summary".into()).into());
    rt.key(Key::Enter.into());
    rt.frame(FRAME);
    assert_eq!(rt.state.project().chart, Some(0));
    assert_eq!(rt.state.chart_data, before);
    rt.click("chart-cancel");
    rt.frame(FRAME);
    assert!(rt.state.chart_data.is_none());
    assert!(
        rt.state
            .actions()
            .iter()
            .any(|a| a.title == "Go to Chart “Revenue”")
    );
}
