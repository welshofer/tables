use super::overflow::{self, Fit};
use super::{
    Canvas, Rename, captions, carrying,
    categories::{Part, summary},
    charts,
    commands::Target,
    controls, files, fill, find, formulas, guides, hidden, inspector,
    layout::{GRID_ZOOM, Zoom},
    names, notes, rows, sidebar,
    spoken::{self, At},
    suggest,
};
use crate::edit::Place;
use crate::engine::{HAlign, Pos, Rect, Style, TEXT_SIZE, Tint, VAlign, Value, col_name};
use crate::theme::{Theme, font, icons, styled_font, styled_width, theme};
use crate::ui;
use rune::{
    Align, Cursor, Cx, DecorationLine, El, Icon, Key, Spring, TextDecoration, Tx, col, el, icon,
    row, text, text_input,
};
use rune_kit::Menu;

pub(super) const BAR: f32 = 52.0;
pub(super) const FORMULA: f32 = 36.0;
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
static INSERT: Icon = Icon::svg(
    "insert",
    r#"<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"><rect x="2.5" y="2.5" width="15" height="15" rx="3"/><path d="M6 10h8M10 6v8"/></svg>"#,
);
pub(super) static WORDS: Icon = Icon::svg(
    "add-text",
    r#"<svg viewBox="0 0 18 18" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 5.5v-2h11v2M9 3.5v11M7 14.5h4"/></svg>"#,
);
static GATHER: Icon = Icon::svg(
    "gather",
    r#"<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.5">
<rect x="2.5" y="2.5" width="6" height="9" rx="1.25"/>
<rect x="11.5" y="2.5" width="6" height="4" rx="1.25"/>
<rect x="2.5" y="14.5" width="6" height="3" rx="1.25"/>
<rect x="11.5" y="9.5" width="6" height="8" rx="1.25"/></svg>"#,
);
static RESIZE: Icon = Icon::svg(
    "resize-table",
    r#"<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"><path d="M4 12l8-8M9 12l3-3"/></svg>"#,
);
static ADD_COLUMN: Icon = Icon::svg(
    "add-column",
    r#"<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"><path d="M6 4v8M10 4v8"/></svg>"#,
);
static ADD_ROW: Icon = Icon::svg(
    "add-row",
    r#"<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"><path d="M4 6h8M4 10h8"/></svg>"#,
);

pub(super) fn viewport(s: &Canvas, (w, h): (f32, f32)) -> [f32; 2] {
    let left = if s.sidebar { sidebar::WIDTH } else { 0.0 };
    let right = match s.inspector {
        true => inspector::WIDTH,
        #[cfg(target_os = "macos")]
        false if s.assistant_shown() => super::assistant::WIDTH,
        false => 0.0,
    };
    [w - left - right, h - BAR - FORMULA - FOOT - 3.0]
}

#[cfg(target_os = "macos")]
fn picture(s: &Canvas, target: super::agent_picture::Target, cx: &mut Cx<Canvas>) -> El {
    let t = theme(cx.system_dark(), cx.system_increased_contrast());
    let (w, h) = cx.window_size();
    let p = s.project();
    s.images.begin(cx.env().scale, p.logical([w, h]));
    let links = formulas::Links::new(s, &t);
    let overview = (p.zoom < GRID_ZOOM).then(|| s.areas(&[], None));
    let mut cards: std::collections::HashMap<_, _> =
        charts::views_matching(s, &t, |id| target.includes(super::layers::Layer::Chart(id)))
            .into_iter()
            .collect();
    let mut world = el().live_offset(&p.pan);
    for layer in p
        .layer_order()
        .into_iter()
        .filter(|layer| target.includes(*layer))
    {
        let card = match layer {
            super::layers::Layer::Table(id) => {
                let i = p.tables.iter().position(|t| t.id == id).unwrap();
                let card = match &overview {
                    Some(areas) => overview_table(s, i, &t, areas, w / p.zoom - p.pan.get()[0]),
                    None => table(s, i, &t, &links, Some(p.logical([w, h])), None),
                };
                card.absolute(0.0, 0.0).live_offset(&p.tables[i].position)
            }
            super::layers::Layer::Chart(id) => cards.remove(&id).unwrap(),
        };
        world = world.child(card);
    }
    el().key("agent-picture")
        .size(w, h)
        .fill(t.workspace)
        .clip_soft(0.0)
        .child(
            el().absolute(0.0, 0.0)
                .size(w / p.zoom, h / p.zoom)
                .origin(0.0, 0.0)
                .scale(p.zoom)
                .child(world),
        )
}

