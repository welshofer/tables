//! A marker for the footer's destination while rows are added, without moving any cells.

use super::{
    Canvas, Table, rows,
    view::{CELL_H, GUTTER, HEAD},
};
use crate::engine::{Pos, Value};
use crate::theme::{Theme, font};
use rune::{El, el, text};

pub(super) struct Preview {
    pub(super) row: u32,
    y: f32,
    height: f32,
}

impl Preview {
    pub(super) fn message(&self) -> String {
        format!(
            "Footer row will move to row {}. Press Escape to cancel.",
            self.row + 1
        )
    }
}

fn empty_height(source: &Table) -> f32 {
    let row = source.rows - 2;
    if row == 0 && source.sheet.header {
        return CELL_H;
    }
    let previous = row
        .checked_sub(1)
        .filter(|&r| r > 0 || !source.sheet.header);
    source
        .visible_cols()
        .map(|col| {
            let style = source.sheet.style(Pos::new(col, row));
            let shared = previous.is_none_or(|r| source.sheet.style(Pos::new(col, r)) == style);
            if shared && style.wrap {
                rows::height(1, &style).ceil().clamp(CELL_H, 1_000.0)
            } else {
                CELL_H
            }
        })
        .fold(CELL_H, f32::max)
}

impl Canvas {
    pub(super) fn footer_preview(&self, i: usize) -> Option<Preview> {
        if self.resizing != Some(i) {
            return None;
        }
        let source = self.put_away.2.as_ref()?;
        let table = self.project().tables.get(i)?;
        let old = source.rows.checked_sub(1)?;
        if source.id != table.id
            || !table.footer
            || !source.is_footer(old)
            || !source.row_visible(old)
            || table.rows <= source.rows
        {
            return None;
        }
        let blanks = table.filter.as_ref().is_none_or(|filter| {
            filter
                .columns()
                .iter()
                .all(|(_, keep)| keep.passes(&Value::Empty, ""))
        });
        let added = if blanks { table.rows - source.rows } else { 0 };
        Some(Preview {
            row: table.rows - 1,
            y: table.y(old) + added as f32 * empty_height(source),
            height: source.height(old),
        })
    }
}

pub(super) fn marker(s: &Canvas, t: &Theme, i: usize) -> Option<El> {
    let preview = s.footer_preview(i)?;
    let p = s.project();
    let table = &p.tables[i];
    let [width, _] = table.size();
    let top = table.title_height() + HEAD;
    let [x, y] = table.position.get();
    let [px, py] = p.pan.get();
    let [room_w, room_h] = s.world_viewport();
    let [dx, dy] = table.pinned([px, py]);
    let start = top + preview.y;
    let pinned = if table.freeze_row && table.row_visible(0) {
        top + dy + table.height(0)
    } else {
        0.0
    };
    let visible_top = start.max(-y - py).max(pinned);
    let visible_bottom = (start + preview.height).min(room_h - y - py);
    if visible_top >= visible_bottom || x + px >= room_w || x + px + width <= 0.0 {
        return None;
    }
    let frozen = if table.freeze_col && table.col_visible(0) {
        GUTTER + dx + table.width(0)
    } else {
        GUTTER
    };
    let left = (-x - px + 8.0).max(frozen + 8.0);
    let text_width = (width - left - 8.0)
        .min(room_w - x - px - left - 8.0)
        .max(0.0);
    let label = format!("Footer row will move here (row {}).", preview.row + 1);
    let band = el()
        .key(format!("table-{i}-footer-preview"))
        .absolute(0.0, start - visible_top)
        .size(width, preview.height)
        .border(1.5, t.accent)
        .fill(t.accent.alpha(0.08))
        .children((text_width >= 24.0).then(|| {
            text(label)
                .absolute(left, 2.0)
                .size(text_width, preview.height - 4.0)
                .font(font(12.0, 550.0))
                .color(t.accent)
                .truncate_fade()
        }))
        .inert();
    Some(
        el().key(format!("table-{i}-footer-preview-clip"))
            .absolute(0.0, visible_top)
            .size(width, visible_bottom - visible_top)
            .clip_soft(0.0)
            .child(band),
    )
}
