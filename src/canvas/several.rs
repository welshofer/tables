//! Rows or columns that are selected together although others lie between them. A Command-click on
//! a heading adds one or takes it away, and a command then goes to each of them.

use super::commands::{Press, Target};
use super::{Canvas, Project};
use crate::engine::{Pos, Rect, col_name};
use rune::{Phase, Tx};
use std::ops::RangeInclusive;
use uuid::Uuid;

/// The first and the last of some rows or columns next to each other.
type Run = [u32; 2];

/// What of a selection came from the headings. It is about that selection and no other.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Headed {
    ends: ((usize, Pos), Option<Pos>),
    others: Option<Others>,
}

/// What is selected besides the rows or columns between the two ends.
#[derive(Clone, Debug, PartialEq)]
struct Others {
    cols: bool,
    /// In order and apart from each other, also from those between the ends.
    runs: Vec<Run>,
    /// The table and its size. In a table of another size they may be other rows or columns.
    table: Uuid,
    size: [u32; 2],
}

fn joined(runs: impl IntoIterator<Item = Run>) -> Vec<Run> {
    let mut runs: Vec<_> = runs.into_iter().collect();
    runs.sort_unstable();
    let mut out: Vec<Run> = vec![];
    for run in runs {
        match out.last_mut().filter(|last| run[0] <= last[1] + 1) {
            Some(last) => last[1] = last[1].max(run[1]),
            None => out.push(run),
        }
    }
    out
}

fn without(runs: &[Run], gone: Run) -> Vec<Run> {
    let left = runs.iter().flat_map(|&[first, last]| {
        let before = (first < gone[0]).then(|| [first, last.min(gone[0] - 1)]);
        let after = (last > gone[1]).then(|| [first.max(gone[1] + 1), last]);
        before.into_iter().chain(after)
    });
    left.collect()
}

fn takes(runs: &[Run], n: u32) -> bool {
    runs.iter()
        .any(|&[first, last]| (first..=last).contains(&n))
}

/// Someone goes over the headings and chooses more of them, or fewer.
pub(super) struct Choosing {
    table: usize,
    cols: bool,
    from: u32,
    adds: bool,
    /// What is selected whatever the pointer goes over, or what it takes from.
    before: Vec<Run>,
    was: (Pos, Option<Pos>, Option<Headed>),
}

impl Project {
    fn headed(&self) -> Option<&Headed> {
        let headed = self.headed.as_ref();
        headed.filter(|headed| headed.ends == (self.active, self.far))
    }

    /// Whether rows or columns are selected that someone chose by their headings, or that a
    /// command took along. They are taken as they are, also where they go through a merged cell.
    pub(super) fn by_heading(&self) -> bool {
        self.headed().is_some()
    }

    pub(super) fn keep_heading(&mut self, on: bool) {
        self.headed = on.then_some(Headed {
            ends: (self.active, self.far),
            others: None,
        });
    }

    /// How the selection was made, to get it back later with the same ends.
    pub(super) fn heading(&self) -> Option<Headed> {
        self.headed().cloned()
    }

    /// Changes the ends of a selection. What was chosen by headings stays that.
    pub(super) fn following(&mut self, change: impl FnOnce(&mut Self)) {
        let (headed, before) = (self.by_heading(), (self.active, self.far));
        change(self);
        if headed && (self.active, self.far) != before {
            self.keep_heading(true);
        }
    }

    fn others(&self) -> Option<&Others> {
        let table = self.tables.get(self.active.0)?;
        let others = self.headed()?.others.as_ref()?;
        let same = (others.table, others.size) == (table.id, [table.cols, table.rows]);
        same.then_some(others)
    }

    /// Whether rows or columns are selected with others between them.
    pub(super) fn several(&self) -> bool {
        self.others().is_some()
    }

