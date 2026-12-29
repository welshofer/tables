//! One writer at a time. Closing joins it before saving any newer edits.

use super::{Autosave, Workspace, replace};
use crate::canvas::images::Unwritten;
use std::{
    collections::HashSet,
    io,
    thread::{self, JoinHandle},
};
use uuid::Uuid;

#[cfg(test)]
pub(super) type Gate = (
    std::sync::mpsc::Sender<thread::ThreadId>,
    std::sync::mpsc::Receiver<()>,
);

pub(super) struct Job {
    revision: u64,
    pending: HashSet<Uuid>,
    handle: JoinHandle<io::Result<Unwritten>>,
}

impl Job {
    pub(super) fn revision(&self) -> u64 {
        self.revision
    }

    pub(super) fn start(
        workspace: Workspace,
        store: &mut Autosave,
        pending: HashSet<Uuid>,
    ) -> io::Result<Self> {
        let path = store.path.clone();
        let version = store.migrating_from;
        let force = store.force;
        let images = store.images.clone();
        #[cfg(test)]
        let gate = store.gate.take();
        #[cfg(test)]
        let held = gate.is_some();
        let handle = thread::Builder::new()
            .name("canvas-save".into())
            .spawn(move || {
                #[cfg(test)]
                if let Some((began, go)) = gate {
                    began
                        .send(thread::current().id())
                        .map_err(io::Error::other)?;
                    go.recv().map_err(io::Error::other)?;
                }
                // The library comes last, so that the images it mentions are there. It is saved
                // even without one of them.
                let unwritten = images.write(&workspace.images());
                replace(&path, workspace, version, force).map(|()| unwritten)
            })?;
        // A test that doesn't hold the save back finds the file written, however busy the machine is.
        #[cfg(test)]
        while !held && !handle.is_finished() {
            thread::yield_now();
        }
        Ok(Self {
            revision: store.revision,
            pending,
            handle,
        })
    }

    pub(super) fn finished(&self) -> bool {
        self.handle.is_finished()
    }

    pub(super) fn join(self) -> (u64, HashSet<Uuid>, io::Result<Unwritten>) {
        let result = self.handle.join().unwrap_or_else(|_| {
            Err(io::Error::other(
                "Saving was interrupted. Your changes are still here.",
            ))
        });
        (self.revision, self.pending, result)
    }
}

impl Drop for Autosave {
    fn drop(&mut self) {
        if let Some(job) = self.job.take() {
            let _ = job.join();
        }
    }
}
