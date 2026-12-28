//! Copy Style and Paste Style: how something looks, without what it holds. A look can go from a
//! cell to a text box and back, and from one table to others.

use super::Canvas;
use crate::engine::{Style, Tint};
use rune::Tx;

#[derive(Clone, Copy)]
pub(super) enum Look {
    Text(Style),
    Table {
        tint: Tint,
        design: super::table_styles::Design,
        banded: bool,
        gridlines: bool,
    },
}

impl Canvas {
    /// The look of the active cell, of the selected text box or of the one selected table.
    fn look_here(&self) -> Option<Look> {
        let p = self.project();
        if let Some(i) = p.words() {
            return Some(Look::Text(p.charts[i].style));
        }
        if p.cells_selected() {
            return p.active_visible().then(|| Look::Text(p.style()));
        }
        let &[i] = &p.selected[..] else { return None };
        let table = &p.tables[i];
        Some(Look::Table {
            tint: table.tint,
            design: table.design,
            banded: table.banded,
            gridlines: table.gridlines,
        })
    }

    pub(super) fn can_copy_style(&self) -> bool {
        self.look_here().is_some()
    }

    pub(super) fn can_paste_style(&self) -> bool {
        let p = self.project();
        match self.look {
            Some(Look::Text(_)) => p.cells_selected() || p.words().is_some(),
            Some(Look::Table { .. }) => !p.selected.is_empty(),
            None => false,
        }
    }

    pub(super) fn copy_style(&mut self, tx: &mut Tx) {
        let Some(look) = self.look_here() else { return };
        self.look = Some(look);
        let next = match look {
            Look::Text(_) => "cells or a text box",
            Look::Table { .. } => "other tables",
        };
        self.say(
            format!("Style copied. Select {next} and choose Paste Style."),
            tx,
        );
        tx.instant();
    }

    pub(super) fn paste_style(&mut self, tx: &mut Tx) {
        let p = self.project();
        let border_order = crate::engine::borders::next_order(&p.tables[p.active.0].sheet);
        match self.look {
            Some(Look::Text(look)) => self.restyle(
                |style| {
                    // How a number is written belongs to the number.
                    let (format, decimals, control) = (style.format, style.decimals, style.control);
                    *style = Style {
                        format,
                        decimals,
                        control,
                        ..look
                    };
                    crate::engine::borders::stamp(
                        style,
                        border_order,
                        crate::engine::borders::first_order([look]),
                    );
                },
                tx,
            ),
            Some(Look::Table {
                tint,
                design,
                banded,
                gridlines,
            }) => {
                let p = self.project_mut();
                for &i in &p.selected {
                    let table = &mut p.tables[i];
                    (table.tint, table.banded, table.gridlines) = (tint, banded, gridlines);
                    table.design = design;
                }
                self.changed();
                tx.instant();
            }
            None => {}
        }
    }
}
