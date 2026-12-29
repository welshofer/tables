//! Chart gestures use canvas points throughout. Each axis can move its
//! leading edge (-1), trailing edge (1), or stay fixed (0).
use super::{Canvas, Chart, ChartKind, MAX_SIZE, MIN_SIZE, Rename, words::LEAST};
use crate::canvas::images;
use crate::theme::Theme;
use rune::{Cursor, Drag, El, Phase, Tx, el, icon};

/// What someone can drag to resize an object.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::canvas) enum Grips {
    Chart,
    /// The height of a text box follows from its width.
    Words,
    /// These get smaller with it, so that a small image can still be moved.
    Image,
}

/// The edges and corners to drag.
pub(in crate::canvas) fn handles(
    mut card: El,
    t: &Theme,
    i: usize,
    [w, h]: [f32; 2],
    selected: bool,
    grips: Grips,
    locked: bool,
) -> El {
    if locked {
        return card.child(
            icon(&crate::canvas::locks::ICON, 15.0)
                .key(format!("chart-{i}-lock"))
                .label("Locked")
                .color(t.accent)
                .absolute(w - 18.0, 2.0)
                .inert(),
        );
    }
    use Cursor::{ResizeEw, ResizeNesw, ResizeNs, ResizeNwse};
    let (what, reach) = match grips {
        Grips::Image => ("image", (w.min(h) / 4.0).min(11.0)),
        _ => ("chart", 11.0),
    };
    // The entire edge accepts a drag. Leave its ends for the larger corner
    // targets and keep the same keys when a press raises an unselected card.
    for (key, label, [dx, dy], cursor) in [
        ("n", "top", [0, -1], ResizeNs),
        ("s", "bottom", [0, 1], ResizeNs),
        ("w", "left", [-1, 0], ResizeEw),
        ("e", "right", [1, 0], ResizeEw),
        ("nw", "top left", [-1, -1], ResizeNwse),
        ("ne", "top right", [1, -1], ResizeNesw),
        ("sw", "bottom left", [-1, 1], ResizeNesw),
        ("se", "bottom right", [1, 1], ResizeNwse),
    ] {
        let corner = dx != 0 && dy != 0;
        let short = |length: f32| grips == Grips::Image && length < 44.0;
        if grips == Grips::Words && (dy != 0 || !selected)
            || !corner && short(if dx == 0 { w } else { h })
        {
            continue;
        }
        let band = |dir, length: f32| {
            let half = if corner { reach } else { reach.min(6.0) };
            match dir {
                -1 => (-half, 2.0 * half),
                1 => (length - half, 2.0 * half),
                _ => (reach, length - 2.0 * reach),
            }
        };
        let (x, width) = band(dx, w);
        let (y, height) = band(dy, h);
        let mut grip = el()
            .key(format!("chart-{i}-resize-{key}"))
            .label(format!("Resize {what} from {label}"))
            // VoiceOver can’t drag. The Arrange page has fields for the size.
            .a11y_hidden()
            .absolute(x, y)
            .size(width, height)
            .cursor(cursor)
            .center()
            .on_drag(move |s: &mut Canvas, d, tx| s.drag_chart(i, Some([dx, dy]), d, tx));
        if selected {
            grip = grip.child(
                el().size(9.0, 9.0)
                    .radius(2.5)
                    .fill(t.bg)
                    .border(1.5, t.accent)
                    .shadow(1.0, 3.0, t.shadow)
                    .inert(),
            );
        }
        card = card.child(grip);
    }
    card
}

impl Chart {
    /// How small it can be.
    pub(in crate::canvas) fn least(&self) -> [f32; 2] {
        match (self.kind, &self.image) {
            (_, Some(_)) => [images::LEAST; 2],
            (ChartKind::Text, _) => [LEAST; 2],
            _ => MIN_SIZE,
        }
    }
}

impl Canvas {
    pub(in crate::canvas) fn select_chart(&mut self, i: usize, tx: &mut Tx) {
        self.project_mut().mixed.clear();
        self.end_rename(true);
        self.finish(true, tx);
        self.notice = None;
        if self.project().chart != Some(i) {
            self.chart_data = None;
        }
        let p = self.project_mut();
        p.far = None;
        p.selected.clear();
        p.chart = Some(i);
        tx.blur();
        tx.instant();
    }

