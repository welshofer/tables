//! Varieties of the common number formats: currencies, ways to write a date and a number. Each is
//! a pattern, written as Google Sheets writes it.

use super::menus::Row::{self, Do, Line};
use super::{Canvas, Project};
use crate::engine::{Format, Pos, Value};
use crate::theme::{Theme, font, icons};
use rune::{Cursor, El, PopupItem, PopupMenu, Tx, icon, row, text};

pub(super) type DecimalCache = ((usize, Pos), Option<Pos>, Option<Pos>);

impl Project {
    pub(super) fn decimal_cell(&self) -> Option<Pos> {
        let (i, active) = (self.active.0, self.cell());
        let eligible = |pos| self.tables[i].visible(pos) && decimal(self.results.format(i, pos));
        let numeric = |pos| {
            eligible(pos)
                && matches!(self.results.value(i, pos), Value::Num(_))
                && matches!(
                    self.results.format(i, pos).kind(),
                    Format::Auto | Format::Number | Format::Currency | Format::Percent
                )
        };
        if numeric(active) {
            return Some(active);
        }
        if let Some((at, far, found)) = self.decimal_cache.get()
            && (at, far) == (self.active, self.far)
        {
            return found;
        }
        // A whole fractional column is scanned once, not on every frame.
        let found = self
            .range()
            .iter()
            .find(|&pos| numeric(pos))
            .or_else(|| {
                self.range().iter().find(|&pos| {
                    eligible(pos)
                        && matches!(
                            self.results.format(i, pos).kind(),
                            Format::Number | Format::Currency | Format::Percent
                        )
                })
            })
            .or_else(|| self.range().iter().find(|&pos| eligible(pos)));
        self.decimal_cache.set(Some((self.active, self.far, found)));
        found
    }
}

pub(super) const MONEY: &[Row] = &[
    Do("US Dollar", "usd", ""),
    Do("Euro", "pattern:\"€\"#,##0.00", ""),
    Do("British Pound", "pattern:\"£\"#,##0.00", ""),
    Do("Japanese Yen", "pattern:\"¥\"#,##0", ""),
    Do("Swiss Franc", "pattern:\"CHF \"#,##0.00", ""),
    Do("Canadian Dollar", "pattern:\"CA$\"#,##0.00", ""),
    Do("Australian Dollar", "pattern:\"A$\"#,##0.00", ""),
    Do("Chinese Yuan", "pattern:\"CN¥\"#,##0.00", ""),
    Do("Indian Rupee", "pattern:\"₹\"#,##0.00", ""),
    Do("Mexican Peso", "pattern:\"MX$\"#,##0.00", ""),
    Line,
    Do("Default Currency", "currency", ""),
    Do(
        "$1,234 in Parentheses",
        "pattern:\"$\"#,##0.00_);(\"$\"#,##0.00)",
        "",
    ),
    Do("Whole Dollars", "pattern:\"$\"#,##0", ""),
];

pub(super) const DATES: &[Row] = &[
    Do("Jan 5, 2026", "date", ""),
    Do("January 5, 2026", "pattern:mmmm d, yyyy", ""),
    Do("Monday, January 5, 2026", "pattern:dddd, mmmm d, yyyy", ""),
    Do("5 Jan 2026", "pattern:d mmm yyyy", ""),
    Do("1/5/2026", "pattern:m/d/yyyy", ""),
    Do("5/1/2026", "pattern:d/m/yyyy", ""),
    Do("2026-01-05", "pattern:yyyy-mm-dd", ""),
    Do("Jan 5", "pattern:mmm d", ""),
    Do("January 2026", "pattern:mmmm yyyy", ""),
    Line,
    Do("1/5/2026 7:08 PM", "pattern:m/d/yyyy h:mm am/pm", ""),
    Do("7:08 PM", "pattern:h:mm am/pm", ""),
    Do("19:08", "pattern:hh:mm", ""),
    Do("9:08", "pattern:h:mm", ""),
    Line,
    Do("Duration 26:05", "pattern:[h]:mm", ""),
    Do("Duration 26:05:09", "pattern:[h]:mm:ss", ""),
];

pub(super) const NUMBERS: &[Row] = &[
    Do("1,234.56", "number", ""),
    Do("1235", "pattern:0", ""),
    Do("(1,234.56)", "pattern:#,##0.00_);(#,##0.00)", ""),
    Do("1.2 K", "pattern:0.0, \"K\"", ""),
    Do("1.23E+03", "pattern:0.00E+00", ""),
];

