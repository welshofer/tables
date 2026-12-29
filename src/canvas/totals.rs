//! Totals are ordinary formulas, entered together without replacing data.

use super::layout::{MAX_TABLE_COLS, MAX_TABLE_ROWS};
use super::{Canvas, Project, Table};
use crate::engine::parse::Expr;
use crate::engine::{Format, Pos, Rect, Value};
use rune::{LiveRegion, Tx};

const NO_NUMBERS: &str =
    "Select numbers, or empty cells below or beside numbers, to insert a total.";
const NO_ROOM: &str = "There’s no room for an empty total cell in this table.";
const FOOTER_FULL: &str =
    "This cell already has something in it. Clear it or choose another column.";

impl Table {
    /// Whether a cell can be seen, or could be if no group was collapsed. Totals don't change then.
    fn counts(&self, at: Pos) -> bool {
        let area = self.area(at);
        at == area.min
            && (area.min.col..=area.max.col).any(|col| self.col_visible(col))
            && (area.min.row..=area.max.row).any(|row| self.row_shown(row))
    }
}

impl Project {
    fn subtotal(&self, at: Pos) -> bool {
        let t = &self.tables[self.active.0];
        let input = super::names::tidy(t.sheet.input(at));
        input.starts_with("=SUBTOTAL(")
            && t.sheet
                .closing_total(at, |input| super::names::local_expression(input, &t.name))
    }

    fn repeatable_total(&self, at: Pos) -> bool {
        let t = &self.tables[self.active.0];
        let input = super::names::tidy(t.sheet.input(at));
        let refs = super::names::references(&input);
        let subtotal = self.subtotal(at) && refs.len() == 1;
        // Older filtered totals wrote separated runs.
        let split = refs.len() > 1
            && ["SUM", "AVERAGE", "MIN", "MAX", "COUNT"]
                .iter()
                .any(|name| input.starts_with(&format!("={name}(")))
            && refs.windows(2).all(|pair| {
                pair[0].reference.rect().max.row + 1 < pair[1].reference.rect().min.row
            });
        (subtotal || split)
            && t.sheet
                .closing_total(at, |input| super::names::local_expression(input, &t.name))
    }

    fn prior_total(&self, at: Pos) -> Option<Rect> {
        if !self.repeatable_total(at) {
            return None;
        }
        let t = &self.tables[self.active.0];
        let refs = super::names::references(t.sheet.input(at));
        let first = refs.iter().map(|r| r.reference.rect().min.row).min()?;
        let last = refs.iter().map(|r| r.reference.rect().max.row).max()?;
        Some(Rect::new(Pos::new(at.col, first), Pos::new(at.col, last)))
    }

    fn matching_single_total(&self, at: Pos, function: &str) -> Option<Rect> {
        let t = &self.tables[self.active.0];
        let Expr::Call(name, args) = super::names::local_expression(t.sheet.input(at), &t.name)?
        else {
            return None;
        };
        let [Expr::Ref(reference)] = args.as_slice() else {
            return None;
        };
        let source = reference.rect();
        (name == function
            && source.is_single()
            && t.sheet
                .closing_total(at, |input| super::names::local_expression(input, &t.name)))
        .then_some(source)
    }

    fn total_input(&self, at: Pos, source: Rect, function: &str) -> String {
        let t = &self.tables[self.active.0];
        let input = super::names::tidy(t.sheet.input(at));
        let physical = format!("={function}({}:{})", source.min, source.max);
        let one_cell = source.is_single() && input == format!("={function}({})", source.min);
        if (one_cell || ((source.is_single() || t.filter.is_some()) && input == physical))
            && !self.subtotal(at)
        {
            return input;
        }
        let follows = t.filter.is_some() || self.subtotal(at);
        if follows && source.cols() == 1 && at.col == source.min.col {
            let code = match function {
                "AVERAGE" => 101,
                "COUNT" => 102,
                "MAX" => 104,
                "MIN" => 105,
                _ => 109,
            };
            format!("=SUBTOTAL({code},{}:{})", source.min, source.max)
        } else {
            format!("={function}({})", self.total_source(source).0)
        }
    }

    fn total_number(&self, at: Pos, closed: Option<u32>) -> bool {
        let (i, _) = self.active;
        let t = &self.tables[i];
        t.counts(at)
            && !(t.sheet.header && at.row == 0)
            && !(t.header_col && at.col == 0)
            && !t.is_footer(at.row)
            && closed != Some(at.row)
            && matches!(self.results.value(i, at), Value::Num(_))
    }

