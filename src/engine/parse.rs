//! Formula text to tokens to an expression tree. Tokens keep their byte spans, so references can
//! be highlighted while editing and rewritten in place when cells move.

use std::ops::Range;

use super::functions;
use super::refs::{Axis, Corner, MAX_ROWS, Reference, Splice, col_index};
use super::value::ErrorKind;

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Num(f64),
    Str(String),
    Name(String),
    Ref(Reference),
    Err(ErrorKind),
    Op(Op),
    Percent,
    Open,
    Close,
    Comma,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Concat,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Clone, Debug)]
pub struct Token {
    pub tok: Tok,
    pub span: Range<usize>,
}

#[derive(Clone, Debug)]
pub enum Expr {
    /// An argument already evaluated by a function, never written in a formula.
    Cached(super::eval::Arg, Option<super::refs::Rect>),
    Num(f64),
    Str(String),
    Bool(bool),
    Err(ErrorKind),
    Ref(Reference),
    /// A word that is no function and no cell. `LET` gives it a meaning.
    Name(String),
    /// A left-out argument, as in `IF(A1,,2)`.
    Missing,
    Neg(Box<Expr>),
    Plus(Box<Expr>),
    Percent(Box<Expr>),
    Binary(Op, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
    Apply(Box<Expr>, Vec<Expr>),
}

impl Expr {
    pub fn each_ref(&self, f: &mut impl FnMut(&Reference)) {
        match self {
            Expr::Ref(r) => f(r),
            Expr::Neg(a) | Expr::Plus(a) | Expr::Percent(a) => a.each_ref(f),
            Expr::Binary(_, a, b) => {
                a.each_ref(f);
                b.each_ref(f);
            }
            // Formula text reads the input, not the calculated value.
            Expr::Call(name, args) if name == "FORMULATEXT" => {
                args.iter().for_each(|a| a.each_address(f));
            }
            Expr::Call(_, args) => args.iter().for_each(|a| a.each_ref(f)),
            Expr::Apply(callee, args) => {
                callee.each_ref(f);
                args.iter().for_each(|a| a.each_ref(f));
            }
            _ => {}
        }
    }

    fn each_address(&self, f: &mut impl FnMut(&Reference)) {
        match self {
            Expr::Ref(_) | Expr::Name(_) => {}
            Expr::Call(name, args) if name == "LET" => {
                args.iter().for_each(|a| a.each_address(f));
            }
            _ => self.each_ref(f),
        }
    }
}

/// Signs people type or copy from Numbers, and what other spreadsheets write for them.
const SIGNS: [(&str, &str, Op); 6] = [
    ("×", "*", Op::Mul),
    ("÷", "/", Op::Div),
    ("−", "-", Op::Sub),
    ("≥", ">=", Op::Ge),
    ("≤", "<=", Op::Le),
    ("≠", "<>", Op::Ne),
];

/// An operator as every spreadsheet reads it.
pub fn plain(op: &str) -> &str {
    SIGNS.iter().find(|s| s.0 == op).map_or(op, |s| s.1)
}

/// Tokenizes as much of `src` as is well formed. The flag is false when it stopped early, as it
/// does on text still being typed.
pub fn tokenize(src: &str) -> (Vec<Token>, bool) {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let start = i;
        let tok = match b[i] {
            c if c.is_ascii_whitespace() => {
                i += 1;
                continue;
            }
            b'"' => {
                let mut text = String::new();
                i += 1;
                loop {
                    let Some(end) = src[i..].find('"') else {
                        return (out, false);
                    };
                    text.push_str(&src[i..i + end]);
                    i += end + 1;
                    if b.get(i) == Some(&b'"') {
                        text.push('"');
                        i += 1;
                    } else {
                        break;
                    }
                }
                Tok::Str(text)
            }
            b'#' => {
                let Some(kind) = ErrorKind::ALL
                    .into_iter()
                    .find(|k| src[i..].starts_with(k.text()))
                else {
                    return (out, false);
                };
                i += kind.text().len();
                Tok::Err(kind)
            }
            c if c.is_ascii_alphanumeric() || matches!(c, b'$' | b'.' | b'_') => {
                if let Some((reference, len)) = scan_ref(&src[i..]) {
                    i += len;
                    Tok::Ref(reference)
                } else if c.is_ascii_digit() || c == b'.' {
                    let len = scan_number(&b[i..]);
                    let Ok(n) = src[i..i + len].parse() else {
                        return (out, false);
                    };
                    i += len;
                    Tok::Num(n)
                } else if c == b'$' {
                    return (out, false);
                } else {
                    i += scan_name(&src[i..]);
                    Tok::Name(src[start..i].to_uppercase())
                }
            }
            _ if src[i..].starts_with(char::is_alphabetic) => {
                i += scan_name(&src[i..]);
                Tok::Name(src[start..i].to_uppercase())
            }
            c => {
                i += 1;
                match (c, b.get(i)) {
                    (b'<', Some(b'>')) => {
                        i += 1;
                        Tok::Op(Op::Ne)
                    }
                    (b'<', Some(b'=')) => {
                        i += 1;
                        Tok::Op(Op::Le)
                    }
                    (b'>', Some(b'=')) => {
                        i += 1;
                        Tok::Op(Op::Ge)
                    }
                    (b'<', _) => Tok::Op(Op::Lt),
                    (b'>', _) => Tok::Op(Op::Gt),
                    (b'=', _) => Tok::Op(Op::Eq),
                    (b'+', _) => Tok::Op(Op::Add),
                    (b'-', _) => Tok::Op(Op::Sub),
                    (b'*', _) => Tok::Op(Op::Mul),
                    (b'/', _) => Tok::Op(Op::Div),
                    (b'^', _) => Tok::Op(Op::Pow),
                    (b'&', _) => Tok::Op(Op::Concat),
                    (b'%', _) => Tok::Percent,
                    (b'(', _) => Tok::Open,
                    (b')', _) => Tok::Close,
                    (b',' | b';', _) => Tok::Comma,
                    _ => {
                        let typed = SIGNS.iter().find(|s| src[start..].starts_with(s.0));
                        let Some((sign, _, op)) = typed else {
                            return (out, false);
                        };
                        i = start + sign.len();
                        Tok::Op(*op)
                    }
                }
            }
        };
        out.push(Token {
            tok,
            span: start..i,
        });
    }
    (out, true)
}

