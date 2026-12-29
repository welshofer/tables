//! Reads the images that someone adds beside everything else that goes on, a few at a time. What
//! was added together arrives together, and Undo takes it back together.

use super::files::{Files, reason};
use super::{DAMAGED, Image, MAX_BYTES, TOO_LARGE, fitted, measure, store};
use crate::canvas::history::Place;
use crate::canvas::{Canvas, count};
use rune::{Image as Picture, LiveRegion, Tx, Waker};
use std::borrow::Cow;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use uuid::Uuid;

/// So many are read at the same time, and in memory.
pub(in crate::canvas) const FEW: usize = 3;
/// Images with more pixels take hundreds of megabytes to decode, so they take turns.
const LARGE: u64 = 40_000_000;
static TURN: Mutex<()> = Mutex::new(());
/// After so many seconds it says that it is still at it.
const SOON: f64 = 0.5;
/// How long a picture of the canvas waits for its images.
const PATIENCE: Duration = Duration::from_secs(60 * 60);
const UNREADABLE: &str = "Check that it is still there and that you may open it.";

pub(super) enum Source {
    File(PathBuf),
    Copied(Arc<[u8]>),
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Goal {
    /// New ones around this point of the canvas.
    Add([f32; 2]),
    Paste([f32; 2]),
    /// One in the place of this image.
    Replace(Uuid),
}

/// Which canvas images are for, how large they are there at most, and what they do there.
#[derive(Clone, Copy)]
pub(super) struct Plan {
    pub(super) project: Uuid,
    pub(super) room: [f32; 2],
    pub(super) goal: Goal,
}

/// An image that can be shown and is stored.
pub(super) struct Taken {
    pub(super) image: Image,
    /// Decoded for the size it has first, unless there are too many to have them all in memory.
    pub(super) picture: Option<(u32, Picture)>,
}

type Found = Result<Taken, Cow<'static, str>>;

/// Images on their way to a canvas.
pub(in crate::canvas) struct Arrival {
    plan: Plan,
    /// What was selected when they were added. If something else is by now, it stays selected.
    place: Place,
    /// The last step before them.
    since: Option<u64>,
    /// Whether that step is tables that were dropped together with them.
    beside: bool,
    begun: f64,
    told: bool,
    names: Vec<String>,
    found: Vec<Option<Found>>,
    coming: Receiver<(usize, Found)>,
    stop: Arc<AtomicBool>,
}

/// What the threads that read them share.
struct Work {
    sources: Vec<(String, Source)>,
    next: AtomicUsize,
    decoded: AtomicUsize,
    stop: Arc<AtomicBool>,
    files: Files,
    plan: Plan,
    /// Pixels of the display for each point of the canvas.
    sharpness: f32,
    wake: Waker,
    #[cfg(test)]
    gate: Option<store::Gate>,
}

fn read(path: &Path) -> Result<Vec<u8>, &'static str> {
    let file = fs::metadata(path).map_err(|_| UNREADABLE)?;
    if !file.is_file() {
        return Err(UNREADABLE);
    }
    if file.len() > MAX_BYTES as u64 {
        return Err(TOO_LARGE);
    }
    fs::read(path).map_err(|_| UNREADABLE)
}

impl Work {
    fn run(&self, send: &Sender<(usize, Found)>) {
        while !self.stop.load(Ordering::Relaxed) {
            let i = self.next.fetch_add(1, Ordering::Relaxed);
            let Some((name, source)) = self.sources.get(i) else {
                break;
            };
            #[cfg(test)]
            if let Some(gate) = &self.gate {
                gate.pass();
            }
            let found = catch_unwind(AssertUnwindSafe(|| self.take(name, source)));
            let _ = send.send((i, found.unwrap_or(Err(DAMAGED.into()))));
            (self.wake)();
        }
    }

    fn take(&self, name: &str, source: &Source) -> Found {
        let bytes: Arc<[u8]> = match source {
            Source::File(path) => read(path)?.into(),
            Source::Copied(bytes) => bytes.clone(),
        };
        let size = measure(&bytes)?;
        let [w, h] = fitted(size, self.plan.room, self.plan.goal);
        let level = store::level(w.max(h) * self.sharpness, size);
        let large = u64::from(size[0]) * u64::from(size[1]) > LARGE;
        let turn = large.then(|| TURN.lock().unwrap_or_else(|held| held.into_inner()));
        let picture = store::decode(bytes.clone(), level).ok_or(DAMAGED)?;
        drop(turn);
        // Only what can be shown is stored, and only what is stored comes onto a canvas.
        let hash = self.files.store(bytes).map_err(|error| reason(&error))?;
        let decoded = picture.decoded_bytes();
        let before = self.decoded.fetch_add(decoded, Ordering::Relaxed);
        Ok(Taken {
            image: Image {
                hash,
                size,
                name: name.into(),
                ..Default::default()
            },
            picture: (before + decoded <= store::SPARE).then_some((level, picture)),
        })
    }
}

