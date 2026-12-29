use super::{Canvas, Table, count, rules::finish};
use crate::engine::{Pos, Rect, Splice, Value, value};
use crate::theme::{Theme, font};
use crate::ui;
use rune::{El, Key, KeyEvent, LiveRegion, Mods, ScrollSpec, Tx, col, row, text};
use rune_kit::Checkbox;
use std::collections::{BTreeSet, HashMap};
use uuid::Uuid;

pub(super) struct Draft {
    project: Uuid,
    table: Uuid,
    before: Table,
    values: Vec<(u32, Vec<Value>)>,
    columns: BTreeSet<u32>,
    selected: BTreeSet<u32>,
    labels: Vec<String>,
    rows: Vec<u32>,
    skipped: usize,
    empty: bool,
}

fn button(
    t: &Theme,
    key: &'static str,
    label: &'static str,
    action: fn(&mut Canvas, &mut Tx),
) -> El {
    finish(t, key, label)
        .w(0.0)
        .grow(1.0)
        .on_press(action)
        .on_key(move |s: &mut Canvas, ev: &KeyEvent, tx: &mut Tx| {
            if ev.mods == Mods::default()
                && (ev.key == Key::Enter || ev.key == Key::Text(" ".into()))
            {
                action(s, tx);
                true
            } else {
                false
            }
        })
}

fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Num(_), Value::Num(_)) => a.compare(b).is_eq(),
        (Value::Text(a), Value::Text(b)) => a == b,
        (Value::Bool(a), Value::Bool(b)) => a == b,
        (Value::Empty, Value::Empty) => true,
        (Value::Spark(a), Value::Spark(b)) => {
            a.len() == b.len()
                && a.iter()
                    .zip(b.iter())
                    .all(|(&a, &b)| Value::Num(a).compare(&Value::Num(b)).is_eq())
        }
        _ => false,
    }
}

impl Draft {
    fn noun(&self) -> &'static str {
        if self.empty {
            "empty row"
        } else {
            "duplicate row"
        }
    }

    fn found(&self) -> String {
        if self.empty {
            format!("{} can be deleted.", count(self.rows.len(), self.noun()))
        } else {
            let mut found = format!(
                "{} found. The first row stays.",
                count(self.rows.len(), self.noun())
            );
            if self.skipped > 0 {
                found.push_str(&format!(
                    " {} with errors skipped.",
                    count(self.skipped, "row")
                ));
            }
            if self.merged() {
                found.push_str(" Unmerge the cells that span several rows before deleting them.");
            }
            found
        }
    }

    /// Whether a merged cell goes through one of the rows that were found.
    fn merged(&self) -> bool {
        let areas = self.before.merges.iter().filter(|area| area.rows() > 1);
        let mut rows = areas.map(|area| area.min.row..=area.max.row);
        rows.any(|rows| {
            let next = self.rows.partition_point(|row| row < rows.start());
            self.rows.get(next).is_some_and(|row| rows.contains(row))
        })
    }

    fn refresh(&mut self) {
        self.rows.clear();
        self.skipped = 0;
        if self.empty {
            let mut filled: BTreeSet<_> = self
                .before
                .sheet
                .cells()
                .iter()
                .filter(|(at, cell)| {
                    at.col < self.before.cols && (!cell.input.is_empty() || cell.note.is_some())
                })
                .map(|(at, _)| at.row)
                .collect();
            for area in self.before.merges.iter().filter(|area| area.rows() > 1) {
                filled.extend(area.min.row..=area.max.row);
            }
            self.rows = self
                .values
                .iter()
                .map(|(r, _)| *r)
                .filter(|r| !filled.contains(r))
                .collect();
            if self.rows.len() == self.values.len() && !self.rows.is_empty() {
                self.rows.remove(0);
            }
            return;
        }
        if self.columns.is_empty() {
            return;
        }
        let mut seen: HashMap<Vec<String>, Vec<usize>> = HashMap::new();
        for (index, (row, values)) in self.values.iter().enumerate() {
            if self.columns.iter().all(|&c| {
                matches!(&values[c as usize], Value::Empty)
                    || matches!(&values[c as usize], Value::Text(s) if s.is_empty())
            }) {
                continue;
            }
            let key: Option<Vec<_>> = self
                .columns
                .iter()
                .map(|&c| {
                    Some(match &values[c as usize] {
                        Value::Empty => "e".into(),
                        Value::Num(n) => format!("n{}", value::general(*n + 0.0, 14)),
                        Value::Text(s) => format!("t{s}"),
                        Value::Bool(b) => format!("b{b}"),
                        Value::Spark(ns) => format!(
                            "s{:?}",
                            ns.iter()
                                .map(|n| value::general(*n + 0.0, 14))
                                .collect::<Vec<_>>()
                        ),
                        Value::Err(_) => return None,
                    })
                })
                .collect();
            let Some(key) = key else {
                self.skipped += 1;
                continue;
            };
            let bucket = seen.entry(key).or_default();
            if bucket.iter().any(|&old| {
                self.columns
                    .iter()
                    .all(|&c| same(&self.values[old].1[c as usize], &values[c as usize]))
            }) {
                self.rows.push(*row);
            } else {
                bucket.push(index);
            }
        }
    }
}

