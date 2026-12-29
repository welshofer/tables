//! The summary row above each group, with its name and what sums up its columns. The mouse and the
//! keyboard collapse and expand a group there.

use super::super::sidebar::{COLLAPSED, EXPANDED};
use super::super::view::{CELL_H, GUTTER, alignment};
use super::super::{Canvas, Table, count};
use super::{Group, Part, Show, Sum};
use crate::engine::{HAlign, Pos, Style, Value, col_name};
use crate::grid::{arrow, squeeze};
use crate::theme::{Theme, font, icons, styled_font, styled_width};
use rune::{Align, Cursor, El, Key, KeyEvent, Mods, PopupAnchor, PopupItem, PopupMenu, Tx};
use rune::{el, icon, text};
use std::ops::Range;

/// How much further in the name of a group is for each level.
const INDENT: f32 = 14.0;

/// Where the summary row of a group is drawn.
pub(in crate::canvas) struct Line {
    pub(in crate::canvas) group: usize,
    /// The first row of the group.
    pub(in crate::canvas) row: u32,
    pub(in crate::canvas) y: f32,
}

impl Table {
    /// What the arrow keys go to from a row, or from a summary row.
    fn next_to(&self, is: impl Fn(Part) -> bool, down: bool) -> Option<Part> {
        let parts = self.parts();
        let at = parts.iter().position(|(part, ..)| is(*part))?;
        let next = if down { at + 1 } else { at.checked_sub(1)? };
        parts.get(next).map(|(part, ..)| *part)
    }
}

fn bold() -> Style {
    Style {
        bold: true,
        ..Style::default()
    }
}

impl Sum {
    /// What fits into this width. As in a cell, no digits get lost where nobody would notice.
    fn fitting(&self, room: f32) -> String {
        let style = bold();
        let width = |shown: &str| styled_width(shown, &style);
        match self.value {
            Value::Num(n) if width(&self.shown) > room => {
                squeeze(n, self.look.format, self.look.decimals, room, width)
            }
            _ => self.shown.clone(),
        }
    }
}

/// A part of a summary row on paper: where its column is, how far its text may go, and what it is.
pub(in crate::canvas) struct Printed {
    pub(in crate::canvas) x: f32,
    pub(in crate::canvas) w: f32,
    pub(in crate::canvas) inset: f32,
    pub(in crate::canvas) room: f32,
    pub(in crate::canvas) text: String,
    pub(in crate::canvas) right: bool,
    pub(in crate::canvas) shade: f32,
}

impl Table {
    pub(in crate::canvas) fn printed_summary(&self, n: usize) -> Vec<Printed> {
        let group = &self.sections.list[n];
        let columns: Vec<_> = self.visible_cols().collect();
        let free = |c: &&u32| **c == columns[0] || !group.sums.contains_key(c);
        let free = columns
            .iter()
            .take_while(free)
            .map(|c| self.width(*c))
            .sum();
        let part = |(place, &c): (usize, &u32)| {
            let w = self.width(c);
            let sum = group.sums.get(&c).filter(|_| place > 0);
            let align = self.sheet.style(Pos::new(c, group.rows.start)).align;
            Printed {
                x: GUTTER + self.x(c),
                w,
                inset: if place == 0 {
                    INDENT * group.level as f32
                } else {
                    0.0
                },
                room: if place == 0 { free } else { w },
                text: match (place, sum) {
                    (0, _) => format!("{} ({})", group.name, group.count),
                    (_, Some(sum)) => sum.fitting(w - 6.0),
                    _ => String::new(),
                },
                right: sum.is_some_and(|sum| alignment(align, &sum.value) == HAlign::Right),
                shade: [0.88, 0.93, 0.97][group.level.min(2)],
            }
        };
        columns.iter().enumerate().map(part).collect()
    }
}

fn key(i: usize, group: usize) -> String {
    format!("table-{i}-group-{group}")
}

fn sum_key(i: usize, group: usize, col: u32) -> String {
    format!("{}-{}", key(i, group), col_name(col))
}

