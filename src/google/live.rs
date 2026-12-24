//! Opt-in, foreground-only Sheets sync. The manual paths own comparison and verification.

use super::*;

const INTERVAL: f64 = 30.0;
const QUIET: f64 = 2.0;

pub(super) enum Mode {
    Off,
    Consent,
    On { due: f64, dirty: bool },
}

impl Mode {
    pub(super) fn active(&self) -> bool {
        matches!(self, Self::On { .. })
    }
}

impl Link {
    pub fn edited(&mut self, tx: &mut Tx) {
        self.notice = Some("Local changes");
        if self.live.active() {
            let due = tx.clock() + QUIET;
            self.live = Mode::On { due, dirty: true };
            tx.wake_at(due);
        }
    }
}

impl App {
    pub(super) fn offer_live(&mut self, tx: &mut Tx) {
        self.settle(tx);
        if let Some(link) = &mut self.doc_mut().google
            && link.pending.is_none()
        {
            link.live = Mode::Consent;
        }
    }

    fn enable_live(&mut self, tx: &mut Tx) {
        let editing = self.editing.is_some();
        let doc = self.doc_mut();
        let Some(link) = &mut doc.google else { return };
        if !matches!(link.live, Mode::Consent) {
            return;
        }
        if editing || inputs(&doc.sheet) != link.base {
            link.live = Mode::Off;
            link.error = Some("Finish and send your edits before enabling Live Sync.".into());
            return;
        }
        link.error = None;
        link.notice = None;
        link.live = Mode::On {
            due: tx.clock(),
            dirty: false,
        };
        tx.wake_at(tx.clock());
    }

    fn sync_now(&mut self, tx: &mut Tx) {
        if !self
            .doc()
            .google
            .as_ref()
            .is_some_and(|l| l.live.active() && l.pending.is_none())
        {
            return;
        }
        self.settle(tx);
        if let Some(Link {
            live: Mode::On { due, .. },
            ..
        }) = &mut self.doc_mut().google
        {
            *due = tx.clock();
            self.poll_live(tx.clock(), tx);
        }
    }

    pub(super) fn poll_live(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let Some(link) = &self.doc().google else {
            return false;
        };
        let Mode::On { due, dirty } = link.live else {
            return false;
        };
        if self.editing.is_some() || self.is_renaming() || self.google.visible {
            tx.wake_at(clock + 1.0);
            return false;
        }
        if link.pending.is_some() {
            return false;
        }
        if clock < due {
            tx.wake_at(due);
            return false;
        }
        let next = clock + INTERVAL;
        self.doc_mut().google.as_mut().unwrap().live = Mode::On {
            due: next,
            dirty: false,
        };
        tx.wake_at(next);
        if dirty {
            self.review_send(tx);
            self.confirm_send(tx);
            let Some(link) = &mut self.doc_mut().google else {
                return true;
            };
            if link.error.is_some() {
                link.live = Mode::Off;
                return true;
            }
            if link.pending.is_some() {
                return true;
            }
        }
        // A formatting-only change needs no upload, but should not skip a requested read.
        self.refresh_google(tx);
        true
    }
}

