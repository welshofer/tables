//! For this demo only, calculate both tables on a scratch sheet. Nothing in the
//! original cells, including formula text, depends on where the tables are drawn.

use super::{COLS, NAMES, ROWS};
use crate::app::now_serial;
use crate::engine::parse::{self, Tok};
use crate::engine::refs::Reference;
use crate::engine::value::ErrorKind;
use crate::engine::{Calc, Pos, Rect, Sheet, Value};

#[derive(Default)]
pub(super) struct Results {
    sheet: Sheet,
    calc: Calc,
}

impl Results {
    pub(super) fn run(&mut self, sheets: &[Sheet; 2]) {
        self.sheet = Sheet::default();
        for (table, sheet) in sheets.iter().enumerate() {
            for (&p, cell) in sheet.cells() {
                let Some(at) = address(table, p) else {
                    continue;
                };
                let mut cell = cell.clone();
                if cell.is_formula() {
                    cell.input = formula(table, &cell.input).into();
                }
                self.sheet.put(at, cell);
            }
        }
        self.calc.run(&self.sheet, now_serial());
    }

    pub(super) fn display(&self, table: usize, p: Pos) -> String {
        match address(table, p) {
            Some(at) => self.calc.display(&self.sheet, at),
            None => ErrorKind::Ref.text().into(),
        }
    }

    pub(super) fn value(&self, table: usize, p: Pos) -> Value {
        match address(table, p) {
            Some(at) => self.calc.value(at),
            None => Value::Err(ErrorKind::Ref),
        }
    }
}

fn address(table: usize, p: Pos) -> Option<Pos> {
    (table < NAMES.len() && p.col < COLS && p.row < ROWS)
        .then(|| Pos::new(table as u32 * COLS + p.col, p.row))
}

fn range(table: usize, reference: Reference) -> Option<Rect> {
    let mut r = reference.rect();
    // Whole rows and columns stop at the edge of their own table.
    if reference.start.col.is_none() {
        r.max.col = COLS - 1;
    }
    if reference.start.row.is_none() {
        r.max.row = ROWS - 1;
    }
    Some(Rect::new(address(table, r.min)?, address(table, r.max)?))
}

fn formula(table: usize, input: &str) -> String {
    // Mask the separator for the lexer, keeping byte offsets into the original
    // formula. Only rewrite reference tokens, so even quoted "::" survives.
    let (tokens, _) = parse::tokenize(&input.replace("::", "  "));
    let mut out = String::new();
    let mut last = 0;
    // The leading '=' gives even the first reference a preceding token.
    for [prev, token] in tokens.array_windows() {
        // COLUMN would expose the scratch coordinates of the second table.
        if matches!(&prev.tok, Tok::Name(n) if n == "COLUMN") && token.tok == Tok::Open {
            return "=#NAME?".into();
        }
        let Tok::Ref(r) = token.tok else { continue };
        let (source, start) = match &prev.tok {
            Tok::Name(name) if input[prev.span.end..token.span.start].trim() == "::" => (
                NAMES.iter().position(|n| n.eq_ignore_ascii_case(name)),
                prev.span.start,
            ),
            _ => (Some(table), token.span.start),
        };
        out.push_str(&input[last..start]);
        match source.and_then(|t| range(t, r)) {
            Some(r) => out.push_str(&r.to_string()),
            None => out.push_str(ErrorKind::Ref.text()),
        }
        last = token.span.end;
    }
    out.push_str(&input[last..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const A1: Pos = Pos::new(0, 0);
    const B2: Pos = Pos::new(1, 1);

    #[test]
    fn qualified_and_local_cells_recalculate_together() {
        let mut sheets = [Sheet::default(), Sheet::default()];
        let mut results = Results::default();
        let input = "=SUM(revenue::$B$2:B5)+B2";
        sheets[0].enter(B2, "$5");
        sheets[0].enter(Pos::new(1, 4), "$7");
        sheets[1].enter(B2, "2");
        sheets[1].enter(A1, input);
        results.run(&sheets);
        assert_eq!(results.display(1, A1), "$14.00");
        sheets[0].enter(B2, "$1");
        results.run(&sheets);
        assert_eq!(results.value(1, A1), Value::Num(10.0));
        assert_eq!(sheets[1].input(A1), input);
    }

    #[test]
    fn cross_table_cycles_are_reported() {
        let mut sheets = [Sheet::default(), Sheet::default()];
        sheets[0].enter(A1, "=Summary::A1");
        sheets[1].enter(A1, "=Revenue::A1");
        let mut results = Results::default();
        results.run(&sheets);
        assert_eq!(results.display(0, A1), "#CIRC!");
        assert_eq!(results.display(1, A1), "#CIRC!");
    }

    #[test]
    fn addresses_stay_inside_their_table() {
        assert_eq!(formula(1, "=COLUMN()"), "=#NAME?");
        assert_eq!(formula(0, "=Summary::D6"), "=H6");
        assert_eq!(formula(1, "=SUM(1:1)"), "=SUM(E1:H1)");
        assert_eq!(formula(1, "=Revenue::B:B"), "=B1:B6");
        assert_eq!(formula(1, r#"="Revenue::A1"&A1"#), r#"="Revenue::A1"&E1"#);
        for bad in ["=E1", "=A7", "=Summary::D1:E1", "=Unknown::A1"] {
            assert_eq!(formula(0, bad), "=#REF!");
        }
    }
}
