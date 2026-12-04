//! Bounded geometry for analytic clipping of one simple contour.
//! Small convex curves flatten to subpixel lines; complex paths keep stencil.

use crate::render_plan::{ConvexScan, prepare_convex_scan};
use incular_core::{Rect, Transform};
use incular_rendering::Path;
use kurbo::{PathEl, Point, Vec2};

const MAX_EDGES: usize = 64;
const MAX_COMMANDS: usize = 20;
const FLATNESS_PX: f64 = 0.125;
const MAX_SUBDIVISION_DEPTH: u8 = 8;

#[derive(Clone, Copy, Default)]
pub(crate) struct ClipPlane {
    /// A point on the edge in framebuffer pixels.
    pub(crate) anchor: [f32; 2],
    /// Outward unit normal in framebuffer pixels.
    pub(crate) normal: [f32; 2],
}

pub(crate) struct ConvexClip {
    pub(crate) bounds: Rect,
    /// Center and half-size of a rectangle whose pixels are entirely covered.
    pub(crate) inner: [f32; 4],
    pub(crate) scan: Option<ConvexScan<8>>,
    planes: [ClipPlane; MAX_EDGES],
    len: usize,
}

impl ConvexClip {
    pub(crate) fn new(path: &Path, transform: Transform, scale: f32) -> Option<Self> {
        if !(scale.is_finite() && scale > 0. && transform.has_drawable_area()) {
            return None;
        }
        let elements = path.bez_path().elements();
        if elements.len() > MAX_COMMANDS {
            return None;
        }
        let affine = transform.to_kurbo();
        let scale_px = f64::from(scale);
        let physical = |point: Point| {
            let p = ((affine * point).to_vec2() * scale_px).to_point();
            // The shader uses f32 pixel coordinates. Large offsets that
            // cannot resolve a subpixel must fall back to the hard mask.
            (p.is_finite() && p.x.abs().max(p.y.abs()) <= (1 << 20) as f64).then_some(p)
        };
        let mut vertices = Vertices::new();
        let mut closed = false;
        for (i, command) in elements.iter().enumerate() {
            match *command {
                PathEl::MoveTo(point) if i == 0 => vertices.push(physical(point)?)?,
                PathEl::LineTo(point) if !closed => vertices.push(physical(point)?)?,
                PathEl::QuadTo(control, end) if !closed => {
                    let start = vertices.last()?;
                    vertices.quad([start, physical(control)?, physical(end)?], 0)?;
                }
                PathEl::CurveTo(first, second, end) if !closed => {
                    let start = vertices.last()?;
                    vertices.cubic(
                        [start, physical(first)?, physical(second)?, physical(end)?],
                        0,
                    )?;
                }
                PathEl::ClosePath if vertices.len > 0 && !closed => closed = true,
                _ => return None,
            }
        }
        // Fill implicitly closes its final contour, even without ClosePath.
        if vertices.len > 1 && vertices.last() == Some(vertices.points[0]) {
            vertices.len -= 1;
        }
        let count = vertices.len;
        if !(3..=MAX_EDGES).contains(&count) {
            return None;
        }
        let vertices = &vertices.points[..count];
        // A repeated circuit can have the same supporting half-planes
        // but a different winding/parity; leave it on the stencil path.
        for (i, &point) in vertices.iter().enumerate() {
            if vertices[..i].iter().any(|p| (point - *p).hypot2() <= 1e-12) {
                return None;
            }
        }
        let origin = vertices[0];
        let twice_area: f64 = vertices[1..]
            .windows(2)
            .map(|edge| (edge[0] - origin).cross(edge[1] - origin))
            .sum();
        if twice_area.abs() <= 1e-8 {
            return None;
        }
        let sign = twice_area.signum();
        let mut planes = [ClipPlane::default(); MAX_EDGES];
        for i in 0..count {
            let a = vertices[i];
            let b = vertices[(i + 1) % count];
            let edge = b - a;
            let length = edge.hypot();
            if length <= 1e-6 {
                return None;
            }
            let normal = Vec2::new(edge.y, -edge.x) * (sign / length);
            // A simple consistent turn test does not reject star-shaped
            // paths that wind more than once. Every directed edge must
            // actually bound all vertices on its interior side.
            if vertices.iter().any(|&p| (p - a).dot(normal) > 1e-5) {
                return None;
            }
            planes[i] = ClipPlane {
                anchor: [a.x as f32, a.y as f32],
                normal: [normal.x as f32, normal.y as f32],
            };
        }
        let bounds = transform.try_transform_rect_bbox(path.tight_bounds()?)?;
        let center = Point::new(
            (f64::from(bounds.origin.x) + f64::from(bounds.size.width) * 0.5) * scale_px,
            (f64::from(bounds.origin.y) + f64::from(bounds.size.height) * 0.5) * scale_px,
        );
        let half = Vec2::new(
            f64::from(bounds.size.width) * scale_px * 0.5,
            f64::from(bounds.size.height) * scale_px * 0.5,
        );
        let inner_scale = planes[..count].iter().fold(1_f64, |fit, plane| {
            let [nx, ny] = plane.normal.map(f64::from);
            let [x, y] = plane.anchor.map(f64::from);
            let reach = nx.abs() * half.x + ny.abs() * half.y;
            let distance = -(nx * (center.x - x) + ny * (center.y - y));
            let full_pixel = 0.5 * (nx.abs() + ny.abs()) + 0.01;
            fit.min((distance - full_pixel) / reach)
        });
        let inner = if inner_scale > 0. {
            [
                center.x as f32,
                center.y as f32,
                (half.x * inner_scale) as f32,
                (half.y * inner_scale) as f32,
            ]
        } else {
            [0., 0., -1., -1.]
        };
        let scan = if (5..=8).contains(&count)
            && elements.iter().all(|element| {
                matches!(
                    element,
                    PathEl::MoveTo(_) | PathEl::LineTo(_) | PathEl::ClosePath
                )
            }) {
            let mut polygon = [Point::ZERO; 8];
            polygon[..count].copy_from_slice(vertices);
            prepare_convex_scan(polygon, count).map(|mut scan| {
                // The lower bits hold the count, row mode and eight
                // reciprocal corrections. Reserve bit 20 for straight joins.
                scan.shape |= 1 << 20;
                scan
            })
        } else {
            None
        };
        Some(Self {
            bounds,
            inner,
            scan,
            planes,
            len: count,
        })
    }

