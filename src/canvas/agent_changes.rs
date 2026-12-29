//! A bounded local record of agent changes, with identities rather than cell contents.

use super::{Canvas, agent_settings::Settings};
use crate::engine::date;
use crate::theme::{Theme, font};
use crate::ui;
use rune::{El, Tx, col, text};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use std::{
    fs, io,
    time::{SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct Change {
    pub(super) time: u64,
    pub(super) client: String,
    pub(super) canvas: Uuid,
    pub(super) table: Option<Uuid>,
    tool: String,
}

impl Change {
    /// Loops in AppleScript change one cell after another. All of that is one entry.
    fn goes_on_from(&self, last: &Self) -> bool {
        self.client == "AppleScript"
            && (&self.client, &self.tool) == (&last.client, &last.tool)
            && (self.canvas, self.table) == (last.canvas, last.table)
            && self.time.saturating_sub(last.time) < 600
    }
}

impl Settings {
    pub(super) fn read_changes(&self) -> Result<Vec<Change>, String> {
        match fs::read(self.path()?.with_extension("changes.json")) {
            Ok(raw) => serde_json::from_slice(&raw)
                .map(|mut changes: Vec<Change>| {
                    changes.truncate(50);
                    changes
                })
                .map_err(|_| {
                    "The agent change list couldn’t be read. It won’t be replaced.".into()
                }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(vec![]),
            Err(_) => Err("The agent change list couldn’t be read. It won’t be replaced.".into()),
        }
    }

    fn remember(&mut self, change: Change) -> Result<(), String> {
        let mut changes = self.read_changes()?;
        changes.retain(|last| !change.goes_on_from(last));
        changes.insert(0, change);
        changes.truncate(50);
        let path = self.path()?.with_extension("changes.json");
        let save = || -> io::Result<()> {
            fs::create_dir_all(path.parent().unwrap())?;
            let next = path.with_extension("next");
            fs::write(&next, serde_json::to_vec_pretty(&changes)?)?;
            fs::rename(next, path)
        };
        save().map_err(|_| "The change was made, but the agent change list couldn’t be saved.")?;
        self.changes = changes;
        Ok(())
    }
}

pub(super) fn target(s: &Canvas, tool: &str, args: &Json) -> (Uuid, Option<Uuid>) {
    let table = args["table"]
        .as_str()
        .and_then(|name| super::agent::find(s, name).ok());
    if let Some((p, i)) = table {
        return (s.projects[p].id, Some(s.projects[p].tables[i].id));
    }
    if let Some(id) = args["id"].as_str().and_then(|id| id.parse::<Uuid>().ok())
        && let Some(p) = s
            .projects
            .iter()
            .find(|p| p.id == id || p.charts.iter().any(|c| c.id == id))
    {
        return (p.id, None);
    }
    let name = if tool == "delete_canvas" {
        args["id"].as_str()
    } else {
        args["canvas"].as_str()
    };
    let p = super::agent::canvas(s, name).unwrap_or(s.current);
    (s.projects[p].id, None)
}

pub(super) fn edited_pivots(s: &Canvas, args: &Json) -> Vec<Uuid> {
    args["calls"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|call| call["tool"] == "format_table")
        .filter_map(|call| call["arguments"]["table"].as_str())
        .filter_map(|name| super::agent::find(s, name).ok())
        .filter_map(|(p, i)| {
            s.projects[p].tables[i]
                .pivot
                .is_some()
                .then_some(s.projects[p].tables[i].id)
        })
        .collect()
}

pub(super) fn changed(
    s: &mut Canvas,
    tool: &str,
    who: &str,
    mut target: (Uuid, Option<Uuid>),
    reply: &Json,
    pivots: &[Uuid],
    tx: &mut Tx,
) {
    let Some(at) = s.history.name_agent(who) else {
        return;
    };
    if let Some(id) = reply["id"].as_str().and_then(|id| id.parse::<Uuid>().ok()) {
        if s.projects.iter().any(|p| p.id == id) {
            target = (id, None);
        } else if let Some(p) = s
            .projects
            .iter()
            .find(|p| p.tables.iter().any(|t| t.id == id))
        {
            target = (p.id, Some(id));
        } else if let Some(p) = s
            .projects
            .iter()
            .find(|p| p.charts.iter().any(|c| c.id == id))
        {
            target.0 = p.id;
        }
    }
    if matches!(tool, "edit" | "run_script") {
        target = s
            .history
            .agent_table(pivots)
            .map(|(p, t)| (p, Some(t)))
            .unwrap_or((at, None));
    }
    let change = Change {
        time: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
        client: who.into(),
        canvas: target.0,
        table: target.1,
        tool: tool.into(),
    };
    s.agents.audit_error = s.agents.remember(change).err();
    if s.agents.audit_error.is_some() {
        s.say(
            format!("{who} made the change, but its agent record couldn’t be saved."),
            tx,
        );
    }
}

fn visit(s: &mut Canvas, canvas: Uuid, table: Option<Uuid>, tx: &mut Tx) {
    let Some(p) = s.projects.iter().position(|p| p.id == canvas) else {
        s.agents.audit_error =
            Some("This canvas is in Recently Deleted or is no longer available.".into());
        tx.instant();
        return;
    };
    let i = table.and_then(|id| s.projects[p].tables.iter().position(|t| t.id == id));
    if table.is_some() && i.is_none() {
        s.agents.audit_error =
            Some("This table was deleted. Its agent record stays in the list.".into());
        tx.instant();
        return;
    }
    if !s.settled() || s.pressing || s.panning || s.pull.is_some() {
        return;
    }
    s.close_agents(tx);
    if p != s.current {
        s.switch_project(p, tx);
    }
    if let Some(i) = i {
        s.jump_table(i, tx);
    }
}

pub(super) fn list(s: &Canvas, t: &Theme) -> El {
    let rows = s.agents.changes.iter().enumerate().map(|(i, change)| {
        let p = s.projects.iter().find(|p| p.id == change.canvas);
        let name = match change.table {
            Some(id) => p
                .and_then(|p| p.tables.iter().find(|t| t.id == id))
                .map(|t| t.name.as_str())
                .unwrap_or("Deleted Table"),
            None => p.map(|p| p.name.as_str()).unwrap_or("Deleted Canvas"),
        };
        let moment = date::pattern(
            date::UNIX_EPOCH + change.time as f64 / 86_400.0,
            "mmm d, yyyy h:mm am/pm",
        )
        .unwrap_or_default();
        let action = super::agent::spoken(Some(&change.tool));
        let label = format!("{moment} UTC — {} — {action} — {name}", change.client);
        let (canvas, table) = (change.canvas, change.table);
        ui::button(t, &format!("agents-change-{i}"), &label)
            .h(34.0)
            .w_full()
            .px(8.0)
            .child(
                text(label)
                    .font(font(12.0, 400.0))
                    .color(t.text)
                    .max_lines(1),
            )
            .on_press(move |s: &mut Canvas, tx: &mut Tx| visit(s, canvas, table, tx))
    });
    col()
        .key("agents-changes")
        .gap(4.0)
        .child(text("Recent Changes").font(font(13.0, 650.0)).color(t.text))
        .children(s.agents.changes.is_empty().then(|| {
            text("No agent changes recorded yet.")
                .font(font(12.0, 400.0))
                .color(t.muted)
        }))
        .children(rows)
}
