//! Filtering only changes which rows are drawn. Cell addresses and formulas
//! continue to use the original row numbers.
use super::{Project, Table, commands::Target, view::CELL_H};
use crate::engine::{Pos, Rect, col_name};
use rune::{PopupItem, PopupMenu};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Filter {
    pub(super) col: u32,
    // None means nonblank. An empty string selects blank cells.
    value: Option<String>,
    #[serde(skip)]
    hidden: Vec<bool>,
}

impl Table {
    pub(super) fn row_visible(&self, row: u32) -> bool {
        row < self.rows
            && !self
                .filter
                .as_ref()
                .and_then(|f| f.hidden.get(row as usize))
                .copied()
                .unwrap_or(false)
    }

    pub(super) fn visible_rows(&self) -> impl DoubleEndedIterator<Item = u32> {
        (0..self.rows).filter(|&r| self.row_visible(r))
    }

    pub(super) fn first_row(&self) -> u32 {
        self.visible_rows().next().unwrap_or(0)
    }

    pub(super) fn row_slot(&self, row: u32) -> u32 {
        if self.filter.is_none() {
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
            (-x - pan[0]).clamp(0.0, self.x(self.cols) - self.sheet.width(0))
        } else {
            0.0
        };
        let dy = if self.freeze_row {
            let last = self.row_slot(self.rows).saturating_sub(1);
            (-y - pan[1] - super::view::TITLE).clamp(0.0, last as f32 * CELL_H)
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
    fn whole_columns(&self) -> bool {
        let t = &self.tables[self.active.0];
        self.far.is_some_and(|p| p.row + 1 == t.rows) && self.active.1.row == t.first_row()
    }

    pub(super) fn structure_range(&self) -> Rect {
        let mut r = self.range();
        if self.whole_columns() {
            r.min.row = 0;
        }
        r
    }

    pub(super) fn clear_filter(&mut self, i: usize) {
        if self.active.0 == i && self.whole_columns() {
            self.active.1.row = 0;
        }
        self.tables[i].filter = None;
    }

    pub(super) fn refresh_filters(&mut self) {
        let columns = self.whole_columns();
        for (i, t) in self.tables.iter_mut().enumerate() {
            let Some(filter) = &mut t.filter else {
                continue;
            };
            if filter.col >= t.cols {
                t.filter = None;
                continue;
            }
            filter.hidden.clear();
            for r in 0..t.rows {
                let header = r == 0 && (t.sheet.header || t.freeze_row);
                let kept = header || (t.footer && r > 0 && r + 1 == t.rows);
                let shown = self.results.display(i, Pos::new(filter.col, r));
                let keep = filter
                    .value
                    .as_ref()
                    .map_or(!shown.is_empty(), |v| v == &shown);
                filter.hidden.push(!kept && !keep);
            }
        }
        let t = &self.tables[self.active.0];
        if t.filter.is_none() {
            return;
        }
        if columns {
            self.active.1.row = t.first_row();
        } else if !t.row_visible(self.active.1.row) {
            self.active.1.row = t.first_row();
            self.far = None;
        } else if self.far.is_some_and(|p| !t.row_visible(p.row)) {
            self.far = None;
        }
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
            let chosen = t.filter.as_ref().filter(|f| f.col == col);
            let mut choices = PopupMenu::new()
                .item(
                    PopupItem::new(format!("filter:{col}:filled"), "Nonblank")
                        .checked(chosen.is_some_and(|f| f.value.is_none())),
                )
                .item(
                    PopupItem::new(format!("filter:{col}:blank"), "Blank")
                        .checked(chosen.is_some_and(|f| f.value.as_deref() == Some(""))),
                );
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
                let checked = chosen.is_some_and(|f| f.value.as_ref() == Some(&value));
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
        let label = |col: u32| {
            let name = col_name(col);
            let title = self.results.display(i, Pos::new(col, 0));
            if t.sheet.header && !title.is_empty() {
                format!("{name} ({title})")
            } else {
                format!("Column {name}")
            }
        };
        menu = match target {
            Target::Column(c) | Target::Cell(Pos { col: c, .. }) => {
                menu.submenu(format!("Filter by {}", label(c)), values(c))
            }
            Target::Row(_) | Target::All => {
                let mut by = PopupMenu::new();
                for c in 0..t.cols {
                    by = by.submenu(label(c), values(c));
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
        let columns = self.whole_columns();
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
                let value = match which {
                    "filled" => None,
                    "blank" => Some(String::new()),
                    _ => {
                        let Some(r) = which.parse::<u32>().ok().filter(|&r| r < table.rows) else {
                            return;
                        };
                        Some(self.results.display(i, Pos::new(col, r)))
                    }
                };
                table.filter = Some(Filter {
                    col,
                    value,
                    hidden: vec![],
                });
                if columns {
                    self.active.1.row = 0;
                } else {
                    self.active.1.col = col;
                    self.far = None;
                }
            }
        }
        self.refresh_filters();
    }
}
