//! What isn't the same here and in Google, cell by cell, and which rows and columns changed places.
//! Take Google's version, or send this one.

use super::merge::{Content, Names, Renames, alike, cells, note, noted, renamed};
use super::order;
use super::send::{Change, Outgoing};
use super::{Snapshot, Tab, import::Import, panel::button};
use crate::canvas::{Canvas, Project, count};
use crate::engine::{Cell, Pos};
use crate::theme::{Theme, font, icons};
use crate::ui;
use rune::{Cursor, El, GrowthSpec, ScrollSpec, Tx, col, el, row, text};
use rune_kit::ScrollBar;
use std::collections::{BTreeSet, HashSet};
use std::ops::Range;
use uuid::Uuid;

const HEIGHT: f32 = 34.0;

pub(super) struct Difference {
    table: Uuid,
    /// It is about the order of columns, or of rows, and not about a cell. This is the first one
    /// that has another place.
    pub(super) order: Option<bool>,
    pub(super) at: Pos,
    /// Google's version, in this canvas's names.
    google: Cell,
    pub(super) clash: bool,
    /// Google works this cell out with something this app can't, so it can change by itself.
    pub(super) calculated: bool,
    /// What sending this version would change in Google, if it can be sent.
    pub(super) change: Option<Change>,
}

impl Project {
    /// Compares this canvas with the copy both sides last agreed on. Clashes come first, but after
    /// the order of rows and columns, as each cell is where it is here.
    pub(super) fn google_differences(&self, clashes: &[(Uuid, Pos)]) -> Vec<Difference> {
        let link = self.google.as_ref();
        let Some(base) = link.and_then(|link| link.baseline.as_ref()) else {
            return vec![];
        };
        let clashes: HashSet<_> = clashes.iter().copied().collect();
        let turns = self.google_turns();
        let known = &order::here(&base.snapshot.tables, &turns);
        let called = Names::new(&self.tables, known, known);
        let here = Snapshot::capture(self);
        let blank = Content::default();
        let mut out = Vec::new();
        for t in &self.tables {
            let find = |tabs: &'_ [Tab]| tabs.iter().position(|tab| tab.id == t.id);
            let (Some(ours), Some(theirs)) = (find(&here.tables), find(known)) else {
                continue;
            };
            let turned = turns.iter().find(|turned| turned.table == t.id);
            let moved = |cols: bool| turned.and_then(|t| t.reach(cols)).map(|(n, _)| (cols, n));
            for (cols, n) in [true, false].into_iter().filter_map(moved) {
                out.push(Difference {
                    table: t.id,
                    order: Some(cols),
                    at: if cols { Pos::new(n, 0) } else { Pos::new(0, n) },
                    google: Cell::default(),
                    clash: false,
                    calculated: false,
                    change: None,
                });
            }
            let sides = [&here.tables[ours], &known[theirs]];
            let ours = cells(sides[0], &called.here);
            let (cols, rows) = (sides[1].cols, sides[1].rows);
            let theirs = cells(sides[1], &Renames::new());
            let places = ours.keys().chain(theirs.keys()).copied();
            let places = places.chain(noted(&sides).into_iter().map(|at| (at.col, at.row)));
            // Read across, then down.
            let places: BTreeSet<_> = places.map(|(c, r)| (r, c)).collect();
            for (r, c) in places {
                let [h, g] = [&ours, &theirs].map(|cells| cells.get(&(c, r)).unwrap_or(&blank));
                let at = Pos::new(c, r);
                let [mine, theirs] = sides.map(|tab| note(tab, at).map(str::to_owned));
                let note = (mine != theirs).then(|| [theirs.clone(), mine]);
                if alike(h, g) && note.is_none() {
                    continue;
                }
                let (input, style) = renamed(&g.0, g.1, &called.local);
                let input = input.into();
                let (from, to) = (g.clone(), h.clone());
                let change = t.sheet_id.map(|tab| Change {
                    tab,
                    at: (c, r),
                    from,
                    to,
                    note,
                    again: false,
                });
                out.push(Difference {
                    table: t.id,
                    order: None,
                    at,
                    google: Cell {
                        input,
                        style,
                        note: theirs.map(Into::into),
                    },
                    clash: clashes.contains(&(t.id, at)),
                    calculated: false,
                    change: change.and_then(|mut change| {
                        // Google doesn't say what empty cells beyond its last value accept.
                        let empty = change.from.0.is_empty() && change.to.0.is_empty();
                        let fits = change.possible() && (!empty || (c < cols && r < rows));
                        if !fits {
                            // Its note can go there all the same.
                            change.to.clone_from(&change.from);
                        }
                        (fits || change.note.is_some()).then_some(change)
                    }),
                });
            }
        }
        out.sort_by_key(|d| (d.order.is_none(), !d.clash));
        out
    }

