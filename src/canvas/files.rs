//! CSV tables and Excel workbooks, opened or exported through native dialogs.

use super::layout::{GAP, MAX_TABLE_COLS, MAX_TABLE_ROWS};
use super::persistence::{document, write_chosen};
use super::{Canvas, Project, Table, opening::Source, rows, xlsx};
use crate::engine::{Pos, Sheet, delimited};
use rune::{FileDialogOptions, Tx};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// The files that can become tables, by their extension.
const CSV: [&str; 4] = ["csv", "tsv", "tab", "txt"];
pub(super) const KINDS: [&str; 6] = ["csv", "tsv", "tab", "txt", "xlsx", "tablescanvas"];
/// What can be dropped on a canvas, images too.
pub(super) static DROPPED: LazyLock<Vec<&'static str>> =
    LazyLock::new(|| [&KINDS[..], &super::images::KINDS].concat());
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

/// What to say about a canvas file without some of its images.
pub(super) fn left_out(missing: usize) -> String {
    match missing {
        0 => String::new(),
        1 => " One of its images is missing, so it isn’t included.".into(),
        n => format!(" {n} of its images are missing, so they aren’t included."),
    }
}

impl Canvas {
    /// Finder and scripts can want something before the first frame establishes the undo baseline.
    pub(super) fn lay_out_early(&mut self) {
        if self.viewport == [0.0, 0.0] {
            self.viewport = super::view::viewport(self, self.window);
        }
        if self.initial_layout {
            self.project().arrange(self.world_viewport());
            self.initial_layout = false;
        }
        self.record();
    }

    pub(super) fn open_documents(&mut self, paths: &[PathBuf], tx: &mut Tx) {
        self.lay_out_early();
        self.receive_files(paths, None, tx);
        self.record();
    }

    pub(super) fn choose_open(&mut self, tx: &mut Tx) {
        self.excel.interrupt();
        let options = FileDialogOptions {
            title: "Open".into(),
            filters: vec![("Spreadsheets".into(), KINDS.map(Into::into).to_vec())],
            ..Default::default()
        };
        tx.open_files(options, |s: &mut Self, picked, tx| match picked {
            Ok(Some(paths)) => s.receive_files(&paths, None, tx),
            Ok(None) => {}
            Err(_) => s.refuse("Couldn’t open the file picker.", tx),
        });
    }

