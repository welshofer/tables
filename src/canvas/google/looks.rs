//! How a cell looks, one part at a time, so that only what someone changed here is sent. Two
//! versions are the same if Google would show the same for both: it has fewer text sizes, and
//! every color of its own.

use super::{Tab, grid};
use crate::engine::sheet::TEXT_SIZE;
use crate::engine::{HAlign, Style, Tint, VAlign};
use crate::theme::on_paper;
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Look {
    Bold,
    Italic,
    Underline,
    Strike,
    Size,
    Color,
    Fill,
    Align,
    VAlign,
    Wrap,
}

use Look::*;

/// Google's usual size is 10, this app's 13.
pub(super) fn from_google(size: f64) -> Option<u8> {
    (size != 10.0).then(|| (size * 1.3).round().clamp(6.0, 96.0) as u8)
}

fn to_google(size: Option<u8>) -> i64 {
    (f64::from(size.unwrap_or(TEXT_SIZE)) / 1.3).round() as i64
}

/// The color of a tint on white paper.
fn rgb(tint: Tint, fill: bool) -> u32 {
    let (paper, ink) = on_paper(tint);
    tint.fixed().unwrap_or(if fill { paper } else { ink })
}

/// The color that comes back once Google has this one. Black text and a white fill are what a
/// cell without a color has there.
fn shown(tint: Option<Tint>, fill: bool) -> Option<u32> {
    let usual = if fill { 0xFF_FFFF } else { 0 };
    let color = tint.and_then(|t| {
        let near = || grid::nearest(rgb(t, fill)).fixed();
        t.fixed().or_else(near)
    });
    color.filter(|color| *color != usual)
}

/// The fill, the text color, the size and the wrapping exactly as Google has them.
pub(super) fn exact(format: &Value) -> [Option<u32>; 4] {
    let text = &format["textFormat"];
    let color = |rgb: Option<[u8; 3]>| rgb.map(|[r, g, b]| u32::from_be_bytes([0, r, g, b]));
    [
        color(grid::rgb(
            &format["backgroundColorStyle"],
            &format["backgroundColor"],
        )),
        color(grid::rgb(
            &text["foregroundColorStyle"],
            &text["foregroundColor"],
        )),
        text["fontSize"].as_f64().map(|size| size.round() as u32),
        // Without a strategy, text runs over the next cells.
        ["WRAP", "CLIP", "LEGACY_WRAP"]
            .iter()
            .zip(1..)
            .find_map(|(how, n)| (format["wrapStrategy"] == *how).then_some(n)),
    ]
}

/// The same for a look that is sent.
pub(super) fn sent(style: &Style) -> [Option<u32>; 4] {
    let mut cell = json!({});
    for look in changed(&Style::default(), style) {
        look.write(style, &mut cell);
    }
    exact(&cell["userEnteredFormat"])
}

const FINER: [Look; 4] = [Fill, Color, Size, Wrap];

fn finer(tab: &Tab, at: (u32, u32)) -> Option<[Option<u32>; 4]> {
    let cells = tab.finer.0.as_ref()?;
    let found = cells.binary_search_by_key(&at, |cell| (cell.0, cell.1));
    Some(found.map_or([None; 4], |i| cells[i].2))
}

/// What is another in Google than before, even if it looks the same here.
pub(super) fn finer_changes(old: &Tab, new: &Tab, at: (u32, u32)) -> Vec<Look> {
    let (Some(old), Some(new)) = (finer(old, at), finer(new, at)) else {
        return vec![];
    };
    let each = FINER.into_iter().zip(old.into_iter().zip(new));
    let changed = each.filter(|(_, (old, new))| old != new);
    changed.map(|(look, _)| look).collect()
}

/// Agrees on what Google now has exactly for one part of a cell's look.
pub(super) fn agree(old: &mut Tab, new: &Tab, at: (u32, u32), look: Look) {
    let Some(i) = FINER.iter().position(|finer| *finer == look) else {
        return;
    };
    let (Some(mut now), Some(there)) = (finer(old, at), finer(new, at)) else {
        return;
    };
    now[i] = there[i];
    let cells = old.finer.0.get_or_insert_default();
    match cells.binary_search_by_key(&at, |cell| (cell.0, cell.1)) {
        Ok(found) => cells[found].2 = now,
        Err(place) => cells.insert(place, (at.0, at.1, now)),
    }
}

impl Look {
    pub(super) const ALL: [Self; 10] = [
        Bold, Italic, Underline, Strike, Size, Color, Fill, Align, VAlign, Wrap,
    ];

    pub(super) fn same(self, a: &Style, b: &Style) -> bool {
        match self {
            Bold => a.bold == b.bold,
            Italic => a.italic == b.italic,
            Underline => a.underline == b.underline,
            Strike => a.strike == b.strike,
            Size => a.size == b.size || to_google(a.size) == to_google(b.size),
            Color => a.color == b.color || shown(a.color, false) == shown(b.color, false),
            Fill => a.fill == b.fill || shown(a.fill, true) == shown(b.fill, true),
            Align => a.align == b.align,
            VAlign => a.valign == b.valign,
            Wrap => a.wrap == b.wrap,
        }
    }

