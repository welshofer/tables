//! One portable canvas, without workspace data or Google connections.

use super::{Repairs, SavedProject, VERSION, Workspace, recovery};
use crate::canvas::{Project, sidebar};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use uuid::Uuid;

const BAD: &str = "That canvas file is damaged or needs a newer version of Tables.";
const LARGE: &str = "This canvas file is larger than 64 MB.";

#[derive(Serialize, Deserialize)]
struct Document {
    version: u32,
    canvas: SavedProject,
}
fn independent(source: &Project) -> Project {
    let mut p = sidebar::duplicate(source);
    p.name = source.name.clone();
    p
}
fn sources(tables: impl Iterator<Item = (Uuid, Option<Uuid>)>) -> Result<(), &'static str> {
    let tables: Vec<_> = tables.collect();
    let ids: HashSet<_> = tables.iter().map(|(id, _)| *id).collect();
    if tables
        .iter()
        .any(|(id, source)| source.is_some_and(|source| source == *id || !ids.contains(&source)))
    {
        return Err("A pivot table has a missing or invalid source.");
    }
    Ok(())
}
pub(in crate::canvas) fn write(source: &Project) -> Result<Vec<u8>, &'static str> {
    sources(
        source
            .tables
            .iter()
            .map(|t| (t.id, t.pivot.as_ref().map(|p| p.source))),
    )?;
    let mut canvas = SavedProject::from(&independent(source));
    for t in &mut canvas.tables {
        recovery::metadata(t, &mut Repairs::default());
    }
    let bytes = serde_json::to_vec(&Document {
        version: VERSION,
        canvas,
    })
    .map_err(|_| BAD)?;
    if bytes.len() > 64 << 20 {
        return Err(LARGE);
    }
    Ok(bytes)
}
pub(in crate::canvas) fn read(bytes: &[u8]) -> Result<Project, &'static str> {
    if bytes.len() > 64 << 20 {
        return Err(LARGE);
    }
    let mut d: Document = serde_json::from_slice(bytes).map_err(|_| BAD)?;
    d.canvas.google = None;
    for t in &mut d.canvas.tables {
        t.sheet_id = None;
    }
    let mut workspace = Workspace {
        version: d.version,
        window: super::super::WINDOW,
        sidebar: true,
        inspector: false,
        autocompleting: true,
        spelling: true,
        current: 0,
        chart_preview: None,
        projects: vec![d.canvas],
        deleted: vec![],
        scripts: vec![],
    };
    workspace.migrate().map_err(|_| BAD)?;
    sources(
        workspace.projects[0]
            .tables
            .iter()
            .map(|t| (t.id, t.pivot.as_ref().map(|p| p.source))),
    )?;
    let restored = workspace.restore().map_err(|_| BAD)?;
    Ok(independent(&restored.projects[0]))
}