    pub(super) fn receive_files(&mut self, paths: &[PathBuf], at: Option<[f32; 2]>, tx: &mut Tx) {
        if self.notices.awaiting_calculation() {
            return self.say("Finish opening the current workbook first.".into(), tx);
        }
        self.notice = None;
        if self.history.grouped() {
            return self.open_later(paths, at, tx);
        }
        if paths.len() > MOST {
            return self.say(format!("Import up to {MOST} files at once."), tx);
        }
        if paths.iter().any(|p| {
            !p.extension()
                .is_some_and(|e| KINDS.iter().any(|k| e.eq_ignore_ascii_case(k)))
        }) {
            return self.refuse("Open CSV, tab-separated, Excel, or canvas files.", tx);
        }
        let (books, csv): (Vec<_>, Vec<_>) = paths.iter().cloned().partition(|p| {
            p.extension().is_some_and(|e| {
                e.eq_ignore_ascii_case("xlsx") || e.eq_ignore_ascii_case("tablescanvas")
            })
        });
        if books.len() > 1 {
            let canvas = books.iter().any(|p| {
                p.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("tablescanvas"))
            });
            return self.refuse(
                if canvas {
                    "Open one canvas file at a time."
                } else {
                    "Open one Excel workbook at a time."
                },
                tx,
            );
        }
        if !books.is_empty() && !csv.is_empty() {
            let canvas = books.iter().any(|p| {
                p.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("tablescanvas"))
            });
            return self.refuse(
                if canvas {
                    "Open CSV files and canvas files separately."
                } else {
                    "Open CSV files and Excel workbooks separately."
                },
                tx,
            );
        }
        self.excel.cancel();
        if !csv.is_empty() {
            self.import_files(&csv, at, tx);
        }
        for path in books {
            let canvas = path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("tablescanvas"));
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            let base = if stem.trim().is_empty() {
                "Workbook"
            } else {
                stem.trim()
            };
            let decoded = if canvas {
                Self::workbook_bytes(&path, true).and_then(|b| {
                    let (mut p, missing) = document::read_with(&b, &self.images)?;
                    p.name = self.workbook_name(base);
                    let limits = match missing {
                        0 => String::new(),
                        1 => " One of its images is missing.".into(),
                        n => format!(" {n} of its images are missing."),
                    };
                    self.insert_workbook(p, limits, String::new(), tx);
                    Ok(())
                })
            } else {
                return self.begin_excel(base.to_owned(), Source::File(path), tx);
            };
            if let Err(why) = decoded {
                self.say(
                    format!(
                        "Couldn’t open {}. {why}",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    ),
                    tx,
                );
            }
        }
    }

    fn workbook_name(&self, base: &str) -> String {
        std::iter::once(base.to_owned())
            .chain((2..).map(|n| format!("{base} ({n})")))
            .find(|n| !self.projects.iter().any(|p| super::names::same(&p.name, n)))
            .unwrap()
    }

    pub(super) fn insert_excel(
        &mut self,
        mut p: Project,
        report: xlsx::Report,
        missing: usize,
        addresses: String,
        tx: &mut Tx,
    ) {
        p.name = self.workbook_name(&p.name);
        let mut limits = match report.saved {
            0 => String::new(),
            1 => " 1 formula uses its saved value.".into(),
            n => format!(" {n} formulas use their saved values."),
        };
        if report.sheets_missing_drawings > 0 {
            let sheets = super::count(report.sheets_missing_drawings, "worksheet");
            limits += &format!(" Skipped drawings on {sheets}.");
        }
        let mut details = report.details();
        if missing > 0 {
            let formulas = super::count(missing, "formula");
            limits = format!(" Tables calculated {formulas} locally.{limits}");
            if !details.is_empty() {
                details.push('\n');
            }
            details += &format!("Calculated locally (original workbook cells):\n{addresses}");
        }
        p.arrange(self.viewport);
        self.insert_workbook(p, limits, details, tx);
    }

    fn insert_workbook(&mut self, p: Project, limits: String, details: String, tx: &mut Tx) {
        if !self.finish_command(tx) {
            return;
        }
        let message = format!("Opened {}.{limits}", p.name);
        self.projects.push(p);
        self.search.clear();
        self.switch_project(self.projects.len() - 1, tx);
        self.sidebar = true;
        tx.scroll_key_to(format!("project-{}", self.current), 0.0);
        self.say_file(message, details, tx);
    }

    /// Undoing what a script did would take along what was opened meanwhile.
    fn open_later(&mut self, paths: &[PathBuf], at: Option<[f32; 2]>, tx: &mut Tx) {
        let what = match paths {
            [path] => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                format!("{name} opens")
            }
            _ => "The files open".into(),
        };
        let when = match self.scripts.choice {
            true => "after you choose Keep Changes or Undo Changes",
            false => "when the script is done",
        };
        self.scripts.files.push((paths.to_vec(), at));
        self.say(format!("{what} {when}."), tx);
    }

    /// Opens the files that came while a script was running.
    #[cfg(target_os = "macos")]
    pub(super) fn open_waiting(&mut self, tx: &mut Tx) -> bool {
        if self.history.grouped() || self.scripts.files.is_empty() {
            return false;
        }
        if self.excel.pending() || self.notices.awaiting_calculation() {
            return false;
        }
        // Replaying the next request immediately would cancel the preceding workbook.
        let mut waiting = std::mem::take(&mut self.scripts.files).into_iter();
        for (paths, at) in waiting.by_ref() {
            self.receive_files(&paths, at, tx);
            self.record();
            if self.excel.pending() {
                break;
            }
        }
        self.scripts.files = waiting.collect();
        true
    }

    /// Apply a pending cell edit to a copy only. Otherwise export the live project as is.
    pub(super) fn export_draft(&self) -> Option<Project> {
        self.editing?;
        if !self.replacing && self.raw() == self.input.text {
            return None;
        }
        let p = self.project();
        // Recalculating first can move the selection, e.g. when a Today filter rolls over.
        let mut copy = Project {
            active: p.active,
            far: p.far,
            headed: p.heading(),
            order: p.order.clone(),
            tables_expanded: p.tables_expanded,
            charts: p.charts.clone(),
            stacking: p.stacking.clone(),
            zoom: p.zoom,
            ..Project::bare(p.id, p.name.clone(), p.tables.clone())
        };
        copy.pan_to(p.pan.get());
        let text = if p.style().format == crate::engine::Format::Text {
            self.input.text.clone()
        } else {
            super::names::tidy(&self.input.text)
        };
        Self::write_in(&mut copy, &text);
        Some(copy)
    }

    pub(super) fn export_excel(&mut self, include_notes: bool, tx: &mut Tx) {
        let draft = self.export_draft();
        let p = draft.as_ref().unwrap_or_else(|| self.project());
        let (bytes, limits, report) = match xlsx::export(p, include_notes) {
            Ok(book) => book,
            Err(message) => return self.refuse(message, tx),
        };
        let tables = super::count(p.tables.len(), "table");
        let mut name = p.name.replace(['/', ':'], "-");
        let title = if include_notes {
            name += " with Notes";
            if xlsx::includes_hidden(p) {
                "Export to Excel with All Notes (Includes Hidden Data)"
            } else {
                "Export to Excel with All Notes"
            }
        } else {
            "Export to Excel"
        };
        let options = FileDialogOptions {
            title: title.into(),
            file_name: Some(format!("{name}.xlsx")),
            filters: vec![("Excel".into(), vec!["xlsx".into()])],
            ..Default::default()
        };
        tx.save_file(options, move |s: &mut Self, picked, tx| match picked {
            Ok(Some(path)) if write_chosen(&path, &bytes).is_ok() => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                s.say_file(
                    format!("Exported {tables} to {name}.{limits}"),
                    report.details(),
                    tx,
                );
            }
            Ok(Some(_)) => s.refuse("Couldn’t save the file. Check the destination.", tx),
            Ok(None) => {}
            Err(_) => s.refuse("Couldn’t open the save dialog.", tx),
        });
    }

    pub(super) fn refuse(&mut self, message: &'static str, tx: &mut Tx) {
        self.notice = Some(message);
        self.observe_notice(tx);
    }

    pub(super) fn export_canvas(&mut self, tx: &mut Tx) {
        if self.chart_data.is_some()
            || self.renaming.is_some()
            || (self.is_typing() && self.editing.is_none())
        {
            return self.refuse("Finish editing before exporting the canvas.", tx);
        }
        let draft = self.export_draft();
        let p = draft.as_ref().unwrap_or_else(|| self.project());
        let (bytes, missing) = match document::write_with(p, &self.images) {
            Ok(written) => written,
            Err(e) => return self.refuse(e, tx),
        };
        let missing = left_out(missing);
        let name = self.project().name.replace(['/', ':'], "-");
        let options = FileDialogOptions {
            title: "Export as Canvas".into(),
            file_name: Some(format!("{name}.tablescanvas")),
            filters: vec![("Tables Canvas".into(), vec!["tablescanvas".into()])],
            ..Default::default()
        };
        tx.save_file(options, move |s: &mut Self, picked, tx| match picked {
            Ok(Some(path)) if write_chosen(&path, &bytes).is_ok() => s.say(
                format!(
                    "Exported {}.{missing}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ),
                tx,
            ),
            Ok(Some(_)) => s.refuse("Couldn’t save the file. Check the destination.", tx),
            Ok(None) => {}
            Err(_) => s.refuse("Couldn’t open the save dialog.", tx),
        });
    }

    pub(super) fn choose_files(&mut self, tx: &mut Tx) {
        let kinds = CSV.map(Into::into).to_vec();
        let options = FileDialogOptions {
            title: "Import CSV".into(),
            filters: vec![("Tables".into(), kinds)],
            ..Default::default()
        };
        tx.open_files(options, |s: &mut Self, picked, tx| match picked {
            Ok(Some(paths)) => s.receive_files(&paths, None, tx),
            Ok(None) => {}
            Err(_) => s.refuse("Couldn’t open the file picker.", tx),
        });
    }

    pub(super) fn workbook_bytes(path: &Path, canvas: bool) -> Result<Vec<u8>, &'static str> {
        const UNREADABLE: &str = "Check that it is still there and that you may open it.";
        let (max, large) = if canvas {
            let max = document::MOST as u64;
            (max, "Canvas files must be smaller than 512 MB.")
        } else {
            (64 << 20, "Excel workbooks must be smaller than 64 MB.")
        };
        let meta = std::fs::metadata(path).map_err(|_| UNREADABLE)?;
        if !meta.is_file() {
            return Err(UNREADABLE);
        }
        if meta.len() > max {
            return Err(large);
        }
        let mut bytes = vec![];
        std::fs::File::open(path)
            .map_err(|_| UNREADABLE)?
            .take(max + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| UNREADABLE)?;
        if bytes.len() as u64 > max {
            return Err(large);
        }
        Ok(bytes)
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
        self.deselect_chart(tx);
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
            Ok(Some(path)) if write_chosen(&path, contents.as_bytes()).is_ok() => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                s.say(format!("Exported {name}."), tx);
            }
            Ok(Some(_)) => s.refuse("Couldn’t save the file. Check the destination.", tx),
            Ok(None) => {}
            Err(_) => s.refuse("Couldn’t open the save dialog.", tx),
        });
    }
}