pub(super) fn view(s: &Canvas, cx: &mut Cx<Canvas>) -> El {
    #[cfg(target_os = "macos")]
    if let Some(target) = s.picture {
        return picture(s, target, cx);
    }
    cx.keyboard_focus_only();
    let t = theme(
        s.settings.values.dark(cx.system_dark()),
        cx.system_increased_contrast(),
    );
    let effects = ui::use_materials(cx);
    let (w, h) = cx.window_size();
    let p = s.project();
    let left = if s.sidebar { sidebar::WIDTH } else { 0.0 };
    let viewport = p.logical(viewport(s, (w, h)));
    // Place the samples before Rune binds the live offsets on the first frame.
    if s.initial_layout {
        p.arrange(viewport);
    }
    s.images.begin(cx.env().scale, viewport);
    let links = formulas::Links::new(s, &t);
    let clip = p.culls_cells().then_some(viewport);
    let end = viewport[0] - p.pan.get()[0];
    let overview = (p.zoom < GRID_ZOOM).then(|| s.areas(&[], None));
    let heatmap = if overview.is_none() && s.chart_data.is_none() {
        s.heatmap.scale(p, t.dark)
    } else {
        None
    };
    let data = s
        .chart_data
        .filter(|data| p.has_cells(*data))
        .map(|(i, _)| i);
    let mut world = el().w_full().h_full().live_offset(&p.pan);
    let mut chart_cards: std::collections::HashMap<_, _> =
        charts::views(s, &t).into_iter().collect();
    let tables: std::collections::HashMap<_, _> = p
        .tables
        .iter()
        .enumerate()
        .map(|(i, t)| (t.id, i))
        .collect();
    for layer in p.layer_order() {
        match layer {
            super::layers::Layer::Chart(id) => {
                world = world.child(chart_cards.remove(&id).unwrap())
            }
            super::layers::Layer::Table(id) => {
                let i = tables[&id];
                if data == Some(i) {
                    continue;
                }
                let card = match &overview {
                    Some(all) => overview_table(s, i, &t, all, end),
                    None => table(s, i, &t, &links, clip, heatmap.as_ref()),
                };
                world = world.child(card.absolute(0.0, 0.0).live_offset(&p.tables[i].position));
            }
        }
    }
    if let Some(i) = data {
        let card = match &overview {
            Some(all) => overview_table(s, i, &t, all, end).on_press(Canvas::edit_chart),
            None => table(s, i, &t, &links, clip, None),
        };
        world = world.child(card.absolute(0.0, 0.0).live_offset(&p.tables[i].position));
    }
    world = world.children(carrying::landing(s, &t));
    world = world.children(cell_editor(s, &t, &links));
    world = world.children(notes::card(s, &t));
    world = world.children(super::sliders::view(s, &t, viewport));
    world = world.children(guides::views(s, &t));
    let name = match s.renaming {
        Some(target @ Rename::Table(i)) => p
            .tables
            .get(i)
            .map(|t| (target, &t.position, t.size()[0], 6.0)),
        Some(target @ Rename::Chart(i)) => p
            .charts
            .get(i)
            .map(|c| (target, &c.position, c.size[0].max(180.0), 7.0)),
        _ => None,
    };
    if let Some((target, position, width, y)) = name {
        world = world.child(
            el().absolute(0.0, 0.0)
                .live_offset(position)
                .size(width, TITLE)
                .child(
                    name_field(s, &t, target)
                        .absolute(9.0, y)
                        .size(width - 18.0, 30.0),
                ),
        );
    }
    let stage = el()
        .key("canvas")
        .h_full()
        .min_w(0.0)
        .grow(1.0)
        .min_h(0.0)
        .fill(t.workspace)
        .clip_soft(0.0)
        .cursor(Cursor::Grab)
        .preserve_focus_on_press(s.is_typing())
        .on_a11y_action(Canvas::press_named)
        .on_layout_tx(move |s: &mut Canvas, [_, _, width, height], tx| {
            let before = std::mem::replace(&mut s.viewport, [width, height])[0];
            let narrower = width < before && s.window == (w, h);
            if narrower {
                s.make_way(before);
            }
            if s.initial_layout || s.window != (w, h) {
                s.window = (w, h);
                s.initial_layout = false;
                s.changed();
                tx.request_poll();
            }
            if !narrower || !s.project().redraw_on_pan() {
                tx.live_only();
            }
        })
        .on_drag(|s: &mut Canvas, d, tx| s.drag(None, d, tx))
        .accepts_extensions(&files::DROPPED)
        .on_drop_files(|s: &mut Canvas, paths, tx| {
            let at = tx.drop_point().map(|point| [point.x, point.y]);
            s.dropping = false;
            s.drop_files(paths, at, tx);
        })
        .on_drop_rejected(|s: &mut Canvas, _, tx| {
            s.say("Drop CSV or tab-separated files to make tables, images to add them, or an Excel workbook or canvas file to open a new canvas.".into(), tx);
        })
        .on_drop_hover(|s: &mut Canvas, over, _| s.dropping = over)
        .on_magnify(|s: &mut Canvas, ev, tx| {
            s.zoom_at(s.project().zoom * (1.0 + ev.delta), [ev.x, ev.y], tx);
            true
        })
        .on_wheel(Canvas::wheel)
        .child(
            el().absolute(-PITCH, -PITCH)
                .size(w + PITCH, h + PITCH)
                .pixels_tile(&s.dots, [PITCH; 2])
                .pixels_tint(t.faint.alpha(0.55))
                .live_offset(&p.dot_offset)
                .inert(),
        )
        .child(
            el().absolute(0.0, 0.0)
                .size(viewport[0], viewport[1])
                .origin(0.0, 0.0)
                .scale(p.zoom)
                .child(world),
        )
        .children(s.dropping.then(|| {
            // Where files would land, as the Finder outlines a folder.
            let [w, h] = s.viewport;
            let ring = el().absolute(3.0, 3.0).size(w - 6.0, h - 6.0).radius(8.0);
            ring.border(2.5, t.accent).inert()
        }));
    let mut content = row().w_full().grow(1.0).min_h(0.0).child(stage);
    if s.inspector {
        content = content.child(inspector::panel(s, &t));
    }
    #[cfg(target_os = "macos")]
    if s.assistant_shown() {
        content = content.child(super::assistant::view(s, &t));
    }
    let rule = || el().w_full().h(1.0).fill(t.edge);
    let lights = cx.titlebar_inset();
    // Beside the sidebar's material the window has no backing of its own. What nothing is painted
    // on shows the desktop.
    let main = col()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .fill(t.bg)
        .child(
            toolbar(
                s,
                &t,
                if s.sidebar { 0.0 } else { lights },
                w - left,
                s.toolbar_alignment(w),
            )
            .fill(t.bg),
        )
        .child(rule())
        .child(formula(s, &t, &links, heatmap.as_ref()).fill(t.bg))
        .child(rule())
        .child(content)
        .child(rule())
        .child(footer(s, &t).fill(t.panel));
    let mut root = row()
        .w_full()
        .h_full()
        .on_paste_content(Canvas::paste_content);
    root = root.on_focus_within_change(|s: &mut Canvas, _, tx| s.refresh_menus(tx));
    if s.sidebar {
        root = root.child(ui::material(
            sidebar::sidebar(s, &t, lights),
            rune::SystemMaterial::Sidebar,
            effects,
        ));
    }
    root = root.key("canvas-root").child(main);
    root = root.children(formulas::browser(s, &t, w, h));
    root = root.children(suggest::popup(s, &t));
    if let Some(quick) = &s.quick {
        root = root.child(crate::quick::palette(
            quick,
            &t,
            |s: &mut Canvas| s.quick.as_mut(),
            Canvas::quick_action,
        ));
    }
    root = root.children(find::bar(s, &t));
    root = root.children(super::agent_settings::panel(s, &t, w, h));
    root = root.children(super::duplicates::panel(s, &t, w, h));
    root = root.children(super::split::panel(s, &t, w, h));
    root = root.children(super::scripts::panel(s, &t, w, h));
    root = root.children(super::notices::panel(s, &t, w, h));
    root = root.children(super::shortcuts::view(s, &t, w, h));
    root = root.children(super::script_guide::view(s, &t, w, h));
    root = root.children(super::templates::view(s, &t, w, h));
    root = root.children(super::settings::view(s, &t, w, h));
    #[cfg(target_os = "macos")]
    {
        root = root.children(super::printing::view(s, &t, w));
    }
    #[cfg(target_os = "macos")]
    {
        root = root.children(super::google::panel::dialog(s, &t));
    }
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
        .build(&ui::kit(&t), &mut layer);
        root = root.children(layer);
    }
    root.instant_changes().motion(Spring::NONE)
}

fn footer(s: &Canvas, t: &Theme) -> El {
    let preview = s
        .resizing
        .and_then(|i| s.footer_preview(i))
        .map(|preview| preview.message());
    let p = s.project();
    let (status, detail, failed) = s.save_status();
    let error = s.name_error().or(s.notice);
    let said = s.said.as_ref().filter(|_| !s.footer_taken());
    let said = said.map(|said| said.message.as_str());
    let coming = s.images_coming();
    let help = if let Some(what) = s.save_failure() {
        what
    } else if let Some(msg) = error {
        msg
    } else if s.renaming == Some(Rename::Project) {
        "Return to name the canvas    ·    Esc to cancel"
    } else if s.renaming.is_some() {
        "Press Return to finish, or Escape to cancel."
    } else if s.resizing.is_some() {
        preview
            .as_deref()
            .unwrap_or("Drag to resize    ·    Esc to cancel")
    } else if s.pull.is_some() {
        "Drag over the cells to fill    ·    Esc to cancel"
    } else if s.captioning.is_some() {
        "Return to keep the caption    ·    Esc to cancel"
    } else if s.moving.is_some() {
        "Drag to move rows or columns    ·    Esc to cancel"
    } else if p.cells_selected()
        && p.far.is_none()
        && s.number_open == Some((p.id, p.tables[p.active.0].id, p.active.1))
    {
        "Up and Down to change the number    ·    Esc to return to the cells"
    } else if s.carrying.is_some() {
        if s.carried_table().is_some() {
            "Release to create a new table    ·    Original cells stay    ·    Esc to cancel"
        } else {
            "Drag to move cells    ·    Hold Option to copy    ·    Esc to cancel"
        }
    } else if s.editing.is_some() && !s.input.text.starts_with('=') {
        "Return to apply    ·    Esc to cancel    ·    Option-Return for a new line"
    } else if s.editing.is_some() {
        "Return to apply    ·    Esc to cancel    ·    Click or drag cells to insert a reference"
    } else if let Some(said) = said {
        said
    } else if let Some(coming) = &coming {
        coming
    } else if s.project().zoom < GRID_ZOOM {
        "Click a table to open it at 100%    ·    Scroll or drag the canvas to pan    ·    Option-scroll to zoom"
    } else if s.chart_data.is_some() {
        "Drag over the source cells to choose chart data    ·    Esc to cancel"
    } else if s.project().words().is_some() {
        "Drag to move    ·    Drag a side to change the width    ·    Delete to remove"
    } else if s.project().chart.is_some() {
        "Drag inside to move    ·    Drag an edge or corner to resize    ·    Delete to remove    ·    Esc to cancel"
    } else if !s.project().selected.is_empty() {
        "Shift-click titles to change the selection    ·    Drag a title or use the arrow keys to move    ·    Delete to remove"
    } else {
        "Shift-click titles to select tables    ·    Drag a column divider to resize    ·    Scroll or drag the canvas to pan    ·    Option-scroll to zoom"
    };
    let p = s.project();
    let show_totals = !failed
        && said.is_none()
        && coming.is_none()
        && p.cells_selected()
        && !p.one_cell()
        && !s.footer_taken();
    let leading = if let Some(progress) = s.excel.status(t, s.save_failure().or(error)) {
        progress
    } else if show_totals {
        row()
            .key("selection-totals")
            .role("group")
            .label("Selection Totals")
            .items_center()
            .gap(2.0)
            .children(ui::summary_pairs(p.summary(), t, true, Canvas::command))
    } else {
        text(help)
            .label(help)
            .help(help)
            .key(if failed { "save-error" } else { "canvas-help" })
            .font(font(12.0, 400.0))
            .color(if failed {
                t.danger
            } else {
                match (error, said) {
                    (Some(_), _) => t.danger,
                    (_, Some(_)) => t.text,
                    _ => t.muted,
                }
            })
            .truncate_fade()
    };
    #[cfg(target_os = "macos")]
    let live = s.live_status();
    #[cfg(not(target_os = "macos"))]
    let live = None::<(&str, &str)>;
    row()
        .w_full()
        .h(FOOT)
        .px(16.0)
        .items_center()
        .gap(12.0)
        .child(leading.grow(1.0).min_w(0.0).clip_soft(0.0))
        .children((error.is_some() || said.is_some()).then(|| super::notices::detail_button(t)))
        .children(p.chart.map(|i| {
            let [w, h] = p.charts[i].size;
            text(format!("{w:.0} × {h:.0}"))
                .key("chart-dimensions")
                .help(match p.charts[i].image {
                    Some(_) => "Image dimensions are shown in points.",
                    None => "Chart dimensions are shown in points.",
                })
                .font(font(12.0, 500.0))
                .color(t.muted)
        }))
        .children(live.map(|(status, detail)| {
            let words = text(status)
                .key("live-status")
                .help(detail)
                .font(font(12.0, 500.0))
                .color(t.muted);
            match status {
                "Sync paused" => words
                    .color(t.accent)
                    .on_press(|s: &mut Canvas, tx: &mut Tx| s.act("google-compare", tx)),
                _ => words,
            }
        }))
        .child(
            text(status)
                .key("save-status")
                .help(detail)
                .font(font(12.0, 500.0))
                .color(if failed { t.danger } else { t.muted }),
        )
        .child(el().size(1.0, 16.0).fill(t.edge))
        .child(zoom_controls(p.zoom, t))
}

