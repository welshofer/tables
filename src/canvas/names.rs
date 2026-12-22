//! Table names are a canvas convention. The engine still parses each A1 reference.

use std::ops::Range;

use super::Table;
use crate::engine::parse::{self, Tok};
use crate::engine::refs::Reference;

pub(super) struct ReferenceSpan {
    pub(super) name: Option<String>,
    pub(super) span: Range<usize>,
    pub(super) reference: Reference,
}

impl ReferenceSpan {
    pub(super) fn source(&self, tables: &[Table], owner: usize) -> Option<usize> {
        match &self.name {
            Some(name) => tables.iter().position(|t| same(&t.name, name)),
            None => Some(owner),
        }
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

/// Give the lexer a plain identifier for each quoted name without changing
/// byte offsets. Doubled quotes close and immediately reopen the same run.
fn masked(input: &str) -> String {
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
            reference,
        });
    }
    out
}

pub(super) fn renamed(input: &str, old: &str, new: &str) -> String {
    let mut out = input.to_owned();
    let replacement = spelling(new);
    for r in references(input).into_iter().rev() {
        if r.name.as_deref().is_some_and(|name| same(name, old))
            && let Some((raw, _)) = input[r.span.clone()].rsplit_once("::")
        {
            let start = r.span.start;
            out.replace_range(start..start + raw.trim_end().len(), &replacement);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(renamed(input, "revenue", "Bob's sales"), expected);
        assert_eq!(renamed("Revenue::A1", "Revenue", "Other"), "Revenue::A1");
    }

    #[test]
    fn quoted_names_round_trip_even_with_quotes_and_separators_inside() {
        let name = r#"Été :: Bob's "costs" 💶"#;
        let input = format!("={}A1+A1", qualifier(name));
        let refs = references(&input);
        assert_eq!(refs[0].name.as_deref(), Some(name));
        assert_eq!(&input[refs[1].span.clone()], "A1");
        assert_eq!(renamed(&input, &name.to_lowercase(), "A1"), "=A1::A1+A1");
        assert_eq!(qualifier("Table1"), "Table1::");
    }
}
