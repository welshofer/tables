//! Categories on the second page of the inspector: by which columns rows are grouped, and how.

use super::super::rules::{remove, small};
use super::super::{Canvas, pivot::Every};
use super::{MOST, SPANS};
use crate::theme::{Theme, font};
use crate::ui;
use rune::{Cursor, El, PopupItem, PopupMenu, Tx, col, el, row, text};
use rune_kit::Checkbox;

/// A choice in accent color that changes when someone presses it.
fn choice(t: &Theme, key: String, label: String, shown: &str) -> El {
    row()
        .key(key)
        .role("button")
        .focusable(true)
        .label(label)
        .h(24.0)
        .px(5.0)
        .items_center()
        .radius(4.0)
        .hover(t.hover)
        .press(t.press)
        .cursor(Cursor::Pointer)
        .child(small(shown.into(), t.accent))
}

pub(in crate::canvas) fn section(s: &Canvas, t: &Theme) -> El {
    let p = s.project();
    let i = p.active.0;
    let c = &p.tables[i].categories;
    let title = text("Categories").font(font(12.0, 550.0)).color(t.muted);
    let add = el()
        .key("category-add")
        .role("button")
        .label("Add Category")
        .h(24.0)
        .center()
        .child(text("Add Category").font(font(12.0, 500.0)).color(t.accent));
    let add = match c.levels.len() < MOST {
        true => add
            .focusable(true)
            .cursor(Cursor::Pointer)
            .on_press(Canvas::choose_category),
        false => add
            .disabled(true)
            .opacity(0.45)
            .help("A table can have up to three categories."),
    };
    let head = row()
        .w_full()
        .items_center()
        .child(title.grow(1.0))
        .child(add);
    let on = (!c.levels.is_empty()).then(|| {
        Checkbox::new(!c.off)
            .label("Group Rows")
            .on_toggle_tx(move |s: &mut Canvas, tx: &mut Tx| {
                let off = s.project().tables[i].categories.off;
                s.turn_categories(i, off, tx);
            })
            .build(&ui::kit(t))
            .key("category-on")
            .w_full()
            .h(24.0)
    });
    col()
        .w_full()
        .gap(6.0)
        .child(head)
        .children(on)
        .children((0..c.levels.len()).map(|n| level(s, t, i, n)))
}

/// One category: its column, what a group of dates covers, the order and a way to remove it.
fn level(s: &Canvas, t: &Theme, i: usize, n: usize) -> El {
    let p = s.project();
    let c = &p.tables[i].categories;
    let level = &c.levels[n];
    let (col, every, down) = (level.col, level.every, level.descending);
    let title = p.column_title(i, col);
    let way = if down { "Descending" } else { "Ascending" };
    let turn = choice(
        t,
        format!("category-way-{n}"),
        format!("{title}: {way}"),
        way,
    )
    .help(match down {
        true => "From Z to A, largest first",
        false => "From A to Z, smallest first",
    })
    .on_press(move |s: &mut Canvas, tx: &mut Tx| {
        let turn = |c: &mut super::Categories| c.levels[n].descending = !down;
        s.change_categories(i, "Change Category", turn, tx);
    });
    let remove = remove(
        t,
        format!("category-remove-{n}"),
        &format!("category {title}"),
        t.muted,
    )
    .on_press(move |s: &mut Canvas, tx: &mut Tx| s.remove_category(i, n, tx));
    let span = p.has_dates(i, col).then(|| {
        let key = format!("category-every-{n}");
        choice(
            t,
            key.clone(),
            format!("{title}: by {}", every.name()),
            every.name(),
        )
        .help("How much time a group covers")
        .on_press(move |s: &mut Canvas, tx: &mut Tx| {
            s.choose_span(i, n, every, key.clone(), tx);
        })
    });
    row()
        .key(format!("category-{n}"))
        .help(title.clone())
        .w_full()
        .h(26.0)
        .pl(8.0)
        .pr(3.0)
        .items_center()
        .radius(6.0)
        .fill(t.field)
        .opacity(if c.off { 0.55 } else { 1.0 })
        .child(small(title, t.text).grow(1.0))
        .children(span)
        .child(turn)
        .child(remove)
}

impl Canvas {
    fn choose_category(&mut self, tx: &mut Tx) {
        let p = self.project();
        let i = p.active.0;
        let t = &p.tables[i];
        let free = t.visible_cols().filter(|c| p.category_of(i, *c).is_none());
        let menu = free.fold(PopupMenu::new(), |menu, c| {
            menu.item(PopupItem::new(c.to_string(), p.column_title(i, c)))
        });
        let was = self.opened_groups(i);
        tx.popup_menu(menu, "category-add", move |s: &mut Canvas, id, tx| {
            let Some(col) = id.and_then(|id| id.parse().ok()) else {
                return;
            };
            if let Some(i) = s.still_grouped(&was, tx) {
                s.add_category(i, col, tx);
            }
        });
    }

    fn choose_span(&mut self, i: usize, n: usize, now: Every, key: String, tx: &mut Tx) {
        let menu = SPANS.into_iter().fold(PopupMenu::new(), |menu, every| {
            menu.item(PopupItem::new(every.name(), every.name()).checked(every == now))
        });
        let was = self.opened_groups(i);
        tx.popup_menu(menu, key, move |s: &mut Canvas, id, tx| {
            let chosen = SPANS.into_iter().find(|every| Some(every.name()) == id);
            let Some(every) = chosen.filter(|every| *every != now) else {
                return;
            };
            let change = |c: &mut super::Categories| {
                c.levels[n].every = every;
                c.regrouped(n);
            };
            if let Some(i) = s.still_grouped(&was, tx) {
                s.change_categories(i, "Change Category", change, tx);
            }
        });
    }
}
