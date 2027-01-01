//! Excel work is serialized per window. Only a complete, unmounted project crosses back,
//! including the calculator, so the first edit can use its existing dependency graph.

use super::{Canvas, Project, history::Place, xlsx::Report, xlsx_read, xlsx_read::Workbook};
use crate::theme::{Theme, font};
use crate::ui;
use rune::{El, Key, KeyEvent, LiveRegion, Tx, row, text};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::{Arc, Weak, mpsc};
use uuid::Uuid;

const FAILED: &str = "Excel import was interrupted. Try opening the file again.";
type Work = Box<dyn FnOnce() + Send>;

pub(super) enum Source {
    File(PathBuf),
    Approved(Box<Workbook>),
}

enum Ready {
    Consent(Box<Workbook>),
    Insert(Box<Project>, Report, usize, String),
}

struct Pending {
    name: String,
    canvas: Uuid,
    place: Place,
    since: Option<u64>,
    draft: Option<String>,
    interrupted: bool,
    interest: Arc<()>,
    reply: mpsc::Receiver<Result<Ready, String>>,
    ready: Option<Ready>,
}

#[derive(Default)]
pub(super) struct Reader {
    worker: Option<mpsc::Sender<Work>>,
    pending: Option<Pending>,
}

// Only the dedicated reader installs this token. Dropping its owner invalidates even
// an answer racing with Cancel. A normal synchronous read has no token.
thread_local! {
    static INTEREST: RefCell<Option<Weak<()>>> = const { RefCell::new(None) };
}

pub(super) fn check() -> Result<(), &'static str> {
    if INTEREST.with_borrow(|slot| slot.as_ref().is_some_and(|w| w.strong_count() == 0)) {
        return Err("Opening cancelled.");
    }
    Ok(())
}

impl Source {
    fn load(self, name: &str) -> Result<Ready, &'static str> {
        check()?;
        let (mut book, approved) = match self {
            Self::File(path) => {
                let bytes = Canvas::workbook_bytes(&path, false)?;
                check()?;
                let book = xlsx_read::prepare(&bytes)?;
                if book.missing > 0 {
                    return Ok(Ready::Consent(Box::new(book)));
                }
                (book, false)
            }
            Self::Approved(book) => (*book, true),
        };
        check()?;
        let missing = book.missing;
        let addresses = std::mem::take(&mut book.addresses);
        let (p, report) = xlsx_read::open(book, name, approved)?;
        Ok(Ready::Insert(Box::new(p), report, missing, addresses))
    }
}

impl Reader {
    #[cfg(target_os = "macos")]
    pub(super) fn pending(&self) -> bool {
        self.pending.is_some()
    }

    #[cfg(test)]
    pub(super) fn reading(&self) -> bool {
        self.pending.as_ref().is_some_and(|p| p.ready.is_none())
    }

    #[cfg(test)]
    pub(super) fn pause(&mut self) -> mpsc::Sender<()> {
        let (resume, wait) = mpsc::channel();
        let (signal, begun) = mpsc::channel();
        let caller = std::thread::current().id();
        let timeout = std::time::Duration::from_secs(10);
        self.submit(Box::new(move || {
            assert_ne!(std::thread::current().id(), caller);
            signal.send(()).unwrap();
            let _ = wait.recv_timeout(timeout);
        }))
        .unwrap();
        begun.recv_timeout(timeout).unwrap();
        resume
    }

    fn submit(&mut self, work: Work) -> Result<(), &'static str> {
        if self.worker.is_none() {
            let (send, queue) = mpsc::channel::<Work>();
            std::thread::Builder::new()
                .name("excel-open".into())
                .stack_size(8 << 20)
                .spawn(move || {
                    for task in queue {
                        task();
                    }
                })
                .map_err(|_| FAILED)?;
            self.worker = Some(send);
        }
        if self.worker.as_ref().unwrap().send(work).is_err() {
            self.worker = None;
            return Err(FAILED);
        }
        Ok(())
    }

    pub(super) fn cancel(&mut self) {
        if let (Some(job), Some(worker)) = (self.pending.take(), &self.worker) {
            drop(job.interest);
            // Releasing a large, already calculated workbook can itself take a frame.
            let _ = worker.send(Box::new(move || drop((job.ready, job.reply))));
        }
    }

    pub(super) fn interrupt(&mut self) {
        if let Some(job) = &mut self.pending {
            job.interrupted = true;
        }
    }

    pub(super) fn status(&self, t: &Theme, error: Option<&str>) -> Option<El> {
        let job = self.pending.as_ref()?;
        let ready = job.ready.is_some();
        let (message, color) = match (error, ready) {
            (Some(why), _) => (why.to_owned(), t.danger),
            (_, true) => (format!("Ready: {}", job.name), t.text),
            (_, false) => (format!("Opening “{}”…", job.name), t.text),
        };
        let button = |key, title: &'static str, primary| {
            let ink = if primary { t.on_accent } else { t.text };
            ui::button(t, key, title)
                .label(format!("{title} {}", job.name))
                .preserve_focus_on_press(true)
                .tab_always(true)
                .press_on_return()
                .px(10.0)
                .h(24.0)
                .fill(if primary { t.accent } else { t.field })
                .child(text(title).font(font(12.0, 550.0)).color(ink))
        };
        let label = text(&message).font(font(12.0, 500.0)).color(color);
        let label = label.role("status").label(&message).help(message);
        let cancel = button("cancel-excel", "Cancel", false);
        let open = || button("open-excel", "Open", true).on_press(Canvas::take_excel);
        Some(
            row()
                .key("excel-progress")
                .items_center()
                .gap(8.0)
                .child(label.min_w(0.0).grow(1.0).truncate())
                .child(cancel.on_press(Canvas::cancel_excel))
                .children(ready.then(open)),
        )
    }
}

