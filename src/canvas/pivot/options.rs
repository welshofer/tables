//! The inspector of a pivot table: which columns of its source become its rows and its columns, and
//! which ones are summed up.

pub(in crate::canvas) mod drag;

use super::{Every, Group, How, Measure, OPEN, Order, Pivot, ShowAs, Source, Top, changes_cells};
use crate::canvas::filters::Keep;
use crate::canvas::rules::{remove, small};
use crate::canvas::{Canvas, Project, names};
use crate::engine::{Pos, Value, col_name};
use crate::theme::{Theme, font, icons};
use rune::{
    Align, Cursor, El, Key, PopupEntry, PopupItem, PopupMenu, TextEdit, Tx, col, el, icon, row,
    text, text_input,
};
use rune_kit::Checkbox;
use std::rc::Rc;
use uuid::Uuid;

const STALE: &str = "The pivot table changed. Choose again.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Rows,
    Cols,
    Values,
    Filter,
}

impl Part {
    const ALL: [Self; 4] = [Self::Rows, Self::Cols, Self::Values, Self::Filter];

    fn key(self) -> &'static str {
        match self {
            Self::Rows => "rows",
            Self::Cols => "cols",
            Self::Values => "values",
            Self::Filter => "filter",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Rows => "Rows",
            Self::Cols => "Columns",
            Self::Values => "Values",
            Self::Filter => "Filter",
        }
    }

    fn len(self, pivot: &Pivot) -> usize {
        match self {
            Self::Rows => pivot.rows.len(),
            Self::Cols => pivot.cols.len(),
            Self::Values => pivot.values.len(),
            Self::Filter => pivot.filter.len(),
        }
    }
}

fn top_choice(id: &str) -> Option<Top> {
    let mut parts = id.strip_prefix("top:")?.split(':');
    Some(Top {
        value: parts.next()?.parse().ok()?,
        bottom: parts.next()?.parse().ok()?,
        count: parts.next()?.parse().ok()?,
        other: true,
    })
}

/// Changes a place in a list: `up`, `down` or `remove`.
fn shift<T>(list: &mut Vec<T>, n: usize, id: &str) {
    match id {
        "up" if (1..list.len()).contains(&n) => list.swap(n - 1, n),
        "down" if n + 1 < list.len() => list.swap(n, n + 1),
        "remove" if n < list.len() => _ = list.remove(n),
        _ => {}
    }
}

fn checked(menu: PopupMenu, id: String, title: String, on: bool) -> PopupMenu {
    menu.item(PopupItem::new(id, title).checked(on))
}

impl Pivot {
    fn retained_choice(&self, part: Part, n: usize, id: &str) -> String {
        let Some((kind, rest)) = id.split_once(':') else {
            return id.into();
        };
        if !["sort", "top", "top-custom"].contains(&kind) {
            return id.into();
        }
        let Some((index, suffix)) = rest.split_once(':') else {
            return id.into();
        };
        let Ok(index) = index.parse::<usize>() else {
            return id.into();
        };
        let group = match part {
            Part::Cols => self.cols.get(n),
            Part::Rows => self.rows.get(n),
            _ => None,
        };
        let prior = group.and_then(|g| {
            if kind == "sort" {
                g.sort.value
            } else {
                g.top.map(|top| top.value)
            }
        });
        let kept = prior
            .filter(|&old| {
                self.values
                    .get(old)
                    .zip(self.values.get(index))
                    .is_some_and(|(a, b)| (a.col, a.how) == (b.col, b.how))
            })
            .unwrap_or(index);
        format!("{kind}:{kept}:{suffix}")
    }

    pub(in crate::canvas) fn same_definition(&self, was: &Self) -> bool {
        // The innermost groups have nothing within them to add up.
        let groups = |groups: &[Group]| {
            let mut groups = groups.to_vec();
            if let Some(inner) = groups.last_mut() {
                inner.subtotals = false;
            }
            groups
        };
        self.source == was.source
            && groups(&self.rows) == groups(&was.rows)
            && groups(&self.cols) == groups(&was.cols)
            && self.values == was.values
            && self.calculated == was.calculated
            && self.filter == was.filter
            && self.layout == was.layout
            && self.span == was.span
    }

    /// Whether every group around others has a total of its own, if there are any.
    fn all_subtotals(&self) -> Option<bool> {
        let outer = |groups: &[Group]| groups.len().saturating_sub(1);
        let [rows, cols] = [&self.rows, &self.cols].map(|groups| &groups[..outer(groups)]);
        let mut all = rows.iter().chain(cols).map(|g| g.subtotals).peekable();
        all.peek().is_some().then(|| all.all(|on| on))
    }

    fn groups(&mut self, part: Part) -> [&mut Vec<Group>; 2] {
        match part {
            Part::Cols => [&mut self.cols, &mut self.rows],
            _ => [&mut self.rows, &mut self.cols],
        }
    }

