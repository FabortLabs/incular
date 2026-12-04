//! Fixed-point scan edges for the axis-aligned, non-antialiased oval clip.
//!
//! Flutter's raster reference decomposes the four rational quarters into
//! quadratic chords before rounding their intersections to integer pixels.
//! Keeping the monotone chords, instead of a texture or one record per row,
//! makes the upload independent of the number of rows covered by each chord.
use incular_core::Rect;

type Point = [f32; 2];

#[derive(Clone, Copy, Debug)]
pub(crate) struct Edge {
    pub(crate) first_row: i32,
    pub(crate) end_row: i32,
    pub(crate) first_x: i32,
    pub(crate) step_x: i32,
}

pub(crate) struct HardOval {
    pub(crate) left: Vec<Edge>,
    pub(crate) right: Vec<Edge>,
}

impl HardOval {
    pub(crate) fn new(rect: Rect, scale: f32, clip: [f32; 4], can_trim: bool) -> Option<Self> {
        // Keep 16.16 crossing arithmetic representable in the shader,
        // including the difference between either side of the origin.
        let [l, t, r, b] = [
            rect.origin.x,
            rect.origin.y,
            rect.origin.x + rect.size.width,
            rect.origin.y + rect.size.height,
        ]
        .map(|v| v * scale);
        if !(l < r && t < b && [l, t, r, b].into_iter().all(|v| v.abs() <= 8192.)) {
            return None;
        }
        // The rasterizer picks its clipped-edge path using conservative
        // integer bounds, not the unrounded control rectangle.
        const BIAS: f64 = 0.5 + 1.5 / 64.;
        let [left_edge, top_edge, right_edge, bottom_edge] = clip.map(f64::from);
        let needs_trim = (f64::from(l) - BIAS).ceil() < left_edge
            || (f64::from(t) - BIAS).ceil() < top_edge
            || (f64::from(r) + BIAS).floor() > right_edge
            || (f64::from(b) + BIAS).floor() > bottom_edge;
        if needs_trim && !can_trim {
            return None;
        }
        let trim = needs_trim.then_some(clip);
        let [mx, my] = [(l + r) * 0.5, (t + b) * 0.5];
        let top = [mx, t];
        let bottom = [mx, b];
        let mut left = Vec::new();
        let mut right = Vec::new();
        // Keep the clockwise conic order through subdivision, then
        // order the final edges by row for the device's binary search.
        conic([top, [r, t], [r, my]], trim, &mut right)?;
        conic([[r, my], [r, b], bottom], trim, &mut right)?;
        conic([bottom, [l, b], [l, my]], trim, &mut left)?;
        conic([[l, my], [l, t], top], trim, &mut left)?;
        left.sort_unstable_by_key(|edge| edge.first_row);
        right.sort_unstable_by_key(|edge| edge.first_row);
        Some(Self { left, right })
    }
}

fn conic(points: [Point; 3], trim: Option<[f32; 4]>, edges: &mut Vec<Edge>) -> Option<()> {
    const WEIGHT: f32 = std::f32::consts::FRAC_1_SQRT_2;
    let [a, b, c] = points;
    let factor = (WEIGHT - 1.) / (4. * (1. + WEIGHT));
    let dx = factor * (a[0] - 2. * b[0] + c[0]);
    let dy = factor * (a[1] - 2. * b[1] + c[1]);
    let mut error = (dx * dx + dy * dy).sqrt();
    let mut depth = 0;
    while error > 0.25 && depth < 5 {
        depth += 1;
        error *= 0.25;
    }
    split(points, WEIGHT, depth, trim, edges)
}

fn split(
    points: [Point; 3],
    w: f32,
    depth: u8,
    trim: Option<[f32; 4]>,
    edges: &mut Vec<Edge>,
) -> Option<()> {
    if depth == 0 {
        return if let Some(clip) = trim {
            trim_quad(points, clip, edges)
        } else {
            quadratic(points, edges)
        };
    }
    let [a, b, c] = points;
    let reciprocal = 1. / (1. + w);
    let p0 = a.map(|v| v * reciprocal);
    let p1 = b.map(|v| v * (w * reciprocal));
    let p2 = c.map(|v| v * reciprocal);
    let mut left = [p0[0] + p1[0], p0[1] + p1[1]];
    let mut right = [p1[0] + p2[0], p1[1] + p2[1]];
    let mut mid = [
        p0[0] * 0.5 + p1[0] + p2[0] * 0.5,
        p0[1] * 0.5 + p1[1] + p2[1] * 0.5,
    ];
    // Repair roundoff at tangent joins before 26.6 quantization: a
    // tangent exactly on a half-pixel row must stay on that row.
    let between =
        |value: f32, first: f32, last: f32| first.min(last) <= value && value <= first.max(last);
    mid[1] = mid[1].clamp(a[1].min(c[1]), a[1].max(c[1]));
    if !between(left[1], a[1], mid[1]) {
        left[1] = a[1];
    }
    if !between(right[1], mid[1], c[1]) {
        right[1] = c[1];
    }
    let w = (0.5 + w * 0.5).sqrt();
    split([a, left, mid], w, depth - 1, trim, edges)?;
    split([mid, right, c], w, depth - 1, trim, edges)
}