    pub(in crate::canvas) fn drag_chart(
        &mut self,
        i: usize,
        edges: Option<[i8; 2]>,
        d: &mut Drag,
        tx: &mut Tx,
    ) {
        if edges.is_some() && self.unavailable_mixed(tx) {
            return;
        }
        if edges.is_none()
            && self.mixed_drag(
                Some(crate::canvas::layers::Layer::Chart(
                    self.project().charts[i].id,
                )),
                d,
                tx,
            )
        {
            return;
        }
        if self.project().charts[i].locked {
            if d.phase == Phase::Down {
                self.select_chart(i, tx);
            }
            self.pressing = d.phase != Phase::Up;
            self.refuse_locked(true, tx);
            return;
        }
        if d.phase == Phase::Down {
            self.select_chart(i, tx);
            let p = self.project();
            let [x, y] = p.charts[i].position.get();
            let [w, h] = p.charts[i].size;
            d.data_rect = [x, y, w, h];
            self.drag_origins.push((i, [x, y]));
            return;
        }

        let words = self.project().charts[i].kind == ChartKind::Text;
        let image = self.project().charts[i].image.as_ref();
        let constrained = image.is_some_and(|image| image.constrained || tx.mods().shift);
        let image = image.is_some();
        // Always start from the press rectangle so reversing a clamped drag
        // and cancelling a gesture both restore the original geometry.
        let [x, y, w, h] = d.data_rect;
        let mut at = [x, y];
        let mut size = [w, h];
        let mut redraw = false;
        // As with tables, less than this is a click.
        d.data = d.data.max(d.dx.hypot(d.dy));
        let moved = d.data > crate::canvas::layout::DRAG_THRESHOLD;
        let delta = match moved && !d.cancelled() {
            true => self.project().logical([d.dx, d.dy]),
            false => [0.0; 2],
        };
        if let Some(edges) = edges.filter(|_| constrained) {
            (at, size) = images::pulled(d.data_rect, edges, delta);
        } else if let Some(edges) = edges {
            for axis in 0..2 {
                let before = size[axis];
                let least = match image {
                    true => [w, h].map(|side| side.min(images::LEAST_DRAGGED)),
                    false => self.project().charts[i].least(),
                };
                if edges[axis] == 0 {
                    continue;
                }
                // To the left and up it can grow as far as the edge of the canvas.
                let most = match edges[axis] < 0 {
                    true => MAX_SIZE[axis].min(before + at[axis]),
                    false => MAX_SIZE[axis],
                };
                size[axis] = (before + f32::from(edges[axis]) * delta[axis])
                    .min(most)
                    .max(least[axis]);
                // The other side stays. Without a change, so does this one, to the last digit.
                if edges[axis] < 0 && size[axis] != before {
                    at[axis] = (at[axis] + before - size[axis]).max(0.0);
                }
            }
        } else {
            at = [x + delta[0], y + delta[1]].map(|v| v.max(0.0));
            let others = self.areas(&[], Some(i));
            let free = d.cancelled() || !moved || tx.mods().cmd;
            let (by, changed) = self.line_up([at[0], at[1], w, h], &others, free);
            at = [at[0] + by[0], at[1] + by[1]];
            redraw = changed;
        }
        let click = edges.is_none() && d.phase == Phase::Up && !moved && !d.cancelled();
        let title = d.y < 40.0 && !image;
        let plot = self.project().charts[i].plot.is_some();
        if click && d.clicks == 2 && (words || title || plot) {
            self.drag_origins.clear();
            self.let_go();
            return match (words, title) {
                (true, _) => self.edit_text(tx),
                (_, true) => self.rename(Rename::Chart(i), tx),
                _ => self.edit_plot(tx),
            };
        }
        let chart = &mut self.projects[self.current].charts[i];
        chart.position.set(at);
        let reflow = chart.size != size;
        chart.size = size;
        chart.fit();
        if d.phase == Phase::Up {
            if image && moved {
                let step = if edges.is_some() {
                    "Resize Image"
                } else {
                    "Move Image"
                };
                self.history.name = Some(step.into());
            }
            self.drag_origins.clear();
            self.let_go();
            self.changed();
        } else if !reflow && !redraw {
            tx.live_only();
            return;
        }
        tx.instant();
    }
}