    /// What someone chose for the `n`th field of a part.
    fn change(&mut self, part: Part, n: usize, id: &str) {
        if part == Part::Filter {
            shift(&mut self.filter, n, id);
            return;
        }
        let how = How::ALL.into_iter().find(|how| how.name() == id);
        let show = ShowAs::ALL.into_iter().find(|show| show.name() == id);
        if let (Some(show), Some(value)) = (
            show,
            self.values.get_mut(n).filter(|_| part == Part::Values),
        ) {
            value.show_as = show;
        } else if let (Some(how), Some(value)) =
            (how, self.values.get_mut(n).filter(|_| part == Part::Values))
        {
            value.how = how;
        } else if part == Part::Values {
            let mut order: Vec<_> = (0..self.values.len()).collect();
            shift(&mut order, n, id);
            shift(&mut self.values, n, id);
            self.remap_values(|n| order.iter().position(|old| *old == n));
            self.calculated
                .retain(|col, _| self.values.iter().any(|m| m.col == *col));
        } else {
            let [own, other] = self.groups(part);
            let every = Every::DATES.into_iter().find(|e| e.name() == id);
            if let (Some(every), Some(g)) = (every, own.get_mut(n)) {
                g.every = every;
            } else if let Some(g) = own.get_mut(n) {
                if let Some(id) = id.strip_prefix("sort:").and_then(|s| s.split_once(':')) {
                    g.sort = Order {
                        value: id.0.parse().ok(),
                        descending: id.1 == "true",
                    };
                } else if let Some(top) = top_choice(id) {
                    g.top = Some(Top {
                        other: g.top.is_some_and(|t| t.other),
                        ..top
                    });
                } else if id == "all" {
                    g.top = None;
                } else if id == "subtotals" {
                    g.subtotals = !g.subtotals;
                } else if id == "other" {
                    if let Some(top) = &mut g.top {
                        top.other = !top.other;
                    }
                } else {
                    match id {
                        "across" => other.push(own.remove(n)),
                        _ => shift(own, n, id),
                    }
                }
            }
        }
    }
}

impl Source<'_> {
    /// What a column is called here, with its letter if others are headed the same.
    fn field_name(&self, col: u32) -> String {
        let own = self.field(col);
        let mut others = (0..self.t.cols).filter(|other| *other != col);
        match others.any(|other| names::same(&self.field(other), &own)) {
            true => format!("{own} ({})", col_name(col)),
            false => own,
        }
    }
}

/// The rows that count as someone types them: all of them, or the one with the headings and the
/// last one, such as 1-40 or 3-End.
fn read_span(text: &str, rows: u32) -> Result<Option<[u32; 2]>, &'static str> {
    const WRONG: &str =
        "Type the row with the headings and the last row, such as 1-40, or All for every row.";
    let text = text.trim();
    if text.is_empty() || text.eq_ignore_ascii_case("all") {
        return Ok(None);
    }
    let (head, last) = text.split_once(['-', '–', ':']).ok_or(WRONG)?;
    let row = |text: &str| text.trim().parse::<u32>().ok()?.checked_sub(1);
    let head = row(head).ok_or(WRONG)?;
    let last = match last.trim() {
        "" => OPEN,
        last if last.eq_ignore_ascii_case("end") => OPEN,
        last => row(last).ok_or(WRONG)?,
    };
    match head < last && head + 1 < rows {
        true => Ok(Some([head, last.min(OPEN)])),
        false => Err(WRONG),
    }
}

fn shown_span(span: Option<[u32; 2]>) -> String {
    match span {
        None => "All".into(),
        Some([head, OPEN]) => format!("{}–End", head + 1),
        Some([head, last]) => format!("{}–{}", head + 1, last + 1),
    }
}

impl Project {
    /// The pivot table that the inspector is about.
    pub(in crate::canvas) fn chosen_pivot(&self) -> Option<usize> {
        let i = match self.selected[..] {
            _ if self.chart.is_some() => return None,
            [] => self.active.0,
            [i] => i,
            _ => return None,
        };
        self.tables[i].pivot.is_some().then_some(i)
    }

    /// The columns that can become a field of a part, with what they are called.
    fn free_fields(&self, i: usize, part: Part) -> Vec<(u32, String)> {
        let (Some(pivot), Some(source)) = (&self.tables[i].pivot, self.group_source(i)) else {
            return vec![];
        };
        let used = |col: u32| {
            if part == Part::Filter {
                return pivot.filter.iter().any(|(c, _)| *c == col);
            }
            let mut groups = pivot.rows.iter().chain(&pivot.cols);
            part != Part::Values
                && groups.any(|g| g.col == col)
                && source
                    .rows()
                    .all(|r| !matches!(source.value(col, r), Value::Num(_)))
        };
        let free = (0..source.t.cols).filter(|col| !used(*col));
        free.map(|col| (col, source.field_name(col))).collect()
    }

    pub(in crate::canvas) fn group_source(&self, i: usize) -> Option<Source<'_>> {
        let span = self.tables[i].pivot.as_ref()?.span;
        let i = self.pivot_source(i)?;
        let t = &self.tables[i];
        Some(Source {
            t,
            i,
            results: &self.results,
            cols: (0..t.cols).collect(),
            span,
        })
    }

    /// Adds up a column with numbers and counts any other.
    fn usual(&self, i: usize, col: u32) -> How {
        let Some(source) = self.group_source(i) else {
            return How::Count;
        };
        let (mut numbers, mut others) = (0, 0);
        for row in source.rows() {
            match source.value(col, row) {
                Value::Num(_) => numbers += 1,
                Value::Empty => {}
                _ => others += 1,
            }
        }
        match numbers > others {
            true => How::Sum,
            false => How::Count,
        }
    }
}

/// A pivot table as it was when a menu of its fields opened. Meanwhile someone else may change
/// it, or its source.
struct Opened {
    project: Uuid,
    table: Uuid,
    pivot: Pivot,
    /// How often columns had moved on the canvas by then.
    reshaped: u64,
}

