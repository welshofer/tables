//! Table names are a canvas convention. The engine still parses each A1 reference.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ops::Range;

use super::{Project, Table};
use crate::engine::parse::{self, Expr, Tok};
use crate::engine::refs::{Axis, Corner, MAX_COLS, MAX_ROWS, Rect, Reference, Splice};
use crate::engine::value::ErrorKind;
use crate::engine::{Cell, Sheet};

impl Project {
    pub(super) fn table_name_error(&self, i: usize, name: &str) -> Option<&'static str> {
        if name.trim().is_empty() {
            return Some("Enter a name.");
        }
        self.tables
            .iter()
            .enumerate()
            .any(|(j, t)| j != i && same(&t.name, name.trim()))
            .then_some("That name is already in use. Choose another name.")
    }

    pub(super) fn rename_table(&mut self, i: usize, new: &str) {
        if self.tables[i].name == new {
            return;
        }
        let old = std::mem::replace(&mut self.tables[i].name, new.to_owned());
        let names = [(old, new.to_owned())];
        for table in &mut self.tables {
            rename_in(&mut table.sheet, &names);
        }
        self.recalculate();
    }
}

pub(super) struct ReferenceSpan {
    pub(super) name: Option<String>,
    pub(super) span: Range<usize>,
    cell_start: usize,
    pub(super) reference: Reference,
    /// Only the first cell of it is written.
    begun: bool,
}

impl ReferenceSpan {
    /// How it is written when it is about these cells.
    fn written(&self, cells: Reference) -> Reference {
        Reference {
            end: cells.end.filter(|_| !self.begun),
            ..cells
        }
    }

    pub(super) fn source(&self, tables: &[Table], owner: usize) -> Option<usize> {
        match &self.name {
            Some(name) => tables.iter().position(|t| same(&t.name, name)),
            None => Some(owner),
        }
    }

    /// Evaluation and formula highlights resolve to the same local cells.
    pub(super) fn target(&self, tables: &[Table], owner: usize) -> Option<(usize, Rect)> {
        let i = self.source(tables, owner)?;
        let table = &tables[i];
        let mut r = self.reference.rect();
        // Whole rows and columns stop at their own table's edge.
        if self.reference.start.col.is_none() {
            r.max.col = table.cols - 1;
        }
        if self.reference.start.row.is_none() {
            r.max.row = table.rows - 1;
        }
        (r.max.col < table.cols && r.max.row < table.rows).then_some((i, r))
    }
}

pub(super) fn same(a: &str, b: &str) -> bool {
    if a.is_ascii() && b.is_ascii() {
        a.eq_ignore_ascii_case(b)
    } else {
        a.to_uppercase() == b.to_uppercase()
    }
}

fn spelling(name: &str) -> String {
    if name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.'))
    {
        name.into()
    } else {
        format!("'{}'", name.replace('\'', "''"))
    }
}

pub(super) fn qualifier(name: &str) -> String {
    format!("{}::", spelling(name))
}

/// Whether a formula that ends here is inside text or a quoted name.
pub(super) fn quoted(input: &str) -> bool {
    let mut open = None;
    for c in input.chars().filter(|c| matches!(c, '\'' | '"')) {
        match open {
            None => open = Some(c),
            // A doubled quote closes and opens again.
            Some(quote) if quote == c => open = None,
            Some(_) => {}
        }
    }
    open.is_some()
}

/// Give the lexer a plain identifier for each quoted name without changing
/// byte offsets. Doubled quotes close and immediately reopen the same run.
pub(super) fn masked(input: &str) -> String {
    let mut text = input.replace("::", "  ");
    let mut chars = input.char_indices();
    while let Some((start, quote)) = chars.find(|(_, c)| matches!(*c, '\'' | '"')) {
        let Some((end, _)) = chars.find(|(_, c)| *c == quote) else {
            break;
        };
        if quote == '\'' {
            text.replace_range(start..=end, &"_".repeat(end - start + 1));
        }
    }
    text
}

