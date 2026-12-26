//! Translate only expressions the canvas can recalculate. Other formulas
//! are imported as their effective Google Sheets values.

use super::{MAX_TABLE_COLS, MAX_TABLE_ROWS, Tab, names};
use crate::engine::{
    Format,
    functions::FUNCTIONS,
    parse::{self, Expr},
    refs::Reference,
};

// A whole column needs its horizontal extent only, and vice versa.
pub(super) fn extent(r: &Reference) -> (u32, u32) {
    let max = r.rect().max;
    (
        r.start.col.map_or(0, |_| max.col + 1),
        r.start.row.map_or(0, |_| max.row + 1),
    )
}

fn supported(expr: &Expr, range_argument: bool) -> bool {
    match expr {
        Expr::Err(_) => false, // Includes unresolved named ranges.
        Expr::Num(n) => n.is_finite(),
        Expr::Ref(r) => {
            let (cols, rows) = extent(r);
            (range_argument || r.end.is_none()) && cols <= MAX_TABLE_COLS && rows <= MAX_TABLE_ROWS
        }
        Expr::Neg(a) | Expr::Plus(a) | Expr::Percent(a) => supported(a, false),
        Expr::Binary(_, a, b) => supported(a, false) && supported(b, false),
        Expr::Call(name, args) => {
            let Some(f) = FUNCTIONS.iter().find(|f| f.name == name) else {
                return false;
            };
            // The local engine would silently ignore an argument that only Sheets takes.
            let most = f.args.split_terminator(',').count();
            if args.len() > most && !f.args.contains('…') {
                return false;
            }
            match name.as_str() {
                "COLUMN" => return false, // Disabled by the canvas evaluator.
                // Sheets has no SPARK, and its CONCAT joins exactly two values.
                "SPARK" => return false,
                "CONCAT" if args.len() != 2 => return false,
                // Here it skips empty cells even when told not to.
                "TEXTJOIN" if !matches!(args.get(1), Some(Expr::Bool(true))) => return false,
                "IFERROR" | "IFNA" if args.len() < 2 => return false,
                // A trimmed table has fewer trailing blanks than the Google grid.
                "ROWS" | "COLUMNS" | "COUNTBLANK"
                    if matches!(args.first(), Some(Expr::Ref(r))
                    if r.start.row.is_none() || r.start.col.is_none()) =>
                {
                    return false;
                }
                _ => (),
            }
            args.iter().all(|arg| supported(arg, true))
        }
        Expr::Str(_) | Expr::Bool(_) | Expr::Missing => true,
    }
}

pub(super) fn translate(input: &str, names: &[(String, String)]) -> Option<String> {
    let body = input.strip_prefix('=')?;
    if !body.contains('!') {
        return supported(&parse::parse(body).ok()?, false).then(|| input.to_owned());
    }
    let mut local = String::from("=");
    let mut plain = String::new();
    let mut quote = None;
    let mut start = 0;
    let mut last = 0;
    let mut qualifiers = 0;
    // Single quotes enclose tab names, double quotes enclose text. A doubled
    // quote closes and reopens the same region without exposing its contents.
    for (i, c) in body.char_indices() {
        match (quote, c) {
            (Some(q), _) if q == c => quote = None,
            (Some(_), _) => (),
            (_, '\'' | '"') => quote = Some(c),
            (_, '!') => {
                let raw = &body[start..i];
                let title = raw
                    .strip_prefix('\'')
                    .and_then(|s| s.strip_suffix('\''))
                    .map_or_else(|| raw.to_owned(), |s| s.replace("''", "'"));
                let (_, name) = names
                    .iter()
                    .find(|(old, _)| old == &title)
                    .or_else(|| names.iter().find(|(old, _)| names::same(old, &title)))?;
                plain.push_str(&body[last..start]);
                local.push_str(&body[last..start]);
                local.push_str(&names::qualifier(name));
                qualifiers += 1;
                last = i + 1;
                start = last;
            }
            _ if c.is_alphanumeric() || matches!(c, '_' | '.') => (),
            _ => start = i + c.len_utf8(),
        }
    }
    plain.push_str(&body[last..]);
    local.push_str(&body[last..]);
    // Stripping qualifiers must not turn a bad reference into a valid
    // expression (e.g. a named function or a number following '!').
    if qualifiers > 0
        && names::references(&local)
            .iter()
            .filter(|r| r.name.is_some())
            .count()
            != qualifiers
    {
        return None;
    }
    supported(&parse::parse(&plain).ok()?, false).then_some(local)
}

