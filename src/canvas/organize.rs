//! The second page of the inspector, as in Numbers: which rows a table shows, and cells that stand
//! out by themselves.

use super::filters::Keep;
use super::rules::{self, Draft, Test, finish, remove, small};
use super::{Canvas, categories};
use crate::engine::Pos;
use crate::theme::{Theme, font};
use crate::ui;
use rune::{Color, Cursor, El, PopupItem, PopupMenu, Tx, col, el, row, text};
use rune_kit::Checkbox;
use std::collections::BTreeSet;

/// So many values of a column get a checkbox.
const MOST: usize = 100;

pub(super) fn tabs(s: &Canvas, t: &Theme) -> El {
    let tab = |key: &'static str, label: &'static str, second: bool| {
        let on = s.organizing == second;
        let (ink, weight) = if on {
            (t.text, 600.0)
        } else {
            (t.muted, 500.0)
        };
        el().key(key)
            .role("radio")
            .label(label)
            .checked(on)
            .focusable(true)
            .grow(1.0)
            .h(24.0)
            .center()
            .radius(5.0)
            .fill(if on { t.bg } else { Color::TRANSPARENT })
            .cursor(Cursor::Pointer)
            .child(text(label).font(font(12.0, weight)).color(ink))
            .on_press(move |s: &mut Canvas, tx: &mut Tx| {
                s.organizing = second;
                tx.instant();
            })
    };
    row()
        .w_full()
        .h(28.0)
        .px(2.0)
        .gap(2.0)
        .items_center()
        .radius(7.0)
        .fill(t.field)
        .child(tab("tab-format", "Format", false))
        .child(tab("tab-organize", "Organize", true))
}

impl Canvas {
    /// Opens the page at the filter of a column, or of the active one.
    pub(super) fn show_filter(&mut self, column: Option<u32>, tx: &mut Tx) {
        self.finish(true, tx);
        (self.inspector, self.organizing) = (true, true);
        let p = self.project_mut();
        let i = p.active.0;
        let column = column.filter(|&c| c < p.tables[i].cols && c != p.active.1.col);
        if let Some(column) = column {
            // A cell that goes over several columns would stand for another one.
            let (t, here) = (&p.tables[i], p.active.1.row);
            let mut rows = std::iter::once(here).chain(t.visible_rows());
            let row = rows.find(|&row| !t.is_covered(Pos::new(column, row)));
            p.active.1 = Pos::new(column, row.unwrap_or(here));
            p.far = None;
        }
        let on = (p.tables[i].filter.as_ref()).and_then(|f| f.on(p.active.1.col));
        self.sift = match on {
            Some(Keep::Rule(test, values)) => Draft::of(*test, values),
            _ => Draft::of(Test::Contains, &[]),
        };
        self.changed();
        tx.scroll_into_view("filter-test");
        self.sift.focus("filter", tx);
        tx.instant();
    }

    /// Opens the page at the columns to sort by, starting with the active one.
    pub(super) fn show_sort(&mut self, tx: &mut Tx) {
        self.finish(true, tx);
        (self.inspector, self.organizing) = (true, true);
        let p = self.project_mut();
        let (i, at) = p.active;
        if p.tables[i].sort_keys().next().is_none() {
            p.tables[i].sort.push((at.col, false));
        }
        self.changed();
        tx.scroll_into_view("sort-now");
        tx.instant();
    }

    fn change_sort(&mut self, change: impl FnOnce(&mut Vec<(u32, bool)>), tx: &mut Tx) {
        self.finish(true, tx);
        if self.is_fixed(tx) {
            return;
        }
        self.notice = None;
        let p = self.project_mut();
        change(&mut p.tables[p.active.0].sort);
        self.changed();
        tx.instant();
    }

    fn sort_now(&mut self, tx: &mut Tx) {
        self.finish(true, tx);
        self.notice = self.project_mut().sort_table().err();
        if let Some(message) = self.notice {
            tx.announce(message, rune::LiveRegion::Assertive);
        }
        self.changed();
        tx.instant();
    }

    fn filter_rows(&mut self, i: usize, column: u32, keep: Option<Keep>, tx: &mut Tx) {
        self.finish(true, tx);
        if self.is_fixed(tx) {
            return;
        }
        self.notice = None;
        self.project_mut().keep_rows(i, column, keep);
        self.changed();
        tx.instant();
    }