/// Spans include any table qualifier and are relative to the full input, including '='.
pub(super) fn references(input: &str) -> Vec<ReferenceSpan> {
    let mut out = Vec::new();
    if !input.starts_with('=') {
        return out;
    }
    let (tokens, _) = parse::tokenize(&masked(input));
    for [prev, token] in tokens.array_windows() {
        let Tok::Ref(reference) = token.tok else {
            continue;
        };
        // A name such as A1 is itself a reference token in the masked formula.
        if input[token.span.end..].trim_start().starts_with("::") {
            continue;
        }
        let mut span = token.span.clone();
        let mut name = None;
        if matches!(prev.tok, Tok::Name(_) | Tok::Ref(_))
            && input[prev.span.end..span.start].trim() == "::"
        {
            let raw = &input[prev.span.clone()];
            name = Some(
                if let Some(inner) = raw.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
                    inner.replace("''", "'")
                } else {
                    raw.into()
                },
            );
            span.start = prev.span.start;
        }
        out.push(ReferenceSpan {
            name,
            span,
            cell_start: token.span.start,
            reference,
            begun: false,
        });
    }
    out
}

/// The same, but where a formula only names the first cell of a range, it is about all of it, as
/// SUMIF(A2:A9,1,B2) adds up B2:B9.
pub(super) fn ranges(input: &str) -> Vec<ReferenceSpan> {
    let mut refs = references(input);
    let has = |name: &&str| {
        let mut parts = input.as_bytes().windows(name.len());
        parts.any(|part| part.eq_ignore_ascii_case(name.as_bytes()))
    };
    if refs.len() < 2 || !["SUMIF", "AVERAGEIF"].iter().any(has) {
        return refs;
    }
    let Ok(expr) = parse::parse(&marked(input, &refs)) else {
        return refs;
    };
    let mut begun = vec![];
    calls(&expr, &mut |name, args| {
        if let ("SUMIF" | "AVERAGEIF", [Expr::Ref(range), _, Expr::Ref(first)]) = (name, args) {
            begun.push([range, first].map(|r| r.rect().min.row as usize));
        }
    });
    for [range, first] in begun {
        let size = refs[range].reference.rect();
        let r = &mut refs[first];
        if r.reference.end.is_none() && !size.is_single() {
            let along = |a: Option<Axis>, count: u32, max: u32| {
                a.map(|a| Axis {
                    at: (a.at + count - 1).min(max - 1),
                    ..a
                })
            };
            let start = r.reference.start;
            r.reference.end = Some(Corner {
                col: along(start.col, size.cols(), MAX_COLS),
                row: along(start.row, size.rows(), MAX_ROWS),
            });
            r.begun = true;
        }
    }
    refs
}

/// Each function in a formula with what it is given.
fn calls(expr: &Expr, found: &mut impl FnMut(&str, &[Expr])) {
    match expr {
        Expr::Neg(a) | Expr::Plus(a) | Expr::Percent(a) => calls(a, found),
        Expr::Binary(_, a, b) => {
            calls(a, found);
            calls(b, found);
        }
        Expr::Call(name, args) => {
            found(name, args);
            args.iter().for_each(|arg| calls(arg, found));
        }
        Expr::Apply(a, args) => {
            calls(a, found);
            args.iter().for_each(|arg| calls(arg, found));
        }
        _ => {}
    }
}

pub(super) fn local_expression(input: &str, table: &str) -> Option<Expr> {
    let mut local = input.to_owned();
    for r in references(input).into_iter().rev() {
        if let Some(name) = r.name {
            if !same(&name, table) {
                return None;
            }

            local.replace_range(r.span.start..r.cell_start, "");
        }
    }
    parse::parse(local.strip_prefix('=')?).ok()
}

pub(super) fn reordered(
    input: &str,
    table: &str,
    local: bool,
    width: u32,
    area: Rect,
    rows: &BTreeMap<u32, u32>,
) -> Option<String> {
    let refs = ranges(input);
    let ordered = vec![true; refs.len()];
    let follow = |r: Reference| r.reordered(area, rows);
    follow_rows(
        input,
        refs,
        &ordered,
        (table, local, width),
        (area, rows),
        follow,
    )
}