pub(super) const FRACTIONS: &[Row] = &[
    Do("Up to 1 Digit", "fraction", ""),
    Do("Up to 2 Digits", "pattern:# ??/??", ""),
    Do("Up to 3 Digits", "pattern:# ???/???", ""),
    Line,
    Do("Halves", "pattern:# ?/2", ""),
    Do("Quarters", "pattern:# ?/4", ""),
    Do("Eighths", "pattern:# ?/8", ""),
    Do("Sixteenths", "pattern:# ?/16", ""),
    Do("Tenths", "pattern:# ?/10", ""),
    Do("Hundredths", "pattern:# ?/100", ""),
];

pub(super) fn fractional(format: Format) -> bool {
    matches!(format, Format::Custom(own) if own.fraction())
}

pub(super) fn decimal(format: Format) -> bool {
    !fractional(format) && crate::engine::numeral::Numeral::of(format).is_none()
}

pub(super) fn scientific(format: Format) -> bool {
    matches!(format, Format::Custom(own) if own.scientific())
}

pub(super) fn menu(s: &Canvas) -> PopupMenu {
    let p = s.project();
    let now = p.results.format(p.active.0, p.cell());
    let mut menu = PopupMenu::new();
    for (id, title, kind) in [
        ("auto", "Automatic", Format::Auto),
        ("number", "Number", Format::Number),
        ("currency", "Currency", Format::Currency),
        ("percent", "Percent", Format::Percent),
        ("date", "Date", Format::Date),
        ("text", "Plain Text", Format::Text),
    ] {
        menu = menu.item(PopupItem::new(id, title).checked(now.kind() == kind));
    }
    menu.separator()
        .item(
            PopupItem::new("more-decimals", "More Decimals").enabled(s.available("more-decimals")),
        )
        .item(
            PopupItem::new("fewer-decimals", "Fewer Decimals")
                .enabled(s.available("fewer-decimals")),
        )
}

/// The varieties of a format, if it has any.
fn varieties(format: Format) -> Option<&'static [Row]> {
    if crate::engine::numeral::Numeral::of(format).is_some() {
        return None;
    }
    if fractional(format) {
        return Some(FRACTIONS);
    }
    if super::durations::of(format).is_some() {
        return None;
    }
    match format.kind() {
        Format::Currency => Some(MONEY),
        Format::Date => Some(DATES),
        Format::Number => Some(NUMBERS),
        _ => None,
    }
}

/// Whether a command gives cells the format they have.
pub(super) fn is(format: Format, id: &str) -> bool {
    if id == "fraction" {
        return matches!(format, Format::Custom(own) if own.text() == "# ?/?");
    }
    match format {
        Format::Currency => matches!(id, "currency" | "usd"),
        Format::Date => id == "date",
        Format::Number => id == "number",
        Format::Custom(own) => {
            let same = |p: &str| p.replace("#,##", "") == own.text().replace("#,##", "");
            id.strip_prefix("pattern:")
                .is_some_and(|p| p == own.text() || (own.kind() == Format::Currency && same(p)))
                || (id == "currency" && same("\"$\"#,##0.00"))
        }
        _ => false,
    }
}

/// The inspector's choice between the varieties of the selected cell's format.
pub(super) fn style(format: Format, t: &Theme) -> Option<El> {
    let rows = varieties(format)?;
    let named = rows.iter().find_map(|row| match *row {
        Do(title, id, _) if id != "currency" && is(format, id) => Some(title),
        _ => None,
    });
    let label = named.unwrap_or("Custom");
    let title = |s: &'static str, color| text(s).font(font(12.0, 500.0)).color(color);
    Some(
        row()
            .key("format-style")
            .role("button")
            .label(format!("Style: {label}"))
            .focusable(true)
            .tab_always(true)
            .w_full()
            .h(30.0)
            .px(10.0)
            .items_center()
            .radius(6.0)
            .fill(t.field)
            .hover(t.hover)
            .press(t.press)
            .cursor(Cursor::Pointer)
            .child(title(label, t.text).truncate().grow(1.0))
            .child(icon(&icons::CHEVRON, 14.0).color(t.muted))
            .on_press(move |s: &mut Canvas, tx: &mut Tx| {
                if !s.finish_command(tx) {
                    return;
                }
                let p = s.project();
                let target = (p.id, p.tables[p.active.0].id, p.range());
                let menu = rows.iter().fold(PopupMenu::new(), |menu, row| match *row {
                    Do(title, id, _) => {
                        menu.item(PopupItem::new(id, title).checked(if id == "currency" {
                            s.checked(id) == Some(true)
                        } else {
                            is(format, id)
                        }))
                    }
                    _ => menu.separator(),
                });
                tx.popup_menu(menu, "format-style", move |s: &mut Canvas, id, tx| {
                    if let Some(id) = id {
                        let p = s.project();
                        if target != (p.id, p.tables[p.active.0].id, p.range()) {
                            s.refuse("The selection changed. Choose the format again.", tx);
                            return;
                        }

                        s.act(id, tx);
                    }
                });
            }),
    )
}