impl Canvas {
    fn tidy_cut_waiting(&self) -> bool {
        self.table_clip.as_ref().is_some_and(|c| !c.single_object())
            || (0..self.project().tables.len()).any(|i| self.cut_from(i))
    }

    fn refuse_tidy_cut(&mut self, tx: &mut Tx) {
        let message = if self.table_clip.as_ref().is_some_and(|c| !c.single_object()) {
            "Finish any table cut, then copy a cell before removing rows."
        } else {
            "Finish the cut-and-paste operation before removing rows."
        };
        self.refuse(message, tx);
    }

    pub(super) fn show_duplicates(&mut self, tx: &mut Tx) {
        self.show_rows(false, tx);
    }

    pub(super) fn show_empty_rows(&mut self, tx: &mut Tx) {
        self.show_rows(true, tx);
    }

    fn show_rows(&mut self, empty: bool, tx: &mut Tx) {
        let Some(i) = self.transpose_choice() else {
            self.refuse("Select one table to find rows to remove.", tx);
            return;
        };
        let p = self.project();
        let t = &p.tables[i];
        if t.pivot.is_some() {
            self.is_fixed(tx);
            return;
        }
        if t.sheet_id.is_some() {
            self.refuse(
                "Duplicate this Google-linked table before removing rows.",
                tx,
            );
            return;
        }
        if self.cut_from(i) || (empty && self.tidy_cut_waiting()) {
            self.refuse_tidy_cut(tx);
            return;
        }
        let last = t
            .sheet
            .cells()
            .iter()
            .filter(|(pos, cell)| pos.col < t.cols && pos.row < t.rows && !cell.input.is_empty())
            .map(|(pos, _)| pos.row)
            .max()
            .unwrap_or(0);
        let all = Rect::new(Pos::new(0, 0), Pos::new(t.cols - 1, last));
        let total = t.total_row(&p.results, i).filter(|&r| !t.is_footer(r)).or_else(|| {
            t.sheet.sort_within(all).filter(|r| r.max.row < last).map(|_| last)
        }).or_else(|| {
            (0..t.cols).any(|c| matches!(p.results.value(i, Pos::new(c, last)), Value::Text(s)
                if s.trim().eq_ignore_ascii_case("total") || s.trim().eq_ignore_ascii_case("grand total")))
                .then_some(last)
        });
        let values = t
            .visible_rows()
            .filter(|&r| !(t.sheet.header && r == 0) && !t.is_footer(r) && Some(r) != total)
            .map(|r| {
                (
                    r,
                    (0..if empty { 0 } else { t.cols })
                        .map(|c| p.results.value(i, Pos::new(c, r)))
                        .collect(),
                )
            })
            .collect();
        let selected = if p.cells_selected() && p.active.0 == i {
            t.visible_cols()
                .filter(|c| (p.range().min.col..=p.range().max.col).contains(c))
                .collect()
        } else {
            BTreeSet::new()
        };
        let labels = (0..t.cols)
            .map(|c| {
                let name = t.field(&p.results, i, c);
                if t.col_visible(c) {
                    name
                } else {
                    format!("{name} (Hidden)")
                }
            })
            .collect();
        let mut draft = Draft {
            project: p.id,
            table: t.id,
            before: t.clone(),
            values,
            columns: (0..t.cols).collect(),
            selected,
            labels,
            rows: vec![],
            skipped: 0,
            empty,
        };
        draft.refresh();
        if empty {
            tx.announce(draft.found(), LiveRegion::Polite);
        }
        self.duplicates = Some(draft);
        tx.focus("duplicates-cancel", false);
        tx.instant();
    }