/// Whether a character can go on a name that has begun.
fn in_name(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '.' | '_')
}

fn scan_name(s: &str) -> usize {
    s.find(|c| !in_name(c)).unwrap_or(s.len())
}

fn scan_number(b: &[u8]) -> usize {
    let digits = |mut i: usize| {
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        i
    };
    let mut i = digits(0);
    if b.get(i) == Some(&b'.') {
        i = digits(i + 1);
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(b.get(i + 1), Some(b'+' | b'-')));
        let end = digits(i + 1 + sign);
        if end > i + 1 + sign {
            i = end;
        }
    }
    i
}

/// A reference at the start of `s` and its length. `LOG10(` and `A1B` are names, not references.
fn scan_ref(s: &str) -> Option<(Reference, usize)> {
    let b = s.as_bytes();
    let (start, mut len) = scan_corner(s)?;
    let mut end = None;
    if b.get(len) == Some(&b':')
        && let Some((corner, n)) = scan_corner(&s[len + 1..])
        && corner.col.is_some() == start.col.is_some()
        && corner.row.is_some() == start.row.is_some()
    {
        end = Some(corner);
        len += 1 + n;
    }
    if end.is_none() && (start.col.is_none() || start.row.is_none()) {
        return None;
    }
    let goes_on = |c: char| in_name(c) || matches!(c, '(' | '$');
    (!s[len..].starts_with(goes_on)).then_some((Reference { start, end }, len))
}

fn scan_corner(s: &str) -> Option<(Corner, usize)> {
    let b = s.as_bytes();
    let run = |from: usize, f: fn(&u8) -> bool| b[from..].iter().take_while(|c| f(c)).count();
    let mut i = 0;
    let mut dollar = b.first() == Some(&b'$');
    i += usize::from(dollar);
    let letters = run(i, u8::is_ascii_alphabetic);
    let col = if letters > 0 {
        let at = col_index(&s[i..i + letters])?;
        i += letters;
        let abs = dollar;
        dollar = b.get(i) == Some(&b'$');
        i += usize::from(dollar);
        Some(Axis { at, abs })
    } else {
        None
    };
    let digits = run(i, u8::is_ascii_digit);
    let row = if digits > 0 {
        let n: u32 = s[i..i + digits].parse().ok()?;
        if n == 0 || n > MAX_ROWS {
            return None;
        }
        i += digits;
        Some(Axis {
            at: n - 1,
            abs: dollar,
        })
    } else if dollar {
        return None;
    } else {
        None
    };
    (col.is_some() || row.is_some()).then_some((Corner { col, row }, i))
}

