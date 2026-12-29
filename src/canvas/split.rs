//! Split literal text into new columns without overwriting its neighbours.

use super::{Canvas, Table, count, layout::MAX_TABLE_COLS, rules::finish};
use crate::engine::{Format, Pos, Splice, Value, value::literal_text};
use crate::theme::{Theme, font};
use rune::{El, Key, KeyEvent, Mods, TextEdit, Tx, col, row, text, text_input};
use rune_kit::Checkbox;
use uuid::Uuid;

pub(super) struct Draft {
    project: Uuid,
    table: Uuid,
    before: Table,
    column: u32,
    source: Vec<(u32, String)>,
    separator: TextEdit,
    trim: bool,
    heading: String,
    headings: Vec<TextEdit>,
    rows: Vec<(u32, Vec<String>)>,
    added: u32,
    room: u32,
}

impl Draft {
    fn refresh(&mut self) {
        self.rows.clear();
        self.added = 0;
        if self.separator.text.is_empty() {
            return;
        }
        for (r, value) in &self.source {
            let parts: Vec<_> = value
                .split(&self.separator.text)
                .take(MAX_TABLE_COLS as usize + 1)
                .map(|part| {
                    if self.trim {
                        part.trim().to_owned()
                    } else {
                        part.to_owned()
                    }
                })
                .collect();
            if parts.len() > 1 {
                self.added = self.added.max(parts.len() as u32 - 1);
                self.rows.push((*r, parts));
            }
            while self.headings.len() < self.added as usize + 1 {
                self.headings.push(TextEdit::new(format!(
                    "{} {}",
                    self.heading,
                    self.headings.len() + 1
                )));
            }
        }
    }

    fn message(&self) -> String {
        if self.separator.text.is_empty() {
            "Enter a separator.".into()
        } else if self.added > self.room {
            "This table or canvas has no room for that many new columns.".into()
        } else if self.rows.is_empty() {
            "No text contains this separator.".into()
        } else {
            format!(
                "{} will split into {} columns.",
                count(self.rows.len(), "row"),
                self.added + 1
            )
        }
    }
}

impl Canvas {
    pub(super) fn show_split(&mut self, tx: &mut Tx) {
        if self.is_typing()
            || self.busy()
            || self.pressing
            || self.panning
            || (tx.text_focused() && tx.focused() != Some("quick-query"))
        {
            return;
        }
        let p = self.project();
        if !p.cells_selected() || p.range().cols() != 1 || p.several() {
            self.refuse("Select one column to split.", tx);
            return;
        }
        let (i, _) = p.active;
        let t = &p.tables[i];
        let column = p.range().min.col;
        if t.header_col && column == 0 {
            self.refuse("Turn off Header Column before splitting it.", tx);
            return;
        }
        if t.pivot.is_some() {
            self.is_fixed(tx);
            return;
        }
        if !t.col_visible(column) {
            self.refuse("Show this column before splitting it.", tx);
            return;
        }
        if t.sheet_id.is_some() {
            self.refuse(
                "Duplicate this Google-linked table before splitting a column.",
                tx,
            );
            return;
        }
        if (0..p.tables.len()).any(|i| self.cut_from(i)) {
            self.refuse(
                "Finish the cut-and-paste operation before splitting a column.",
                tx,
            );
            return;
        }
        let total = t.total_row(&p.results, i);
        let source = t
            .visible_rows()
            .filter(|&r| !(t.sheet.header && r == 0) && !t.is_footer(r) && Some(r) != total)
            .filter_map(|r| {
                let at = Pos::new(column, r);
                let cell = t.sheet.cell(at)?;
                // The new columns go through a cell that spans this one and the next.
                if t.area(at).cols() > 1
                    || cell.is_formula()
                    || cell.style.control.is_some()
                    || matches!(
                        cell.style.format,
                        Format::Menu(_) | Format::Checkbox | Format::Rating
                    )
                {
                    return None;
                }
                match p.results.value(i, at) {
                    Value::Text(s) => Some((r, s.to_string())),
                    _ => None,
                }
            })
            .collect();
        let heading = t.field(&p.results, i, column);
        let mut draft = Draft {
            project: p.id,
            table: t.id,
            before: t.clone(),
            column,
            source,
            separator: TextEdit::new(","),
            trim: true,
            headings: vec![TextEdit::new(heading.clone())],
            heading,
            rows: vec![],
            added: 0,
            room: (MAX_TABLE_COLS - t.cols).min(p.free_columns()),
        };
        draft.refresh();
        self.splitting = Some(draft);
        tx.focus("split-separator", false);
        tx.instant();
    }