    pub(super) fn dismiss_duplicates(&mut self, tx: &mut Tx) {
        self.duplicates = None;
        tx.blur();
        tx.instant();
    }

    fn duplicate_columns(&mut self, column: Option<u32>, selected: bool, tx: &mut Tx) {
        let Some(draft) = &mut self.duplicates else {
            return;
        };
        if let Some(column) = column {
            if !draft.columns.remove(&column) {
                draft.columns.insert(column);
            }
        } else {
            draft.columns = if selected {
                draft.selected.clone()
            } else {
                (0..draft.before.cols).collect()
            };
        }
        draft.refresh();
        tx.announce(
            format!("{} found.", count(draft.rows.len(), "duplicate row")),
            LiveRegion::Polite,
        );
        tx.instant();
    }

    fn delete_duplicates(&mut self, tx: &mut Tx) {
        if self.duplicates.as_ref().is_some_and(|d| d.empty) && self.tidy_cut_waiting() {
            self.dismiss_duplicates(tx);
            self.refuse_tidy_cut(tx);
            return;
        }
        let Some(draft) = self.duplicates.take_if(|draft| !draft.merged()) else {
            return;
        };
        let p = self.project();
        let i = p.tables.iter().position(|t| t.id == draft.table);
        let valid = p.id == draft.project
            && i.is_some_and(|i| {
                draft.before.same(&p.tables[i])
                    && p.tables[i].sheet_id.is_none()
                    && p.tables[i].pivot.is_none()
                    && draft.rows.iter().all(|&r| p.tables[i].row_visible(r))
                    && draft.values.iter().all(|(r, values)| {
                        values
                            .iter()
                            .enumerate()
                            .all(|(c, v)| p.results.value(i, Pos::new(c as u32, *r)) == *v)
                    })
            });
        if !valid {
            self.refuse(
                "The table changed while the preview was open. Find rows again.",
                tx,
            );
            tx.blur();
            return;
        }
        if draft.rows.is_empty() {
            self.say(
                if draft.empty {
                    "No empty rows can be deleted."
                } else {
                    "No duplicate rows found."
                }
                .into(),
                tx,
            );
            tx.blur();
            return;
        }
        let i = i.unwrap();
        let mut groups: Vec<(u32, u32)> = vec![];
        for &r in &draft.rows {
            match groups.last_mut().filter(|(at, n)| *at + *n == r) {
                Some((_, n)) => *n += 1,
                None => groups.push((r, 1)),
            }
        }
        let p = self.project_mut();
        let active = p.active;
        let far = p.far;
        let mut cell = if active.0 == i {
            active.1
        } else {
            p.tables[i].first_cell()
        };
        p.active = (i, cell);
        for (at, n) in groups.into_iter().rev() {
            let edit = Splice {
                cols: false,
                at,
                count: -i64::from(n),
            };
            cell = edit.moved_pos(cell).unwrap_or(Pos::new(cell.col, at));
            p.splice(edit);
            p.tables[i].rows -= n;
        }
        if active.0 == i {
            p.active.1 = p.tables[i].clamp(cell);
            p.far = None;
        } else {
            p.active = active;
            p.far = far;
        }
        p.recalculate();
        if p.active.0 == i && p.cells_selected() {
            self.keep_in_view(i, self.project().active.1);
        }
        tx.blur();
        self.say(
            format!("{} deleted.", count(draft.rows.len(), draft.noun())),
            tx,
        );
        tx.instant();
    }
}

