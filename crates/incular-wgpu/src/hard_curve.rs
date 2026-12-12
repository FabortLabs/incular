//! Fixed-point scan edges for non-antialiased ovals and rounded rectangles.
//!
//! Flutter's raster reference decomposes the four rational quarters into
//! quadratic chords before rounding their intersections to integer pixels.
//! Keeping the monotone chords, instead of a texture or one record per row,
//! makes the upload independent of the number of rows covered by each chord.
use incular_core::{Rect, Transform};

type Point = [f32; 2];

#[derive(Clone, Copy, Debug)]
pub(crate) struct Edge {
    pub(crate) first_row: i32,
    pub(crate) end_row: i32,
    pub(crate) first_x: i32,
    pub(crate) step_x: i32,
}

pub(crate) struct HardCurveScan {
    pub(crate) left: Vec<Edge>,
    pub(crate) right: Vec<Edge>,
}

impl HardCurveScan {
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
        let needs_trim = clip_cuts_bounds(clip, [l, t, r, b]);
        if needs_trim && !can_trim {
            return None;
        }
        let trim = needs_trim.then_some(clip);
        let [top_right, bottom_right, bottom_left, top_left] = quarters([l, t, r, b]);
        let mut left = Vec::new();
        let mut right = Vec::new();
        let append = |conic, edges: &mut Vec<Edge>| {
            conic_quadratics(conic, |points| {
                if let Some(clip) = trim {
                    trim_quad(points, clip, edges)
                } else {
                    quadratic(points, edges)
                }
            })
        };
        append(top_right, &mut right)?;
        append(bottom_right, &mut right)?;
        append(bottom_left, &mut left)?;
        append(top_left, &mut left)?;
        Some(Self::ordered(left, right))
    }

    pub(crate) fn from_affine(
        local: Rect,
        transform: Transform,
        scale: f32,
        clip: [f32; 4],
        can_trim: bool,
    ) -> Option<Self> {
        if !(local.size.width > 0. && local.size.height > 0.) {
            return None;
        }
        Self::affine_quarters(
            quarters(rect_edges(local)),
            transform,
            scale,
            clip,
            can_trim,
        )
    }

    pub(crate) fn rounded_rect_from_affine(
        local: Rect,
        radii: [[f32; 2]; 4],
        transform: Transform,
        scale: f32,
        clip: [f32; 4],
    ) -> Option<Self> {
        if !(local.size.width > 0. && local.size.height > 0.) {
            return None;
        }
        Self::affine_quarters(
            rounded_quarters(rect_edges(local), radii),
            transform,
            scale,
            clip,
            false,
        )
    }

    fn affine_quarters(
        local_quarters: [[Point; 3]; 4],
        transform: Transform,
        scale: f32,
        clip: [f32; 4],
        can_trim: bool,
    ) -> Option<Self> {
        let [a, b, c, d, tx, ty] = transform
            .coefficients()
            .map(|v| (v * f64::from(scale)) as f32);
        let determinant = a * d - b * c;
        if !determinant.is_finite() || determinant == 0. {
            return None;
        }
        let clockwise = determinant > 0.;
        // An affine transform preserves the rational quarters. Subdivide
        // them only after transforming the controls to device coordinates.
        let affine_quarters = local_quarters
            .map(|curve| curve.map(|[x, y]| [a * x + c * y + tx, b * x + d * y + ty]));
        let mut bounds = [
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        ];
        for [x, y] in affine_quarters.iter().flatten().copied() {
            if !(x.abs() <= 8192. && y.abs() <= 8192.) {
                return None;
            }
            bounds = [
                bounds[0].min(x),
                bounds[1].min(y),
                bounds[2].max(x),
                bounds[3].max(y),
            ];
        }
        let needs_trim = clip_cuts_bounds(clip, bounds);
        if needs_trim && !can_trim {
            return None;
        }
        let mut left = Vec::new();
        let mut right = Vec::new();
        for (index, curve) in affine_quarters.into_iter().enumerate() {
            conic_quadratics(curve, |points| {
                monotone(points, 1, |points| {
                    let increasing = points[0][1] < points[2][1];
                    let edges = if increasing == clockwise {
                        &mut right
                    } else {
                        &mut left
                    };
                    if needs_trim {
                        // Clipping needs monotone coordinates in both
                        // axes, but the contained scan only needs Y.
                        monotone(points, 0, |points| trim_quad(points, clip, edges))
                    } else {
                        quadratic(points, edges)
                    }
                })
            })?;
            // Oval quarters meet directly; rounded rectangles also
            // have a straight segment to each following quarter.
            let mut a = curve[2];
            let mut b = affine_quarters[(index + 1) % 4][0];
            if a[1] == b[1] {
                continue;
            }
            // Only oval quarters can use trimming today; their endpoints
            // meet, so they have no connecting edge to trim.
            if needs_trim {
                return None;
            }
            let increasing = a[1] < b[1];
            let edges = if increasing == clockwise {
                &mut right
            } else {
                &mut left
            };
            if !increasing {
                std::mem::swap(&mut a, &mut b);
            }
            edges.extend(line(dot6(a), dot6(b))?);
        }
        // If numeric collapse broke either side's row topology, fall back.
        Self::ordered(left, right).consistent_span()
    }

    /// Axis-aligned rounded rectangles use four rational quarters and
    /// two vertical edges. Trimming these corners uses the generic path
    /// for now; this table assumes the whole contour fits its device clip.
    pub(crate) fn rounded_rect(
        rect: Rect,
        radii: [[f32; 2]; 4],
        scale: f32,
        clip: [f32; 4],
    ) -> Option<Self> {
        let [l, t, r, b] = [
            rect.origin.x,
            rect.origin.y,
            rect.origin.x + rect.size.width,
            rect.origin.y + rect.size.height,
        ]
        .map(|v| v * scale);
        if !(l < r && t < b && [l, t, r, b].into_iter().all(|v| v.abs() <= 8192.))
            || clip_cuts_bounds(clip, [l, t, r, b])
        {
            return None;
        }
        let [tl, tr, br, bl] = radii.map(|r| r.map(|r| r * scale));
        if [tl, tr, br, bl]
            .into_iter()
            .flatten()
            .any(|r| !r.is_finite() || r < 0.)
            || tl[1] + bl[1] > b - t
            || tr[1] + br[1] > b - t
            || tl[0] + tr[0] > r - l
            || bl[0] + br[0] > r - l
        {
            return None;
        }
        let quarters = rounded_quarters([l, t, r, b], [tl, tr, br, bl]);
        let mut left = Vec::new();
        let mut right = Vec::new();
        let add_side = |edges: &mut Vec<Edge>, top, bottom, a: Point, b: Point| {
            conic_quadratics(top, |points| quadratic(points, edges))?;
            edges.extend(line(dot6(a), dot6(b))?);
            conic_quadratics(bottom, |points| quadratic(points, edges))
        };
        add_side(
            &mut right,
            quarters[0],
            quarters[1],
            quarters[0][2],
            quarters[1][0],
        )?;
        add_side(
            &mut left,
            quarters[3],
            quarters[2],
            quarters[3][0],
            quarters[2][2],
        )?;
        Self::ordered(left, right).consistent_span()
    }

    fn consistent_span(self) -> Option<Self> {
        let span = |edges: &[Edge]| match (edges.first(), edges.last()) {
            (Some(first), Some(last))
                if edges
                    .windows(2)
                    .all(|pair| pair[0].end_row == pair[1].first_row) =>
            {
                Some((first.first_row, last.end_row))
            }
            _ => None,
        };
        let left = span(&self.left);
        (left.is_some() && left == span(&self.right)).then_some(self)
    }

    fn ordered(mut left: Vec<Edge>, mut right: Vec<Edge>) -> Self {
        left.sort_unstable_by_key(|edge| edge.first_row);
        right.sort_unstable_by_key(|edge| edge.first_row);
        Self { left, right }
    }
}

