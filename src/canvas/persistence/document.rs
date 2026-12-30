//! One portable canvas, without workspace data or Google connections.

use super::{Repairs, SavedProject, VERSION, Workspace, recovery};
use crate::canvas::{Project, images, sidebar};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use uuid::Uuid;

const BAD: &str = "That canvas file is damaged or needs a newer version of Tables.";
const LARGE: &str = "This canvas file is larger than 512 MB.";
pub(in crate::canvas) const MOST: usize = 512 << 20;

#[derive(Serialize, Deserialize)]
struct Document {
    version: u32,
    canvas: SavedProject,
    /// The files of its images in base64, by the hash that the canvas knows them by.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    images: BTreeMap<String, String>,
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

/// Everything that a canvas needs elsewhere, and how many of its images are missing here.
pub(in crate::canvas) fn write_with(
    source: &Project,
    store: &images::Store,
) -> Result<(Vec<u8>, usize), &'static str> {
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
    let (mut kept, mut size, mut missing) = (BTreeMap::new(), 0, 0);
    for image in source.images() {
        let hash = image.hash.to_string();
        if kept.contains_key(&hash) {
            continue;
        }
        let Some(bytes) = store.files.read(image.hash) else {
            missing += 1;
            continue;
        };
        size += bytes.len() / 3 * 4;
        if size > MOST {
            return Err(LARGE);
        }
        kept.insert(hash, STANDARD.encode(bytes));
    }
    let bytes = serde_json::to_vec(&Document {
        version: VERSION,
        canvas,
        images: kept,
    })
    .map_err(|_| BAD)?;
    if bytes.len() > MOST {
        return Err(LARGE);
    }
    Ok((bytes, missing))
}

/// The canvas in a file, and how many of its images can't be used. They show that they are missing.
pub(in crate::canvas) fn read_with(
    bytes: &[u8],
    store: &images::Store,
) -> Result<(Project, usize), &'static str> {
    if bytes.len() > MOST {
        return Err(LARGE);
    }
    let mut d: Document = serde_json::from_slice(bytes).map_err(|_| BAD)?;
    d.canvas.google = None;
    for t in &mut d.canvas.tables {
        (t.sheet_id, t.places) = (None, Default::default());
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
    let mut p = independent(&restored.projects[0]);
    let mut sizes = BTreeMap::new();
    for hash in p.images().map(|image| image.hash).collect::<HashSet<_>>() {
        let bytes = d.images.remove(&hash.to_string()).unwrap_or_default();
        let bytes = STANDARD.decode(bytes).unwrap_or_default();
        // Never trust a file about what is in it.
        let size = images::measure(&bytes).ok();
        let size = size.filter(|_| images::Digest::of(&bytes) == hash);
        if size.is_some() {
            store.keep(bytes.into());
        }
        sizes.insert(hash, size);
    }
    let mut missing = 0;
    for image in p.charts.iter_mut().filter_map(|c| c.image.as_mut()) {
        match sizes[&image.hash] {
            Some(size) => image.size = size,
            None => missing += 1,
        }
    }
    Ok((p, missing))
}

/// A canvas without images.
#[cfg(test)]
pub(in crate::canvas) fn write(source: &Project) -> Result<Vec<u8>, &'static str> {
    write_with(source, &images::Store::default()).map(|(bytes, _)| bytes)
}

#[cfg(test)]
pub(in crate::canvas) fn read(bytes: &[u8]) -> Result<Project, &'static str> {
    read_with(bytes, &images::Store::default()).map(|(p, _)| p)
}