    /// The selected rows or columns in order, and whether they are columns.
    pub(super) fn runs(&self, cols: bool) -> Vec<Run> {
        let r = self.range();
        let own = match cols {
            true => [r.min.col, r.max.col],
            false => [r.min.row, r.max.row],
        };
        let others = self.others().filter(|others| others.cols == cols);
        let others = others.map_or(&[][..], |others| &others.runs);
        joined(others.iter().copied().chain([own]))
    }

    fn each(&self, r: Rect) -> Vec<Rect> {
        let Some(others) = self.others() else {
            return vec![r];
        };
        let part = |[first, last]: Run| match others.cols {
            true => Rect::new(Pos::new(first, r.min.row), Pos::new(last, r.max.row)),
            false => Rect::new(Pos::new(r.min.col, first), Pos::new(r.max.col, last)),
        };
        self.runs(others.cols).into_iter().map(part).collect()
    }

    /// The selected cells. There is one part for each run of rows or columns, the first one first.
    pub(super) fn ranges(&self) -> Vec<Rect> {
        self.each(self.range())
    }

    /// The same for commands about rows and columns, which reach what a filter hides.
    pub(super) fn structure_ranges(&self) -> Vec<Rect> {
        self.each(self.structure_range())
    }

    /// `Columns B, D to F`, if there are others between them.
    pub(super) fn parts_name(&self) -> Option<String> {
        let cols = self.others()?.cols;
        let name = |n| match cols {
            true => col_name(n),
            false => (n + 1).to_string(),
        };
        let runs = self.runs(cols).into_iter();
        let runs = runs.map(|[first, last]| match first == last {
            true => name(first),
            false => format!("{} to {}", name(first), name(last)),
        });
        let kind = if cols { "Columns" } else { "Rows" };
        Some(format!("{kind} {}", runs.collect::<Vec<_>>().join(", ")))
    }

    /// How many columns and rows are selected for commands about them.
    pub(super) fn extent(&self) -> [u32; 2] {
        let (r, parts) = (self.structure_range(), self.structure_ranges());
        match self.others() {
            Some(others) if others.cols => [parts.iter().map(Rect::cols).sum(), r.rows()],
            Some(_) => [r.cols(), parts.iter().map(Rect::rows).sum()],
            None => [r.cols(), r.rows()],
        }
    }

    /// Tells whether a column or row has a part in the selection.
    pub(super) fn taken(&self, cols: bool) -> impl Fn(u32) -> bool + use<> {
        let runs = self.runs(cols);
        move |n| takes(&runs, n)
    }

    /// Every selected cell.
    pub(super) fn picked(&self) -> impl Iterator<Item = Pos> + use<> {
        self.ranges().into_iter().flat_map(|r| r.iter())
    }

    /// Selects some rows or columns, `runs`. Of `main`, `from` is where Shift-click goes on.
    fn select_runs(&mut self, i: usize, cols: bool, runs: Vec<Run>, main: Run, from: u32) {
        let table = &self.tables[i];
        let [start, end] = match main {
            [first, last] if from == last => [last, first],
            main => main,
        };
        let (at, end) = match cols {
            true => (
                Pos::new(start, table.first_row()),
                Pos::new(end, table.rows - 1),
            ),
            false => (
                Pos::new(table.first_col(), start),
                Pos::new(table.cols - 1, end),
            ),
        };
        let others = without(&runs, main);
        let others = (!others.is_empty()).then(|| Others {
            cols,
            runs: others,
            table: table.id,
            size: [table.cols, table.rows],
        });
        (self.active, self.far) = ((i, at), (cols || at != end).then_some(end));
        self.headed = Some(Headed {
            ends: (self.active, self.far),
            others,
        });
        self.decimal_cache.set(None);
    }

    /// Selects the rows or columns of these parts, of which the first one is where it goes on.
    pub(super) fn select_parts(&mut self, i: usize, cols: bool, parts: &[RangeInclusive<u32>]) {
        let runs = joined(parts.iter().map(|part| [*part.start(), *part.end()]));
        if let Some(&main) = runs.first() {
            self.select_runs(i, cols, runs, main, main[0]);
        }
    }
}