pub(super) fn panel(link: &Link, t: &Theme) -> Option<El> {
    let stop = |s: &mut App| {
        if let Some(link) = &mut s.doc_mut().google {
            link.live = Mode::Off;
            if !link.writing {
                link.pending = None;
            }
        }
    };
    match link.live {
        Mode::Off => None,
        Mode::Consent => {
            let message = format!(
                "Keep “{}” in sync while open? Edits and clears, including those by agents, go to Google by cell address. Avoid sorting or moving rows while linked.",
                link.title
            );
            Some(
                col()
                    .w_full()
                    .px(12.0)
                    .py(6.0)
                    .gap(4.0)
                    .fill(t.sidebar)
                    .child(text(message).font(font(12.0, 500.0)).color(t.text).wrap())
                    .child(
                        row()
                            .gap(12.0)
                            .child(
                                button(t, "google-enable", "Enable Live Sync")
                                    .px(10.0)
                                    .fill(t.accent)
                                    .preserve_focus_on_press(true)
                                    .child(
                                        text("Enable Live Sync")
                                            .font(font(12.0, 600.0))
                                            .color(t.on_accent),
                                    )
                                    .on_press(App::enable_live),
                            )
                            .child(
                                button(t, "google-not-now", "Cancel")
                                    .preserve_focus_on_press(true)
                                    .child(text("Cancel").font(font(12.0, 500.0)).color(t.text))
                                    .on_press(stop),
                            ),
                    ),
            )
        }
        Mode::On { dirty, .. } => {
            let status = if link.writing {
                "Sending to Google…"
            } else if link.pending.is_some() {
                "Checking Google Sheets…"
            } else if dirty {
                "Changes waiting to send"
            } else {
                "Live Sync · Google Sheets"
            };
            let status = format!("{status} · {}", link.title);
            Some(
                row()
                    .w_full()
                    .h(36.0)
                    .px(12.0)
                    .items_center()
                    .gap(8.0)
                    .fill(t.sidebar)
                    .child(rune::el().size(7.0, 7.0).radius(3.5).fill(t.accent))
                    .child(
                        text(status.clone())
                            .key("google-live-status")
                            .role("status")
                            .label(status)
                            .min_w(0.0)
                            .truncate()
                            .font(font(12.0, 500.0))
                            .color(t.text)
                            .grow(1.0),
                    )
                    .children(link.pending.is_none().then(|| {
                        button(t, "google-sync-now", "Sync Now")
                            .preserve_focus_on_press(true)
                            .px(8.0)
                            .child(text("Sync Now").font(font(12.0, 600.0)).color(t.text))
                            .on_press(App::sync_now)
                    }))
                    .child(
                        button(t, "google-pause", "Pause Live Sync")
                            .px(8.0)
                            .preserve_focus_on_press(true)
                            .child(text("Pause").font(font(12.0, 600.0)).color(t.text))
                            .on_press(stop),
                    ),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn google_live_requires_consent_and_coalesces_edits_until_paused() {
        let mut rt = crate::build(|| App::with(rune::prefs::Prefs::memory()))
            .headless_runtime((900.0, 600.0), rune::Env::new(false, 2.0));
        let (send, recv) = channel();
        rt.state.google.pending = Some((
            Tab {
                book: "test".into(),
                gid: 0,
            },
            recv,
        ));
        send.send(Ok(Remote {
            formats: BTreeMap::new(),
            title: "Test".into(),
            cells: BTreeMap::new(),
        }))
        .unwrap();
        rt.frame(0.1);
        rt.click("google-live");
        rt.frame(0.1);
        assert!(rt.find("google-enable").is_some());
        rt.click("google-not-now");
        rt.frame(0.1);
        assert!(!rt.state.doc().google.as_ref().unwrap().live.active());
        rt.click("google-live");
        rt.frame(0.1);
        let (worker, pending) = channel();
        rt.update(|app, tx| {
            app.enable_live(tx);
            app.doc_mut().google.as_mut().unwrap().pending = Some(pending);
        });
        let edit =
            |s: &mut App, tx: &mut Tx| s.change(tx, |sheet| sheet.enter(Pos::new(0, 0), "1"));
        rt.update(edit);
        let due = |s: &App| match s.doc().google.as_ref().unwrap().live {
            Mode::On { due, dirty: true } => due,
            _ => panic!("expected queued edit"),
        };
        let first = due(&rt.state);
        rt.frame(0.5);
        rt.update(|s, tx| s.change(tx, |sheet| sheet.enter(Pos::new(0, 0), "2")));
        assert!(due(&rt.state) > first);
        rt.update(|s, tx| assert!(!s.poll_live(first + 10.0, tx), "overlapping job"));
        rt.update(App::sync_now);
        rt.frame(0.1);
        assert!(rt.find("google-sync-now").is_none());
        rt.click("google-pause");
        rt.frame(0.1);
        assert!(worker.send(Err("late".into())).is_err());
        rt.update(|s, tx| assert!(!s.poll_live(first + 60.0, tx)));
        rt.update(App::sync_now);
        assert!(rt.state.doc().google.as_ref().unwrap().pending.is_none());
        rt.click("google-live");
        rt.frame(0.1);
        rt.click("google-enable");
        rt.frame(0.1);
        let link = rt.state.doc().google.as_ref().unwrap();
        assert!(!link.live.active() && link.error.is_some());
    }
}
