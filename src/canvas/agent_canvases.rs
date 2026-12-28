use super::*;

pub(super) fn tools() -> Vec<Json> {
    let fields = json!({
        "canvas": {"type": "string", "description": "Canvas id or unique name from list_canvases."},
        "name": {"type": "string", "description": "Canvas name. New names must be nonempty and unique, ignoring case."},
        "id": {"type": "string", "description": "Exact canvas UUID from list_canvases; names are not accepted here."}
    });
    [("create_canvas", "Create and open a blank canvas. Omitted name uses the app’s next Canvas name.", &[][..], "name", false),
     ("open_canvas", "Open a canvas by id or unique name, preserving its saved view and selection. This does not create an undo step.", &["canvas"][..], "canvas", true),
     ("rename_canvas", "Rename a canvas without changing table references. One undo step; no change is an error.", &["canvas", "name"][..], "canvas name", false),
     ("duplicate_canvas", "Duplicate a canvas and open the independent copy. Tables and objects get fresh ids; Google links are not copied. One undo step.", &["canvas"][..], "canvas name", false),
     ("delete_canvas", "Move a canvas to Recently Deleted, never permanently. Requires its exact id and current name, including case. One undo step; deleting the last canvas leaves a blank one.", &["id", "name"][..], "id name", false)]
        .into_iter().map(|(tool, text, required, keys, reads)| mcp::tool(tool, text, reads, required,
            Json::Object(keys.split_whitespace().map(|key| (key.into(), fields[key].clone())).collect())
        )).collect()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Args {
    #[serde(default, deserialize_with = "given")]
    canvas: Option<String>,
    #[serde(default, deserialize_with = "given")]
    name: Option<String>,
    #[serde(default, deserialize_with = "given")]
    id: Option<uuid::Uuid>,
}

fn given<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

fn describe(s: &Canvas, i: usize) -> Json {
    json!({"id": s.projects[i].id, "name": s.projects[i].name, "open": i == s.current})
}

pub(super) fn call(s: &mut Canvas, tool: &str, a: Args, who: &str, tx: &mut Tx) -> Reply {
    let source = match tool {
        "create_canvas" => None,
        "delete_canvas" => {
            let id = a.id.ok_or("Give the canvas’s id and current name.")?;
            Some(
                s.projects
                    .iter()
                    .position(|p| p.id == id)
                    .ok_or("There is no openable canvas with that id. Read list_canvases again.")?,
            )
        }
        _ => Some(canvas(
            s,
            Some(a.canvas.as_deref().ok_or("Give a canvas id or name.")?),
        )?),
    };
    free(s, s.current, tx)?;
    if let Some(i) = source {
        free(s, i, tx)?;
    }
    if s.find.visible {
        return Err("Finish or close Find and Replace before changing canvases.".into());
    }
    #[cfg(target_os = "macos")]
    if s.scripts.calling && tool != "rename_canvas" {
        return Err(
            "A running in-app script cannot create, open, duplicate or delete canvases.".into(),
        );
    }
    let name = a.name.as_deref().map(str::trim);
    if tool == "delete_canvas" {
        let i = source.unwrap();
        if a.name.as_deref() != Some(s.projects[i].name.as_str()) {
            return Err("That id and current name do not match. Read list_canvases again.".into());
        }
    } else if let Some(name) = name {
        if name.is_empty() {
            return Err("Give a nonempty canvas name.".into());
        }
        if s.projects.iter().enumerate().any(|(i, p)| {
            !(tool == "rename_canvas" && Some(i) == source) && names::same(&p.name, name)
        }) {
            return Err("That canvas name is already in use. Choose another name.".into());
        }
    }
    if tool == "rename_canvas" {
        let name = name.ok_or("Give a new canvas name.")?;
        if s.projects[source.unwrap()].name == name {
            return Err("Nothing changed. Choose a different canvas name.".into());
        }
    }
    if tool == "open_canvas" {
        let i = source.unwrap();
        if i != s.current {
            s.switch_project(i, tx);
            s.say(format!("{who} opened “{}”.", s.projects[i].name), tx);
        }
        return Ok(describe(s, i));
    }
    let before = s.project().active;
    s.record();
    let i = match tool {
        "create_canvas" => {
            let name = name
                .map(str::to_owned)
                .unwrap_or_else(|| s.new_project_name());
            s.add_project(name, tx);
            s.current
        }
        "rename_canvas" => {
            let i = source.unwrap();
            s.projects[i].name = name.unwrap().into();
            i
        }
        "duplicate_canvas" => {
            crate::canvas::sidebar::project_pick(s, source.unwrap(), Some("duplicate"), tx);
            if let Some(name) = name {
                s.project_mut().name = name.into();
            }
            s.current
        }
        "delete_canvas" => {
            let i = source.unwrap();
            let (id, name) = (s.projects[i].id, s.projects[i].name.clone());
            crate::canvas::sidebar::project_pick(s, i, Some("delete"), tx);
            done(
                s,
                format!("{who} moved “{name}” to Recently Deleted."),
                before,
                tx,
            );
            return Ok(json!({"id": id, "name": name, "recently_deleted": true}));
        }
        _ => unreachable!(),
    };
    let verb = match tool {
        "create_canvas" => "created",
        "duplicate_canvas" => "duplicated",
        _ => "renamed",
    };
    done(
        s,
        format!("{who} {verb} the canvas “{}”.", s.projects[i].name),
        before,
        tx,
    );
    Ok(describe(s, i))
}