    pub(crate) fn planes(&self) -> &[ClipPlane] {
        &self.planes[..self.len]
    }
}

struct Vertices {
    points: [Point; MAX_EDGES + 1],
    len: usize,
}

impl Vertices {
    const fn new() -> Self {
        Self {
            points: [Point::ZERO; MAX_EDGES + 1],
            len: 0,
        }
    }

    fn last(&self) -> Option<Point> {
        self.len.checked_sub(1).map(|index| self.points[index])
    }

    fn push(&mut self, point: Point) -> Option<()> {
        if self.last() != Some(point) {
            *self.points.get_mut(self.len)? = point;
            self.len += 1;
        }
        Some(())
    }

    fn subdivide(depth: u8) -> Option<u8> {
        (depth < MAX_SUBDIVISION_DEPTH).then_some(depth + 1)
    }

    fn quad(&mut self, [a, b, c]: [Point; 3], depth: u8) -> Option<()> {
        if near_chord(a, c, b) {
            return self.push(c);
        }
        let depth = Self::subdivide(depth)?;
        let (ab, bc) = (a.midpoint(b), b.midpoint(c));
        let mid = ab.midpoint(bc);
        self.quad([a, ab, mid], depth)?;
        self.quad([mid, bc, c], depth)
    }

    fn cubic(&mut self, [a, b, c, d]: [Point; 4], depth: u8) -> Option<()> {
        if near_chord(a, d, b) && near_chord(a, d, c) {
            return self.push(d);
        }
        let depth = Self::subdivide(depth)?;
        let (ab, bc, cd) = (a.midpoint(b), b.midpoint(c), c.midpoint(d));
        let (left, right) = (ab.midpoint(bc), bc.midpoint(cd));
        let mid = left.midpoint(right);
        self.cubic([a, ab, left, mid], depth)?;
        self.cubic([mid, right, cd, d], depth)
    }
}