/// The same for rows that go to their groups. Ranges take in the `free` ones that come between
/// their rows, and a formula may add up several ranges, also of other tables.
pub(super) fn regrouped(
    input: &str,
    table: &str,
    local: bool,
    width: u32,
    area: Rect,
    (rows, free): (&BTreeMap<u32, u32>, &BTreeSet<u32>),
) -> Option<String> {
    let refs = ranges(input);
    let ordered = ordered(input, &refs);
    let follow = |r: Reference| r.regrouped(area, rows, free);
    follow_rows(
        input,
        refs,
        &ordered,
        (table, local, width),
        (area, rows),
        follow,
    )
}

/// Whether it matters which cell of a reference is beside which, unlike in SUM(B2:B9).
fn ordered(input: &str, refs: &[ReferenceSpan]) -> Vec<bool> {
    const ANY_ORDER: [&str; 12] = [
        "SUM",
        "AVERAGE",
        "MIN",
        "MAX",
        "COUNT",
        "COUNTA",
        "COUNTBLANK",
        "PRODUCT",
        "MEDIAN",
        "STDEV",
        "VAR",
        "SUBTOTAL",
    ];
    let mut ordered = vec![true; refs.len()];
    if let Ok(expr) = parse::parse(&marked(input, refs)) {
        calls(&expr, &mut |name, args| {
            for arg in args.iter().filter(|_| ANY_ORDER.contains(&name)) {
                if let Expr::Ref(r) = arg {
                    ordered[r.rect().min.row as usize] = false;
                }
            }
        });
    }
    ordered
}

/// The formula with a cell of its own for each reference, so that the parser can tell them apart.
fn marked(input: &str, refs: &[ReferenceSpan]) -> String {
    let mut marked = input.to_owned();
    for (i, r) in refs.iter().enumerate().rev() {
        marked.replace_range(r.span.clone(), &format!("A{}", i + 1));
    }
    marked.strip_prefix('=').unwrap_or(&marked).to_owned()
}

fn follow_rows(
    input: &str,
    refs: Vec<ReferenceSpan>,
    ordered: &[bool],
    (table, local, width): (&str, bool, u32),
    (area, rows): (Rect, &BTreeMap<u32, u32>),
    follow: impl Fn(Reference) -> Option<Reference>,
) -> Option<String> {
    let (mut inside, mut outside) = (false, false);
    let mut out = input.to_owned();
    for (r, &ordered) in refs.into_iter().zip(ordered).rev() {
        if r.name.as_ref().map_or(local, |name| same(name, table)) {
            let mut bounded = r.reference;
            if bounded.start.col.is_none() {
                bounded.start.col = Some(Axis { at: 0, abs: false });
            }
            if let Some(end) = &mut bounded.end
                && end.col.is_none()
            {
                end.col = Some(Axis {
                    at: width - 1,
                    abs: false,
                });
            }
            let span = bounded.rect();
            if ordered && span.rows() > 1 {
                if rows
                    .range(span.min.row..=span.max.row)
                    .any(|(from, to)| from != to)
                {
                    inside |= span.min.col >= area.min.col && span.max.col <= area.max.col;
                    outside |= span.max.col < area.min.col || span.min.col > area.max.col;
                } else {
                    outside = true;
                }
            }
            let mut next = follow(bounded)?;
            next.start.col = r.reference.start.col;
            if let (Some(end), Some(old)) = (&mut next.end, r.reference.end) {
                end.col = old.col;
            }
            if next != r.reference {
                let next = r.written(next).to_string();
                out.replace_range(r.cell_start..r.span.end, &next);
            }
        } else if ordered && r.reference.rect().rows() > 1 {
            outside = true;
        }
    }
    (!(inside && outside)).then_some(out)
}