fn clip_cuts_bounds([left, top, right, bottom]: [f32; 4], [l, t, r, b]: [f32; 4]) -> bool {
    // The reference opts into clipping using conservative integer
    // control bounds, not the unrounded mathematical ellipse.
    const BIAS: f64 = 0.5 + 1.5 / 64.;
    (f64::from(l) - BIAS).ceil() < f64::from(left)
        || (f64::from(t) - BIAS).ceil() < f64::from(top)
        || (f64::from(r) + BIAS).floor() > f64::from(right)
        || (f64::from(b) + BIAS).floor() > f64::from(bottom)
}

fn rect_edges(rect: Rect) -> [f32; 4] {
    [
        rect.origin.x,
        rect.origin.y,
        rect.origin.x + rect.size.width,
        rect.origin.y + rect.size.height,
    ]
}

fn dot6(p: Point) -> [i32; 2] {
    p.map(|v| (v * 64.) as i32)
}

fn rounded_quarters([l, t, r, b]: [f32; 4], [tl, tr, br, bl]: [[f32; 2]; 4]) -> [[Point; 3]; 4] {
    [
        [[r - tr[0], t], [r, t], [r, t + tr[1]]],
        [[r, b - br[1]], [r, b], [r - br[0], b]],
        [[l + bl[0], b], [l, b], [l, b - bl[1]]],
        [[l, t + tl[1]], [l, t], [l + tl[0], t]],
    ]
}

