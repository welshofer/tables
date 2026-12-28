//! A copied block becomes an independent table without using the system clipboard.

use super::{Canvas, Project};
use rune::Tx;

impl Project {
    pub(super) fn table_space(&self, at: [f32; 2], size: [f32; 2]) -> bool {
        self.objects().all(|(position, other)| {
            let position = position.get();
            (0..2).any(|a| {
                at[a] + size[a] + 12.0 <= position[a] || position[a] + other[a] + 12.0 <= at[a]
            })
        })
    }
}

impl Canvas {
    pub(super) fn can_table_from_selection(&self) -> bool {
        let p = self.project();
        let range = p.range();
        p.cells_selected()
            && p.active_visible()
            && !self.is_typing()
            && self.renaming.is_none()
            && !self.link_draft
            && self.chart_data.is_none()
            && (range.min.col..=range.max.col)
                .filter(|&c| p.tables[p.active.0].col_visible(c))
                .count() as u32
                <= p.free_columns()
    }

    pub(super) fn table_from_selection(&mut self, at: Option<[f32; 2]>, tx: &mut Tx) {
        if !self.can_table_from_selection() {
            self.refuse("Choose visible cells with room for another table.", tx);
            return;
        }
        self.notice = None;
        let Some(table) = self.selection_table() else {
            return;
        };
        let p = self.project();
        let source = &p.tables[p.active.0];
        let size = table.size();
        let mut position = at.unwrap_or_else(|| {
            let [x, y] = source.position.get();
            [x + source.size()[0] + 24.0, y]
        });
        if at.is_none() {
            while !p.table_space(position, size) {
                position[0] = p
                    .objects()
                    .filter_map(|(other, extent)| {
                        let other = other.get();
                        let overlaps = !(0..2).any(|a| {
                            position[a] + size[a] + 12.0 <= other[a]
                                || other[a] + extent[a] + 12.0 <= position[a]
                        });
                        overlaps.then_some(other[0] + extent[0] + 24.0)
                    })
                    .fold(position[0], f32::max);
            }
        } else if !p.table_space(position, size) {
            self.refuse(
                "Choose empty canvas space with room for the whole table.",
                tx,
            );
            return;
        }
        let cells = table.cols * table.rows;
        table.position.set(position);
        let p = self.project_mut();
        if let Err(error) = p.put_tables(vec![table]) {
            self.refuse(error, tx);
            return;
        }
        p.recalculate();
        let (i, cell) = p.active;
        let name = p.tables[i].name.clone();
        self.reveal_cell(i, cell);
        self.say(
            format!(
                "Created “{name}” from {}. The original cells are unchanged.",
                super::count(cells as usize, "cell")
            ),
            tx,
        );
        tx.blur();
        tx.instant();
    }
}
