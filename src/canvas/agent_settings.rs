//! This Mac’s agent access is separate from the canvas library and undo.

use super::Canvas;
use crate::theme::{Theme, font};
use crate::ui;
use rune::{El, Tx, col, row, text};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::{fs, io, path::PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
pub(super) enum Access {
    Off,
    #[serde(rename = "Read Only")]
    Read,
    #[default]
    #[serde(rename = "Read and Change")]
    Change,
}

impl Access {
    pub(super) fn allows(self, tool: &Json) -> bool {
        self == Self::Change
            || self == Self::Read
                && tool["annotations"]["readOnlyHint"] == true
                && tool["name"] != "open_canvas"
    }

    fn title(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Read => "Read Only",
            Self::Change => "Read and Change",
        }
    }
}

#[derive(Clone)]
pub(super) struct Settings {
    pub(super) visible: bool,
    pub(super) path: Option<PathBuf>,
    access: Access,
    error: Option<String>,
    pub(super) changes: Vec<super::agent_changes::Change>,
    pub(super) audit_error: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self::for_runtime(cfg!(test) || rune::is_headless())
    }
}

impl Settings {
    pub(super) fn for_runtime(headless: bool) -> Self {
        Self {
            visible: false,
            path: headless.then(|| {
                std::env::temp_dir().join(format!("tables-agents-{}.json", uuid::Uuid::new_v4()))
            }),
            access: Access::default(),
            error: None,
            changes: vec![],
            audit_error: None,
        }
    }
}

impl Settings {
    pub(super) fn path(&self) -> Result<PathBuf, String> {
        self.path
            .clone()
            .or_else(|| {
                Some(
                    rune::dirs::AppDirs::new(super::persistence::CANVAS_ID)?
                        .data()
                        .join("agents.json"),
                )
            })
            .ok_or_else(|| "Agent settings aren’t available on this Mac.".into())
    }

    fn read(&self) -> Result<(Json, Access), String> {
        let raw = match fs::read(self.path()?) {
            Ok(raw) => raw,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok((json!({}), Access::Change));
            }
            Err(_) => return Err(
                "Agent settings couldn’t be read. Agent access is off until the file can be read."
                    .into(),
            ),
        };
        let value: Json = serde_json::from_slice(&raw)
            .ok()
            .filter(Json::is_object)
            .ok_or(
                "Agent settings couldn’t be read. Agent access is off until the file can be read.",
            )?;
        let access = value
            .get("access")
            .map(|v| serde_json::from_value(v.clone()))
            .transpose()
            .map_err(|_| "Agent settings have an unknown access setting. Agent access is off.")?
            .unwrap_or_default();
        Ok((value, access))
    }

    pub(super) fn access(&self) -> Result<Access, String> {
        self.read().map(|(_, access)| access)
    }

    pub(super) fn check(&self, tool: &Json) -> Result<(), String> {
        let access = self.access()?;
        if access.allows(tool) {
            return Ok(());
        }
        Err(match access {
            Access::Off => "Agents are off on this Mac. Open Agents… to allow access.".into(),
            _ => format!(
                "Agents can only read on this Mac. Open Agents… and choose Read and Change to use “{}”.",
                tool["name"].as_str().unwrap_or("this tool")
            ),
        })
    }

    fn write(&self, access: Access) -> Result<(), String> {
        let (mut value, _) = self.read()?;
        value["access"] = json!(access);
        let path = self.path()?;
        let write = || -> io::Result<()> {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            let next = path.with_extension("next");
            fs::write(&next, serde_json::to_vec_pretty(&value)?)?;
            fs::rename(next, path)
        };
        write().map_err(|_| "Agent access couldn’t be saved. The previous setting stays.".into())
    }
}

impl Canvas {
    pub(super) fn show_agents(&mut self, tx: &mut Tx) {
        super::agent_connections::open(self);
        let access = self.agents.access();
        self.agents.access = access.as_ref().copied().unwrap_or(Access::Off);
        self.agents.error = access.err();
        match self.agents.read_changes() {
            Ok(changes) => {
                self.agents.changes = changes;
                self.agents.audit_error = None;
            }
            Err(error) => self.agents.audit_error = Some(error),
        }
        self.agents.visible = true;
        tx.focus("agents-off", true);
        tx.instant();
    }

    pub(super) fn close_agents(&mut self, tx: &mut Tx) {
        self.agents.visible = false;
        tx.blur();
        tx.instant();
    }

    fn agent_access(&mut self, access: Access, tx: &mut Tx) {
        if !self.agents.visible {
            return;
        }
        self.agents.error = self.agents.write(access).err();
        if self.agents.error.is_none() {
            self.agents.access = access;
            self.say(
                format!("Agent access is {} on this Mac.", access.title()),
                tx,
            );
        }
        tx.instant();
    }
}

pub(super) fn panel(s: &Canvas, t: &Theme, w: f32, h: f32) -> Option<El> {
    if !s.agents.visible {
        return None;
    }
    let choices = [
        (Access::Off, "agents-off"),
        (Access::Read, "agents-read"),
        (Access::Change, "agents-change"),
    ];
    let button = |key: &str, label: &str| {
        ui::button(t, key, label)
            .px(10.0)
            .child(text(label.to_owned()).font(font(12.0, 550.0)).color(t.text))
    };
    let width = 460.0_f32.min(w - 32.0);
    let height = 440.0_f32.min(h - 32.0);
    Some(col().key("agents-dialog").role("dialog").label("Agents")
        .modal_tx(true, Canvas::close_agents)
        .absolute((w - width) / 2.0, (h - height) / 2.0).size(width, height)
        .padding(16.0).gap(12.0).radius(12.0).fill(t.panel).border(1.0, t.edge)
        .child(text("Agents").font(font(16.0, 650.0)).color(t.text))
        .child(text("Choose what local agents may do on this Mac. Changes take effect on their next call and do not change your canvases.")
            .font(font(13.0, 400.0)).color(t.muted).max_lines(3))
        .child(row().gap(8.0).children(choices.map(|(access, key)| {
            let label = if s.agents.access == access { format!("{} (Selected)", access.title()) } else { access.title().into() };
            button(key, &label).disabled(s.agents.error.is_some()).on_press(move |s: &mut Canvas, tx: &mut Tx| s.agent_access(access, tx))
        })))
        .children(s.agents.error.as_ref().or(s.agents.audit_error.as_ref()).map(|error| text(error.clone()).role("alert").color(t.danger).font(font(12.0, 400.0)).max_lines(3)))
        .child(col().key("agents-body").grow(1.0).min_h(0.0).gap(12.0)
            .scroll(rune::ScrollSpec { stick_bottom: false })
            .children(super::agent_connections::panel(s, t))
            .child(super::agent_changes::list(s, t)))
        .child(button("agents-done", "Done").on_press(Canvas::close_agents)))
}
