//! Filtering only changes which rows are drawn. Cell addresses and formulas
//! continue to use the original row numbers.
use super::rules::population::Population;
use super::rules::{Test, describe, passes};
use super::{Project, Table, commands::Target};
use crate::engine::{Pos, Rect, Value, col_name};
use rune::{PopupItem, PopupMenu};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The rows a table shows: those that pass the test of every column that has one.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(from = "Saved")]
pub(super) struct Filter {
    columns: Vec<(u32, Keep)>,
    #[serde(skip)]
    pub(super) hidden: Vec<bool>,
}

// Recomputed visibility is not a new user action.
impl PartialEq for Filter {
    fn eq(&self, other: &Self) -> bool {
        self.columns == other.columns
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) enum Keep {
    /// What the cell shows is one of these. The empty one stands for blank cells.
    Values(BTreeSet<String>),
    /// It is none of these.
    Without(BTreeSet<String>),
    Rule(Test, Vec<String>),
}

/// Earlier versions kept one value of one column, where none meant any that isn't blank.
#[derive(Deserialize)]
#[serde(untagged)]
enum Saved {
    One { col: u32, value: Option<String> },
    Many { columns: Vec<(u32, Keep)> },
}

impl From<Saved> for Filter {
    fn from(saved: Saved) -> Self {
        let columns = match saved {
            Saved::Many { columns } => columns,
            Saved::One { col, value } => {
                let rule = || Keep::Rule(Test::Filled, vec![]);
                vec![(col, value.map_or_else(rule, Keep::only))]
            }
        };
        Self {
            columns,
            hidden: vec![],
        }
    }
}

impl Keep {
    fn prepared(
        &self,
        stats: Option<Arc<Population>>,
    ) -> (bool, impl Fn(&Value, &str) -> bool + '_) {
        let compare = match self {
            Self::Rule(test, values) => Some(super::rules::Comparison::new(*test, values)),
            _ => None,
        };
        let text = compare.as_ref().is_none_or(|c| c.needs_text());
        (text, move |value, shown| match &compare {
            Some(compare) => stats.as_ref().map_or_else(
                || compare.passes(value, shown),
                |stats| compare.population(stats, value),
            ),
            None => self.passes(value, shown),
        })
    }

    pub(super) fn only(value: String) -> Self {
        Self::Values(BTreeSet::from([value]))
    }

    pub(super) fn passes(&self, value: &Value, shown: &str) -> bool {
        match self {
            Self::Values(values) => values.contains(shown),
            Self::Without(values) => !values.contains(shown),
            Self::Rule(test, with) => passes(*test, with, value, shown),
        }
    }

    pub(super) fn describe(&self) -> String {
        match self {
            Self::Values(values) | Self::Without(values) => {
                let named = |v: &String| match &**v {
                    "" => "(Blank)".to_owned(),
                    v => v.replace(['\t', '\n', '\r'], " "),
                };
                let first: Vec<_> = values.iter().take(3).map(named).collect();
                let names = match values.len() {
                    0 => "Nothing".into(),
                    n if n > 3 => format!("{} and {} more", first.join(", "), n - 3),
                    _ => first.join(", "),
                };
                match self {
                    Self::Without(_) => format!("Not {names}"),
                    _ => names,
                }
            }
            Self::Rule(test, with) => describe(*test, with),
        }
    }
}

impl Keep {
    /// Lets the rows with one value through, or no longer. None once every row goes through.
    pub(super) fn toggled(
        keep: Option<&Self>,
        value: String,
        all: &[(String, Value)],
    ) -> Option<Self> {
        let toggle = |mut set: BTreeSet<String>| {
            if !set.remove(&value) {
                set.insert(value);
            }
            set
        };
        if let Some(Self::Values(values)) = keep {
            let values = toggle(values.clone());
            let every = all.iter().all(|(shown, _)| values.contains(shown));
            return (!every).then_some(Self::Values(values));
        }
        // What is left out is kept, so that a value typed later shows up, and one that is left
        // out stays that way while no cell has it.
        let out = match keep {
            Some(Self::Without(out)) => out.clone(),
            keep => {
                let hides = |value: &Value, shown: &str| {
                    keep.is_some_and(|keep| !keep.passes(value, shown))
                };
                let out = all.iter().filter(|(shown, value)| hides(value, shown));
                out.map(|(shown, _)| shown.clone()).collect()
            }
        };
        let out = toggle(out);
        (!out.is_empty()).then_some(Self::Without(out))
    }
}

impl Filter {
    pub(super) fn columns(&self) -> &[(u32, Keep)] {
        &self.columns
    }

