//! Only documented local configuration formats are changed; others get a command to copy.

use super::{Canvas, panel_controls};
use crate::{
    connect::{self, Kind},
    theme::{Theme, font},
};
use rune::{El, Tx, col, row, text};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

const NAME: &str = "tables-canvas";
const ARGS: [&str; 2] = ["--canvas", "mcp"];

struct Assistant {
    kind: Kind,
    state: Result<bool, String>,
    entry: serde_json::Value,
}

pub(super) struct Connections {
    home: PathBuf,
    apps: Vec<PathBuf>,
    exe: String,
    assistants: Vec<Assistant>,
}

impl Connections {
    pub(super) fn new(home: PathBuf, apps: Vec<PathBuf>, exe: String) -> Self {
        let mut s = Self {
            home,
            apps,
            exe,
            assistants: vec![],
        };
        s.look();
        s
    }

    fn look(&mut self) {
        self.assistants = [Kind::Claude, Kind::ChatGpt]
            .into_iter()
            .filter_map(|kind| {
                let bundle = if kind == Kind::Claude {
                    "Claude"
                } else {
                    "Codex"
                };
                let installed = self.apps.iter().any(|dir| {
                    fs::read(dir.join(format!("{bundle}.app/Contents/Info.plist")))
                        .is_ok_and(|raw| String::from_utf8_lossy(&raw).contains(kind.bundle_id()))
                }) || kind == Kind::ChatGpt
                    && self.home.join(".codex/config.toml").is_file();
                installed.then(|| {
                    let text = self.path(kind).and_then(|path| connect::read(&path));
                    let entry = text
                        .as_ref()
                        .ok()
                        .and_then(|text| kind.server_entry(text, NAME).ok())
                        .unwrap_or(serde_json::Value::Null);
                    Assistant {
                        kind,
                        entry,
                        state: text
                            .and_then(|text| kind.connected_server(&text, &self.exe, NAME, &ARGS)),
                    }
                })
            })
            .collect();
    }

    fn path(&self, kind: Kind) -> Result<PathBuf, String> {
        let path = kind.settings(&self.home);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_symlink() => path
                .canonicalize()
                .map_err(|_| "Its settings link can’t be opened. Nothing changed.".into()),
            Ok(_) => Ok(path.canonicalize().unwrap_or(path)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && kind == Kind::Claude => Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Err("Open Codex once to create its settings, then reopen Agents….".into())
            }
            Err(_) => Err("Its settings couldn’t be read. Nothing changed.".into()),
        }
    }

    fn set(&mut self, kind: Kind, on: bool) -> Result<(), String> {
        if on {
            connect::check_installed(&self.exe)?;
        }
        let path = self.path(kind)?;
        let old = connect::read(&path)?;
        let entry = kind.server_entry(&old, NAME)?;
        if !on
            && (!kind.connected_server(&old, &self.exe, NAME, &ARGS)?
                || self
                    .assistants
                    .iter()
                    .find(|a| a.kind == kind)
                    .is_none_or(|a| a.entry != entry))
        {
            return Err("That connection changed. Reopen Agents… before disconnecting it.".into());
        }
        let new = kind.edit_server(&old, on.then_some(self.exe.as_str()), NAME, &ARGS)?;
        if new == old {
            return Err("That connection is already set. Reopen Agents….".into());
        }
        if path.exists() {
            let path = path
                .canonicalize()
                .map_err(|_| "Its settings file couldn’t be read.")?;
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let backup = path.with_file_name(format!(
                "{}.tables-backup-{stamp}",
                path.file_name().unwrap().to_string_lossy()
            ));
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(backup)
                .map_err(|_| "Its settings couldn’t be backed up. Nothing changed.")?;
            file.write_all(old.as_bytes())
                .and_then(|_| file.sync_all())
                .map_err(|_| "Its settings couldn’t be backed up. Nothing changed.")?;
        }
        connect::replace(&path, &new)
            .map_err(|_| "Its settings couldn’t be saved. The original stays.".into())
    }

    fn command(&self) -> String {
        format!("'{}' --canvas mcp", self.exe.replace('\'', "'\\''"))
    }
}