/// Parses the text after `=`.
pub fn parse(src: &str) -> Result<Expr, ErrorKind> {
    let (toks, complete) = tokenize(src);
    if !complete {
        return Err(ErrorKind::Parse);
    }
    let mut p = Parser {
        toks: &toks,
        i: 0,
        depth: 0,
    };
    let e = p.binary(0)?;
    if p.i == toks.len() {
        Ok(e)
    } else {
        Err(ErrorKind::Parse)
    }
}

struct Parser<'a> {
    toks: &'a [Token],
    i: usize,
    depth: u32,
}

/// Deeper nesting than any person types; bounds the parser's and evaluator's recursion.
const MAX_DEPTH: u32 = 64;

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.i).map(|t| &t.tok)
    }

    fn eat(&mut self, tok: &Tok) -> bool {
        let hit = self.peek() == Some(tok);
        self.i += usize::from(hit);
        hit
    }

    fn binary(&mut self, min: u8) -> Result<Expr, ErrorKind> {
        let mut lhs = self.unary()?;
        let mut links = 0;
        while let Some(&Tok::Op(op)) = self.peek() {
            let prec = match op {
                Op::Eq | Op::Ne | Op::Lt | Op::Le | Op::Gt | Op::Ge => 1,
                Op::Concat => 2,
                Op::Add | Op::Sub => 3,
                Op::Mul | Op::Div => 4,
                Op::Pow => 5,
            };
            if prec <= min {
                break;
            }
            links += 1;
            if links > 256 {
                return Err(ErrorKind::Parse);
            }
            self.i += 1;
            let rhs = self.binary(prec)?;
            lhs = Expr::Binary(op, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn unary(&mut self) -> Result<Expr, ErrorKind> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(ErrorKind::Parse);
        }
        let e = if self.eat(&Tok::Op(Op::Sub)) {
            Expr::Neg(Box::new(self.unary()?))
        } else if self.eat(&Tok::Op(Op::Add)) {
            Expr::Plus(Box::new(self.unary()?))
        } else {
            let mut e = self.primary()?;
            while self.eat(&Tok::Percent) {
                e = Expr::Percent(Box::new(e));
            }
            let mut calls = 0;
            while self.eat(&Tok::Open) {
                calls += 1;
                if calls > MAX_DEPTH {
                    return Err(ErrorKind::Parse);
                }
                let mut args = vec![];
                if !self.eat(&Tok::Close) {
                    loop {
                        args.push(match self.peek() {
                            Some(Tok::Comma | Tok::Close) => Expr::Missing,
                            _ => self.binary(0)?,
                        });
                        if self.eat(&Tok::Close) {
                            break;
                        }
                        if !self.eat(&Tok::Comma) {
                            return Err(ErrorKind::Parse);
                        }
                    }
                }
                e = Expr::Apply(Box::new(e), args);
            }
            e
        };
        self.depth -= 1;
        Ok(e)
    }

    fn primary(&mut self) -> Result<Expr, ErrorKind> {
        let tok = self.peek().cloned().ok_or(ErrorKind::Parse)?;
        self.i += 1;
        match tok {
            Tok::Num(n) => Ok(Expr::Num(n)),
            Tok::Str(s) => Ok(Expr::Str(s)),
            Tok::Err(e) => Ok(Expr::Err(e)),
            Tok::Ref(r) => Ok(Expr::Ref(r)),
            Tok::Open => {
                let e = self.binary(0)?;
                if self.eat(&Tok::Close) {
                    Ok(e)
                } else {
                    Err(ErrorKind::Parse)
                }
            }
            Tok::Name(name) if self.eat(&Tok::Open) => {
                let name = functions::find(&name).map_or(name, |f| f.name.into());
                let mut args = Vec::new();
                if self.eat(&Tok::Close) {
                    // Files have these as functions.
                    return Ok(match name.as_str() {
                        "TRUE" => Expr::Bool(true),
                        "FALSE" => Expr::Bool(false),
                        _ => Expr::Call(name, args),
                    });
                }
                loop {
                    args.push(match self.peek() {
                        Some(Tok::Comma | Tok::Close) => Expr::Missing,
                        _ => self.binary(0)?,
                    });
                    if self.eat(&Tok::Close) {
                        return Ok(Expr::Call(name, args));
                    }
                    if !self.eat(&Tok::Comma) {
                        return Err(ErrorKind::Parse);
                    }
                }
            }
            Tok::Name(name) => match name.as_str() {
                "TRUE" => Ok(Expr::Bool(true)),
                "FALSE" => Ok(Expr::Bool(false)),
                _ => Ok(Expr::Name(name)),
            },
            _ => Err(ErrorKind::Parse),
        }
    }
}