impl Opened {
    fn at(&self, p: &Project) -> Option<usize> {
        if p.id != self.project || p.reshaped != self.reshaped {
            return None;
        }
        p.tables.iter().position(|t| {
            t.id == self.table
                && t.pivot
                    .as_ref()
                    .is_some_and(|pivot| pivot.same_definition(&self.pivot))
        })
    }
}

pub(in crate::canvas) struct Draft {
    was: Opened,
    part: Part,
    n: usize,
    text: TextEdit,
    top: Option<Top>,
}

impl Draft {
    pub(in crate::canvas) fn at(&self, p: &Project) -> Option<usize> {
        let i = p.tables.iter().position(|t| t.id == self.was.table)?;
        (p.reshaped == self.was.reshaped
            && p.tables[i]
                .pivot
                .as_ref()
                .is_some_and(|pivot| pivot.same_definition(&self.was.pivot)))
        .then_some(i)
    }
}

impl Canvas {
    fn opened(&self, i: usize) -> Option<Opened> {
        let table = &self.project().tables[i];
        let pivot = table.pivot.clone()?;
        Some(Opened {
            project: self.project().id,
            table: table.id,
            pivot,
            reshaped: self.project().reshaped,
        })
    }

    /// Where a menu's pivot table is, if its fields are still the same.
    fn still(&mut self, was: &Opened, tx: &mut Tx) -> Option<usize> {
        let i = was.at(self.project());
        if i.is_none() {
            self.refuse(STALE, tx);
        }
        i
    }

    fn change_pivot(&mut self, i: usize, change: impl FnOnce(&mut Pivot), tx: &mut Tx) {
        if self.busy() || self.pressing {
            return;
        }
        if !self.finish_command(tx) {
            return;
        }
        self.ranging = None;
        self.notice = None;
        let room = self.world_viewport();
        let p = self.project_mut();
        let before = p.tables.get(i).map(|t| t.size());
        let definition = p.tables.get(i).and_then(|t| t.pivot.clone());
        if let Some(pivot) = p.tables.get_mut(i).and_then(|t| t.pivot.as_mut()) {
            change(pivot);
            if definition
                .as_ref()
                .is_some_and(|before| before.same_definition(pivot))
            {
                tx.instant();
                return;
            }
        }
        p.recalculate();
        if let (Some(before), Some(table)) = (before, p.tables.get(i)) {
            let size = table.size();
            if (0..2).any(|axis| size[axis] > before[axis]) {
                let at = table.position.get();
                let mut pan = p.pan.get();
                for axis in 0..2 {
                    let origin = at[axis] + pan[axis];
                    let past = (origin + size[axis] - room[axis]).max(0.0);
                    let short = (past - origin).max(0.0);
                    pan[axis] += short - past;
                }
                p.pan_to(pan);
            }
        }
        tx.instant();
    }

    fn add_field(&mut self, i: usize, part: Part, tx: &mut Tx) {
        if self.busy() || self.pressing {
            return;
        }
        let free = self.project().free_fields(i, part).into_iter();
        let Some(was) = self.opened(i) else { return };
        let mut menu = free.fold(PopupMenu::new(), |menu, (col, name)| {
            menu.item(PopupItem::new(col.to_string(), name))
        });
        if part == Part::Values {
            menu = menu
                .separator()
                .item(PopupItem::new("calculated", "Calculated Value…"));
        }
        let key = format!("pivot-add-{}", part.key());
        tx.popup_menu(menu, key, move |s: &mut Canvas, id, tx| {
            if id == Some("calculated") {
                if let Some(i) = s.still(&was, tx) {
                    s.begin_calculation(i, was.pivot.values.len(), tx);
                }
                return;
            }
            let picked = id.and_then(|id| id.parse().ok());
            let Some(col) = picked else { return };
            let Some(i) = s.still(&was, tx) else { return };
            let how = s.project().usual(i, col);
            let every = s
                .project()
                .group_source(i)
                .map_or(Every::Unique, |source| source.usual(col));
            let add = |pivot: &mut Pivot| match part {
                Part::Values => pivot.values.push(Measure {
                    col,
                    how,
                    show_as: ShowAs::Values,
                }),
                Part::Filter => pivot.filter.push((col, Keep::Without(Default::default()))),
                _ => pivot.groups(part)[0].push(Group {
                    col,
                    every,
                    sort: Order::default(),
                    top: None,
                    subtotals: false,
                }),
            };
            s.change_pivot(i, add, tx);
        });
    }