fn title(kind: Kind) -> &'static str {
    if kind == Kind::Claude {
        "Claude Desktop"
    } else {
        "Codex"
    }
}

pub(super) fn open(s: &mut Canvas) {
    if s.connections.is_none() {
        let headless = cfg!(test) || rune::is_headless();
        let home = if headless {
            s.agents
                .path()
                .ok()
                .map(|path| path.with_extension("assistant-home"))
        } else {
            std::env::home_dir()
        };
        if let (Some(home), Ok(exe)) = (home, std::env::current_exe()) {
            let mut apps = vec![home.join("Applications")];
            if !headless {
                apps.push("/Applications".into());
            }
            // In a sandbox, the settings of other apps are out of reach.
            if super::persistence::sandboxed() {
                apps.clear();
            }
            s.connections = Some(Connections::new(home, apps, exe.to_string_lossy().into()));
        }
    } else if let Some(c) = &mut s.connections {
        c.look();
    }
}

fn set(s: &mut Canvas, kind: Kind, on: bool, tx: &mut Tx) {
    if !s.agents.visible {
        return;
    }
    if let Some(c) = &mut s.connections {
        let result = c.set(kind, on);
        c.look();
        if let Err(error) = result {
            if let Some(a) = c.assistants.iter_mut().find(|a| a.kind == kind) {
                a.state = Err(error);
            }
        } else {
            s.say(
                format!(
                    "{} {} Tables Canvas. Restart it to use the change.",
                    title(kind),
                    if on {
                        "is connected to"
                    } else {
                        "is disconnected from"
                    }
                ),
                tx,
            );
        }
    }
    tx.instant();
}

pub(super) fn panel(s: &Canvas, t: &Theme) -> Option<El> {
    let c = s.connections.as_ref()?;
    let rows = c.assistants.iter().map(|a| {
        let (kind, on) = (a.kind, a.state == Ok(true));
        col()
            .gap(3.0)
            .child(
                row()
                    .items_center()
                    .child(
                        text(title(kind))
                            .font(font(12.0, 400.0))
                            .color(t.text)
                            .grow(1.0),
                    )
                    .child(
                        panel_controls::button(
                            t,
                            if kind == Kind::Claude {
                                "agents-connect-claude"
                            } else {
                                "agents-connect-codex"
                            },
                            if on { "Disconnect" } else { "Connect" },
                            false,
                        )
                        .label(format!(
                            "{} {}",
                            if on { "Disconnect" } else { "Connect" },
                            title(kind)
                        ))
                        .on_press(move |s: &mut Canvas, tx: &mut Tx| set(s, kind, !on, tx))
                        .disabled(a.state.is_err()),
                    ),
            )
            .children(a.state.as_ref().err().map(|why| {
                text(why.clone())
                    .font(font(12.0, 400.0))
                    .color(t.danger)
                    .max_lines(2)
            }))
    });
    Some(col().gap(6.0)
        .child(text("Connect an Assistant").font(font(13.0, 650.0)).color(t.text))
        .children(rows)
        .child(text(if c.assistants.is_empty() {
            "Copy this command into your assistant’s local MCP setup, then restart the assistant."
        } else {
            "For other assistants, copy this command into their local MCP setup. Restart an assistant after changing its connection."
        })
            .font(font(12.0, 400.0)).color(t.muted).max_lines(2))
        .child(row().child(panel_controls::button(t, "agents-copy-command", "Copy Command", false)
            .on_press(|s: &mut Canvas, tx: &mut Tx| {
                if s.agents.visible && let Some(c) = &s.connections {
                    tx.copy(c.command());
                    s.say("Copied the local MCP command.".into(), tx);
                }
            }))))
}
