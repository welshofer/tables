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

/// What an expression gives.
#[derive(Clone, Copy)]
enum Gives<'e> {
    One,
    Cells(&'e Reference),
}

/// The names that LET gives, as far as they count here.
type Names<'e> = Vec<(&'e str, Gives<'e>)>;

fn supported(expr: &Expr) -> bool {
    one(expr, &mut vec![]).is_some()
}

/// Nothing if the canvas can't work it out, or if it gives several cells where one value goes.
fn one<'e>(expr: &'e Expr, names: &mut Names<'e>) -> Option<()> {
    match gives(expr, names)? {
        Gives::Cells(r) if !r.rect().is_single() => None,
        _ => Some(()),
    }
}

/// Nothing if the canvas can't work it out.
fn gives<'e>(expr: &'e Expr, names: &mut Names<'e>) -> Option<Gives<'e>> {
    match expr {
        Expr::Err(_) => return None,
        Expr::Num(n) if !n.is_finite() => return None,
        Expr::Num(_) | Expr::Str(_) | Expr::Bool(_) | Expr::Missing => (),
        Expr::Ref(r) => {
            let (cols, rows) = extent(r);
            let fits = cols <= MAX_TABLE_COLS && rows <= MAX_TABLE_ROWS;
            return fits.then_some(Gives::Cells(r));
        }
        // Others are ranges that only Google knows.
        Expr::Name(name) => return Some(names.iter().rev().find(|(own, _)| own == name)?.1),
        Expr::Neg(a) | Expr::Plus(a) | Expr::Percent(a) => one(a, names)?,
        Expr::Binary(_, a, b) => {
            one(a, names)?;
            one(b, names)?;
        }
        Expr::Call(name, args) if name == "LET" => {
            let (result, pairs) = args.split_last()?;
            let known = names.len();
            for pair in pairs.chunks(2) {
                let [Expr::Name(name), value] = pair else {
                    return None;
                };
                // A name doesn't count yet in what it stands for.
                let given = gives(value, names)?;
                names.push((name, given));
            }
            let given = gives(result, names);
            names.truncate(known);
            return given;
        }
        Expr::Call(name, args) => {
            let f = FUNCTIONS.iter().find(|f| f.name == name)?;
            // The local engine would silently ignore an argument that only Sheets takes.
            let most = f.args.split_terminator(',').count();
            if args.len() > most && !f.args.contains('…') {
                return None;
            }
            let given: Option<Vec<_>> = args.iter().map(|arg| gives(arg, names)).collect();
            match (name.as_str(), given?.first()) {
                ("COLUMN", _) => return None, // Disabled by the canvas evaluator.
                // Sheets has no SPARK, and its CONCAT joins exactly two values.
                ("SPARK", _) => return None,
                // Sheets takes no cumulative argument for NORM.S.DIST.
                ("NORM.S.DIST", _) => return None,
                // Address and formula text use canvas table names, not tab names.
                ("ADDRESS" | "FORMULATEXT", _) => return None,
                ("CONCAT", _) if args.len() != 2 => return None,
                ("IFERROR" | "IFNA", _) if args.len() < 2 => return None,
                // A trimmed table has fewer trailing blanks than the Google grid.
                ("ROWS" | "COLUMNS" | "COUNTBLANK", Some(Gives::Cells(r)))
                    if r.start.row.is_none() || r.start.col.is_none() =>
                {
                    return None;
                }
                _ => (),
            }
        }
    }
    Some(Gives::One)
}

pub(super) fn translate(input: &str, names: &[(String, String)]) -> Option<String> {
    let body = input.strip_prefix('=')?;
    if !body.contains('!') {
        return supported(&parse::parse(body).ok()?).then(|| input.to_owned());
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
    supported(&parse::parse(&plain).ok()?).then_some(local)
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
            "=LET(a,1,tax_rate*a)",
            // The first one is a range that has the same name in Google.
            "=LET(rate,rate/12,rate*2)",
            "=LET(all,A1:A2,all+1)",
            "=LET(all,A1:A2,b,all,b+1)",
            "=LET(all,A1:A2,all)",
            "=LET(all,LET(some,A1:A2,some),all+1)",
            "=ROWS(LET(all,A:A,all))",
            "=LET(all,A:A,ROWS(all))",
            "=LET(a,1,2)+a",
            "=LET(a,1)",
            "=LET(A1,1,2)",
            "=A1:B3+1",
            "=ROWS(A:A)",
            "=ROUND(1.25,1,1)",
            "=TODAY(1)",
            r#"=CONCAT("a","b","c")"#,
            "=SPARK(A1:A3)",
            "=NORM.S.DIST(-8,TRUE)",
            "=NORM.S.DIST(0)",
            "=ADDRESS(2,2)",
            "=FORMULATEXT(A1)",
            "=A1+",
            "=#REF!",
            &format!("=A{}", MAX_TABLE_ROWS + 1),
        ] {
            assert_eq!(translate(input, &names), None, "{input}");
        }
        for input in [
            "=PMT(0.2,10,1000,0,1)",
            "=T.INV.2T(0.05,3)",
            "=COVARIANCE.S(A1:A3,B1:B3)",
            "=CONVERT(1,\"m\",\"cm\")",
            "=DEC2HEX(-1)",
            "=BITLSHIFT(3,1)",
            "=NETWORKDAYS(A1,A2,B1:B3)",
            r#"=SUBSTITUTE("x-x","x","y",1)"#,
            "=TODAY()+PI()",
            "=LET(all,A1:A3,rate,2,SUM(all)*rate)",
            "=LET(a,1,LET(b,a,a+b))",
            "=LET(cell,A1,b,cell,b+1)",
            "=LET(cell,A1:A1,cell*2)+A2:A2",
            "=SUM(LET(all,A1:A2,all))",
            "=SUM(1,2,3,4,5)",
            r#"=TEXTJOIN("-",FALSE,A1:A3)"#,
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
            rules: vec![],
            notes: vec![],
            finer: Default::default(),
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