    pub(super) fn copy(self, from: &Style, to: &mut Style) {
        match self {
            Bold => to.bold = from.bold,
            Italic => to.italic = from.italic,
            Underline => to.underline = from.underline,
            Strike => to.strike = from.strike,
            Size => to.size = from.size,
            Color => to.color = from.color,
            Fill => to.fill = from.fill,
            Align => to.align = from.align,
            VAlign => to.valign = from.valign,
            Wrap => to.wrap = from.wrap,
        }
    }

    /// Where Google keeps it. A color is there twice, and both have to say the same.
    pub(super) fn fields(self) -> &'static [&'static str] {
        match self {
            Bold => &["userEnteredFormat.textFormat.bold"],
            Italic => &["userEnteredFormat.textFormat.italic"],
            Underline => &["userEnteredFormat.textFormat.underline"],
            Strike => &["userEnteredFormat.textFormat.strikethrough"],
            Size => &["userEnteredFormat.textFormat.fontSize"],
            Color => &[
                "userEnteredFormat.textFormat.foregroundColorStyle",
                "userEnteredFormat.textFormat.foregroundColor",
            ],
            Fill => &[
                "userEnteredFormat.backgroundColorStyle",
                "userEnteredFormat.backgroundColor",
            ],
            Align => &["userEnteredFormat.horizontalAlignment"],
            VAlign => &["userEnteredFormat.verticalAlignment"],
            Wrap => &["userEnteredFormat.wrapStrategy"],
        }
    }

    /// Puts it into a cell for Google. What isn't there is cleared, as its field is sent.
    pub(super) fn write(self, style: &Style, cell: &mut Value) {
        let color = |tint: Option<Tint>, fill| {
            let [_, red, green, blue] = rgb(tint?, fill).to_be_bytes();
            let [red, green, blue] = [red, green, blue].map(|c| f64::from(c) / 255.0);
            Some(json!({"red": red, "green": green, "blue": blue}))
        };
        let format = &mut cell["userEnteredFormat"];
        match self {
            Bold => format["textFormat"]["bold"] = json!(style.bold),
            Italic => format["textFormat"]["italic"] = json!(style.italic),
            Underline => format["textFormat"]["underline"] = json!(style.underline),
            Strike => format["textFormat"]["strikethrough"] = json!(style.strike),
            Size => {
                if style.size.is_some() {
                    format["textFormat"]["fontSize"] = json!(to_google(style.size));
                }
            }
            Color => {
                if let Some(rgb) = color(style.color, false) {
                    format["textFormat"]["foregroundColorStyle"]["rgbColor"] = rgb.clone();
                    format["textFormat"]["foregroundColor"] = rgb;
                }
            }
            Fill => {
                if let Some(rgb) = color(style.fill, true) {
                    format["backgroundColorStyle"]["rgbColor"] = rgb.clone();
                    format["backgroundColor"] = rgb;
                }
            }
            Align => {
                if let Some(align) = style.align {
                    format["horizontalAlignment"] = json!(match align {
                        HAlign::Left => "LEFT",
                        HAlign::Center => "CENTER",
                        HAlign::Right => "RIGHT",
                    });
                }
            }
            VAlign => {
                if let Some(align) = style.valign {
                    format["verticalAlignment"] = json!(match align {
                        self::VAlign::Top => "TOP",
                        self::VAlign::Middle => "MIDDLE",
                        self::VAlign::Bottom => "BOTTOM",
                    });
                }
            }
            Wrap => {
                let how = if style.wrap { "WRAP" } else { "OVERFLOW_CELL" };
                format["wrapStrategy"] = json!(how);
            }
        }
    }
}

/// What about its look is another in the second version.
pub(super) fn changed<'a>(from: &'a Style, to: &'a Style) -> impl Iterator<Item = Look> + 'a {
    let looks = Look::ALL.into_iter();
    looks.filter(move |look| from != to && !look.same(from, to))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_size_and_color_comes_back_as_one_that_counts_as_the_same() {
        let style = |size, color, fill| Style {
            size,
            color,
            fill,
            ..Style::default()
        };
        for size in 6..=96 {
            let back = from_google(to_google(Some(size)) as f64);
            assert!(Size.same(&style(Some(size), None, None), &style(back, None, None)));
        }
        let tints = Tint::ALL.into_iter().chain(Tint::shades());
        for tint in tints.chain([Tint::Black, Tint::White]) {
            let ours = style(None, Some(tint), Some(tint));
            let back = |fill| Some(grid::nearest(rgb(tint, fill)));
            let back = style(None, back(false), back(true));
            assert_eq!(changed(&ours, &back).next(), None, "{tint:?}");
        }
        let (plain, black) = (
            Style::default(),
            style(None, Some(Tint::Black), Some(Tint::White)),
        );
        assert_eq!(changed(&plain, &black).count(), 0);
        let loud = style(Some(20), Some(Tint::Red), Some(Tint::Black));
        assert_eq!(
            changed(&plain, &loud).collect::<Vec<_>>(),
            [Size, Color, Fill]
        );
    }
}
