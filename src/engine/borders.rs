use super::{Sheet, Style, Tint};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Line {
    #[default]
    Thin,
    Thick,
    Dashed,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Border {
    pub line: Line,
    pub color: Tint,
    pub order: u64,
}

pub fn next_order(sheet: &Sheet) -> u64 {
    orders(sheet.cells().iter().map(|(_, c)| c.style))
        .max()
        .unwrap_or(0)
        .saturating_add(1)
}

pub fn first_order(styles: impl IntoIterator<Item = Style>) -> u64 {
    orders(styles).min().unwrap_or(0)
}

fn orders(styles: impl IntoIterator<Item = Style>) -> impl Iterator<Item = u64> {
    styles
        .into_iter()
        .flat_map(|s| s.borders.into_iter().flatten().map(|b| b.order))
}

pub fn stamp(style: &mut Style, order: u64, first: u64) {
    for border in style.borders.iter_mut().flatten() {
        border.order = order.saturating_add(border.order.saturating_sub(first));
    }
}
