//! Functions as people write them in math: `y = 2x² sin x`. A formula in a cell follows the rules
//! of spreadsheets, where `-2^2` is 4. Here a power comes first, two things side by side are
//! multiplied, and angles are in radians.

use std::f64::consts::{E, PI, TAU};

#[path = "bounds.rs"]
mod bounds;
use bounds::INF;
pub use bounds::Over;

/// What can be worked out for every `x`.
#[derive(Clone, Debug, PartialEq)]
pub enum Math {
    Num(f64),
    X,
    Neg(Box<Math>),
    Op(char, Box<[Math; 2]>),
    Call(&'static Known, Vec<Math>),
}

/// A function that math has a name for, and how many arguments it takes.
#[derive(Debug)]
pub struct Known {
    pub name: &'static str,
    pub args: std::ops::RangeInclusive<usize>,
    of: fn(&[f64]) -> f64,
    rule: fn(&[Over]) -> Over,
}

impl PartialEq for Known {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

macro_rules! known {
    ($($name:literal $args:expr, $rule:expr => $of:expr;)*) => {
        &[$(Known { name: $name, args: $args, of: $of, rule: $rule }),*]
    };
}

const KNOWN: &[Known] = known! {
    "sin" 1..=1, |a| bounds::wave(a[0], false) => |a| a[0].sin();
    "cos" 1..=1, |a| bounds::wave(a[0], true) => |a| a[0].cos();
    "tan" 1..=1, |a| bounds::pole(a[0], PI / 2.0, f64::tan) => |a| a[0].tan();
    "cot" 1..=1, |a| bounds::pole(a[0], 0.0, |x| ratio(1.0, x.tan())) => |a| ratio(1.0, a[0].tan());
    "sec" 1..=1, |a| bounds::reciprocal(a[0], true) => |a| ratio(1.0, a[0].cos());
    "csc" 1..=1, |a| bounds::reciprocal(a[0], false) => |a| ratio(1.0, a[0].sin());
    "asin" 1..=1, |a| bounds::mono(a[0], [-1.0, 1.0], f64::asin) => |a| a[0].asin();
    "acos" 1..=1, |a| bounds::mono(a[0], [-1.0, 1.0], f64::acos) => |a| a[0].acos();
    "atan" 1..=1, |a| bounds::mono(a[0], [-INF, INF], f64::atan) => |a| a[0].atan();
    "acot" 1..=1, |a| bounds::mono(a[0], [-INF, INF], |x| PI / 2.0 - x.atan()) => |a| PI / 2.0 - a[0].atan();
    "asec" 1..=1, |a| bounds::inverse(a[0], f64::acos) => |a| ratio(1.0, a[0]).acos();
    "acsc" 1..=1, |a| bounds::inverse(a[0], f64::asin) => |a| ratio(1.0, a[0]).asin();
    "sinh" 1..=1, |a| bounds::mono(a[0], [-INF, INF], f64::sinh) => |a| a[0].sinh();
    "cosh" 1..=1, |a| bounds::bowl(a[0], f64::cosh) => |a| a[0].cosh();
    "tanh" 1..=1, |a| bounds::mono(a[0], [-INF, INF], f64::tanh) => |a| a[0].tanh();
    "asinh" 1..=1, |a| bounds::mono(a[0], [-INF, INF], f64::asinh) => |a| a[0].asinh();
    "acosh" 1..=1, |a| bounds::mono(a[0], [1.0, INF], f64::acosh) => |a| a[0].acosh();
    "atanh" 1..=1, |a| bounds::mono(a[0], [-1.0, 1.0], super::maths::atanh) => |a| super::maths::atanh(a[0]);
    "exp" 1..=1, |a| {
        let mut out = bounds::mono(a[0], [-INF, INF], f64::exp);
        if a[0].high <= 0.0 { out.high = out.high.min(1.0); }
        out
    } => |a| a[0].exp();
    "ln" 1..=1, |a| bounds::logs(a, E) => |a| log(a[0], E);
    "log" 1..=2, |a| bounds::logs(a, 10.0) => |a| log(a[0], a.get(1).copied().unwrap_or(10.0));
    "sqrt" 1..=1, |a| bounds::mono(a[0], [0.0, INF], f64::sqrt) => |a| a[0].sqrt();
    "cbrt" 1..=1, |a| bounds::mono(a[0], [-INF, INF], f64::cbrt) => |a| a[0].cbrt();
    "abs" 1..=1, |a| bounds::bowl(a[0], f64::abs) => |a| a[0].abs();
    "sign" 1..=1, |a| bounds::step(a[0], |x| if x == 0.0 { 0.0 } else { x.signum() }) => |a| if a[0] == 0.0 { 0.0 } else { a[0].signum() };
    "floor" 1..=1, |a| bounds::step(a[0], f64::floor) => |a| a[0].floor();
    "ceil" 1..=1, |a| bounds::step(a[0], f64::ceil) => |a| a[0].ceil();
    "round" 1..=1, |a| bounds::step(a[0], f64::round) => |a| a[0].round();
    "mod" 2..=2, bounds::modulo => |a| a[0] - a[1] * (a[0] / a[1]).floor();
    "min" 1..=9, |a| bounds::pick(a, f64::min) => |a| a.iter().copied().fold(f64::INFINITY, f64::min);
    "max" 1..=9, |a| bounds::pick(a, f64::max) => |a| a.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    "fact" 1..=1, |a| bounds::fact(a[0]) => |a| factorial(a[0]);
};

/// Other ways to write a name.
const ALSO: &[(&str, &str)] = &[
    ("arcsin", "asin"),
    ("arccos", "acos"),
    ("arctan", "atan"),
    ("arccot", "acot"),
    ("arcsec", "asec"),
    ("arccsc", "acsc"),
    ("cosec", "csc"),
    ("sgn", "sign"),
    ("ceiling", "ceil"),
    ("int", "floor"),
];

/// More than anyone types. Every part of a function is one step deeper on the stack.
const LONGEST: usize = 500;

fn find(name: &str) -> Option<&'static Known> {
    let also = ALSO.iter().find(|(also, _)| *also == name);
    let name = also.map_or(name, |(_, name)| name);
    KNOWN.iter().find(|known| known.name == name)
}

/// The function that a word means, and the base that is part of the name of a logarithm.
fn named(word: &str) -> Option<(&'static Known, Option<f64>)> {
    let word = word.to_lowercase();
    let base = word.strip_prefix("log").and_then(|base| base.parse().ok());
    Some((find(if base.is_some() { "log" } else { &word })?, base))
}

/// Something divided by zero has no value. Infinity is only what is too large to write down.
fn ratio(a: f64, b: f64) -> f64 {
    if b == 0.0 { f64::NAN } else { a / b }
}

fn log(n: f64, base: f64) -> f64 {
    match n > 0.0 && base > 0.0 && base != 1.0 {
        // log(1000) is exactly 3 this way.
        true if base == 10.0 => n.log10(),
        true if base == 2.0 => n.log2(),
        true => n.ln() / base.ln(),
        false => f64::NAN,
    }
}

fn factorial(n: f64) -> f64 {
    match n >= 0.0 && n.fract() == 0.0 {
        true if n > 170.0 => f64::INFINITY,
        true => (1..=n as u32).map(f64::from).product(),
        false => f64::NAN,
    }
}

/// By Lanczos, for anything but whole numbers.
pub(super) fn gamma(z: f64) -> f64 {
    if z.fract() == 0.0 {
        return factorial(z - 1.0);
    }
    const PARTS: [f64; 8] = [
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    if z < 0.5 {
        // Reduce the angle first to keep the distance from a pole.
        let nearest = z.round();
        let sign = (PI * (z - nearest)).sin();
        let sign = if nearest.rem_euclid(2.0) == 0.0 {
            sign
        } else {
            -sign
        };
        return (PI.ln() - sign.abs().ln() - super::statistics::log_gamma(1.0 - z))
            .exp()
            .copysign(sign);
    }
    let z = z - 1.0;
    let parts = (1..).zip(PARTS).map(|(n, part)| part / (z + f64::from(n)));
    let sum = 0.999_999_999_999_809_9 + parts.sum::<f64>();
    let t = z + 7.5;
    // In two halves, since the power alone is too large long before the result is.
    let half = t.powf((z + 0.5) / 2.0);
    TAU.sqrt() * half * (-t).exp() * half * sum
}

/// A power, also of a negative number where a root of it exists: (-8)^(1/3) is -2, and (-8)^(2/3)
/// is 4.
fn power(base: f64, exponent: f64) -> f64 {
    if base == 0.0 && exponent < 0.0 {
        return f64::NAN;
    }
    let result = base.powf(exponent);
    if base < 0.0 && result.is_nan() {
        for root in (3..100).step_by(2).map(f64::from) {
            let times = exponent * root;
            if (times - times.round()).abs() < 1e-9 {
                let odd = times.round().rem_euclid(2.0) == 1.0;
                return (-base).powf(exponent) * if odd { -1.0 } else { 1.0 };
            }
        }
    }
    result
}

impl Math {
    /// Not a number where a part of it has no value, such as the logarithm of zero.
    pub fn at(&self, x: f64) -> f64 {
        match self {
            Self::Num(n) => *n,
            Self::X => x,
            Self::Neg(a) => -a.at(x),
            Self::Op(op, sides) => {
                let [a, b] = [sides[0].at(x), sides[1].at(x)];
                match op {
                    '+' => a + b,
                    '-' => a - b,
                    '*' => a * b,
                    '/' => ratio(a, b),
                    // Otherwise the power of zero would be 1.
                    _ if a.is_nan() || b.is_nan() => f64::NAN,
                    _ => power(a, b),
                }
            }
            Self::Call(known, args) => {
                let args: Vec<_> = args.iter().map(|a| a.at(x)).collect();
                match args.iter().any(|n| n.is_nan()) {
                    true => f64::NAN,
                    false => (known.of)(&args),
                }
            }
        }
    }

    pub fn number(text: &str) -> Option<f64> {
        let math = Self::read(text).ok().filter(Self::is_constant)?;
        Some(math.at(0.0)).filter(|n| n.is_finite())
    }

    /// Whether it is the same for every `x`.
    fn is_constant(&self) -> bool {
        match self {
            Self::Num(_) => true,
            Self::X => false,
            Self::Neg(a) => a.is_constant(),
            Self::Op(_, sides) => sides.iter().all(Self::is_constant),
            Self::Call(_, args) => args.iter().all(Self::is_constant),
        }
    }

    pub(super) fn affine(&self) -> Option<[f64; 2]> {
        match self {
            _ if self.is_constant() => Some([0.0, self.at(0.0)]),
            Self::X => Some([1.0, 0.0]),
            Self::Neg(a) => Some(a.affine()?.map(|n| -n)),
            Self::Op(op, sides) => {
                let (a, b) = (sides[0].affine()?, sides[1].affine()?);
                match op {
                    '+' => Some([a[0] + b[0], a[1] + b[1]]),
                    '-' => Some([a[0] - b[0], a[1] - b[1]]),
                    '*' if b[0] == 0.0 => Some(a.map(|n| n * b[1])),
                    '*' if a[0] == 0.0 => Some(b.map(|n| n * a[1])),
                    '/' if b[0] == 0.0 && b[1] != 0.0 => Some(a.map(|n| n / b[1])),
                    _ => None,
                }
            }
            _ => None,
        }
    }
    /// Reads a function of `x`, with or without `y =` or `f(x) =` before it, or says what is wrong
    /// with it.
    pub fn read(text: &str) -> Result<Self, String> {
        if text.len() > LONGEST {
            return Err("This function is too long.".into());
        }
        let mut reader = Reader {
            tokens: tokens(text)?,
            at: 0,
            in_bars: false,
        };
        reader.skip_name();
        if reader.now().is_none() {
            return Err("Type a function of x, such as sin(x).".into());
        }
        let math = reader.sum()?;
        match reader.now() {
            None => Ok(math),
            Some(token) => Err(format!("{} doesn’t fit here.", token.text())),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Num(f64, String),
    Name(String),
    /// A power written with small raised digits.
    Raised(f64, String),
    Sign(char),
}

impl Token {
    fn text(&self) -> String {
        match self {
            Self::Num(_, text) | Self::Name(text) | Self::Raised(_, text) => {
                format!("“{text}”")
            }
            Self::Sign(sign) => format!("“{sign}”"),
        }
    }
}

/// The ordinary digit for a small raised one.
fn raised(c: char) -> Option<char> {
    let digit = "⁰¹²³⁴⁵⁶⁷⁸⁹⁻".chars().position(|raised| raised == c)?;
    "0123456789-".chars().nth(digit)
}

fn tokens(text: &str) -> Result<Vec<Token>, String> {
    let mut out = vec![];
    let mut chars = text.chars().peekable();
    while let Some(&c) = chars.peek() {
        let mut take = |fits: &dyn Fn(char) -> bool| {
            let mut word = String::new();
            while let Some(c) = chars.next_if(|c| fits(*c)) {
                word.push(c);
            }
            word
        };
        if c.is_ascii_digit() || c == '.' {
            let mut word = take(&|c| c.is_ascii_digit() || c == '.');
            // 2e3 is 2000 and 2e-3 is 0.002, but 2e, 2e - 3 and 2e^x are about the number e.
            let mut ahead = chars.clone();
            if ahead.next_if(|c| c.eq_ignore_ascii_case(&'e')).is_some() {
                let sign = ahead.next_if(|c| matches!(c, '+' | '-' | '−'));
                if ahead.peek().is_some_and(char::is_ascii_digit) {
                    chars = ahead;
                    word.push('e');
                    word.extend(sign.map(|c| if c == '+' { '+' } else { '-' }));
                    while let Some(c) = chars.next_if(char::is_ascii_digit) {
                        word.push(c);
                    }
                }
            }
            let Ok(n) = word.parse() else {
                return Err(format!("“{word}” isn’t a number."));
            };
            out.push(Token::Num(n, word));
            continue;
        }
        if c.is_alphabetic() {
            let word = take(&char::is_alphabetic);
            // The base of a logarithm belongs to its name: log2(x).
            let base = match word.eq_ignore_ascii_case("log") {
                true => take(&|c| c.is_ascii_digit()),
                false => String::new(),
            };
            out.push(Token::Name(word + &base));
            continue;
        }
        if raised(c).is_some() {
            // x²³ is a single power.
            let word = take(&|c| raised(c).is_some());
            let Ok(n) = word.chars().filter_map(raised).collect::<String>().parse() else {
                return Err(format!("“{word}” isn’t a power."));
            };
            out.push(Token::Raised(n, word));
            continue;
        }
        chars.next();
        out.push(Token::Sign(match c {
            _ if c.is_whitespace() => continue,
            '×' | '·' | '⋅' | '∗' => '*',
            '÷' | ':' | '∕' => '/',
            '−' | '–' => '-',
            '[' | '{' => '(',
            ']' | '}' => ')',
            ';' => ',',
            '+' | '-' | '*' | '/' | '^' | '(' | ')' | ',' | '|' | '=' | '!' | '√' => c,
            _ => return Err(format!("“{c}” isn’t part of a function.")),
        }));
    }
    Ok(out)
}

struct Reader {
    tokens: Vec<Token>,
    at: usize,
    /// Whether the next bar closes an absolute value. Otherwise 2|x| is a product.
    in_bars: bool,
}

impl Reader {
    fn now(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn is(&self, sign: char) -> bool {
        self.now() == Some(&Token::Sign(sign))
    }

    fn take(&mut self, sign: char) -> bool {
        let is = self.is(sign);
        self.at += usize::from(is);
        is
    }

    /// Leaves out `y =`, `f(x) =` or a lone `=`.
    fn skip_name(&mut self) {
        let equals = self.tokens.iter().position(|t| *t == Token::Sign('='));
        let Some(equals) = equals else { return };
        let before = &self.tokens[..equals];
        let x = |t: &Token| matches!(t, Token::Name(x) if x.eq_ignore_ascii_case("x"));
        let named = match before {
            [] => true,
            [Token::Name(name)] => !name.eq_ignore_ascii_case("x"),
            [Token::Name(_), open, var, close] => {
                x(var) && *open == Token::Sign('(') && *close == Token::Sign(')')
            }
            _ => false,
        };
        if named {
            self.at = equals + 1;
        }
    }

    fn sum(&mut self) -> Result<Math, String> {
        let mut left = self.product()?;
        loop {
            let op = match self.now() {
                Some(Token::Sign(op @ ('+' | '-'))) => *op,
                _ => return Ok(left),
            };
            self.at += 1;
            left = Math::Op(op, Box::new([left, self.product()?]));
        }
    }

    fn product(&mut self) -> Result<Math, String> {
        let mut left = self.signed()?;
        loop {
            let op = match self.now() {
                Some(Token::Sign(op @ ('*' | '/'))) => {
                    let op = *op;
                    self.at += 1;
                    op
                }
                _ if self.goes_on() => '*',
                _ => return Ok(left),
            };
            left = Math::Op(op, Box::new([left, self.signed()?]));
        }
    }

    /// Whether something begins here that can be a factor.
    fn begins(&self) -> bool {
        let known = matches!(
            self.now(),
            Some(Token::Num(..) | Token::Name(_) | Token::Sign('(' | '√'))
        );
        known || (self.is('|') && !self.in_bars)
    }

    /// Whether something follows that is multiplied without a sign, as in `2x`. A number comes
    /// first there, and `10 000` or `x2` would be something else.
    fn goes_on(&self) -> bool {
        self.begins() && !matches!(self.now(), Some(Token::Num(..)))
    }

    fn signed(&mut self) -> Result<Math, String> {
        if self.take('-') {
            return Ok(Math::Neg(Box::new(self.signed()?)));
        }
        self.take('+');
        self.power()
    }

    fn power(&mut self) -> Result<Math, String> {
        let base = self.single()?;
        self.raised(base)
    }

    fn raised(&mut self, base: Math) -> Result<Math, String> {
        match self.take('^') {
            true => Ok(Math::Op('^', Box::new([base, self.signed()?]))),
            false => Ok(base),
        }
    }

    fn single(&mut self) -> Result<Math, String> {
        let Some(token) = self.now().cloned() else {
            return Err("Something is missing at the end.".into());
        };
        self.at += 1;
        let mut math = match token {
            Token::Num(n, _) => Math::Num(n),
            Token::Sign('(') => self.closed(')')?,
            Token::Sign('|') => {
                let inside = self.closed('|')?;
                Math::Call(find("abs").expect("abs"), vec![inside])
            }
            Token::Sign('√') => {
                // The root of 2x² ends before the x. What is in parentheses ends with these.
                let inside = match self.take('(') {
                    true => self.closed(')')?,
                    false => self.signed()?,
                };
                Math::Call(find("sqrt").expect("sqrt"), vec![inside])
            }
            Token::Name(name) => self.name(&name)?,
            token => return Err(format!("Something is missing before {}.", token.text())),
        };
        loop {
            if let Some(Token::Raised(n, _)) = self.now() {
                math = Math::Op('^', Box::new([math, Math::Num(*n)]));
                self.at += 1;
            } else if !self.take('!') {
                return Ok(math);
            } else if self.is('!') {
                return Err("“!!” has a meaning of its own. For (x!)! type parentheses.".into());
            } else {
                math = Math::Call(find("fact").expect("fact"), vec![math]);
            }
        }
    }

    fn closed(&mut self, end: char) -> Result<Math, String> {
        let outside = std::mem::replace(&mut self.in_bars, end == '|');
        let inside = self.sum()?;
        self.in_bars = outside;
        match self.take(end) {
            true => Ok(inside),
            false => Err(format!("A “{end}” is missing.")),
        }
    }

    fn name(&mut self, name: &str) -> Result<Math, String> {
        let lower = name.to_lowercase();
        match lower.as_str() {
            "x" => return Ok(Math::X),
            "e" => return Ok(Math::Num(E)),
            "pi" | "π" => return Ok(Math::Num(PI)),
            "tau" | "τ" => return Ok(Math::Num(TAU)),
            _ => {}
        }
        let Some((known, base)) = named(name) else {
            return Err(match lower.chars().count() {
                1 => format!("“{name}” isn’t known. The variable is x."),
                _ => format!("“{name}” isn’t a function that Tables knows."),
            });
        };
        // sin²(x) is the square of the sine, but sin⁻¹(x) is the arc sine.
        let mut exponent = None;
        if let Some(Token::Raised(n, _)) = self.now() {
            exponent = Some(Math::Num(*n));
            self.at += 1;
        } else if self.take('^') {
            exponent = Some(self.signed()?);
        }
        let mut known = known;
        let inverse = [Math::Num(-1.0), Math::Neg(Box::new(Math::Num(1.0)))];
        if exponent.as_ref().is_some_and(|n| inverse.contains(n)) {
            let name = known.name;
            let Some(inverse) = find(&format!("a{name}")) else {
                return Err(format!(
                    "{name}^-1 isn’t known. Type 1/{name}(x) for a fraction."
                ));
            };
            (known, exponent) = (inverse, None);
        }
        let mut args = vec![];
        if self.take('(') {
            let outside = std::mem::replace(&mut self.in_bars, false);
            args.push(self.sum()?);
            while self.take(',') {
                args.push(self.sum()?);
            }
            self.in_bars = outside;
            if !self.take(')') {
                return Err("A “)” is missing.".into());
            }
        } else {
            args.push(self.argument(known)?);
        }
        args.extend(base.filter(|_| args.len() == 1).map(Math::Num));
        if !known.args.contains(&args.len()) {
            let (least, most) = (known.args.start(), known.args.end());
            let count = match args.len() < *least {
                true => format!("{least} values"),
                false if *most == 1 => "one value".into(),
                false => format!("{most} values"),
            };
            return Err(format!("{} takes {count}.", known.name));
        }
        let call = Math::Call(known, args);
        Ok(match exponent {
            Some(exponent) => Math::Op('^', Box::new([call, exponent])),
            None => call,
        })
    }

    /// What a function without parentheses is about: all of `2x` in `sin 2x cos x`.
    fn argument(&mut self, known: &Known) -> Result<Math, String> {
        if !self.begins() && !self.is('-') && !self.is('|') {
            return Err(format!("{} of what? Type {}(x).", known.name, known.name));
        }
        let mut left = self.signed()?;
        while self.goes_on() {
            let ends = match self.now() {
                Some(Token::Name(name)) => named(name).is_some(),
                Some(Token::Sign('√')) => !left.is_constant(),
                _ => false,
            };
            if ends {
                break;
            }
            left = Math::Op('*', Box::new([left, self.power()?]));
        }
        Ok(left)
    }
}

#[cfg(test)]
mod tests {
    use super::super::trace::{heights, pieces};
    use super::*;

    /// A function, a place, and its value there.
    const VALUES: &str = "
        x^2 @ -3 = 9
        -x^2 @ 3 = -9
        2^3^2 @ 0 = 512
        2^-x^2 @ 1 = 0.5
        y = 2x + 1 @ 3 = 7
        f(x) = 2(x+1)(x-1) @ 3 = 16
        =1/2x @ 4 = 2
        x²−x³ @ 2 = -4
        3x · 2 ÷ 6 @ 5 = 5
        |x-5|x @ 2 = 6
        sin(x)^2 + cos²(x) @ 0.7 = 1
        sin 2x cos x - sin(2x)*cos(x) @ 0.5 = 0
        2 sin^-1(x) / pi @ 1 = 1
        sin^2 x - (sin x)^2 @ 1 = 0
        2pi x / tau @ 3 = 3
        π/(pi) @ 0 = 1
        e^x - exp(x) @ 1 = 0
        ln e @ 0 = 1
        log(1000) + log(8; 2) + log2 x @ 4 = 8
        2e3 + 2e - 2e^x @ 1 = 2000
        sinh^-1(sinh x) @ 3 = 3
        √x + √(x+7) @ 9 = 7
        X^(1/3) @ -8 = -2
        x^(2/3) + x^(-1/3) @ -8 = 3.5
        2|x-1| @ -3 = 8
        |x - (2|x|)| |x| @ -3 = 27
        sin x log2(x) - sin(x) log(x, 2) @ 4 = 0
        max(0, sqrt(x)) @ -1 = NaN
        min(sqrt(x), 1) @ -1 = NaN
        min(1, 1/x) @ 0 = NaN
        atan(1/x) @ 0 = NaN
        atan(csc x) @ 0 = NaN
        atan(ln x) @ 0 = NaN
        atan(x^-1) @ 0 = NaN
        atan(atanh x) @ 1 = NaN
        atanh x @ -0.9999999999999999 = -18.714973875118524
        sqrt(x)^0 @ -1 = NaN
        1^sqrt(x) @ -1 = NaN
        log(8, x) @ 0 = NaN
        log(8, x) @ 1 = NaN
        atanh(tanh x) + log(100) + log(8, 2) @ 0.5 = 5.5
        atan(e^x) + 1/(1 + e^x) @ 1000 = 1.5707963267948966
        x²² + x⁰ @ 2 = 4194305
        x²! + x²^2 + 2^x² @ 3 = 363473
        sin⁻¹(x) - asin(x) + x⁻¹ @ 0.5 = 2
        cot^-1(x) + arcsec(1) + csc⁻¹(1) - pi/2 @ 1 = 0.7853981633974483
        √4x + √(x)² + √x² @ 9 = 36
        sin 2√x - sin(2 sqrt x) + sin x √x - √x sin(x) @ 3 = 0
        sin -2√x + sin(2√x) + sin 2π√x - sin(2π sqrt(x)) @ 3 = 0
        2e-3x + 2E+3 @ 1000 = 2002
        x^(1/17) @ -131072 = -2
        x! @ 5 = 120
        max(x, 3, -x) @ -7 = 7
        mod(x, 3) @ -1 = 2
        {x+1}[x-1] @ 3 = 8
        ln x @ -1 = NaN
        sqrt(x) @ -1 = NaN
        x^0.5 @ -4 = NaN
        0/x @ 0 = NaN";

    #[test]
    fn functions_are_read_as_in_math() {
        for line in VALUES.trim().lines() {
            let (text, rest) = line.trim().split_once(" @ ").unwrap();
            let (x, expected) = rest.split_once(" = ").unwrap();
            let [x, expected] = [x, expected].map(|n| n.parse::<f64>().unwrap());
            let found = Math::read(text).unwrap_or_else(|e| panic!("{text}: {e}"));
            let found = found.at(x);
            let same = (found - expected).abs() < 1e-9 || found.is_nan() && expected.is_nan();
            assert!(same, "{text} at {x} is {found}");
        }
        // Deep enough for anyone, and no deeper than the stack.
        let deep = format!("{}x{}", "(".repeat(249), ")".repeat(249));
        assert_eq!(Math::read(&deep).unwrap().at(2.0), 2.0);
        assert_eq!(
            Math::read("log(x) + log2(8) + ln e").unwrap().at(1000.0),
            7.0
        );
    }

    #[test]
    fn what_is_wrong_with_a_function_is_said() {
        let mistakes = "
             # such as sin(x)
            y = # such as sin(x)
            2x + # missing at the end
            (x + 1 # A “)” is missing
            x + 1) # “)” doesn’t fit here
            sin # sin of what? Type sin(x).
            a x # The variable is x
            sinus(x) # “sinus” isn’t a function
            sin(x, 2) # sin takes one value
            mod(x) # mod takes 2 values
            1.2.3 # “1.2.3” isn’t a number
            x $ 2 # “$” isn’t part of a function
            * x # missing before “*”
            ² # missing before “²”
            x²⁻ # “²⁻” isn’t a power
            10 000x # “000” doesn’t fit here
            x2 # “2” doesn’t fit here
            3!! # has a meaning of its own
            ln^-1(x) # Type 1/ln(x)
            x^2 = 4 # “=” doesn’t fit here";
        for line in mistakes.lines().skip(1) {
            let (text, says) = line.split_once(" # ").unwrap();
            let error = Math::read(text).unwrap_err();
            assert!(error.contains(says), "{text}: {error}");
        }
        assert!(
            Math::read(&"(".repeat(501))
                .unwrap_err()
                .contains("too long")
        );
    }
    #[test]
    fn domains_and_turning_points() {
        let cases = "x-x|-2|3|-5|5|whole; x^2|-2|3|0|9|whole; x^3|-2|3|-8|27|whole; x^(1/3)|-8|-1|-2|-1|whole; x^(2/3)|-8|1|0|4|whole; x^(-1/3)|-8|-1|-1|-0.5|whole; x^0.5|-1|4|0|2|part; x^0.5|-4|-1|inf|-inf|none; (x+2)^x|0|1|1|3|whole; 0^x|1|2|0|0|whole; 0^x|-2|-1|-inf|inf|part; 0^x|-1|1|-inf|inf|part; 2^x|-2|3|0.25|8|whole; 1/x|-1|1|-inf|inf|part; x/0|-1|1|inf|-inf|none; sin(x)|-4|4|-1|1|whole; cos(x)|0|7|-1|1|whole; tan(x)|1|2|-inf|inf|part; cot(x)|-1|1|-inf|inf|part; sec(x)|1|2|-inf|inf|part; csc(x)|-1|1|-inf|inf|part; asin(x)|-2|2|-1.5707963267948966|1.5707963267948966|part; acos(x)|-1|1|0|3.141592653589793|whole; asec(x)|-0.5|0.5|inf|-inf|none; acsc(x)|2|4|0.25268025514207865|0.5235987755982989|whole; sinh(x)|0|1|0|1.1752011936438014|whole; cosh(x)|-1|1|1|1.5430806348152437|whole; acosh(x)|0|1|0|0|part; atanh(x)|-1|1|-inf|inf|part; ln(x)|-1|0|inf|-inf|none; ln(x)|0|1|-inf|0|part; log(x,0.5)|1|4|-2|0|whole; log(8,x)|0.5|2|-inf|inf|part; log(8,1)|0|1|inf|-inf|none; sqrt(x)|-1|4|0|2|part; cbrt(x)|-8|8|-2|2|whole; abs(x)|-2|3|0|3|whole; sign(x)|-1|1|-1|1|part; floor(x)|0.1|0.9|0|0|whole; ceil(x)|0|1|0|1|part; round(x)|-0.6|0.6|-1|1|part; mod(x,3)|0.1|0.9|0.1|0.9|whole; min(x,1)|-2|3|-2|1|whole; max(x,1)|-2|3|1|3|whole; x!|1.1|1.9|inf|-inf|none; x!|0|4|1|24|part; x^floor(x)|-2|-1.5|0.25|0.4444444444444444|whole; exp(x)-exp(x)|700|1000|-inf|inf|part; exp(x)*(x-900)|800|1000|-inf|inf|part";
        for row in cases.split(';').map(str::trim) {
            let v: Vec<_> = row.split('|').map(str::trim).collect();
            let nums: Vec<f64> = v[1..5].iter().map(|n| n.parse().unwrap()).collect();
            let r = Math::read(v[0]).unwrap().over([nums[0], nums[1]]);
            for (found, expected) in [(r.low, nums[2]), (r.high, nums[3])] {
                let near = (found - expected).abs() < 1e-12 * expected.abs().max(1.0);
                assert!(found == expected || near, "{row}: {r:?}");
            }
            assert_eq!(r.whole, v[5] == "whole", "{row}");
            assert_eq!(r.none, v[5] == "none", "{row}");
        }
    }
    fn pick(seed: &mut u64, n: usize) -> usize {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        (*seed >> 32) as usize % n
    }
    fn call(k: &Known, a: &str, b: &str) -> String {
        match k.args.contains(&2) {
            true => format!("{}({a},{b})", k.name),
            false => format!("{}({a})", k.name),
        }
    }
    #[test]
    fn random_bounds_enclose_every_sample() {
        let mut seed = 731u64;
        for i in 0..300 {
            let mut text = String::from("x");
            for _ in 0..3 {
                let atom =
                    ["x", "-2", "-1", "0", "0.5", "1/3", "2/3", "2", "3"][pick(&mut seed, 9)];
                text = match pick(&mut seed, 8) {
                    0 => format!("-({text})"),
                    n @ 1..=5 => format!("({text}){}({atom})", ['+', '-', '*', '/', '^'][n - 1]),
                    _ => call(&KNOWN[pick(&mut seed, KNOWN.len())], &text, atom),
                };
            }
            text = call(&KNOWN[i % KNOWN.len()], &text, "x");
            let math = Math::read(&text).unwrap();
            let low = pick(&mut seed, 101) as f64 / 10.0 - 5.0;
            let high = low + pick(&mut seed, 81) as f64 / 10.0;
            let r = math.over([low, high]);
            for j in 0..=32 {
                let x = low + (high - low) * j as f64 / 32.0;
                let x = if j == 32 { high } else { x };
                let y = math.at(x);
                let inside = y.is_nan() && !r.whole || !r.none && y >= r.low && y <= r.high;
                assert!(inside, "{text}: {r:?} at {x}: {y}");
            }
        }
    }
    const RANGE: [f64; 2] = [-10.0, 10.0];
    const EVERYDAY: &str = "x+1; x^2-4; x^3-3x; sin(x); x sin(x); sin(x)^2+cos(x)^2-1; e^x; e^(-x^2/2); 1/(1+x^2); 1/(1+e^(-x)); 2^x; atan(x); cbrt(x-4); |x-4|^0.1; x^(2/3); sqrt(x^2+1); ln(x^2+1); max(x,0); 100000+x; x/10^6; 7; 0; |sin(x)|; sqrt(|x|); 5sin(x)/(2+cos(x)); x^2 e^(-x); |x|^0.1; atan(10^14(x-1.3))";
    fn draw(text: &str, columns: usize) -> Vec<Vec<[f64; 2]>> {
        let math = Math::read(text).unwrap();
        pieces(&math, RANGE, columns, [-100.0, 100.0], 0.0005)
    }
    fn extrema(lines: &[Vec<[f64; 2]>], x: [f64; 2]) -> [f64; 2] {
        lines
            .iter()
            .flatten()
            .filter(|p| p[0] >= x[0] - 1e-12 && p[0] <= x[1] + 1e-12)
            .fold([INF, -INF], |r, p| [r[0].min(p[1]), r[1].max(p[1])])
    }
    #[test]
    fn connected_functions_and_jumps() {
        for text in EVERYDAY.split(';') {
            assert_eq!(draw(text.trim(), 400).len(), 1, "{text}");
        }
        let identity = draw("cosh(x)^2-sinh(x)^2", 400);
        let flat = identity.iter().flatten().all(|p| (p[1] - 1.0).abs() < 1e-6);
        assert!(flat, "Unattained bounds must not become curve points.");
        let wave = extrema(&draw("10(cos(125x)-cos(125x+0.1))", 400), [0.0, 0.05]);
        assert!(wave[0] < -0.999 && wave[1] > 0.999, "{wave:?}");
        let signal = Math::read("sin(2048*pi*x)").unwrap();
        for (x, columns) in [([0.0, 0.5], 1), ([0.0, 6000.0], 400)] {
            let aliased = pieces(&signal, x, columns, [-1.0, 1.0], 0.0005);
            let band = extrema(&aliased, x);
            assert!(band[0] < -0.999 && band[1] > 0.999, "{band:?}");
        }
        let oscillating = draw("sin(1/x)", 512);
        assert!(!oscillating.is_empty());
        let reciprocal = Math::read("sin(1/x)").unwrap();
        let overflowing = pieces(&reciprocal, [1e-310, 2e-310], 1, [-1.0, 1.0], 0.0005);
        assert!(overflowing.is_empty());
        let sinc = Math::read("sin(x)/x").unwrap();
        assert_eq!(
            pieces(&sinc, [-1.0, 1.0], 512, [-1.0, 1.0], 0.0005).len(),
            2
        );
        let sinc = Math::read("sin(800*pi*x)/(800*pi*x)").unwrap();
        let fast = pieces(&sinc, [0.0, 1.0], 400, [-1.0, 1.0], 0.0005);
        assert!(extrema(&fast, [0.0, 1.0])[0] < -0.21);
        let sinc = Math::read("sin(12000*pi*x)/(12000*pi*x)").unwrap();
        let wide = pieces(&sinc, RANGE, 400, [-1.0, 1.0], 0.0005);
        assert!(extrema(&wide, RANGE)[0] < -0.21);
        for text in "sign(x);floor(x);tan(x);1/x;1/(x-3.456);(x^2-1)/(x-1)".split(';') {
            let math = Math::read(text).unwrap();
            let lines = draw(text, 400);
            assert!(lines.len() > 1, "{text}");
            for line in lines {
                let clipped = line.iter().all(|p| p[1].is_finite() && p[1].abs() <= 112.0);
                assert!(clipped, "{text}");
                let x = [line[0][0], line.last().unwrap()[0]];
                assert!(math.over(x).whole, "{text} crosses a gap at {x:?}");
            }
        }
    }
    #[test]
    fn fast_waves_narrow_peaks_and_cusps_are_present() {
        for text in "sin(125x);sin(1000x);exp(-900(x-0.013)^2);|x-2.5|^(1/3)".split(';') {
            for columns in [396, 400] {
                let lines = draw(text, columns);
                assert_eq!(lines.len(), 1, "{text}");
                let ys = extrema(&lines, RANGE);
                assert!(ys[1] > 0.999, "{text}");
                if text.starts_with("sin") {
                    assert!(ys[0] < -0.999, "{text}");
                } else if text.starts_with('|') {
                    assert_eq!(ys[0], 0.0, "{text}");
                }
            }
        }
        let lines = draw("sin(1000x)", 600);
        for i in 0..600 {
            let ys = extrema(
                &lines,
                [-10.0 + i as f64 / 30.0, -10.0 + (i + 1) as f64 / 30.0],
            );
            assert!(ys[0] < -0.999 && ys[1] > 0.999, "column {i}: {ys:?}");
        }
    }
    #[test]
    fn domain_ends_and_isolated_values_are_kept() {
        let lines = draw("sqrt(4-x^2)", 400);
        assert_eq!(lines.len(), 1);
        assert_eq!(draw("sqrt(x^2-4)", 400).len(), 2);
        assert!((lines[0][0][0] + 2.0).abs() < 0.001);
        assert!((lines.last().unwrap().last().unwrap()[0] - 2.0).abs() < 0.001);
        let lines = draw("ln(x)", 400);
        assert!(lines[0][0][1] <= -100.0);
        assert!(lines[0][0][0] > 0.0 && lines[0][0][0] < 0.001);
        assert_eq!(lines.last().unwrap().last().unwrap()[0], 10.0);
        let log = Math::read("log(x)").unwrap();
        let negative = pieces(&log, RANGE, 400, [-10.0, -5.0], 0.0005);
        assert!(negative[0][0][0] < 1e-10 && negative[0][0][1] <= -10.0);
        let reciprocal = Math::read("log(1/x)").unwrap();
        let positive = pieces(&reciprocal, RANGE, 400, [5.0, 10.0], 0.0005);
        assert!(positive.iter().flatten().any(|p| p[1] >= 10.0));
        let decibels = Math::read("max(-100,10*log(x))").unwrap();
        let bounded = pieces(&decibels, [0.0, 1.0], 400, [-100.0, 0.0], 0.0005);
        assert!(bounded.iter().flatten().any(|p| p[1] <= -99.999));
        for (text, p) in [
            ("sign(x-1.3)", [1.3, 0.0]),
            ("floor(x)+ceil(x)", [2.0, 4.0]),
        ] {
            let isolated = draw(text, 396).iter().any(|line| line.as_slice() == [p]);
            assert!(isolated, "{text}");
        }
    }
    fn automatic(text: &str, aspect: f64) -> [f64; 2] {
        let functions: Vec<_> = text
            .split(';')
            .map(|s| Math::read(s.trim()).unwrap())
            .collect();
        heights(&functions, RANGE, 400, aspect)
    }
    fn height_near(found: [f64; 2], expected: [f64; 2]) {
        for (a, b) in found.into_iter().zip(expected) {
            assert!(
                (a - b).abs() < 1e-8 * b.abs().max(1.0),
                "{found:?} != {expected:?}"
            );
        }
    }
    #[test]
    fn automatic_heights_fit_whole_functions_and_bounded_jumps() {
        for (text, low, high) in [
            ("x^2", -6.0, 106.0),
            ("sin(x)", -1.12, 1.12),
            ("3x-4", -37.6, 29.6),
            ("exp(x)", -0.06 * 10f64.exp(), 1.06 * 10f64.exp()),
            ("floor(x)", -11.2, 11.2),
            ("20sign(x)", -22.4, 22.4),
            ("|x|/x", -1.12, 1.12),
            ("100000+x", 99988.8, 100011.2),
        ] {
            height_near(automatic(text, 2.0 / 3.0), [low, high]);
        }
    }
    #[test]
    fn automatic_heights_use_samples_or_the_equal_scale_window() {
        for text in ["1/x", "tan(x)", "1/(sqrt(x)-1)"] {
            height_near(automatic(text, 2.0 / 3.0), [-7.504, 7.504]);
        }
        height_near(automatic("1/(3x-8.7)", 2.0 / 3.0), [-7.4686666667, 7.502]);
        height_near(automatic("1/x^2", 2.0 / 3.0), [-0.402, 7.102]);
        height_near(
            automatic("sqrt(x)", 2.0 / 3.0),
            [-0.06 * 10f64.sqrt(), 1.06 * 10f64.sqrt()],
        );
        height_near(automatic("(x^2-1)/(x-1)", 2.0), [-10.2, 12.2]);
        let log = automatic("ln(x)", 2.0 / 3.0);
        assert!(log[0] < -3.0 && log[0] > -3.5 && log[1] > 2.3 && log[1] < 3.0);
        let sinc = automatic("sin(pi*x)/(pi*x)", 2.0 / 3.0);
        assert!(sinc[0] < -0.22 && sinc[0] > -0.4 && sinc[1] > 1.0 && sinc[1] < 1.3);
        height_near(automatic("asin(3x)", 2.0 / 3.0), [-0.56 * PI, 0.56 * PI]);
        for text in ["asin(3(x-3))", "asin(-3(x-3))"] {
            let range = automatic(text, 2.0 / 3.0);
            assert!(
                range[0] <= -PI / 2.0 && range[1] >= PI / 2.0,
                "{text}: {range:?}"
            );
        }
        let decimal = Math::read("asin(1.4(x-3))").unwrap();
        let range = heights(&[decimal], RANGE, 360, 2.0 / 3.0);
        assert!(range[0] <= -PI / 2.0 && range[1] >= PI / 2.0, "{range:?}");
        let wide = Math::read("1/(10x)").unwrap();
        height_near(heights(&[wide], RANGE, 1200, 2.0 / 3.0), [-6.72, 6.72]);
    }
    #[test]
    fn automatic_heights_keep_each_function_constants_and_empty_plots() {
        height_near(
            automatic("sin(x);20+sqrt(1-x^2)", 2.0 / 3.0),
            [-2.32, 22.32],
        );
        height_near(automatic("1/x", 1.0), [-11.2, 11.2]);
        height_near(automatic("sin(x);sqrt(-1)", 2.0 / 3.0), [-1.12, 1.12]);
        let constant = automatic("7", 2.0 / 3.0);
        assert!(constant[0] > 6.0 && constant[0] < 7.0 && constant[1] > 7.0 && constant[1] < 8.0);
        for text in ["0*x+7", "sin(0*x)+7"] {
            height_near(automatic(text, 2.0 / 3.0), constant);
        }
        for text in [
            "exp(0*x)-1",
            "0*x+1-1",
            "cos(0*x)-1",
            "1.00^x-1",
            "1^(2x)-1",
        ] {
            height_near(automatic(text, 2.0 / 3.0), automatic("0", 2.0 / 3.0));
        }
        height_near(automatic("cos(800*pi*x)", 2.0 / 3.0), [-1.12, 1.12]);
        assert_eq!(automatic("sqrt(-1)", 2.0 / 3.0), [-1.0, 1.0]);
        assert_eq!(heights(&[], RANGE, 400, 2.0 / 3.0), [-1.0, 1.0]);
    }
}