    /// The menu of one field.
    fn choose_field(&mut self, i: usize, part: Part, n: usize, tx: &mut Tx) {
        if self.busy() || self.pressing {
            return;
        }
        if part == Part::Filter {
            self.choose_pivot_filter(i, n, tx);
            return;
        }
        let Some(was) = self.opened(i) else { return };
        let pivot = &was.pivot;
        let cols = self.project().group_source(i).map_or(0, |s| s.t.cols);
        let count = match part {
            Part::Rows => pivot.rows.len(),
            Part::Cols => pivot.cols.len(),
            Part::Values => pivot.values.len(),
            Part::Filter => pivot.filter.len(),
        };
        let mut menu = PopupMenu::new();
        if let Some(now) = pivot.values.get(n).filter(|_| part == Part::Values) {
            if pivot.calculated.contains_key(&now.col) {
                menu = menu.item(PopupItem::new("calculation", "Edit Calculation…"));
            } else {
                for how in How::ALL {
                    menu =
                        menu.item(PopupItem::new(how.name(), how.name()).checked(how == now.how));
                }
            }
            let show = ShowAs::ALL
                .into_iter()
                .filter(|mode| pivot.showing(*mode, cols) == *mode)
                .fold(PopupMenu::new(), |menu, mode| {
                    menu.item(
                        PopupItem::new(mode.name(), mode.name())
                            .checked(mode == pivot.showing(now.show_as, cols)),
                    )
                });
            menu = menu.submenu("Show As", show);
            menu = menu.separator();
        }
        let groups = match part {
            Part::Cols => &pivot.cols,
            _ => &pivot.rows,
        };
        if let Some(g) = groups.get(n).filter(|_| part != Part::Values)
            && let Some(source) = self.project().group_source(i)
            && g.col < source.t.cols
        {
            let choices = source.choices(g.col);
            for &every in &choices {
                let id = every.name();
                let name = match every {
                    Every::Unique if !choices.contains(&Every::Day) => "Unique Values",
                    _ => every.name(),
                };
                let checked = every == g.every
                    || matches!((every, g.every), (Every::Range(_), Every::Range(_)));
                menu = menu.item(PopupItem::new(id, name).checked(checked));
            }
            let now = (g.sort.value, g.sort.descending);
            let mut sort = PopupMenu::new();
            for (name, way) in [("Ascending", false), ("Descending", true)] {
                let id = format!("sort:name:{way}");
                let label = format!("By Name — {name}");
                sort = checked(sort, id, label, now == (None, way));
            }
            let mut show =
                PopupMenu::new().item(PopupItem::new("all", "All").checked(g.top.is_none()));
            let mut seen = Vec::new();
            for (m, value) in pivot
                .values
                .iter()
                .enumerate()
                .filter(|(_, v)| v.col < source.t.cols || pivot.calculated.contains_key(&v.col))
            {
                let key = (value.col, value.how);
                if seen.contains(&key) {
                    continue;
                }
                seen.push(key);
                let same = |index: usize| {
                    pivot
                        .values
                        .get(index)
                        .is_some_and(|v| (v.col, v.how) == key)
                };
                let calculated = pivot.calculated.get(&value.col);
                let name =
                    calculated.map_or_else(|| source.field_name(value.col), |c| c.name.clone());
                let title = format!("By “{} of {name}”", value.how.name());
                for (name, way) in [("Largest First", true), ("Smallest First", false)] {
                    let id = format!("sort:{m}:{way}");
                    let label = format!("{title} — {name}");
                    sort = checked(sort, id, label, now.0.is_some_and(same) && now.1 == way);
                }
                for (name, bottom, count) in [
                    ("Top 5", false, 5),
                    ("Top 10", false, 10),
                    ("Bottom 5", true, 5),
                    ("Bottom 10", true, 10),
                ] {
                    let id = format!("top:{m}:{bottom}:{count}");
                    let label = format!("{title} — {name}");
                    let on = g
                        .top
                        .is_some_and(|t| same(t.value) && (t.bottom, t.count) == (bottom, count));
                    show = checked(show, id, label, on);
                }
                for (name, bottom) in [("Top", false), ("Bottom", true)] {
                    let own = g.top.filter(|top| same(top.value) && top.bottom == bottom);
                    let on = own.is_some_and(|top| ![5, 10].contains(&top.count));
                    let label = if on {
                        format!("{title} — {name} {}…", own.unwrap().count)
                    } else {
                        format!("{title} — {name}…")
                    };
                    show = checked(show, format!("top-custom:{m}:{bottom}"), label, on);
                }
            }
            show = show.separator().item(
                PopupItem::new("other", "Include Other")
                    .checked(g.top.is_some_and(|t| t.other))
                    .enabled(g.top.is_some_and(|t| t.other)),
            );
            menu = menu.submenu("Sort", sort).submenu("Show", show);
            if n + 1 < count {
                menu = checked(menu, "subtotals".into(), "Subtotals".into(), g.subtotals);
            }
            menu = menu.separator();
        }
        menu = menu
            .item(PopupItem::new("up", "Move Up").enabled(n > 0))
            .item(PopupItem::new("down", "Move Down").enabled(n + 1 < count));
        menu = match part {
            Part::Rows => menu.item(PopupItem::new("across", "Move to Columns")),
            Part::Cols => menu.item(PopupItem::new("across", "Move to Rows")),
            Part::Values => menu,
            Part::Filter => menu,
        };
        menu = drag::moves(menu, part)
            .separator()
            .item(PopupItem::new("remove", "Remove"));
        let key = format!("pivot-{}-{n}", part.key());
        tx.popup_menu(menu, key, move |s: &mut Canvas, id, tx| {
            let Some(id) = id else { return };
            if let Some(i) = s.still(&was, tx) {
                let choice = was.pivot.retained_choice(part, n, id);
                let id = choice.as_str();
                if id == "calculation" {
                    s.begin_calculation(i, n, tx);
                } else if let Some(to) = drag::destination(id) {
                    s.move_field(i, part, n, to, to.len(&was.pivot), tx);
                } else if let Some((value, bottom)) = id
                    .strip_prefix("top-custom:")
                    .and_then(|id| id.split_once(':'))
                {
                    let (Ok(value), Ok(bottom)) = (value.parse(), bottom.parse()) else {
                        return;
                    };
                    let g = match part {
                        Part::Cols => was.pivot.cols[n],
                        _ => was.pivot.rows[n],
                    };
                    let count = g.top.map_or(5, |top| top.count);
                    let mut text = TextEdit::new(count.to_string());
                    text.set_selection(0, text.text.len());
                    s.ranging = Some(Draft {
                        was,
                        part,
                        n,
                        text,
                        top: Some(Top {
                            value,
                            bottom,
                            count,
                            other: g.top.is_some_and(|top| top.other),
                        }),
                    });
                    tx.focus("pivot-range", false);
                    tx.instant();
                } else if id == Every::Range(10.0).name() {
                    let g = match part {
                        Part::Cols => was.pivot.cols[n],
                        _ => was.pivot.rows[n],
                    };
                    let size = match g.every {
                        Every::Range(size) => size,
                        _ => 10.0,
                    };
                    let mut text = TextEdit::new(size.to_string());
                    text.set_selection(0, text.text.len());
                    s.ranging = Some(Draft {
                        was,
                        part,
                        n,
                        text,
                        top: None,
                    });
                    tx.focus("pivot-range", false);
                    tx.instant();
                } else {
                    s.change_pivot(i, |pivot| pivot.change(part, n, id), tx);
                }
            }
        });
    }