    pub(super) fn on(&self, col: u32) -> Option<&Keep> {
        let found = self.columns.iter().find(|(c, _)| *c == col);
        found.map(|(_, keep)| keep)
    }

    /// Follows its columns where they went, and is gone once none of them is left.
    pub(super) fn moved(mut self, to: impl Fn(u32) -> Option<u32>) -> Option<Self> {
        self.columns.retain_mut(|(col, _)| {
            let there = to(*col);
            *col = there.unwrap_or(*col);
            there.is_some()
        });
        (!self.columns.is_empty()).then_some(self)
    }
}

impl Table {
    pub(super) fn row_visible(&self, row: u32) -> bool {
        self.row_shown(row) && !self.folded(row)
    }

    /// Whether a row shows as soon as no group around it is collapsed.
    pub(super) fn row_shown(&self, row: u32) -> bool {
        row < self.rows
            && !self.hidden_rows.contains(&row)
            && !self
                .filter
                .as_ref()
                .and_then(|f| f.hidden.get(row as usize))
                .copied()
                .unwrap_or(false)
    }

    /// The rows that a filter leaves out, by their place.
    pub(super) fn filtered(&self) -> &[bool] {
        self.filter.as_ref().map_or(&[], |filter| &filter.hidden)
    }

    pub(super) fn visible_rows(&self) -> impl DoubleEndedIterator<Item = u32> {
        (0..self.rows).filter(|&r| self.row_visible(r))
    }

    /// The same with those of collapsed groups, for what is about the whole table.
    pub(super) fn shown_rows(&self) -> impl DoubleEndedIterator<Item = u32> {
        (0..self.rows).filter(|&r| self.row_shown(r))
    }

    pub(super) fn first_row(&self) -> u32 {
        self.visible_rows().next().unwrap_or(0)
    }

    pub(super) fn row_slot(&self, row: u32) -> u32 {
        if self.filter.is_none() && self.hidden_rows.is_empty() && !self.has_folded() {
            return row;
        }
        self.visible_rows().take_while(|&r| r < row).count() as u32
    }

    pub(super) fn next_row(&self, row: u32, dy: i32) -> u32 {
        let mut next = row;
        for _ in 0..dy.unsigned_abs() {
            let candidate = if dy < 0 {
                (0..next).rev().find(|&r| self.row_visible(r))
            } else {
                (next + 1..self.rows).find(|&r| self.row_visible(r))
            };
            let Some(r) = candidate else { break };
            next = r;
        }
        next
    }

    // These offsets pin the headers to the canvas edges, stopping at the
    // opposite table edges. Pointer hit testing uses the same coordinates.
    pub(super) fn pinned(&self, pan: [f32; 2]) -> [f32; 2] {
        let [x, y] = self.position.get();
        let dx = if self.freeze_col {
            (-x - pan[0]).clamp(0.0, self.x(self.cols) - self.width(0))
        } else {
            0.0
        };
        let dy = if self.freeze_row {
            let most = (self.y(self.rows) - self.height(0)).max(0.0);
            (-y - pan[1] - self.title_height()).clamp(0.0, most)
        } else {
            0.0
        };
        [dx, dy]
    }
}

impl Project {
    pub(super) fn has_frozen(&self) -> bool {
        self.tables.iter().any(|t| t.freeze_row || t.freeze_col)
    }