fn quarters([l, t, r, b]: [f32; 4]) -> [[Point; 3]; 4] {
    let [mx, my] = [(l + r) * 0.5, (t + b) * 0.5];
    [
        [[mx, t], [r, t], [r, my]],
        [[r, my], [r, b], [mx, b]],
        [[mx, b], [l, b], [l, my]],
        [[l, my], [l, t], [mx, t]],
    ]
}

fn conic_quadratics(
    points: [Point; 3],
    mut emit: impl FnMut([Point; 3]) -> Option<()>,
) -> Option<()> {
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
    split(points, WEIGHT, depth, &mut emit)
}

fn split(
    points: [Point; 3],
    w: f32,
    depth: u8,
    emit: &mut impl FnMut([Point; 3]) -> Option<()>,
) -> Option<()> {
    if depth == 0 {
        return emit(points);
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
    if between(b[1], a[1], c[1]) {
        mid[1] = mid[1].clamp(a[1].min(c[1]), a[1].max(c[1]));
        if !between(left[1], a[1], mid[1]) {
            left[1] = a[1];
        }
        if !between(right[1], mid[1], c[1]) {
            right[1] = c[1];
        }
    }
    let w = (0.5 + w * 0.5).sqrt();
    split([a, left, mid], w, depth - 1, emit)?;
    split([mid, right, c], w, depth - 1, emit)
}

fn monotone(
    mut points: [Point; 3],
    axis: usize,
    mut emit: impl FnMut([Point; 3]) -> Option<()>,
) -> Option<()> {
    let [a, b, c] = points.map(|p| p[axis]);
    if a.min(c) <= b && b <= a.max(c) {
        return emit(points);
    }
    let t = (a - b) / ((a - b) - b + c);
    if !(t > 0. && t < 1.) {
        points[1][axis] = if (a - b).abs() < (b - c).abs() { a } else { c };
        return emit(points);
    }
    let (mut head, mut tail) = divide_at(points, t);
    let extremum = head[2][axis];
    head[1][axis] = extremum;
    tail[1][axis] = extremum;
    emit(head)?;
    emit(tail)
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
    Some(divide_at([p0, p1, p2], t))
}

fn divide_at([p0, p1, p2]: [Point; 3], t: f32) -> ([Point; 3], [Point; 3]) {
    let lerp = |a: Point, b: Point| [0, 1].map(|i| a[i] + (b[i] - a[i]) * t);
    let left = lerp(p0, p1);
    let right = lerp(p1, p2);
    let mid = lerp(left, right);
    ([p0, left, mid], [mid, right, p2])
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
