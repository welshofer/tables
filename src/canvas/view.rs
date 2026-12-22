use super::{
    Canvas, INITIAL_COLS, Rename, charts, commands::Target, formulas, inspector, names, sidebar,
};
use crate::edit::Place;
use crate::engine::{HAlign, Pos, Rect, Value, col_name};
use crate::theme::{Theme, cell_font, font, icons, theme};
use crate::ui;
use rune::{Align, Cursor, Cx, El, Icon, Spring, Tx, col, el, icon, row, text, text_input};
use rune_kit::Menu;

pub(super) const BAR: f32 = 52.0;
const FORMULA: f32 = 36.0;
pub(super) const CELL_H: f32 = 34.0;
pub(super) const GUTTER: f32 = 34.0;
pub(super) const TITLE: f32 = 42.0;
pub(super) const HEAD: f32 = 25.0;
const FOOT: f32 = 34.0;
pub(super) const PITCH: f32 = 24.0;

// A single repeating tile gives panning a visual reference even off the tables.
pub(super) fn dot_tile() -> rune::Pixels {
    let side = PITCH as u32;
    let mut rgba = vec![0; (side * side * 4) as usize];
    let center = ((side * side + side) / 2 * 4) as usize;
    rgba[center..center + 4].fill(255);
    rune::Pixels::from_rgba(side, side, rgba)
}

static GRIP: Icon = Icon::svg(
    "canvas-grip",
    r#"<svg viewBox="0 0 16 16" fill="currentColor">
<circle cx="5" cy="3" r="1.3"/><circle cx="11" cy="3" r="1.3"/>
<circle cx="5" cy="8" r="1.3"/><circle cx="11" cy="8" r="1.3"/>
<circle cx="5" cy="13" r="1.3"/><circle cx="11" cy="13" r="1.3"/></svg>"#,
);

static ADD: Icon = Icon::svg(
    "add-table",
    r#"<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"><path d="M8 2.5v11M2.5 8h11"/></svg>"#,
);
static CHART: Icon = Icon::svg(
    "add-chart",
    r#"<svg viewBox="0 0 18 18" fill="currentColor"><rect x="2" y="8" width="3.5" height="8" rx="1"/><rect x="7.25" y="2" width="3.5" height="14" rx="1"/><rect x="12.5" y="5" width="3.5" height="11" rx="1"/></svg>"#,
);
static RESIZE: Icon = Icon::svg(
    "resize-table",
    r#"<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"><path d="M4 12l8-8M9 12l3-3"/></svg>"#,
);