/// How a token reads in a finished formula: functions and cells in capitals, and names of one's
/// own as they were typed.
pub fn finished(src: &str, tokens: &[Token], i: usize) -> String {
    let text = &src[tokens[i].span.clone()];
    let called = tokens.get(i + 1).is_some_and(|next| next.tok == Tok::Open);
    match &tokens[i].tok {
        Tok::Ref(_) => text.to_ascii_uppercase(),
        Tok::Name(name) if called && functions::find(name).is_some() => name.clone(),
        Tok::Name(name) if matches!(name.as_str(), "TRUE" | "FALSE") => name.clone(),
        _ => plain(text).into(),
    }
}

/// The names that `LET` gives in a formula, which may still be being typed.
pub fn given(src: &str) -> Vec<&str> {
    let (tokens, _) = tokenize(src);
    let mut out = Vec::new();
    // For each open parenthesis whether it is one of LET, and how many commas it has had.
    let mut open: Vec<(u8, usize)> = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        let before = i.checked_sub(1).map(|i| &tokens[i].tok);
        match &token.tok {
            Tok::Open => open.push((
                match before {
                    Some(Tok::Name(n)) if n == "LET" => 1,
                    Some(Tok::Name(n)) if n == "LAMBDA" => 2,
                    _ => 0,
                },
                0,
            )),
            Tok::Close => _ = open.pop(),
            Tok::Comma => {
                if let Some((_, commas)) = open.last_mut() {
                    *commas += 1;
                }
            }
            Tok::Name(_) => {
                let first = matches!(before, Some(Tok::Open | Tok::Comma));
                let alone = tokens.get(i + 1).is_some_and(|next| next.tok == Tok::Comma);
                if first
                    && alone
                    && open
                        .last()
                        .is_some_and(|(own, n)| *own == 2 || *own == 1 && n % 2 == 0)
                {
                    out.push(&src[token.span.clone()]);
                }
            }
            _ => {}
        }
    }
    out
}

/// Every reference in a formula with its byte span in `input` (which starts with `=`).
pub fn references(input: &str) -> Vec<(Reference, Range<usize>)> {
    let Some(body) = input.strip_prefix('=') else {
        return Vec::new();
    };
    tokenize(body)
        .0
        .into_iter()
        .filter_map(|t| match t.tok {
            Tok::Ref(r) => Some((r, t.span.start + 1..t.span.end + 1)),
            _ => None,
        })
        .collect()
}

/// One A1 address or range, not a formula that happens to contain one.
pub fn address(text: &str) -> Option<Reference> {
    let input = format!("={}", text.trim());
    match references(&input)[..] {
        [(r, ref span)] if *span == (1..input.len()) => Some(r),
        _ => None,
    }
}

fn rewrite(input: &str, f: impl Fn(&Reference) -> Option<Reference>) -> String {
    let mut out = String::with_capacity(input.len());
    let mut last = 0;
    for (r, span) in references(input) {
        out.push_str(&input[last..span.start]);
        match f(&r) {
            Some(r) => out.push_str(&r.to_string()),
            None => out.push_str(ErrorKind::Ref.text()),
        }
        last = span.end;
    }
    out.push_str(&input[last..]);
    out
}

/// The input as it reads copied `dcol` columns right and `drow` rows down.
pub fn shift_input(input: &str, dcol: i64, drow: i64) -> String {
    rewrite(input, |r| r.shifted(dcol, drow))
}

pub fn reordered(
    input: &str,
    area: super::Rect,
    rows: &std::collections::BTreeMap<u32, u32>,
) -> Option<String> {
    let mut out = input.to_owned();
    for (reference, span) in references(input).into_iter().rev() {
        let next = reference.reordered(area, rows)?;
        if next != reference {
            out.replace_range(span, &next.to_string());
        }
    }
    Some(out)
}

/// The input after rows or columns are inserted or deleted.
pub fn splice_input(input: &str, edits: &[Splice]) -> String {
    rewrite(input, |r| r.spliced_by(edits))
}
