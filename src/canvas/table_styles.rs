//! Table designs sit underneath the formatting of individual cells.

use super::{Canvas, Table};
use crate::engine::{Pos, Style, Tint};
use crate::theme::Theme;
use rune::{Color, El, Key, col, el, row};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Design {
    #[default]
    Basic,
    Blue,
    Green,
    Gray,
    Orange,
    Purple,
    Teal,
    Red,
}

impl Design {
    pub(super) const ALL: [Self; 8] = [
        Self::Basic,
        Self::Blue,
        Self::Green,
        Self::Gray,
        Self::Orange,
        Self::Purple,
        Self::Teal,
        Self::Red,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Basic => "Basic",
            Self::Blue => "Blue Bands",
            Self::Green => "Green",
            Self::Gray => "Gray",
            Self::Orange => "Orange",
            Self::Purple => "Purple Bands",
            Self::Teal => "Teal Bands",
            Self::Red => "Red",
        }
    }

    fn settings(self) -> (Tint, bool, bool) {
        match self {
            Self::Basic => (Tint::Blue, false, true),
            Self::Blue => (Tint::Blue, true, true),
            Self::Green => (Tint::Green, false, true),
            Self::Gray => (Tint::Gray, false, false),
            Self::Orange => (Tint::Orange, false, false),
            Self::Purple => (Tint::Purple, true, true),
            Self::Teal => (Tint::Teal, true, false),
            Self::Red => (Tint::Red, false, true),
        }
    }

    pub(super) fn palette(self, t: &Theme, tint: Tint) -> Palette {
        let fill = t.fill(tint);
        let basic = self == Self::Basic;
        let body = if matches!(self, Self::Green | Self::Orange | Self::Red) {
            t.bg.mix(fill, 0.18)
        } else {
            t.bg
        };
        Palette {
            header: fill,
            side: if basic { fill } else { t.bg.mix(fill, 0.7) },
            footer: t.bg.mix(fill, 0.6),
            body,
            stripe: t.bg.mix(fill, 0.42),
            lines: if basic {
                t.edge
            } else {
                t.edge.mix(t.ink(tint), 0.12)
            },
            outline: if basic {
                t.edge
            } else {
                t.edge.mix(t.ink(tint), 0.35)
            },
        }
    }
}

pub(super) struct Palette {
    header: Color,
    side: Color,
    footer: Color,
    body: Color,
    stripe: Color,
    pub(super) lines: Color,
    pub(super) outline: Color,
}

/// The summary row of a group in a table with this header, fainter the deeper it is.
pub(super) fn summary(t: &Theme, header: Color, level: usize) -> Color {
    let shares = [0.62, 0.4, 0.22];
    t.bg.mix(header, shares[level.min(shares.len() - 1)])
}

impl Palette {
    pub(super) fn summary(&self, t: &Theme, level: usize) -> Color {
        summary(t, self.header, level)
    }

    pub(super) fn paint(
        &self,
        t: &Theme,
        table: &Table,
        p: Pos,
        slot: usize,
        style: &Style,
    ) -> Color {
        if let Some(fill) = style.fill {
            t.fill(fill)
        } else if table.sheet.header && p.row == 0 {
            self.header
        } else if table.header_col && p.col == 0 {
            self.side
        } else if table.is_footer(p.row) {
            self.footer
        } else if let Some(level) = table.subtotal(p.row) {
            self.summary(t, level + 1)
        } else if table.banded && slot % 2 == 0 {
            self.stripe
        } else {
            self.body
        }
    }
}

impl Table {
    pub(super) fn wear(&mut self, design: Design) {
        self.design = design;
        (self.tint, self.banded, self.gridlines) = design.settings();
    }
}

impl Canvas {
    fn choose_design(&mut self, design: Design) {
        if self.command_blocked()
            || self.pressing
            || self.panning
            || self.project().selected.is_empty()
        {
            return;
        }
        let p = self.project_mut();
        for &i in &p.selected {
            p.tables[i].wear(design);
        }
        p.refresh();
    }
}

pub(super) fn gallery(s: &Canvas, t: &Theme) -> El {
    let button = |design: Design| {
        let (tint, banded, lines) = design.settings();
        let look = design.palette(t, tint);
        let selected = s.project().selected.iter().all(|&i| {
            let table = &s.project().tables[i];
            table.design == design
                && (table.tint, table.banded, table.gridlines) == (tint, banded, lines)
        });
        let mut picture = el()
            .size(85.0, 32.0)
            .fill(look.lines)
            .border(1.0, look.outline)
            .inert();
        for r in 0..4 {
            for c in 0..4 {
                let fill = match (r, c) {
                    (0, _) => look.header,
                    (_, 0) => look.side,
                    (3, _) => look.footer,
                    (2, _) if banded => look.stripe,
                    _ => look.body,
                };
                let gap = if lines { 1.0 } else { 0.0 };
                picture = picture.child(
                    el().absolute(1.0 + c as f32 * 20.75, 1.0 + r as f32 * 7.5)
                        .size(20.75 - gap, 7.5 - gap)
                        .fill(fill)
                        .inert(),
                );
            }
        }
        el().key(format!("table-design-{design:?}"))
            .role("button")
            .label(design.name())
            .help(format!("Apply the {} table style", design.name()))
            .focusable(true)
            .a11y_selected(selected)
            .size(99.0, 44.0)
            .radius(6.0)
            .border(
                if selected { 2.0 } else { 1.0 },
                if selected { t.accent } else { t.edge },
            )
            .hover(t.hover)
            .press(t.press)
            .center()
            .child(picture)
            .on_key(move |s: &mut Canvas, ev, _| {
                if ev.mods != Default::default()
                    || !(ev.key == Key::Enter || matches!(&ev.key, Key::Text(v) if v == " "))
                {
                    return false;
                }
                s.choose_design(design);
                true
            })
            .on_press(move |s: &mut Canvas| s.choose_design(design))
    };
    col()
        .w_full()
        .gap(5.0)
        .role("group")
        .label("Table Styles")
        .children(
            Design::ALL
                .chunks(2)
                .map(|pair| row().gap(6.0).children(pair.iter().copied().map(button))),
        )
}