    fn total_empty(&self, at: Pos) -> bool {
        let (i, _) = self.active;
        let t = &self.tables[i];
        t.sheet.input(at).is_empty()
            && !t.is_covered(at)
            && t.sheet.note(at).is_none()
            && (at.col >= t.cols || at.row >= t.rows || self.results.value(i, at) == Value::Empty)
    }

    fn total_run(&self, at: Pos, across: bool) -> Option<Rect> {
        let (mut first, mut cursor) = (at, at);
        let t = &self.tables[self.active.0];
        let closed = t.total_row(&self.results, self.active.0);
        loop {
            let prior = if across {
                Pos::new(t.next_col(cursor.col, -1), cursor.row)
            } else if t.filter.is_some() {
                Pos::new(cursor.col, cursor.row.saturating_sub(1))
            } else {
                let above = (0..cursor.row).rev().find(|&row| t.row_shown(row));
                Pos::new(cursor.col, above.unwrap_or(cursor.row))
            };
            if prior == cursor {
                break;
            }
            cursor = prior;
            // A merged cell along the way has its number in the first of its cells.
            let holder = t.holder(prior);
            let along = match across {
                true => holder.row == prior.row,
                false => holder.col == prior.col,
            };
            if closed == Some(prior.row) || holder != prior && along {
                continue;
            }
            if !across
                && t.filter.is_some()
                && !t.row_shown(prior.row)
                && !(t.sheet.header && prior.row == 0)
            {
                first = prior;
                continue;
            }
            if !self.total_number(prior, closed) {
                break;
            }
            first = prior;
            if (across && first.col == 0) || (!across && first.row == 0) {
                break;
            }
        }
        if first == at {
            return None;
        }
        let last = if across {
            Pos::new(at.col - 1, at.row)
        } else {
            Pos::new(at.col, at.row - 1)
        };
        let source = Rect::new(first, last);
        source
            .iter()
            .any(|at| self.total_number(at, closed))
            .then_some(source)
    }

