//! Functions as people write them in math: `y = 2x² sin x`. A formula in a cell follows the rules
//! of spreadsheets, where `-2^2` is 4. Here a power comes first, two things side by side are
//! multiplied, and angles are in radians.

use std::f64::consts::{E, PI, TAU};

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
}

impl PartialEq for Known {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

macro_rules! known {
    ($($name:literal $args:expr => $of:expr;)*) => {
        &[$(Known { name: $name, args: $args, of: $of }),*]
    };
}

const KNOWN: &[Known] = known! {
    "sin" 1..=1 => |a| a[0].sin();
    "cos" 1..=1 => |a| a[0].cos();
    "tan" 1..=1 => |a| a[0].tan();
    "cot" 1..=1 => |a| ratio(1.0, a[0].tan());
    "sec" 1..=1 => |a| ratio(1.0, a[0].cos());
    "csc" 1..=1 => |a| ratio(1.0, a[0].sin());
    "asin" 1..=1 => |a| a[0].asin();
    "acos" 1..=1 => |a| a[0].acos();
    "atan" 1..=1 => |a| a[0].atan();
    "acot" 1..=1 => |a| PI / 2.0 - a[0].atan();
    "asec" 1..=1 => |a| ratio(1.0, a[0]).acos();
    "acsc" 1..=1 => |a| ratio(1.0, a[0]).asin();
    "sinh" 1..=1 => |a| a[0].sinh();
    "cosh" 1..=1 => |a| a[0].cosh();
    "tanh" 1..=1 => |a| a[0].tanh();
    "asinh" 1..=1 => |a| a[0].asinh();
    "acosh" 1..=1 => |a| a[0].acosh();
    "atanh" 1..=1 => |a| super::maths::atanh(a[0]);
    "exp" 1..=1 => |a| a[0].exp();
    "ln" 1..=1 => |a| log(a[0], E);
    "log" 1..=2 => |a| log(a[0], a.get(1).copied().unwrap_or(10.0));
    "sqrt" 1..=1 => |a| a[0].sqrt();
    "cbrt" 1..=1 => |a| a[0].cbrt();
    "abs" 1..=1 => |a| a[0].abs();
    "sign" 1..=1 => |a| if a[0] == 0.0 { 0.0 } else { a[0].signum() };
    "floor" 1..=1 => |a| a[0].floor();
    "ceil" 1..=1 => |a| a[0].ceil();
    "round" 1..=1 => |a| a[0].round();
    "mod" 2..=2 => |a| a[0] - a[1] * (a[0] / a[1]).floor();
    "min" 1..=9 => |a| a.iter().copied().fold(f64::INFINITY, f64::min);
    "max" 1..=9 => |a| a.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    "fact" 1..=1 => |a| factorial(a[0]);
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
}
