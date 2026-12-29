//! Runs a script in a process of its own, which can be ended whatever the script is doing. The app
//! for the App Store needs that, because only private functions end a script from inside.
//!
//! The two talk over pipes. A message is a few texts: how many there are, then each with its length.

use crate::javascript::run_for_result;
use std::io::{self, BufReader, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

const STOPPED: &str = "The script was stopped.";

fn tell(to: &mut impl Write, texts: &[&str]) -> io::Result<()> {
    let mut message = (texts.len() as u32).to_le_bytes().to_vec();
    for text in texts {
        message.extend((text.len() as u32).to_le_bytes());
        message.extend(text.as_bytes());
    }
    to.write_all(&message)?;
    to.flush()
}

fn number(from: &mut impl Read) -> io::Result<usize> {
    let mut bytes = [0; 4];
    from.read_exact(&mut bytes)?;
    Ok(u32::from_le_bytes(bytes) as usize)
}

fn hear(from: &mut impl Read) -> io::Result<Vec<String>> {
    (0..number(from)?)
        .map(|_| {
            let mut text = vec![0; number(from)?];
            from.read_exact(&mut text)?;
            String::from_utf8(text).map_err(|_| ErrorKind::InvalidData.into())
        })
        .collect()
}

/// Everything that the process does: it runs the one script that it is told about.
pub fn serve() {
    let (send, heard) = mpsc::channel();
    std::thread::spawn(move || {
        let mut from = io::stdin().lock();
        while let Ok(texts) = hear(&mut from) {
            if send.send(texts).is_err() {
                return;
            }
        }
        // The app is gone. Nobody would stop an endless loop anymore.
        std::process::exit(0);
    });
    let Ok(Ok([setup, source, wanted])) = heard.recv().map(<[String; 3]>::try_from) else {
        return;
    };
    let mut to = io::stdout().lock();
    let call = |name: &str, json: &str| {
        tell(&mut to, &["call", name, json]).map_err(|_| STOPPED)?;
        match heard.recv().map(<[String; 2]>::try_from) {
            Ok(Ok([word, reply])) if word == "ok" => Ok(reply),
            Ok(Ok([_, why])) => Err(why),
            _ => Err(STOPPED.into()),
        }
    };
    let result = run_for_result(&setup, &source, call, || false, !wanted.is_empty());
    let _ = match result {
        Ok(None) => tell(&mut to, &["done"]),
        Ok(Some(result)) => tell(&mut to, &["done", &result]),
        Err((line, message)) => tell(&mut to, &["failed", &line.to_string(), &message]),
    };
}

/// Where the app has the program that does what [`serve`] says.
pub fn program() -> PathBuf {
    let app = std::env::current_exe().unwrap_or_default();
    let contents = app.ancestors().nth(2).unwrap_or(Path::new("/"));
    contents.join("Helpers/tables-script")
}

/// The same as [`run_for_result`], in that program.
pub fn run<F: FnMut(&str, &str) -> Result<String, String>, G: Fn() -> bool>(
    program: &Path,
    setup: &str,
    source: &str,
    mut call: F,
    stop: G,
    wanted: bool,
) -> Result<Option<String>, (u32, String)> {
    let lost = |e: io::Error| (0, format!("Couldn’t run the script: {e}."));
    let mut process = Command::new(program)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(lost)?;
    let (Some(mut to), Some(from)) = (process.stdin.take(), process.stdout.take()) else {
        return Err(lost(ErrorKind::BrokenPipe.into()));
    };
    let (send, heard) = mpsc::channel();
    std::thread::spawn(move || {
        let mut from = BufReader::new(from);
        while let Ok(texts) = hear(&mut from) {
            if send.send(texts).is_err() {
                return;
            }
        }
    });
    let mut talk = || {
        tell(
            &mut to,
            &[setup, source, if wanted { "result" } else { "" }],
        )
        .map_err(lost)?;
        loop {
            let texts = heard.recv_timeout(Duration::from_millis(20));
            // Before a call, so that a script which goes on after a refusal ends too.
            if stop() {
                let line = match texts.as_deref().unwrap_or_default() {
                    [word, line, _] if word == "failed" => line.parse().unwrap_or(0),
                    _ => 0,
                };
                return Err((line, STOPPED.into()));
            }
            let texts = match texts {
                Ok(texts) => texts,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => {
                    return Err((0, "The script ended unexpectedly.".into()));
                }
            };
            match &texts.iter().map(String::as_str).collect::<Vec<_>>()[..] {
                ["call", name, json] => {
                    let reply = call(name, json);
                    let word = if reply.is_ok() { "ok" } else { "no" };
                    let reply = reply.unwrap_or_else(|why| why);
                    tell(&mut to, &[word, &reply]).map_err(lost)?;
                }
                ["done"] => return Ok(None),
                ["done", result] => return Ok(Some((*result).into())),
                ["failed", line, message] => {
                    return Err((line.parse().unwrap_or(0), (*message).into()));
                }
                _ => return Err(lost(ErrorKind::InvalidData.into())),
            }
        }
    };
    let result = talk();
    let _ = process.kill();
    let _ = process.wait();
    result
}
