//! Evaluate all the tables together on a temporary sheet. Each table gets a
//! disjoint band of columns, independent of its position or stacking order.

use super::{Table, names};
use crate::app::now_serial;
use crate::engine::functions::{FUNCTIONS, Function};
use crate::engine::parse::{self, Tok};
use crate::engine::value::ErrorKind;
use crate::engine::{Calc, Format, Pos, Rect, Sheet, Value};

/// The functions that work on a canvas. COLUMN would give away where a table is on the temporary
/// sheet.
pub(super) fn functions() -> impl Iterator<Item = &'static Function> {
    FUNCTIONS.iter().filter(|f| f.name != "COLUMN")
}

#[derive(Default)]
pub(super) struct Results {
    sheet: Sheet,
    calc: Calc,
    bands: Vec<Rect>,
}

impl Results {
    pub(super) fn run(&mut self, tables: &[Table]) {
        self.prepare(tables);
        self.calc.run(&self.sheet, now_serial());
    }

    /// The same once more after some cells changed, at the same moment and with the same luck.
    pub(super) fn again(&mut self, tables: &[Table]) {
        self.at(self.calc.moment(), tables);
    }

    /// The same as at an earlier moment.
    pub(super) fn at(&mut self, moment: (u64, f64), tables: &[Table]) {
        self.prepare(tables);
        self.calc.again(&self.sheet, moment);
    }

    pub(super) fn moment(&self) -> (u64, f64) {
        self.calc.moment()
    }

    fn prepare(&mut self, tables: &[Table]) {
        self.sheet = Sheet::default();
        self.bands.clear();
        let mut left = 0;
        for t in tables {
            let end = Pos::new(left + t.cols - 1, t.rows - 1);
            self.bands.push(Rect::new(Pos::new(left, 0), end));
            left += t.cols;
        }
        self.calc.bands = self.bands.iter().map(|band| band.min.col).collect();
        self.calc.references.inputs.clear();
        for (i, table) in tables.iter().enumerate() {
            for (&p, cell) in table.sheet.cells() {
                // A resize preview can temporarily hide formatted empty cells.
                if p.col >= table.cols || p.row >= table.rows {
                    continue;
                }
                let mut cell = cell.clone();
                if cell.is_formula() {
                    self.calc
                        .references
                        .inputs
                        .insert(self.address(i, p), cell.input.clone());
                    cell.input = self.formula(tables, i, &cell.input).into();
                }
                self.sheet.put(self.address(i, p), cell);
            }
        }
    }

    /// Every cell with an error: its table, its place there, and what is wrong.
    pub(super) fn errors(&self) -> impl Iterator<Item = (usize, Pos, ErrorKind)> {
        let wrong = self
            .calc
            .values()
            .iter()
            .filter_map(|(at, c)| match c.value {
                Value::Err(e) => Some((at, e)),
                _ => None,
            });
        wrong.filter_map(|(at, e)| {
            let i = self.bands.iter().position(|band| band.contains(*at))?;
            Some((i, Pos::new(at.col - self.bands[i].min.col, at.row), e))
        })
    }

    pub(super) fn summary(
        &self,
        i: usize,
        table: &Table,
        range: Rect,
    ) -> crate::engine::sheet::Summary {
        let mut r = Rect::new(self.address(i, range.min), self.address(i, range.max));
        // A total under its own rows would count them twice.
        if table.is_footer(r.max.row) && r.rows() > 1 {
            r.max.row -= 1;
        }
        if table.filter.is_some() || table.hides(range) {
            let left = self.bands[i].min.col;
            let seen = |at: Pos| table.visible(Pos::new(at.col - left, at.row));
            self.calc.summary_where(r, seen)
        } else {
            self.calc.summary(r)
        }
    }

    fn address(&self, i: usize, p: Pos) -> Pos {
        Pos::new(self.bands[i].min.col + p.col, p.row)
    }

    pub(super) fn display(&self, i: usize, p: Pos) -> String {
        self.calc.display(&self.sheet, self.address(i, p))
    }

    pub(super) fn format(&self, i: usize, p: Pos) -> Format {
        let pos = self.address(i, p);
        self.calc
            .values()
            .get(&pos)
            .map_or_else(|| self.sheet.style(pos).format, |c| c.format)
    }

