//! Reads and decodes images in the background, once each, and no larger than they are drawn.

use super::files::{Digest, Files};
use super::{Format, Image, MAX_PIXELS};
use rune::{Image as Picture, ImageCache, ImageError, ImageLimits, Pixels, Waker};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

/// The longer side of the smallest one it makes, and of the largest one a graphics card takes.
const SMALLEST: u32 = 256;
const LARGEST: u32 = 8192;
/// How much stays decoded for images that aren't in view.
const SPARE: usize = 128 * 1024 * 1024;

struct Held {
    picture: Picture,
    /// The last time the canvas was drawn with it.
    used: u64,
    /// Whether it has been drawn since it was ready.
    told: bool,
}

pub(in crate::canvas) enum Shown {
    /// As sharp as it gets here, or a coarser one until that is ready.
    Here(Pixels),
    Soon,
    Missing,
}

pub(in crate::canvas) struct Store {
    pub(in crate::canvas) files: Files,
    cache: RefCell<Option<ImageCache>>,
    held: RefCell<HashMap<(Digest, u32), Held>>,
    turn: Cell<u64>,
    /// Pixels per point of the display.
    density: Cell<f32>,
    /// How much of the canvas the window shows.
    room: Cell<[f32; 2]>,
    /// Pictures of the canvas can't be drawn again later. They wait for each image.
    pub(in crate::canvas) patient: Cell<bool>,
}

impl Default for Store {
    fn default() -> Self {
        Self {
            files: Files::default(),
            cache: Default::default(),
            held: Default::default(),
            turn: Default::default(),
            density: Cell::new(1.0),
            room: Default::default(),
            patient: Cell::new(cfg!(test) || rune::is_headless()),
        }
    }
}

/// How many pixels the longer side should have to be drawn with this many. Steps of two mean that
/// zooming decodes an image only now and then.
fn level(need: f32, [w, h]: [u32; 2]) -> u32 {
    let most = match w.max(h) {
        0 => LARGEST,
        longer => longer.min(LARGEST),
    };
    let need = need.clamp(1.0, LARGEST as f32).ceil() as u32;
    need.next_power_of_two().max(SMALLEST).min(most)
}

fn limits() -> ImageLimits {
    ImageLimits::new()
        .with_max_source_pixels(MAX_PIXELS)
        .with_max_source_side(u16::MAX.into())
        .with_first_frame_only(true)
}

/// The file itself, or what the Mac makes of a kind that Rune doesn't read.
fn readable(bytes: Arc<[u8]>, most: u32) -> Result<Arc<[u8]>, ImageError> {
    if Format::of(&bytes).is_some_and(Format::native) {
        return Ok(bytes);
    }
    #[cfg(target_os = "macos")]
    if let Some(png) = tables_macos_auth::image::png(&bytes, most as usize) {
        return Ok(png.into());
    }
    let _ = most;
    Err(ImageError("This image can’t be read.".into()))
}

impl Held {
    fn done(&self) -> bool {
        self.picture.is_ready() || self.picture.error().is_some()
    }
}

impl Store {
    pub(in crate::canvas) fn beside(library: &Path) -> Self {
        Self {
            files: Files::beside(library),
            ..Self::default()
        }
    }

    /// Wakes the app whenever an image is ready.
    pub(in crate::canvas) fn wake(&self, waker: Waker) {
        *self.cache.borrow_mut() = Some(ImageCache::new(waker));
    }

    /// Before the canvas is drawn, on a display with so many pixels per point.
    pub(in crate::canvas) fn begin(&self, density: f32, room: [f32; 2]) {
        self.density.set(density);
        self.room.set(room);
        self.turn.set(self.turn.get() + 1);
    }

    /// Draws with every image in place, however long that takes.
    pub(in crate::canvas) fn patiently<T>(&self, draw: impl FnOnce() -> T) -> T {
        let before = self.patient.replace(true);
        let drawn = draw();
        self.patient.set(before);
        drawn
    }

    /// After the canvas was drawn. What it no longer needs makes room. Returns whether an image has
    /// come since.
    pub(in crate::canvas) fn news(&self) -> bool {
        self.tidy();
        let mut held = self.held.borrow_mut();
        let new = held.values_mut().filter(|held| !held.told && held.done());
        new.map(|held| held.told = true).count() > 0
    }

    /// How many pixels the longer side takes on the display when it is this many points long.
    pub(in crate::canvas) fn pixels(&self, points: f32) -> f32 {
        points * self.density.get()
    }