/// The grid API omits trailing blanks. Keep any that local or cross-table
/// formulas address so an empty Google cell doesn't turn into #REF!.
pub(super) fn include_references(tabs: &mut [Tab]) {
    let mut sizes: Vec<_> = tabs.iter().map(|t| (t.cols, t.rows)).collect();
    for (owner, tab) in tabs.iter().enumerate() {
        for (_, _, input, style) in &tab.cells {
            if style.format == Format::Text {
                continue;
            }
            for r in names::references(input) {
                let target = match r.name {
                    None => owner,
                    Some(name) => {
                        let Some(i) = tabs.iter().position(|t| names::same(&t.name, &name)) else {
                            continue;
                        };
                        i
                    }
                };
                let (cols, rows) = extent(&r.reference);
                if cols <= MAX_TABLE_COLS && rows <= MAX_TABLE_ROWS {
                    sizes[target].0 = sizes[target].0.max(cols);
                    sizes[target].1 = sizes[target].1.max(rows);
                }
            }
        }
    }
    for (tab, size) in tabs.iter_mut().zip(sizes) {
        (tab.cols, tab.rows) = size;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Style;

    #[test]
    fn maps_only_real_references_and_preserves_dollars_and_quoted_text() {
        let names = [
            ("Bob's Q1!".into(), "Bob's sales".into()),
            ("Sheet1".into(), "Q1".into()),
        ];
        let input = r#"=IF(sheet1!$B1>0,SUM('Bob''s Q1!'!B$1:$C2,A1),"say ""Sheet1!A1""!")"#;
        let expected = r#"=IF(Q1::$B1>0,SUM('Bob''s sales'::B$1:$C2,A1),"say ""Sheet1!A1""!")"#;
        assert_eq!(translate(input, &names).as_deref(), Some(expected));
    }

    #[test]
    fn unsupported_expressions_fall_back_instead_of_breaking_the_canvas() {
        let names = [("Data".into(), "Data".into())];
        for input in [
            "=Missing!A1",
            "=Data!12",
            "=SUM(A2:A)",
            "=IF(TRUE,COLUMN(),2)",
            "=1+ARRAYFORMULA(A1:B2)",
            "=SUM(A1,tax_rate)",
            "=A1:B3+1",
            "=ROWS(A:A)",
            "=PMT(0.2,10,1000,0,1)",
            "=ROUND(1.25,1,1)",
            r#"=SUBSTITUTE("x-x","x","y",1)"#,
            "=TODAY(1)",
            r#"=CONCAT("a","b","c")"#,
            "=SPARK(A1:A3)",
            r#"=TEXTJOIN("-",FALSE,A1:A3)"#,
            "=A1+",
            "=#REF!",
            &format!("=A{}", MAX_TABLE_ROWS + 1),
        ] {
            assert_eq!(translate(input, &names), None, "{input}");
        }
        for input in [
            "=PMT(0.2,10,1000,0)",
            "=NETWORKDAYS(A1,A2,B1:B3)",
            r#"=SUBSTITUTE("x-x","x","y")"#,
            "=TODAY()+PI()",
            "=SUM(1,2,3,4,5)",
            r#"=TEXTJOIN("-",TRUE,A1:A3)"#,
            r#"=SWITCH(A1,1,"a",2,"b","c")"#,
        ] {
            assert_eq!(translate(input, &names).as_deref(), Some(input));
        }
    }

    #[test]
    fn referenced_blanks_expand_only_their_target_axes() {
        let mut tabs = ["Data", "Summary"].map(|name| Tab {
            name: name.into(),
            id: uuid::Uuid::new_v4(),
            sheet_id: None,
            cols: 1,
            rows: 1,
            freeze_row: false,
            freeze_col: false,
            widths: vec![],
            cells: vec![],
        });
        let input = translate(
            "=SUM(Data!C:C,Data!A4,5:7,D1)",
            &[("Data".into(), "Data".into())],
        )
        .unwrap();
        tabs[1].cells.push((0, 0, input, Style::default()));
        include_references(&mut tabs);
        assert_eq!(tabs.map(|t| (t.cols, t.rows)), [(3, 4), (4, 7)]);
    }
}