    pub(super) fn google_outgoing(&self) -> Option<Outgoing> {
        let seen = &self.google.as_ref()?.baseline.as_ref()?.snapshot;
        let gone = |tab: &&Tab| !self.tables.iter().any(|t| t.id == tab.id);
        let changes = self.google_differences(&[]).into_iter();
        let mut changes: Vec<_> = changes.filter_map(|d| d.change).collect();
        let turns = self.google_turns();
        changes.extend(self.google_again(&turns, &changes));
        Some(Outgoing {
            changes,
            deleted: seen.tables.iter().filter(gone).map(|t| t.id).collect(),
            seen: seen.clone(),
            new: None,
            turns,
        })
    }
}

impl Canvas {
    pub(in crate::canvas) fn google_compare(&mut self, clashes: &[(Uuid, Pos)], tx: &mut Tx) {
        self.end_rename(true);
        self.finish(true, tx);
        tx.blur();
        self.google.review = Some(self.project().google_differences(clashes));
        self.google.open = true;
        tx.instant();
    }

    // Only a download knows which cells Google calculates.
    pub(super) fn google_mark_calculated(&mut self, import: &Import) {
        let turns = self.project().google_turns();
        let notes = order::notes_here(&import.notes, &import.tabs, &turns);
        let tables = &self.projects[self.current].tables;
        for d in self.google.review.iter_mut().flatten() {
            let table = tables.iter().find(|t| t.id == d.table);
            let tab = table.and_then(|t| t.sheet_id);
            let i = import.tabs.iter().position(|t| t.sheet_id == tab);
            let cells = i.map(|i| &notes[i].calculated);
            // The look of such a cell can be sent.
            let looks = d.change.as_ref().is_some_and(|change| !change.content());
            d.calculated = !looks
                && d.order.is_none()
                && cells.is_some_and(|cells| cells.contains(&(d.at.col, d.at.row)));
        }
    }

    /// Puts rows or columns back where they are in Google. The cells in the list go along.
    fn google_take_order(&mut self, table: Uuid, cols: bool) {
        let p = self.project_mut();
        let turns = p.google_turns();
        let Some(turned) = turns.iter().find(|turned| turned.table == table) else {
            return;
        };
        let orders = turned.back.iter().filter(|order| order.cols == cols);
        let orders: Vec<_> = orders.copied().collect();
        let back = |(id, at): (Uuid, Pos)| match id == table {
            true => (id, order::cell(&orders, at)),
            false => (id, at),
        };
        p.google_put(table, &orders);
        p.recalculate();
        let review = self.google.review.take().unwrap_or_default();
        let some = |which: fn(&Difference) -> bool| {
            let cells = review.iter().filter(|d| d.order.is_none() && which(d));
            cells.map(|d| back((d.table, d.at))).collect::<Vec<_>>()
        };
        let (clashes, calculated) = (some(|d| d.clash), some(|d| d.calculated));
        let calculated: HashSet<_> = calculated.into_iter().collect();
        let mut review = self.project().google_differences(&clashes);
        for d in review.iter_mut().filter(|d| d.order.is_none()) {
            d.calculated = calculated.contains(&(d.table, d.at));
        }
        self.google.review = Some(review);
        self.history.reorder = true;
    }

