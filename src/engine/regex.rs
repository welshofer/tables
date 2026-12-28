//! A bounded, prioritized matcher. Relative jumps let repetition reuse compiled groups.
use super::{
    eval::Res,
    functions::Args,
    value::{ErrorKind, Value},
};
use std::collections::HashSet;

#[derive(Clone)]
enum Test {
    Char(char),
    Any,
    Range(char, char),
    Digit(bool),
    Word(bool),
    Space(bool),
    Class(bool, Vec<Test>),
}
fn word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}
fn equal(a: char, b: char, insensitive: bool) -> bool {
    a == b
        || insensitive
            && (a.to_lowercase().eq(b.to_lowercase()) || a.to_uppercase().eq(b.to_uppercase()))
}
fn single(mut chars: impl Iterator<Item = char>) -> Option<char> {
    let c = chars.next()?;
    chars.next().is_none().then_some(c)
}
impl Test {
    fn accepts(&self, c: char, insensitive: bool) -> bool {
        match self {
            Self::Char(a) => equal(*a, c, insensitive),
            Self::Any => c != '\n',
            Self::Range(a, b) => {
                let range = *a..=*b;
                if range.contains(&c) {
                    return true;
                }
                if !insensitive {
                    return false;
                }
                let lower = single(c.to_lowercase());
                let upper = single(c.to_uppercase());
                [
                    lower,
                    upper,
                    upper.and_then(|c| single(c.to_lowercase())),
                    lower.and_then(|c| single(c.to_uppercase())),
                ]
                .into_iter()
                .flatten()
                .any(|c| range.contains(&c))
            }
            Self::Digit(no) => c.is_ascii_digit() != *no,
            Self::Word(no) => word(c) != *no,
            Self::Space(no) => c.is_ascii_whitespace() != *no,
            Self::Class(no, parts) => parts.iter().any(|p| p.accepts(c, insensitive)) != *no,
        }
    }
}
#[derive(Clone)]
enum Op {
    Test(Test),
    Fork(isize, isize),
    Go(isize),
    Save(usize),
    Assert(u8),
    Done,
}
struct Parser {
    chars: Vec<char>,
    at: usize,
    groups: usize,
}
impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }
    fn pop(&mut self) -> Res<char> {
        let c = self.peek().ok_or(ErrorKind::Value)?;
        self.at += 1;
        Ok(c)
    }
    fn take(&mut self, c: char) -> bool {
        if self.peek() != Some(c) {
            return false;
        }
        self.at += 1;
        true
    }
    fn bounded(code: Vec<Op>) -> Res<Vec<Op>> {
        if code.len() > 4096 {
            Err(ErrorKind::Limit)
        } else {
            Ok(code)
        }
    }
    fn escaped(&mut self) -> Res<Test> {
        Ok(match self.pop()? {
            'd' => Test::Digit(false),
            'D' => Test::Digit(true),
            'w' => Test::Word(false),
            'W' => Test::Word(true),
            's' => Test::Space(false),
            'S' => Test::Space(true),
            'n' => Test::Char('\n'),
            'r' => Test::Char('\r'),
            't' => Test::Char('\t'),
            c if c.is_ascii_alphanumeric() => return Err(ErrorKind::Value),
            c => Test::Char(c),
        })
    }
    fn unit(&mut self) -> Res<Test> {
        if self.peek() == Some('[')
            && self
                .chars
                .get(self.at + 1)
                .is_some_and(|c| matches!(*c, ':' | '.' | '='))
        {
            return Err(ErrorKind::Value);
        }
        if self.take('\\') {
            self.escaped()
        } else {
            self.pop().map(Test::Char)
        }
    }
    fn class(&mut self) -> Res<Test> {
        let no = self.take('^');
        let mut parts = vec![];
        while !(self.peek() == Some(']') && !parts.is_empty()) {
            let a = self.unit()?;
            let range = self.peek() == Some('-') && self.chars.get(self.at + 1) != Some(&']');
            parts.push(if range {
                self.pop()?;
                match (a, self.unit()?) {
                    (Test::Char(a), Test::Char(b)) if a <= b => Test::Range(a, b),
                    _ => return Err(ErrorKind::Value),
                }
            } else {
                a
            });
        }
        self.pop()?;
        Ok(Test::Class(no, parts))
    }
    fn atom(&mut self, depth: usize) -> Res<Vec<Op>> {
        Ok(match self.pop()? {
            '(' => {
                if depth >= 32 {
                    return Err(ErrorKind::Limit);
                }
                let group = if self.take('?') {
                    if !self.take(':') {
                        return Err(ErrorKind::Value);
                    }
                    None
                } else {
                    self.groups += 1;
                    if self.groups > 9 {
                        return Err(ErrorKind::Value);
                    }
                    Some(self.groups * 2)
                };
                let mut code = self.expression(depth + 1)?;
                if !self.take(')') {
                    return Err(ErrorKind::Value);
                }
                if let Some(group) = group {
                    code.insert(0, Op::Save(group));
                    code.push(Op::Save(group + 1));
                }
                code
            }
            '[' => vec![Op::Test(self.class()?)],
            '^' => vec![Op::Assert(0)],
            '$' => vec![Op::Assert(1)],
            '.' => vec![Op::Test(Test::Any)],
            '\\' if self.take('b') => vec![Op::Assert(2)],
            '\\' if self.take('B') => vec![Op::Assert(3)],
            '\\' => vec![Op::Test(self.escaped()?)],
            ')' | '|' | '*' | '+' | '?' | '{' | '}' => return Err(ErrorKind::Value),
            c => vec![Op::Test(Test::Char(c))],
        })
    }
    fn repeat(&mut self, atom: Vec<Op>) -> Res<Vec<Op>> {
        let (min, max) = match self.peek() {
            Some('*') => {
                self.pop()?;
                (0, None)
            }
            Some('+') => {
                self.pop()?;
                (1, None)
            }
            Some('?') => {
                self.pop()?;
                (0, Some(1))
            }
            _ => return Ok(atom),
        };
        if matches!(atom.as_slice(), [Op::Assert(_)]) {
            return Err(ErrorKind::Value);
        }
        let lazy = self.take('?');
        let mut code = vec![];
        for _ in 0..min {
            code.extend(atom.clone());
            code = Self::bounded(code)?;
        }
        for _ in 0..max.map_or(1, |max| max - min) {
            let skip = atom.len() as isize + if max.is_none() { 2 } else { 1 };
            code.push(if lazy {
                Op::Fork(skip, 1)
            } else {
                Op::Fork(1, skip)
            });
            code.extend(atom.clone());
            if max.is_none() {
                code.push(Op::Go(-(atom.len() as isize + 1)));
            }
            code = Self::bounded(code)?;
        }
        Ok(code)
    }
    fn expression(&mut self, depth: usize) -> Res<Vec<Op>> {
        let mut alternatives = vec![];
        loop {
            let mut code = vec![];
            while self.peek().is_some_and(|c| !matches!(c, ')' | '|')) {
                let atom = self.atom(depth)?;
                code.extend(self.repeat(atom)?);
                code = Self::bounded(code)?;
            }
            alternatives.push(code);
            if !self.take('|') {
                break;
            }
        }
        let mut code = alternatives.pop().unwrap();
        while let Some(mut left) = alternatives.pop() {
            let mut joined = vec![Op::Fork(1, left.len() as isize + 2)];
            joined.append(&mut left);
            joined.push(Op::Go(code.len() as isize + 1));
            joined.append(&mut code);
            code = Self::bounded(joined)?;
        }
        Ok(code)
    }
}
const NONE: usize = usize::MAX;
#[derive(Clone, Copy)]
struct State {
    pc: usize,
    at: usize,
    captures: [usize; 20],
}
struct Regex {
    code: Vec<Op>,
    groups: usize,
    insensitive: bool,
}
impl Regex {
    fn new(pattern: &str) -> Res<Self> {
        let (insensitive, pattern) = pattern
            .strip_prefix("(?i)")
            .map_or((false, pattern), |s| (true, s));
        let mut p = Parser {
            chars: pattern.chars().collect(),
            at: 0,
            groups: 0,
        };
        if p.chars.len() > 2048 {
            return Err(ErrorKind::Limit);
        }
        let mut code = vec![Op::Save(0)];
        code.extend(p.expression(0)?);
        if p.peek().is_some() {
            return Err(ErrorKind::Value);
        }
        code.extend([Op::Save(1), Op::Done]);
        Ok(Self {
            code,
            groups: p.groups,
            insensitive,
        })
    }
    fn find(&self, text: &[char], from: usize, budget: &mut usize) -> Res<Option<[usize; 20]>> {
        for start in from..=text.len() {
            let mut stack = vec![State {
                pc: 0,
                at: start,
                captures: [NONE; 20],
            }];
            let mut seen = HashSet::new();
            while let Some(mut s) = stack.pop() {
                loop {
                    *budget = budget.checked_sub(1).ok_or(ErrorKind::Limit)?;
                    // Without backreferences, future matches depend only on the instruction and position.
                    if !seen.insert((s.pc, s.at)) {
                        break;
                    }
                    match &self.code[s.pc] {
                        Op::Test(test) => {
                            if !text
                                .get(s.at)
                                .is_some_and(|c| test.accepts(*c, self.insensitive))
                            {
                                break;
                            }
                            s.at += 1;
                        }
                        Op::Fork(a, b) => {
                            stack.push(State {
                                pc: (s.pc as isize + b) as usize,
                                ..s
                            });
                            s.pc = (s.pc as isize + a) as usize;
                            continue;
                        }
                        Op::Go(by) => {
                            s.pc = (s.pc as isize + by) as usize;
                            continue;
                        }
                        Op::Save(i) => s.captures[*i] = s.at,
                        Op::Assert(kind) => {
                            let boundary =
                                s.at.checked_sub(1)
                                    .and_then(|at| text.get(at))
                                    .is_some_and(|c| word(*c))
                                    != text.get(s.at).is_some_and(|c| word(*c));
                            let yes = match kind {
                                0 => s.at == 0,
                                1 => s.at == text.len(),
                                2 => boundary,
                                _ => !boundary,
                            };
                            if !yes {
                                break;
                            }
                        }
                        Op::Done => return Ok(Some(s.captures)),
                    }
                    s.pc += 1;
                }
            }
        }
        Ok(None)
    }
}
fn captured<'a>(text: &'a str, bytes: &[usize], captures: &[usize; 20], group: usize) -> &'a str {
    match (captures[group * 2], captures[group * 2 + 1]) {
        (NONE, _) | (_, NONE) => "",
        (a, b) => &text[bytes[a]..bytes[b]],
    }
}
pub(super) fn call(a: &Args<'_, '_>, name: &str) -> Option<Res<Value>> {
    if !matches!(name, "REGEXMATCH" | "REGEXEXTRACT") {
        return None;
    }
    Some((|| {
        if a.len() != 2 {
            return Err(ErrorKind::Value);
        }
        let (text, pattern) = (a.text(0)?, a.text(1)?);
        let regex = Regex::new(&pattern)?;
        let chars: Vec<_> = text.chars().collect();
        let bytes: Vec<_> = text
            .char_indices()
            .map(|(at, _)| at)
            .chain([text.len()])
            .collect();
        let mut budget = 100_000;
        if name == "REGEXEXTRACT" && regex.groups > 1 {
            return Err(ErrorKind::Value);
        }
        let found = regex.find(&chars, 0, &mut budget)?;
        Ok(if name == "REGEXMATCH" {
            Value::Bool(found.is_some())
        } else {
            Value::text(captured(
                &text,
                &bytes,
                &found.ok_or(ErrorKind::NA)?,
                usize::from(regex.groups > 0),
            ))
        })
    })())
}
