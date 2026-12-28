//! Showing formulas changes only the grid's presentation.

use super::Canvas;
use crate::engine::{Pos, Value};
use rune::Tx;

impl Canvas {
    pub(super) fn formula_text(&self, i: usize, at: Pos) -> Option<&str> {
        self.project()
            .tables
            .get(i)?
            .sheet
            .cell(at)
            .filter(|cell| self.show_formulas && cell.is_formula())
            .map(|cell| cell.input.as_ref())
    }

    pub(super) fn formula_label(&self, i: usize, at: Pos, value: &Value) -> String {
        let name = self.project().cell_name(i, at, value);
        match self.formula_text(i, at) {
            Some(formula) => format!("{name}; showing {formula}"),
            None => name,
        }
    }

    pub(super) fn toggle_formulas(&mut self, tx: &mut Tx) {
        self.show_formulas = !self.show_formulas;
        self.say(
            if self.show_formulas {
                "Formulas are shown. Copying and exporting still use the cells themselves."
            } else {
                "Calculated results are shown."
            }
            .into(),
            tx,
        );
        tx.instant();
    }
}