    fn filter_values(&mut self, i: usize, column: u32, keep: Option<Keep>, tx: &mut Tx) {
        if self.project().tables[i]
            .filter
            .as_ref()
            .and_then(|f| f.on(column))
            .is_some_and(|keep| matches!(keep, Keep::Rule(test, _) if test.population()))
        {
            self.notice = Some("Clear this rule before choosing individual values.");
            return;
        }
        self.filter_rows(i, column, keep, tx);
    }

    fn add_filter(&mut self, tx: &mut Tx) {
        let (i, at) = self.project().active;
        match self.sift.read() {
            Ok((test, values)) => {
                let keep = Keep::Rule(test, values);
                self.filter_rows(i, at.col, Some(keep.clone()), tx);
                if self.project().tables[i]
                    .filter
                    .as_ref()
                    .and_then(|f| f.on(at.col))
                    == Some(&keep)
                {
                    self.sift.applied();
                    tx.scroll_into_view("filter-add");
                    tx.focus("filter-add", true);
                }
            }
            Err(missing) => self.notice = Some(missing),
        }
    }
}

pub(super) fn page(s: &Canvas, t: &Theme) -> El {
    let section = |label: &str| {
        text(label.to_owned())
            .role("heading")
            .font(font(12.0, 550.0))
            .color(t.muted)
    };
    let rule = || el().w_full().h(1.0).my(8.0).fill(t.edge);
    col()
        .w_full()
        .gap(8.0)
        .child(categories::section(s, t))
        .child(rule())
        .child(sort(s, t))
        .child(rule())
        .child(filter(s, t))
        .child(rule())
        .child(section("Highlight Cells"))
        .child(rules::section(s, t))
}

/// The columns a table is sorted by.
fn sort(s: &Canvas, t: &Theme) -> El {
    let p = s.project();
    let i = p.active.0;
    let columns = p.tables[i].sort_keys().map(|(n, (col, down))| {
        let title = p.column_title(i, col);
        let name = if n == 0 { "Sort by" } else { "then by" };
        let way = if down { "Descending" } else { "Ascending" };
        let turn = row()
            .key(format!("sort-way-{n}"))
            .role("button")
            .focusable(true)
            .label(format!("{title}: {way}"))
            .help(if down {
                "From Z to A, largest first"
            } else {
                "From A to Z, smallest first"
            })
            .h(24.0)
            .px(5.0)
            .items_center()
            .radius(4.0)
            .hover(t.hover)
            .press(t.press)
            .cursor(Cursor::Pointer)
            .child(small(way.into(), t.accent))
            .on_press(move |s: &mut Canvas, tx: &mut Tx| {
                s.change_sort(|by| by[n].1 = !by[n].1, tx);
            });
        let remove = remove(
            t,
            format!("sort-remove-{n}"),
            &format!("{title} from the sort"),
            t.muted,
        )
        .on_press(move |s: &mut Canvas, tx: &mut Tx| {
            s.change_sort(|by| _ = by.remove(n), tx);
        });
        row()
            .key(format!("sort-by-{n}"))
            .help(format!("{name} {title}"))
            .w_full()
            .h(26.0)
            .pl(8.0)
            .pr(3.0)
            .items_center()
            .radius(6.0)
            .fill(t.field)
            .child(small(title, t.text).grow(1.0))
            .child(turn)
            .child(remove)
    });
    let add = el()
        .key("sort-add")
        .role("button")
        .focusable(true)
        .label("Add Sort Column")
        .h(24.0)
        .center()
        .cursor(Cursor::Pointer)
        .child(text("Add Column").font(font(12.0, 500.0)).color(t.accent))
        .on_press(|s: &mut Canvas, tx: &mut Tx| {
            let p = s.project();
            let t = &p.tables[p.active.0];
            let free = (0..t.cols).filter(|c| !t.sort.iter().any(|(by, _)| by == c));
            let menu = free.fold(PopupMenu::new(), |menu, c| {
                menu.item(PopupItem::new(c.to_string(), p.column_title(p.active.0, c)))
            });
            tx.popup_menu(menu, "sort-add", |s: &mut Canvas, id, tx| {
                if let Some(col) = id.and_then(|id| id.parse().ok()) {
                    s.change_sort(|by| by.push((col, false)), tx);
                }
            });
        });
    let ready = p.tables[i].sort_keys().next().is_some() && p.all_rows().is_some();
    let now = finish(t, "sort-now", "Sort Now");
    let now = match ready {
        true => now.on_press(Canvas::sort_now),
        false => now.disabled(true).opacity(0.45),
    };
    let title = text("Sort Rows").font(font(12.0, 550.0)).color(t.muted);
    col()
        .w_full()
        .gap(6.0)
        .child(
            row()
                .w_full()
                .items_center()
                .child(title.grow(1.0))
                .child(add),
        )
        .children(columns)
        .child(now)
}