/// A summary row in the pane with these columns.
pub(in crate::canvas) fn row(
    s: &Canvas,
    i: usize,
    t: &Theme,
    line: &Line,
    columns: &[(u32, f32, f32)],
    pane: Range<u32>,
) -> El {
    let table = &s.project().tables[i];
    let group = &table.sections.list[line.group];
    let look = table.design.palette(t, table.tint);
    let gap = if table.gridlines { 1.0 } else { 0.0 };
    let columns: Vec<_> = columns.iter().filter(|(c, ..)| pane.contains(c)).collect();
    let end = columns.iter().map(|(_, x, w)| x + w).fold(GUTTER, f32::max);
    let start = if pane.start == 0 { GUTTER } else { 0.0 };
    let band = el()
        .absolute(start, 0.0)
        .size((end - start - gap).max(0.0), CELL_H - gap)
        .fill(look.summary(t, group.level))
        .inert();
    let mut row = el()
        .key(format!("table-{i}-summary-{}-{}", line.group, pane.start))
        .role("row")
        .absolute(0.0, line.y)
        .size(end, CELL_H)
        .child(band);
    if pane.start == 0 {
        let edge = el().absolute(0.0, 0.0).size(GUTTER - 1.0, CELL_H - 1.0);
        row = row.child(edge.fill(t.header).inert());
    }
    let first = table.first_col();
    let name = pane.contains(&first).then(|| {
        let x = GUTTER + table.x(first);
        // It runs on over columns without anything to read.
        let free = |(c, ..): &&&(u32, f32, f32)| *c == first || !group.sums.contains_key(c);
        let room = columns.iter().take_while(free).map(|(_, x, w)| x + w);
        let room = room.fold(x + table.width(first), f32::max) - x;
        let at = [x, table.width(first) - gap, room];
        name(i, t, (line.group, group), at)
    });
    let (toggle, label) = name.unzip();
    let sums = columns
        .iter()
        .filter(|(c, ..)| *c != first)
        .map(|&&(c, x, w)| {
            let at = [x, w - gap, CELL_H - gap];
            sum(s, i, t, (line.group, group), c, at)
        });
    row.children(toggle)
        .children(sums)
        .children(label.into_iter().flatten())
}

/// What collapses and expands the group, and the triangle and the name over it.
fn name(i: usize, t: &Theme, (n, group): (usize, &Group), [x, w, room]: [f32; 3]) -> (El, [El; 2]) {
    let (glyph, action) = match group.collapsed {
        true => (&COLLAPSED, "Expand"),
        false => (&EXPANDED, "Collapse"),
    };
    let inset = 7.0 + INDENT * group.level as f32;
    let h = CELL_H - 1.0;
    let said = format!("{}, {}", group.name, count(group.count as usize, "row"));
    let help = format!("{action} this group. Option-click for all groups of its level.");
    let rows = group.count.to_string();
    // Where both have no room, the name matters more.
    let long = room - inset - 25.0;
    let width = styled_width(&group.name, &bold());
    let counted = width + 7.0 + styled_width(&rows, &Style::default()) <= long;
    let toggle = el()
        .key(key(i, n))
        .role("button")
        .label(said.clone())
        .help(match counted {
            true => help,
            false => format!("{said}\n\n{help}"),
        })
        .expanded(!group.collapsed)
        .focusable(true)
        .focus_ring(2.0, -2.0, t.accent)
        .preserve_focus_on_press(true)
        .absolute(x, 0.0)
        .size(w, h)
        .cursor(Cursor::Pointer)
        .hover(t.hover)
        .press(t.press)
        .on_press(move |s: &mut Canvas, tx: &mut Tx| {
            if s.free(tx) {
                s.toggle_group(i, n, tx.mods().alt, tx);
            }
        })
        .on_key(move |s: &mut Canvas, ev, tx| s.summary_key(i, n, None, ev, tx))
        .on_secondary_press(move |s: &mut Canvas, at, tx| s.group_menu(i, n, at, tx));
    let mark = icon(glyph, 10.0).color(t.secondary);
    let mark = mark.absolute(x + inset, (h - 10.0) / 2.0).inert();
    let label = text(group.name.clone())
        .font(font(13.0, 650.0))
        .color(t.text)
        .truncate_fade()
        .shrink();
    let rows = text(rows).font(font(11.5, 500.0)).color(t.secondary);
    let label = rune::row()
        .absolute(x + inset + 16.0, 0.0)
        .size(long.max(0.0), h)
        .items_center()
        .gap(7.0)
        .child(label)
        .children(counted.then_some(rows))
        .inert();
    (toggle, [mark, label])
}

