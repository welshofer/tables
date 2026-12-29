use super::{Canvas, Table, layout::Arrange};
use crate::engine::Tint;
use crate::theme::{Theme, font};
use crate::ui;
use rune::{El, Tx, col, el, row, text};
use rune_kit::Checkbox;

fn label(t: &Theme, title: &str) -> El {
    text(title)
        .role("heading")
        .font(font(12.0, 550.0))
        .color(t.muted)
}

// The same two bars against a guide, transposed for top/middle/bottom.
fn alignment_icon(t: &Theme, vertical: bool, fraction: f32) -> El {
    let bar = |x, y, w, h| {
        let (x, y, w, h) = if vertical { (y, x, h, w) } else { (x, y, w, h) };
        el().absolute(x, y).size(w, h).radius(0.8).fill(t.text)
    };
    el().size(18.0, 18.0)
        .inert()
        .child(bar(0.5 + 15.5 * fraction, 1.0, 1.5, 16.0))
        .child(bar(3.5, 4.0, 11.0, 3.5))
        .child(bar(3.5 + 4.0 * fraction, 10.5, 7.0, 3.5))
}

pub(super) fn arrange(s: &Canvas, t: &Theme) -> El {
    use Arrange::*;
    let count = s.project().selected.len();
    if count < 2 {
        return text(
            "Shift-click another table’s title to align tables, or two more to distribute them.",
        )
        .w_full()
        .wrap()
        .font(font(11.5, 400.0))
        .color(t.muted);
    }
    let button = |action, key: &'static str, help: &'static str, content: El| {
        let (width, minimum) = match action {
            Horizontal | Vertical => (99.0, 3),
            _ => (64.0, 2),
        };
        let button = el()
            .key(key)
            .role("button")
            .label(help)
            .help(help)
            .size(width, 30.0)
            .center()
            .radius(6.0)
            .fill(t.field)
            .child(content);
        if count < minimum {
            button.disabled(true).opacity(0.45)
        } else {
            button
                .focusable(true)
                .hover(t.hover)
                .press(t.press)
                .on_press(move |s: &mut Canvas| s.project_mut().arrange_selected(action))
        }
    };
    let align = |vertical, items: [(Arrange, &'static str, &'static str); 3]| {
        let buttons = items
            .into_iter()
            .enumerate()
            .map(|(i, (action, key, help))| {
                let icon = alignment_icon(t, vertical, i as f32 / 2.0);
                button(action, key, help, icon)
            });
        row().w_full().gap(6.0).children(buttons)
    };
    let distribution = |title: &str| text(title).font(font(12.0, 500.0)).color(t.text);
    let mut panel = col()
        .w_full()
        .gap(8.0)
        .child(label(t, "Align"))
        .child(align(
            false,
            [
                (Left, "align-left", "Align left edges"),
                (Center, "align-center", "Align horizontal centers"),
                (Right, "align-right", "Align right edges"),
            ],
        ))
        .child(align(
            true,
            [
                (Top, "align-top", "Align top edges"),
                (Middle, "align-middle", "Align vertical centers"),
                (Bottom, "align-bottom", "Align bottom edges"),
            ],
        ))
        .child(label(t, "Distribute").mt(6.0))
        .child(
            row()
                .w_full()
                .gap(6.0)
                .child(button(
                    Horizontal,
                    "distribute-horizontal",
                    "Distribute horizontally",
                    distribution("Horizontal"),
                ))
                .child(button(
                    Vertical,
                    "distribute-vertical",
                    "Distribute vertically",
                    distribution("Vertical"),
                )),
        );
    if count < 3 {
        let hint = if count < 2 {
            "Shift-click titles to select two tables to align or three to distribute."
        } else {
            "Shift-click a third table to distribute."
        };
        panel = panel.child(
            text(hint)
                .w_full()
                .wrap()
                .font(font(11.5, 400.0))
                .color(t.muted),
        );
    }
    panel
}

