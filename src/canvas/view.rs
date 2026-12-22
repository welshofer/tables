use super::{Canvas, INITIAL_COLS, names};
use crate::edit::Place;
use crate::engine::{Pos, Tint, Value, col_name};
use crate::theme::{Theme, cell_font, font, icons, theme};
use rune::{Align, Cursor, Cx, El, Icon, Spring, Tx, col, el, icon, row, text, text_input};

pub(super) const BAR: f32 = 52.0;
pub(super) const CELL_W: f32 = 110.0;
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
static RESIZE: Icon = Icon::svg(
    "resize-table",
    r#"<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"><path d="M4 12l8-8M9 12l3-3"/></svg>"#,
);

pub(super) fn view(s: &Canvas, cx: &mut Cx<Canvas>) -> El {
    cx.keyboard_focus_only();
    let t = theme(cx.system_dark());
    let (w, h) = cx.window_size();
    // Place the samples before Rune binds the live offsets on the first frame.
    if s.viewport == [0.0; 2] {
        s.arrange([w, h - BAR - FOOT - 2.0]);
    }
    let mut world = el().w_full().h_full().live_offset(&s.pan);
    for &i in &s.order {
        world = world.child(
            table(s, i, &t)
                .absolute(0.0, 0.0)
                .live_offset(&s.tables[i].position),
        );
    }
    let stage = el()
        .key("canvas")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(t.sidebar)
        .clip_soft(0.0)
        .cursor(Cursor::Grab)
        .preserve_focus_on_press(s.editing.is_some())
        .on_layout_tx(|s: &mut Canvas, [_, _, w, h], tx| {
            s.viewport = [w, h];
            tx.live_only();
        })
        .on_drag(|s: &mut Canvas, d, tx| s.drag(None, d, tx))
        .on_wheel(|s: &mut Canvas, ev, tx| {
            let [x, y] = s.pan.get();
            s.pan_to([x + ev.dx, y + ev.dy]);
            tx.live_only();
            true
        })
        .child(
            el().absolute(-PITCH, -PITCH)
                .size(w + PITCH, h + PITCH)
                .pixels_tile(&s.dots, [PITCH; 2])
                .pixels_tint(t.faint.alpha(0.55))
                .live_offset(&s.dot_offset)
                .inert(),
        )
        .child(world);
    let error = s.name_error();
    let help = if let Some(msg) = error {
        msg
    } else if s.renaming.is_some() {
        "Return to rename    ·    Esc to cancel    ·    Formulas will follow the new name"
    } else if s.resizing.is_some() {
        "Occupied and referenced cells stay in the table    ·    Esc to cancel"
    } else if s.editing.is_some() {
        "Return to apply    ·    Esc to cancel    ·    Click or drag cells to insert a reference in a formula"
    } else {
        "Drag a title to move or double-click to rename    ·    Drag a corner to resize    ·    Scroll or drag the canvas to pan"
    };
    col()
        .w_full()
        .h_full()
        .fill(t.bg)
        .child(bar(s, &t, cx.titlebar_inset()))
        .child(el().w_full().h(1.0).fill(t.edge))
        .child(stage)
        .child(el().w_full().h(1.0).fill(t.edge))
        .child(
            row()
                .w_full()
                .h(FOOT)
                .px(16.0)
                .items_center()
                .gap(12.0)
                .child(
                    text(help)
                        .font(font(12.0, 400.0))
                        .color(if error.is_some() { t.danger } else { t.muted })
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate_fade(),
                )
                .child(
                    text("Changes aren’t saved")
                        .font(font(12.0, 500.0))
                        .color(t.muted),
                ),
        )
        .instant_changes()
        .motion(Spring::NONE)
}

fn editor(s: &Canvas, t: &Theme, place: Place) -> El {
    text_input(&s.input, cell_font(false, false))
        .key(place.key())
        .label("Edit cell")
        .single_line()
        .color(t.text)
        .caret(t.accent, t.accent.alpha(0.25))
        .align_y(Align::Center)
        .no_focus_ring()
        .on_edit(|s: &mut Canvas| &mut s.input)
        .on_input_key(Canvas::edit_key)
}