/// What sums up a column. A click chooses something else.
fn sum(
    s: &Canvas,
    i: usize,
    t: &Theme,
    (n, group): (usize, &Group),
    col: u32,
    [x, w, h]: [f32; 3],
) -> El {
    let p = s.project();
    let table = &p.tables[i];
    let show = table.categories.levels[group.level].sums.get(&col);
    let title = table.field(&p.results, i, col);
    let own = sum_key(i, n, col);
    let sum = group.sums.get(&col);
    let said = match (show, sum) {
        (Some(show), Some(sum)) if sum.shown.is_empty() => format!("{}, blank", show.name()),
        (Some(show), Some(sum)) => format!("{} {}", show.name(), sum.shown),
        _ => "no summary".into(),
    };
    let help = match show {
        Some(show) => format!(
            "{} of {title}. Click to choose another summary.",
            show.name()
        ),
        None => format!("Choose a summary for {title}."),
    };
    let shown = sum.map(|sum| sum.fitting(w - 17.0)).unwrap_or_default();
    let chevron = (styled_width(&shown, &bold()) <= w - 26.0).then(|| {
        icon(&icons::CHEVRON, 11.0)
            .color(t.muted)
            .absolute(4.0, (h - 11.0) / 2.0)
            .group_opacity(0.0, 1.0)
            .inert()
    });
    let cell = el()
        .key(own.clone())
        .role("button")
        .label(format!("{}, {title}, {said}", group.name))
        .help(help)
        .focusable(true)
        .focus_ring(2.0, -2.0, t.accent)
        .preserve_focus_on_press(true)
        .absolute(x, 0.0)
        .size(w, h)
        .cursor(Cursor::Pointer)
        .hover_group()
        .hover(t.hover)
        .press(t.press)
        .children(chevron)
        .on_press({
            let own = own.clone();
            move |s: &mut Canvas, tx: &mut Tx| {
                if s.free(tx) {
                    s.choose_summary(i, n, col, &own, tx);
                }
            }
        })
        .on_key(move |s: &mut Canvas, ev, tx| s.summary_key(i, n, Some(col), ev, tx))
        .on_secondary_press(move |s: &mut Canvas, at, tx| s.group_menu(i, n, at, tx));
    let Some(sum) = sum else { return cell };
    let own = table.sheet.style(Pos::new(col, group.rows.start)).align;
    let value = text(shown)
        .font(styled_font(&bold()))
        .color(match sum.value {
            Value::Err(_) => t.danger,
            _ => t.text,
        })
        .truncate_fade()
        .align(match alignment(own, &sum.value) {
            HAlign::Left => Align::Start,
            HAlign::Center => Align::Center,
            HAlign::Right => Align::End,
        })
        .align_y(Align::Center);
    cell.child(value.absolute(0.0, 0.0).size(w, h).px(9.0).inert())
}

impl Canvas {
    /// Goes from the active cell to the summary row that is next to it, if there is one.
    pub(in crate::canvas) fn step_to_summary(&mut self, down: bool, tx: &mut Tx) -> bool {
        let p = self.project_mut();
        let (i, at) = p.active;
        let own = |part| matches!(part, Part::Row(row) if row == at.row);
        let Some(Part::Summary(n, _)) = p.tables[i].next_to(own, down) else {
            return false;
        };
        p.far = None;
        self.focus_summary(i, n, tx);
        true
    }

    /// Whether someone can press a summary row now. A name they were typing is finished then.
    fn free(&mut self, tx: &mut Tx) -> bool {
        if self.renaming.is_some() {
            self.end_rename(true);
            tx.blur();
        }
        !self.busy() && !self.pressing
    }

    fn focus_summary(&mut self, i: usize, n: usize, tx: &mut Tx) {
        self.keep_summary_in_view(i, n);
        tx.focus(key(i, n), true);
        tx.instant();
    }