    pub(super) fn google_take(&mut self, mut which: Range<usize>, tx: &mut Tx) {
        let Some(review) = &self.google.review else {
            return;
        };
        let all = which.len() == review.len();
        let orders = review[which.clone()].iter();
        let orders = orders.filter_map(|d| d.order.map(|cols| (d.table, cols)));
        let orders: Vec<_> = orders.collect();
        for (table, cols) in &orders {
            self.google_take_order(*table, *cols);
        }
        let review = self.google.review.get_or_insert_default();
        if !orders.is_empty() {
            // The list is another one now.
            which = 0..if all { review.len() } else { 0 };
        }
        let taken: Vec<_> = review.drain(which).collect();
        let mut left = Vec::new();
        let p = self.project_mut();
        let total = taken.len();
        for d in taken {
            let Some(i) = p.tables.iter().position(|t| t.id == d.table) else {
                continue;
            };
            // The table may have been made smaller since.
            let wider = (d.at.col + 1).saturating_sub(p.tables[i].cols);
            if wider > p.free_columns() {
                left.push(d);
                continue;
            }
            let t = &mut p.tables[i];
            t.cols += wider;
            t.rows = t.rows.max(d.at.row + 1);
            let mut cell = d.google;
            cell.style.borders = t.sheet.style(d.at).borders;
            t.sheet.put(d.at, cell);
        }
        p.recalculate();
        let cells = count(total - left.len(), "cell");
        let mut message = match (orders.len(), total) {
            (0, _) => format!("Took Google’s version of {cells}."),
            (_, 0) => "Took Google’s order.".into(),
            _ => format!("Took Google’s order and its version of {cells}."),
        };
        if !left.is_empty() {
            message += " This canvas has no room for the columns the others need.";
        }
        let review = self.google.review.as_mut().unwrap();
        review.append(&mut left);
        let done = review.is_empty();
        self.say(message, tx);
        if done {
            self.google_close(tx);
        }
    }

    fn google_show_cell(&mut self, i: usize, tx: &mut Tx) {
        let Some(d) = self.google.review.as_ref().and_then(|list| list.get(i)) else {
            return;
        };
        let (table, at, order) = (d.table, d.at, d.order);
        self.google_close(tx);
        if let Some(i) = self.project().tables.iter().position(|t| t.id == table) {
            self.jump_table(i, tx);
            let p = self.project_mut();
            p.active.1 = p.tables[i].clamp(at);
            let row = p.active.1.row;
            if !p.active_visible() {
                // Someone asked to see this row, so stop hiding it.
                _ = p.expand_to(i, row);
                if !p.tables[i].row_shown(row) {
                    p.tables[i].filter = None;
                }
                p.refresh_filters();
            }
            if let Some(cols) = order {
                let t = &self.project().tables[i];
                let last = Pos::new(t.cols - 1, t.rows - 1);
                let last = match cols {
                    true => Pos::new(at.col, last.row),
                    false => Pos::new(last.col, at.row),
                };
                let p = self.project_mut();
                p.far = Some(last);
                p.keep_heading(true);
            }
            self.reveal_cell(i, at);
        }
    }
}

fn versions(t: &Theme, [place, here, google]: [&str; 3], heading: bool) -> El {
    let cell = |value, width, strong| {
        text(value)
            .w(width)
            .truncate()
            .font(font(12.0, if strong { 600.0 } else { 400.0 }))
            .color(if heading { t.secondary } else { t.text })
    };
    row()
        .w_full()
        .h(HEIGHT)
        .px(10.0)
        .gap(10.0)
        .items_center()
        .child(cell(place, 124.0, true))
        .child(cell(here, 106.0, heading))
        .child(cell(google, 106.0, heading))
}