fn zoom_controls(zoom: f32, t: &Theme) -> El {
    let button = |key: &'static str, help: &'static str, action, label: &str, width, size| {
        let name = match action {
            Zoom::Actual => format!("{label}, {help}"),
            _ => help.to_owned(),
        };
        let button = el()
            .key(key)
            .role("button")
            .label(name)
            .help(help)
            .size(width, 24.0)
            .radius(5.0)
            .center()
            .preserve_focus_on_press(true)
            .child(text(label).font(font(size, 550.0)).color(t.text));
        if matches!(action, Zoom::Out) && zoom <= super::MIN_ZOOM
            || matches!(action, Zoom::In) && zoom >= super::MAX_ZOOM
        {
            button.disabled(true).opacity(0.4)
        } else {
            button
                .focusable(true)
                .cursor(Cursor::Pointer)
                .hover(t.hover)
                .press(t.press)
                .on_press(move |s: &mut Canvas, tx: &mut Tx| s.zoom(action, tx))
        }
    };
    let percent = zoom * 100.0;
    let label = if percent < 10.0 && percent.fract() != 0.0 {
        format!("{percent:.1}%")
    } else {
        format!("{percent:.0}%")
    };
    row()
        .items_center()
        .gap(4.0)
        .child(
            row()
                .fill(t.field)
                .radius(6.0)
                .child(button(
                    "zoom-out",
                    "Zoom out (⌘−)",
                    Zoom::Out,
                    "−",
                    26.0,
                    16.0,
                ))
                .child(button(
                    "zoom-actual",
                    "Actual size (⌘0)",
                    Zoom::Actual,
                    &label,
                    50.0,
                    12.0,
                ))
                .child(button("zoom-in", "Zoom in (⌘+)", Zoom::In, "+", 26.0, 16.0)),
        )
        .child(button(
            "zoom-fit",
            "Fit all tables and charts (⌘9)",
            Zoom::Fit,
            "Fit",
            36.0,
            12.0,
        ))
}

fn editor(s: &Canvas, t: &Theme, place: Place, links: &formulas::Links<'_>) -> El {
    let style = s.project().style();
    let mut font = styled_font(&style);
    if place == Place::Bar {
        font.size = f32::from(TEXT_SIZE);
    } else {
        font.line_height = rows::line(&style);
    }
    let field = text_input(&s.input, font)
        .key(place.key())
        .label("Edit Cell")
        .active_descendant(s.suggested())
        .color(t.text)
        .caret(t.accent, t.accent.alpha(0.25))
        .align_y(Align::Center)
        .no_focus_ring()
        .on_edit(|s: &mut Canvas| &mut s.input)
        .on_input_change(Canvas::complete_text)
        .on_input_key(Canvas::edit_key)
        .on_pressing_change(|s: &mut Canvas, on, _| s.fresh &= !on)
        .text_highlights(links.editing_chips());
    s.spelling_field(field, &s.input, place.key())
}

/// The cell someone types in, above all others. It grows with its text, but not with a formula,
/// which would cover the cells to point at.
fn cell_editor(s: &Canvas, t: &Theme, links: &formulas::Links<'_>) -> Option<El> {
    s.editing.filter(|place| *place == Place::Cell)?;
    let p = s.project();
    let (i, at) = p.active;
    let table = &p.tables[i];
    let style = p.style();
    let pan = p.pan.get();
    let [left, _] = table.position.get();
    let [dx, dy] = table.pinned(pan);
    let x = GUTTER + table.x(at.col) + if at.col == 0 { dx } else { 0.0 };
    let y = table.title_height() + HEAD + table.y(at.row) + if at.row == 0 { dy } else { 0.0 };
    let [own, high] = table.cell_size(at).map(|side| side - 1.0);
    let text = &*s.input.text;
    let field = editor(s, t, Place::Cell, links);
    let (field, width, height) = if text.starts_with('=') {
        (field.single_line(), own, high)
    } else {
        // Room for the padding and the caret.
        let around = 24.0;
        let longest = text.split('\n').map(|line| styled_width(line, &style));
        let room = s.world_viewport()[0] - pan[0] - left - x - 8.0;
        let width = longest.fold(0.0, f32::max) + around;
        let width = width.clamp(own, room.clamp(own, own.max(460.0)));
        let lines = rows::lines(text, &style, width - around);
        (field, width, high.max(rows::height(lines, &style)))
    };
    let ink = t.ink(table.tint);
    let field = el()
        .absolute(x, y)
        .size(width, height)
        .fill(t.bg)
        .child(field.w_full().h_full().px(9.0))
        .child(
            el().absolute(-1.0, -1.0)
                .size(width + 2.0, height + 2.0)
                .border(2.0, ink)
                .inert(),
        );
    // It stays with its table when that is dragged.
    Some(
        el().absolute(0.0, 0.0)
            .live_offset(&table.position)
            .child(field),
    )
}

fn formula(
    s: &Canvas,
    t: &Theme,
    links: &formulas::Links<'_>,
    heatmap: Option<&super::heatmap::Scale>,
) -> El {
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
                text("Select All Tables")
                    .key("select-tables")
                    .role("button")
                    .h(24.0)
                    .align_y(Align::Center)
                    .font(font(12.0, 550.0))
                    .color(t.accent)
                    .cursor(Cursor::Pointer)
                    .on_press(Canvas::select_all_tables),
            );
    }
    if !p.active_visible() {
        return base.child(
            text(match p.tables[p.active.0].has_folded() {
                true => "No rows are visible. Expand a group to edit this table.",
                false => "No rows are visible. Clear the filter to edit this table.",
            })
            .font(font(13.0, 450.0))
            .color(t.muted),
        );
    }
    let address = format!(
        "{}{}",
        names::qualifier(&p.tables[p.active.0].name),
        p.address()
    );
    let field = if s.editing == Some(Place::Bar) {
        editor(s, t, Place::Bar, links).single_line()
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
    .children(
        heatmap
            .filter(|_| !s.is_typing())
            .map(|scale| scale.legend(t)),
    )
}

