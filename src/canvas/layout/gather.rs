//! Pack the current canvas in world coordinates. Unlike Reset, the available
//! width comes from the shape of the viewport and the area of the objects,
//! independent of where the user happened to pan or zoom.

use super::{Canvas, GAP, Project, Zoom, names};
use rune::Tx;
use std::collections::BTreeSet;

type Point = [f32; 2];

impl Canvas {
    pub(in crate::canvas) fn gather(&mut self, tx: &mut Tx) {
        let [w, h] = self.fit_room();
        let aspect = (w / h).clamp(0.6, 3.0);
        self.project().pack(aspect);
        self.zoom(Zoom::Fit, tx);
    }
}

impl Project {
    fn pack(&self, aspect: f32) {
        // Give each rectangle one gutter on the right and bottom. Measure
        // custom widths and filtered rows just once, before trying layouts.
        let (positions, sizes): (Vec<_>, Vec<_>) = self
            .objects()
            .map(|(pos, size)| (pos, size.map(|v| v.ceil() + GAP)))
            .unzip();
        let area: f32 = sizes.iter().map(|[w, h]| w * h).sum();
        let mut min_width = sizes.iter().map(|s| s[0]).fold(0.0, f32::max);
        // Even very wide, shallow tabs should be able to sit side by side.
        // Use the median so one unusually wide tab won't stretch the layout.
        if self.tables.len() >= 4 {
            let mut widths: Vec<_> = sizes[..self.tables.len()].iter().map(|s| s[0]).collect();
            widths.sort_unstable_by(f32::total_cmp);
            min_width = min_width.max(2.0 * widths[widths.len() / 2]);
        }
        let ideal = (area * aspect).sqrt();
        let links = self.table_links();
        let mut best = Vec::new();
        let mut best_score = f32::INFINITY;

        // Prefer related tables in tab order. With very uneven sizes, placing
        // tall tables first can leave much more usable room for the others.
        for tall_first in [false, true] {
            let order = self.placement_order(&links, &sizes, tall_first);
            for factor in [0.9, 1.0, 1.1, 1.2, 1.35, 1.5] {
                let limit = (ideal * factor).max(min_width);
                let (points, [width, height]) = pack_rows(&sizes, &order, limit);
                // Optimize for the scale at which everything fits. Favor a
                // tighter bounding box when one oversized table limits zoom.
                let score = (width / aspect).max(height) + 0.5 * (width * height / aspect).sqrt();
                if score < best_score {
                    best = points;
                    best_score = score;
                }
            }
        }
        for (position, point) in positions.into_iter().zip(best) {
            position.set(point);
        }
    }

    // Follow formula links in both directions, including quoted table names.
    fn table_links(&self) -> Vec<BTreeSet<usize>> {
        let mut links = vec![BTreeSet::new(); self.tables.len()];
        for (i, table) in self.tables.iter().enumerate() {
            for cell in table.sheet.cells().values() {
                if !cell.is_formula() || !cell.input.contains("::") {
                    continue;
                }
                for r in names::references(&cell.input) {
                    if let Some(j) = r.source(&self.tables, i)
                        && i != j
                    {
                        links[i].insert(j);
                        links[j].insert(i);
                    }
                }
            }
        }
        links
    }

    // Keep the original indices. Each entry can request a spot near a
    // previously placed neighbor. Charts go immediately after their source.
    fn placement_order(
        &self,
        links: &[BTreeSet<usize>],
        sizes: &[Point],
        tall_first: bool,
    ) -> Vec<(usize, Option<usize>)> {
        let n = self.tables.len();
        let mut order = Vec::with_capacity(sizes.len());
        let mut seen = vec![false; n];
        let mut stack: Vec<_> = (0..n).rev().collect();
        if tall_first {
            stack.sort_by(|&a, &b| sizes[a][1].total_cmp(&sizes[b][1]));
        }
        while let Some(i) = stack.pop() {
            if seen[i] {
                continue;
            }
            seen[i] = true;
            order.push((i, links[i].iter().copied().find(|&j| seen[j])));
            for (j, chart) in self.charts.iter().enumerate() {
                if !chart.unlinked && chart.table == i {
                    order.push((n + j, Some(i)));
                }
            }
            if !tall_first {
                stack.extend(links[i].iter().rev().filter(|&&j| !seen[j]));
            }
        }
        for (j, chart) in self.charts.iter().enumerate() {
            if chart.unlinked {
                order.push((n + j, None));
            }
        }
        order
    }
}

// The skyline records [left edge, occupied height] for each uninterrupted
// strip of the layout. A short table can start immediately below another
// short table even when its neighbor is hundreds of rows tall.
fn pack_rows(sizes: &[Point], order: &[(usize, Option<usize>)], limit: f32) -> (Vec<Point>, Point) {
    let mut skyline = vec![[0.0, 0.0]];
    let mut points = vec![[0.0; 2]; sizes.len()];
    let mut bounds = [0.0_f32; 2];
    for &(i, neighbor) in order {
        let [w, h] = sizes[i];
        let mut best = f32::INFINITY;
        let mut slot = 0..0;
        for (start, &[x, _]) in skyline.iter().enumerate() {
            if x + w > limit {
                break;
            }
            let mut y = 0.0_f32;
            let mut occupied = 0.0;
            let mut end = start;
            while end < skyline.len() && skyline[end][0] < x + w {
                let [left, top] = skyline[end];
                let right = skyline.get(end + 1).map_or(limit, |s| s[0]);
                y = y.max(top);
                occupied += (right.min(x + w) - left) * top;
                end += 1;
            }
            // Start near the top, penalizing holes under wide tables.
            let mut score = y + (y - occupied / w);
            if let Some(j) = neighbor {
                // Charge for empty space between related edges. Measuring
                // edges keeps a small chart close even to a very tall table.
                let [a, b] = points[j];
                let [nw, nh] = sizes[j];
                let dx = (x - a - nw).max(a - x - w).max(0.0);
                let dy = (y - b - nh).max(b - y - h).max(0.0);
                score += dx + dy;
            }
            if score < best {
                best = score;
                points[i] = [x, y];
                slot = start..end;
            }
        }
        let [x, y] = points[i];
        let right = x + w;
        let bottom = y + h;
        let next = skyline.get(slot.end).map_or(limit, |s| s[0]);
        let tail = (right < next).then(|| [right, skyline[slot.end - 1][1]]);
        skyline.splice(slot, std::iter::once([x, bottom]).chain(tail));
        bounds[0] = bounds[0].max(right);
        bounds[1] = bounds[1].max(bottom);
    }
    (points, bounds)
}