    fn total_targets(&self, function: &str) -> Result<Vec<(Pos, Rect)>, &'static str> {
        let (i, _) = self.active;
        let t = &self.tables[i];
        let (mut r, taken) = (self.structure_range(), self.taken(true));
        if self.several() {
            let parts = self.structure_ranges();
            if parts[0].min.row != r.min.row || parts[0].max.row != r.max.row {
                return Err("Select rows next to each other to add them up.");
            }
            r = Rect::new(parts[0].min, parts[parts.len() - 1].max);
        }
        let closed = t.total_row(&self.results, i);
        let empty = r.iter().filter(|at| taken(at.col)).all(|at| {
            !t.counts(at)
                || self.total_empty(at)
                || (closed == Some(at.row)
                    && (self.repeatable_total(at)
                        || self.matching_single_total(at, function).is_some()))
        });
        let mut targets = Vec::new();
        if empty {
            for col in (r.min.col..=r.max.col).filter(|&col| taken(col)) {
                let at = Pos::new(col, r.min.row);
                if !t.visible(at) {
                    continue;
                }
                let target = closed
                    .filter(|&row| at.row >= row)
                    .map_or(at, |row| Pos::new(col, row));
                let source = if self.repeatable_total(target) {
                    self.prior_total(target)
                        .filter(|source| source.iter().any(|at| self.total_number(at, closed)))
                } else {
                    self.total_run(at, false)
                        .or_else(|| self.one_cell().then(|| self.total_run(at, true)).flatten())
                };
                if let Some(source) = source {
                    let target = if source.cols() == 1 && source.min.col == at.col {
                        target
                    } else {
                        at
                    };
                    targets.push((target, source));
                }
            }
        } else {
            let top = r.min.row.max(u32::from(t.sheet.header));
            let bottom = r.max.row.min(closed.unwrap_or(t.rows).saturating_sub(1));
            if top > bottom {
                return Err(NO_NUMBERS);
            }
            if r.rows() == 1 {
                let limit = MAX_TABLE_COLS.min(t.cols + self.free_columns());
                let col = (r.max.col + 1..limit)
                    .find(|&col| {
                        (col >= t.cols || t.col_visible(col))
                            && self.total_empty(Pos::new(col, top))
                    })
                    .ok_or(NO_ROOM)?;
                targets.push((
                    Pos::new(col, top),
                    Rect::new(Pos::new(r.min.col, top), Pos::new(r.max.col, bottom)),
                ));
            } else {
                let row = closed.unwrap_or(r.max.row + 1);
                for col in (r.min.col..=r.max.col).filter(|&col| taken(col)) {
                    let source = Rect::new(Pos::new(col, top), Pos::new(col, bottom));
                    if source.iter().any(|at| self.total_number(at, closed)) {
                        targets.push((Pos::new(col, row), source));
                    }
                }
            }
            if targets.iter().any(|(at, _)| {
                at.col >= MAX_TABLE_COLS || at.col.saturating_sub(t.cols - 1) > self.free_columns()
            }) {
                return Err(NO_ROOM);
            }
        }
        targets.retain_mut(|(at, source)| {
            if closed.is_none() || source.cols() != 1 || at.col != source.min.col {
                return true;
            }
            if let Some(row) = closed {
                at.row = row;
            }
            source.max.row = source.max.row.min(at.row.saturating_sub(1));
            let prior = self.prior_total(*at).or_else(|| {
                self.matching_single_total(*at, function)
                    .filter(|prior| empty || *prior == *source)
            });
            if let Some(prior) = prior {
                if !prior.iter().any(|at| self.total_number(at, closed)) {
                    return false;
                }
                *source = prior;
            } else if self.repeatable_total(*at) {
                return false;
            }
            true
        });
        if targets.is_empty()
            || targets
                .iter()
                .any(|(_, source)| !source.iter().any(|at| self.total_number(at, closed)))
        {
            return Err(NO_NUMBERS);
        }
        for (at, source) in &mut targets {
            if let Some(row) = closed.filter(|_| source.cols() == 1 && at.col == source.min.col) {
                at.row = row;
                source.max.row = source.max.row.min(row - 1);
                if !t.row_visible(row) {
                    return Err("Show the closing row before inserting a total.");
                }
                if !self.total_empty(*at)
                    && super::names::tidy(t.sheet.input(*at))
                        != self.total_input(*at, *source, function)
                    && !self.repeatable_total(*at)
                {
                    return Err(FOOTER_FULL);
                }
            }
        }
        let vertical = |(at, source): &(Pos, Rect)| source.cols() == 1 && at.col == source.min.col;
        if closed.is_none() && targets.iter().any(vertical) {
            let first = t
                .sheet
                .cells()
                .iter()
                .filter(|(at, cell)| at.col < t.cols && at.row < t.rows && !cell.input.is_empty())
                .map(|(at, _)| at.row + 1)
                .max()
                .unwrap_or(0);
            let row = (first..MAX_TABLE_ROWS)
                .find(|&row| {
                    !t.hidden_rows.contains(&row)
                        && (0..t.cols).all(|col| self.total_empty(Pos::new(col, row)))
                })
                .ok_or(NO_ROOM)?;
            targets
                .iter_mut()
                .filter(|target| vertical(target))
                .for_each(|(at, _)| at.row = row);
        }
        for (at, source) in targets.iter_mut().filter(|target| vertical(target)) {
            source.max.row = source.max.row.min(at.row - 1);
        }
        Ok(targets)
    }

    fn total_source(&self, source: Rect) -> (String, Format, Option<u8>) {
        let (i, _) = self.active;
        let t = &self.tables[i];
        let closed = t.total_row(&self.results, i);
        let number = source
            .iter()
            .find(|&at| self.total_number(at, closed))
            .unwrap();
        let mut runs: Vec<Rect> = Vec::new();
        for at in source
            .iter()
            .filter(|&at| t.counts(t.holder(at)))
            .filter(|at| closed != Some(at.row) && !(t.header_col && at.col == 0))
        {
            match runs.last_mut() {
                Some(run)
                    if (at.col == run.max.col && at.row == run.max.row + 1)
                        || (at.row == run.max.row && at.col == run.max.col + 1) =>
                {
                    run.max = at
                }
                _ => runs.push(Rect::cell(at)),
            }
        }
        let references = runs
            .iter()
            .map(|run| {
                if t.footer && source.cols() == 1 {
                    format!("{}:{}", run.min, run.max)
                } else {
                    run.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join(",");
        (
            references,
            self.results.format(i, number),
            t.sheet.style(number).decimals,
        )
    }
}

impl Canvas {
    pub(super) fn insert_total(&mut self, id: &str, tx: &mut Tx) {
        let function = match id {
            "total-sum" => "SUM",
            "total-average" => "AVERAGE",
            "total-min" => "MIN",
            "total-max" => "MAX",
            "total-count" => "COUNT",
            _ => return,
        };
        let targets = match self.project().total_targets(function) {
            Ok(targets) => targets,
            Err(why) => {
                self.notice = Some(why);
                tx.announce(why, LiveRegion::Assertive);
                return;
            }
        };
        let p = self.project();
        let i = p.active.0;
        let entries: Vec<_> = targets
            .iter()
            .map(|&(at, source)| {
                let (_, format, decimals) = p.total_source(source);
                let mut cell = p.tables[i].sheet.cell(at).cloned().unwrap_or_default();
                cell.input = p.total_input(at, source, function).into();
                let prior = super::names::tidy(p.tables[i].sheet.input(at));
                let compatible = p.repeatable_total(at)
                    && function != "COUNT"
                    && !prior.starts_with("=COUNT(")
                    && !prior.starts_with("=SUBTOTAL(102,")
                    && !prior.starts_with("=SUBTOTAL(2,");
                if !compatible {
                    cell.style.format = if function == "COUNT"
                        || matches!(format, Format::Checkbox | Format::Rating)
                    {
                        Format::Number
                    } else {
                        format
                    };
                    cell.style.decimals = (function == "COUNT").then_some(0).or(decimals);
                }
                (at, cell)
            })
            .collect();
        if p.tables[i].filter.is_some() {
            let mut tables = p.tables.clone();
            for (at, cell) in &entries {
                tables[i].rows = tables[i].rows.max(at.row + 1);
                tables[i].cols = tables[i].cols.max(at.col + 1);
                if super::names::tidy(tables[i].sheet.input(*at)) != &*cell.input {
                    tables[i].sheet.put(*at, cell.clone());
                }
            }
            let mut next = Project::bare(p.id, p.name.clone(), tables);
            (next.active, next.far) = (p.active, p.far);
            next.results.at(p.results.moment(), &next.tables);
            next.refresh_filters();
            if entries.iter().any(|(at, _)| !next.tables[i].visible(*at)) {
                let why = "This filter would hide the total. Change or clear the filter first.";
                self.notice = Some(why);
                tx.announce(why, LiveRegion::Assertive);
                return;
            }
        }
        self.history.name = Some("Insert Total".into());
        let p = self.project_mut();
        let i = p.active.0;
        let mut existing = true;
        let mut replaced = false;
        let fixed_hidden = !p.tables[i].hidden_rows.is_empty();
        let follows = entries
            .iter()
            .filter(|(_, cell)| cell.input.starts_with("=SUBTOTAL("))
            .count();
        let filtered = p.tables[i].filter.is_some();
        let visibility = if follows > 0 && follows < entries.len() {
            "Some totals follow visible rows; others include all rows in their range."
        } else if follows > 0 {
            "Totals follow visible rows."
        } else if filtered {
            "Totals include all rows in their range."
        } else {
            ""
        };
        let rows = entries.iter().map(|(at, ..)| at.row + 1).max().unwrap();
        if rows > p.tables[i].rows {
            p.make_rows(i, rows - p.tables[i].rows);
        }
        let cols = entries.iter().map(|(at, ..)| at.col + 1).max().unwrap();
        if cols > p.tables[i].cols {
            p.tables[i].cols = cols;
            p.reshaped += 1;
        }
        for (at, cell) in entries {
            if super::names::tidy(p.tables[i].sheet.input(at)) == &*cell.input {
                continue;
            }
            existing = false;
            replaced |= !p.tables[i].sheet.input(at).is_empty();
            p.tables[i].sheet.put(at, cell);
        }
        p.active.1 = targets[0].0;
        if !existing {
            p.recalculate();
        }
        let last = targets.last().unwrap().0;
        p.far = (targets.len() > 1
            && Rect::new(p.active.1, last).iter().all(|at| {
                targets.iter().any(|(target, _)| *target == at)
                    || p.total_empty(at)
                    || p.tables[i].is_covered(at)
            }))
        .then_some(last);
        let partial = targets.len() > 1 && p.far.is_none();
        if p.tables[i].categorized() {
            // Below it no group could go on. Where it can't be the footer, it is a total anyway.
            _ = p.close_total(i);
        }
        let at = p.active.1;
        self.keep_in_view(i, at);
        self.changed();
        tx.blur();
        tx.instant();
        let mut message = if existing {
            "These cells already contain the same totals.".to_owned()
        } else if replaced {
            "Totals replaced.".to_owned()
        } else {
            String::new()
        };
        if !visibility.is_empty() {
            if !message.is_empty() {
                message.push(' ');
            }
            message.push_str(visibility);
        }
        if replaced && visibility.is_empty() {
            message.push_str(if fixed_hidden {
                " They use the rows visible now."
            } else {
                " They include all rows in their range."
            });
        }
        if partial && !existing {
            if message.is_empty() {
                message.push_str("Totals inserted.");
            }
            message.push_str(" Only the first is selected.");
        }
        if !message.is_empty() {
            self.say(message, tx);
        }
    }
}