fn toolbar(s: &Canvas, t: &Theme, lights: f32, width: f32, alignment: bool) -> El {
    let p = s.project();
    let formatting = p.cells_selected() && p.active_visible();
    // The buttons lose their labels before the canvas loses its name.
    let space = width - lights;
    let compact = space < if formatting { 1070.0 } else { 750.0 };
    let mut bar = row()
        .key("toolbar")
        .role("toolbar")
        .label("Canvas Tools")
        .on_focus_within_change(|s: &mut Canvas, _, tx| s.refresh_menus(tx))
        .on_key(Canvas::toolbar_key)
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
                .tab_always(true)
                .help(s.command_tip("sidebar"))
                .on_press(Canvas::toggle_sidebar),
        );
    }
    // The sidebar already shows the title when the tools need the whole bar.
    if !s.sidebar || !formatting || width >= 600.0 {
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
    }
    if formatting {
        bar = bar.child(inspector::quick_format(s, t, compact, !alignment));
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
        .help(format!("Add {}", s.command_tip("add-table")))
        .focusable(true)
        .tab_always(true)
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
    let menu = |key, title: &'static str, glyph| {
        let mut button = ui::icon_button(t, key, title, glyph, false)
            .tab_always(true)
            .press_on_return()
            .preserve_focus_on_press(s.is_typing() || s.renaming.is_some())
            .gap(5.0)
            .px(6.0)
            .on_press(move |s: &mut Canvas, tx: &mut Tx| s.toolbar_menu(title, tx));
        if !compact {
            button = button
                .child(text(title).font(font(13.0, 500.0)).color(t.text))
                .child(icon(&icons::CHEVRON, 11.0).color(t.muted));
        }
        button
    };
    #[cfg(target_os = "macos")]
    let assistant = {
        let named = space >= if formatting { 1150.0 } else { 830.0 };
        Some(super::assistant::toggle(s, t, !named))
    };
    #[cfg(not(target_os = "macos"))]
    let assistant: Option<El> = None;
    bar.child(if p.free_columns() >= s.settings.values.cols {
        add.on_press(|s: &mut Canvas, tx: &mut Tx| s.act("add-table", tx))
            .cursor(Cursor::Pointer)
    } else {
        add.disabled(true)
            .opacity(0.5)
            .help("Add Table. The canvas has reached its column limit.")
    })
    .child(menu("insert", "Insert", &INSERT))
    .child(menu("arrange", "Arrange", &GATHER))
    .child(super::sharing::button(s, t, compact))
    .child(
        ui::icon_button(t, "quick", "More", &icons::MORE, false)
            .tab_always(true)
            .press_on_return()
            .preserve_focus_on_press(s.is_typing() || s.renaming.is_some())
            .help("More Commands (Quick Actions: ⌘K)")
            .on_press(|s: &mut Canvas, tx: &mut Tx| s.toolbar_menu("More", tx)),
    )
    .child(el().size(1.0, 18.0).fill(t.edge))
    .children(assistant)
    .child(inspector::toggle(s, t, compact))
}