    /// Starts typing which rows of the source count.
    fn type_span(&mut self, i: usize, tx: &mut Tx) {
        if self.busy() || self.pressing {
            return;
        }
        let Some(was) = self.opened(i) else { return };
        let mut text = TextEdit::new(shown_span(was.pivot.span));
        text.set_selection(0, text.text.len());
        self.ranging = Some(Draft {
            was,
            // It is no filter field, but chooses rows as they do.
            part: Part::Filter,
            n: usize::MAX,
            text,
            top: None,
        });
        tx.focus("pivot-range", false);
        tx.instant();
    }

    fn set_span(&mut self, tx: &mut Tx) {
        let d = self.ranging.as_ref().unwrap();
        let p = self.project();
        let source = d.at(p).and_then(|i| p.group_source(i));
        let rows = source.map_or(0, |source| source.t.rows);
        match read_span(&d.text.text, rows) {
            Err(why) if rows > 0 => return self.refuse(why, tx),
            span => {
                let d = self.ranging.take().unwrap();
                if let Some(i) = self.still(&d.was, tx) {
                    self.change_pivot(i, |p| p.span = span.unwrap_or(p.span), tx);
                }
            }
        }
        tx.blur();
    }

    fn set_range(&mut self, tx: &mut Tx) {
        if self
            .ranging
            .as_ref()
            .is_some_and(|d| d.part == Part::Filter)
        {
            return self.set_span(tx);
        }
        if let Some(top) = self.ranging.as_ref().and_then(|d| d.top) {
            let count = self
                .ranging
                .as_ref()
                .and_then(|d| d.text.text.trim().parse::<usize>().ok());
            let Some(count) =
                count.filter(|n| (1..=super::super::layout::MAX_TABLE_ROWS as usize).contains(n))
            else {
                self.refuse("Type a whole number from 1 to 2,000.", tx);
                return;
            };
            let d = self.ranging.take().unwrap();
            if let Some(i) = self.still(&d.was, tx) {
                self.change_pivot(
                    i,
                    |p| p.groups(d.part)[0][d.n].top = Some(Top { count, ..top }),
                    tx,
                );
            }
            tx.blur();
            return;
        }
        if self
            .ranging
            .as_ref()
            .is_some_and(|d| d.part == Part::Values)
        {
            self.set_calculated(tx);
            return;
        }
        let size = self
            .ranging
            .as_ref()
            .and_then(|d| d.text.text.trim().parse::<f64>().ok());
        let Some(size) = size.filter(|n| n.is_finite() && *n > 0.0) else {
            self.refuse(
                "Type a range size greater than zero, such as 10 or 0.5.",
                tx,
            );
            return;
        };
        let d = self.ranging.take().unwrap();
        if let Some(i) = self.still(&d.was, tx) {
            let change = |p: &mut Pivot| {
                p.groups(d.part)[0][d.n].every = Every::Range(size);
            };
            self.change_pivot(i, change, tx);
        }
        tx.blur();
    }

    fn begin_calculation(&mut self, i: usize, n: usize, tx: &mut Tx) {
        if self.busy() || self.pressing {
            return;
        }
        let Some(was) = self.opened(i) else {
            return;
        };
        let text = self
            .project()
            .group_source(i)
            .map_or(String::new(), |source| {
                was.pivot.calculation_text(&source, n)
            });
        let mut text = TextEdit::new(text);
        text.set_selection(0, text.text.len());
        self.ranging = Some(Draft {
            was,
            part: Part::Values,
            n,
            text,
            top: None,
        });
        tx.focus("pivot-range", false);
        tx.instant();
    }

    fn set_calculated(&mut self, tx: &mut Tx) {
        let d = self.ranging.as_ref().unwrap();
        let Some(i) = d.was.at(self.project()) else {
            self.ranging = None;
            self.refuse(STALE, tx);
            return;
        };
        let mut next = d.was.pivot.clone();
        let Some(source) = self.project().group_source(i) else {
            return;
        };
        if d.n < d.was.pivot.values.len()
            && d.text.text == d.was.pivot.calculation_text(&source, d.n)
        {
            self.ranging = None;
            tx.blur();
            tx.instant();
            return;
        }
        if let Err(why) = next.set_calculation(&source, d.n, &d.text.text) {
            self.refuse(why, tx);
            return;
        }
        self.ranging = None;
        self.change_pivot(
            i,
            move |p| {
                p.values = next.values;
                p.calculated = next.calculated;
            },
            tx,
        );
        tx.blur();
    }

    pub(in crate::canvas) fn end_range(&mut self, commit: bool, tx: &mut Tx) {
        if commit && self.ranging.is_some() {
            self.set_range(tx);
        }
        self.ranging = None;
    }

