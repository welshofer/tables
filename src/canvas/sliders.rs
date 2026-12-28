//! A slider follows its selected cell. Its whole drag is one undo step.

use super::{
    Canvas, history,
    layout::GRID_ZOOM,
    view::{GUTTER, HEAD},
};
use crate::engine::{NumericKind, Pos, Value, value};
use crate::theme::{Theme, font};
use rune::{Align, Drag, El, Phase, Tx, el, text};
use uuid::Uuid;

const WIDTH: f32 = 196.0;
const HEIGHT: f32 = 54.0;

pub(super) struct Held {
    project: Uuid,
    table: Uuid,
    at: Pos,
    anchor: [f32; 2],
    grab: Option<(f32, f32)>,
    before: history::Gesture,
}

impl Canvas {
    fn slide(&mut self, id: Uuid, at: Pos, anchor: [f32; 2], d: &mut Drag, tx: &mut Tx) {
        if d.phase == Phase::Down {
            if self.command_blocked() {
                return;
            }
            self.finish(true, tx);
            let p = self.project();
            let valid = p.tables.iter().position(|t| {
                t.id == id
                    && t.visible(at)
                    && t.sheet
                        .style(at)
                        .control
                        .is_some_and(|c| c.kind() == NumericKind::Slider)
                    && !t.sheet.cell(at).is_some_and(|c| c.is_formula())
            });
            let Some(i) = valid else { return };
            let [min, max, _] = p.tables[i].sheet.style(at).control.unwrap().values();
            let n = p.results.value(i, at).as_num().unwrap_or(min);
            let fraction = if max > min {
                ((n - min) / (max - min)).clamp(0.0, 1.0) as f32
            } else {
                0.0
            };
            let center = 7.0 + (d.w - 14.0).max(1.0) * fraction;
            let grab = ((d.x - center).abs() <= 7.0).then_some((d.x, d.x - center));
            d.data = 0.0;
            let before = self.gesture();
            self.slider_drag = Some(Held {
                project: p.id,
                table: id,
                at,
                anchor,
                grab,
                before,
            });
            self.pressing = true;
        }
        let Some(held) = self.slider_drag.as_ref() else {
            return;
        };
        if held.project != self.project().id || held.table != id || held.at != at {
            if d.phase == Phase::Up {
                let held = self.slider_drag.take().unwrap();
                self.pressing = false;
                self.cancel_gesture(held.before);
                tx.instant();
            }
            return;
        }
        let grab = held.grab;
        if let Some((start, _)) = grab {
            d.data = d.data.max((d.x - start).abs());
        }
        if !d.cancelled() && (grab.is_none() || d.data > 0.5) {
            let p = self.project_mut();
            if let Some(i) = p
                .tables
                .iter()
                .position(|t| t.id == id && at.col < t.cols && at.row < t.rows)
            {
                let t = &mut p.tables[i];
                if let Some(control) = t
                    .sheet
                    .style(at)
                    .control
                    .filter(|c| c.kind() == NumericKind::Slider)
                {
                    let mut cell = t.sheet.cell(at).cloned().unwrap_or_default();
                    let offset = grab.map_or(0.0, |(_, offset)| offset);
                    let n = control.position(f64::from(
                        ((d.x - 7.0 - offset) / (d.w - 14.0).max(1.0)).clamp(0.0, 1.0),
                    ));
                    let input = n.to_string();
                    if !cell.is_formula() && &*cell.input != input {
                        let blank = t.before_entry([at.row]);
                        cell.input = input.into();
                        t.sheet.put(at, cell);
                        t.after_entry(blank, |_| false);
                        p.recalculate();
                    }
                }
            }
        }
        if d.phase == Phase::Up {
            let held = self.slider_drag.take().unwrap();
            self.pressing = false;
            if d.cancelled() {
                self.cancel_gesture(held.before);
            } else {
                let p = self.project_mut();
                if let Some(i) = p.tables.iter().position(|t| t.id == id && t.visible(at)) {
                    p.active = (i, at);
                    p.far = None;
                    p.selected.clear();
                    p.chart = None;
                }
                self.number_open = Some((held.project, id, at));
            }
            tx.blur();
        }
        self.changed();
        tx.instant();
    }
}