pub(super) fn name_field(s: &Canvas, t: &Theme, target: Rename) -> El {
    let color = if s.name_error().is_some() {
        t.danger
    } else {
        t.accent
    };
    let field = text_input(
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
    .label(match target {
        Rename::Project => "Canvas name",
        Rename::Table(_) => "Table name",
        Rename::Chart(_) if s.project().image().is_some() => "Image name",
        Rename::Chart(_) => "Chart title",
        Rename::Axis(_, side) => side.title(),
        Rename::AxisTitle(_, false) => "X Axis Title",
        Rename::AxisTitle(_, true) => "Y Axis Title",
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
        if !on && s.renaming == Some(target) && s.menu.is_none() && !s.reading_panel() {
            s.end_rename(true);
        }
    });
    s.spelling_field(field, &s.title, target.key())
}

fn title(s: &Canvas, i: usize, t: &Theme, width: f32) -> El {
    let table = &s.project().tables[i];
    let name = &table.name;
    let grip = if table.locked {
        &super::locks::ICON
    } else {
        &GRIP
    };
    let base = row()
        .absolute(0.0, 0.0)
        .size(width, TITLE)
        .items_center()
        .px(9.0)
        .gap(7.0)
        .fill(t.bg);
    if s.renaming == Some(Rename::Table(i)) {
        return base;
    }
    if !table.show_title {
        return s.reachable(
            el().key(format!("table-{i}-title"))
                .role("button")
                .label(format!("Table {name}, {} × {}", table.cols, table.rows))
                .help("Select this table, or drag it to move it.")
                .absolute(-9.0, -10.0)
                .size(24.0, 24.0)
                .radius(12.0)
                .fill(t.panel)
                .border(1.0, t.edge)
                .center()
                .cursor(Cursor::Grab)
                .child(icon(grip, 14.0).color(t.muted))
                .on_drag(move |s: &mut Canvas, d, tx| s.drag(Some(i), d, tx))
                .on_secondary_press(move |s: &mut Canvas, at, tx| s.table_menu(i, at, tx)),
            At::Table(i),
        );
    }
    let title = base
        .key(format!("table-{i}-title"))
        .role("button")
        .label(format!("Table {name}, {} × {}", table.cols, table.rows))
        .hover(t.header)
        .cursor(Cursor::Grab)
        .preserve_focus_on_press(s.editing.is_some())
        .child(icon(grip, 15.0).color(t.faint))
        .child(
            text(name.clone())
                .font(font(15.0, 600.0))
                .color(t.text)
                .grow(1.0)
                .min_w(0.0)
                .truncate_fade(),
        )
        .on_drag(move |s: &mut Canvas, d, tx| s.drag(Some(i), d, tx))
        .on_secondary_press(move |s: &mut Canvas, at, tx| s.table_menu(i, at, tx));
    let mut title = s.reachable(title, At::Table(i));
    if width >= 220.0 && table.filter.is_some() {
        title = title.child(
            text("Clear Filter")
                .key(format!("table-{i}-clear-filter"))
                .role("button")
                .label("Clear Filter")
                .font(font(12.0, 550.0))
                .color(t.accent)
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut Canvas, tx: &mut Tx| {
                    if s.refuse_locked(s.project().tables[i].locked, tx) {
                        return;
                    }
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
            .help("Rename this table.")
            .size(26.0, 26.0)
            .radius(5.0)
            .center()
            .hover(t.hover)
            .cursor(Cursor::Pointer)
            .child(icon(&icons::PENCIL, 15.0).color(t.muted))
            .on_press(move |s: &mut Canvas, tx: &mut Tx| s.begin_rename(i, tx)),
    )
}

// Tiny cells would be unreadable and could mount every cell in a large import.
// Keep each table's footprint but draw the label and border in screen points.
fn overview_table(s: &Canvas, i: usize, t: &Theme, all: &[guides::Area], end: f32) -> El {
    let p = s.project();
    let table = &p.tables[i];
    let [w, h] = table.size().map(|v| v * p.zoom);
    let ink = t.ink(table.tint);
    let active = p.selected.contains(&i)
        || (p.cells_selected() && p.active.0 == i)
        || p.mixed.contains(&super::layers::Layer::Table(table.id));
    let mut card = el()
        .key(format!("table-{i}"))
        .role("button")
        .label(format!("Open {}", table.name))
        .focusable(true)
        .help(&table.name)
        .size(w, h)
        .origin(0.0, 0.0)
        .scale(1.0 / p.zoom)
        .radius(4.0)
        .fill(t.bg.mix(ink, if active { 0.18 } else { 0.08 }))
        .border(1.0, ink.alpha(if active { 1.0 } else { 0.45 }))
        .hover(t.bg.mix(ink, 0.25))
        .cursor(Cursor::ZoomIn)
        .on_key(move |s: &mut Canvas, ev, tx| {
            if matches!(ev.key, Key::Tab | Key::Escape) {
                return s.overview_key(ev, tx) || s.object_key(ev, tx);
            }
            if ev.key == Key::Enter || matches!(&ev.key, Key::Text(text) if text == " ") {
                s.jump_table(i, tx);
                true
            } else {
                false
            }
        })
        .on_drag(move |s: &mut Canvas, d, tx: &mut Tx| {
            if !s.mixed_drag(
                Some(super::layers::Layer::Table(s.project().tables[i].id)),
                d,
                tx,
            ) && d.phase == rune::Phase::Up
                && !d.cancelled()
                && d.dx.hypot(d.dy) <= super::layout::DRAG_THRESHOLD
            {
                if s.chart_data.is_some() {
                    s.edit_chart(tx);
                } else {
                    s.jump_table(i, tx);
                }
            }
        })
        .on_secondary_press(move |s: &mut Canvas, at, tx| s.table_menu(i, at, tx));
    // A tall stack can fit in a very narrow strip. Keep the names legible in the empty space to
    // the right of a table, up to the next object there or the end of the window. There is none if
    // another covers the table's right side, or ends with it.
    let beside = || {
        let [x, y, width, _] = all[i];
        let (right, low) = (x + width, y + 17.0 / p.zoom);
        let next = all
            .iter()
            .enumerate()
            .filter(|(j, [left, top, wide, high])| {
                *j != i && left + wide >= right && *top < low && top + high > y
            });
        let next = next.map(|(_, area)| area[0].max(right)).fold(end, f32::min);
        ((next - right) * p.zoom - 12.0).min(160.0)
    };
    let label = Style {
        size: Some(11),
        bold: true,
        ..Style::default()
    };
    let fits = styled_width(&table.name, &label) <= w - 8.0;
    let room = if fits { 0.0 } else { beside() };
    let outside = room > w.max(40.0);
    if (w >= 20.0 || outside) && h >= 16.0 {
        let (x, width) = match outside {
            true => (w + 6.0, room),
            false => (4.0, w - 8.0),
        };
        card = card.child(
            text(&table.name)
                .absolute(x, 1.0)
                .size(width, 16.0)
                .font(font(11.0, 600.0))
                .color(t.text)
                .truncate_fade(),
        );
    }
    s.reachable(card, At::Table(i))
}

/// How far from the window a cell can be whose text runs on into it.
const RUN: f32 = 400.0;

/// A visible row: how many are above it, its number, and where it is.
struct Line {
    slot: usize,
    r: u32,
    y: f32,
    h: f32,
}

fn sparkline(values: &[f64], [w, h]: [f32; 2], right: f32, ink: rune::Color) -> El {
    let mut plot = el().size(w, h).clip_soft(0.0).inert().a11y_hidden();
    let width = (w - right - 9.0).max(0.0);
    let inset = (h * 0.2).min(7.0);
    let mut points = Vec::with_capacity(values.len());
    for (i, level) in crate::engine::value::heights(values)
        .into_iter()
        .enumerate()
    {
        let x = if values.len() == 1 {
            0.5
        } else {
            i as f32 / (values.len() - 1) as f32
        };
        points.push([
            9.0 + width * x,
            h - inset - (h - 2.0 * inset) * level as f32,
        ]);
    }
    let Some(&[x, y]) = points.last() else {
        return plot;
    };
    if points.len() > 1 {
        let line = rune::Shape::new().stroke(points, 1.5, ink);
        plot = plot.child(rune::canvas(line).size(w, h).inert());
    }
    plot.child(
        el().absolute(x - 2.5, y - 2.5)
            .size(5.0, 5.0)
            .radius(2.5)
            .fill(ink)
            .inert(),
    )
}

fn table(
    s: &Canvas,
    i: usize,
    t: &Theme,
    links: &formulas::Links<'_>,
    clip: Option<[f32; 2]>,
    heatmap: Option<&super::heatmap::Scale>,
) -> El {
    let table = &s.project().tables[i];
    let [width, height] = table.size();
    let height = height - table.caption_height();
    let title_height = table.title_height();
    let project = s.project();
    let tint = table.tint;
    let color = t.ink(tint);
    let palette = table.design.palette(t, tint);
    let selected = project.selected.contains(&i)
        || project
            .mixed
            .contains(&super::layers::Layer::Table(table.id));
    let ranges = match project.cells_selected() && project.active.0 == i {
        true => project.ranges(),
        false => vec![],
    };
    let active = (!ranges.is_empty()).then(|| project.cell());
    let heatmap = heatmap.filter(|_| active.is_some());
    let highlights = links.outlines(s, i);
    let chart_highlight = charts::highlights(s, i, t);
    let mut body = el()
        .role("grid")
        .label(table.name.clone())
        .row_count(table.rows as usize)
        .column_count(table.cols as usize)
        .size(width, height)
        .fill(palette.lines)
        .clip_rounded(10.0)
        .children(table.show_title.then(|| title(s, i, t, width)));
    let marked = t.heading(tint);
    // An arrow stays where whole columns or rows are selected, since its menu is about them.
    let whole = |target: Target| {
        let [down, across] = s.project().whole();
        ranges.iter().any(|r| match target {
            Target::Column(c) => down && !across && (r.min.col..=r.max.col).contains(&c),
            Target::Row(row) => across && !down && (r.min.row..=r.max.row).contains(&row),
            _ => false,
        })
    };
    let filtered = |c: u32| table.filter.as_ref().is_some_and(|f| f.on(c).is_some());
    let heading = |key: String, label: String, on: bool, target: Target, w: f32, h: f32| {
        let space: f32 = match target {
            Target::Column(c) if c == table.last_col() && c + 1 < table.cols => 28.0,
            _ => 0.0,
        };
        let points = match target {
            Target::Row(r) if r >= 999 => 8.0,
            Target::Row(r) if r >= 99 => 9.0,
            _ => 11.0,
        };
        let (role, name) = match target {
            Target::Column(c) => ("columnheader", project.column_name(i, c)),
            Target::Row(r) => ("rowheader", format!("Row {}", r + 1)),
            _ => ("button", "Select all cells".into()),
        };
        let mut heading = text(label)
            .key(key)
            .role(role)
            .label(name)
            .size(w, h)
            .pr(space.min((w - 24.0).max(0.0)))
            .font(font(points, if on { 650.0 } else { 500.0 }))
            .align(Align::Center)
            .align_y(Align::Center)
            .fill(if on { marked } else { t.header })
            .color(if on { color } else { t.muted })
            .hover_group_pointer()
            .cursor(if s.moving.is_some() {
                Cursor::Grabbing
            } else if s.heading_selected(i, target)
                && s.project()
                    .moving_range(matches!(target, Target::Column(_)))
                    .is_ok()
            {
                Cursor::Grab
            } else {
                Cursor::Default
            });
        let menu = match target {
            Target::Column(c) => Some((format!("Column {}", col_name(c)), format!("col-{c}"))),
            Target::Row(r) => Some((format!("Row {}", r + 1), format!("row-{r}"))),
            _ => None,
        };
        if let Some((name, key)) = menu {
            heading = heading
                .a11y_action(
                    "menu",
                    format!("Menu for {name}"),
                    move |s: &mut Canvas, tx| s.heading_menu(i, target, tx),
                )
                .a11y_action(
                    "select-together",
                    match s.heading_selected(i, target) {
                        true => "Remove from Selection",
                        false => "Add to Selection",
                    },
                    move |s: &mut Canvas, tx| s.choose_heading(i, target, tx),
                );
            let is_row = matches!(target, Target::Row(_));
            let stays = whole(target);
            if is_row {
                heading = heading.pr(12.0);
            }
            if is_row || w - space >= 52.0 {
                let high = 24.0_f32.min(h - if is_row { 7.0 } else { 0.0 });
                heading = heading.child(
                    el().key(format!("table-{i}-menu-{key}"))
                        .label(format!("Menu for {name}"))
                        .help(format!("Open the menu for {name}."))
                        // An action of the heading does this for VoiceOver.
                        .a11y_hidden()
                        .absolute(
                            w - space - if is_row { 12.0 } else { 19.0 },
                            (h - high) / 2.0,
                        )
                        .size(if is_row { 11.0 } else { 14.0 }, high)
                        .center()
                        .cursor(Cursor::Pointer)
                        .child(
                            icon(&icons::CHEVRON, 10.0)
                                .key(format!("table-{i}-menu-{key}-mark"))
                                .role("presentation")
                                .color(if on { color } else { t.muted })
                                .group_opacity(if stays { 1.0 } else { 0.0 }, 1.0)
                                .group_motion(Spring::NONE, Spring::NONE),
                        )
                        .on_drag(move |s: &mut Canvas, d, tx| {
                            d.data = d.data.max(d.dx.hypot(d.dy));
                            if d.phase == rune::Phase::Up
                                && !d.cancelled()
                                && d.data <= super::layout::DRAG_THRESHOLD
                            {
                                s.heading_menu(i, target, tx);
                            }
                        }),
                );
            }
        }
        selectable(spoken::pressable(heading), i, target)
    };
    let top = title_height + HEAD;
    // Cull in canvas coordinates, but keep original slots for filtered rows
    // and hit testing. An in-progress edit stays mounted even when panned away.
    let [px, py] = project.pan.get();
    let [tx, ty] = table.position.get();
    let [dx, dy] = table.pinned([px, py]);
    let visible = |x: f32, y: f32, w: f32, h: f32| {
        clip.is_none_or(|[vw, vh]| {
            let (left, top) = (px + tx + x, py + ty + y);
            left + w >= -CELL_H && left <= vw + CELL_H && top + h >= -CELL_H && top <= vh + CELL_H
        })
    };
    let editing =
        (s.editing == Some(Place::Cell) && project.active.0 == i).then_some(project.active.1);
    // The formula bar shows its text in the cell, too.
    let busy = (s.editing.is_some() && project.active.0 == i).then_some(project.active.1);
    let mut rows = Vec::new();
    let mut summaries = Vec::new();
    let mut slot = 0;
    for (part, y, h) in table.parts() {
        let y = top + y;
        let r = match part {
            Part::Row(r) => r,
            Part::Summary(group, row) => {
                if visible(0.0, y, width, h) {
                    summaries.push(summary::Line { group, row, y });
                }
                // Each group begins with the same band.
                slot = 0;
                continue;
            }
        };
        let shown = y + if r == 0 { dy } else { 0.0 };
        if visible(0.0, shown, width, h)
            || editing.is_some_and(|p| p.row == r)
            || s.moving.as_ref().is_some_and(|m| m.keeps(i, false, r))
        {
            rows.push(Line { slot, r, y, h });
        }
        slot += 1;
    }
    let last_row = table.visible_rows().next_back();
    let mut x = GUTTER;
    let mut columns = Vec::new();
    for c in table.visible_cols() {
        let w = table.width(c);
        let left = x + if c == 0 { dx } else { 0.0 };
        // Text from further away may run on into view.
        let shown = visible(left - RUN, 0.0, w + 2.0 * RUN, height);
        if shown
            || editing.is_some_and(|p| p.col == c)
            || s.moving.as_ref().is_some_and(|m| m.keeps(i, true, c))
        {
            columns.push((c, x, w));
        }
        x += w;
    }
    let highlight = (!table.rules.is_empty() && !rows.is_empty() && !columns.is_empty())
        .then(|| table.highlighter(&s.project().results, i));
    let paint = |p: Pos, slot: usize, style: &Style| palette.paint(t, table, p, slot, style);
    let gap = if table.gridlines { 1.0 } else { 0.0 };
    let border_neighbors = super::borders::neighbors(table);
    // What is in a row is kept together, as VoiceOver moves in a table by its rows.
    let together = |key: String, y: f32, h: f32, inside: Vec<El>| {
        let row = el().key(key).role("row").absolute(0.0, y).size(width, h);
        row.children(inside)
    };
    let draw = |mut body: El, cols: std::ops::Range<u32>, lines: std::ops::Range<u32>| {
        let lined = || rows.iter().filter(|line| lines.contains(&line.r));
        let mut heads = Vec::new();
        let mut cells: Vec<_> = lined().map(|_| Vec::new()).collect();
        if cols.start == 0 {
            if lines.start == 0 {
                heads.push(
                    heading(
                        format!("table-{i}-corner"),
                        String::new(),
                        false,
                        Target::All,
                        GUTTER - 1.0,
                        HEAD - 1.0,
                    )
                    .absolute(0.0, 0.0),
                );
            }
            for (&Line { r, h, .. }, cells) in lined().zip(&mut cells) {
                let on = |rect: &Rect| (rect.min.row..=rect.max.row).contains(&r);
                let on = ranges.iter().any(on);
                cells.push(
                    heading(
                        format!("table-{i}-row-{r}"),
                        (r + 1).to_string(),
                        on,
                        Target::Row(r),
                        GUTTER - 1.0,
                        h - 1.0,
                    )
                    .row_index(r as usize + 1)
                    .absolute(0.0, 0.0),
                );
            }
        }
        let mut over = Vec::new();
        let mut strokes = rune::Shape::new();
        let mut left = None;
        for &(c, x, w) in columns.iter().filter(|(c, _, _)| cols.contains(c)) {
            let mut above = None;
            let on = |rect: &Rect| (rect.min.col..=rect.max.col).contains(&c);
            let on = ranges.iter().any(on);
            if lines.start == 0 {
                heads.push(
                    heading(
                        format!("table-{i}-col-{c}"),
                        if filtered(c) {
                            format!("{} ▾", col_name(c))
                        } else {
                            col_name(c)
                        },
                        on || filtered(c),
                        Target::Column(c),
                        w - 1.0,
                        HEAD - 1.0,
                    )
                    .column_index(c as usize + 1)
                    .absolute(x, 0.0),
                );
            }
            for (&Line { slot, r, y, h }, cells) in lined().zip(&mut cells) {
                let place = [x, y, w, h];
                let p = Pos::new(c, r);
                strokes = super::borders::paint(strokes, table, p, &border_neighbors, place, t);
                let before = [left, above.replace(r)];
                let pane = [cols.start, lines.start];
                let Some(drawn) = table.drawn(p, before, pane, place) else {
                    continue;
                };
                let (p, slot, [w, h]) = (drawn.at, slot - drawn.above, drawn.size);
                let chosen = active == Some(p);
                let mut style = table.sheet.style(p);
                let calculated = project.results.value(i, p);
                let formula = s.formula_text(i, p);
                let linked = formula.is_none() && project.cell_link(i, p).is_some();
                let typing = chosen && s.editing.is_some();
                let mut heat = heatmap
                    .filter(|_| !typing && formula.is_none())
                    .filter(|_| style.control.is_none() && !controls::known(style.format))
                    .and_then(|scale| scale.shade(p, &calculated));
                if let Some(highlight) = &highlight {
                    let shown = project.results.display(i, p);
                    if heat.is_some() {
                        // A rule wins even when its fill already matches the saved one.
                        let mut mark = Style::default();
                        highlight(p, &calculated, &shown, &mut mark);
                        if mark != Style::default() {
                            heat = None;
                        }
                    }
                    if heat.is_none() {
                        highlight(p, &calculated, &shown, &mut style);
                    }
                }
                if let Some((_, tint)) = heat {
                    style.fill = Some(tint);
                    style.color = None;
                }
                let value = formula.map_or_else(|| calculated.clone(), Value::text);
                let control = controls::control(i, p, style.format, &value, [w - gap, h - gap], t);
                let arrow = controls::arrow(i, p, style.format, [w - gap, h - gap], t)
                    .or_else(|| super::numbers::buttons(s, i, p, [w - gap, h - gap], t))
                    .filter(|_| !typing && formula.is_none());
                let room = if arrow.is_some() { 26.0 } else { 9.0 };
                let ink = match (&value, style.color) {
                    (Value::Err(_), _) => t.danger,
                    (_, Some(tint)) => t.ink(tint),
                    _ if linked && style.fill.is_none() => t.accent,
                    _ => t.text_on(style.fill),
                };
                let spark = match &value {
                    Value::Spark(ns) if !typing && !table.failed => Some(ns),
                    _ => None,
                };
                let (mut fits, mut whole) = (Fit::Whole, None);
                let label = if chosen && s.editing == Some(Place::Cell) {
                    el()
                } else if let Some(control) = control.filter(|_| !typing && formula.is_none()) {
                    control
                } else if let Some(ns) = spark {
                    sparkline(ns, [w - gap, h - gap], room, ink).key(format!("table-{i}-{p}-spark"))
                } else {
                    let mut shown = match typing {
                        true => s.input.text.clone(),
                        // The first cell of a pivot table says why the others are missing.
                        false if table.failed && p != Pos::new(0, 0) => String::new(),
                        false => {
                            formula.map_or_else(|| project.results.display(i, p), str::to_owned)
                        }
                    };
                    let wraps = style.wrap || table.sheet.input(p).contains('\n');
                    let cell = ((i, p), (&value, &*shown));
                    if !typing && (!wraps || value.as_num().is_ok()) {
                        fits = overflow::fit(project, cell.0, cell.1, &style, &cols, busy);
                    }
                    if linked && matches!(fits, Fit::Over(_, _)) {
                        fits = Fit::Cut;
                    }
                    match &fits {
                        Fit::Short(short) => {
                            whole = Some(std::mem::replace(&mut shown, short.clone()))
                        }
                        Fit::Cut => whole = Some(shown.clone()),
                        Fit::Over(_, room) if styled_width(&shown, &style) > room - 18.0 => {
                            whole = Some(shown.clone());
                        }
                        _ => {}
                    }
                    // As many lines as fit. A row someone made lower shows fewer.
                    let fit = rows::room(h, &style);
                    let mut font = styled_font(&style);
                    font.line_height = rows::line(&style);
                    let all = 0..shown.len();
                    let lines = [
                        (style.underline || linked, DecorationLine::Underline),
                        (style.strike, DecorationLine::Strikethrough),
                    ];
                    let lines = lines.into_iter().filter(|(on, _)| *on);
                    let label = text(shown).font(font).color(ink).text_decorations(
                        lines.map(|(_, line)| TextDecoration::new(all.clone(), line)),
                    );
                    let label = match wraps && fit > 1 {
                        true => label.max_lines(fit),
                        false => label.truncate_fade(),
                    };
                    label
                        .align_y(match style.valign {
                            Some(VAlign::Top) => Align::Start,
                            Some(VAlign::Bottom) => Align::End,
                            _ => Align::Center,
                        })
                        .align(match alignment(style.align, &value) {
                            HAlign::Left => Align::Start,
                            HAlign::Center => Align::Center,
                            HAlign::Right => Align::End,
                        })
                        .inert()
                };
                let fill = paint(p, slot, &style);
                let above = if h > CELL_H { 8.0 } else { 0.0 };
                let label = match fits {
                    _ if spark.is_some() => Some(label),
                    Fit::Over(left, width) => {
                        // It covers the lines between cells that look alike.
                        let (start, end) = (x + left, x + left + width);
                        let within = |x: f32| x > start && x < end - 0.5;
                        let ends = columns.iter().map(|&(c, x, w)| (c, x + w));
                        for (c, edge) in ends.filter(|(_, edge)| within(*edge)) {
                            let look = |c| {
                                let p = Pos::new(c, r);
                                paint(p, slot, &table.sheet.style(p))
                            };
                            if table.gridlines && look(c) == look(c + 1) {
                                let line = el().absolute(edge - 1.0, y).size(1.0, h - 1.0);
                                over.push(line.fill(look(c)).inert());
                            }
                        }
                        let label = label.absolute(start, y).size(width - gap, h - gap);
                        over.push(label.px(9.0).py(above).inert());
                        None
                    }
                    _ => Some(label.w_full().h_full().pl(9.0).pr(room).py(above)),
                };
                let note = table.sheet.note(p);
                let inside = label.into_iter().chain(arrow);
                let inside = inside.chain(note.map(|_| notes::mark(t, w - gap)));
                let mut cell = drawn.cell(i, y, gap, inside.collect());
                cell = cell.fill(fill).cursor(Cursor::Default);
                if drawn.is_whole() {
                    let mut label = s.formula_label(i, p, &calculated);
                    if let Some((level, _)) = heat {
                        label += &format!("; heatmap level {level} of 5");
                    }
                    cell = cell
                        .role("gridcell")
                        .label(label)
                        .row_index(p.row as usize + 1)
                        .column_index(p.col as usize + 1)
                        .row_span(drawn.area.rows() as usize)
                        .column_span(drawn.area.cols() as usize)
                        .a11y_selected(ranges.iter().any(|range| range.contains(p)));
                }
                if chosen && drawn.is_whole() {
                    cell = s.reachable(cell, At::Cell(i, p));
                }
                let help = whole.into_iter().chain(note.map(Into::into));
                let help: Vec<String> = help.collect();
                if !help.is_empty() {
                    cell = cell.help(help.join("\n\n"));
                }
                if s.find.marks(i, p) {
                    cell = cell.fill(fill.mix(t.fill(Tint::Yellow), 0.75));
                }
                if let Some(ink) = chart_highlight(p) {
                    cell = cell.fill(fill.mix(ink, 0.18)).border(1.5, ink);
                }
                cells.push(selectable(cell, i, Target::Cell(drawn.from)));
            }
            left = Some(c);
        }
        if lines.start == 0 {
            body = body.child(together(
                format!("table-{i}-heads"),
                title_height,
                HEAD,
                heads,
            ));
        }
        let above = summaries.iter().filter(|line| lines.contains(&line.row));
        let mut above = above.peekable();
        let summary = |line| summary::row(s, i, t, line, &columns, cols.clone());
        for (&Line { r, y, h, .. }, cells) in lined().zip(cells) {
            while let Some(line) = above.next_if(|line| line.y < y) {
                body = body.child(summary(line));
            }
            body = body.child(together(format!("table-{i}-line-{r}"), y, h, cells));
        }
        body = body.children(above.map(summary));
        body = body.children(over);
        if let Some(line) = rows
            .last()
            .filter(|line| lines.contains(&line.r) && table.is_footer(line.r))
        {
            let y = line.y - 1.5;
            let across = columns.iter().filter(|(c, _, _)| cols.contains(c));
            let end = across.map(|(_, x, w)| x + w).fold(0.0, f32::max);
            body = body.child(
                el().absolute(0.0, y)
                    .size(end, 1.5)
                    .fill(color.alpha(0.55))
                    .inert(),
            );
        }
        if cols.start == 0 {
            for &Line { r, y, h, .. } in rows.iter().filter(|line| lines.contains(&line.r)) {
                body = body.child(
                    el().key(format!("table-{i}-resize-row-{r}"))
                        .label(format!("Resize row {}", r + 1))
                        // VoiceOver can’t drag. The inspector has a field for it.
                        .a11y_hidden()
                        .help("Drag to resize, or double-click to fit.")
                        .absolute(0.0, (y + h - 4.0).min(height - 7.0))
                        .size(GUTTER, 7.0)
                        .center()
                        .cursor(Cursor::ResizeRow)
                        .hover_group()
                        .on_drag(move |s: &mut Canvas, d, tx| s.resize_row(i, r, d, tx))
                        .child(
                            el().size(GUTTER - 7.0, 2.0)
                                .radius(1.0)
                                .fill(t.accent)
                                .group_opacity(0.0, 1.0),
                        ),
                );
                let (edges, last) = ([y, y + h], last_row == Some(r));
                body = body.children(hidden::marks(t, i, table, false, r, edges, last));
            }
        }
        // Dividers get a wider hit area than the line itself.
        if lines.start == 0 {
            for &(c, x, w) in columns.iter().filter(|(c, _, _)| cols.contains(c)) {
                let right = x + w;
                body = body.child(
                    el().key(format!("table-{i}-resize-col-{c}"))
                        .label(format!("Resize column {}", col_name(c)))
                        .a11y_hidden()
                        .help("Drag to resize, or double-click to fit.")
                        .absolute((right - 5.0).min(width - 9.0), title_height)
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
                let last = c == table.last_col();
                body = body.children(hidden::marks(t, i, table, true, c, [x, right], last));
            }
        }
        if !strokes.is_empty() {
            body = body.child(
                rune::canvas(strokes)
                    .key(format!("table-{i}-borders-{}-{}", cols.start, lines.start))
                    .absolute(0.0, 0.0)
                    .size(width, height)
                    .inert(),
            );
        }
        let overlay = |rect: Rect| {
            let x = table.x(rect.min.col);
            let y = table.y(rect.min.row);
            let h = table.bottom(rect.max.row) - y;
            el().absolute(GUTTER + x, top + y)
                .size(table.x(rect.max.col + 1) - x, h)
                .inert()
        };
        let copied = s.copied_ranges(i);
        if !ranges.is_empty() {
            let waiting = copied == ranges;
            let several = !project.one_cell();
            if several {
                let active = overlay(table.area(project.cell()));
                body = body.child(if waiting {
                    active.fill(color.alpha(if t.dark { 0.13 } else { 0.07 }))
                } else {
                    active.border(1.5, color)
                });
            }
            for &r in &ranges {
                let mut mark = overlay(r);
                if !waiting {
                    mark = mark.border(2.0, color);
                }
                if several {
                    mark = mark.fill(color.alpha(if t.dark { 0.17 } else { 0.09 }));
                }
                body = body.child(mark);
            }
            if let Some(to) = s.filling().filter(|to| ranges != [*to]) {
                body = body.child(overlay(to).border(1.5, color.alpha(0.6)));
            }
        }
        for (n, r) in copied.into_iter().enumerate() {
            let pane = format!("table-{i}-copied-{}-{}", cols.start, lines.start);
            body = body.child(
                overlay(r)
                    .key(if n == 0 { pane } else { format!("{pane}-{n}") })
                    .border(2.0, color)
                    .border_dash(4.0, 3.0)
                    .looping(rune::LoopSpec::dash_phase(1.0)),
            );
        }
        let whole = |r: Rect| if r.is_single() { table.area(r.min) } else { r };
        for &(r, ink) in &highlights {
            body = body.child(
                overlay(whole(r))
                    .fill(ink.alpha(if t.dark { 0.18 } else { 0.09 }))
                    .border(1.75, ink)
                    .radius(3.0),
            );
        }
        for r in s.references.users(project, i) {
            body = body.child(
                overlay(whole(r))
                    .key(format!("reference-dependent-{i}-{}", r.min))
                    .border(1.5, t.accent)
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
        let across = GUTTER + table.width(0);
        let down = top + table.height(0);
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
                    .absolute(across + dx - 1.5, title_height)
                    .size(1.5, height - title_height)
                    .fill(t.faint)
                    .inert(),
            );
        }
    }
    // Several parts have no edge to pull or to drag them by.
    let one = ranges.first().filter(|_| ranges.len() == 1);
    if let Some(&r) = one {
        body = body.children(carrying::grips(s, i, r));
    }
    if let Some(r) = one.filter(|_| s.can_fill()) {
        let (at, shows) = fill::corner(table, r.max, [dx, dy]);
        // Without the dot, a pull would end when its cell is scrolled under a frozen one.
        if shows || s.pull.is_some() {
            // Over the frozen panes, which would cut off half of it.
            let dot = fill::handle(i, t, color, at);
            body = body.child(dot.opacity(if shows { 1.0 } else { 0.0 }));
        }
    }
    if let Some(m) = s.moving.as_ref().filter(|m| m.table == i && m.moved)
        && let Some((_, edge, by)) = m.position(table, project.pan.get())
    {
        let r = m.from;
        let (x, y) = (GUTTER + table.x(r.min.col), top + table.y(r.min.row));
        let preview = [
            x + if m.cols { by[0] } else { 0.0 },
            y + if m.cols { 0.0 } else { by[1] },
            table.x(r.max.col + 1) - table.x(r.min.col),
            table.bottom(r.max.row) - table.y(r.min.row),
        ];
        let line = if m.cols {
            [GUTTER + edge - 1.5, TITLE, 3.0, height - TITLE]
        } else {
            [0.0, top + edge - 1.5, width, 3.0]
        };
        for (name, [x, y, w, h], fill) in [
            ("preview", preview, t.bg.mix(color, 0.2)),
            ("line", line, color),
        ] {
            body = body.child(
                el().key(format!("table-{i}-move-{name}"))
                    .absolute(x, y)
                    .size(w, h)
                    .fill(fill)
                    .border(2.0, color)
                    .inert(),
            );
        }
    }
    if rows.is_empty() && last_row.is_none() && table.heads().next().is_none() {
        body = body.child(
            text("No rows match.")
                .key(format!("table-{i}-empty-filter"))
                .absolute(0.0, top)
                .size(width, CELL_H)
                .font(font(12.0, 400.0))
                .wrap()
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
    let in_use = selected || project.cells_selected() && project.active.0 == i;
    let grip = |name: &str, glyph: &'static Icon| {
        el().key(format!("table-{i}-{name}"))
            .size(24.0, 24.0)
            .center()
            .child(
                el().key(format!("table-{i}-{name}-mark"))
                    .size(18.0, 18.0)
                    .group_opacity(if in_use { 1.0 } else { 0.0 }, 1.0)
                    .group_motion(Spring::NONE, Spring::NONE)
                    .radius(9.0)
                    .fill(t.panel)
                    .border(1.0, t.edge)
                    .shadow(1.0, 4.0, t.shadow)
                    .center()
                    .child(icon(glyph, 14.0).color(color)),
            )
    };
    let corner = grip(
        "resize",
        if table.locked {
            &super::locks::ICON
        } else {
            &RESIZE
        },
    )
    .label(format!("Resize {}", table.name))
    // For VoiceOver there are buttons to add rows and columns, and commands to delete them.
    .a11y_hidden()
    .help("Drag to resize the table’s rows and columns.")
    .absolute(width - 12.0, height - 12.0)
    .cursor(Cursor::ResizeNwse)
    .on_drag(move |s: &mut Canvas, d, tx| s.resize(i, None, d, tx));
    let edge = |cols: bool| {
        let (name, glyph, x, y, cursor) = if cols {
            (
                "Column",
                &ADD_COLUMN,
                width,
                title_height + dy + (HEAD - 24.0) / 2.0,
                Cursor::ResizeColumn,
            )
        } else {
            (
                "Row",
                &ADD_ROW,
                dx + (GUTTER - 24.0) / 2.0,
                height,
                Cursor::ResizeRow,
            )
        };
        grip(&format!("add-{}", name.to_lowercase()), glyph)
            .role("button")
            .label(format!("Add {name}"))
            .help(format!(
                "Click to add a {}, or drag to add several",
                name.to_lowercase()
            ))
            .focusable(true)
            .absolute(x, y)
            .cursor(cursor)
            .a11y_actions(&[rune::a11y::Action::Click])
            .on_key(move |s: &mut Canvas, ev, tx| {
                if ev.mods.cmd
                    || ev.mods.ctrl
                    || ev.mods.alt
                    || !(matches!(ev.key, rune::Key::Enter)
                        || matches!(&ev.key, rune::Key::Text(v) if v == " "))
                {
                    return false;
                }
                s.add_end(i, cols, tx);
                true
            })
            .on_drag(move |s: &mut Canvas, d, tx| s.resize(i, Some(cols), d, tx))
    };
    el().key(format!("table-{i}"))
        .size(width, height + table.caption_height())
        .radius(10.0)
        .hover_group()
        .shadow(2.0, 12.0, t.shadow)
        .child(body)
        .child(
            el().key(format!("table-{i}-outline"))
                .absolute(0.0, 0.0)
                .size(width, height)
                .radius(10.0)
                .border(1.0, palette.outline)
                .inert(),
        )
        .children(captions::view(s, i, t, width, height))
        .children(super::footer_preview::marker(s, t, i))
        .children((!table.show_title).then(|| title(s, i, t, width)))
        .children(
            table
                .pivot
                .is_none()
                .then(|| vec![corner, edge(true), edge(false)])
                .into_iter()
                .flatten(),
        )
}

pub(super) fn alignment(align: Option<HAlign>, value: &Value) -> HAlign {
    align.unwrap_or(match value {
        Value::Num(_) => HAlign::Right,
        Value::Bool(_) | Value::Err(_) => HAlign::Center,
        _ => HAlign::Left,
    })
}

fn selectable(e: El, i: usize, target: Target) -> El {
    e.on_drag(move |s: &mut Canvas, d, tx| s.heading_drag(i, target, d, tx))
        .on_secondary_press(move |s: &mut Canvas, at, tx| s.context_menu(i, target, at, tx))
}