impl Canvas {
    /// Whether this press adds rows or columns to the selected ones or takes some away.
    pub(super) fn chooses(&self, i: usize, target: Target, d: &Press) -> Option<Choosing> {
        let (cols, n) = target.heading()?;
        let p = self.project();
        let more = d.cmd || (d.shift && p.several());
        if !more || p.active.0 != i || !p.cells_selected() || !p.whole()[usize::from(!cols)] {
            return None;
        }
        let at = p.active.1;
        let was = (at, p.far, p.headed.clone());
        let runs = p.runs(cols);
        // Shift moves the end of what was chosen last. The rest stays.
        let (from, adds, before) = if d.shift {
            let others = p.others().filter(|others| others.cols == cols);
            let others = others.map_or_else(Vec::new, |others| others.runs.clone());
            (if cols { at.col } else { at.row }, true, others)
        } else {
            (n, !takes(&runs, n), runs)
        };
        Some(Choosing {
            table: i,
            cols,
            from,
            adds,
            before,
            was,
        })
    }

    /// Adds a row or column to the selection, or takes it away, as a Command-click does.
    pub(super) fn choose_heading(&mut self, i: usize, target: Target, tx: &mut Tx) {
        if self.moving.is_some() || self.carrying.is_some() || self.pressing {
            return;
        }
        for phase in [Phase::Down, Phase::Up] {
            let press = Press {
                phase,
                at: None,
                clicks: 1,
                shift: false,
                cmd: true,
                cancelled: false,
            };
            self.pointer(i, target, press, tx);
        }
        tx.instant();
    }

    /// Goes on choosing with the pointer at `end`.
    pub(super) fn go_on_choosing(&mut self, end: Pos, d: &Press) {
        let Some(c) = &self.choosing else { return };
        let p = &mut self.projects[self.current];
        let to = if c.cols { end.col } else { end.row };
        let over = [c.from.min(to), c.from.max(to)];
        let runs = match c.adds {
            true => joined(c.before.iter().copied().chain([over])),
            false => without(&c.before, over),
        };
        // Where some go, it is about the next ones. The last ones stay.
        let main = match c.adds {
            true => runs.iter().find(|run| takes(&[**run], c.from)),
            false => runs.iter().find(|run| run[0] > over[1]).or(runs.last()),
        };
        if d.cancelled {
            (p.active.1, p.far, p.headed) = c.was.clone();
            p.decimal_cache.set(None);
        } else if let Some(&main) = main {
            let from = if c.adds { c.from } else { main[0] };
            p.select_runs(c.table, c.cols, runs, main, from);
        }
        if d.phase == Phase::Up || d.cancelled {
            self.choosing = None;
            self.changed();
        }
    }

    /// The columns or rows that change their size with this one: all selected ones, if it is one.
    pub(super) fn sized_with(&self, i: usize, cols: bool, n: u32) -> Vec<u32> {
        let p = self.project();
        let runs = match p.active.0 == i && p.cells_selected() && p.whole()[usize::from(!cols)] {
            true => p.runs(cols),
            false => vec![],
        };
        if !takes(&runs, n) {
            return vec![n];
        }
        let t = &p.tables[i];
        let all = runs.iter().flat_map(|&[first, last]| first..=last);
        let seen = all.filter(|&n| match cols {
            true => t.col_visible(n),
            false => t.row_visible(n),
        });
        seen.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_join_where_they_touch_and_part_where_something_goes() {
        let runs = joined([[5, 6], [1, 2], [3, 3], [9, 9], [6, 7]]);
        assert_eq!(runs, [[1, 3], [5, 7], [9, 9]]);
        assert_eq!(without(&runs, [2, 5]), [[1, 1], [6, 7], [9, 9]]);
        assert_eq!(without(&runs, [6, 6]), [[1, 3], [5, 5], [7, 7], [9, 9]]);
        assert_eq!(without(&runs, [0, 9]), Vec::<Run>::new());
        assert_eq!(without(&runs, [4, 4]), runs);
    }
}