pub(super) fn view(s: &Canvas, cx: &mut Cx<Canvas>) -> El {
    cx.keyboard_focus_only();
    let t = theme(cx.system_dark());
    let (w, h) = cx.window_size();
    let p = s.project();
    let left = if s.sidebar { sidebar::WIDTH } else { 0.0 };
    let right = if s.inspector { inspector::WIDTH } else { 0.0 };
    // Place the samples before Rune binds the live offsets on the first frame.
    if s.initial_layout {
        p.arrange([w - left - right, h - BAR - FORMULA - FOOT - 3.0]);
    }
    let links = formulas::Links::new(s, &t);
    let mut world = el().w_full().h_full().live_offset(&p.pan);
    for &i in &p.order {
        world = world.child(
            table(s, i, &t, &links)
                .absolute(0.0, 0.0)
                .live_offset(&p.tables[i].position),
        );
    }
    world = world.children(charts::views(s, &t));
    let stage = el()
        .key("canvas")
        .h_full()
        .min_w(0.0)
        .grow(1.0)
        .min_h(0.0)
        .fill(t.sidebar)
        .clip_soft(0.0)
        .cursor(Cursor::Grab)
        .preserve_focus_on_press(s.editing.is_some())
        .on_layout_tx(move |s: &mut Canvas, [_, _, width, height], tx| {
            let recenter = s.viewport[0] != 0.0 && s.viewport[0] != width;
            if recenter {
                let p = s.project();
                let [x, y] = p.pan.get();
                p.pan_to([x + ((width - s.viewport[0]) / 2.0).round(), y]);
            }
            if s.initial_layout || s.window != (w, h) {
                s.window = (w, h);
                s.initial_layout = false;
                s.changed();
                tx.request_poll();
            }
            s.viewport = [width, height];
            if !recenter || !s.project().has_frozen() {
                tx.live_only();
            }
        })
        .on_drag(|s: &mut Canvas, d, tx| s.drag(None, d, tx))
        .on_wheel(|s: &mut Canvas, ev, tx| {
            let p = s.project_mut();
            let [x, y] = p.pan.get();
            p.pan_to([x + ev.dx, y + ev.dy]);
            tx.request_poll();
            if !p.has_frozen() {
                tx.live_only();
            }
            true
        })
        .child(
            el().absolute(-PITCH, -PITCH)
                .size(w + PITCH, h + PITCH)
                .pixels_tile(&s.dots, [PITCH; 2])
                .pixels_tint(t.faint.alpha(0.55))
                .live_offset(&p.dot_offset)
                .inert(),
        )
        .child(world);
    let mut content = row().w_full().grow(1.0).min_h(0.0).child(stage);
    if s.inspector {
        content = content.child(inspector::panel(s, &t));
    }
    let rule = || el().w_full().h(1.0).fill(t.edge);
    let lights = cx.titlebar_inset();
    let main = col()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .child(toolbar(
            s,
            &t,
            if s.sidebar { 0.0 } else { lights },
            w - left,
        ))
        .child(rule())
        .child(formula(s, &t, &links))
        .child(rule())
        .child(content)
        .child(rule())
        .child(footer(s, &t));
    let mut root = row().w_full().h_full().fill(t.bg).on_paste(Canvas::paste);
    if s.sidebar {
        root = root.child(sidebar::sidebar(s, &t, lights));
    }
    root = root.child(main);
    root = root.children(formulas::browser(s, &t, w, h));
    if let Some(request) = &s.menu {
        let mut layer = Vec::new();
        Menu::from_popup_menu(
            "menu",
            request,
            |s: &mut Canvas, id: Option<&str>, tx: &mut Tx| {
                s.menu = None;
                tx.resolve_popup_menu(id);
            },
        )
        .build(&ui::kit(t.dark), &mut layer);
        root = root.children(layer);
    }
    root.instant_changes().motion(Spring::NONE)
}

fn footer(s: &Canvas, t: &Theme) -> El {
    let error = s.name_error().or(s.notice);
    let help = if let Some(msg) = error {
        msg
    } else if s.renaming == Some(Rename::Project) {
        "Return to name the canvas    ·    Esc to cancel"
    } else if s.renaming.is_some() {
        "Return to rename    ·    Esc to cancel    ·    Formulas will follow the new name"
    } else if s.resizing.is_some() {
        "Drag to resize    ·    Esc to cancel"
    } else if s.editing.is_some() {
        "Return to apply    ·    Esc to cancel    ·    Click or drag cells to insert a reference in a formula"
    } else if s.chart_data.is_some() {
        "Drag over the source cells to choose chart data    ·    Esc to cancel"
    } else if s.project().chart.is_some() {
        "Drag inside to move    ·    Drag an edge or corner to resize    ·    Delete to remove    ·    Esc to cancel"
    } else if !s.project().selected.is_empty() {
        "Shift-click titles to change the selection    ·    Drag a title to move the group    ·    Esc to deselect"
    } else {
        "Shift-click titles to select tables    ·    Drag a column divider to resize    ·    Scroll or drag the canvas to pan"
    };
    let p = s.project();
    let show_totals = error.is_none()
        && p.cells_selected()
        && !p.range().is_single()
        && s.renaming.is_none()
        && s.editing.is_none()
        && s.resizing.is_none();
    let leading = if show_totals {
        let i = p.active.0;
        let summary = p.results.summary(i, &p.tables[i], p.range());
        row()
            .key("selection-totals")
            .role("status")
            .label("Selection totals")
            .items_center()
            .gap(18.0)
            .children(ui::summary_pairs(summary, t))
    } else {
        text(help)
            .font(font(12.0, 400.0))
            .color(if error.is_some() { t.danger } else { t.muted })
            .truncate_fade()
    };
    let (status, detail, failed) = s.save_status();
    row()
        .w_full()
        .h(FOOT)
        .px(16.0)
        .items_center()
        .gap(12.0)
        .child(leading.grow(1.0).min_w(0.0))
        .children(p.chart.map(|i| {
            let [w, h] = p.charts[i].size;
            text(format!("{w:.0} × {h:.0}"))
                .key("chart-dimensions")
                .help("Chart width and height in points")
                .font(font(12.0, 500.0))
                .color(t.muted)
        }))
        .child(
            text(status)
                .key("save-status")
                .help(detail)
                .font(font(12.0, 500.0))
                .color(if failed { t.danger } else { t.muted }),
        )
}