impl Canvas {
    pub(super) fn begin_excel(&mut self, name: String, source: Source, tx: &mut Tx) {
        let error = match &source {
            Source::File(path) => {
                let file = path.file_name().unwrap_or_default().to_string_lossy();
                format!("Couldn’t open {file}.")
            }
            Source::Approved(_) => "Couldn’t calculate a copy.".into(),
        };
        let (send, reply) = mpsc::channel();
        let interest = Arc::new(());
        let weak = Arc::downgrade(&interest);
        let base = name.clone();
        let task = move || {
            INTEREST.set(Some(weak));
            let result = source.load(&base).map_err(|why| format!("{error} {why}"));
            INTEREST.take();
            // The receiver vanishes on cancellation or when the window closes.
            let _ = send.send(result);
        };
        if let Err(why) = self.excel.submit(Box::new(task)) {
            return self.refuse(why, tx);
        }
        self.excel.pending = Some(Pending {
            name,
            canvas: self.project().id,
            place: Place::of(self.project()),
            since: self.history.last(),
            draft: self.editing.map(|_| self.input.text.clone()),
            interrupted: false,
            interest,
            reply,
            ready: None,
        });
        tx.request_poll();
        tx.instant();
    }

    fn can_take_excel(&self) -> bool {
        #[cfg(target_os = "macos")]
        if self.google_in_use() {
            return false;
        }
        self.settled()
            && !self.command_blocked()
            && !self.history.grouped()
            && !self.agents.visible
            && self.duplicates.is_none()
            && self.chart_data.is_none()
            && (!self.is_typing() || self.editing.is_some())
    }

    pub(super) fn poll_excel(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let Some(job) = &self.excel.pending else {
            return false;
        };
        if job.ready.is_some() || self.initial_layout {
            return false;
        }
        let p = self.project();
        let draft = self.editing.map(|_| self.input.text.as_str());
        let changed = job.canvas != p.id
            || job.since != self.history.last()
            || job.place != Place::of(p)
            || job.draft.as_deref() != draft
            || !self.can_take_excel()
            || tx.text_focused() && self.editing.is_none() && !tx.blur;
        let job = self.excel.pending.as_mut().unwrap();
        job.interrupted |= changed;
        // Scripted renders have no event loop to wait for the next wake-up.
        let result = if rune::is_headless() {
            job.reply.recv().ok()
        } else {
            match job.reply.try_recv() {
                Ok(answer) => Some(answer),
                Err(mpsc::TryRecvError::Empty) => {
                    tx.wake_at(clock + 0.016);
                    return false;
                }
                Err(mpsc::TryRecvError::Disconnected) => None,
            }
        };
        match result {
            Some(Ok(ready)) => {
                job.ready = Some(ready);
                if job.interrupted {
                    let message = format!("“{}” is ready. Choose Open in the footer.", job.name);
                    tx.announce(message, LiveRegion::Polite);
                } else {
                    self.take_excel(tx);
                }
            }
            Some(Err(why)) => {
                self.excel.pending = None;
                self.say(why, tx);
            }
            None => {
                self.excel = Reader::default();
                self.refuse(FAILED, tx);
            }
        }
        tx.instant();
        true
    }

    fn take_excel(&mut self, tx: &mut Tx) {
        if !self.can_take_excel() {
            return self.refuse("Finish editing before opening this workbook.", tx);
        }
        let Some(job) = self.excel.pending.take() else {
            return;
        };
        match job.ready {
            Some(Ready::Consent(book)) => self.offer_calculation(&job.name, *book, tx),
            Some(Ready::Insert(p, report, missing, addresses)) => {
                self.insert_excel(*p, report, missing, addresses, tx);
                self.record();
            }
            None => self.excel.pending = Some(job),
        }
    }

    fn cancel_excel(&mut self, tx: &mut Tx) {
        self.excel.cancel();
        self.say("Excel import cancelled.".into(), tx);
        tx.instant();
    }

    pub(super) fn opening_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        self.excel.interrupt();
        if ev.key == Key::Escape
            && self.excel.pending.is_some()
            && self.can_take_excel()
            && !tx.text_focused()
            && self.clip.is_none()
            && self.project().cells_selected()
            && self.number_open.is_none()
        {
            self.cancel_excel(tx);
            return true;
        }
        self.cancel_copy_key(ev, tx)
    }
}
