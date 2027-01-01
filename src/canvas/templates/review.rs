use super::{Canvas, Pos, Project, Rect, own::Page};
use crate::canvas::{
    count, images, layout, panel_controls::button, persistence::document, sidebar,
};
use crate::theme::{Theme, font};
use crate::ui;
use rune::{El, GrowthSpec, ScrollSpec, col, el, row, text};
use rune_kit::{Checkbox, ScrollBar};

struct Entry {
    table: usize,
    at: Pos,
    note: bool,
    hidden: bool,
    keep: bool,
}

pub(super) struct Review {
    snapshot: Project,
    entries: Vec<Entry>,
    summary: String,
}

impl Review {
    pub(super) fn new(source: &Project) -> Self {
        let mut snapshot = sidebar::duplicate(source);
        snapshot.name = "Template".into();
        let mut entries = vec![];
        for (table, t) in snapshot.tables.iter().enumerate() {
            for (&at, cell) in t.sheet.cells() {
                let value = t.pivot.is_none() && !cell.is_formula() && !cell.input.is_empty();
                let heading = t.sheet.header && at.row == 0 || t.header_col && at.col == 0;
                let label = heading || t.is_footer(at.row);
                for (note, present) in [(false, value), (true, cell.note.is_some())] {
                    if present {
                        let hidden = !t.visible(at);
                        entries.push(Entry {
                            table,
                            at,
                            note,
                            hidden,
                            keep: !note && label && !hidden,
                        });
                    }
                }
            }
        }
        let mut review = Self {
            snapshot,
            entries,
            summary: String::new(),
        };
        review.summarize();
        review
    }

    fn summarize(&mut self) {
        let kept = self.entries.iter().filter(|e| e.keep).count();
        let hidden = self.entries.iter().filter(|e| e.hidden);
        let included = hidden.clone().filter(|e| e.keep).count();
        let (all, hidden) = (self.entries.len(), hidden.count());
        let images = count(self.snapshot.images().count(), "image");
        self.summary =
            format!("{kept} of {all} checked  ·  Hidden: {included} of {hidden}  ·  {images}");
    }

    pub(super) fn write(&mut self, store: &images::Store) -> Result<Vec<u8>, &'static str> {
        // Keep the reviewed cells for a retry. The portable writer recalculates its own copy.
        let before = self.snapshot.tables.clone();
        let mut cleared = false;
        for entry in self.entries.iter().filter(|e| !e.keep) {
            let sheet = &mut self.snapshot.tables[entry.table].sheet;
            if entry.note {
                sheet.set_note(entry.at, None);
            } else {
                sheet.clear(Rect::cell(entry.at));
                cleared = true;
            }
        }
        let mut rebuilt = None;
        if cleared {
            // Filter choices and collapsed group keys can contain the cleared values too.
            for t in &mut self.snapshot.tables {
                t.filter = None;
                t.categories.collapsed.clear();
                if let Some(p) = &mut t.pivot {
                    p.filter.clear();
                }
            }
            // Resolve dependent fields first. Otherwise a second pivot remembers the old labels.
            if self.snapshot.tables.iter().any(|t| t.pivot.is_some()) {
                let mut copy = sidebar::duplicate(&self.snapshot);
                for pivot in copy.tables.iter_mut().filter_map(|t| t.pivot.as_mut()) {
                    pivot.follow(|col| (col < layout::MAX_TABLE_COLS).then_some(col));
                    pivot.heads.clear();
                }
                rebuilt = Some(copy);
            }
        }
        let source = rebuilt.as_ref().unwrap_or(&self.snapshot);
        let written = document::write_with(source, store);
        self.snapshot.tables = before;
        match written? {
            (bytes, 0) => Ok(bytes),
            _ => Err("An image is missing. Restore it or remove it before saving a template."),
        }
    }

    fn change(s: &mut Canvas, apply: impl FnOnce(&mut [Entry])) {
        if let Some(Page::Save(r)) = s.templates.as_mut().map(|p| &mut p.page) {
            apply(&mut r.entries);
            r.summarize();
        }
    }

    fn choice(&self, t: &Theme, i: usize) -> El {
        let e = &self.entries[i];
        let table = &self.snapshot.tables[e.table];
        let value = match e.note {
            true => format!("Note: {}", table.sheet.note(e.at).unwrap()),
            false => table.sheet.input(e.at).to_owned(),
        };
        let hidden = if e.hidden { "Hidden · " } else { "" };
        let place = format!("{hidden}{} · {}", table.name, e.at);
        let words = |s| text(s).font(font(13.0, 400.0)).color(t.text).truncate();
        let check = Checkbox::new(e.keep).build(&ui::kit(t));
        row()
            .role("checkbox")
            .label(format!("{place}: {value}"))
            .help(format!("{place}\n{value}"))
            .checked(e.keep)
            .focusable(true)
            .tab_always(true)
            .press_on_return()
            .h(28.0)
            .w_full()
            .gap(8.0)
            .items_center()
            .hover(t.hover)
            .child(check.inert().a11y_hidden())
            .child(words(place).w(185.0).color(t.muted))
            .child(words(value).min_w(0.0).grow(1.0))
            .on_press(move |s: &mut Canvas| Self::change(s, |all| all[i].keep = !all[i].keep))
    }

    pub(super) fn view(&self, t: &Theme) -> El {
        let theme = *t;
        let entries = col().w_full().growth(GrowthSpec::default()).virtual_rows(
            self.entries.len(),
            28.0,
            |_: &Canvas, i| format!("template-input-{i}").into(),
            move |s: &Canvas, i| match s.templates.as_ref().map(|p| &p.page) {
                Some(Page::Save(r)) => r.choice(&theme, i),
                _ => el(),
            },
        );
        let image_names = self.snapshot.images().map(|image| {
            let name = text(format!("Image: {}", image.about()));
            name.font(font(13.0, 500.0)).color(t.text).wrap_anywhere()
        });
        let list = col()
            .key("template-inputs")
            .w_full()
            .min_h(0.0)
            .grow(1.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .children(image_names)
            .child(entries)
            .scroll_bar(&ui::kit(t));
        let summary = text(&self.summary).font(font(13.0, 550.0)).color(t.text);
        let status = summary.key("template-summary").role("status");
        let mut controls = row().w_full().gap(8.0).items_center();
        controls = controls.child(status.label(&self.summary).grow(1.0));
        for (key, title, keep) in [
            ("keep-all", "Keep All", true),
            ("clear-all", "Clear All", false),
        ] {
            let all = move |s: &mut Canvas| {
                Self::change(s, |entries| entries.iter_mut().for_each(|e| e.keep = keep))
            };
            controls = controls.child(button(t, key, title, false).on_press(all));
        }
        col().w_full().grow(1.0).min_h(0.0).gap(8.0)
            .child(text("Check the values and notes to keep on this Mac. Formulas (even hidden ones), formatting, menus, rules, captions, text boxes, charts and images stay. Clearing values resets filters and expands groups. No scripts or Google Sheets connection.")
                .w_full().wrap().font(font(13.0, 400.0)).color(t.muted))
            .child(controls).child(list)
    }
}