    /// The keys of a summary row: what an outline does with them, and on to what is next to it.
    fn summary_key(
        &mut self,
        i: usize,
        n: usize,
        col: Option<u32>,
        ev: &KeyEvent,
        tx: &mut Tx,
    ) -> bool {
        if self.busy() || self.pressing {
            return false;
        }
        let own = col.map_or_else(|| key(i, n), |col| sum_key(i, n, col));
        if ev.key == Key::ContextMenu || ev.key == Key::Function(10) && ev.mods.shift {
            self.group_menu(i, n, own, tx);
            return true;
        }
        let all = ev.mods == Mods::ALT;
        if !all && ev.mods != Mods::default() {
            return false;
        }
        let press = ev.key == Key::Enter || matches!(&ev.key, Key::Text(text) if text == " ");
        match (&ev.key, col) {
            (Key::Left | Key::Right, _) => {
                let group = self.project().tables[i].sections.list.get(n);
                let expanded = group.is_some_and(|group| !group.collapsed);
                let collapse = ev.key == Key::Left;
                if all || expanded == collapse {
                    self.set_group(i, n, collapse, all, tx);
                }
            }
            (_, None) if press => self.toggle_group(i, n, all, tx),
            (_, Some(col)) if press => self.choose_summary(i, n, col, &own, tx),
            (Key::Up | Key::Down, _) if !all => self.leave_summary(i, n, ev.key == Key::Down, tx),
            (Key::Escape, _) => {
                tx.blur();
                tx.instant();
            }
            _ => return arrow(&ev.key).is_some(),
        }
        true
    }

    fn leave_summary(&mut self, i: usize, n: usize, down: bool, tx: &mut Tx) {
        let own = |part| matches!(part, Part::Summary(other, _) if other == n);
        match self.project().tables[i].next_to(own, down) {
            Some(Part::Summary(n, _)) => self.focus_summary(i, n, tx),
            Some(Part::Row(row)) => {
                let p = self.project_mut();
                if p.active.0 != i {
                    p.active = (i, p.tables[i].first_cell());
                }
                self.travel(false, |_, at| Pos::new(at.col, row));
                tx.blur();
                tx.instant();
            }
            None => {}
        }
    }

    fn choose_summary(&mut self, i: usize, n: usize, col: u32, own: &str, tx: &mut Tx) {
        if self.refuse_locked(self.project().tables[i].locked, tx) {
            return;
        }
        let p = self.project();
        let Some(level) = p.tables[i].sections.list.get(n).map(|group| group.level) else {
            return;
        };
        let now = p.tables[i].categories.levels[level].sums.get(&col).copied();
        let none = PopupItem::new("none", "None").checked(now.is_none());
        let menu =
            Show::ALL
                .into_iter()
                .fold(PopupMenu::new().item(none).separator(), |menu, show| {
                    let item = PopupItem::new(show.name(), show.name());
                    let item = item.enabled(now == Some(show) || p.sums_up(i, col, show));
                    menu.item(item.checked(now == Some(show)))
                });
        let was = self.opened_groups(i);
        tx.popup_menu(menu, own, move |s: &mut Canvas, chosen, tx| {
            let Some(chosen) = chosen else { return };
            if let Some(i) = s.still_grouped(&was, tx) {
                let show = Show::ALL.into_iter().find(|show| show.name() == chosen);
                s.summarize(i, level, col, show, tx);
            }
        });
    }

    fn group_menu(&mut self, i: usize, n: usize, at: impl Into<PopupAnchor>, tx: &mut Tx) {
        let p = self.project();
        let t = &p.tables[i];
        let Some(group) = t.sections.list.get(n) else {
            return;
        };
        let title = p.category_title(i, t.categories.levels[group.level].col);
        let (level, path, expanded) = (group.level, group.path.clone(), !group.collapsed);
        let own = match expanded {
            true => "Collapse Group",
            false => "Expand Group",
        };
        let open = t.sections.list.iter().any(|group| !group.collapsed);
        let shut = t.sections.list.iter().any(|group| group.collapsed);
        let menu = PopupMenu::new()
            .item(PopupItem::new("toggle", own))
            .separator()
            .item(PopupItem::new("collapse", "Collapse All Groups").enabled(open))
            .item(PopupItem::new("expand", "Expand All Groups").enabled(shut))
            .separator()
            .item(PopupItem::new(
                "remove",
                format!("Remove Category for {title}"),
            ));
        let was = self.opened_groups(i);
        tx.popup_menu(menu, at, move |s: &mut Canvas, id, tx| {
            let Some(id) = id else { return };
            let Some(i) = s.still_grouped(&was, tx) else {
                return;
            };
            let one = |group: &Group| group.path == path;
            match id {
                "toggle" => s.collapse_groups(i, expanded, own, one, tx),
                "collapse" => s.collapse_groups(i, true, "Collapse All Groups", |_| true, tx),
                "expand" => s.collapse_groups(i, false, "Expand All Groups", |_| true, tx),
                _ => s.remove_category(i, level, tx),
            }
        });
    }
}
