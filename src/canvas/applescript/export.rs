//! Files that a script asks for, the same as those from the Share menu.

use super::finder::Thing;
use super::{Answer, Event, Failure, Result, WHO, number, word};
use crate::canvas::files::left_out;
use crate::canvas::images::Store;
use crate::canvas::persistence::{document, write_over};
use crate::canvas::{Canvas, Project, printing, xlsx};
use rune::{PrintMargins, PrintOptions, Tx};
use serde_json::Value as Json;
use std::io::ErrorKind;
use std::path::PathBuf;

pub(super) fn export(s: &mut Canvas, event: &Event, tx: &mut Tx) -> Answer {
    let finder = event.finder(s);
    let what = finder.single(event.direct(), None)?;
    let name = finder.called(what);
    let path = path(event.get("pfil"))?;
    // What a workbook can’t hold.
    let mut limits = String::new();
    let bytes = match (word(event.get("exft")), what) {
        ("Ncsv", Thing::Table(p, i)) => csv(&s.projects[p], i),
        ("Ncsv", Thing::Canvas(p)) => match &s.projects[p] {
            p if p.tables.len() == 1 => csv(p, 0),
            p => {
                return Err(format!(
                    "“{}” has several tables, and a CSV file holds one. Export a table, as in \
                     export table 1 of canvas \"{}\".",
                    p.name, p.name
                )
                .into());
            }
        },
        ("Nexl", Thing::Canvas(p)) => {
            let bytes;
            (bytes, limits) = xlsx::workbook(&s.projects[p])?;
            bytes
        }
        ("Npdf", Thing::Canvas(p)) => pdf(&s.projects[p], &s.images)?,
        ("TbDc", Thing::Canvas(p)) => {
            let (bytes, missing) = document::write_with(&s.projects[p], &s.images)?;
            limits = left_out(missing);
            bytes
        }
        ("Nexl" | "Npdf" | "TbDc", Thing::Table(..)) => {
            return Err("Only CSV holds a single table. Export its canvas instead.".into());
        }
        ("Ncsv" | "Nexl" | "Npdf" | "TbDc", _) => {
            return Err(Failure::missing("Name a canvas or a table to export."));
        }
        _ => {
            return Err(Failure::new(
                number::PARAMETER_MISSING,
                "Say what to export as: Excel, PDF, CSV or Tables Canvas.",
            ));
        }
    };
    write_over(&path, &bytes, || Ok(())).map_err(|why| {
        let number = match why.kind() {
            ErrorKind::NotFound => number::NO_SUCH_FILE,
            ErrorKind::PermissionDenied => number::NO_PERMISSION,
            _ => number::FAILED,
        };
        let path = path.display();
        Failure::new(number, format!("Couldn’t save {path}. Check the folder."))
    })?;
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    s.say(format!("{WHO} exported {name} to {file}.{limits}"), tx);
    Ok(None)
}

fn csv(p: &Project, i: usize) -> Vec<u8> {
    p.table_text(i, ',').into_bytes()
}

fn pdf(p: &Project, images: &Store) -> Result<Vec<u8>> {
    let options = PrintOptions::new()
        .job_name(&p.name)
        .margins(PrintMargins::none());
    let pages = printing::pages(p, &options, true)?;
    Ok(printing::render(&pages, &images.files)?)
}

/// A file, or its path as text: with slashes, or with colons as older scripts have them.
fn path(file: &Json) -> Result<PathBuf> {
    let object = &file["obj "]["seld"];
    let path = [&file["file"], object, file].map(Json::as_str);
    let path = path.into_iter().flatten().next().unwrap_or_default();
    let home = || std::env::var_os("HOME").map(PathBuf::from);
    let path = match (path.strip_prefix("~/"), path.split_once(':')) {
        (Some(rest), _) => home().map(|home| home.join(rest)),
        _ if path.starts_with('/') => Some(path.into()),
        (_, Some(_)) => {
            let parts = path.split(':').map(|part| part.replace('/', ":"));
            Some(PathBuf::from("/Volumes").join(parts.collect::<PathBuf>()))
        }
        _ => None,
    };
    path.ok_or_else(|| {
        Failure::new(
            number::PARAMETER_MISSING,
            "Say where to save it, as in to POSIX file \"/Users/me/Desktop/Plan.xlsx\".",
        )
    })
}