/// The filters of a table, and the one for the active column.
fn filter(s: &Canvas, t: &Theme) -> El {
    let p = s.project();
    let (i, column) = (p.active.0, p.active.1.col);
    let filter = p.tables[i].filter.as_ref();
    let section = |label: String| {
        let label = text(label)
            .role("heading")
            .font(font(12.0, 550.0))
            .color(t.muted);
        label.truncate()
    };
    let held = filter.into_iter().flat_map(|f| f.columns());
    let held = held.map(|(c, keep)| {
        let (c, title) = (*c, p.column_title(i, *c));
        let what = format!("{title}: {}", keep.describe());
        let remove = remove(
            t,
            format!("filter-remove-{c}"),
            &format!("filter of {title}"),
            t.muted,
        )
        .on_press(move |s: &mut Canvas, tx: &mut Tx| s.filter_rows(i, c, None, tx));
        row()
            .key(format!("filter-on-{c}"))
            .help(what.clone())
            .w_full()
            .h(26.0)
            .pl(8.0)
            .pr(3.0)
            .items_center()
            .radius(6.0)
            .fill(t.accent.alpha(0.13))
            .child(small(what, t.text).grow(1.0))
            .child(remove)
    });
    let of: fn(&mut Canvas) -> &mut Draft = |s| &mut s.sift;
    let [choose, fields] = s
        .sift
        .fields(t, "filter", "Show Rows", of, Canvas::add_filter);
    let keep = filter.and_then(|f| f.on(column));
    let population = matches!(keep, Some(Keep::Rule(test, _)) if test.population());
    let values = if population {
        vec![]
    } else {
        p.column_values(i, column)
    };
    let every = values
        .iter()
        .all(|(shown, value)| keep.is_none_or(|keep| keep.passes(value, shown)));
    let kit = ui::kit(t);
    let boxes = values.iter().take(MOST).enumerate();
    let boxes = boxes.map(|(n, (shown, value))| {
        let name = match &**shown {
            "" => "(Blank)".to_owned(),
            shown => shown.replace(['\t', '\n', '\r'], " "),
        };
        let shown = shown.clone();
        Checkbox::new(keep.is_none_or(|keep| keep.passes(value, &shown)))
            .label(name)
            .on_toggle_tx(move |s: &mut Canvas, tx: &mut Tx| {
                // What is being typed belongs to a row that may go out of view.
                s.finish(true, tx);
                let p = s.project();
                let on = p.tables[i].filter.as_ref().and_then(|f| f.on(column));
                let keep = Keep::toggled(on, shown.clone(), &p.column_values(i, column));
                s.filter_values(i, column, keep, tx);
            })
            .build(&kit)
            .key(format!("filter-is-{n}"))
            .w_full()
            .h(24.0)
    });
    let all = el()
        .key("filter-all")
        .role("button")
        .focusable(true)
        .label(if every { "Deselect All" } else { "Select All" })
        .h(24.0)
        .center()
        .cursor(Cursor::Pointer)
        .child(
            text(if every { "Deselect All" } else { "Select All" })
                .font(font(12.0, 500.0))
                .color(t.accent),
        )
        .on_press(move |s: &mut Canvas, tx: &mut Tx| {
            let keep = every.then(|| Keep::Values(BTreeSet::new()));
            s.filter_values(i, column, keep, tx);
        });
    let left = values.len().saturating_sub(MOST);
    col()
        .w_full()
        .gap(6.0)
        .children(held)
        .child(section(format!("Filter by {}", p.column_title(i, column))))
        .child(choose)
        .child(fields)
        .child(
            finish(t, "filter-add", "Show Only These Rows")
                .on_press(Canvas::add_filter)
                .on_key(|s: &mut Canvas, ev, tx| {
                    if ev.mods == rune::Mods::default()
                        && (ev.key == rune::Key::Enter
                            || matches!(&ev.key, rune::Key::Text(t) if t == " "))
                    {
                        s.add_filter(tx);
                        return true;
                    }
                    false
                }),
        )
        .children(population.then(|| small("Clear the rule to select values.".into(), t.muted)))
        .children((!population).then(|| {
            row()
                .w_full()
                .mt(4.0)
                .items_center()
                .child(section("Values".into()).grow(1.0))
                .child(all)
        }))
        .children(boxes)
        .children((left > 0).then(|| {
            text(format!("{left} more. Use a rule for these."))
                .font(font(12.0, 450.0))
                .color(t.muted)
        }))
}