fn difference(s: &Canvas, t: &Theme, i: usize) -> El {
    let d = &s.google.review.as_ref().unwrap()[i];
    let table = s.project().tables.iter().find(|t| t.id == d.table).unwrap();
    let mine = table.sheet.input(d.at);
    let shown = |input: &str| if input.is_empty() { "Empty" } else { input }.to_owned();
    let place = match d.order {
        Some(true) => format!("Columns · {}", table.name),
        Some(false) => format!("Rows · {}", table.name),
        None => format!("{} · {}", d.at, table.name),
    };
    let notes = [table.sheet.note(d.at), d.google.note.as_deref()];
    let written =
        |note: Option<&str>| note.map_or("No note".into(), |note| format!("Note: {note}"));
    let (here, google) = match mine == &*d.google.input {
        _ if d.order.is_some() => ("New order".into(), "As before".into()),
        true if notes[0] != notes[1] => (written(notes[0]), written(notes[1])),
        true => (shown(mine), "Other formatting".into()),
        false => (shown(mine), shown(&d.google.input)),
    };
    let (tag, note) = match (d.calculated, d.clash) {
        _ if d.order.is_some() => (
            None,
            " Sending moves them there too, with everything in them.",
        ),
        (true, _) => (
            Some("Calculated"),
            " Google calculates this cell, so its value can change by itself.",
        ),
        (_, true) => (Some("Changed in both"), " Changed in both places."),
        _ if d.change.is_none() => (
            Some("Stays on this Mac"),
            " It can’t be sent: it is empty and below the last value, or its formula uses something Google Sheets doesn’t have.",
        ),
        _ => (None, ""),
    };
    let take = el()
        .key(format!("google-take-{i}"))
        .role("button")
        .label(format!("Use Google’s version of {place}"))
        .focusable(true)
        .h(24.0)
        .px(8.0)
        .center()
        .radius(6.0)
        .fill(t.field)
        .hover(t.hover)
        .press(t.press)
        .cursor(Cursor::Pointer)
        .child(text("Use Google’s").font(font(12.0, 550.0)).color(t.text))
        .on_press(move |s: &mut Canvas, tx: &mut Tx| s.google_take(i..i + 1, tx));
    versions(t, [&place, &here, &google], false)
        .role("button")
        .label(format!(
            "{place}. Here: {here}. In Google Sheets: {google}.{note}"
        ))
        .help(format!(
            "{place}\nHere: {here}\nIn Google Sheets: {google}\n{note}"
        ))
        .focusable(true)
        .radius(6.0)
        .hover(t.hover)
        .cursor(Cursor::Pointer)
        .child(el().grow(1.0))
        .children(tag.map(|tag| text(tag).font(font(11.5, 400.0)).color(t.secondary)))
        .child(take)
        .on_press(move |s: &mut Canvas, tx: &mut Tx| s.google_show_cell(i, tx))
}

