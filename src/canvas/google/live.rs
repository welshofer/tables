//! Keeps a linked canvas up to date by itself and, if wanted, sends its edits. It is off until
//! someone turns it on for a canvas, and it never settles by itself which of two edits to one
//! cell is right.

use super::account::{Credentials, OTHER_ACCOUNT, SERVICE, SETUP};
use super::import::{Import, now_ms};
use super::send::{self, Change, Outgoing, Sent};
use super::{Auto, api};
use crate::canvas::Canvas;
use rune::{AppHandle, MessageButton, MessageDialog, Tx};
use serde_json::Value;
use std::sync::{Mutex, MutexGuard, PoisonError, mpsc};
use std::time::{Duration, Instant};
use uuid::Uuid;

type Result<T> = std::result::Result<T, &'static str>;

/// Often enough to feel live, and far below what Google allows.
const PAUSE: Duration = Duration::from_secs(20);
const LONGEST: Duration = Duration::from_secs(300);

/// Whoever reads and writes a spreadsheet takes turns, so that a slow round never writes over
/// what was sent by hand in the meantime.
pub(super) fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What one round is about.
pub(super) struct Request {
    project: Uuid,
    account_id: String,
    id: String,
    /// The version of the spreadsheet that the canvas last agreed with.
    seen: Option<u64>,
    outgoing: Option<Outgoing>,
}

pub(super) enum Step {
    /// No open canvas wants this any more.
    Stop,
    /// Not now. Someone is typing, dragging or looking at a dialog.
    Wait,
    Go(Request),
}

/// What Google holds, and what was sent there just before.
pub(super) type News = Option<(Import, Option<(Sent, Vec<Change>)>)>;

/// Reads the spreadsheet if it is newer than what the canvas has seen, or sends the edits.
pub(super) fn round(
    request: &Request,
    version: impl FnOnce() -> Result<u64>,
    mut read: impl FnMut() -> Result<Import>,
    write: impl FnOnce(&Value) -> Result<()>,
) -> Result<News> {
    match &request.outgoing {
        Some(out) => {
            let (import, sent) = send::send(out, read, write)?;
            Ok(Some((import, Some((sent, out.changes.clone())))))
        }
        None if request.seen == Some(version()?) => Ok(None),
        None => Ok(Some((read()?, None))),
    }
}

/// The access token of one account, for as long as Google takes it.
type Token = Option<(String, String)>;

/// Sending was turned off, or the canvas is gone, before anything was written.
const STOPPED: &str = "Sending was turned off.";

fn attempt(handle: &AppHandle<Canvas>, token: &mut Token, request: &Request) -> Result<News> {
    // Read every time, so that signing out stops it at once.
    let mut credentials = Credentials::read(SERVICE)?.ok_or(SETUP)?;
    match credentials.account() {
        Some(id) if *id == request.account_id => {}
        known => {
            *token = None;
            return Err(if known.is_some() {
                OTHER_ACCOUNT
            } else {
                api::SIGN_IN
            });
        }
    }
    let known = token.take().filter(|(id, _)| *id == request.account_id);
    let access = match known {
        Some((_, access)) => access,
        None => credentials.access(SERVICE)?,
    };
    *token = Some((request.account_id.clone(), access.clone()));
    round(
        request,
        || api::version(&access, &request.id),
        || api::download(&access, &request.id, request.account_id.clone()),
        |body| {
            let (answer, allowed) = mpsc::channel();
            let project = request.project;
            handle.update(move |s, _| _ = answer.send(s.live_allows(project)));
            match allowed.recv() {
                Ok(true) => api::write(&access, &request.id, body),
                _ => Err(STOPPED),
            }
        },
    )
}

/// Asks the canvas what to do every now and then, does it, and tells the canvas.
fn watch(handle: &AppHandle<Canvas>) {
    let mut token = None;
    loop {
        std::thread::sleep(PAUSE);
        let _turn = turn();
        let (answer, step) = mpsc::channel();
        handle.update(move |s, tx| _ = answer.send(s.live_step(Instant::now(), tx)));
        // Without an answer the app is gone.
        let request = match step.recv() {
            Ok(Step::Go(request)) => request,
            Ok(Step::Wait) => continue,
            Ok(Step::Stop) | Err(_) => return,
        };
        let had = token.is_some();
        let mut result = attempt(handle, &mut token, &request);
        if had && matches!(result, Err(api::SIGN_IN)) {
            // An access token lasts an hour. Nothing was read or written with an old one.
            token = None;
            result = attempt(handle, &mut token, &request);
        }
        let project = request.project;
        handle.update(move |s, tx| s.live_news(project, result, Instant::now(), tx));
    }
}