    // A column selection anchors on a visible cell for editing and copying,
    // but still includes every physical row for structural commands.
    pub(super) fn whole_columns(&self) -> bool {
        let t = &self.tables[self.active.0];
        let (first, last) = (t.first_row(), t.rows - 1);
        // If a footer is all there is to see, it could just as well be only that row.
        let only_footer = first == last && t.is_footer(last);
        self.far.is_some_and(|p| p.row == last) && self.active.1.row == first && !only_footer
    }

    /// Makes a table larger, if it is smaller than this. Whole columns that are selected stay so.
    pub(super) fn grow(&mut self, i: usize, cols: u32, rows: u32) {
        let whole = self.active.0 == i && self.whole_columns();
        let t = &mut self.tables[i];
        let first = t.cols;
        let last = t.rows;
        (t.cols, t.rows) = (t.cols.max(cols), t.rows.max(rows));
        t.dress_columns(first, t.cols - first);
        let rows = t.rows;
        self.go_on(i, last, rows - last);
        self.following(|p| {
            if let Some(far) = p.far.as_mut().filter(|_| whole) {
                far.row = rows - 1;
            }
        });
    }

    /// Whether whole columns and whole rows are selected, as far as they show. Where nothing else
    /// shows, those whose hidden part is selected as well.
    pub(super) fn whole(&self) -> [bool; 2] {
        let (t, r) = (&self.tables[self.active.0], self.structure_range());
        let down =
            r.min.row <= t.first_row() && r.max.row >= t.visible_rows().next_back().unwrap_or(0);
        let across = r.min.col <= t.first_col() && r.max.col >= t.last_col();
        let all = [r.rows() == t.rows, r.cols() == t.cols];
        match down && across && all[0] != all[1] {
            true => all,
            false => [down, across],
        }
    }

    pub(super) fn structure_range(&self) -> Rect {
        let mut r = self.range();
        if !self.whole_columns() {
            return r;
        }
        r.min.row = 0;
        match self.by_heading() {
            true => r,
            false => self.tables[self.active.0].merges.grown(r),
        }
    }

    pub(super) fn clear_filter(&mut self, i: usize) {
        self.decimal_cache.set(None);
        let columns = self.active.0 == i && self.whole_columns();
        self.tables[i].filter = None;
        if columns {
            let row = self.tables[i].first_row();
            self.following(|p| p.active.1.row = row);
        }
        self.refresh_filters();
    }

    pub(super) fn refresh_filters(&mut self) {
        let columns = self.whole_columns();
        for _ in 0..=self.tables.len() {
            self.following(Self::filter_pass);
            if !self.results.ready() || self.results.rows_match(&self.tables) {
                break;
            }
            self.results.again(&self.tables);
        }
        self.refresh_sections();
        self.select_visible(columns);
    }

    fn filter_pass(&mut self) {
        self.decimal_cache.set(None);
        for (i, t) in self.tables.iter_mut().enumerate() {
            t.keep_some();
            let cols = t.cols;
            t.filter = (t.filter.take()).and_then(|f| f.moved(|c| (c < cols).then_some(c)));
            let populations: BTreeMap<_, _> = t
                .filter
                .as_ref()
                .into_iter()
                .flat_map(|f| &f.columns)
                .filter(|(_, keep)| matches!(keep, Keep::Rule(test, _) if test.population()))
                .map(|(col, _)| {
                    (
                        *col,
                        self.results
                            .population(t, i, [*col, *col, 0, t.rows - 1], false),
                    )
                })
                .collect();
            let closing = if populations.is_empty() {
                None
            } else {
                t.closing_row()
            };
            let Some(filter) = &mut t.filter else {
                continue;
            };
            filter.hidden.clear();
            let criteria: Vec<_> = filter
                .columns
                .iter()
                .map(|(col, keep)| (*col, keep.prepared(populations.get(col).cloned())))
                .collect();
            for r in 0..t.rows {
                let header = r == 0 && (t.sheet.header || t.freeze_row);
                let kept = header || (t.footer && r > 0 && r + 1 == t.rows) || closing == Some(r);
                let keep = criteria.iter().all(|(col, (text, matches))| {
                    let at = Pos::new(*col, r);
                    let shown = if *text {
                        self.results.display(i, at)
                    } else {
                        String::new()
                    };
                    matches(&self.results.value(i, at), &shown)
                });
                filter.hidden.push(!kept && !keep);
            }
            drop(criteria);
            if t.shown_rows().next().is_none() {
                // The header is always there, unless it was all that someone hid.
                t.hidden_rows.clear();
            }
        }
    }