fn near_chord(a: Point, b: Point, control: Point) -> bool {
    let line = b - a;
    let squared = line.hypot2();
    let t = if squared == 0. {
        0.
    } else {
        ((control - a).dot(line) / squared).clamp(0., 1.)
    };
    (control - (a + line * t)).hypot2() <= FLATNESS_PX * FLATNESS_PX
}

/// Up to two straight contours sharing a budget of eight edges.
/// Rectangles have a dedicated overlap scan; other contours must not
/// intersect. A redundant same-winding interior never contributes twice.
pub(crate) struct LinearClip {
    pub(crate) bounds: Rect,
    edges: [[f32; 4]; 8],
    pub(crate) rectangles: Option<RectPair>,
    len: usize,
    pub(crate) quantized: Option<QuantizedContour>,
}

/// A pair of device-aligned rectangles. The intersection
/// is subtracted once for a union, or twice when the overlap cancels.
pub(crate) struct RectPair {
    pub(crate) first: [f32; 4],
    pub(crate) second: [f32; 4],
    pub(crate) overlap_cancels: bool,
}

/// Small scan-ready contours. Keeping slopes and their reciprocals
/// in signed/fixed units avoids shifting short, almost exact diagonals.
pub(crate) struct QuantizedContour {
    pub(crate) edges: [QuantizedLine; 8],
    pub(crate) len: usize,
    pub(crate) even_odd: bool,
    pub(crate) crossing_rows: Option<CrossingRows>,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct QuantizedLine {
    pub(crate) points: [f32; 4],
    pub(crate) slope: i32,
    pub(crate) reciprocal: u32,
    pub(crate) winding: i32,
    pub(crate) phase_start: [u32; 2],
}

/// Per device row: cumulative quarter steps, cumulative half steps,
/// and the positions of sub-row boundaries in a four-bit mask.
pub(crate) struct CrossingRows {
    pub(crate) first_row: i32,
    pub(crate) phases: Vec<[u32; 3]>,
}

impl QuantizedContour {
    fn new(first: &[Point], second: &[Point], even_odd: bool, crossing: bool) -> Option<Self> {
        use crate::render_plan::convex_edge_ratio;
        let mut points = [Point::ZERO; 8];
        for (point, source) in points.iter_mut().zip(first.iter().chain(second)) {
            if source.x.abs().max(source.y.abs()) > 8192. {
                return None;
            }
            *point = Point::new(
                (source.x * 256.).trunc() / 256.,
                ((source.y * 256.).trunc() / 64. + 0.5).floor() / 4.,
            );
        }
        let (first, second) = points[..first.len() + second.len()].split_at(first.len());
        simple_contour_area(first)?;
        if !second.is_empty() {
            simple_contour_area(second)?;
            if contours_cross(first, second)? != crossing {
                return None;
            }
        }
        let mut scan = Self {
            edges: [QuantizedLine::default(); 8],
            len: 0,
            even_odd,
            crossing_rows: None,
        };
        // Even edges that do not change the fill divide a scan row at their endpoints.
        for (mut a, mut b) in linear_edges(first).chain(linear_edges(second)) {
            if a.y == b.y {
                continue;
            }
            let winding = if a.y < b.y { 1 } else { -1 };
            if winding < 0 {
                std::mem::swap(&mut a, &mut b);
            }
            let delta = b - a;
            let dx = (delta.x * 64.).floor() as i64;
            let dy = (delta.y * 64.) as i64;
            let slope = convex_edge_ratio(dx, dy);
            let inv = if dx == 0 {
                0
            } else {
                convex_edge_ratio(dy, dx).abs()
            };
            if slope.abs() > 64 * 65536
                || inv > 64 * 65536
                || (delta.x - slope as f64 / 65536. * delta.y).abs() > 1. / 16.
            {
                return None;
            }
            scan.edges[scan.len] = QuantizedLine {
                points: [a.x as f32, a.y as f32, b.x as f32, b.y as f32],
                slope: slope as i32,
                reciprocal: inv as u32,
                winding,
                phase_start: [0; 2],
            };
            scan.len += 1;
        }
        if scan.len < 2 {
            return None;
        }
        if crossing {
            scan.crossing_rows = Some(CrossingRows::new(&mut scan.edges[..scan.len])?);
        }
        Some(scan)
    }
}

impl CrossingRows {
    fn new(edges: &mut [QuantizedLine]) -> Option<Self> {
        // Scan only small crossing shapes on the CPU. The shader evaluates
        // alpha from one compact phase record per row, not a raster mask.
        const MAX_ROWS: i32 = 64;
        let first_row = edges.iter().map(|e| e.points[1].floor() as i32).min()?;
        let end_row = edges.iter().map(|e| e.points[3].ceil() as i32).max()?;
        if !(1..=MAX_ROWS).contains(&(end_row - first_row)) {
            return None;
        }
        let mut starts = [0; 8];
        let mut ends = [0; 8];
        let mut x = [0; 8];
        for (i, edge) in edges.iter().enumerate() {
            starts[i] = (edge.points[1] * 4.) as i32;
            ends[i] = (edge.points[3] * 4.) as i32;
            x[i] = (edge.points[0] * 65_536.) as i32;
        }
        let mut phases = Vec::with_capacity((end_row - first_row) as usize);
        let mut prefix = [0, 0];
        for row in first_row..end_row {
            let mut top = row * 4;
            let end = top + 4;
            let mut record = [prefix[0], prefix[1], 0];
            while top < end {
                let mut active = [0; 8];
                let mut count = 0;
                let mut bottom = end;
                for (i, edge) in edges.iter_mut().enumerate() {
                    if starts[i] == top {
                        edge.phase_start = prefix;
                    }
                    for event in [starts[i], ends[i]] {
                        if event > top {
                            bottom = bottom.min(event);
                        }
                    }
                    if top >= starts[i] && top < ends[i] {
                        active[count] = i;
                        count += 1;
                    }
                }
                active[..count].sort_unstable_by_key(|&i| (x[i], edges[i].slope, i));
                let active = &active[..count];
                let projected = |i: usize| x[i] + edges[i].slope;
                let mut may_cross = active
                    .windows(2)
                    .any(|pair| projected(pair[0]) > projected(pair[1]));
                if !may_cross {
                    let mut arriving = active.iter().copied().filter(|&i| starts[i] == top);
                    let first = arriving.next();
                    let last = arriving.next_back();
                    let carried = active.iter().rfind(|&&i| starts[i] < top).copied();
                    if let (Some(first), Some(last), Some(carried)) = (first, last, carried)
                        && x[first] < x[carried]
                        && x[carried] < x[last]
                    {
                        // Inserting new edges on both sides of the active
                        // list can compare the rightmost arrival with the
                        // first future edge before it joins the scan.
                        may_cross = (0..edges.len())
                            .filter(|&i| starts[i] > top)
                            .min_by_key(|&i| (starts[i], x[i], edges[i].slope, i))
                            .is_some_and(|next| projected(last) > projected(next));
                    }
                }
                let step = if bottom - top == 3 || may_cross {
                    1
                } else {
                    bottom - top
                };
                // Advance rather than project each edge anew. Three
                // quarter steps can truncate differently from one 3/4 step.
                for &i in active {
                    x[i] += (edges[i].slope * step) >> 2;
                }
                if step == 1 {
                    prefix[0] += 1;
                } else if step == 2 {
                    prefix[1] += 1;
                }
                top += step;
                if top < end {
                    record[2] |= 1 << (top - row * 4);
                }
            }
            phases.push(record);
        }
        Some(Self { first_row, phases })
    }
}

impl LinearClip {
    pub(crate) fn new(
        path: &Path,
        rule: incular_rendering::FillRule,
        transform: Transform,
        scale: f32,
    ) -> Option<Self> {
        if !scale.is_finite() || scale <= 0. || !transform.has_drawable_area() {
            return None;
        }
        let elements = path.bez_path().elements();
        if !(3..=10).contains(&elements.len()) {
            return None;
        }
        let mut vertices = [Point::ZERO; 8];
        let (mut len, mut split, mut closed) = (0, None, false);
        let affine = transform.to_kurbo();
        for (index, el) in elements.iter().enumerate() {
            let p = match *el {
                PathEl::MoveTo(p) if index == 0 => p,
                PathEl::MoveTo(p) if split.is_none() && len >= 3 => {
                    split = Some(len);
                    closed = false;
                    p
                }
                PathEl::LineTo(p) if len != 0 && !closed => p,
                PathEl::ClosePath if !closed && len - split.unwrap_or(0) >= 3 => {
                    closed = true;
                    continue;
                }
                _ => return None,
            };
            let p = ((affine * p).to_vec2() * f64::from(scale)).to_point();
            // Validate the contour the GPU actually sees, including tiny
            // edges or gaps that collapse when packed into float lanes.
            let p = Point::new(f64::from(p.x as f32), f64::from(p.y as f32));
            if !p.is_finite()
                || p.x.abs().max(p.y.abs()) > 65_536.
                || vertices[..len].iter().any(|q| (p - *q).hypot2() < 1e-12)
            {
                return None;
            }
            *vertices.get_mut(len)? = p;
            len += 1;
        }
        let (first, second) = vertices[..len].split_at(split.unwrap_or(len));
        let first_area = simple_contour_area(first)?;
        let mut first_direction = first_area.signum();
        let mut second_direction = 0.;
        let even_odd = rule == incular_rendering::FillRule::EvenOdd;
        if split.is_some() {
            let second_area = simple_contour_area(second)?;
            let makes_hole = even_odd || first_area.signum() != second_area.signum();
            if let (Some(first), Some(second)) = (axis_rectangle(first), axis_rectangle(second)) {
                return Some(Self {
                    bounds: transform.try_transform_rect_bbox(path.tight_bounds()?)?,
                    edges: [[0.; 4]; 8],
                    len: 0,
                    quantized: None,
                    rectangles: Some(RectPair {
                        first,
                        second,
                        overlap_cancels: makes_hole,
                    }),
                });
            }
            if contours_cross(first, second)? {
                return Some(Self {
                    bounds: transform.try_transform_rect_bbox(path.tight_bounds()?)?,
                    edges: [[0.; 4]; 8],
                    len: 0,
                    quantized: Some(QuantizedContour::new(first, second, even_odd, true)?),
                    rectangles: None,
                });
            }
            if contour_contains(first, second[0]) {
                if makes_hole {
                    second_direction = -second_area.signum();
                }
            } else if contour_contains(second, first[0]) {
                first_direction = if makes_hole { -first_direction } else { 0. };
                second_direction = second_area.signum();
            } else {
                second_direction = second_area.signum();
            }
        }

        let mut result = Self {
            bounds: transform.try_transform_rect_bbox(path.tight_bounds()?)?,
            edges: [[0.; 4]; 8],
            rectangles: None,
            quantized: QuantizedContour::new(first, second, even_odd, false),
            len: 0,
        };
        for (vertices, direction) in [(first, first_direction), (second, second_direction)] {
            if direction == 0. {
                continue;
            }
            for (mut a, mut b) in linear_edges(vertices) {
                if direction < 0. {
                    std::mem::swap(&mut a, &mut b);
                }
                result.edges[result.len] = [a.x as f32, a.y as f32, b.x as f32, b.y as f32];
                result.len += 1;
            }
        }
        Some(result)
    }

