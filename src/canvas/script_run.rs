//! JavaScript stays off the UI thread. A canceled call never reaches a table.

use super::{Canvas, agent, cli};
use rune::{LiveRegion, Tx};
use serde_json::Value as Json;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, Sender},
};
use std::time::Duration;
use uuid::Uuid;

enum Event {
    Call(String, Json, Sender<Result<String, String>>),
    Finished(Result<Option<String>, (u32, String)>),
}

pub(super) struct Run {
    events: Receiver<Event>,
    cancel: Arc<AtomicBool>,
    canvas: Uuid,
    pub(super) terminal: bool,
    print: Option<(String, usize, Sender<Result<String, String>>)>,
}

impl Run {
    pub(super) fn read(&mut self) -> String {
        let Some((text, at, _)) = &mut self.print else {
            return String::new();
        };
        if *at == text.len() {
            let (_, _, reply) = self.print.take().unwrap();
            let _ = reply.send(Ok("null".into()));
            return String::new();
        }
        let mut end = (*at + 16384).min(text.len());
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let chunk = text[*at..end].to_owned();
        *at = end;
        chunk
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Canvas {
    pub(super) fn run_script(&mut self, tx: &mut Tx) {
        self.run_script_with_args(Vec::new(), tx);
    }

    pub(super) fn run_script_with_args(&mut self, args: Vec<String>, tx: &mut Tx) {
        if self.scripts.running()
            || self.scripts.choice
            || self.script_deleted()
            || self.script_name_error().is_some()
        {
            return;
        }
        self.commit_script_name(tx);
        self.scripts.agent_client = None;
        let name = self
            .scripts
            .editor
            .as_ref()
            .map(|e| e.name.text.clone())
            .unwrap_or_default();
        self.begin_script_step(name);
        let Some(e) = self.scripts.editor.as_mut() else {
            return;
        };
        e.output.clear();
        e.error = None;
        e.message = "Running the script. Press Escape to stop.".into();
        let source = e.source.text.clone();
        let wanted = self.scripts.asked.as_ref().is_some_and(|a| a.result);
        let (send, events) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.scripts.run = Some(Run {
            events,
            cancel: cancel.clone(),
            canvas: self.project().id,
            terminal: false,
            print: None,
        });
        std::thread::spawn(move || {
            let result = tables_macos_auth::javascript::run_for_result(
                &cli::script_setup(&args),
                &source,
                |name, args| {
                    if cancel.load(Ordering::Relaxed) {
                        return Err("The script was stopped.".into());
                    }
                    let args = serde_json::from_str(args)
                        .map_err(|e| format!("Couldn’t read the script’s call: {e}."))?;
                    let (answer, reply) = mpsc::channel();
                    send.send(Event::Call(name.into(), args, answer))
                        .map_err(|_| "The script was stopped.")?;
                    loop {
                        match reply.recv_timeout(Duration::from_millis(20)) {
                            Ok(result) => return result,
                            Err(_) if cancel.load(Ordering::Relaxed) => {
                                return Err("The script was stopped.".into());
                            }
                            Err(mpsc::RecvTimeoutError::Disconnected) => {
                                return Err("The script was stopped.".into());
                            }
                            _ => {}
                        }
                    }
                },
                || cancel.load(Ordering::Relaxed),
                wanted,
            );
            let _ = send.send(Event::Finished(result));
        });
        tx.request_poll();
    }

    pub(super) fn stop_script(&mut self, tx: &mut Tx) {
        if let Some(run) = &self.scripts.run {
            run.cancel.store(true, Ordering::Relaxed);
            tx.request_poll();
        }
    }

    pub(super) fn script_poll(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let Some(run) = &self.scripts.run else {
            return false;
        };
        tx.wake_at(clock + 0.016);
        let Ok(event) = run.events.try_recv() else {
            return false;
        };
        match event {
            Event::Call(name, args, reply) => {
                let result = if run.cancel.load(Ordering::Relaxed)
                    || self.project().id != run.canvas
                {
                    Err("The script was stopped.".into())
                } else if name == "print" {
                    let e = self.scripts.editor.as_mut().unwrap();
                    let text = args["text"].as_str().unwrap_or_default();
                    if run.terminal {
                        let mut end = text.len().min(32768 - e.output.len());
                        while !text.is_char_boundary(end) {
                            end -= 1;
                        }
                        e.output.push_str(&text[..end]);
                        self.scripts.run.as_mut().unwrap().print = Some((text.into(), 0, reply));
                        return true;
                    }
                    if e.output.len() + text.len() > 32768 {
                        Err("The output is full. Print a smaller report.".into())
                    } else {
                        e.output.push_str(text);
                        Ok("null".into())
                    }
                } else {
                    self.scripts.calling = true;
                    // What agents may do is not about AppleScript.
                    let result = match self.scripts.asked {
                        Some(_) => agent::run(self, &name, args, "Script", tx),
                        None => agent::call(self, &name, args, Some("Script"), tx),
                    };
                    self.scripts.calling = false;
                    result.map(|r| r.to_string())
                };
                let _ = reply.send(result);
            }
            Event::Finished(result) => {
                self.scripts.run = None;
                let asked = self.scripts.asked.take();
                let changed = self.script_changed();
                // From AppleScript nobody is here to choose. Then a script does all or nothing.
                self.scripts.choice = asked.is_none() && result.is_err() && changed;
                if !self.scripts.choice {
                    self.end_script_step(asked.is_none() || result.is_ok(), tx);
                }
                if let Some(asked) = asked {
                    let e = self.scripts.editor.as_ref();
                    asked.finish(&result, e.map_or("", |e| &e.output), changed);
                }
                if let Some(e) = self.scripts.editor.as_mut() {
                    match result {
                        Ok(_) => e.output.push_str("Finished.\n"),
                        Err((line, message)) => {
                            let message = message.chars().take(500).collect::<String>();
                            e.output
                                .push_str(&format!("The script stopped: {message}\n"));
                            e.output.push_str(match (self.scripts.choice, changed) {
                                (true, _) => "Choose Keep Changes or Undo Changes.\n",
                                (_, true) => "Its changes were undone.\n",
                                _ => "No changes were made.\n",
                            });
                            e.error = Some((line, message));
                            if line > 0 {
                                let start: usize = e
                                    .source
                                    .text
                                    .split_inclusive('\n')
                                    .take(line as usize - 1)
                                    .map(str::len)
                                    .sum();
                                let end = start
                                    + e.source.text[start..]
                                        .split('\n')
                                        .next()
                                        .unwrap_or("")
                                        .len();
                                e.source.set_selection(start, end);
                                tx.scroll_into_view_in("script-code", "script-error-range");
                            }
                        }
                    }
                    tx.announce(
                        if e.error.is_some() {
                            "The script stopped. Check its output."
                        } else {
                            "The script finished."
                        },
                        LiveRegion::Polite,
                    );
                    e.message = if e.error.is_some() {
                        "The script stopped. Check its output."
                    } else {
                        "The script finished."
                    }
                    .into();
                }
                self.scripts.last = None;
                self.scripts.last = Some(self.scripts.output());
                if self.scripts.agent_run && !self.scripts.choice {
                    self.scripts.agent_run = false;
                    self.scripts.editor = None;
                    tx.blur();
                }
            }
        }
        true
    }
}