    fn choose_pivot_filter(&mut self, i: usize, n: usize, tx: &mut Tx) {
        let Some(was) = self.opened(i) else { return };
        let Some(source) = self.project().pivot_source(i) else {
            return;
        };
        let (col, keep) = &was.pivot.filter[n];
        if *col >= self.project().tables[source].cols {
            return;
        }
        let mut data = self.project().group_source(i).unwrap();
        let fields = was.pivot.data_fields();
        data.cols = fields.filter(|c| *c < data.t.cols).collect();
        let shown = |r| data.results.display(source, Pos::new(*col, r));
        let cells = data.rows().map(|r| (shown(r), data.value(*col, r)));
        let values: std::collections::BTreeMap<_, _> = cells.collect();
        let values: Vec<_> = values.into_iter().collect();
        let mut menu = PopupMenu::new()
            .item(PopupItem::new("all", "Select All"))
            .item(PopupItem::new("none", "Deselect All"))
            .separator();
        for (n, (shown, value)) in values.iter().enumerate() {
            let label = if shown.is_empty() { "(Blank)" } else { shown };
            menu = menu
                .item(PopupItem::new(format!("is:{n}"), label).checked(keep.passes(value, shown)));
        }
        menu = drag::moves(menu, Part::Filter)
            .separator()
            .item(PopupItem::new("up", "Move Up").enabled(n > 0))
            .item(PopupItem::new("down", "Move Down").enabled(n + 1 < was.pivot.filter.len()))
            .item(PopupItem::new("remove", "Remove"));
        tx.popup_menu(
            menu,
            format!("pivot-filter-{n}"),
            move |s: &mut Canvas, id, tx| {
                let Some(id) = id else { return };
                let Some(i) = s.still(&was, tx) else { return };
                if let Some(to) = drag::destination(id) {
                    s.move_field(i, Part::Filter, n, to, to.len(&was.pivot), tx);
                    return;
                }
                if ["up", "down", "remove"].contains(&id) {
                    s.change_pivot(i, |p| p.change(Part::Filter, n, id), tx);
                    return;
                }
                let keep = match id {
                    "none" => Keep::Values(Default::default()),
                    "all" => Keep::Without(Default::default()),
                    _ => {
                        let Some(at) = id.strip_prefix("is:").and_then(|s| s.parse::<usize>().ok())
                        else {
                            return;
                        };
                        Keep::toggled(Some(&was.pivot.filter[n].1), values[at].0.clone(), &values)
                            .unwrap_or_else(|| match &was.pivot.filter[n].1 {
                                Keep::Values(old) => Keep::Values(
                                    old.iter()
                                        .cloned()
                                        .chain(values.iter().map(|v| v.0.clone()))
                                        .collect(),
                                ),
                                _ => Keep::Without(Default::default()),
                            })
                    }
                };
                s.change_pivot(i, |p| p.filter[n].1 = keep, tx);
            },
        );
    }
}

fn layout(s: &Canvas, i: usize, t: &Theme) -> El {
    let p = s.project().tables[i].pivot.as_ref().unwrap();
    let now = p.layout;
    let kit = crate::ui::kit(t);
    let checks = [
        (
            "pivot-grand-rows",
            "Grand Totals for Rows",
            now.grand_totals[0],
        ),
        (
            "pivot-grand-cols",
            "Grand Totals for Columns",
            now.grand_totals[1],
        ),
        ("pivot-repeat", "Repeat Group Names", now.repeat_names),
        ("pivot-zero", "Blank Cells as 0", now.zero),
    ];
    let subtotals = p
        .all_subtotals()
        .map(|on| ("pivot-subtotals", "Subtotals", on));
    let [rows, cols, rest @ ..] = checks;
    let checks = [rows, cols].into_iter().chain(subtotals).chain(rest);
    let checks = checks.map(|(key, name, on)| {
        Checkbox::new(on)
            .label(name)
            .on_toggle_tx(move |s: &mut Canvas, tx| {
                s.change_pivot(
                    i,
                    |p| match key {
                        "pivot-grand-rows" => p.layout.grand_totals[0] = !p.layout.grand_totals[0],
                        "pivot-grand-cols" => p.layout.grand_totals[1] = !p.layout.grand_totals[1],
                        "pivot-repeat" => p.layout.repeat_names = !p.layout.repeat_names,
                        "pivot-subtotals" => {
                            for g in p.rows.iter_mut().chain(&mut p.cols) {
                                g.subtotals = !on;
                            }
                        }
                        _ => p.layout.zero = !p.layout.zero,
                    },
                    tx,
                )
            })
            .build(&kit)
            .key(key)
            .w_full()
            .h(24.0)
    });
    col()
        .w_full()
        .gap(6.0)
        .child(small("Layout".into(), t.muted))
        .children(checks)
}

/// What is left of a menu for cells that can't be changed.
pub(in crate::canvas) fn allowed(menu: &PopupMenu) -> PopupMenu {
    let mut out = PopupMenu::new();
    let mut line = false;
    for entry in menu.entries() {
        out = match entry {
            PopupEntry::Item(item) if !changes_cells(item.id()) => {
                let out = if line { out.separator() } else { out };
                line = false;
                out.item(item.clone())
            }
            PopupEntry::Submenu { title, menu, .. } => {
                let menu = allowed(menu);
                match menu.entries().is_empty() {
                    true => out,
                    false => out.submenu(title.clone(), menu),
                }
            }
            PopupEntry::Separator => {
                line = !out.entries().is_empty();
                out
            }
            _ => out,
        };
    }
    out
}