fn editor(s: &Canvas, t: &Theme, place: Place, links: &formulas::Links<'_>) -> El {
    let style = s.project().style();
    text_input(&s.input, cell_font(style.bold, style.italic))
        .key(place.key())
        .label("Edit cell")
        .single_line()
        .color(t.text)
        .caret(t.accent, t.accent.alpha(0.25))
        .align_y(Align::Center)
        .no_focus_ring()
        .on_edit(|s: &mut Canvas| &mut s.input)
        .on_input_key(Canvas::edit_key)
        .text_highlights(links.editing_chips())
}

fn formula(s: &Canvas, t: &Theme, links: &formulas::Links<'_>) -> El {
    let p = s.project();
    let base = row().w_full().h(FORMULA).px(14.0).items_center().gap(12.0);
    if p.chart.is_some() {
        return charts::chart_bar(s, t);
    }
    if !p.selected.is_empty() {
        let names = p
            .selected
            .iter()
            .map(|&i| p.tables[i].name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return base
            .child(
                text(format!(
                    "{} selected",
                    if p.selected.len() == 1 {
                        "1 table".into()
                    } else {
                        format!("{} tables", p.selected.len())
                    }
                ))
                .font(font(12.0, 550.0))
                .color(t.accent),
            )
            .child(el().size(1.0, 16.0).fill(t.edge))
            .child(
                text(names)
                    .font(font(13.0, 400.0))
                    .color(t.text)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate_fade(),
            )
            .child(
                text("Select all tables")
                    .key("select-tables")
                    .font(font(12.0, 550.0))
                    .color(t.accent)
                    .cursor(Cursor::Pointer)
                    .on_press(Canvas::select_all_tables),
            );
    }
    if !p.active_visible() {
        return base.child(
            text("No visible rows. Clear the filter to edit this table.")
                .font(font(13.0, 450.0))
                .color(t.muted),
        );
    }
    let address = format!(
        "{}{}",
        names::qualifier(&p.tables[p.active.0].name),
        p.range()
    );
    let field = if s.editing == Some(Place::Bar) {
        editor(s, t, Place::Bar, links)
    } else {
        links
            .preview(t)
            .key("formula")
            .cursor(Cursor::Text)
            .on_press(|s: &mut Canvas, tx: &mut Tx| s.begin(Place::Bar, None, tx))
    };
    base.child(
        text(address.clone())
            .help(address)
            .font(font(12.0, 550.0))
            .color(t.muted)
            .min_w(104.0)
            .max_w(240.0)
            .truncate_fade(),
    )
    .child(el().size(1.0, 16.0).fill(t.edge))
    .child(formulas::button(s, t))
    .child(field.grow(1.0).min_w(0.0).h_full())
}

fn toolbar(s: &Canvas, t: &Theme, lights: f32, width: f32) -> El {
    let compact = width - lights < 860.0;
    let p = s.project();
    let mut bar = row()
        .key("toolbar")
        .role("toolbar")
        .label("Canvas tools")
        .w_full()
        .h(BAR)
        .items_center()
        .pl(lights + 12.0)
        .pr(12.0)
        .gap(8.0)
        .window_drag();
    if !s.sidebar {
        bar = bar.child(
            ui::icon_button(t, "sidebar-toggle", "Show Sidebar", &icons::SIDEBAR, false)
                .on_press(Canvas::toggle_sidebar),
        );
    }
    bar = bar.child(
        text(&p.name)
            .key("window-title")
            .help(&p.name)
            .font(font(15.0, 600.0))
            .color(t.text)
            .grow(1.0)
            .min_w(0.0)
            .truncate_fade(),
    );
    if p.cells_selected() && p.active_visible() {
        bar = bar.child(inspector::quick_format(s, t));
    }
    bar = bar.child(
        el().key("window-drag")
            .grow(if compact { 0.1 } else { 1.0 })
            .min_w(12.0)
            .h_full(),
    );
    let mut add = row()
        .key("add-table")
        .role("button")
        .label("Add Table")
        .help("Add Table")
        .h(29.0)
        .px(9.0)
        .items_center()
        .gap(5.0)
        .radius(7.0)
        .fill(t.accent)
        .child(icon(&ADD, 15.0).color(t.on_accent));
    if !compact {
        add = add.child(text("Add Table").font(font(13.0, 550.0)).color(t.on_accent));
    }
    let mut chart = ui::icon_button(t, "add-chart", "Add Chart", &CHART, false)
        .gap(5.0)
        .px(6.0);
    if !compact {
        chart = chart.child(text("Add Chart").font(font(13.0, 500.0)).color(t.text));
    }
    let mut reset = row()
        .key("reset")
        .role("button")
        .label("Reset layout")
        .help("Reset layout")
        .preserve_focus_on_press(s.editing.is_some())
        .h(30.0)
        .px(6.0)
        .items_center()
        .gap(6.0)
        .radius(7.0)
        .hover(t.hover)
        .press(t.press)
        .child(icon(&icons::RECOVER, 15.0).color(t.muted));
    if !compact {
        reset = reset.child(text("Reset layout").font(font(13.0, 500.0)).color(t.text));
    }
    bar.child(if p.free_columns() >= INITIAL_COLS {
        add.on_press(Canvas::add_table).cursor(Cursor::Pointer)
    } else {
        add.opacity(0.5)
            .help("The canvas has reached its column limit.")
    })
    .child(if p.cells_selected() || p.selected.len() == 1 {
        chart.on_press(Canvas::add_chart)
    } else {
        chart
            .disabled(true)
            .opacity(0.45)
            .help("Select data in one table first")
    })
    .child(reset.on_press(Canvas::reset_layout))
    .child(el().size(1.0, 18.0).fill(t.edge))
    .child(inspector::toggle(s, t, compact))
}

pub(super) fn name_field(s: &Canvas, t: &Theme, target: Rename) -> El {
    let color = if s.name_error().is_some() {
        t.danger
    } else {
        t.accent
    };
    text_input(
        &s.title,
        font(
            if target == Rename::Project {
                13.0
            } else {
                15.0
            },
            600.0,
        ),
    )
    .key(target.key())
    .label(if target == Rename::Project {
        "Canvas name"
    } else {
        "Table name"
    })
    .single_line()
    .color(t.text)
    .caret(color, color.alpha(0.2))
    .align_y(Align::Center)
    .no_focus_ring()
    .h(30.0)
    .grow(1.0)
    .min_w(0.0)
    .px(7.0)
    .radius(5.0)
    .fill(t.bg)
    .border(1.5, color)
    .on_edit(|s: &mut Canvas| &mut s.title)
    .on_input_key(Canvas::rename_key)
    .on_focus_change(move |s: &mut Canvas, on, _| {
        if !on && s.renaming == Some(target) {
            s.end_rename(true);
        }
    })
}

fn title(s: &Canvas, i: usize, t: &Theme, width: f32) -> El {
    let table = &s.project().tables[i];
    let name = &table.name;
    let base = row()
        .absolute(0.0, 0.0)
        .size(width, TITLE)
        .items_center()
        .px(9.0)
        .gap(7.0)
        .fill(t.bg);
    if s.renaming == Some(Rename::Table(i)) {
        return base.child(name_field(s, t, Rename::Table(i)));
    }
    let mut title = base
        .key(format!("table-{i}-title"))
        .label(format!("Move {name}"))
        .hover(t.header)
        .cursor(Cursor::Grab)
        .preserve_focus_on_press(s.editing.is_some())
        .child(icon(&GRIP, 15.0).color(t.faint))
        .child(
            text(name.clone())
                .font(font(15.0, 600.0))
                .color(t.text)
                .grow(1.0)
                .min_w(0.0)
                .truncate_fade(),
        )
        .on_drag(move |s: &mut Canvas, d, tx| s.drag(Some(i), d, tx));
    if width >= 220.0 && table.filter.is_some() {
        title = title.child(
            text("Clear filter")
                .key(format!("table-{i}-clear-filter"))
                .role("button")
                .label("Clear filter")
                .font(font(12.0, 550.0))
                .color(t.accent)
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut Canvas, tx: &mut Tx| {
                    s.project_mut().clear_filter(i);
                    s.changed();
                    tx.instant();
                }),
        );
    } else if width >= 220.0 {
        title = title.child(
            text(format!("{} × {}", table.cols, table.rows))
                .font(font(11.5, 500.0))
                .color(t.muted),
        );
    }
    title.child(
        el().key(format!("table-{i}-rename"))
            .label(format!("Rename {name}"))
            .help("Rename table")
            .size(26.0, 26.0)
            .radius(5.0)
            .center()
            .hover(t.hover)
            .cursor(Cursor::Pointer)
            .child(icon(&icons::COMPOSE, 15.0).color(t.muted))
            .on_press(move |s: &mut Canvas, tx: &mut Tx| s.begin_rename(i, tx)),
    )
}

