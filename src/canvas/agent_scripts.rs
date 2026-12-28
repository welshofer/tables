//! A saved script can be started, observed and stopped without blocking a tool call.

use super::{Canvas, Json, Nothing, Reply, free, from, json};
use crate::mcp::tool;
use rune::Tx;
use serde::Deserialize;

pub(super) fn tools() -> Vec<Json> {
    vec![
        tool(
            "list_scripts",
            "List saved scripts with their ids, names and source.",
            true,
            &[],
            json!({}),
        ),
        tool(
            "run_script",
            "Run a saved script on the open canvas in the background. Use read_script_output for its output and errors, or stop_script to stop it.",
            false,
            &["script"],
            json!({"script":{"type":"string","description":"A saved script's id or name from list_scripts."}}),
        ),
        tool(
            "read_script_output",
            "Read the latest run's output, error line and whether it is still running.",
            true,
            &[],
            json!({}),
        ),
        tool(
            "resolve_script",
            "Keep or undo the changes of a script that stopped with an error. Choose keep: true or false when read_script_output reports needs_choice.",
            false,
            &["keep"],
            json!({"keep":{"type":"boolean"}}),
        ),
        tool(
            "stop_script",
            "Stop the running script. Changes already made are kept.",
            false,
            &[],
            json!({}),
        ),
    ]
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Named {
    script: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Resolve {
    keep: bool,
}

pub(super) fn call(s: &mut Canvas, name: &str, args: Json, tx: &mut Tx) -> Reply {
    if name == "resolve_script" {
        let a: Resolve = from(args)?;
        if !s.scripts.choice {
            return Err("There are no script changes waiting for a choice.".into());
        }
        s.resolve_script(a.keep, tx);
    } else if name == "run_script" {
        let a: Named = from(args)?;
        if s.scripts.running() {
            return Err("A script is already running. Stop it before starting another.".into());
        }
        if s.scripts.choice {
            return Err("Choose whether to keep or undo the last script’s changes first.".into());
        }
        let script = s
            .scripts
            .saved
            .iter()
            .find(|script| !script.deleted && script.id.to_string() == a.script)
            .or_else(|| {
                s.scripts.saved.iter().find(|script| {
                    !script.deleted && crate::canvas::names::same(&script.name, a.script.trim())
                })
            })
            .ok_or(
                "There is no saved script with that name or id. Use list_scripts to choose one.",
            )?;
        let id = script.id;
        free(s, s.current, tx)?;
        s.edit_script(id, tx);
        s.scripts.agent_run = true;
        s.run_script(tx);
    } else {
        from::<Nothing>(args)?;
        match name {
            "list_scripts" => {
                return Ok(
                    json!({"scripts":s.scripts.saved.iter().filter(|s| !s.deleted).collect::<Vec<_>>()}),
                );
            }
            "stop_script" => s.stop_script(tx),
            "read_script_output" => {}
            _ => unreachable!(),
        }
    }
    Ok(s.scripts.output())
}
