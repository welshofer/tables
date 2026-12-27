//! Zooming keeps what is under the pointer in its place. The corner often holds the canvas back from
//! there, and no hand is quite still. So the place where zooming began is remembered, and zooming
//! back always leads there.

use super::{DRAG_THRESHOLD, Project};
use crate::canvas::history::Place;
use uuid::Uuid;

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
        // Where it began, nothing depends on the pointer, so it goes on about where that is now.
        if (from - self.zoom) * (to - self.zoom) <= 0.0 {
            self.at = pointer;
        }
        self.pan_at(to)
    }

    /// Whether nothing but zooming happened since. The pointer and the canvas may tremble a little,
    /// and a little more while the corner holds the canvas back, as the way back would be long.
    pub(super) fn holds(&self, p: &Project, pointer: [f32; 2]) -> bool {
        let held = apart(self.pan_at(p.zoom), self.pan) * p.zoom;
        let room = held.clamp(2.0 * DRAG_THRESHOLD, 3.0 * DRAG_THRESHOLD);
        apart(self.pan, p.pan.get()) * p.zoom <= room
            && apart(self.pointer, pointer) <= room
            && apart(self.at, pointer) <= 3.0 * room
            && self.project == p.id
            && self.selection == Place::of(p)
    }
}
