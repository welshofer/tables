//! Varieties of the common number formats: currencies, ways to write a date and a number. Each is
//! a pattern, written as Google Sheets writes it.

use super::Canvas;
use super::menus::Row::{self, Do, Line};
use crate::engine::Format;
use crate::theme::{Theme, font, icons};
use rune::{Cursor, El, PopupItem, PopupMenu, Tx, icon, row, text};

pub(super) const MONEY: &[Row] = &[
    Do("US Dollar", "currency", ""),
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

/// The varieties of a format, if it has any.
fn varieties(format: Format) -> Option<&'static [Row]> {
    match format.kind() {
        Format::Currency => Some(MONEY),
        Format::Date => Some(DATES),
        Format::Number => Some(NUMBERS),
        _ => None,
    }
}

/// Whether a command gives cells the format they have.
pub(super) fn is(format: Format, id: &str) -> bool {
    match format {
        Format::Currency => id == "currency",
        Format::Date => id == "date",
        Format::Number => id == "number",
        Format::Custom(own) => id.strip_prefix("pattern:") == Some(own.text()),
        _ => false,
    }
}

/// The inspector's choice between the varieties of the selected cell's format.
pub(super) fn style(format: Format, t: &Theme) -> Option<El> {
    let rows = varieties(format)?;
    let named = rows.iter().find_map(|row| match *row {
        Do(title, id, _) if is(format, id) => Some(title),
        _ => None,
    });
    let label = named.unwrap_or("Custom");
    let title = |s: &'static str, color| text(s).font(font(12.0, 500.0)).color(color);
    Some(
        row()
            .key("format-style")
            .role("button")
            .label(format!("Style: {label}"))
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
                s.finish(true, tx);
                let menu = rows.iter().fold(PopupMenu::new(), |menu, row| match *row {
                    Do(title, id, _) => {
                        menu.item(PopupItem::new(id, title).checked(is(format, id)))
                    }
                    _ => menu.separator(),
                });
                tx.popup_menu(menu, "format-style", |s: &mut Canvas, id, tx| {
                    if let Some(id) = id {
                        s.format(id, tx);
                    }
                });
            }),
    )
}