/// How the last rounds went.
#[derive(Default)]
pub(super) struct Rounds {
    running: bool,
    /// The canvas all this is about.
    open: Option<Uuid>,
    /// When Google was last reached, in milliseconds since 1970.
    pub(super) reached: Option<u64>,
    error: Option<&'static str>,
    /// Edits that stayed here in the last round, as Google calculates those cells.
    left: Option<(Uuid, u64)>,
    /// What arrived while someone was typing.
    news: Option<(Uuid, Result<News>)>,
    /// After an error, not before then.
    again: Option<Instant>,
    waits: u32,
}

impl Canvas {
    fn live(&self) -> Auto {
        let link = self.project().google.as_ref();
        link.map_or(Auto::Off, |link| link.live)
    }

    pub(in crate::canvas) fn live_is(&self, wanted: Auto) -> bool {
        let live = self.live();
        live == wanted || (live == Auto::Paused && wanted == Auto::Both)
    }

    /// Turns automatic sync on or off for this canvas.
    pub(in crate::canvas) fn choose_live(&mut self, live: Auto, tx: &mut Tx) {
        if live == Auto::Both && self.live() == Auto::Paused {
            // It goes on once someone chose.
            return self.google_compare(&[], tx);
        }
        if live == Auto::Both && self.live() != Auto::Both {
            let answer = MessageDialog::new("Send edits to Google Sheets automatically?")
                .detail("Tables will send the edits you make on this canvas within half a minute. Everyone who can open the spreadsheet will see them. If a cell was changed on both sides, sending pauses until you choose a version.")
                .button(MessageButton::new("Send Automatically"))
                .button(MessageButton::cancel("Cancel"))
                .try_show();
            if answer.clicked() != Some(0) {
                return;
            }
        }
        self.set_live(live, tx);
    }

    pub(super) fn set_live(&mut self, live: Auto, tx: &mut Tx) {
        let Some(link) = &mut self.project_mut().google else {
            return;
        };
        (link.live, link.undone) = (live, 0);
        self.changed();
        let said = match live {
            Auto::Off => "Automatic sync is off for this canvas.",
            Auto::Updates => "This canvas now takes changes from Google Sheets by itself.",
            Auto::Both | Auto::Paused => {
                "This canvas now takes changes from Google Sheets and sends its edits by itself."
            }
        };
        self.say(said.into(), tx);
        self.google.rounds.open = None;
        self.live_start();
        tx.instant();
    }

    /// One worker at a time, and only while the open canvas wants it. Asked after every event, as
    /// undo and deleting open other canvases too.
    pub(in crate::canvas) fn live_start(&mut self) {
        let open = Some(self.project().id);
        let rounds = &mut self.google.rounds;
        if rounds.open != open {
            rounds.open = open;
            (rounds.reached, rounds.error) = (None, None);
            (rounds.again, rounds.waits) = (None, 0);
        }
        let wanted = self.live() != Auto::Off && !self.google.rounds.running;
        if let Some(handle) = self.google.handle().filter(|_| wanted) {
            self.google.rounds.running = true;
            std::thread::spawn(move || watch(&handle));
        }
    }

    /// Asked right before writing, since reading took a while.
    pub(super) fn live_allows(&self, project: Uuid) -> bool {
        let canvas = self.projects.iter().find(|p| p.id == project);
        let link = canvas.and_then(|p| p.google.as_ref());
        link.is_some_and(|link| link.live == Auto::Both)
    }

    fn in_use(&self) -> bool {
        self.is_typing() || self.command_blocked() || self.google_in_use()
    }

    /// Whether someone looks at what would be sent or fetched, or it is on its way.
    pub(in crate::canvas) fn google_in_use(&self) -> bool {
        self.google.open || self.google.busy.is_some()
    }

