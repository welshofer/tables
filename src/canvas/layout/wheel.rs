//! Scrolling, with a wheel, a trackpad or a Magic Mouse, moves the canvas. With Option it zooms
//! about the pointer.

use super::Canvas;
use rune::{GesturePhase, Mods, Tx, WheelEvent};

/// How far one notch of a wheel zooms, as a power of e: by about a fifth.
const NOTCH: f32 = 0.18;
/// How far fingers move, in points, to zoom by a whole power of e.
const STRETCH: f32 = 250.0;

/// How long after the fingers, in seconds, Option can come and still have been meant.
const LATE: f64 = 0.25;

/// Whether scrolling is turned around, so that the canvas follows the fingers.
fn natural() -> bool {
    #[cfg(target_os = "macos")]
    let natural = tables_macos_auth::scrolling::inverted();
    #[cfg(not(target_os = "macos"))]
    let natural = false;
    natural
}

/// What scrolling makes of a zoom: more on the way up, less on the way down. That is how the wheel
/// or the fingers go, and not the canvas, which goes the other way with natural scrolling.
fn zoomed(zoom: f32, ev: &WheelEvent, natural: bool) -> f32 {
    if ev.dy == 0.0 {
        return zoom;
    }
    let by = match ev.ticks {
        // A Mac counts a slow notch as a tenth of one, and a fast one as many.
        Some(notches) if cfg!(target_os = "macos") => NOTCH * notches.abs().clamp(0.5, 1.0),
        Some(notches) => NOTCH * notches.abs(),
        None => ev.dy.abs() / STRETCH,
    };
    let by = if (ev.dy > 0.0) == natural { -by } else { by };
    let (from, to) = (zoom.ln(), zoom.ln() + by);
    // Text is sharpest at 100%. Stop there on the way, and not just before or after it.
    let close = from * to <= 0.0 || to.abs() < by.abs() / 4.0;
    match from != 0.0 && close {
        true => 1.0,
        false => to.exp(),
    }
}

