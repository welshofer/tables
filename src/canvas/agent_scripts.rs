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
            "run_script_source",
            "Run JavaScript source as one undo step without saving a script. Poll read_script_output; a failure after edits asks Keep Changes or Undo Changes in the app.",
            false,
            &["source", "name"],
            json!({"source":{"type":"string"},"name":{"type":"string"},"args":{"type":"array","items":{"type":"string"}},"stream":{"type":"boolean","description":"Stream Terminal output in chunks. Poll read_script_output with consume: true and the returned script id."}}),
        ),
        tool(
            "read_script_output",
            "Read the latest run's output, error line and whether it is still running.",
            true,
            &[],
            json!({"script":{"type":"string"},"consume":{"type":"boolean"}}),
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
            "Stop the running script. If it made changes, choose Keep Changes or Undo Changes next; agents use resolve_script.",
            false,
            &[],
            json!({"script":{"type":"string","description":"Stop only this run if it is still current."}}),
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    source: String,
    name: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    stream: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Output {
    script: Option<String>,
    #[serde(default)]
    consume: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Stop {
    script: Option<String>,
}

pub(super) fn call(s: &mut Canvas, name: &str, args: Json, tx: &mut Tx) -> Reply {
    if name == "run_script_source" {
        let a: Source = from(args)?;
        if a.source.len() > 32 << 20 || a.name.trim().is_empty() || a.name.chars().count() > 500 {
            return Err("Give a script of at most 32 MB and a short, nonempty name.".into());
        }
        if s.scripts.running() || s.scripts.choice {
            return Err("Finish the current script and its recovery choice first.".into());
        }
        free(s, s.current, tx)?;
        s.scripts.editor = Some(super::super::scripts::Editor::new(
            uuid::Uuid::new_v4(),
            &a.name,
            &a.source,
        ));
        s.scripts.agent_run = true;
        s.run_script_with_args(a.args, tx);
        if let Some(run) = &mut s.scripts.run {
            run.terminal = a.stream;
        }
    } else if name == "read_script_output" || name == "stop_script" {
        let (script, consume) = if name == "read_script_output" {
            let a: Output = from(args)?;
            if a.consume && a.script.is_none() {
                return Err("Give the script id when consuming output.".into());
            }
            (a.script, a.consume)
        } else {
            (from::<Stop>(args)?.script, false)
        };
        let mut output = s.scripts.output();
        if script
            .as_ref()
            .is_some_and(|id| output["script"].as_str() != Some(id))
        {
            return Err("That script run is no longer current.".into());
        }
        if name == "stop_script" {
            s.stop_script(tx);
        }
        if consume {
            let chunk = s
                .scripts
                .run
                .as_mut()
                .map_or_else(String::new, |run| run.read());
            output["chunk"] = json!(chunk);
            tx.request_poll();
        }
        return Ok(output);
    } else if name == "resolve_script" {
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
            _ => unreachable!(),
        }
    }
    Ok(s.scripts.output())
}
