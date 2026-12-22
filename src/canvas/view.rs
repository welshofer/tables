use super::{COLS, Canvas, NAMES, ROWS};
use crate::edit::Place;
use crate::engine::{Pos, Tint, Value, col_name};
use crate::theme::{Theme, cell_font, font, icons, theme};
use rune::{Align, Cursor, Cx, El, Icon, Spring, Tx, col, el, icon, row, text, text_input};

pub(super) const BAR: f32 = 52.0;
pub(super) const CELL_W: f32 = 110.0;
pub(super) const CELL_H: f32 = 34.0;
const GUTTER: f32 = 34.0;
const TITLE: f32 = 42.0;
const HEAD: f32 = 25.0;
const WIDTH: f32 = GUTTER + CELL_W * COLS as f32;
const HEIGHT: f32 = TITLE + HEAD + CELL_H * ROWS as f32;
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

pub(super) fn view(s: &Canvas, cx: &mut Cx<Canvas>) -> El {
    cx.keyboard_focus_only();
    let t = theme(cx.system_dark());
    let (w, h) = cx.window_size();
    let gap = 48.0;
    let x = ((w - WIDTH * 2.0 - gap) / 2.0).round().max(24.0);
    let y = ((h - BAR - FOOT - HEIGHT) / 2.0).round();
    let mut world = el().w_full().h_full().live_offset(&s.pan);
    for i in [1 - s.front, s.front] {
        world = world.child(
            table(s, i, &t)
                .absolute(x + i as f32 * (WIDTH + gap), y)
                .live_offset(&s.offsets[i]),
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
    let help = if s.editing.is_some() {
        "Return to apply    ·    Esc to cancel    ·    Click or drag cells to insert a reference in a formula"
    } else {
        "Drag a title to move a table    ·    Drag the canvas or scroll to pan    ·    Double-click a cell to edit"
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
                        .color(t.muted)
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
                    text(format!("{}::{p}", NAMES[i]))
                        .font(font(12.0, 550.0))
                        .color(t.muted)
                        .align(Align::Center)
                        .w(104.0),
                )
                .child(el().size(1.0, 16.0).fill(t.edge))
                .child(field.grow(1.0).min_w(0.0).h_full().px(10.0)),
        )
        .child(
            row()
                .key("reset")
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

fn table(s: &Canvas, i: usize, t: &Theme) -> El {
    let name = NAMES[i];
    let tint = [Tint::Blue, Tint::Green][i];
    let color = t.ink(tint);
    let title = row()
        .key(format!("{name}-title"))
        .label(format!("Move {name}"))
        .absolute(0.0, 0.0)
        .size(WIDTH, TITLE)
        .items_center()
        .px(12.0)
        .gap(8.0)
        .fill(t.bg)
        .hover(t.header)
        .cursor(Cursor::Grab)
        .child(icon(&GRIP, 15.0).color(t.faint))
        .child(text(name).font(font(15.0, 600.0)).color(t.text))
        .on_drag(move |s: &mut Canvas, d, tx| s.drag(Some(i), d, tx));
    let mut body = el()
        .role("grid")
        .label(name)
        .size(WIDTH, HEIGHT)
        .fill(t.edge)
        .clip_rounded(10.0)
        .child(title);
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
    for c in 0..COLS {
        body = body.child(
            heading(col_name(c), selected == i && active.col == c)
                .absolute(GUTTER + c as f32 * CELL_W, TITLE)
                .size(CELL_W, HEAD - 1.0),
        );
    }
    for r in 0..ROWS {
        let y = TITLE + HEAD + r as f32 * CELL_H;
        body = body.child(
            heading((r + 1).to_string(), selected == i && active.row == r)
                .absolute(0.0, y)
                .size(GUTTER - 1.0, CELL_H - 1.0),
        );
        for c in 0..COLS {
            let p = Pos::new(c, r);
            let chosen = selected == i && p == active;
            let hit = s
                .picking
                .is_some_and(|(target, range, _)| target == i && range.contains(p));
            let value = s.results.value(i, p);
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
                    .font(cell_font(r == 0 || r == ROWS - 1, false))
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
            } else if r == ROWS - 1 {
                t.header
            } else {
                t.bg
            };
            let cell = el()
                .key(format!("{name}-{p}"))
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
    el().key(name)
        .size(WIDTH, HEIGHT)
        .radius(10.0)
        .shadow(2.0, 12.0, t.shadow)
        .child(body)
}
