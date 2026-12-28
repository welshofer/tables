use super::{Known, Math, PI, TAU, factorial, power};
pub(super) const INF: f64 = f64::INFINITY;
/// Encloses all defined values; `whole` also certifies continuity.
#[derive(Clone, Copy, Debug)]
pub struct Over {
    pub low: f64,
    pub high: f64,
    pub whole: bool,
    pub none: bool,
}
impl Over {
    fn exact(low: f64, high: f64, whole: bool) -> Self {
        Self {
            low,
            high,
            whole,
            none: false,
        }
    }
    fn empty() -> Self {
        let mut out = Self::exact(INF, -INF, false);
        out.none = true;
        out
    }
    fn point(n: f64) -> Self {
        n.is_nan()
            .then(Self::empty)
            .unwrap_or(Self::exact(n, n, true))
    }
    fn range(mut low: f64, mut high: f64, whole: bool) -> Self {
        if low.is_nan() || high.is_nan() {
            return Self::exact(-INF, INF, false);
        }
        // Zero is exact at these endpoints. Keep closed domains closed.
        for _ in 0..4 {
            if low.is_finite() && low != 0.0 {
                low = low.next_down();
            }
            if high.is_finite() && high != 0.0 {
                high = high.next_up();
            }
        }
        Self::exact(low, high, whole)
    }
    fn crosses(self, n: f64) -> bool {
        self.low <= n && self.high >= n
    }
    fn op(self, op: char, b: Self) -> Self {
        if self.none || b.none {
            return Self::empty();
        }
        let infinite = |a: Self| !a.low.is_finite() || !a.high.is_finite();
        match op {
            '/' if b.low == 0.0 && b.high == 0.0 => Self::empty(),
            '/' if b.crosses(0.0) => Self::exact(-INF, INF, false),
            '*' if (self.crosses(0.0) && infinite(b)) || (b.crosses(0.0) && infinite(self)) => {
                Self::exact(-INF, INF, false)
            }
            _ => corners(self, b, |a, b| match op {
                '+' => a + b,
                '-' => a - b,
                '/' => a / b,
                _ => a * b,
            }),
        }
    }
}
fn corners(a: Over, b: Over, f: impl Fn(f64, f64) -> f64) -> Over {
    let values = [a.low, a.high].map(|x| [f(x, b.low), f(x, b.high)]);
    let values = values.into_iter().flatten();
    if values.clone().any(f64::is_nan) {
        return Over::exact(-INF, INF, false);
    }
    let low = values.clone().fold(INF, f64::min);
    let high = values.fold(-INF, f64::max);
    Over::range(low, high, a.whole && b.whole)
}
pub(super) fn mono(a: Over, domain: [f64; 2], of: impl Fn(f64) -> f64) -> Over {
    let (left, right) = (a.low.max(domain[0]), a.high.min(domain[1]));
    let (l, r) = (of(left), of(right));
    if left > right || (left == right && l.is_nan()) {
        return Over::empty();
    }
    let whole = a.whole && left == a.low && right == a.high && !l.is_nan() && !r.is_nan();
    let l = if l.is_nan() { -INF } else { l };
    let r = if r.is_nan() { INF } else { r };
    Over::range(l.min(r), l.max(r), whole)
}
fn phase(a: Over, start: f64, period: f64) -> bool {
    !a.low.is_finite()
        || !a.high.is_finite()
        || a.low.abs().max(a.high.abs()) > 1e12
        || ((a.low - start) / period).next_down().ceil()
            <= ((a.high - start) / period).next_up().floor()
}
pub(super) fn wave(a: Over, cos: bool) -> Over {
    let f = |x: f64| if cos { x.cos() } else { x.sin() };
    let (l, r) = (f(a.low), f(a.high));
    let start = if cos { 0.0 } else { PI / 2.0 };
    let bottom = phase(a, start + PI, TAU);
    let low = if bottom { -1.0 } else { l.min(r) };
    let high = if phase(a, start, TAU) { 1.0 } else { l.max(r) };
    let whole = a.whole && a.low.is_finite() && a.high.is_finite();
    let mut out = Over::range(low, high, whole);
    out.low = out.low.max(-1.0);
    out.high = out.high.min(1.0);
    out
}
fn raised(mut a: Over, b: Over, exponent: Option<f64>) -> Over {
    if a.none || b.none {
        return Over::empty();
    }
    if exponent == Some(0.0) {
        return Over::exact(1.0, 1.0, a.whole && b.whole);
    }
    let Some(e) = exponent else {
        if a.low < 0.0 || (a.low == 0.0 && b.low <= 0.0) {
            return Over::exact(-INF, INF, false);
        }
        return corners(a, b, power);
    };
    if !e.is_finite() {
        return Over::exact(-INF, INF, false);
    }
    let negative = power(-1.0, e);
    if negative.is_nan() {
        if a.high < 0.0 || (a.high == 0.0 && e < 0.0) {
            return Over::empty();
        }
        a.whole &= a.low >= 0.0;
        a.low = a.low.max(0.0);
    }
    if e < 0.0 && a.crosses(0.0) {
        return if negative >= 0.0 || a.low >= 0.0 {
            Over::range(0.0, f64::INFINITY, false)
        } else {
            Over::exact(-INF, INF, false)
        };
    }
    let (l, r) = (power(a.low, e), power(a.high, e));
    let zero = e > 0.0 && negative >= 0.0 && a.crosses(0.0);
    let low = if zero { 0.0 } else { l.min(r) };
    let mut out = Over::range(low, l.max(r), a.whole && b.whole);
    let top = a.low.abs().max(a.high.abs());
    if e == 2.0 && top.fract() == 0.0 && top <= 67_108_864.0 {
        out.high = top * top;
    }
    let bottom = a.low.abs().min(a.high.abs());
    if e == 2.0 && !a.crosses(0.0) && bottom.fract() == 0.0 && bottom <= 67_108_864.0 {
        out.low = bottom * bottom;
    }
    if negative >= 0.0 || a.low >= 0.0 {
        out.low = out.low.max(0.0);
    }
    out
}
fn fixed(args: &[Over]) -> bool {
    args.iter().all(|a| a.whole && a.low == a.high)
}
fn run(known: &Known, args: &[Over], jumps: bool) -> Over {
    if jumps && fixed(args) {
        let values: Vec<_> = args.iter().map(|a| a.low).collect();
        return Over::point((known.of)(&values));
    }
    let empty = args.iter().find(|a| a.none).copied();
    let mut out = empty.unwrap_or_else(|| (known.rule)(args));
    if jumps
        && matches!(known.name, "sign" | "floor" | "ceil" | "round")
        && args.iter().all(|a| a.whole)
        && !out.none
        && out.low.is_finite()
        && out.high.is_finite()
    {
        out.whole = true;
    }
    out
}
pub(super) fn pole(a: Over, start: f64, f: impl Fn(f64) -> f64) -> Over {
    if phase(a, start, PI) {
        Over::exact(-INF, INF, false)
    } else {
        Over::range(f(a.low).min(f(a.high)), f(a.low).max(f(a.high)), a.whole)
    }
}
pub(super) fn reciprocal(a: Over, cos: bool) -> Over {
    if phase(a, if cos { PI / 2.0 } else { 0.0 }, PI) {
        Over::exact(-INF, INF, false)
    } else {
        Over::point(1.0).op('/', wave(a, cos))
    }
}
pub(super) fn inverse(a: Over, f: impl Fn(f64) -> f64) -> Over {
    if a.low > -1.0 && a.high < 1.0 {
        return Over::empty();
    }
    mono(Over::point(1.0).op('/', a), [-1.0, 1.0], f)
}
pub(super) fn bowl(a: Over, f: impl Fn(f64) -> f64) -> Over {
    let ends = f(a.low).min(f(a.high));
    let low = if a.crosses(0.0) { f(0.0) } else { ends };
    let mut out = Over::range(low, f(a.low).max(f(a.high)), a.whole);
    out.low = out.low.max(f(0.0));
    out
}
pub(super) fn logs(a: &[Over], default: f64) -> Over {
    let base = a.get(1).copied().unwrap_or(Over::point(default));
    let ln = |n| super::log(n, std::f64::consts::E);
    mono(a[0], [0.0, INF], ln).op('/', mono(base, [0.0, INF], ln))
}
pub(super) fn step(a: Over, f: impl Fn(f64) -> f64) -> Over {
    let (low, high) = (f(a.low), f(a.high));
    Over::exact(low, high, a.whole && low == high && low.is_finite())
}
pub(super) fn modulo(a: &[Over]) -> Over {
    let q = a[0].op('/', a[1]);
    if q.none {
        return q;
    }
    a[0].op('-', a[1].op('*', step(q, f64::floor)))
}
pub(super) fn pick(a: &[Over], f: fn(f64, f64) -> f64) -> Over {
    let low = a.iter().map(|a| a.low).fold(a[0].low, f);
    let high = a.iter().map(|a| a.high).fold(a[0].high, f);
    Over::exact(low, high, a.iter().all(|a| a.whole))
}
pub(super) fn fact(a: Over) -> Over {
    let (low, high) = (a.low.max(0.0).ceil(), a.high.floor());
    if low > high {
        Over::empty()
    } else {
        Over::range(factorial(low), factorial(high), a.whole && a.low == a.high)
    }
}
impl Math {
    pub fn over(&self, x: [f64; 2]) -> Over {
        self.bound(x, false)
    }
    // Fitting may include bounded jumps; drawing still requires continuity.
    pub(in crate::engine) fn fitting(&self, x: [f64; 2]) -> Over {
        self.bound(x, true)
    }
    fn bound(&self, x: [f64; 2], jumps: bool) -> Over {
        if x.iter().any(|n| n.is_nan()) || x[0] > x[1] {
            return Over::empty();
        }
        if x[0] == x[1] || self.is_constant() {
            return Over::point(self.at(x[0]));
        }
        match self {
            Self::Num(n) => Over::point(*n),
            Self::X => Over::exact(x[0], x[1], x.iter().all(|n| n.is_finite())),
            Self::Neg(a) => {
                let mut a = a.bound(x, jumps);
                (a.low, a.high) = (-a.high, -a.low);
                a
            }
            Self::Op(op, sides) => {
                let (a, b) = (sides[0].bound(x, jumps), sides[1].bound(x, jumps));
                if jumps
                    && *op == '^'
                    && a.whole
                    && a.low == 1.0
                    && a.high == 1.0
                    && b.whole
                    && b.low.is_finite()
                    && b.high.is_finite()
                {
                    return Over::point(1.0);
                }
                if jumps && fixed(&[a, b]) {
                    return Over::point(self.at(x[0]));
                }
                if matches!(op, '+' | '-' | '*' | '/') {
                    a.op(*op, b)
                } else {
                    raised(a, b, (b.whole && b.low == b.high).then_some(b.low))
                }
            }
            Self::Call(fun, args) if args.len() == 1 => run(fun, &[args[0].bound(x, jumps)], jumps),
            Self::Call(fun, args) => run(
                fun,
                &args.iter().map(|a| a.bound(x, jumps)).collect::<Vec<_>>(),
                jumps,
            ),
        }
    }
}