    /// Takes the selection to cells that can be seen.
    pub(super) fn select_visible(&mut self, columns: bool) {
        let t = &self.tables[self.active.0];
        // One of the cells of a merged one may be hidden while others aren't.
        let at = t.holder(self.active.1);
        let shows = !t.area(at).is_single() && t.visible(at);
        if t.hidden_cols.contains(&self.active.1.col) && !shows {
            self.active.1.col = t.first_col();
            self.far = None;
        }
        if t.filter.is_none() && t.hidden_rows.is_empty() && !t.has_folded() {
            return;
        }
        let row = self.active.1.row.min(t.rows - 1);
        if columns {
            self.active.1.row = t.first_row();
        } else if t.row_shown(row) && t.folded(row) {
            if t.sections.opens() && !t.locked {
                // It takes the selection along to its group.
                return;
            }
            // Next to the group it was in.
            let above = t.next_row(row, -1);
            self.active.1.row = match t.row_visible(above) {
                true => above,
                false => t.next_row(row, 1),
            };
            self.far = None;
        } else if !t.row_visible(row) && !shows {
            self.active.1.row = t.first_row();
            self.far = None;
        } else if self.far.is_some_and(|p| !t.row_visible(p.row)) {
            self.far = None;
        }
    }

    /// `B (Sales)`, or `Column B` without a header.
    pub(super) fn column_title(&self, i: usize, col: u32) -> String {
        let (name, title) = (col_name(col), self.results.display(i, Pos::new(col, 0)));
        match self.tables[i].sheet.header && !title.is_empty() {
            true => format!("{name} ({title})"),
            false => format!("Column {name}"),
        }
    }

    /// What the cells of a column show, each once and in order.
    pub(super) fn column_values(&self, i: usize, col: u32) -> Vec<(String, Value)> {
        let t = &self.tables[i];
        let rows = u32::from(t.sheet.header || t.freeze_row)..t.rows;
        let mut values: BTreeMap<String, Value> = BTreeMap::new();
        for at in rows.filter(|&r| !t.is_footer(r)).map(|r| Pos::new(col, r)) {
            let shown = self.results.display(i, at);
            values
                .entry(shown)
                .or_insert_with(|| self.results.value(i, at));
        }
        let mut values: Vec<_> = values.into_iter().collect();
        // Blank cells come last, as they do when sorting.
        values
            .sort_by(|(a, x), (b, y)| (a.is_empty().cmp(&b.is_empty())).then_with(|| x.compare(y)));
        values
    }

    /// Changes which rows a column lets through. None lets all of them through.
    pub(super) fn keep_rows(&mut self, i: usize, col: u32, keep: Option<Keep>) {
        let columns = self.whole_columns();
        let mut filter = self.tables[i].filter.take().unwrap_or_default();
        filter.columns.retain(|(c, _)| *c != col);
        filter.columns.extend(keep.map(|keep| (col, keep)));
        filter.columns.sort_by_key(|(c, _)| *c);
        self.tables[i].filter = (!filter.columns.is_empty()).then_some(filter);
        if self.active.0 == i {
            if columns {
                self.following(|p| p.active.1.row = 0);
            } else {
                self.active.1.col = col;
                self.far = None;
            }
        }
        self.refresh_filters();
    }