fn table(s: &Canvas, i: usize, t: &Theme, links: &formulas::Links<'_>) -> El {
    let table = &s.project().tables[i];
    let [width, height] = table.size();
    let project = s.project();
    let tint = table.tint;
    let color = t.ink(tint);
    let selected = project.selected.contains(&i);
    let range = (project.cells_selected() && project.active.0 == i).then(|| project.range());
    let highlights = links.highlights(i);
    let chart_highlight = charts::highlights(s, i, t);
    let mut body = el()
        .role("grid")
        .label(table.name.clone())
        .size(width, height)
        .fill(t.edge)
        .clip_rounded(10.0)
        .child(title(s, i, t, width));
    let heading = |key: String, label: String, on: bool, target: Target| {
        let heading = text(label)
            .key(key)
            .font(font(11.0, if on { 650.0 } else { 500.0 }))
            .align(Align::Center)
            .align_y(Align::Center)
            .fill(if on {
                t.header.mix(color, if t.dark { 0.26 } else { 0.14 })
            } else {
                t.header
            })
            .color(if on { color } else { t.muted })
            .cursor(Cursor::Default);
        selectable(heading, i, target)
    };
    let top = TITLE + HEAD;
    let rows: Vec<_> = table.visible_rows().enumerate().collect();
    let draw = |mut body: El, cols: std::ops::Range<u32>, lines: std::ops::Range<u32>| {
        if cols.start == 0 {
            if lines.start == 0 {
                body = body.child(
                    heading(
                        format!("table-{i}-corner"),
                        String::new(),
                        false,
                        Target::All,
                    )
                    .label("Select all cells")
                    .absolute(0.0, TITLE)
                    .size(GUTTER - 1.0, HEAD - 1.0),
                );
            }
            for &(slot, r) in rows.iter().filter(|(_, r)| lines.contains(r)) {
                let on = range.is_some_and(|rect| (rect.min.row..=rect.max.row).contains(&r));
                body = body.child(
                    heading(
                        format!("table-{i}-row-{r}"),
                        (r + 1).to_string(),
                        on,
                        Target::Row(r),
                    )
                    .absolute(0.0, top + slot as f32 * CELL_H)
                    .size(GUTTER - 1.0, CELL_H - 1.0),
                );
            }
        }
        for c in cols.clone() {
            let x = GUTTER + table.x(c);
            let w = table.sheet.width(c);
            let on = range.is_some_and(|rect| (rect.min.col..=rect.max.col).contains(&c));
            if lines.start == 0 {
                let filtered = table.filter.as_ref().is_some_and(|f| f.col == c);
                body = body.child(
                    heading(
                        format!("table-{i}-col-{c}"),
                        if filtered {
                            format!("{} ▾", col_name(c))
                        } else {
                            col_name(c)
                        },
                        on || filtered,
                        Target::Column(c),
                    )
                    .absolute(x, TITLE)
                    .size(w - 1.0, HEAD - 1.0),
                );
            }
            for &(slot, r) in rows.iter().filter(|(_, r)| lines.contains(r)) {
                let p = Pos::new(c, r);
                let chosen = range.is_some() && p == project.active.1;
                let style = table.sheet.style(p);
                let value = project.results.value(i, p);
                let label = if chosen && s.editing == Some(Place::Cell) {
                    editor(s, t, Place::Cell, links)
                } else {
                    let shown = if chosen && s.editing.is_some() {
                        s.input.text.clone()
                    } else {
                        project.results.display(i, p)
                    };
                    let ink = match (&value, style.color) {
                        (Value::Err(_), _) => t.danger,
                        (_, Some(tint)) => t.ink(tint),
                        _ => t.text_on(style.fill),
                    };
                    text(shown)
                        .font(cell_font(style.bold, style.italic))
                        .color(ink)
                        .truncate_fade()
                        .align_y(Align::Center)
                        .align(match alignment(style.align, &value) {
                            HAlign::Left => Align::Start,
                            HAlign::Center => Align::Center,
                            HAlign::Right => Align::End,
                        })
                        .inert()
                };
                let fill = if let Some(tint) = style.fill {
                    t.fill(tint)
                } else if table.sheet.header && r == 0 {
                    t.fill(tint)
                } else if table.banded && slot % 2 == 0 {
                    t.bg.mix(t.fill(tint), 0.42)
                } else {
                    t.bg
                };
                let gap = if table.gridlines { 1.0 } else { 0.0 };
                let mut cell = el()
                    .key(format!("table-{i}-{p}"))
                    .absolute(x, top + slot as f32 * CELL_H)
                    .size(w - gap, CELL_H - gap)
                    .fill(fill)
                    .cursor(Cursor::Default)
                    .child(label.w_full().h_full().px(9.0));
                if let Some(ink) = chart_highlight(p) {
                    cell = cell.fill(fill.mix(ink, 0.18)).border(1.5, ink);
                }
                body = body.child(selectable(cell, i, Target::Cell(p)));
            }
        }
        // Dividers get a wider hit area than the line itself.
        if lines.start == 0 {
            for c in cols.clone() {
                let right = GUTTER + table.x(c + 1);
                body = body.child(
                    el().key(format!("table-{i}-resize-col-{c}"))
                        .label(format!("Resize column {}", col_name(c)))
                        .help("Drag to resize or double-click to fit")
                        .absolute((right - 5.0).min(width - 9.0), TITLE)
                        .size(9.0, HEAD)
                        .center()
                        .cursor(Cursor::ResizeColumn)
                        .hover_group()
                        .on_drag(move |s: &mut Canvas, d, tx| s.resize_column(i, c, d, tx))
                        .child(
                            el().size(2.0, HEAD - 7.0)
                                .radius(1.0)
                                .fill(t.accent)
                                .group_opacity(0.0, 1.0),
                        ),
                );
            }
        }
        let overlay = |rect: Rect| {
            let x = table.x(rect.min.col);
            let y = table.row_slot(rect.min.row);
            let h = table.row_slot(rect.max.row + 1) - y;
            el().absolute(GUTTER + x, top + y as f32 * CELL_H)
                .size(table.x(rect.max.col + 1) - x, h as f32 * CELL_H)
                .inert()
        };
        if let Some(r) = range {
            let mut mark = overlay(r).border(2.0, color);
            if !r.is_single() {
                mark = mark.fill(color.alpha(if t.dark { 0.17 } else { 0.09 }));
                body = body.child(overlay(Rect::cell(project.active.1)).border(1.5, color));
            }
            body = body.child(mark);
        }
        for &(r, ink) in &highlights {
            body = body.child(
                overlay(r)
                    .fill(ink.alpha(if t.dark { 0.18 } else { 0.09 }))
                    .border(1.75, ink)
                    .radius(3.0),
            );
        }
        body
    };
    if !table.freeze_col && !table.freeze_row {
        body = draw(body, 0..table.cols, 0..table.rows);
    } else {
        // Split a frozen axis into two clipped panes. Keep the original
        // coordinates inside each pane so ranges and hit tests still agree.
        let [dx, dy] = table.pinned(project.pan.get());
        let across = GUTTER + table.sheet.width(0);
        let down = top + CELL_H;
        let panes = |frozen: bool, shift: f32, first: f32, length: f32, count: u32| {
            let split = u32::from(frozen);
            let edge = if frozen { first + shift } else { 0.0 };
            [
                (split..count, edge, length - edge, -edge),
                (0..split, shift, first, 0.0),
            ]
        };
        for (cols, x, w, ox) in panes(table.freeze_col, dx, across, width, table.cols) {
            if cols.is_empty() {
                continue;
            }
            for (lines, y, h, oy) in panes(table.freeze_row, dy, down, height, table.rows) {
                if lines.is_empty() {
                    continue;
                }
                let grid = el().absolute(ox, oy).size(width, height);
                body = body.child(
                    el().key(format!("pane-{}-{}", cols.start, lines.start))
                        .absolute(x, y)
                        .size(w, h)
                        .clip_soft(0.0)
                        .child(draw(grid, cols.clone(), lines)),
                );
            }
        }
        if table.freeze_row {
            body = body.child(
                el().key(format!("table-{i}-row-rule"))
                    .absolute(0.0, down + dy - 1.5)
                    .size(width, 1.5)
                    .fill(t.faint)
                    .inert(),
            );
        }
        if table.freeze_col {
            body = body.child(
                el().key(format!("table-{i}-col-rule"))
                    .absolute(across + dx - 1.5, TITLE)
                    .size(1.5, height - TITLE)
                    .fill(t.faint)
                    .inert(),
            );
        }
    }
    if rows.is_empty() {
        body = body.child(
            text("No matches")
                .key(format!("table-{i}-empty-filter"))
                .absolute(0.0, top)
                .size(width, CELL_H)
                .font(font(12.0, 400.0))
                .color(t.muted)
                .align(Align::Center)
                .align_y(Align::Center)
                .inert(),
        );
    }
    if selected {
        body = body.child(
            el().absolute(0.0, 0.0)
                .size(width, height)
                .radius(10.0)
                .border(2.0, t.accent)
                .inert(),
        );
    }
    let grip = el()
        .key(format!("table-{i}-resize"))
        .label(format!("Resize {}", table.name))
        .help("Drag to resize rows and columns")
        .absolute(width - 12.0, height - 12.0)
        .size(24.0, 24.0)
        .center()
        .cursor(Cursor::ResizeNwse)
        .child(
            el().size(18.0, 18.0)
                .radius(9.0)
                .fill(t.panel)
                .border(1.0, t.edge)
                .shadow(1.0, 4.0, t.shadow)
                .center()
                .child(icon(&RESIZE, 14.0).color(color)),
        )
        .on_drag(move |s: &mut Canvas, d, tx| s.resize(i, d, tx));
    el().key(format!("table-{i}"))
        .size(width, height)
        .radius(10.0)
        .shadow(2.0, 12.0, t.shadow)
        .child(body)
        .child(grip)
}

pub(super) fn alignment(align: Option<HAlign>, value: &Value) -> HAlign {
    align.unwrap_or(match value {
        Value::Num(_) => HAlign::Right,
        Value::Bool(_) | Value::Err(_) => HAlign::Center,
        _ => HAlign::Left,
    })
}

fn selectable(e: El, i: usize, target: Target) -> El {
    e.on_drag(move |s: &mut Canvas, d, tx| s.pointer(i, target, d, tx))
        .on_secondary_press(move |s: &mut Canvas, at, tx| s.context_menu(i, target, at, tx))
}
