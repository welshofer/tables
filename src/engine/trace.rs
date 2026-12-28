use super::curve::{Math, Over};
use std::collections::VecDeque;
fn places(math: &Math, out: &mut Vec<f64>, fitting: bool) {
    if let Some([a, b]) = math.affine().filter(|a| a[0] != 0.0) {
        out.push(-b / a);
    }
    if fitting
        && let Math::Call(known, args) = math
        && matches!(known.name, "asin" | "acos" | "asec" | "acsc" | "acosh")
        && let Some([a, b]) = args.first().and_then(Math::affine).filter(|a| a[0] != 0.0)
    {
        for end in [-1.0, 1.0]
            .into_iter()
            .filter(|end| *end == 1.0 || known.name != "acosh")
        {
            let mut at = (end - b) / a;
            let up = (a * end < 0.0) == matches!(known.name, "asin" | "acos");
            for _ in 0..3 {
                out.push(at);
                if math.at(at).is_finite() {
                    break;
                }
                at -= (args[0].at(at) - end) / a;
                at = if up { at.next_up() } else { at.next_down() };
            }
        }
    }
    match math {
        Math::Neg(a) => places(a, out, fitting),
        Math::Op(_, sides) => sides.iter().for_each(|a| places(a, out, fitting)),
        Math::Call(_, args) => args.iter().for_each(|a| places(a, out, fitting)),
        _ => {}
    }
}
fn grid(math: &Math, x: [f64; 2], columns: usize, fitting: bool) -> Vec<f64> {
    let step = (x[1] - x[0]) / columns as f64;
    let mut points: Vec<_> = (0..columns).map(|i| x[0] + step * i as f64).collect();
    points.push(x[1]);
    places(math, &mut points, fitting);
    if x[1].floor() - x[0].ceil() <= 2048.0 {
        for i in 0..=(x[1].floor() - x[0].ceil()).max(-1.0) as i32 {
            points.push(x[0].ceil() + i as f64);
        }
    }
    points.retain(|n| n.is_finite() && *n >= x[0] && *n <= x[1]);
    points.sort_by(f64::total_cmp);
    points.dedup();
    points
}
fn point(math: &Math, x: f64, clip: [f64; 2]) -> [f64; 2] {
    [x, math.at(x).clamp(clip[0], clip[1])]
}
fn keep(best: &mut [[f64; 2]; 2], p: [f64; 2]) {
    if p[1] < best[0][1] {
        best[0] = p;
    }
    if p[1] > best[1][1] {
        best[1] = p;
    }
}
struct Trace<'a> {
    math: &'a Math,
    clip: [f64; 2],
    unseen: f64,
    todo: VecDeque<([f64; 2], Over, u8)>,
    cells: usize,
    width: f64,
    joined: bool,
    lines: Vec<Vec<[f64; 2]>>,
}
impl<'a> Trace<'a> {
    fn extent(&mut self, x: [f64; 2], over: Over, best: &mut [[f64; 2]; 2]) {
        let (clip, unseen) = (self.clip, self.unseen);
        self.todo.clear();
        self.todo.push_back((x, over, 0));
        let column = x;
        // Tiny domain tails must not consume a wider sibling's work.
        let count = ((x[1] - x[0]) / self.width * 512.0)
            .ceil()
            .clamp(16.0, 512.0) as usize;
        for i in 0..count {
            let Some((x, over, depth)) = self.todo.pop_front() else {
                break;
            };
            if over.none
                || (over.low.max(clip[0]) >= best[0][1] - unseen
                    && over.high.min(clip[1]) <= best[1][1] + unseen)
            {
                continue;
            }
            let mid = x[0] / 2.0 + x[1] / 2.0;
            keep(best, point(self.math, mid, clip));
            if depth >= 8 {
                // Hashed phases avoid a resonance with regular samples.
                let mut bits = (i as u64 + 1).wrapping_mul(0x9e3779b97f4a7c15);
                bits = (bits ^ (bits >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
                bits = (bits ^ (bits >> 27)).wrapping_mul(0x94d049bb133111eb);
                let part = (bits ^ (bits >> 31)) as f64 / u64::MAX as f64;
                let at = column[0] * (1.0 - part) + column[1] * part;
                keep(best, point(self.math, at, clip));
            }
            if depth == 16 || mid == x[0] || mid == x[1] {
                continue;
            }
            for span in [[x[0], mid], [mid, x[1]]] {
                self.todo.push_back((span, self.math.over(span), depth + 1));
            }
        }
    }
    fn cell(&mut self, x: [f64; 2], depth: usize) {
        let over = self.math.over(x);
        if self.cells == 0 && !over.whole {
            self.joined = false;
            return;
        }
        self.cells = self.cells.saturating_sub(1);
        if over.whole {
            let [left, right] = x.map(|x| point(self.math, x, self.clip));
            let mut best = [left; 2];
            keep(&mut best, right);
            self.extent(x, over, &mut best);
            let mut points = [left, best[0], best[1], right];
            points.sort_by(|a, b| a[0].total_cmp(&b[0]));
            if !self.joined {
                self.lines.push(Vec::new());
            }
            self.lines.last_mut().unwrap().extend(points);
            self.joined = true;
        } else {
            let mid = x[0] / 2.0 + x[1] / 2.0;
            let ends = x.map(|at| self.math.at(at));
            let tail = depth < 1100
                && ends.iter().any(|y| y.is_nan())
                && ends.iter().any(|y| y.is_finite())
                && over.high >= self.clip[0]
                && over.low <= self.clip[1];
            if !over.none && (depth < 10 || tail) && mid > x[0] && mid < x[1] {
                self.cell([x[0], mid], depth + 1);
                self.cell([mid, x[1]], depth + 1);
            } else {
                self.joined = false;
            }
        }
    }
}
pub fn pieces(
    math: &Math,
    x: [f64; 2],
    columns: usize,
    seen: [f64; 2],
    unseen: f64,
) -> Vec<Vec<[f64; 2]>> {
    if columns == 0
        || !x.iter().chain(&seen).all(|n| n.is_finite())
        || x[0] > x[1]
        || seen[0] > seen[1]
    {
        return Vec::new();
    }
    let margin = ((seen[1] - seen[0]) * 0.06).max(f64::MIN_POSITIVE);
    let clip = [seen[0] - margin, seen[1] + margin];
    let xs = grid(math, x, columns, false);
    let mut trace = Trace {
        math,
        clip,
        unseen: unseen.max(f64::MIN_POSITIVE),
        todo: VecDeque::new(),
        cells: 0,
        width: 1.0,
        joined: false,
        lines: Vec::new(),
    };
    for pair in xs.windows(2) {
        trace.cells = 4096;
        trace.width = pair[1] - pair[0];
        trace.cell([pair[0], pair[1]], 0);
    }
    // A candidate value in an unresolved gap stands alone.
    for x in xs {
        let p = point(math, x, clip);
        if p[1].is_nan() {
            continue;
        }
        let i = trace
            .lines
            .partition_point(|line| line.last().unwrap()[0] < x);
        if trace.lines.get(i).is_none_or(|line| line[0][0] > x) {
            trace.lines.insert(i, vec![p]);
        }
    }
    trace.lines
}

pub fn heights(functions: &[Math], x: [f64; 2], columns: usize, aspect: f64) -> [f64; 2] {
    if columns == 0 || !x.iter().all(|n| n.is_finite()) || x[0] >= x[1] {
        return [-1.0, 1.0];
    }
    let aspect = if aspect.is_finite() && aspect > 0.0 {
        aspect
    } else {
        2.0 / 3.0
    };
    let mut h = (x[1] / 2.0 - x[0] / 2.0) * aspect;
    if !h.is_finite() || h <= 0.0 {
        h = 1.0;
    }
    let unit = 10.0_f64.powf(h.log10().floor() - 1.0);
    if unit > 0.0 && unit.is_finite() {
        h = ((h / unit).round() * unit).min(f64::MAX);
    }
    let mut all = [f64::INFINITY, f64::NEG_INFINITY];
    let mut flat = true;
    for math in functions {
        let xs = grid(math, x, columns, true);
        let mut sample = [f64::INFINITY, f64::NEG_INFINITY];
        for y in xs.iter().map(|x| math.at(*x)).filter(|y| y.is_finite()) {
            sample = [sample[0].min(y), sample[1].max(y)];
        }
        if sample[0] > sample[1] {
            continue;
        }
        flat &= sample[0] == sample[1];
        let mut bounds = sample;
        let whole = xs.windows(2).all(|p| {
            let r = math.fitting([p[0], p[1]]);
            bounds = [bounds[0].min(r.low), bounds[1].max(r.high)];
            r.whole && r.low.is_finite() && r.high.is_finite()
        });
        let range = if whole {
            bounds
        } else if sample[0] >= -h && sample[1] <= h {
            sample
        } else {
            let cut = [sample[0].max(-h), sample[1].min(h)];
            // An empty intersection must not discard a whole function.
            if cut[0] <= cut[1] { cut } else { sample }
        };
        all = [all[0].min(range[0]), all[1].max(range[1])];
    }
    if all[0] > all[1] {
        return [-1.0, 1.0];
    }
    let roundoff = all[0].abs().max(all[1].abs()).max(f64::MIN_POSITIVE) * f64::EPSILON * 16.0;
    if all[0] == all[1] || flat && all[1] - all[0] <= roundoff {
        let room = all[0].abs().max(1.0) * 0.1;
        all = [
            (all[0] - room).max(-f64::MAX),
            (all[1] + room).min(f64::MAX),
        ];
    }
    let span = all[1] - all[0];
    if all[0] > 0.0 && all[0] <= span {
        all[0] = 0.0;
    }
    if all[1] < 0.0 && -all[1] <= span {
        all[1] = 0.0;
    }
    let room = (all[1] - all[0]) * 0.06;
    [
        (all[0] - room).max(-f64::MAX),
        (all[1] + room).min(f64::MAX),
    ]
}