    pub(super) fn live_step(&mut self, now: Instant, tx: &mut Tx) -> Step {
        if let Some((project, news)) = self.google.rounds.news.take() {
            self.live_news(project, news, now, tx);
        }
        let live = self.live();
        if live == Auto::Off {
            self.google.rounds.running = false;
            return Step::Stop;
        }
        let none = |out: Option<Outgoing>| out.is_none_or(|out| out.is_empty());
        if live == Auto::Paused && !self.in_use() && none(self.project().google_outgoing()) {
            // Whoever compared the two sides left nothing that would replace Google's version.
            if let Some(link) = &mut self.project_mut().google {
                (link.live, link.undone) = (Auto::Both, 0);
            }
            self.changed();
        }
        let live = self.live();
        if self.in_use() || self.google.rounds.again.is_some_and(|again| now < again) {
            return Step::Wait;
        }
        let p = self.project();
        let Some(link) = &p.google else {
            return Step::Wait;
        };
        // What Google wouldn't take the last time isn't tried again until something changes.
        let edits =
            |out: &Outgoing| !out.is_empty() && Some((p.id, out.key())) != self.google.rounds.left;
        let request = Request {
            project: p.id,
            account_id: link.account_id.clone(),
            id: link.spreadsheet_id.clone(),
            seen: link.baseline.as_ref().map(|b| b.version),
            outgoing: (live == Auto::Both)
                .then(|| p.google_outgoing())
                .flatten()
                .filter(edits),
        };
        self.google_turning(request.outgoing.as_ref());
        Step::Go(request)
    }

    pub(super) fn live_news(
        &mut self,
        project: Uuid,
        news: Result<News>,
        now: Instant,
        tx: &mut Tx,
    ) {
        let i = self.projects.iter().position(|p| p.id == project);
        let link = |i: usize| self.projects[i].google.as_ref();
        let Some(i) = i.filter(|i| link(*i).is_some_and(|link| link.live != Auto::Off)) else {
            return;
        };
        // Nor in the middle of a drag, whose step would swallow the update.
        if self.history.grouped() || !self.settled() || (i == self.current && self.in_use()) {
            self.google.rounds.news = Some((project, news));
            return;
        }
        let seen = link(i).and_then(|link| link.last_seen_version);
        let news = match news {
            // Someone compared or updated in the meantime, which read something newer.
            Ok(Some((import, _))) if seen > Some(import.file.version) => return,
            Ok(None) => Ok(()),
            Ok(Some((import, sent))) => {
                let tried = match &sent {
                    Some((Sent::Done { .. }, changes)) => changes.clone(),
                    _ => Vec::new(),
                };
                let merged = self.google_merge_quietly(&import, sent, tx);
                let known = |c: &Change| {
                    let mut same = tried.iter().filter(|t| (t.tab, t.at) == (c.tab, c.at));
                    same.any(|t| (&t.to, &t.note) == (&c.to, &c.note))
                };
                let left = self.projects[i].google_outgoing();
                let left = left.filter(|out| out.turns.is_empty());
                let left = left.filter(|out| out.changes.iter().all(known));
                self.google.rounds.left = left.map(|out| (project, out.key()));
                merged
            }
            Err(STOPPED) => return,
            Err(error) => Err(error),
        };
        if i != self.current {
            return;
        }
        let rounds = &mut self.google.rounds;
        let Err(error) = news else {
            (rounds.error, rounds.again, rounds.waits) = (None, None, 0);
            rounds.reached = Some(now_ms());
            tx.instant();
            return;
        };
        rounds.waits += 1;
        rounds.again = Some(now + (PAUSE * 2u32.pow(rounds.waits.min(6))).min(LONGEST));
        let first = rounds.error != Some(error);
        rounds.error = Some(error);
        if first {
            self.say(format!("Automatic sync will try again later. {error}"), tx);
        }
        tx.instant();
    }

    /// A few words for the footer, and more for its help.
    pub(in crate::canvas) fn live_status(&self) -> Option<(&'static str, &'static str)> {
        let rounds = &self.google.rounds;
        Some(match (self.live(), rounds.error) {
            (Auto::Off, _) => return None,
            (_, Some(error)) => ("Not synced", error),
            (Auto::Paused, _) => ("Sync paused", "Compare and choose which version is right"),
            _ if rounds.reached.is_none() => ("Syncing…", "Waiting for Google Sheets"),
            (Auto::Updates, _) => ("Synced", "Changes from Google Sheets arrive by themselves"),
            _ => (
                "Synced",
                "Changes arrive from Google Sheets and go there by themselves",
            ),
        })
    }
}
