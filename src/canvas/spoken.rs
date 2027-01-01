//! What VoiceOver knows about a canvas: where it is, the name of every cell and heading, what a
//! press does, and what it says when more than one thing is selected.

use super::{
    Canvas, Place, Project,
    commands::{Press, Target},
    names,
};
use crate::engine::{Format, Pos, Rect, Value, col_name};
use rune::a11y::Action;
use rune::{El, LiveRegion, Phase, Tx};

/// Something VoiceOver can be at.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum At {
    Cell(usize, Pos),
    Table(usize),
    Chart(usize),
}

pub(super) fn pressable(e: El) -> El {
    e.a11y_actions(&[Action::Click])
}

impl Project {
    /// `B2, $4,800.00, formula`
    pub(super) fn cell_name(&self, i: usize, p: Pos, value: &Value) -> String {
        let sheet = &self.tables[i].sheet;
        let shown = match (sheet.style(p).format, value) {
            (Format::Checkbox, Value::Bool(true)) => "checked".into(),
            (Format::Checkbox, Value::Bool(false)) => "not checked".into(),
            (Format::Rating, Value::Num(n)) => format!("{n} of 5 stars"),
            (_, Value::Spark(ns)) => {
                let number = |n| crate::engine::value::general(n, 12);
                match &**ns {
                    [] => "sparkline, no numbers".into(),
                    [n] => format!("sparkline, one value: {}", number(*n)),
                    [first, .., last] => format!(
                        "sparkline, starts at {}, ends at {}",
                        number(*first),
                        number(*last)
                    ),
                }
            }
            _ => Some(self.results.display(i, p))
                .filter(|shown| !shown.is_empty())
                .unwrap_or_else(|| "empty".into()),
        };
        let formula = sheet.cell(p).is_some_and(|cell| cell.is_formula());
        let formula = if formula { ", formula" } else { "" };
        let note = if sheet.note(p).is_some() {
            ", has a note"
        } else {
            ""
        };
        let link = if self.cell_link(i, p).is_some() {
            ", link"
        } else {
            ""
        };
        let control = match sheet.style(p).control.map(|c| c.kind()) {
            Some(crate::engine::NumericKind::Stepper) => ", stepper",
            Some(crate::engine::NumericKind::Slider) => ", slider",
            None => "",
        };
        let area = self.tables[i].area(p);
        let merged = match area.is_single() {
            true => String::new(),
            false => format!(", merged through {}", area.max),
        };
        format!("{p}, {shown}{merged}{formula}{link}{note}{control}")
    }

    /// `Column B, Sales`
    pub(super) fn column_name(&self, i: usize, col: u32) -> String {
        let title = self.results.display(i, Pos::new(col, 0));
        let name = match self.tables[i].sheet.header && !title.is_empty() {
            true => format!("Column {}, {title}", col_name(col)),
            false => format!("Column {}", col_name(col)),
        };
        if self.tables[i]
            .filter
            .as_ref()
            .is_some_and(|f| f.on(col).is_some())
        {
            format!("{name}, filtered")
        } else {
            name
        }
    }

    /// What is selected, if that is more than the one thing VoiceOver goes to by itself.
    fn selection_name(&self) -> Option<String> {
        if !self.mixed.is_empty() {
            return Some(format!(
                "{} objects selected",
                self.object_selection().len()
            ));
        }
        if self.cells_selected()
            && let Some(parts) = self.parts_name()
        {
            return Some(format!("{parts} selected"));
        }
        let range = self.range();
        let mut cells = u64::from(range.rows()) * u64::from(range.cols());
        for area in self.tables[self.active.0].merges.touching(range) {
            let ends = [area.min, area.max].map(|at| {
                Pos::new(
                    at.col.clamp(range.min.col, range.max.col),
                    at.row.clamp(range.min.row, range.max.row),
                )
            });
            let part = Rect::new(ends[0], ends[1]);
            cells -= u64::from(part.rows()) * u64::from(part.cols()) - 1;
        }
        match self.selected.len() {
            _ if self.chart.is_some() => None,
            0 if cells > 1 => Some(format!("{range}, {cells} cells selected")),
            0 | 1 => None,
            tables => Some(format!("{tables} tables selected")),
        }
    }
}

impl Canvas {
    /// Whether VoiceOver is at `target`: the chart, the table or the active cell that is selected.
    pub(super) fn is_at(&self, target: At) -> bool {
        let p = self.project();
        let now = match (p.chart, p.selected.last()) {
            (Some(chart), _) => At::Chart(chart),
            (_, Some(&table)) => At::Table(table),
            _ => At::Cell(p.active.0, p.cell()),
        };
        !self.elsewhere && self.editing.is_none() && now == target
    }

