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

/// One small simple contour of straight edges, in positive device winding.
/// Curves, multiple contours, repeated vertices, and crossing edges keep
/// the general stencil path. A simple contour has the same interior under
/// either supported fill rule.
pub(crate) struct LinearClip {
    pub(crate) bounds: Rect,
    vertices: [Point; 8],
    len: usize,
}

impl LinearClip {
    pub(crate) fn new(path: &Path, transform: Transform, scale: f32) -> Option<Self> {
        if !scale.is_finite() || scale <= 0. || !transform.has_drawable_area() {
            return None;
        }
        let elements = path.bez_path().elements();
        if !(3..=9).contains(&elements.len()) {
            return None;
        }
        let mut vertices = [Point::ZERO; 8];
        let mut len = 0;
        let affine = transform.to_kurbo();
        for (index, el) in elements.iter().enumerate() {
            let p = match *el {
                PathEl::MoveTo(p) if index == 0 => p,
                PathEl::LineTo(p) if index > 0 => p,
                PathEl::ClosePath if index + 1 == elements.len() => break,
                _ => return None,
            };
            let p = ((affine * p).to_vec2() * f64::from(scale)).to_point();
            if !p.is_finite()
                || p.x.abs().max(p.y.abs()) > 65_536.
                || vertices[..len].iter().any(|q| (p - *q).hypot2() < 1e-12)
            {
                return None;
            }
            *vertices.get_mut(len)? = p;
            len += 1;
        }
        if len < 3 {
            return None;
        }
        let contour = &mut vertices[..len];
        // Reject any self-intersection, including a nonadjacent vertex
        // touching an edge. At adjacent edges, reject backtracking as well
        // as degenerate turns, which keeps the fragment winding unambiguous.
        let side = |a: Point, b: Point, c: Point| (b - a).cross(c - a);
        for i in 0..len {
            let a = contour[i];
            let b = contour[(i + 1) % len];
            if side(a, b, contour[(i + 2) % len]).abs() <= 1e-8 {
                return None;
            }
            for j in (i + 2)..len {
                if i == 0 && j + 1 == len {
                    continue;
                }
                let c = contour[j];
                let d = contour[(j + 1) % len];
                let overlap =
                    |a: f64, b: f64, c: f64, d: f64| a.min(b) <= c.max(d) && c.min(d) <= a.max(b);
                if overlap(a.x, b.x, c.x, d.x)
                    && overlap(a.y, b.y, c.y, d.y)
                    && side(a, b, c) * side(a, b, d) <= 0.
                    && side(c, d, a) * side(c, d, b) <= 0.
                {
                    return None;
                }
            }
        }
        // Reject silhouettes whose signed area collapses after placement.
        let origin = contour[0];
        let area: f64 = contour[1..]
            .windows(2)
            .map(|pair| side(origin, pair[0], pair[1]))
            .sum();
        if area.abs() <= 1e-8 {
            return None;
        }
        if area < 0. {
            contour.reverse();
        }
        Some(Self {
            bounds: transform.try_transform_rect_bbox(path.tight_bounds()?)?,
            vertices,
            len,
        })
    }

    pub(crate) fn edges(&self) -> impl Iterator<Item = [f32; 4]> + '_ {
        (0..self.len).map(|i| {
            let a = self.vertices[i];
            let b = self.vertices[(i + 1) % self.len];
            [a.x as f32, a.y as f32, b.x as f32, b.y as f32]
        })
    }

    pub(crate) fn len(&self) -> usize {
        self.len
    }
}