    pub(super) fn filter_menu(&self, menu: PopupMenu, target: Target) -> PopupMenu {
        let i = self.active.0;
        let t = &self.tables[i];
        let mut menu = menu
            .separator()
            .item(PopupItem::new(
                "freeze-row",
                if t.freeze_row {
                    "Unfreeze First Row"
                } else {
                    "Freeze First Row"
                },
            ))
            .item(PopupItem::new(
                "freeze-col",
                if t.freeze_col {
                    "Unfreeze First Column"
                } else {
                    "Freeze First Column"
                },
            ));
        let values = |col: u32| {
            let chosen = t.filter.as_ref().and_then(|f| f.on(col));
            if matches!(chosen, Some(Keep::Rule(test, _)) if test.population()) {
                return PopupMenu::new().item(PopupItem::new(
                    format!("filter-more:{col}"),
                    "Several Values or a Rule…",
                ));
            }
            let has = |value: &str| matches!(chosen, Some(Keep::Values(v)) if v.contains(value));
            let filled = matches!(chosen, Some(Keep::Rule(Test::Filled, _)));
            let mut choices = PopupMenu::new()
                .item(PopupItem::new(
                    format!("filter-more:{col}"),
                    "Several Values or a Rule…",
                ))
                .separator()
                .item(PopupItem::new(format!("filter:{col}:filled"), "Nonblank").checked(filled))
                .item(PopupItem::new(format!("filter:{col}:blank"), "Blank").checked(has("")));
            let mut seen = BTreeSet::new();
            let rows = u32::from(t.sheet.header || t.freeze_row)..t.rows;
            for r in rows.filter(|&r| !t.is_footer(r)) {
                let value = self.results.display(i, Pos::new(col, r));
                if value.is_empty() || !seen.insert(value.clone()) {
                    continue;
                }
                if seen.len() == 1 {
                    choices = choices.separator();
                }
                let checked = has(&value);
                let label: String = value
                    .replace(['\t', '\n', '\r'], " ")
                    .chars()
                    .take(60)
                    .collect();
                choices = choices
                    .item(PopupItem::new(format!("filter:{col}:{r}"), label).checked(checked));
            }
            choices
        };
        menu = match target {
            Target::Column(c) | Target::Cell(Pos { col: c, .. }) => {
                menu.submenu(format!("Filter by {}", self.column_title(i, c)), values(c))
            }
            Target::Row(_) | Target::All => {
                let mut by = PopupMenu::new();
                for c in 0..t.cols {
                    by = by.submenu(self.column_title(i, c), values(c));
                }
                menu.submenu("Filter Rows By", by)
            }
        };
        if t.filter.is_some() {
            menu = menu.item(PopupItem::new("filter-clear", "Clear Filter"));
        }
        menu
    }

    pub(super) fn filter_command(&mut self, id: &str) {
        let i = self.active.0;
        let table = &mut self.tables[i];
        match id {
            "freeze-row" => table.freeze_row = !table.freeze_row,
            "freeze-col" => table.freeze_col = !table.freeze_col,
            "filter-clear" => return self.clear_filter(i),
            _ => {
                let Some((col, which)) =
                    id.strip_prefix("filter:").and_then(|id| id.split_once(':'))
                else {
                    return;
                };
                let Some(col) = col.parse::<u32>().ok().filter(|&c| c < table.cols) else {
                    return;
                };
                if matches!(table.filter.as_ref().and_then(|f| f.on(col)),
                    Some(Keep::Rule(test, _)) if test.population())
                {
                    return;
                }
                let keep = match which {
                    "filled" => Keep::Rule(Test::Filled, vec![]),
                    "blank" => Keep::only(String::new()),
                    _ => {
                        let Some(r) = which.parse::<u32>().ok().filter(|&r| r < table.rows) else {
                            return;
                        };
                        Keep::only(self.results.display(i, Pos::new(col, r)))
                    }
                };
                // Choosing it again takes it back.
                let on = self.tables[i].filter.as_ref().and_then(|f| f.on(col));
                let checked = match (on, &keep) {
                    (Some(Keep::Values(on)), Keep::Values(value)) => value.is_subset(on),
                    (on, keep) => on == Some(keep),
                };
                let keep = (!checked).then_some(keep);
                return self.keep_rows(i, col, keep);
            }
        }
        self.refresh_filters();
    }
}
