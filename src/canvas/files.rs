//! CSV import and export, and a whole canvas exported to Excel.

use super::layout::{GAP, MAX_TABLE_COLS, MAX_TABLE_ROWS};
use super::persistence::write_over;
use super::{Canvas, Table, rows};
use crate::engine::{Pos, Sheet, delimited};
use rune::{FileDialogOptions, LiveRegion, Tx};
use std::path::{Path, PathBuf};

/// The files that can become tables, by their extension.
pub(super) const KINDS: [&str; 4] = ["csv", "tsv", "tab", "txt"];
const LARGEST: u64 = 32 << 20;
/// So many files can come in at once.
const MOST: usize = 100;

/// A table with these cells, which has a header if there is anything below it.
pub(super) fn table(name: &str, lines: &[Vec<String>]) -> Result<Table, &'static str> {
    let cols = lines.iter().map(Vec::len).max().unwrap_or(0);
    if lines.iter().flatten().all(|cell| cell.trim().is_empty()) {
        return Err("There is nothing in it.");
    }
    if cols > MAX_TABLE_COLS as usize || lines.len() > MAX_TABLE_ROWS as usize {
        return Err("A table holds up to 100 columns and 2,000 rows.");
    }
    let mut sheet = Sheet::default();
    for (r, row) in lines.iter().enumerate() {
        for (c, input) in row.iter().enumerate().filter(|(_, s)| !s.is_empty()) {
            sheet.enter(Pos::new(c as u32, r as u32), input);
        }
    }
    let mut table = Table::new(name, sheet);
    table.sheet.header = lines.len() > 1;
    (table.cols, table.rows) = (cols as u32, lines.len() as u32);
    // The place it gets depends on how high it is.
    table.fitted = rows::fitted(&table, |at| table.sheet.input(at).to_owned());
    Ok(table)
}

fn read(path: &Path) -> Result<Table, &'static str> {
    const UNREADABLE: &str = "Check that it is still there and that you may open it.";
    let size = std::fs::metadata(path).map_err(|_| UNREADABLE)?.len();
    if size > LARGEST {
        return Err("It is larger than 32 MB.");
    }
    let bytes = std::fs::read(path).map_err(|_| UNREADABLE)?;
    let commas = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("csv"));
    let most = (MAX_TABLE_COLS as usize, MAX_TABLE_ROWS as usize);
    let rows = delimited::within(&bytes, if commas { ',' } else { '\t' }, most)?;
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    table(name.trim(), &rows)
}

impl Canvas {
    pub(super) fn export_excel(&mut self, tx: &mut Tx) {
        self.finish(true, tx);
        let p = self.project();
        let (bytes, limits) = match super::xlsx::workbook(p) {
            Ok(book) => book,
            Err(message) => return self.refuse(message, tx),
        };
        let tables = super::count(p.tables.len(), "table");
        let name = p.name.replace(['/', ':'], "-");
        let options = FileDialogOptions {
            title: "Export to Excel".into(),
            file_name: Some(format!("{name}.xlsx")),
            filters: vec![("Excel".into(), vec!["xlsx".into()])],
            ..Default::default()
        };
        tx.save_file(options, move |s: &mut Self, picked, tx| match picked {
            Ok(Some(path)) if write_over(&path, &bytes, || Ok(())).is_ok() => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                s.say(format!("Exported {tables} to {name}.{limits}"), tx);
            }
            Ok(Some(_)) => s.refuse("Couldn’t save the file. Check the destination.", tx),
            Ok(None) => {}
            Err(_) => s.refuse("Couldn’t open the save dialog.", tx),
        });
    }

    pub(super) fn refuse(&mut self, message: &'static str, tx: &mut Tx) {
        self.notice = Some(message);
        tx.announce(message, LiveRegion::Assertive);
    }

    pub(super) fn choose_files(&mut self, tx: &mut Tx) {
        let kinds = KINDS.map(Into::into).to_vec();
        let options = FileDialogOptions {
            title: "Import CSV".into(),
            filters: vec![("Tables".into(), kinds)],
            ..Default::default()
        };
        tx.open_files(options, |s: &mut Self, picked, tx| match picked {
            Ok(Some(paths)) => s.import_files(&paths, None, tx),
            Ok(None) => {}
            Err(_) => s.refuse("Couldn’t open the file picker.", tx),
        });
    }

    /// Makes a table of each file, beside each other from where they were dropped.
    pub(super) fn import_files(
        &mut self,
        paths: &[PathBuf],
        dropped: Option<[f32; 2]>,
        tx: &mut Tx,
    ) {
        if paths.len() > MOST {
            return self.say(format!("Import up to {MOST} files at once."), tx);
        }
        self.end_rename(true);
        self.finish(true, tx);
        self.deselect_chart();
        let p = self.project();
        let ([x, y], [px, py]) = (p.logical(dropped.unwrap_or_default()), p.pan.get());
        let mut next = dropped.map(|_| [x - px, y - py].map(|v| v.max(0.0)));
        let (first, mut failed) = (p.tables.len(), None);
        let viewport = self.world_viewport();
        for path in paths {
            let p = self.project_mut();
            let added = read(path).and_then(|mut table| {
                let size = table.size();
                // Without a place it waits far away, until its height is known.
                table.position.set(next.unwrap_or([1e7; 2]));
                table.tint = Table::tint_for(p.tables.len());
                if table.name.is_empty() {
                    table.name = "Table".into();
                }
                p.put_tables(vec![table])?;
                next = next.map(|[x, y]| [x + size[0] + GAP, y]);
                Ok(())
            });
            if let Err(why) = added {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                failed.get_or_insert(format!("Couldn’t import {name}. {why}"));
            }
        }
        let p = self.project_mut();
        if p.tables.len() > first {
            p.selected = (first..p.tables.len()).collect();
            p.recalculate();
            for table in p.tables[first..].iter().filter(|_| dropped.is_none()) {
                table.position.set(p.place_object(table.size(), viewport));
            }
        }
        if let Some(message) = failed {
            self.say(message, tx);
        }
        tx.blur();
        tx.instant();
    }

    pub(super) fn export_table(&mut self, tx: &mut Tx) {
        self.finish(true, tx);
        let p = self.project();
        let i = p.selected.first().copied().unwrap_or(p.active.0);
        let contents = p.table_text(i, ',');
        let name = p.tables[i].name.replace(['/', ':'], "-");
        let options = FileDialogOptions {
            title: "Export Table as CSV".into(),
            file_name: Some(format!("{name}.csv")),
            filters: vec![("CSV".into(), vec!["csv".into()])],
            ..Default::default()
        };
        tx.save_file(options, move |s: &mut Self, picked, tx| match picked {
            Ok(Some(path)) if write_over(&path, contents.as_bytes(), || Ok(())).is_ok() => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                s.say(format!("Exported {name}."), tx);
            }
            Ok(Some(_)) => s.refuse("Couldn’t save the file. Check the destination.", tx),
            Ok(None) => {}
            Err(_) => s.refuse("Couldn’t open the save dialog.", tx),
        });
    }
}
