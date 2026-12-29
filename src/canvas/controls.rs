//! Cells that are used by clicking: a checkbox, a rating with stars, and a menu of choices.

use super::Canvas;
use super::commands::Target;
use crate::engine::pattern::Pattern;
use crate::engine::value::{as_shown, display, literal_text, parse_literal};
use crate::engine::{Format, Pos, Value};
use crate::theme::{Theme, font, icons};
use rune::{
    Align, Cursor, Drag, El, Key, KeyEvent, Phase, PopupItem, PopupMenu, TextEdit, Tx, col, el,
    icon, row, text, text_input,
};
use std::collections::HashSet;

const STARS: u8 = 5;
const MAX_CHOICES: usize = 100;

/// The choices of a menu, one a line.
/// Empties a cell with choices. None of them can be this one, since they are divided by it.
const NONE: &str = "\n";

fn choices(own: Pattern) -> impl Iterator<Item = &'static str> {
    own.text().split('\n').filter(|choice| !choice.is_empty())
}

/// Whether a cell with this format has something to click.
pub(super) fn known(format: Format) -> bool {
    matches!(format, Format::Checkbox | Format::Rating | Format::Menu(_))
}

/// A drag that leaves a control selects cells, as from anywhere else in its cell. `from` is where
/// the control is in there.
pub(super) fn within(e: El, i: usize, at: Pos, from: [f32; 2]) -> El {
    e.on_drag(move |s: &mut Canvas, d: &mut Drag, tx: &mut Tx| {
        s.pressing = d.phase != Phase::Up && !d.cancelled();
        let inside = (0.0..=d.w).contains(&d.x) && (0.0..=d.h).contains(&d.y);
        let began = d.data > 0.0;
        if !began && (inside || d.phase != Phase::Move) {
            return;
        }
        let own = [d.x, d.y];
        (d.x, d.y) = (own[0] + from[0], own[1] + from[1]);
        if !began {
            (d.data, d.phase) = (1.0, Phase::Down);
            s.pointer(i, Target::Cell(at), d.into(), tx);
            d.phase = Phase::Move;
        }
        s.pointer(i, Target::Cell(at), d.into(), tx);
        [d.x, d.y] = own;
        tx.instant();
    })
}

/// What a cell of this size shows instead of its text, if it has a control.
pub(super) fn control(
    i: usize,
    at: Pos,
    format: Format,
    value: &Value,
    [w, h]: [f32; 2],
    t: &Theme,
) -> Option<El> {
    let key = format!("table-{i}-{at}-control");
    match (format, value) {
        (Format::Checkbox, Value::Bool(_) | Value::Empty) => {
            let on = *value == Value::Bool(true);
            let mark = on.then(|| icon(&icons::CHECK, 13.0).color(t.on_accent));
            let check = el()
                .key(key)
                .role("checkbox")
                .label(at.to_string())
                .checked(on)
                .size(16.0, 16.0)
                .radius(4.0)
                .center()
                .fill(if on { t.accent } else { t.bg })
                .border(1.0, if on { t.accent } else { t.muted })
                .cursor(Cursor::Pointer)
                .children(mark)
                .on_press(move |s: &mut Canvas, tx: &mut Tx| {
                    s.set_control(i, at, if on { "FALSE" } else { "TRUE" }, tx)
                });
            let check = within(check, i, at, [w / 2.0 - 8.0, h / 2.0 - 8.0]);
            Some(el().center().child(check))
        }
        (Format::Rating, Value::Num(_) | Value::Empty) => {
            let given = value.as_num().unwrap_or(0.0).round();
            let stars = (1..=STARS).map(|n| {
                let on = f64::from(n) <= given;
                let (shape, ink) = match on {
                    true => (&icons::STAR_FULL, t.accent),
                    false => (&icons::STAR, t.faint),
                };
                // The star that is the last one now takes the rating away.
                let next = if f64::from(n) == given { 0 } else { n };
                let star = el()
                    .key(format!("{key}-{n}"))
                    .role("button")
                    .label(format!("Rate {at} with {n}"))
                    .size(16.0, 20.0)
                    .center()
                    .cursor(Cursor::Pointer)
                    .child(icon(shape, 15.0).color(ink))
                    .on_press(move |s: &mut Canvas, tx: &mut Tx| {
                        s.set_control(i, at, &next.to_string(), tx)
                    });
                within(star, i, at, [9.0 + f32::from(n - 1) * 16.0, h / 2.0 - 10.0])
            });
            Some(row().items_center().children(stars))
        }
        _ => None,
    }
}

