//! Zooming keeps what is under the pointer in its place. The corner often holds the canvas back from
//! there, and no hand is quite still. So the place where zooming began is remembered, and zooming
//! back always leads there.

use super::{DRAG_THRESHOLD, Project};
use crate::canvas::history::Place;
use uuid::Uuid;

/// How much closer to the pointer that point gets with every step, as long as it is zoomed out
/// farther than where it began. A mouse that slides a little takes it along, but aiming is faster.
const SLIDE: f32 = 0.1;

pub(in crate::canvas) struct Anchor {
    project: Uuid,
    selection: Place,
    /// Where it began.
    zoom: f32,
    start: [f32; 2],
    /// The point of the window it zooms about.
    at: [f32; 2],
    /// Where the pointer and the canvas were at the last zoom.
    pub(super) pointer: [f32; 2],
    pub(super) pan: [f32; 2],
}

fn apart([a, b]: [f32; 2], [c, d]: [f32; 2]) -> f32 {
    (a - c).hypot(b - d)
}

impl Anchor {
    pub(super) fn new(p: &Project, at: [f32; 2]) -> Self {
        Self {
            project: p.id,
            selection: Place::of(p),
            zoom: p.zoom,
            start: p.pan.get(),
            at,
            pointer: at,
            pan: p.pan.get(),
        }
    }

    /// Where the canvas belongs at this zoom, unless the corner holds it back.
    fn pan_at(&self, zoom: f32) -> [f32; 2] {
        let delta = zoom.recip() - self.zoom.recip();
        [0, 1].map(|axis| self.start[axis] + self.at[axis] * delta)
    }

    /// Where it goes from one zoom to the next.
    pub(super) fn follow(&mut self, from: f32, to: f32, pointer: [f32; 2]) -> [f32; 2] {
        let share = match (from - self.zoom) * (to - self.zoom) <= 0.0 {
            // Where it began, nothing depends on that point.
            true => 1.0,
            false if to < self.zoom => SLIDE,
            false => 0.0,
        };
        let [x, y] = self.at;
        self.at = [x + (pointer[0] - x) * share, y + (pointer[1] - y) * share];
        self.pan_at(to)
    }

    /// How far the pointer and the canvas may tremble. That is a little more while the corner holds
    /// the canvas back, as the way back would be long.
    fn room(&self, zoom: f32) -> f32 {
        let held = apart(self.pan_at(zoom), self.pan) * zoom;
        held.clamp(2.0 * DRAG_THRESHOLD, 3.0 * DRAG_THRESHOLD)
    }

    /// Whether nothing but zooming happened since.
    pub(super) fn holds(&self, p: &Project, pointer: [f32; 2]) -> bool {
        let room = self.room(p.zoom);
        p.zoomed_here.get()
            && apart(self.pointer, pointer) <= room
            && apart(self.at, pointer) <= 3.0 * room
            && self.project == p.id
            && self.selection == Place::of(p)
    }

    /// Whether the canvas has hardly moved since, as fingers tremble without Option, too.
    pub(super) fn hardly_moved(&self, p: &Project) -> bool {
        apart(self.pan, p.pan.get()) * p.zoom <= self.room(p.zoom)
    }
}