pub(super) fn panel(s: &Canvas, t: &Theme, w: f32, h: f32) -> Option<El> {
    let draft = s.duplicates.as_ref()?;
    let kit = ui::kit(t);
    let boxes = (0..draft.before.cols).filter(|_| !draft.empty).map(|c| {
        Checkbox::new(draft.columns.contains(&c))
            .label(draft.labels[c as usize].clone())
            .on_toggle_tx(move |s: &mut Canvas, tx: &mut Tx| {
                s.duplicate_columns(Some(c), false, tx)
            })
            .build(&kit)
            .key(format!("duplicates-column-{c}"))
            .h(26.0)
    });
    let width = 460.0_f32.min(w - 32.0);
    let height = (if draft.empty { 280.0_f32 } else { 440.0_f32 }).min(h - 32.0);
    let title = if draft.empty {
        "Delete Empty Rows"
    } else {
        "Delete Duplicate Rows"
    };
    let found = draft.found();
    let detail = if draft.empty {
        "Only visible body rows with no typed values or notes are removed. Formatting is ignored. Rows that share a merged cell stay, and one visible body row if all are empty."
    } else {
        "Compare the checked columns’ values, not formatting. Only visible body rows with a checked value are compared; all columns includes hidden columns. Whole duplicate rows and their notes are deleted."
    };
    let numbers = draft
        .rows
        .iter()
        .take(8)
        .map(|r| (r + 1).to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let numbers = format!(
        "Rows to delete: {numbers}{}",
        if draft.rows.len() > 8 { ", …" } else { "" }
    );
    Some(
        col()
            .key("duplicates-dialog")
            .role("dialog")
            .label(title)
            .modal_tx(true, Canvas::dismiss_duplicates)
            .absolute((w - width) / 2.0, (h - height) / 2.0)
            .size(width, height)
            .padding(16.0)
            .gap(10.0)
            .radius(12.0)
            .fill(t.panel)
            .border(1.0, t.edge)
            .child(text(title).font(font(16.0, 650.0)).color(t.text))
            .child(
                text(found.clone())
                    .label(found)
                    .key("duplicates-count")
                    .role("status")
                    .font(font(13.0, 450.0))
                    .color(t.text)
                    .max_lines(3),
            )
            .child(
                text(detail)
                    .font(font(12.0, 400.0))
                    .color(t.muted)
                    .max_lines(4),
            )
            .children((!draft.empty).then(|| {
                row()
                    .gap(8.0)
                    .child(button(t, "duplicates-all", "Use All Columns", |s, tx| {
                        s.duplicate_columns(None, false, tx)
                    }))
                    .child(
                        button(t, "duplicates-selected", "Use Selected Columns", |s, tx| {
                            s.duplicate_columns(None, true, tx)
                        })
                        .disabled(draft.selected.is_empty()),
                    )
            }))
            .children((draft.empty && !draft.rows.is_empty()).then(|| {
                text(numbers.clone())
                    .label(numbers)
                    .font(font(13.0, 400.0))
                    .color(t.text)
            }))
            .child(
                col()
                    .key("duplicates-columns")
                    .gap(4.0)
                    .grow(1.0)
                    .min_h(0.0)
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    })
                    .children(boxes),
            )
            .child(
                row()
                    .gap(8.0)
                    .child(button(
                        t,
                        "duplicates-cancel",
                        "Cancel",
                        Canvas::dismiss_duplicates,
                    ))
                    .child(
                        button(
                            t,
                            "duplicates-delete",
                            "Delete Rows",
                            Canvas::delete_duplicates,
                        )
                        .disabled(draft.rows.is_empty() || draft.merged()),
                    ),
            ),
    )
}