pub(super) fn view(s: &Canvas, t: &Theme, [vw, vh]: [f32; 2]) -> Option<El> {
    let p = s.project();
    let held = s.slider_drag.as_ref().filter(|h| h.project == p.id);
    let (i, at) = match held {
        Some(h) => (p.tables.iter().position(|t| t.id == h.table)?, h.at),
        None if p.cells_selected() && p.far.is_none() && !s.is_typing() && p.zoom >= GRID_ZOOM => {
            p.active
        }
        _ => return None,
    };
    let table = &p.tables[i];
    let control = table
        .sheet
        .style(at)
        .control
        .filter(|c| c.kind() == NumericKind::Slider)?;
    let n = match p.results.value(i, at) {
        Value::Num(n) => n,
        Value::Empty => 0.0,
        _ => return None,
    };
    let [min, max, _] = control.values();
    let width = WIDTH.min(vw - 16.0).max(64.0);
    let [px, py] = p.pan.get();
    let [tx, ty] = table.position.get();
    let [dx, dy] = table.pinned([px, py]);
    let x = GUTTER + table.x(at.col) + if at.col == 0 { dx } else { 0.0 };
    let y = table.title_height() + HEAD + table.y(at.row) + if at.row == 0 { dy } else { 0.0 };
    let covered = (table.freeze_col
        && at.col != 0
        && x + table.width(at.col) <= GUTTER + table.width(0) + dx)
        || (table.freeze_row
            && at.row != 0
            && y + table.height(at.row) <= table.title_height() + HEAD + table.height(0) + dy);
    if held.is_none()
        && (covered
            || !table.visible(at)
            || x + tx + px + table.width(at.col) <= 0.0
            || x + tx + px >= vw
            || y + ty + py + table.height(at.row) <= 0.0
            || y + ty + py >= vh)
    {
        return None;
    }
    let anchor = held.map_or_else(
        || {
            let bottom = y + table.height(at.row) + 6.0;
            let y = if bottom + ty + py + HEIGHT <= vh - 8.0 {
                bottom
            } else {
                y - HEIGHT - 6.0
            };
            [
                x.clamp(
                    8.0 - tx - px,
                    (vw - width - 8.0 - tx - px).max(8.0 - tx - px),
                ),
                y.clamp(
                    8.0 - ty - py,
                    (vh - HEIGHT - 8.0 - ty - py).max(8.0 - ty - py),
                ),
            ]
        },
        |h| h.anchor,
    );
    let disabled = table.sheet.cell(at).is_some_and(|c| c.is_formula());
    let id = table.id;
    let fraction = if max > min {
        ((n - min) / (max - min)).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let track = el()
        .key("slider-control")
        .role("slider")
        .label(format!("Slider for {at}, {}", p.results.display(i, at)))
        .focusable(true)
        .absolute(12.0, 6.0)
        .size(width - 24.0, 26.0)
        .disabled(disabled)
        .child(
            el().absolute(0.0, 11.0)
                .size(width - 24.0, 4.0)
                .radius(2.0)
                .fill(t.edge)
                .inert(),
        )
        .child(
            el().absolute(0.0, 11.0)
                .size((width - 24.0) * fraction, 4.0)
                .radius(2.0)
                .fill(t.accent)
                .inert(),
        )
        .child(
            el().absolute((width - 38.0) * fraction, 6.0)
                .size(14.0, 14.0)
                .radius(7.0)
                .fill(t.bg)
                .border(1.5, t.accent)
                .inert(),
        )
        .on_drag(move |s: &mut Canvas, d, tx| s.slide(id, at, anchor, d, tx))
        .on_key(Canvas::number_key)
        .a11y_action("increase", "Increase Value", move |s: &mut Canvas, tx| {
            s.number_step(id, at, 1, tx)
        })
        .a11y_action("decrease", "Decrease Value", move |s: &mut Canvas, tx| {
            s.number_step(id, at, -1, tx)
        });
    let label = |n| value::general(n, 6);
    let panel = el()
        .key("slider-panel")
        .absolute(anchor[0], anchor[1])
        .size(width, HEIGHT)
        .radius(8.0)
        .fill(t.bg)
        .border(1.0, t.edge)
        .shadow(3.0, 10.0, t.shadow)
        .child(track)
        .child(
            text(label(min))
                .absolute(12.0, 35.0)
                .size((width - 24.0) / 2.0, 14.0)
                .font(font(10.0, 400.0))
                .color(t.muted),
        )
        .child(
            text(label(max))
                .absolute(width / 2.0, 35.0)
                .size((width - 24.0) / 2.0, 14.0)
                .align(Align::End)
                .font(font(10.0, 400.0))
                .color(t.muted),
        );
    Some(
        el().absolute(0.0, 0.0)
            .live_offset(&table.position)
            .child(panel),
    )
}