    pub(super) fn dismiss_split(&mut self, tx: &mut Tx) {
        self.splitting = None;
        tx.blur();
        tx.instant();
    }

    fn refresh_split(&mut self, tx: &mut Tx) {
        if let Some(draft) = &mut self.splitting {
            draft.refresh();
            tx.announce(draft.message(), rune::LiveRegion::Polite);
        }
        tx.instant();
    }

    fn split_separator(&mut self, separator: &str, tx: &mut Tx) {
        if let Some(draft) = &mut self.splitting {
            draft.separator = TextEdit::new(separator);
        }
        self.refresh_split(tx);
    }

    fn split_trim(&mut self, tx: &mut Tx) {
        if self.pressing || self.panning {
            return;
        }
        if let Some(draft) = &mut self.splitting {
            draft.trim = !draft.trim;
        }
        self.refresh_split(tx);
    }

    fn split_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if ev.mods != Mods::default() {
            return false;
        }
        match ev.key {
            Key::Escape => self.dismiss_split(tx),
            Key::Enter => self.apply_split(tx),
            _ => return false,
        }
        true
    }

    fn apply_split(&mut self, tx: &mut Tx) {
        if self.pressing || self.panning {
            return;
        }
        let Some(draft) = self.splitting.as_ref() else {
            return;
        };
        if draft.added == 0 || draft.added > draft.room {
            return;
        }
        let p = self.project();
        let i = p.tables.iter().position(|t| t.id == draft.table);
        if p.id != draft.project
            || !i.is_some_and(|i| {
                let t = &p.tables[i];
                draft.before.same(t)
                    && t.sheet_id.is_none()
                    && t.pivot.is_none()
                    && draft.before.visible_rows().eq(t.visible_rows())
                    && draft.added <= (MAX_TABLE_COLS - t.cols).min(p.free_columns())
            })
        {
            self.dismiss_split(tx);
            self.refuse(
                "The table changed while the preview was open. Split the column again.",
                tx,
            );
            return;
        }
        let draft = self.splitting.take().unwrap();
        let i = i.unwrap();
        let p = self.project_mut();
        let (active, far) = (p.active, p.far);
        let edit = Splice {
            cols: true,
            at: draft.column + 1,
            count: i64::from(draft.added),
        };
        p.active.0 = i;
        p.splice(edit);
        let t = &mut p.tables[i];
        t.cols += draft.added;
        t.dress_columns(edit.at, draft.added);
        if t.sheet.header {
            for n in 0..=draft.added {
                let label = draft.headings[n as usize].text.replace(['\n', '\r'], " ");
                if n == 0 && label == draft.heading {
                    continue;
                }
                let at = Pos::new(draft.column + n, 0);
                if t.is_covered(at) {
                    continue;
                }
                let input = if label.is_empty() {
                    String::new()
                } else if t.sheet.style(at).format == Format::Text {
                    label
                } else {
                    literal_text(&label)
                };
                t.sheet.enter(at, &input);
            }
        }
        for (r, parts) in &draft.rows {
            let source = draft.before.sheet.cell(Pos::new(draft.column, *r)).unwrap();
            for (n, part) in parts.iter().enumerate() {
                let mut cell = source.clone();
                if n > 0 {
                    cell.note = None;
                }
                cell.input = if part.is_empty() {
                    String::new()
                } else if cell.style.format == Format::Text {
                    part.clone()
                } else {
                    literal_text(part)
                }
                .into();
                t.sheet.put(Pos::new(draft.column + n as u32, *r), cell);
            }
        }
        p.active = if active.0 == i {
            (i, edit.moved_pos(active.1).unwrap())
        } else {
            active
        };
        p.far = if active.0 == i {
            far.and_then(|at| edit.moved_pos(at))
        } else {
            far
        };
        p.recalculate();
        tx.blur();
        self.say(
            format!(
                "{} split into {} columns.",
                count(draft.rows.len(), "row"),
                draft.added + 1
            ),
            tx,
        );
        tx.instant();
    }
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