pub(super) fn sheet(s: &Canvas, t: &Theme, review: &[Difference]) -> El {
    let clashes = review.iter().filter(|d| d.clash).count();
    let orders = review.iter().filter(|d| d.order.is_some()).count();
    let cells = |n| match n {
        1 => "1 cell is".into(),
        n => format!("{n} cells are"),
    };
    let intro = match (review.len() - orders, clashes) {
        (0, _) if orders > 0 => {
            "Some rows or columns have another place here since the last update.".into()
        }
        (0, _) => "Every cell with a tab in Google Sheets matches the last update.".into(),
        (n, 0) => format!("{} different here since the last update.", cells(n)),
        (n, 1) => format!(
            "{} different here. One changed in both places, and this canvas has your version.",
            cells(n)
        ),
        (n, m) => format!(
            "{} different here. {m} changed in both places, and this canvas has your versions.",
            cells(n)
        ),
    };
    let intro = match orders > 0 && review.len() > orders {
        true => format!("{intro} Some rows or columns have another place, too."),
        false => intro,
    };
    let p = s.project();
    let known = p.google.as_ref().and_then(|link| link.baseline.as_ref());
    let known = known.map_or(&[][..], |base| &base.snapshot.tables);
    // The cells of a pivot table are worked out here and never go there.
    let only = p.tables.iter().filter(|t| t.pivot.is_none());
    let only = only.filter(|t| !known.iter().any(|tab| tab.id == t.id));
    let only: Vec<_> = only.map(|t| format!("“{}”", t.name)).collect();
    let intro = match only.len() {
        0 => intro,
        1 => format!(
            "{intro} {} has no tab there yet. To add one, select it and choose File → Add Table to Google Sheets.",
            only[0]
        ),
        n => format!(
            "{intro} {n} tables have no tab there yet. To add one, select it and choose File → Add Table to Google Sheets."
        ),
    };
    let theme = *t;
    let rows = col().w_full().growth(GrowthSpec::default()).virtual_rows(
        review.len(),
        HEIGHT,
        |_: &Canvas, i| format!("google-difference-{i}").into(),
        move |s: &Canvas, i| difference(s, &theme, i),
    );
    let list = col()
        .key("google-differences")
        .role("list")
        .label("Cells that are different in Google Sheets")
        .w_full()
        .h((review.len() as f32 * HEIGHT).min(s.window.1 - 246.0))
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(rows)
        .scroll_bar(&ui::kit(t));
    let title = text("Compare with Google Sheets");
    let header = row()
        .w_full()
        .items_center()
        .child(title.font(font(15.0, 600.0)).color(t.text).grow(1.0))
        .child(
            ui::icon_button(t, "google-close", "Close", &icons::CLOSE, false)
                .on_press(Canvas::google_close),
        );
    let intro = text(intro).key("google-status").role("status");
    let mut panel = col()
        .key("google-panel")
        .role("dialog")
        .label("Compare with Google Sheets")
        .modal_tx(true, Canvas::google_close)
        .w(640.0)
        .padding(18.0)
        .gap(12.0)
        .radius(12.0)
        .fill(t.panel)
        .border(1.0, t.edge)
        .shadow(8.0, 28.0, t.shadow)
        .child(header)
        .child(intro.w_full().wrap().font(font(13.0, 400.0)).color(t.muted));
    let mut actions = row().w_full().gap(8.0).justify_end();
    if !review.is_empty() {
        let all = review.len();
        let table = col().w_full().py(4.0).radius(8.0).border(1.0, t.edge);
        let headings = ["Cell", "Here", "In Google Sheets"];
        panel = panel.child(table.child(versions(t, headings, true)).child(list));
        actions = actions
            .child(
                button(t, "google-take-all", "Use Google’s for All", false)
                    .on_press(move |s: &mut Canvas, tx: &mut Tx| s.google_take(0..all, tx)),
            )
            .child(el().grow(1.0));
    }
    let sendable = |d: &&Difference| d.change.is_some() && !d.calculated;
    let sendable = review.iter().filter(sendable).count();
    if sendable + orders > 0 {
        let cells = count(sendable, "Cell");
        let label = match (orders, sendable) {
            (0, _) => format!("Send {cells}"),
            (_, 0) => "Send New Order".into(),
            _ => format!("Send New Order and {cells}"),
        };
        let help = "Changes this in Google Sheets for everyone who uses the spreadsheet";
        let send = button(t, "google-send", &label, false).help(help);
        actions = actions.child(send.on_press(Canvas::google_send));
    }
    // Return keeps everything as it is. Sending takes a click.
    let done = button(t, "google-keep", "Done", true);
    panel.child(actions.child(done.autofocus().on_press(Canvas::google_close)))
}