    pub(crate) fn edges(&self) -> &[[f32; 4]] {
        &self.edges[..self.len]
    }
}

fn linear_edges(points: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    points
        .iter()
        .copied()
        .zip(points.iter().copied().cycle().skip(1))
}

fn side(a: Point, b: Point, c: Point) -> f64 {
    (b - a).cross(c - a)
}

fn segments_meet(a: Point, b: Point, c: Point, d: Point) -> bool {
    let overlap = |a: f64, b: f64, c: f64, d: f64| a.min(b) <= c.max(d) && c.min(d) <= a.max(b);
    overlap(a.x, b.x, c.x, d.x)
        && overlap(a.y, b.y, c.y, d.y)
        && side(a, b, c) * side(a, b, d) <= 0.
        && side(c, d, a) * side(c, d, b) <= 0.
}

// Only proper crossings are admitted. Endpoint contacts and shared edges
// can have ambiguous ordering or cancel when quantized.
fn contours_cross(first: &[Point], second: &[Point]) -> Option<bool> {
    let mut crossing = false;
    for (a, b) in linear_edges(first) {
        for (c, d) in linear_edges(second) {
            if segments_meet(a, b, c, d) {
                if side(a, b, c) * side(a, b, d) >= 0. || side(c, d, a) * side(c, d, b) >= 0. {
                    return None;
                }
                crossing = true;
            }
        }
    }
    Some(crossing)
}

fn simple_contour_area(points: &[Point]) -> Option<f64> {
    let len = points.len();
    if len < 3 {
        return None;
    }
    // Reject crossings or self-contact. A degenerate turn can backtrack
    // through an adjacent edge and is not part of the bounded fast path.
    for (i, (a, b)) in linear_edges(points).enumerate() {
        if side(a, b, points[(i + 2) % len]).abs() <= 1e-8 {
            return None;
        }
        for (j, (c, d)) in linear_edges(points).enumerate().skip(i + 2) {
            if (i != 0 || j + 1 != len) && segments_meet(a, b, c, d) {
                return None;
            }
        }
    }
    let area: f64 = linear_edges(points)
        .map(|(a, b)| side(points[0], a, b))
        .sum();
    (area.abs() > 1e-8).then_some(area)
}

fn contour_contains(points: &[Point], p: Point) -> bool {
    linear_edges(points).fold(false, |inside, (a, b)| {
        let crossed =
            (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y);
        inside ^ crossed
    })
}

fn axis_rectangle(points: &[Point]) -> Option<[f32; 4]> {
    if points.len() != 4 || linear_edges(points).any(|(a, b)| a.x != b.x && a.y != b.y) {
        return None;
    }
    let mut lo = points[0];
    let mut hi = points[0];
    for point in &points[1..] {
        lo.x = lo.x.min(point.x);
        lo.y = lo.y.min(point.y);
        hi.x = hi.x.max(point.x);
        hi.y = hi.y.max(point.y);
    }
    // Axis pairs use the reference's straight-edge scan precision.
    let x = |value: f64| ((value * 256.).trunc() / 256.) as f32;
    let y = |value: f64| {
        let subpixel = (value * 256.).trunc() / 256.;
        ((subpixel * 4. + 0.5).floor() * 0.25) as f32
    };
    Some([x(lo.x), y(lo.y), x(hi.x), y(hi.y)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantization_rejects_contours_that_touch_after_snapping() {
        let upper = [
            Point::new(2., 5.01),
            Point::new(6., 2.),
            Point::new(10., 5.01),
        ];
        let lower = |top| [Point::new(6., top), Point::new(9., 9.), Point::new(3., 9.)];
        let touching = lower(5.09);
        assert_eq!(contours_cross(&upper, &touching), Some(false));
        assert!(QuantizedContour::new(&upper, &touching, false, false).is_none());
        assert!(QuantizedContour::new(&upper, &lower(5.3), false, false).is_some());
    }

    #[test]
    fn crossing_row_work_is_bounded() {
        let edges = [
            QuantizedLine {
                points: [4., 0., 9., 64.],
                slope: 5_120,
                ..QuantizedLine::default()
            },
            QuantizedLine {
                points: [9., 0., 4., 64.],
                slope: -5_120,
                ..QuantizedLine::default()
            },
        ];
        assert_eq!(
            CrossingRows::new(&mut edges.clone()).unwrap().phases.len(),
            64
        );
        let mut edges = edges;
        edges[1].points[3] = 64.25;
        assert!(CrossingRows::new(&mut edges).is_none());
    }
}