/// The field for what is typed about one of the fields, or about the source.
fn typing(text: &TextEdit, label: String, t: &Theme) -> El {
    text_input(text, font(12.0, 400.0))
        .key("pivot-range")
        .label(label)
        .single_line()
        .align_y(Align::Center)
        .h(26.0)
        .grow(1.0)
        .px(8.0)
        .color(t.text)
        .on_edit_opt(|s: &mut Canvas| s.ranging.as_mut().map(|d| &mut d.text))
        .on_submit(Canvas::set_range)
        .on_focus_change(|s: &mut Canvas, on, tx| {
            if !on && !s.reading_panel() {
                s.end_range(false, tx);
            }
        })
        .on_input_key(|s: &mut Canvas, ev, tx| {
            if ev.key != Key::Escape {
                return false;
            }
            s.ranging = None;
            s.notice = None;
            tx.blur();
            tx.instant();
            true
        })
}

/// Which rows of the source count.
fn span(s: &Canvas, i: usize, source: &Source, t: &Theme) -> El {
    let name = "Source Rows";
    let draft = s.ranging.as_ref();
    let draft = draft.filter(|d| d.part == Part::Filter && d.at(s.project()) == Some(i));
    let shown = shown_span(source.span);
    let field = match draft {
        Some(d) => typing(&d.text, name.into(), t).w(112.0),
        None => row()
            .key("pivot-span")
            .role("button")
            .label(format!("{name}, {shown}"))
            .help("Choose which rows of the source count, from the one with the headings on.")
            .focusable(true)
            .w(112.0)
            .h(26.0)
            .px(8.0)
            .items_center()
            .hover(t.hover)
            .press(t.press)
            .cursor(Cursor::Text)
            .child(small(shown, t.text))
            .on_press(move |s: &mut Canvas, tx: &mut Tx| s.type_span(i, tx)),
    };
    row()
        .w_full()
        .mb(12.0)
        .items_center()
        .child(small(name.into(), t.muted).grow(1.0))
        .child(field.radius(6.0).fill(t.field))
}

