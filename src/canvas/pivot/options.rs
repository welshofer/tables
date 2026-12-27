//! The inspector of a pivot table: which columns of its source become its rows and its columns, and
//! which ones are summed up.

use super::{Group, How, Measure, Pivot, changes_cells};
use crate::canvas::rules::{remove, small};
use crate::canvas::{Canvas, Project, Table, names};
use crate::engine::{Pos, Value, col_name};
use crate::theme::{Theme, font, icons};
use rune::{Cursor, El, PopupEntry, PopupItem, PopupMenu, Tx, col, el, icon, row, text};
use uuid::Uuid;

const STALE: &str = "The fields changed while the menu was open. Choose again.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Rows,
    Cols,
    Values,
}

impl Part {
    const ALL: [Self; 3] = [Self::Rows, Self::Cols, Self::Values];

    fn key(self) -> &'static str {
        match self {
            Self::Rows => "rows",
            Self::Cols => "cols",
            Self::Values => "values",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Rows => "Rows",
            Self::Cols => "Columns",
            Self::Values => "Values",
        }
    }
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

impl Pivot {
    fn groups(&mut self, part: Part) -> [&mut Vec<Group>; 2] {
        match part {
            Part::Cols => [&mut self.cols, &mut self.rows],
            _ => [&mut self.rows, &mut self.cols],
        }
    }