// Trim monotone quarters before fixed-point subdivision. Merely
// applying the parent scissor to the already-sampled oval uses a
// different sequence of chords near the viewport boundary.
fn trim_quad(
    mut p: [Point; 3],
    [left, top, right, bottom]: [f32; 4],
    edges: &mut Vec<Edge>,
) -> Option<()> {
    if p[0][1] > p[2][1] {
        p.swap(0, 2);
    }
    if p[2][1] <= top || p[0][1] >= bottom {
        return Some(());
    }
    if p[0][1] < top {
        let (_, tail) = chop_at(p, 1, top)?;
        p = tail;
        p[0][1] = top;
        p[1][1] = p[1][1].max(top);
    }
    if p[2][1] > bottom {
        let (head, _) = chop_at(p, 1, bottom)?;
        p = head;
        p[1][1] = p[1][1].min(bottom);
        p[2][1] = bottom;
    }
    if p[0][0] > p[2][0] {
        p.swap(0, 2);
    }
    if p[2][0] <= left {
        return vertical(left, p[0][1], p[2][1], edges);
    }
    if p[0][0] >= right {
        return vertical(right, p[0][1], p[2][1], edges);
    }
    if p[0][0] < left {
        let (head, tail) = chop_at(p, 0, left)?;
        vertical(left, head[0][1], head[2][1], edges)?;
        p = tail;
        p[0][0] = left;
        p[1][0] = p[1][0].max(left);
    }
    if p[2][0] > right {
        let (mut head, tail) = chop_at(p, 0, right)?;
        vertical(right, tail[0][1], tail[2][1], edges)?;
        head[1][0] = head[1][0].min(right);
        head[2][0] = right;
        p = head;
    }
    quadratic(p, edges)
}

fn chop_at(
    [p0, p1, p2]: [Point; 3],
    axis: usize,
    boundary: f32,
) -> Option<([Point; 3], [Point; 3])> {
    let a = (p0[axis] - p1[axis]) - p1[axis] + p2[axis];
    let b = 2. * (p1[axis] - p0[axis]);
    let c = p0[axis] - boundary;
    let t = if a == 0. {
        let t = -c / b;
        (t > 0. && t < 1.).then_some(t)?
    } else {
        let root = (f64::from(b) * f64::from(b) - 4. * f64::from(a) * f64::from(c)).sqrt() as f32;
        let q = -0.5 * if b < 0. { b - root } else { b + root };
        [q / a, c / q]
            .into_iter()
            .filter(|t| *t > 0. && *t < 1.)
            .min_by(f32::total_cmp)?
    };
    let lerp = |a: Point, b: Point| [0, 1].map(|i| a[i] + (b[i] - a[i]) * t);
    let left = lerp(p0, p1);
    let right = lerp(p1, p2);
    let mid = lerp(left, right);
    Some(([p0, left, mid], [mid, right, p2]))
}

fn vertical(x: f32, first: f32, last: f32, edges: &mut Vec<Edge>) -> Option<()> {
    let x = (x * 64.) as i32;
    let low = (first.min(last) * 64.) as i32;
    let high = (first.max(last) * 64.) as i32;
    if let Some(edge) = line([x, low], [x, high])? {
        edges.push(edge);
    }
    Some(())
}

fn quadratic(points: [Point; 3], edges: &mut Vec<Edge>) -> Option<()> {
    // The pinned build truncates float coordinates to 26.6 before
    // forming the 16.16 forward differences.
    let [mut start, control, mut end] = points.map(|p| p.map(|v| (v * 64.) as i32));
    if start[1] > end[1] {
        std::mem::swap(&mut start, &mut end);
    }
    if start[1] > control[1] || control[1] > end[1] {
        // Subdivision is monotone in exact arithmetic; don't publish
        // an invalid row table if float cancellation broke monotonicity.
        return None;
    }
    if rounded_row(start[1]) == rounded_row(end[1]) {
        return Some(());
    }
    let [dx, dy] = [0, 1].map(|i| ((2 * control[i] - start[i] - end[i]) >> 2).abs());
    let bend = ((dx.max(dy) + dx.min(dy) / 2 + 4) >> 3) as u32;
    let exponent = ((u32::BITS - bend.leading_zeros()) / 2).clamp(1, 6);
    let mut current = start.map(|v| v << 10);
    let stop = end.map(|v| v << 10);
    let curvature = [0, 1].map(|i| (start[i] - 2 * control[i] + end[i]) << 9);
    let mut velocity = [0, 1].map(|i| ((control[i] - start[i]) << 10) + (curvature[i] >> exponent));
    let acceleration = curvature.map(|v| v >> (exponent - 1));
    for i in 1..=1 << exponent {
        let next = if i == 1 << exponent {
            stop
        } else {
            [0, 1].map(|j| current[j] + (velocity[j] >> (exponent - 1)))
        };
        if let Some(edge) = line(current.map(|v| v >> 10), next.map(|v| v >> 10))? {
            edges.push(edge);
        }
        current = next;
        for j in 0..2 {
            velocity[j] += acceleration[j];
        }
    }
    Some(())
}

fn rounded_row(y: i32) -> i32 {
    (y + 32) >> 6
}

fn line([x, y]: [i32; 2], [end_x, end_y]: [i32; 2]) -> Option<Option<Edge>> {
    let first_row = rounded_row(y);
    let end_row = rounded_row(end_y);
    if first_row >= end_row {
        return Some(None);
    }
    let step = (i64::from(end_x - x) << 16) / i64::from(end_y - y);
    let first_x = (i64::from(x) + ((step * i64::from((first_row << 6) + 32 - y)) >> 16)) << 10;
    // A single-row edge never advances and can have an otherwise
    // unrepresentably steep slope.
    let step_x = if end_row - first_row == 1 {
        0
    } else {
        i32::try_from(step).ok()?
    };
    Some(Some(Edge {
        first_row,
        end_row,
        first_x: i32::try_from(first_x).ok()?,
        step_x,
    }))
}