fn bar(s: &Canvas, t: &Theme, lights: f32) -> El {
    let (i, p) = s.active;
    let address = format!("{}{p}", names::qualifier(&s.tables[i].name));
    let field = if s.editing == Some(Place::Bar) {
        editor(s, t, Place::Bar)
    } else {
        let raw = if s.editing.is_some() {
            &s.input.text
        } else {
            s.raw()
        };
        text(raw.to_owned())
            .key("formula")
            .font(cell_font(false, false))
            .color(t.text)
            .align_y(Align::Center)
            .truncate_fade()
            .cursor(Cursor::Text)
            .on_press(|s: &mut Canvas, tx: &mut Tx| s.begin(Place::Bar, None, tx))
    };
    let can_add = s.free_columns() >= INITIAL_COLS;
    let add = row()
        .key("add-table")
        .h(30.0)
        .px(10.0)
        .items_center()
        .gap(5.0)
        .radius(7.0)
        .fill(t.accent)
        .child(icon(&ADD, 15.0).color(t.on_accent))
        .child(text("Add Table").font(font(13.0, 550.0)).color(t.on_accent));
    row()
        .w_full()
        .h(BAR)
        .items_center()
        .pl(lights + 16.0)
        .pr(16.0)
        .gap(14.0)
        .child(text("Canvas").font(font(15.0, 600.0)).color(t.text))
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .h(30.0)
                .items_center()
                .fill(t.field)
                .radius(7.0)
                .child(
                    text(address.clone())
                        .help(address)
                        .font(font(12.0, 550.0))
                        .color(t.muted)
                        .align(Align::Center)
                        .min_w(104.0)
                        .max_w(180.0)
                        .px(8.0)
                        .truncate_fade(),
                )
                .child(el().size(1.0, 16.0).fill(t.edge))
                .child(field.grow(1.0).min_w(0.0).h_full().px(10.0)),
        )
        .child(if can_add {
            add.on_press(Canvas::add_table).cursor(Cursor::Pointer)
        } else {
            add.opacity(0.5)
                .help("The canvas has reached its column limit.")
        })
        .child(
            row()
                .key("reset")
                .preserve_focus_on_press(s.editing.is_some())
                .h(30.0)
                .px(9.0)
                .items_center()
                .gap(6.0)
                .radius(7.0)
                .hover(t.hover)
                .press(t.press)
                .child(icon(&icons::RECOVER, 15.0).color(t.muted))
                .child(text("Reset layout").font(font(13.0, 500.0)).color(t.text))
                .on_press(Canvas::reset_layout),
        )
}

fn title(s: &Canvas, i: usize, t: &Theme, width: f32) -> El {
    let table = &s.tables[i];
    let name = &table.name;
    let base = row()
        .absolute(0.0, 0.0)
        .size(width, TITLE)
        .items_center()
        .px(9.0)
        .gap(7.0)
        .fill(t.bg);
    if s.renaming == Some(i) {
        let color = if s.name_error().is_some() {
            t.danger
        } else {
            t.accent
        };
        return base.child(
            text_input(&s.title, font(15.0, 600.0))
                .key("table-name")
                .label("Table name")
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
                .border(1.5, color)
                .on_edit(|s: &mut Canvas| &mut s.title)
                .on_input_key(Canvas::rename_key)
                .on_focus_change(move |s: &mut Canvas, on, _| {
                    if !on && s.renaming == Some(i) {
                        s.end_rename(true);
                    }
                }),
        );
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
    if table.cols >= 2 {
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

fn table(s: &Canvas, i: usize, t: &Theme) -> El {
    let table = &s.tables[i];
    let [width, height] = table.size();
    let palette = [
        Tint::Blue,
        Tint::Green,
        Tint::Purple,
        Tint::Orange,
        Tint::Teal,
    ];
    let tint = palette[i % palette.len()];
    let color = t.ink(tint);
    let mut body = el()
        .role("grid")
        .label(table.name.clone())
        .size(width, height)
        .fill(t.edge)
        .clip_rounded(10.0)
        .child(title(s, i, t, width));
    let heading = |label: String, on: bool| {
        text(label)
            .font(font(11.0, 500.0))
            .align(Align::Center)
            .align_y(Align::Center)
            .fill(t.header)
            .color(if on { color } else { t.muted })
    };
    let (selected, active) = s.active;
    body = body.child(
        heading(String::new(), false)
            .absolute(0.0, TITLE)
            .size(GUTTER, HEAD),
    );
    for c in 0..table.cols {
        body = body.child(
            heading(col_name(c), selected == i && active.col == c)
                .absolute(GUTTER + c as f32 * CELL_W, TITLE)
                .size(CELL_W, HEAD - 1.0),
        );
    }
    for r in 0..table.rows {
        let y = TITLE + HEAD + r as f32 * CELL_H;
        body = body.child(
            heading((r + 1).to_string(), selected == i && active.row == r)
                .absolute(0.0, y)
                .size(GUTTER - 1.0, CELL_H - 1.0),
        );
        for c in 0..table.cols {
            let p = Pos::new(c, r);
            let chosen = selected == i && p == active;
            let hit = s
                .picking
                .is_some_and(|(target, range, _)| target == i && range.contains(p));
            let value = s.results.value(i, p);
            let bold = table.sheet.style(p).bold;
            let label = if chosen && s.editing == Some(Place::Cell) {
                editor(s, t, Place::Cell)
            } else {
                let shown = if chosen && s.editing.is_some() {
                    s.input.text.clone()
                } else {
                    s.results.display(i, p)
                };
                let ink = if matches!(value, Value::Err(_)) {
                    t.danger
                } else {
                    t.text
                };
                text(shown)
                    .font(cell_font(r == 0 || bold, false))
                    .color(ink)
                    .truncate_fade()
                    .align_y(Align::Center)
                    .align(if matches!(value, Value::Num(_)) || (r == 0 && c > 0) {
                        Align::End
                    } else {
                        Align::Start
                    })
                    .inert()
            };
            let fill = if hit || r == 0 {
                t.fill(tint)
            } else if bold {
                t.header
            } else {
                t.bg
            };
            let cell = el()
                .key(format!("table-{i}-{p}"))
                .absolute(GUTTER + c as f32 * CELL_W, y)
                .size(CELL_W - 1.0, CELL_H - 1.0)
                .fill(fill)
                .cursor(Cursor::Default)
                .on_drag(move |s: &mut Canvas, d, tx| s.cell_drag(i, p, d, tx))
                .child(label.w_full().h_full().px(9.0));
            body = body.child(if chosen {
                cell.border(2.0, color)
            } else {
                cell
            });
        }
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