    /// What someone chose for the `n`th field of a part.
    fn change(&mut self, part: Part, n: usize, id: &str) {
        let how = How::ALL.into_iter().find(|how| how.name() == id);
        if let (Some(how), Some(value)) = (how, self.values.get_mut(n)) {
            value.how = how;
        } else if part == Part::Values {
            shift(&mut self.values, n, id);
        } else {
            let [own, other] = self.groups(part);
            match id {
                "across" if n < own.len() => other.push(own.remove(n)),
                _ => shift(own, n, id),
            }
        }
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

    /// What a column of the source is called here, with its letter if others are headed the same.
    fn field_name(&self, source: usize, col: u32) -> String {
        let t = &self.tables[source];
        let name = |col| t.field(&self.results, source, col);
        let own = name(col);
        let mut others = (0..t.cols).filter(|other| *other != col);
        match others.any(|other| names::same(&name(other), &own)) {
            true => format!("{own} ({})", col_name(col)),
            false => own,
        }
    }

    /// The columns that can become a field of a part, with what they are called.
    fn free_fields(&self, i: usize, part: Part) -> Vec<(u32, String)> {
        let (Some(pivot), Some(source)) = (&self.tables[i].pivot, self.pivot_source(i)) else {
            return vec![];
        };
        // A column can be summed up in several ways, but grouping by it twice says nothing new.
        let used = |col: u32| {
            let mut groups = pivot.rows.iter().chain(&pivot.cols);
            part != Part::Values && groups.any(|g| g.col == col)
        };
        let free = (0..self.tables[source].cols).filter(|col| !used(*col));
        free.map(|col| (col, self.field_name(source, col)))
            .collect()
    }

    /// Adds up a column with numbers and counts any other.
    fn usual(&self, i: usize, col: u32) -> How {
        let Some(source) = self.pivot_source(i) else {
            return How::Count;
        };
        let first = u32::from(self.tables[source].sheet.header);
        let (mut numbers, mut others) = (0, 0);
        for row in first..self.tables[source].rows {
            match self.results.value(source, Pos::new(col, row)) {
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
    table: Uuid,
    pivot: Pivot,
    /// How often columns had moved on the canvas by then.
    reshaped: u64,
}

impl Canvas {
    fn opened(&self, i: usize) -> Option<Opened> {
        let table = &self.project().tables[i];
        let pivot = table.pivot.clone()?;
        Some(Opened {
            table: table.id,
            pivot,
            reshaped: self.project().reshaped,
        })
    }

    /// Where a menu's pivot table is, if its fields are still the same.
    fn still(&mut self, was: &Opened, tx: &mut Tx) -> Option<usize> {
        let p = self.project();
        let same = |t: &Table| t.id == was.table && t.pivot.as_ref() == Some(&was.pivot);
        let i = p.tables.iter().position(same);
        let i = i.filter(|_| p.reshaped == was.reshaped);
        if i.is_none() {
            self.refuse(STALE, tx);
        }
        i
    }

    fn change_pivot(&mut self, i: usize, change: impl FnOnce(&mut Pivot), tx: &mut Tx) {
        self.finish(true, tx);
        self.notice = None;
        let p = self.project_mut();
        if let Some(pivot) = p.tables.get_mut(i).and_then(|t| t.pivot.as_mut()) {
            change(pivot);
        }
        p.recalculate();
        tx.instant();
    }

    fn add_field(&mut self, i: usize, part: Part, tx: &mut Tx) {
        let free = self.project().free_fields(i, part).into_iter();
        let Some(was) = self.opened(i) else { return };
        let menu = free.fold(PopupMenu::new(), |menu, (col, name)| {
            menu.item(PopupItem::new(col.to_string(), name))
        });
        let key = format!("pivot-add-{}", part.key());
        tx.popup_menu(menu, key, move |s: &mut Canvas, id, tx| {
            let picked = id.and_then(|id| id.parse().ok());
            let Some(col) = picked else { return };
            let Some(i) = s.still(&was, tx) else { return };
            let how = s.project().usual(i, col);
            let add = |pivot: &mut Pivot| match part {
                Part::Values => pivot.values.push(Measure { col, how }),
                _ => pivot.groups(part)[0].push(Group { col }),
            };
            s.change_pivot(i, add, tx);
        });
    }

    /// The menu of one field.
    fn choose_field(&mut self, i: usize, part: Part, n: usize, tx: &mut Tx) {
        let Some(was) = self.opened(i) else { return };
        let pivot = &was.pivot;
        let count = match part {
            Part::Rows => pivot.rows.len(),
            Part::Cols => pivot.cols.len(),
            Part::Values => pivot.values.len(),
        };
        let mut menu = PopupMenu::new();
        if let Some(now) = pivot.values.get(n).filter(|_| part == Part::Values) {
            for how in How::ALL {
                menu = menu.item(PopupItem::new(how.name(), how.name()).checked(how == now.how));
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
        };
        menu = menu.separator().item(PopupItem::new("remove", "Remove"));
        let key = format!("pivot-{}-{n}", part.key());
        tx.popup_menu(menu, key, move |s: &mut Canvas, id, tx| {
            let Some(id) = id else { return };
            if let Some(i) = s.still(&was, tx) {
                s.change_pivot(i, |pivot| pivot.change(part, n, id), tx);
            }
        });
    }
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

/// The fields of a pivot table, part by part.
pub(in crate::canvas) fn page(s: &Canvas, i: usize, t: &Theme) -> El {
    let p = s.project();
    let (Some(pivot), Some(source)) = (&p.tables[i].pivot, p.pivot_source(i)) else {
        return col();
    };
    let name = |col| p.field_name(source, col);
    let parts = Part::ALL.map(|part| {
        let fields: Vec<_> = match part {
            Part::Rows => pivot.rows.iter().map(|g| (name(g.col), None)).collect(),
            Part::Cols => pivot.cols.iter().map(|g| (name(g.col), None)).collect(),
            Part::Values => {
                let values = pivot.values.iter();
                values.map(|m| (name(m.col), Some(m.how))).collect()
            }
        };
        let empty = fields.is_empty();
        let fields = fields.into_iter().enumerate().map(|(n, (name, how))| {
            let what = how.map_or_else(|| name.clone(), |how| format!("{name}, {}", how.name()));
            let choose = row()
                .key(format!("pivot-{}-{n}", part.key()))
                .role("button")
                .label(format!("{what}. {}", part.title()))
                .help("Change this field")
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
            let remove = remove(
                t,
                format!("pivot-remove-{}-{n}", part.key()),
                &format!("{what} from {}", part.title().to_lowercase()),
                t.muted,
            )
            .on_press(move |s: &mut Canvas, tx: &mut Tx| {
                s.change_pivot(i, |pivot| pivot.change(part, n, "remove"), tx);
            });
            row()
                .w_full()
                .pr(3.0)
                .items_center()
                .radius(6.0)
                .fill(t.field)
                .child(choose)
                .child(remove)
        });
        let hint = match part {
            Part::Rows => "One row for each different value",
            Part::Cols => "One column for each different value",
            Part::Values => "What to work out for each group",
        };
        let hint = empty.then(|| {
            let hint = text(hint).font(font(11.5, 400.0)).color(t.muted);
            hint.w_full().wrap()
        });
        // Every column can be summed up as often as someone likes, but only group once.
        let grouped = pivot.rows.len() + pivot.cols.len();
        let none = part != Part::Values && grouped >= p.tables[source].cols as usize;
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
        col()
            .w_full()
            .gap(6.0)
            .mb(10.0)
            .child(
                row()
                    .w_full()
                    .items_center()
                    .child(title.grow(1.0))
                    .child(add),
            )
            .children(fields)
            .children(hint)
    });
    col().w_full().children(parts)
}