// Preserve the spelling, quotes and spacing of a qualifier when its address
// moves. A deleted address takes its qualifier with it, leaving just #REF!.
pub(super) fn rewrite(input: &str, change: impl Fn(&ReferenceSpan) -> Option<Reference>) -> String {
    let mut out = input.to_owned();
    for r in references(input).into_iter().rev() {
        match change(&r) {
            Some(next) if next != r.reference => {
                out.replace_range(r.cell_start..r.span.end, &next.to_string());
            }

            None => out.replace_range(r.span, ErrorKind::Ref.text()),
            _ => {}
        }
    }
    out
}

/// Follows cells that change places. A cell that only begins a range goes where that begins then.
pub(super) fn followed(input: &str, change: impl Fn(&ReferenceSpan) -> Reference) -> String {
    let mut out = input.to_owned();
    for r in ranges(input).into_iter().rev() {
        let next = r.written(change(&r));
        if next != r.written(r.reference) {
            out.replace_range(r.cell_start..r.span.end, &next.to_string());
        }
    }
    out
}

/// Keep each reference identifiable while the parser decides whether its value is read.
pub(super) fn value_references(input: &str) -> Vec<ReferenceSpan> {
    let refs = references(input);
    let Ok(expr) = parse::parse(&marked(input, &refs)) else {
        return refs;
    };
    let mut read = HashSet::new();
    expr.each_ref(&mut |r| {
        read.insert(r.rect().min.row as usize);
    });
    refs.into_iter()
        .enumerate()
        .filter_map(|(i, r)| read.contains(&i).then_some(r))
        .collect()
}

/// Capitalizes functions and cells, and closes parentheses left open. Table names stay as typed.
pub(super) fn tidy(input: &str) -> String {
    if !input.starts_with('=') || !input.contains("::") {
        return crate::edit::tidy(input);
    }
    let (tokens, true) = parse::tokenize(&masked(input)) else {
        return input.into();
    };
    let mut out = String::new();
    let (mut last, mut open) = (0, 0usize);
    for (i, token) in tokens.iter().enumerate() {
        out += &input[last..token.span.start];
        last = token.span.end;
        match input[last..].trim_start().starts_with("::") {
            true => out += &input[token.span.clone()],
            false => out += &parse::finished(input, &tokens, i),
        }
        match token.tok {
            Tok::Open => open += 1,
            Tok::Close => open = open.saturating_sub(1),
            _ => {}
        }
    }
    out + &input[last..] + &")".repeat(open)
}

pub(super) fn shifted(input: &str, dc: i64, dr: i64) -> String {
    rewrite(input, |r| r.reference.shifted(dc, dr))
}

/// Ranges in the formula's own `table` that begin above row `below` and end above the `count` new
/// rows from `first` on, or among them, go on to the last of these.
pub(super) fn stretched(input: &str, table: &str, below: u32, first: u32, count: u32) -> String {
    with_rows(input, table, |high, low, _| {
        if *high < below && (first..first + count).contains(&(*low + 1)) {
            *low = first + count - 1;
        }
    })
}

/// Ranges in the formula's own `table` that cover all rows down to `last` take in the `count` new
/// ones that came in from `first` on, above all others.
pub(super) fn stretched_up(input: &str, table: &str, first: u32, count: u32, last: u32) -> String {
    with_rows(input, table, |high, low, one_column| {
        // With a single row, one that goes across is about that row.
        if *high == first + count && *low == last && (one_column || high != low) {
            *high = first;
        }
    })
}

/// Lets `change` move the upper and the lower row of each range in the formula's own `table`, and
/// tells it whether the range has a single column.
fn with_rows(input: &str, table: &str, change: impl Fn(&mut u32, &mut u32, bool)) -> String {
    rewrite(input, |r| {
        let mut to = r.reference;
        let own = r.name.as_ref().is_none_or(|name| same(name, table));
        let columns = [Some(to.start), to.end].map(|end| end.and_then(|end| end.col.map(|c| c.at)));
        let end = to.end.as_mut().filter(|_| own);
        let end = end.and_then(|end| end.row.as_mut());
        if let (Some(start), Some(end)) = (&mut to.start.row, end) {
            // B9:B2 ends with row 9 as well.
            let (high, low) = match start.at > end.at {
                true => (end, start),
                false => (start, end),
            };
            change(&mut high.at, &mut low.at, columns[0] == columns[1]);
        }
        Some(to)
    })
}