impl Drop for Arrival {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Arrival {
    fn complete(&self) -> bool {
        self.found.iter().all(Option::is_some)
    }

    fn ready(&self) -> usize {
        self.found.iter().flatten().count()
    }

    /// Takes what is there, or comes until then.
    fn collect(&mut self, until: Instant) {
        while !self.complete() {
            let left = until.saturating_duration_since(Instant::now());
            match self.coming.recv_timeout(left) {
                Ok((i, found)) => self.found[i] = Some(found),
                Err(RecvTimeoutError::Timeout) => return,
                // Nobody reads the rest.
                Err(RecvTimeoutError::Disconnected) => {
                    let rest = self.found.iter_mut().filter(|found| found.is_none());
                    rest.for_each(|found| *found = Some(Err(UNREADABLE.into())));
                }
            }
        }
    }

    /// What Undo calls them, before and after they are there.
    fn step(&self, images: usize) -> String {
        match self.plan.goal {
            Goal::Replace(_) => "Replace Image".into(),
            Goal::Paste(_) => "Paste".into(),
            Goal::Add(_) if self.beside => "Add Files".into(),
            Goal::Add(_) if images == 1 => "Add Image".into(),
            Goal::Add(_) => format!("Add {}", count(images, "Image")),
        }
    }
}

impl Canvas {
    /// Starts to read these images for a canvas. With `beside`, the last step added tables that
    /// were dropped together with them.
    pub(super) fn begin_images(
        &mut self,
        sources: Vec<(String, Source)>,
        plan: Plan,
        beside: bool,
        tx: &mut Tx,
    ) {
        self.end_rename(true);
        self.finish(true, tx);
        self.chart_data = None;
        self.notice = None;
        self.record();
        if matches!(plan.goal, Goal::Replace(_)) {
            // The latest choice counts.
            self.arriving.retain(|other| other.plan.goal != plan.goal);
        } else {
            tx.blur();
        }
        let (send, coming) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let names: Vec<_> = sources.iter().map(|(name, _)| name.clone()).collect();
        let found = sources.iter().map(|_| None).collect();
        let threads = sources.len().min(FEW);
        let work = Arc::new(Work {
            sources,
            next: AtomicUsize::new(0),
            decoded: AtomicUsize::new(0),
            stop: stop.clone(),
            files: self.images.files.clone(),
            plan,
            sharpness: self.images.pixels(self.project().zoom),
            wake: self.images.waker(),
            #[cfg(test)]
            gate: self.images.gate.borrow().clone(),
        });
        for _ in 0..threads {
            let (work, send) = (work.clone(), send.clone());
            let thread = thread::Builder::new().name("canvas-images".into());
            // Without any, nobody sends and they count as unreadable.
            let _ = thread.spawn(move || work.run(&send));
        }
        self.arriving.push(Arrival {
            plan,
            place: Place::of(self.project()),
            since: self.history.last(),
            beside,
            begun: tx.clock(),
            told: false,
            names,
            found,
            coming,
            stop,
        });
        if self.images.patient.get() {
            self.await_images(PATIENCE, tx);
        }
        tx.instant();
    }

    /// Shows images whose files are all read by now. Returns whether something changed.
    pub(in crate::canvas) fn receive_images(&mut self, tx: &mut Tx) -> bool {
        let mut news = false;
        for arrival in &mut self.arriving {
            let before = arrival.ready();
            arrival.collect(Instant::now());
            news |= arrival.ready() > before;
            if !arrival.told && tx.clock() >= arrival.begun + SOON {
                arrival.told = true;
                news = true;
                let what = count(arrival.names.len(), "image");
                tx.announce(format!("Adding {what}…"), LiveRegion::Polite);
            } else if !arrival.told {
                tx.wake_at(arrival.begun + SOON);
            }
        }
        if !self.arriving.iter().any(Arrival::complete) {
            return news;
        }
        // A whole gesture is one step, and so is a script.
        if !self.settled()
            || self.pressing
            || self.panning
            || self.pull.is_some()
            || self.history.grouped()
        {
            tx.wake_at(tx.clock() + 0.1);
            return news;
        }
        self.put_images(tx);
        true
    }

    /// Waits for images on their way, for so long at most.
    pub(in crate::canvas) fn await_images(&mut self, limit: Duration, tx: &mut Tx) {
        let until = Instant::now() + limit;
        for arrival in &mut self.arriving {
            arrival.collect(until);
        }
        self.put_images(tx);
    }

