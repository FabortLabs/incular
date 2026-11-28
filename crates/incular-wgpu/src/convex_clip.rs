//! Bounded analytic coverage geometry for a single convex linear contour.
//! More complex paths keep the exact stencil representation.

use incular_core::{Rect, Transform};
use incular_rendering::Path;
use kurbo::{PathEl, Point, Vec2};

const MAX_EDGES: usize = 16;

#[derive(Clone, Copy, Default)]
pub(crate) struct ClipPlane {
    /// A point on the edge in framebuffer pixels.
    pub(crate) anchor: [f32; 2],
    /// Outward unit normal in framebuffer pixels.
    pub(crate) normal: [f32; 2],
}

pub(crate) struct ConvexClip {
    pub(crate) bounds: Rect,
    planes: [ClipPlane; MAX_EDGES],
    len: usize,
}

impl ConvexClip {
    pub(crate) fn new(path: &Path, transform: Transform, scale: f32) -> Option<Self> {
        if !(scale.is_finite() && scale > 0. && transform.has_drawable_area()) {
            return None;
        }
        let elements = path.bez_path().elements();
        if elements.len() > MAX_EDGES + 2 {
            return None;
        }
        let mut vertices = [Point::ZERO; MAX_EDGES + 1];
        let mut count = 0;
        let mut closed = false;
        for (i, command) in elements.iter().enumerate() {
            match *command {
                PathEl::MoveTo(point) if i == 0 => {
                    vertices[0] = point;
                    count = 1;
                }
                PathEl::LineTo(point) if count != 0 && !closed => {
                    if point != vertices[count - 1] {
                        *vertices.get_mut(count)? = point;
                        count += 1;
                    }
                }
                PathEl::ClosePath if count != 0 && !closed => closed = true,
                _ => return None,
            }
        }
        // Fill implicitly closes its final contour, even without ClosePath.
        if count > 1 && vertices[count - 1] == vertices[0] {
            count -= 1;
        }
        if !(3..=MAX_EDGES).contains(&count) {
            return None;
        }
        let vertices = &mut vertices[..count];
        let affine = transform.to_kurbo();
        let pixel_scale = f64::from(scale);
        for point in vertices.iter_mut() {
            *point = ((affine * *point).to_vec2() * pixel_scale).to_point();
            // The shader uses f32 pixel coordinates. Large offsets that
            // cannot resolve a subpixel must fall back to the hard mask.
            if !point.is_finite() || point.x.abs().max(point.y.abs()) > (1 << 20) as f64 {
                return None;
            }
        }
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
        Some(Self {
            bounds: transform.try_transform_rect_bbox(path.tight_bounds()?)?,
            planes,
            len: count,
        })
    }

    pub(crate) fn planes(&self) -> &[ClipPlane] {
        &self.planes[..self.len]
    }
}