    pub(super) fn value(&self, i: usize, p: Pos) -> Value {
        self.calc.value(self.address(i, p))
    }

    pub(super) fn link(&self, i: usize, p: Pos) -> Option<&str> {
        self.calc.link(self.address(i, p))
    }

    fn formula(&self, tables: &[Table], owner: usize, input: &str) -> String {
        let mut out = String::new();
        let mut last = 0;
        for r in names::references(input) {
            out.push_str(&input[last..r.span.start]);
            match r.target(tables, owner) {
                Some((i, local)) => {
                    let rect = Rect::new(self.address(i, local.min), self.address(i, local.max));
                    out.push_str(&rect.to_string());
                }
                None => out.push_str(ErrorKind::Ref.text()),
            }
            last = r.span.end;
        }
        out.push_str(&input[last..]);
        // COLUMN would expose the scratch coordinates of later tables.
        if parse::tokenize(&out)
            .0
            .array_windows()
            .any(|[a, b]| matches!(&a.tok, Tok::Name(n) if n == "COLUMN") && b.tok == Tok::Open)
        {
            return "=#NAME?".into();
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A1: Pos = Pos::new(0, 0);
    const B2: Pos = Pos::new(1, 1);

    fn pair() -> [Table; 2] {
        ["Revenue", "Summary"].map(|name| Table::new(name, Sheet::default()))
    }

    #[test]
    fn qualified_and_local_cells_recalculate_together() {
        let mut tables = pair();
        let mut results = Results::default();
        let input = "=SUM(revenue::$B$2:B5)+B2";
        tables[0].sheet.enter(B2, "$5");
        tables[0].sheet.enter(Pos::new(1, 4), "$7");
        tables[1].sheet.enter(B2, "2");
        tables[1].sheet.enter(A1, input);
        results.run(&tables);
        assert_eq!(results.display(1, A1), "$14.00");
        tables[0].sheet.enter(B2, "$1");
        tables[0].cols = 7;
        results.run(&tables);
        assert_eq!(results.value(1, A1), Value::Num(10.0));
        assert_eq!(tables[1].sheet.input(A1), input);
    }

    #[test]
    fn a_cell_keeps_its_random_number_while_others_change() {
        let mut tables = pair();
        let mut results = Results::default();
        tables[1].sheet.enter(B2, "=RAND()");
        results.run(&tables);
        let before = results.value(1, B2);
        tables[0].sheet.enter(B2, "=RAND()");
        tables[0].cols = 7;
        results.again(&tables);
        assert_eq!(results.value(1, B2), before);
        assert_ne!(results.value(0, B2), before);
        results.run(&tables);
        assert_ne!(results.value(1, B2), before);
    }

    #[test]
    fn cross_table_cycles_are_reported() {
        let mut tables = pair();
        let mut results = Results::default();
        tables[0].sheet.enter(A1, "=Summary::A1");
        tables[1].sheet.enter(A1, "=Revenue::A1");
        results.run(&tables);
        assert_eq!(results.display(0, A1), "#CIRC!");
        assert_eq!(results.display(1, A1), "#CIRC!");
    }

    #[test]
    fn addresses_stay_inside_their_table() {
        let mut tables = pair();
        tables[1].cols = 5;
        tables[1].rows = 7;
        let mut results = Results::default();
        results.run(&tables);
        let formula = |i, input: &str| results.formula(&tables, i, input);
        assert_eq!(formula(1, "=COLUMN()"), "=#NAME?");
        assert_eq!(formula(0, "=Summary::E7"), "=I7");
        assert_eq!(formula(1, "=SUM(1:1)"), "=SUM(E1:I1)");
        assert_eq!(formula(1, "=Revenue::B:B"), "=B1:B6");
        assert_eq!(formula(1, r#"="Revenue::A1"&A1"#), r#"="Revenue::A1"&E1"#);
        for bad in ["=F1", "=A8", "=Revenue::D1:E1", "=Unknown::A1"] {
            assert_eq!(formula(1, bad), "=#REF!");
        }
    }
}