    fn put_images(&mut self, tx: &mut Tx) {
        while let Some(i) = self.arriving.iter().position(Arrival::complete) {
            let arrival = self.arriving.remove(i);
            self.put_arrival(arrival, tx);
        }
    }

    fn put_arrival(&mut self, mut arrival: Arrival, tx: &mut Tx) {
        let (mut images, mut failed) = (Vec::new(), Vec::new());
        let names = std::mem::take(&mut arrival.names);
        for (name, found) in names.into_iter().zip(arrival.found.drain(..).flatten()) {
            match found {
                Ok(Taken { image, picture }) => {
                    self.images.welcome(image.hash, picture);
                    images.push(image);
                }
                Err(why) => failed.push((name, why)),
            }
        }
        // Whoever does something else by now goes on with that.
        let p = self.project();
        let still = p.id == arrival.plan.project
            && Place::of(p) == arrival.place
            && !(self.is_typing() || self.busy() || self.chart_data.is_some())
            && (!tx.text_focused() || tx.blur);
        let added = images.len();
        if added > 0 {
            // What they did is a step of its own.
            self.record();
            if let Err(why) = self.put_on_canvas(arrival.plan, images, still, tx) {
                return self.refuse(why, tx);
            }
            self.record_images(&arrival, added);
        }
        if !failed.is_empty() {
            self.tell_failed(&failed, tx);
        } else if arrival.told || !still {
            self.say(self.arrived(&arrival, added), tx);
        }
        tx.instant();
    }

    /// Puts images where they belong, unless that is gone by now.
    fn put_on_canvas(
        &mut self,
        plan: Plan,
        mut images: Vec<Image>,
        select: bool,
        tx: &mut Tx,
    ) -> Result<(), &'static str> {
        let project = self.projects.iter_mut().find(|p| p.id == plan.project);
        let p = project.ok_or("The canvas was deleted, so the images weren’t added.")?;
        match plan.goal {
            Goal::Add(middle) | Goal::Paste(middle) => {
                let layers = p.place_images(images, plan, middle);
                if select {
                    p.select_objects(layers);
                    tx.blur();
                }
            }
            Goal::Replace(chart) => {
                if !p.swap_image(chart, images.remove(0), plan.goal) {
                    return Err("This image changed. Choose Replace again.");
                }
            }
        }
        Ok(())
    }

    /// Makes one step of them, and of the tables that were dropped with them.
    fn record_images(&mut self, arrival: &Arrival, added: usize) {
        self.history.name = Some(arrival.step(added));
        self.changed();
        let before = self.history.last();
        self.record();
        if arrival.beside && before == arrival.since && self.history.last() != before {
            self.history.join();
        }
    }

    fn arrived(&self, arrival: &Arrival, added: usize) -> String {
        let what = match arrival.plan.goal {
            Goal::Replace(_) => "Replaced the image".into(),
            _ => format!("Added {}", count(added, "image")),
        };
        let mut others = self.projects.iter().filter(|p| p.id != self.project().id);
        match others.find(|p| p.id == arrival.plan.project) {
            Some(p) => format!("{what} on “{}”.", p.name),
            None => format!("{what}."),
        }
    }

    /// The images that Undo would stop: those on their way, if nothing was done since.
    fn stoppable(&self) -> Option<usize> {
        let last = self.history.last();
        self.arriving.iter().rposition(|a| a.since == last)
    }

    pub(in crate::canvas) fn images_to_stop(&self) -> Option<String> {
        let arrival = &self.arriving[self.stoppable()?];
        Some(format!("Undo {}", arrival.step(arrival.names.len())))
    }

    /// Leaves out images that are on their way, if nothing was done since they were added. Returns
    /// whether that is all there is to undo.
    pub(in crate::canvas) fn stop_images(&mut self, tx: &mut Tx) -> bool {
        let Some(i) = self.stoppable() else {
            return false;
        };
        let arrival = self.arriving.remove(i);
        if !arrival.beside {
            self.say("Stopped adding images.".into(), tx);
            tx.instant();
        }
        !arrival.beside
    }

    /// How far it is, once that takes a while.
    pub(in crate::canvas) fn images_coming(&self) -> Option<String> {
        let told = || self.arriving.iter().filter(|arrival| arrival.told);
        let ready: usize = told().map(Arrival::ready).sum();
        let what = match told().map(|arrival| arrival.names.len()).sum() {
            0 => return None,
            1 => "Adding an image…".into(),
            all => format!("Adding images, {ready} of {all}…"),
        };
        let stop = match self.stoppable() {
            Some(_) => "    ·    ⌘Z to cancel",
            None => "",
        };
        Some(what + stop)
    }
}
