//! A temporary comparison of the selection, independent of saved styles and rules.

use super::{Canvas, Project, menus::Row};
use crate::engine::{Pos, Rect, Tint, Value, col_name};
use crate::theme::{Theme, font, icons};
use rune::{Cursor, El, Tx, el, icon, row, text};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Scheme {
    #[default]
    Off,
    Blue,
    Teal,
    OrangeBlue,
    PurpleGreen,
}

pub(super) const MENU: &[Row] = &[
    Row::Do("Blue", "heatmap-blue", ""),
    Row::Do("Teal", "heatmap-teal", ""),
    Row::Do("Orange to Blue", "heatmap-orange-blue", ""),
    Row::Do("Purple to Green", "heatmap-purple-green", ""),
    Row::Line,
    Row::Do("Off", "heatmap-off", ""),
];

impl Scheme {
    pub(super) fn of(id: &str) -> Option<Self> {
        Some(match id {
            "heatmap-blue" => Self::Blue,
            "heatmap-teal" => Self::Teal,
            "heatmap-orange-blue" => Self::OrangeBlue,
            "heatmap-purple-green" => Self::PurpleGreen,
            "heatmap-off" => Self::Off,
            _ => return None,
        })
    }

    pub(super) fn scale(self, p: &Project, dark: bool) -> Option<Scale> {
        if self == Self::Off || !p.cells_selected() || !p.active_visible() || p.in_pivot() {
            return None;
        }
        let i = p.active.0;
        let table = &p.tables[i];
        let end = table.closing_row().unwrap_or(table.rows);
        let mut parts = p.ranges();
        if p.one_cell() && !p.by_heading() {
            let col = p.cell().col;
            parts = vec![Rect::new(Pos::new(col, 0), Pos::new(col, table.rows - 1))];
        }
        parts.retain_mut(|r| {
            r.min.col = r.min.col.max(u32::from(table.header_col));
            r.min.row = r.min.row.max(u32::from(table.sheet.header));
            r.max.row = r.max.row.min(end.saturating_sub(1));
            end > 0 && r.min.col <= r.max.col && r.min.row <= r.max.row
        });
        let summary = p.results.summaries(i, table, &parts);
        let colors = match (self, dark) {
            (Self::Blue, false) => ["Blue 50", "Blue 200", "Blue 400", "Blue 700", "Blue 900"],
            (Self::Blue, true) => ["Blue 950", "Blue 800", "Blue 700", "Blue 400", "Blue 200"],
            (Self::Teal, false) => ["Teal 50", "Teal 200", "Teal 500", "Teal 800", "Teal 950"],
            (Self::Teal, true) => ["Teal 950", "Teal 900", "Teal 800", "Teal 500", "Teal 200"],
            (Self::OrangeBlue, false) => [
                "Orange 800",
                "Orange 300",
                "Slate 100",
                "Sky 300",
                "Blue 800",
            ],
            (Self::OrangeBlue, true) => [
                "Orange 300",
                "Orange 800",
                "Slate 800",
                "Blue 800",
                "Sky 300",
            ],
            (Self::PurpleGreen, false) => [
                "Purple 800",
                "Purple 300",
                "Slate 100",
                "Emerald 300",
                "Emerald 800",
            ],
            (Self::PurpleGreen, true) => [
                "Purple 300",
                "Purple 800",
                "Slate 800",
                "Emerald 800",
                "Emerald 300",
            ],
            (Self::Off, _) => return None,
        };
        Some(Scale {
            parts,
            min: summary.min,
            max: summary.max,
            empty: summary.numbers == 0,
            shades: colors.map(|name| Tint::try_from(name.to_owned()).expect("heatmap shade")),
        })
    }
}

pub(super) struct Scale {
    parts: Vec<Rect>,
    min: f64,
    max: f64,
    empty: bool,
    shades: [Tint; 5],
}

impl Scale {
    pub(super) fn shade(&self, at: Pos, value: &Value) -> Option<(usize, Tint)> {
        let Value::Num(n) = *value else { return None };
        if self.empty || !n.is_finite() || !self.parts.iter().any(|r| r.contains(at)) {
            return None;
        }
        let span = self.max - self.min;
        let fraction = if span == 0.0 {
            0.5
        } else if span.is_finite() {
            (n - self.min) / span
        } else {
            // Opposite finite extremes can overflow when subtracted.
            (n / 2.0 - self.min / 2.0) / (self.max / 2.0 - self.min / 2.0)
        };
        let level = (fraction.clamp(0.0, 1.0) * 4.0).round() as usize;
        Some((level + 1, self.shades[level]))
    }

    pub(super) fn legend(&self, t: &Theme) -> El {
        let label = |word| text(word).font(font(11.0, 500.0)).color(t.muted);
        let colors = row().gap(1.0).children(
            self.shades
                .map(|shade| el().size(11.0, 12.0).radius(2.0).fill(t.fill(shade))),
        );
        let key = if self.empty {
            label("No numbers")
        } else {
            row()
                .gap(6.0)
                .items_center()
                .child(label("Low"))
                .child(colors)
                .child(label("High"))
        };
        row()
            .key("heatmap-legend")
            .role("button")
            .label(if self.empty {
                "Heatmap: no numbers. Turn off heatmap"
            } else {
                "Turn off heatmap"
            })
            .help(
                "Heatmap compares the selection, or the column for one cell. Click to turn it off.",
            )
            .focusable(true)
            .tab_always(true)
            .press_on_return()
            .h(26.0)
            .px(6.0)
            .gap(7.0)
            .items_center()
            .radius(6.0)
            .hover(t.hover)
            .press(t.press)
            .cursor(Cursor::Pointer)
            .child(key)
            .child(icon(&icons::CLOSE, 12.0).color(t.muted))
            .on_press(|s: &mut Canvas, tx: &mut Tx| s.act("heatmap-off", tx))
    }
}

impl Canvas {
    pub(super) fn show_heatmap(&mut self, scheme: Scheme, tx: &mut Tx) {
        self.heatmap = scheme;
        let p = self.project();
        let message = if scheme == Scheme::Off {
            "Heatmap off.".into()
        } else if p.one_cell() && !p.by_heading() {
            format!("Heatmap: column {}.", col_name(p.cell().col))
        } else {
            "Heatmap: selection.".into()
        };
        self.say(message, tx);
        tx.instant();
    }
}