/// The arrow that opens a cell's menu.
pub(super) fn arrow(i: usize, at: Pos, format: Format, [w, h]: [f32; 2], t: &Theme) -> Option<El> {
    let Format::Menu(own) = format else {
        return None;
    };
    let key = format!("table-{i}-{at}-control");
    let arrow = el()
        .key(key.clone())
        .role("button")
        .label(format!("Choose for {at}"))
        .size(24.0, h.min(24.0))
        .radius(5.0)
        .center()
        .hover(t.hover)
        .cursor(Cursor::Pointer)
        .child(icon(&icons::CHEVRON, 13.0).color(t.muted))
        .on_press(move |s: &mut Canvas, tx: &mut Tx| s.open_choices(i, at, own, &key, tx));
    let from = [w - 26.0, (h - h.min(24.0)) / 2.0];
    Some(within(arrow, i, at, from).absolute(from[0], from[1]))
}

impl Canvas {
    fn set_control(&mut self, i: usize, at: Pos, input: &str, tx: &mut Tx) {
        if self.refuse_locked(self.project().tables[i].locked, tx) {
            return;
        }
        if self.moving.is_some() || self.carrying.is_some() {
            return;
        }
        let at = self.finish_and_follow(i, at, tx);
        tx.blur();
        self.raise(i);
        self.deselect_chart(tx);
        let p = self.project_mut();
        p.selected.clear();
        (p.active, p.far) = ((i, at), None);
        let sheet = &mut p.tables[i].sheet;
        if sheet.cell(at).is_some_and(|cell| cell.is_formula()) {
            self.notice = Some("A formula sets this cell.");
        } else {
            let mut cell = sheet.cell(at).cloned().unwrap_or_default();
            cell.input = match cell.style.format {
                Format::Menu(_) => as_shown(input).into(),
                _ => input.into(),
            };
            let blank = p.tables[i].before_entry([at.row]);
            p.tables[i].sheet.put(at, cell);
            p.tables[i].after_entry(blank, |_| false);
            p.recalculate();
            self.notice = None;
            self.changed();
        }
        tx.instant();
    }

    fn open_choices(&mut self, i: usize, at: Pos, own: Pattern, key: &str, tx: &mut Tx) {
        if self.refuse_locked(self.project().tables[i].locked, tx) {
            return;
        }
        if self.moving.is_some() || self.carrying.is_some() {
            return;
        }
        let at = self.finish_and_follow(i, at, tx);
        let now = self.project().results.display(i, at);
        let menu = choices(own).fold(PopupMenu::new(), |menu, choice| {
            menu.item(PopupItem::new(choice, choice).checked(choice == now))
        });
        let menu = menu
            .separator()
            .item(PopupItem::new(NONE, "None").checked(now.is_empty()));
        tx.popup_menu(menu, key, move |s: &mut Canvas, choice, tx| {
            if let Some(choice) = choice {
                s.set_control(i, at, if choice == NONE { "" } else { choice }, tx);
            }
        });
    }