    fn fetch(&self, hash: Digest, level: u32) -> Held {
        let files = self.files.clone();
        let mut cache = self.cache.borrow_mut();
        let cache = cache.get_or_insert_with(|| ImageCache::new(Arc::new(|| {})));
        let read = move |_| {
            let bytes = files.read(hash);
            let bytes = bytes.ok_or_else(|| ImageError("This image is missing.".into()))?;
            readable(bytes, level)
        };
        let size = level as f32;
        Held {
            picture: cache.fetch_keyed_scaled_with_limits(hash.0, size, 1.0, limits(), read),
            used: 0,
            told: false,
        }
    }

    /// The image for a longer side of this many pixels on the display.
    pub(in crate::canvas) fn show(&self, image: &Image, need: f32) -> Shown {
        let level = level(need, image.size);
        let mut held = self.held.borrow_mut();
        let now = held
            .entry((image.hash, level))
            .or_insert_with(|| self.fetch(image.hash, level));
        if self.patient.get() {
            let _ = now.picture.wait();
        }
        now.used = self.turn.get();
        now.told |= now.done();
        if now.picture.error().is_some() {
            return Shown::Missing;
        }
        if now.picture.is_ready() {
            return Shown::Here(now.picture.pixels().clone());
        }
        // Until then a sharper one, or else the next best.
        let others = held.iter_mut();
        let others =
            others.filter(|((hash, _), other)| *hash == image.hash && other.picture.is_ready());
        let best = others.max_by_key(|((_, at), _)| {
            (*at >= level, if *at >= level { u32::MAX - at } else { *at })
        });
        match best {
            Some((_, other)) => {
                other.used = self.turn.get();
                Shown::Here(other.picture.pixels().clone())
            }
            None => Shown::Soon,
        }
    }

    /// Reads an image that was just kept, so that it can be refused if that isn't possible.
    pub(in crate::canvas) fn sound(&self, image: &Image, need: f32) -> bool {
        self.patiently(|| !matches!(self.show(image, need), Shown::Missing))
    }

    /// Keeps the file of an image. If the canvas was missing it, it is back.
    pub(in crate::canvas) fn keep(&self, bytes: Arc<[u8]>) -> Digest {
        let hash = self.files.keep(bytes);
        let mut held = self.held.borrow_mut();
        held.retain(|(other, _), held| *other != hash || held.picture.error().is_none());
        hash
    }

    /// Whether the canvas was drawn without this image, because its file is gone or damaged.
    pub(in crate::canvas) fn missing(&self, hash: Digest) -> bool {
        let held = self.held.borrow();
        let mut tried = held.iter().filter(|((other, _), _)| *other == hash);
        tried.any(|(_, held)| held.picture.error().is_some())
    }

    /// Whether an image is in the window or soon will be: its place there, and its size.
    pub(in crate::canvas) fn near(&self, at: [f32; 2], size: [f32; 2]) -> bool {
        let room = self.room.get();
        (0..2).all(|axis| {
            let margin = room[axis] / 2.0;
            at[axis] < room[axis] + margin && at[axis] + size[axis] > -margin
        })
    }

    fn tidy(&self) {
        let turn = self.turn.get();
        let mut held = self.held.borrow_mut();
        let current = |held: &Held| held.used == turn;
        let shown: Vec<_> = held
            .iter()
            .filter(|(_, held)| current(held) && held.picture.is_ready())
            .map(|((hash, _), _)| *hash)
            .collect();
        // Another size of one that is in view, or one that nobody waits for any more.
        held.retain(|(hash, _), held| {
            current(held) || held.picture.is_ready() && !shown.contains(hash)
        });
        let mut spare: Vec<_> = held
            .iter()
            .filter(|(_, held)| !current(held))
            .map(|(key, held)| (held.used, *key, held.picture.decoded_bytes()))
            .collect();
        spare.sort();
        let mut total: usize = spare.iter().map(|(.., bytes)| bytes).sum();
        for (_, key, bytes) in spare {
            if total <= SPARE {
                break;
            }
            total -= bytes;
            held.remove(&key);
        }
    }

    #[cfg(test)]
    pub(in crate::canvas) fn levels(&self, hash: Digest) -> Vec<u32> {
        let held = self.held.borrow();
        let mut levels: Vec<_> = held
            .keys()
            .filter(|(h, _)| *h == hash)
            .map(|(_, l)| *l)
            .collect();
        levels.sort();
        levels
    }
}