    /// Lets VoiceOver press `e`. It goes there, and Zoom with it, when `e` gets selected, as if
    /// `e` had the keyboard.
    pub(super) fn reachable(&self, e: El, at: At) -> El {
        let e = pressable(e);
        let p = self.project();
        let object = match at {
            At::Table(i) => Some((
                super::layers::Layer::Table(p.tables[i].id),
                p.selected.contains(&i),
            )),
            At::Chart(i) => Some((
                super::layers::Layer::Chart(p.charts[i].id),
                p.chart == Some(i),
            )),
            _ => None,
        };
        let e = if let Some((layer, selected)) = object {
            e.a11y_action(
                "select-together",
                if selected || p.mixed.contains(&layer) {
                    "Remove from Selection"
                } else {
                    "Add to Selection"
                },
                move |s: &mut Canvas, tx| s.toggle_object(layer, tx),
            )
        } else {
            e
        };
        if self.is_at(at) { e.a11y_focused() } else { e }
    }

    /// Tells VoiceOver what a key, Find or Undo selected. True if it has to go somewhere else, as
    /// the keyboard went to a field or button or came back.
    pub(super) fn say_selection(&mut self, tx: &mut Tx) -> bool {
        self.link_draft = tx.text_focused()
            && tx.focused().is_some_and(|key| {
                key != "quick-query" && key != Place::Cell.key() && key != Place::Bar.key()
            });
        let cell = |key: &str| key == Place::Cell.key() || key == Place::Bar.key();
        let elsewhere = tx.focused().is_some_and(|key| !cell(key));
        let moved = std::mem::replace(&mut self.elsewhere, elsewhere) != elsewhere;
        if !tx.system_screen_reader() || self.is_typing() {
            return moved;
        }
        let p = self.project();
        let now = match self.find.visible && elsewhere && p.active_visible() {
            // Find keeps the keyboard and shows what it found.
            true => {
                let (i, at) = (p.active.0, p.cell());
                let value = p.results.value(i, at);
                Some(format!(
                    "{}, {}",
                    p.tables[i].name,
                    self.formula_label(i, at, &value)
                ))
            }
            false => p.selection_name(),
        };
        if now != self.heard {
            if let Some(said) = &now {
                tx.announce(said.clone(), LiveRegion::Polite);
            }
            self.heard = now;
        }
        moved
    }

    /// VoiceOver presses a cell, a heading, the title of a table or a chart, which does what a
    /// click does.
    pub(super) fn press_named(&mut self, key: &str, action: Action, tx: &mut Tx) -> bool {
        if action != Action::Click
            || self.moving.is_some()
            || self.carrying.is_some()
            || self.pressing
        {
            return false;
        }
        let p = self.project();
        let mut parts = key.splitn(3, '-');
        let kind = parts.next();
        let Some(i) = parts.next().and_then(|i| i.parse().ok()) else {
            return false;
        };
        let name = parts.next().unwrap_or_default();
        if kind == Some("chart") && i < p.charts.len() {
            self.select_chart(i, tx);
            return true;
        }
        if kind != Some("table") || i >= p.tables.len() {
            return false;
        }
        if name.is_empty() {
            self.jump_table(i, tx);
            return true;
        }
        if matches!(name, "add-column" | "add-row") {
            self.add_end(i, name == "add-column", tx);
            return true;
        }
        let number = |kind: &str| name.strip_prefix(kind)?.parse().ok();
        let target = match (number("col-"), number("row-")) {
            (Some(col), _) => Some(Target::Column(col)),
            (_, Some(row)) => Some(Target::Row(row)),
            _ if name == "corner" => Some(Target::All),
            _ if matches!(name, "" | "title") => None,
            _ => match &names::references(&format!("={name}"))[..] {
                [one] if one.name.is_none() => Some(Target::Cell(one.reference.rect().min)),
                _ => return false,
            },
        };
        if let Some(target) = target {
            let again = matches!(target, Target::Cell(at) if self.is_at(At::Cell(i, at)));
            for phase in [Phase::Down, Phase::Up] {
                let press = Press {
                    phase,
                    at: None,
                    clicks: 1 + u32::from(again),
                    shift: false,
                    cmd: false,
                    cancelled: false,
                };
                self.pointer(i, target, press, tx);
            }
        } else {
            self.deselect_chart(tx);
            self.end_rename(true);
            self.finish(true, tx);
            tx.blur();
            self.raise(i);
            let p = self.project_mut();
            (p.far, p.selected) = (None, vec![i]);
        }
        self.changed();
        tx.instant();
        true
    }
}