impl Canvas {
    pub(in crate::canvas) fn wheel(&mut self, ev: WheelEvent, tx: &mut Tx) -> bool {
        let zoomed_here = self.project().zoomed_here.get();
        if ev.phase == GesturePhase::Began {
            self.touched = Some((self.project().pan.get(), zoomed_here, tx.clock()));
        }
        if ev.mods == Mods::ALT {
            if let Some((pan, zoomed_there, clock)) = self.touched.take()
                && tx.clock() - clock < LATE
                && !self.dragging()
            {
                let p = self.project_mut();
                p.pan_to(pan);
                p.zoomed_here.set(zoomed_there);
            }
            let zoom = self.project().zoom;
            self.zoom_at(zoomed(zoom, &ev, natural()), [ev.x, ev.y], tx);
            let p = self.project();
            if p.zoom == zoom && !p.redraw_on_pan() {
                tx.live_only();
            }
            return true;
        }
        if self.wording.is_some()
            && ev.dy.abs() >= ev.dx.abs()
            && let Some(i) = self.project().chart
            && self.project().charts[i].shape.is_some()
        {
            let p = self.project();
            let c = &p.charts[i];
            let [x, y] = c.position.get();
            let [px, py] = p.pan.get();
            if ev.x >= (x + px) * p.zoom
                && ev.x <= (x + px + c.size[0]) * p.zoom
                && ev.y >= (y + py) * p.zoom
                && ev.y <= (y + py + c.size[1]) * p.zoom
            {
                return false;
            }
        }
        let dot = self.dot();
        let p = self.project_mut();
        let [x, y] = p.pan.get();
        let [dx, dy] = p.logical([ev.dx, ev.dy]);
        p.pan_to([x + dx, y + dy]);
        let (pan, zoom, redraw) = (p.pan.get(), p.zoom, p.redraw_on_pan());
        if let Some(m) = &mut self.moving {
            m.scrolled(pan, zoom);
        }
        // The footer marker can scroll into view during a drag.
        let redraw = redraw
            || self.noting.is_some()
            || self.resizing.is_some()
                && self.put_away.2.as_ref().is_some_and(|table| table.footer);
        let (p, anchor) = (self.project(), self.anchor.as_ref());
        if zoomed_here && anchor.is_some_and(|anchor| anchor.hardly_moved(p)) {
            p.zoomed_here.set(true);
        }
        tx.request_poll();
        if let Some(([x, y], [left, top])) = dot.zip(self.dot())
            && let Some(pull) = &mut self.pull
        {
            // Other cells are under the pointer now.
            pull.go([x - left, y - top], zoom);
        } else if !redraw && self.moving.is_none() && self.carrying.is_none() {
            tx.live_only();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn up_is_in_whichever_way_the_canvas_would_go() {
        for (natural, up) in [(false, 1.0), (true, -1.0)] {
            for ev in [
                WheelEvent::new(0.0, 40.0 * up).precise(true),
                WheelEvent::new(0.0, 4.0 * up).ticks(Some(up)),
            ] {
                assert!(zoomed(0.4, &ev, natural) > 0.4);
                assert!(zoomed(0.4, &ev, !natural) < 0.4);
            }
        }
        // To the side is neither.
        let ev = WheelEvent::new(30.0, 0.0).ticks(Some(0.0));
        assert_eq!(zoomed(0.4, &ev, true), 0.4);
    }

    #[test]
    fn it_stops_at_100_percent_but_never_sticks_there() {
        let turn = |zoom: f32, ticks: f32| {
            let ev = WheelEvent::new(0.0, 14.0 * ticks).ticks(Some(ticks));
            zoomed(zoom, &ev, false)
        };
        for start in [0.31, 0.87, 0.999, 1.0, 1.001, 1.052, 3.7] {
            for way in [1.0, -1.0] {
                let (mut zoom, mut seen) = (start, 0);
                for _ in 0..20 {
                    let next = turn(zoom, way);
                    assert!((next - zoom) * way > 0.0, "{start} {zoom} {next}");
                    // There is no notch that hardly does anything next to it.
                    assert!(zoom == start || next == 1.0 || (next - 1.0).abs() > 0.03);
                    seen += u32::from(next == 1.0);
                    zoom = next;
                }
                let passes = (start - 1.0) * way < 0.0;
                assert_eq!(seen, u32::from(passes), "{start} {way}");
            }
        }
        // As far up as down leads back.
        let up = (0..9).fold(1.0, |zoom, _| turn(zoom, 1.0));
        assert_eq!((0..9).fold(up, |zoom, _| turn(zoom, -1.0)), 1.0);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_notch_does_enough_when_slow_and_not_too_much_when_fast() {
        for (ticks, zoom) in [(0.1, 1.09), (0.8, 1.15), (1.0, 1.2), (23.0, 1.2)] {
            let ev = WheelEvent::new(0.0, 14.0 * ticks).ticks(Some(ticks));
            let next = zoomed(1.0, &ev, false);
            assert!((next - zoom).abs() < 0.01, "{ticks} {next}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn nothing_coasts_once_option_was_held() {
        const BEGAN: u32 = 1;
        const MOVED: u32 = 2;
        const ENDED: u32 = 4;
        const RESTS: u32 = 128;
        // With Option or without, the phase of the fingers, and that of coasting. They come every
        // 10 ms, after a second without any.
        let clock = std::cell::Cell::new(100.0);
        let got = |events: &[(bool, u32, u32)]| {
            clock.set(clock.get() + 1.0);
            let got = events.iter().map(|&(option, phase, coasting)| {
                clock.set(clock.get() + 0.01);
                tables_macos_auth::scrolling::passes(option, phase, coasting, clock.get())
            });
            got.collect::<Vec<_>>()
        };
        let hand = [(true, BEGAN, 0), (true, MOVED, 0), (false, ENDED, 0)];
        assert_eq!(got(&hand), [true; 3]);
        assert_eq!(got(&[(false, 0, BEGAN), (true, 0, MOVED)]), [false; 2]);
        // Fingers can land before macOS ends the coasting. Only without Option it still counts.
        let end = 3;
        let next = [(true, RESTS, 0), (true, 0, end), (true, BEGAN, 0)];
        assert_eq!(got(&next), [true, false, true]);
        let next = [(false, RESTS, 0), (false, 0, end), (false, BEGAN, 0)];
        assert_eq!(got(&next), [true; 3]);
        // Without Option it coasts, until someone presses it.
        assert_eq!(got(&[(false, MOVED, 0), (false, ENDED, 0)]), [true; 2]);
        let coasting = [(false, 0, BEGAN), (true, 0, MOVED), (false, 0, MOVED)];
        assert_eq!(got(&coasting), [true, false, false]);
        // A wheel has no phases, and a Magic Mouse doesn't tell that a finger rests on it.
        assert_eq!(got(&[(true, 0, 0)]), [true]);
        assert_eq!(got(&[(false, 0, 0)]), [true]);
        assert_eq!(got(&[(false, BEGAN, 0), (false, 0, BEGAN)]), [true; 2]);
        // The fingers go on for a moment after Option is let go. Only then they pan.
        for moved in [MOVED, 0] {
            let mut stroke = vec![(false, moved, 0); 40];
            stroke[0] = (true, BEGAN, 0);
            let got = got(&stroke);
            let late = got.iter().filter(|&&got| !got).count();
            assert!(got[0] && (15..30).contains(&late), "{late}");
            assert!(got[late + 1..].iter().all(|&got| got));
        }
        // Other fingers pan at once, and how a stroke ends always matters.
        let next = [(true, MOVED, 0), (false, ENDED, 0), (false, BEGAN, 0)];
        assert_eq!(got(&next), [true; 3]);
        assert_eq!(got(&[(false, MOVED, 0)]), [true]);
    }
}