pub(super) fn panel(s: &Canvas, t: &Theme, w: f32, h: f32) -> Option<El> {
    let d = s.splitting.as_ref()?;
    let width = 480.0_f32.min(w - 32.0);
    let height = 410.0_f32.min(h - 32.0);
    let field = text_input(&d.separator, font(13.0, 400.0))
        .key("split-separator")
        .label("Separator")
        .single_line()
        .w_full()
        .h(28.0)
        .px(8.0)
        .radius(6.0)
        .fill(t.field)
        .border(1.0, t.edge)
        .color(t.text)
        .on_edit_opt(|s: &mut Canvas| s.splitting.as_mut().map(|d| &mut d.separator))
        .on_input_change(Canvas::refresh_split)
        .on_input_key(Canvas::split_key);
    let preview = d.rows.iter().take(5).map(|(r, parts)| {
        let line = format!("Row {}: {}", r + 1, parts.join("  |  "));
        text(line.clone())
            .label(line)
            .font(font(13.0, 400.0))
            .color(t.text)
            .max_lines(2)
    });
    let headings = d.before.sheet.header.then(|| {
        col()
            .w_full()
            .gap(4.0)
            .child(
                text("Column Headings")
                    .font(font(12.0, 450.0))
                    .color(t.text),
            )
            .children(
                d.headings
                    .iter()
                    .take(d.added as usize + 1)
                    .enumerate()
                    .map(|(n, heading)| {
                        text_input(heading, font(13.0, 400.0))
                            .key(format!("split-heading-{n}"))
                            .label(format!("Column {} Heading", n + 1))
                            .single_line()
                            .w_full()
                            .h(28.0)
                            .px(8.0)
                            .radius(6.0)
                            .fill(t.field)
                            .border(1.0, t.edge)
                            .color(t.text)
                            .on_edit_opt(move |s: &mut Canvas| {
                                s.splitting.as_mut().and_then(|d| d.headings.get_mut(n))
                            })
                            .on_input_key(Canvas::split_key)
                    }),
            )
    });
    let trim = Checkbox::new(d.trim)
        .label("Trim Parts")
        .on_toggle_tx(|s: &mut Canvas, tx| s.split_trim(tx))
        .build(&crate::ui::kit(t))
        .key("split-trim")
        .w_full()
        .h(24.0);
    Some(col().key("split-dialog").role("dialog").label("Split Column")
        .modal_tx(true, Canvas::dismiss_split)
        .absolute((w - width) / 2.0, (h - height) / 2.0).size(width, height)
        .padding(16.0).gap(10.0).radius(12.0).fill(t.panel).border(1.0, t.edge)
        .child(text("Split Column").font(font(16.0, 650.0)).color(t.text))
        .child(text("Split visible text values into new columns on the right. The first part stays in this column with its note. Headers, footers, hidden rows, formulas, numbers, controls and cells that span columns stay as they are. Separators are literal text; quotes have no special meaning.")
            .font(font(12.0, 400.0)).color(t.muted).max_lines(5))
        .child(row().gap(8.0)
            .child(button(t, "split-comma", "Comma", |s, tx| s.split_separator(",", tx)))
            .child(button(t, "split-space", "Space", |s, tx| s.split_separator(" ", tx))))
        .child(text("Separator").font(font(12.0, 450.0)).color(t.text))
        .child(field)
        .child(trim)
        .child(text(d.message()).key("split-count").role("status").label(d.message())
            .font(font(13.0, 450.0)).color(t.text))
        .child(col().grow(1.0).min_h(0.0).gap(4.0)
            .scroll(rune::ScrollSpec { stick_bottom: false }).children(headings).children(preview))
        .child(row().gap(8.0)
            .child(button(t, "split-cancel", "Cancel", Canvas::dismiss_split))
            .child(button(t, "split-apply", "Split Column", Canvas::apply_split).disabled(d.added == 0 || d.added > d.room))))
}