pub(super) fn controls(s: &Canvas, t: &Theme) -> El {
    let rule = || el().w_full().h(1.0).fill(t.edge).my(8.0);
    let object = |key: &'static str, title: &'static str, ink, act: fn(&mut Canvas, &mut Tx)| {
        el().key(key)
            .role("button")
            .label(title)
            .focusable(true)
            .size(99.0, 30.0)
            .center()
            .radius(6.0)
            .fill(t.field)
            .hover(t.hover)
            .press(t.press)
            .child(text(title).font(font(12.0, 500.0)).color(ink))
            .on_press(act)
    };
    col()
        .w_full()
        .gap(8.0)
        .child(table_style(s, t))
        .children(super::dimensions::controls(s, t))
        .child(rule())
        .child(
            row()
                .w_full()
                .gap(6.0)
                .child(object(
                    "duplicate-tables",
                    "Duplicate",
                    t.text,
                    Canvas::duplicate_objects,
                ))
                .child(object(
                    "delete-tables",
                    "Delete",
                    t.danger,
                    Canvas::delete_tables,
                )),
        )
}

fn apply(s: &mut Canvas, change: impl Fn(&mut Table)) {
    let p = s.project_mut();
    for &i in &p.selected {
        change(&mut p.tables[i]);
    }
    p.refresh();
}

fn table_style(s: &Canvas, t: &Theme) -> El {
    let p = s.project();
    let selected = || p.selected.iter().map(|&i| &p.tables[i]);
    let now = selected()
        .next()
        .map(|table| table.tint)
        .filter(|&tint| selected().all(|table| table.tint == tint));
    let swatches = Tint::ALL.map(|tint| {
        ui::tint_button(t, true, now, Some(tint))
            .key(format!("table-tint-{}", tint.name()))
            .size(20.0, 20.0)
            .radius(10.0)
            .on_press(move |s: &mut Canvas| apply(s, |table| table.tint = tint))
    });
    let kit = ui::kit(t);
    // A pivot table has the headings and totals that its fields call for.
    let own = selected().all(|table| table.pivot.is_none());
    let toggle = |key: &'static str,
                  title: &'static str,
                  get: fn(&Table) -> bool,
                  set: fn(&mut Table, bool)| {
        let on = selected().all(get);
        Checkbox::new(on)
            .indeterminate(!on && selected().any(get))
            .label(title)
            .on_toggle(move |s: &mut Canvas| apply(s, |table| set(table, !on)))
            .build(&kit)
            .key(key)
            .w_full()
            .h(24.0)
    };
    col()
        .w_full()
        .gap(8.0)
        .child(text("Table Style").font(font(13.0, 600.0)).color(t.text))
        .child(super::table_styles::gallery(s, t))
        .children(
            [
                ("show-title", "Show Title"),
                ("show-caption", "Show Caption"),
            ]
            .map(|(id, title)| {
                let get = super::menus::setting(id).unwrap().0;
                let on = selected().all(get);
                Checkbox::new(on)
                    .indeterminate(!on && selected().any(get))
                    .label(title)
                    .on_toggle(move |s: &mut Canvas| s.toggle_setting(id))
                    .build(&kit)
                    .key(format!("table-{id}"))
                    .w_full()
                    .h(24.0)
            }),
        )
        .child(label(t, "Header Color").mt(4.0))
        .child(
            row()
                .role("group")
                .label("Table Color")
                .w_full()
                .gap(3.0)
                .children(swatches)
                .mb(4.0),
        )
        .children(own.then(|| {
            toggle(
                "table-header",
                "Header Row",
                |t| t.sheet.header,
                |t, on| t.sheet.header = on,
            )
        }))
        .children(own.then(|| {
            toggle(
                "table-header-col",
                "Header Column",
                |t| t.header_col,
                |t, on| t.header_col = on,
            )
        }))
        .children(own.then(|| {
            let on = selected().all(|table| table.footer);
            Checkbox::new(on)
                .indeterminate(!on && selected().any(|table| table.footer))
                .label("Footer Row")
                .on_toggle(|s: &mut Canvas| s.toggle_setting("footer"))
                .build(&kit)
                .key("table-footer")
                .w_full()
                .h(24.0)
        }))
        .child(toggle(
            "table-banded",
            "Alternating Rows",
            |t| t.banded,
            |t, on| t.banded = on,
        ))
        .child(toggle(
            "table-gridlines",
            "Gridlines",
            |t| t.gridlines,
            |t, on| t.gridlines = on,
        ))
}