pub(super) fn spliced(input: &str, target: &str, local: bool, edits: &[Splice]) -> String {
    rewrite(input, |r| {
        if r.name.as_deref().map_or(local, |name| same(name, target)) {
            r.reference.spliced_by(edits)
        } else {
            Some(r.reference)
        }
    })
}

/// Renames several tables at once, so one's new name can be another's old one.
pub(super) fn renamed(input: &str, names: &[(String, String)]) -> String {
    let mut out = input.to_owned();
    if !input.contains("::") {
        return out;
    }
    for r in references(input).into_iter().rev() {
        if let Some(name) = &r.name
            && let Some((_, new)) = names.iter().find(|(old, _)| same(old, name))
            && let Some((raw, _)) = input[r.span.clone()].rsplit_once("::")
        {
            let start = r.span.start;
            out.replace_range(start..start + raw.trim_end().len(), &spelling(new));
        }
    }
    out
}

/// Makes every formula in a sheet follow the new names.
pub(super) fn rename_in(sheet: &mut Sheet, names: &[(String, String)]) {
    rewrite_in(sheet, |input| renamed(input, names));
}

pub(super) fn rewrite_in(sheet: &mut Sheet, change: impl Fn(&str) -> String) {
    let formulas = sheet.cells().iter().filter(|(_, cell)| cell.is_formula());
    let edits: Vec<_> = formulas
        .filter_map(|(&p, cell)| {
            let input = change(&cell.input);
            (input != *cell.input).then(|| (p, input.into(), cell.clone()))
        })
        .collect();
    for (p, input, cell) in edits {
        sheet.put(p, Cell { input, ..cell });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Pos;

    #[test]
    fn cell_like_names_do_not_become_extra_references() {
        let input = "=SUM(A1::B2:B5, Table1::$C:$D, 3:4, $A1, A1)";
        let refs = references(input);
        let spans: Vec<_> = refs.iter().map(|r| &input[r.span.clone()]).collect();
        assert_eq!(spans, ["A1::B2:B5", "Table1::$C:$D", "3:4", "$A1", "A1"]);
        assert_eq!(refs[0].name.as_deref(), Some("A1"));
        assert_eq!(refs[1].reference.to_string(), "$C:$D");
        assert!(refs[4].name.is_none());
    }

    #[test]
    fn rename_changes_only_matching_names_and_keeps_spacing_and_cell_spelling() {
        let input =
            r#"="say ""Revenue::A1""" & SUM( Revenue :: $b2:b$5, reVenue::B:B, Revenue2::B1 )"#;
        let expected = r#"="say ""Revenue::A1""" & SUM( 'Bob''s sales' :: $b2:b$5, 'Bob''s sales'::B:B, Revenue2::B1 )"#;
        let to = |old: &str, new: &str| (old.to_owned(), new.to_owned());
        assert_eq!(renamed(input, &[to("revenue", "Bob's sales")]), expected);
        let plain = "Revenue::A1";
        assert_eq!(renamed(plain, &[to("Revenue", "Other")]), plain);
        let swap = [to("A", "B b"), to("B b", "A")];
        assert_eq!(renamed("=a::A1+'b B'::A1", &swap), "='B b'::A1+A::A1");
    }

    #[test]
    fn a_formula_that_names_tables_is_tidied_like_any_other() {
        let typed = "=sum(Revenue::b2:b3, if('Bob''s (old) sales' :: a1>1,\"sum(\",2";
        let expected = "=SUM(Revenue::B2:B3, IF('Bob''s (old) sales' :: A1>1,\"sum(\",2))";
        assert_eq!(tidy(typed), expected);
        assert_eq!(tidy(expected), expected);
        assert_eq!(tidy("=sum(a1"), "=SUM(A1)");
        // Quotes left open can't be read, and text isn't a formula.
        for kept in ["=sum(Revenue::a1,\"x", "Revenue::a1 (new"] {
            assert_eq!(tidy(kept), kept);
        }
    }

    #[test]
    fn quoted_names_round_trip_even_with_quotes_and_separators_inside() {
        let name = r#"Été :: Bob's "costs" 💶"#;
        let input = format!("={}A1+A1", qualifier(name));
        let refs = references(&input);
        assert_eq!(refs[0].name.as_deref(), Some(name));
        assert_eq!(&input[refs[1].span.clone()], "A1");
        let to = [(name.to_lowercase(), "A1".to_owned())];
        assert_eq!(renamed(&input, &to), "=A1::A1+A1");
        assert_eq!(qualifier("Table1"), "Table1::");
    }

    #[test]
    fn copying_moves_only_relative_coordinates_and_preserves_qualifiers() {
        let input = r#"=A1::A$1+'Bob''s :: Q2' :: $A2+SUM(B2:C4, $C:$D, 1:2)&"A1::C3""#;
        let expected = r#"=A1::C$1+'Bob''s :: Q2' :: $A3+SUM(D3:E5, $C:$D, 2:3)&"A1::C3""#;
        assert_eq!(shifted(input, 2, 1), expected);
        assert_eq!(shifted("='Net sales'::A1+$B$2", -1, 0), "=#REF!+$B$2");
    }

    #[test]
    fn a_cell_that_only_begins_a_range_stays_its_first_wherever_the_rows_go() {
        let rows = BTreeMap::from([(1, 3), (2, 1), (3, 2)]);
        let sorted = |input: &str, local, width: u32| {
            let area = Rect::new(Pos::new(0, 1), Pos::new(width - 1, 3));
            reordered(input, "Plan", local, 4, area, &rows)
        };
        for (input, local, after) in [
            ("=SUMIF(A2:A4,1,B2)+B2", true, "=SUMIF(A2:A4,1,B2)+B4"),
            (
                "=SUM(1,sumif(A2:A4,C2,$B$2))",
                true,
                "=SUM(1,sumif(A2:A4,C4,$B$2))",
            ),
            (
                "=AVERAGEIF(Plan::A2:A4,1,Plan::B2)",
                false,
                "=AVERAGEIF(Plan::A2:A4,1,Plan::B2)",
            ),
            (
                "=SUMIF(Plan::A:A,1,Plan::B1)",
                false,
                "=SUMIF(Plan::A:A,1,Plan::B1)",
            ),
            // This one is about a single cell.
            ("=SUMIF(A2,1,B2)", true, "=SUMIF(A4,1,B4)"),
        ] {
            assert_eq!(sorted(input, local, 4).as_deref(), Some(after));
        }
        // What belongs together would come apart.
        assert_eq!(sorted("=SUMIF(A2:A4,1,B2)", true, 1), None);
        // It moves on with a range that does.
        let down = |r: &ReferenceSpan| r.reference.shifted(0, 2).unwrap();
        let moved = followed("=SUMIF(A2:A4,1,Costs::B2)", down);
        assert_eq!(moved, "=SUMIF(A4:A6,1,Costs::B4)");
    }

    #[test]
    fn deleting_rows_follows_only_references_into_the_edited_table() {
        let edit = Splice {
            cols: false,
            at: 1,
            count: -1,
        };
        let input = "=$A$3+'Net sales'::A2+SUM('Net sales'::B2:B5)+A1::C3";
        assert_eq!(
            spliced(input, "NET SALES", false, &[edit]),
            "=$A$3+#REF!+SUM('Net sales'::B2:B4)+A1::C3"
        );
        assert_eq!(
            spliced(input, "A1", true, &[edit]),
            "=$A$2+'Net sales'::A2+SUM('Net sales'::B2:B5)+A1::C2"
        );
    }
}