    /// Space works the control in the selected cells.
    pub(super) fn control_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let p = self.project();
        let (i, at) = (p.active.0, p.cell());
        let space = matches!(&ev.key, Key::Text(t) if t == " ");
        if !space || !p.cells_selected() || self.editing.is_some() {
            return false;
        }
        if self.refuse_locked(self.project().tables[i].locked, tx) {
            return true;
        }
        let p = self.project();
        match p.tables[i].sheet.style(at).format {
            Format::Checkbox => {
                let on = p.results.value(i, at) == Value::Bool(true);
                let range = p.range();
                let input = if on { "FALSE" } else { "TRUE" };
                let p = self.project_mut();
                let table = &mut p.tables[i];
                let boxes = |at: &Pos| {
                    let cell = table.sheet.cell(*at).filter(|cell| !cell.is_formula());
                    let check = cell.is_some_and(|c| c.style.format == Format::Checkbox);
                    check && at.row < table.rows && at.col < table.cols && table.visible(*at)
                };
                let boxes: Vec<_> = range.iter().filter(boxes).collect();
                let blank = table.before_entry(boxes.iter().map(|at| at.row));
                for at in boxes {
                    table.sheet.enter(at, input);
                }
                table.after_entry(blank, |_| false);
                p.recalculate();
                self.changed();
                tx.instant();
            }
            Format::Menu(own) => {
                self.open_choices(i, at, own, &format!("table-{i}-{at}-control"), tx);
            }
            _ => return false,
        }
        true
    }

    /// Makes menus of the selected cells, with what they hold as the choices.
    pub(super) fn add_choices(&mut self, tx: &mut Tx) {
        if !self.finish_command(tx) {
            return;
        }
        let p = self.project();
        let (i, _) = p.active;
        let table = &p.tables[i];
        let cells: Vec<_> = p.range().iter().filter(|&at| table.visible(at)).collect();
        let mut found: Vec<String> = Vec::new();
        let mut seen = HashSet::new();
        let mut menus = HashSet::new();
        for &at in &cells {
            if table.sheet.header && at.row == 0 {
                continue;
            }
            if let Format::Menu(own) = table.sheet.style(at).format
                && menus.insert(own.text())
            {
                for choice in choices(own) {
                    if seen.insert(choice.to_owned()) {
                        found.push(choice.to_owned());
                    }
                    if found.len() == MAX_CHOICES {
                        break;
                    }
                }
            }
            if found.len() == MAX_CHOICES {
                break;
            }
        }
        for &at in &cells {
            if found.len() == MAX_CHOICES {
                break;
            }
            // As it looks without a format of its own.
            let shown = match table.sheet.cell(at) {
                Some(cell) if cell.style.format != Format::Text && !cell.is_formula() => {
                    let (value, format) = parse_literal(&cell.input);
                    display(&value, format, cell.style.decimals)
                }
                _ => p.results.display(i, at),
            };
            let header = table.sheet.header && at.row == 0;
            if !header && !shown.is_empty() && !shown.contains('\n') && seen.insert(shown.clone()) {
                found.push(shown);
            }
        }
        if found.is_empty() {
            found = ["Item 1", "Item 2", "Item 3"].map(String::from).into();
        }
        // Values stay what they are: 007 is still text without the format that said so.
        let sheet = &mut self.project_mut().tables[i].sheet;
        for at in cells {
            let cell = sheet.cell(at).cloned();
            let text = cell.filter(|c| c.style.format == Format::Text && !c.input.is_empty());
            if let Some(mut cell) = text {
                cell.input = literal_text(&cell.input).into();
                sheet.put(at, cell);
            }
        }
        self.set_choices(&found.join("\n"), tx);
    }

    fn set_choices(&mut self, list: &str, tx: &mut Tx) {
        let format = Format::Menu(Pattern::new(list));
        self.restyle(
            move |style| {
                style.format = format;
                style.control = None;
            },
            tx,
        );
    }

    /// Checkboxes in the selected cells, off where a cell is empty.
    pub(super) fn add_checkboxes(&mut self, tx: &mut Tx) {
        if !self.finish_command(tx) {
            return;
        }
        let p = self.project_mut();
        let (range, table) = (p.range(), &mut p.tables[p.active.0]);
        for at in range.iter() {
            if table.visible(at) && table.sheet.input(at).is_empty() {
                table.sheet.enter(at, "FALSE");
            }
        }
        self.restyle(
            |style| {
                style.format = Format::Checkbox;
                style.control = None;
            },
            tx,
        );
    }

    fn choice_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let Format::Menu(own) = self.project().style().format else {
            return false;
        };
        let new = self.choice.text.trim().to_owned();
        if ev.key != Key::Enter || new.is_empty() {
            return false;
        }
        if !choices(own).any(|choice| choice == new) {
            self.set_choices(&format!("{}\n{new}", own.text()), tx);
        }
        let focused = self.choice.focused;
        self.choice = TextEdit::new("");
        self.choice.focused = focused;
        true
    }
}

/// The inspector's list of a menu's choices.
pub(super) fn list(s: &Canvas, own: Pattern, t: &Theme) -> El {
    let rows = choices(own).enumerate().map(|(n, choice)| {
        let remove = el()
            .key(format!("choice-remove-{n}"))
            .role("button")
            .label(format!("Remove {choice}"))
            .focusable(true)
            .size(20.0, 20.0)
            .radius(4.0)
            .center()
            .hover(t.hover)
            .cursor(Cursor::Pointer)
            .child(icon(&icons::CLOSE, 12.0).color(t.muted))
            .on_press(move |s: &mut Canvas, tx: &mut Tx| {
                let left: Vec<_> = choices(own).filter(|c| *c != choice).collect();
                s.set_choices(&left.join("\n"), tx);
            });
        row()
            .w_full()
            .h(24.0)
            .pl(8.0)
            .items_center()
            .child(
                text(choice)
                    .font(font(12.0, 450.0))
                    .color(t.text)
                    .truncate()
                    .grow(1.0),
            )
            .child(remove)
    });
    let field = text_input(&s.choice, font(12.0, 400.0))
        .key("choice-new")
        .label("Add Choice")
        .placeholder("Add a choice", t.muted)
        .single_line()
        .align_y(Align::Center)
        .w_full()
        .h(28.0)
        .px(8.0)
        .radius(6.0)
        .fill(t.field)
        .color(t.text)
        .on_edit(|s: &mut Canvas| &mut s.choice)
        .on_input_key(Canvas::choice_key);
    col().w_full().gap(2.0).children(rows).child(field)
}