/// The fields of a pivot table, part by part.
pub(in crate::canvas) fn page(s: &Canvas, i: usize, t: &Theme) -> El {
    let p = s.project();
    let (Some(pivot), Some(source)) = (&p.tables[i].pivot, p.pivot_source(i)) else {
        return col();
    };
    let fields = p.group_source(i).expect("a pivot table with a source");
    let name = |col| match pivot.calculated.get(&col) {
        Some(c) => c.name.clone(),
        None => match col < p.tables[source].cols {
            true => fields.field_name(col),
            false => pivot
                .heads
                .get(&col)
                .map(|s| s.split('\0').next().unwrap().to_owned())
                .unwrap_or_else(|| "Unavailable Field".into()),
        },
    };
    let was = Rc::new(s.opened(i).unwrap());
    let valid = |n: &usize| pivot.filter[*n].0 < p.tables[source].cols;
    let filters: Vec<_> = (0..pivot.filter.len()).filter(valid).collect();
    let group = |g: &Group| {
        let name = name(g.col);
        let name = match g.every {
            Every::Unique => name,
            Every::Range(size) => format!("{name}, Ranges of {size}"),
            every => format!("{name}, {}", every.name()),
        };
        let name = match g.top {
            Some(top) => format!(
                "{name}, {} {}",
                if top.bottom { "Bottom" } else { "Top" },
                top.count
            ),
            None => name,
        };
        (name, None)
    };
    let parts = Part::ALL.map(|part| {
        let mut fields: Vec<_> = match part {
            Part::Rows => pivot.rows.iter().map(group).collect(),
            Part::Cols => pivot.cols.iter().map(group).collect(),
            Part::Values => {
                let values = pivot.values.iter();
                values
                    .map(|m| {
                        let name = match pivot.showing(m.show_as, p.tables[source].cols) {
                            ShowAs::Values => name(m.col),
                            mode => format!("{} · {}", name(m.col), mode.name()),
                        };
                        (name, Some(m.how))
                    })
                    .collect()
            }
            Part::Filter => filters
                .iter()
                .map(|n| (name(pivot.filter[*n].0), None))
                .collect(),
        };
        if part == Part::Values
            && s.ranging
                .as_ref()
                .is_some_and(|d| d.part == part && d.n == fields.len() && d.at(p) == Some(i))
        {
            fields.push(("Calculation".into(), None));
        }
        let empty = fields.is_empty();
        let fields = fields.into_iter().enumerate().map(|(n, (name, how))| {
            let n = if part == Part::Filter { filters[n] } else { n };
            let what = how.map_or_else(|| name.clone(), |how| format!("{name}, {}", how.name()));
            let choose = row()
                .key(format!("pivot-{}-{n}", part.key()))
                .role("button")
                .label(format!("{what}. {}", part.title()))
                .help("Drag to move this field, or click to change it.")
                .focusable(true)
                .grow(1.0)
                .min_w(0.0)
                .h(26.0)
                .pl(8.0)
                .pr(4.0)
                .gap(6.0)
                .items_center()
                .radius(6.0)
                .hover(t.hover)
                .press(t.press)
                .cursor(Cursor::Pointer)
                .child(small(name.clone(), t.text).grow(1.0))
                .children(how.map(|how| small(how.name().into(), t.accent)))
                .child(icon(&icons::CHEVRON, 12.0).color(t.muted))
                .on_press(move |s: &mut Canvas, tx: &mut Tx| s.choose_field(i, part, n, tx));
            let choose = drag::source(s, was.clone(), part, n, choose);
            let range = s
                .ranging
                .as_ref()
                .filter(|d| d.at(p) == Some(i) && d.part == part && d.n == n);
            let choose = match range {
                Some(d) => {
                    let input = typing(
                        &d.text,
                        if d.top.is_some() {
                            "Number of Groups".into()
                        } else if part == Part::Values {
                            "Calculated Value".into()
                        } else {
                            format!("Range Size for {name}")
                        },
                        t,
                    );
                    row()
                        .grow(1.0)
                        .items_center()
                        .child(small(
                            if d.top.is_some() {
                                "Groups"
                            } else if part == Part::Values {
                                "Calculation"
                            } else {
                                "Range Size"
                            }
                            .into(),
                            t.muted,
                        ))
                        .child(input)
                }
                None => choose,
            };
            let remove = remove(
                t,
                format!("pivot-remove-{}-{n}", part.key()),
                &format!("{what} from {}", part.title().to_lowercase()),
                t.muted,
            )
            .on_press(move |s: &mut Canvas, tx: &mut Tx| {
                if part == Part::Values
                    && n >= s.project().tables[i].pivot.as_ref().unwrap().values.len()
                {
                    s.ranging = None;
                    tx.blur();
                    tx.instant();
                    return;
                }
                s.change_pivot(i, |pivot| pivot.change(part, n, "remove"), tx);
            });
            let field = row()
                .w_full()
                .pr(3.0)
                .items_center()
                .radius(6.0)
                .fill(t.field)
                .child(choose)
                .child(remove);
            drag::target(s, i, part, Some(n), part.len(pivot), field, t)
        });
        let hint = match part {
            Part::Rows => "One row for each different value",
            Part::Cols => "One column for each different value",
            Part::Values => "What to work out for each group",
            Part::Filter => "Only rows with the checked values count",
        };
        let hint = empty.then(|| {
            let hint = text(hint).font(font(11.5, 400.0)).color(t.muted);
            hint.key(format!("pivot-hint-{}", part.key()))
                .w_full()
                .wrap()
        });
        let none = part != Part::Values && p.free_fields(i, part).is_empty();
        let add = el()
            .key(format!("pivot-add-{}", part.key()))
            .role("button")
            .label(format!("Add a field to {}", part.title()))
            .focusable(true)
            .h(24.0)
            .center()
            .cursor(Cursor::Pointer)
            .child(text("Add Field").font(font(12.0, 500.0)).color(t.accent))
            .on_press(move |s: &mut Canvas, tx: &mut Tx| s.add_field(i, part, tx));
        let add = match none {
            true => add.disabled(true).opacity(0.45),
            false => add,
        };
        let title = text(part.title()).font(font(12.0, 550.0)).color(t.muted);
        let section = col()
            .w_full()
            .gap(6.0)
            .mb(10.0)
            .child(
                row()
                    .key(format!("pivot-header-{}", part.key()))
                    .w_full()
                    .items_center()
                    .child(title.grow(1.0))
                    .child(add),
            )
            .child(
                col()
                    .key(format!("pivot-fields-{}", part.key()))
                    .w_full()
                    .children(fields),
            )
            .children(hint);
        drag::target(s, i, part, None, part.len(pivot), section, t)
    });
    col()
        .key(format!("pivot-fields-{}", p.tables[i].id))
        .w_full()
        .child(span(s, i, &fields, t))
        .child(ideas(s, i, t))
        .children(p.tables[source].filter.is_some().then(|| {
            text("Source rows hidden by a filter are included.")
                .key("pivot-source-filter-notice")
                .label("Source rows hidden by a filter are included.")
                .w_full()
                .wrap()
                .mb(10.0)
                .font(font(11.5, 400.0))
                .color(t.muted)
        }))
        .children(parts)
        .child(layout(s, i, t))
}

fn ideas(s: &Canvas, i: usize, t: &Theme) -> El {
    let p = s.project();
    if p.tables[i].ideas.is_empty() {
        return col();
    }
    let Some(was) = s.opened(i) else {
        return col();
    };
    let was = Rc::new(was);
    col()
        .w_full()
        .mb(10.0)
        .gap(4.0)
        .role("group")
        .label("Suggestions")
        .child(small("Suggestions".into(), t.muted))
        .children(p.tables[i].ideas.iter().enumerate().map(|(n, idea)| {
            let idea = idea.clone();
            let was = was.clone();
            el().key(format!("pivot-idea-{n}"))
                .role("button")
                .label(idea.title.clone())
                .help(idea.title.clone())
                .focusable(true)
                .w_full()
                .h(28.0)
                .cursor(Cursor::Pointer)
                .hover(t.hover)
                .press(t.press)
                .child(small(idea.title, t.accent).truncate_fade())
                .on_press(move |s: &mut Canvas, tx: &mut Tx| {
                    if s.busy() || s.pressing {
                        return;
                    }
                    let Some(i) = s.still(&was, tx) else {
                        return;
                    };
                    if !s.project().tables[i]
                        .ideas
                        .iter()
                        .any(|now| now.pivot.same_definition(&idea.pivot))
                    {
                        s.refuse(STALE, tx);
                        return;
                    }
                    if s.project().tables[i]
                        .pivot
                        .as_ref()
                        .is_some_and(|p| p.same_definition(&idea.pivot))
                    {
                        return;
                    }
                    s.change_pivot(i, |pivot| *pivot = idea.pivot.clone(), tx);
                })
        }))
}
