//! Lazy measurement of the source contours, not the tessellated fill.

use super::{Path, PathBuilder};
use incular_core::Offset;
use kurbo::{CubicBez, Line, ParamCurve, ParamCurveDeriv, PathEl, Point, QuadBez, Vec2};

/// A sampled position and unit direction along one contour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathTangent {
    pub position: Offset,
    pub vector: Offset,
}

impl PathTangent {
    /// The reference tangent angle, in radians.
    #[must_use]
    pub fn angle(self) -> f32 {
        (-self.vector.y).atan2(self.vector.x)
    }
}

/// A lazy iterator over nonzero-length contours in an immutable snapshot.
#[derive(Clone)]
pub struct PathMetrics {
    path: Path,
    next_verb: usize,
    next_conic: usize,
    next_contour: usize,
    force_closed: bool,
}

/// Distance and tangent queries for a single measured contour.
#[derive(Clone, Debug)]
pub struct PathMetric {
    curves: Vec<MetricCurve>,
    samples: Vec<Sample>,
    length: f32,
    contour_index: usize,
    is_closed: bool,
}

impl PathMetrics {
    pub(super) fn new(path: Path, force_closed: bool) -> Self {
        let native_path = path.bez_path();
        let next_verb = if native_path.is_finite() {
            0
        } else {
            native_path.elements().len()
        };
        Self {
            path,
            next_verb,
            next_conic: 0,
            next_contour: 0,
            force_closed,
        }
    }
}

impl Iterator for PathMetrics {
    type Item = PathMetric;

    fn next(&mut self) -> Option<PathMetric> {
        let geometry = self.path.bez_path().elements();
        let conics = self.path.conic_spans();
        while let Some(el) = geometry.get(self.next_verb) {
            let PathEl::MoveTo(first) = *el else {
                self.next_verb += 1;
                continue;
            };
            let mut metric = PathMetric {
                curves: Vec::new(),
                samples: Vec::new(),
                length: 0.,
                contour_index: self.next_contour,
                is_closed: self.force_closed,
            };
            let mut current = first;
            self.next_verb += 1;
            while let Some(&el) = geometry.get(self.next_verb) {
                if let Some(span) = conics.get(self.next_conic)
                    && span.first == self.next_verb
                {
                    let end = geometry[span.end - 1].end_point().expect("conic endpoint");
                    metric.push(MetricCurve::Conic(current, span.control, end, span.weight));
                    current = end;
                    self.next_verb = span.end;
                    self.next_conic += 1;
                    continue;
                }
                let curve = match el {
                    PathEl::MoveTo(_) => break,
                    PathEl::ClosePath => {
                        metric.is_closed = true;
                        self.next_verb += 1;
                        break;
                    }
                    PathEl::LineTo(end) => MetricCurve::Line(Line::new(current, end)),
                    PathEl::QuadTo(control, end) => {
                        MetricCurve::Quad(QuadBez::new(current, control, end))
                    }
                    PathEl::CurveTo(a, b, end) => {
                        MetricCurve::Cubic(CubicBez::new(current, a, b, end))
                    }
                };
                current = curve.end();
                metric.push(curve);
                self.next_verb += 1;
            }
            if metric.is_closed {
                metric.push(MetricCurve::Line(Line::new(current, first)));
            }
            if metric.length.is_finite() && metric.length > 0. {
                self.next_contour += 1;
                return Some(metric);
            }
        }
        None
    }
}

impl std::iter::FusedIterator for PathMetrics {}

impl PathMetric {
    /// The measured contour length, including its closing line when closed.
    #[must_use]
    pub fn length(&self) -> f32 {
        self.length
    }

    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.is_closed
    }

    #[must_use]
    pub fn contour_index(&self) -> usize {
        self.contour_index
    }

    /// Samples the contour, clamping out-of-range offsets to its endpoints.
    /// NaN does not select a point. At a corner the incoming tangent wins.
    #[must_use]
    pub fn tangent_for_offset(&self, distance: f32) -> Option<PathTangent> {
        if distance.is_nan() {
            return None;
        }
        let distance = distance.clamp(0., self.length);
        let (id, t) = self.curve_at_distance(distance);
        let curve = self.curves[id];
        let derivative = curve.derivative(f64::from(t));
        let norm = derivative.hypot();
        let direction = if norm > 0. && norm.is_finite() {
            derivative / norm
        } else {
            Vec2::ZERO
        };
        Some(PathTangent {
            position: to_offset(curve.eval(f64::from(t))),
            vector: to_offset(direction.to_point()),
        })
    }

    /// Returns the measured interval as an open path, preserving source
    /// curves and including the closing line if the interval crosses it.
    /// Reversed or non-overlapping intervals return an empty path. When
    /// `start_with_move_to` is false, the first drawn command starts at the
    /// returned path's implicit origin rather than the sampled point.
    #[must_use]
    pub fn extract_path(&self, start: f32, end: f32, start_with_move_to: bool) -> Path {
        let mut result = Path::builder();
        if start.is_nan() || end.is_nan() {
            return result.build();
        }
        let start = start.max(0.);
        let end = end.min(self.length);
        if start > end {
            return result.build();
        }
        let (first, from) = self.curve_at_distance(start);
        let (last, through) = self.curve_at_distance(end);
        let mut at = to_offset(self.curves[first].eval(f64::from(from)));
        let mut has_start = start_with_move_to;
        if has_start {
            result.move_to(at);
        }
        for (id, curve) in self.curves.iter().enumerate().take(last + 1).skip(first) {
            let a = if id == first { f64::from(from) } else { 0. };
            let b = if id == last { f64::from(through) } else { 1. };
            if a == b {
                if has_start {
                    result.line_to(at);
                }
                continue;
            }
            at = curve.append_interval(&mut result, a, b);
            has_start = true;
        }
        result.build()
    }

    fn curve_at_distance(&self, distance: f32) -> (usize, f32) {
        let index = self
            .samples
            .partition_point(|sample| sample.distance < distance);
        let end = &self.samples[index];
        let (start_distance, start_t) = if index == 0 {
            (0., 0.)
        } else {
            let start = self.samples[index - 1];
            (
                start.distance,
                if start.curve == end.curve {
                    start.t
                } else {
                    0.
                },
            )
        };
        let t = start_t
            + (end.t - start_t) * (distance - start_distance) / (end.distance - start_distance);
        (end.curve, t.clamp(0., 1.))
    }

    fn push(&mut self, curve: MetricCurve) {
        let from = self.length;
        self.measure(curve, curve, 0., 1., 0);
        if self.length > from {
            self.curves.push(curve);
        }
    }

    fn measure(&mut self, source: MetricCurve, section: MetricCurve, a: f32, b: f32, depth: u8) {
        let (lo, hi) = if matches!(source, MetricCurve::Conic(..)) {
            (source.eval(f64::from(a)), source.eval(f64::from(b)))
        } else {
            (section.start(), section.end())
        };
        let middle = (a + b) * 0.5;
        let curved = match section {
            MetricCurve::Line(_) => false,
            MetricCurve::Quad(q) => max_component(q.eval(0.5) - lo.midpoint(hi)) > 0.5,
            MetricCurve::Cubic(c) => {
                max_component(c.p1 - lo.lerp(hi, 1. / 3.)) > 0.5
                    || max_component(c.p2 - lo.lerp(hi, 2. / 3.)) > 0.5
            }
            MetricCurve::Conic(..) => {
                max_component(source.eval(f64::from(middle)) - lo.midpoint(hi)) > 0.5
            }
        };
        if curved && depth < 8 {
            let (left, right) = section.halves();
            self.measure(source, left, a, middle, depth + 1);
            self.measure(source, right, middle, b, depth + 1);
        } else {
            let next = self.length + lo.distance(hi) as f32;
            if next > self.length {
                self.length = next;
                self.samples.push(Sample {
                    distance: next,
                    curve: self.curves.len(),
                    t: b,
                });
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Sample {
    distance: f32,
    curve: usize,
    t: f32,
}

#[derive(Clone, Copy, Debug)]
enum MetricCurve {
    Line(Line),
    Quad(QuadBez),
    Cubic(CubicBez),
    Conic(Point, Point, Point, f32),
}

impl MetricCurve {
    fn start(self) -> Point {
        match self {
            Self::Line(l) => l.p0,
            Self::Quad(q) => q.p0,
            Self::Cubic(c) => c.p0,
            Self::Conic(p, ..) => p,
        }
    }
    fn end(self) -> Point {
        match self {
            Self::Line(l) => l.p1,
            Self::Quad(q) => q.p2,
            Self::Cubic(c) => c.p3,
            Self::Conic(_, _, p, _) => p,
        }
    }
    fn halves(self) -> (Self, Self) {
        match self {
            Self::Quad(q) => {
                let (a, b) = q.subdivide();
                (Self::Quad(a), Self::Quad(b))
            }
            Self::Cubic(c) => {
                let (a, b) = c.subdivide();
                (Self::Cubic(a), Self::Cubic(b))
            }
            _ => (self, self),
        }
    }
    fn eval(self, t: f64) -> Point {
        if t == 0. {
            return self.start();
        }
        if t == 1. {
            return self.end();
        }
        match self {
            Self::Line(l) => l.eval(t),
            Self::Quad(q) => q.eval(t),
            Self::Cubic(c) => c.eval(t),
            Self::Conic(a, b, c, w) => {
                let s = 1. - t;
                let (aa, bb, cc) = (s * s, 2. * s * t * f64::from(w), t * t);
                ((a.to_vec2() * aa + b.to_vec2() * bb + c.to_vec2() * cc) / (aa + bb + cc))
                    .to_point()
            }
        }
    }
    fn append_interval(self, path: &mut PathBuilder, a: f64, b: f64) -> Offset {
        let end = to_offset(self.eval(b));
        match self {
            Self::Line(_) => {
                path.line_to(end);
            }
            Self::Quad(curve) => {
                let q = curve.subsegment(a..b);
                path.quadratic_to(to_offset(q.p1), end);
            }
            Self::Cubic(curve) => {
                let c = curve.subsegment(a..b);
                path.cubic_to(to_offset(c.p1), to_offset(c.p2), end);
            }
            Self::Conic(p, q, r, weight) => {
                if a == 0. && b == 1. {
                    path.conic_to(to_offset(q), end, weight);
                    return end;
                }
                // Reparameterize in homogeneous space, where a rational
                // quadratic is polynomial. Then normalize its endpoint
                // weights without changing the traced subarc.
                let w = f64::from(weight);
                let lift = |t: f64| {
                    let s = 1. - t;
                    let (u, v, z) = (s * s, 2. * w * s * t, t * t);
                    (
                        p.to_vec2() * u + q.to_vec2() * v + r.to_vec2() * z,
                        u + v + z,
                    )
                };
                let (start, w0) = lift(a);
                let (_, w2) = lift(b);
                let d =
                    (p.to_vec2() * (a - 1.) + q.to_vec2() * (w * (1. - 2. * a)) + r.to_vec2() * a)
                        * (b - a);
                let w1 = w0 + ((a - 1.) + w * (1. - 2. * a) + a) * (b - a);
                let control = ((start + d) / w1).to_point();
                path.conic_to(to_offset(control), end, (w1 / (w0 * w2).sqrt()) as f32);
            }
        }
        end
    }

    fn derivative(self, t: f64) -> Vec2 {
        match self {
            Self::Line(l) => l.p1 - l.p0,
            Self::Quad(q) if q.p1 == q.p0 && t == 0. || q.p1 == q.p2 && t == 1. => q.p2 - q.p0,
            Self::Quad(q) => q.deriv().eval(t).to_vec2(),
            Self::Cubic(c) if t == 0. && c.p1 == c.p0 => {
                if c.p2 == c.p0 {
                    c.p3 - c.p0
                } else {
                    c.p2 - c.p0
                }
            }
            Self::Cubic(c) if t == 1. && c.p2 == c.p3 => {
                if c.p1 == c.p3 {
                    c.p3 - c.p0
                } else {
                    c.p3 - c.p1
                }
            }
            Self::Cubic(c) => c.deriv().eval(t).to_vec2(),
            Self::Conic(a, b, c, w) => {
                let p = self.eval(t);
                let w = f64::from(w);
                2. * ((a - p) * (t - 1.) + (b - p) * (w * (1. - 2. * t)) + (c - p) * t)
            }
        }
    }
}

fn max_component(v: Vec2) -> f64 {
    v.x.abs().max(v.y.abs())
}
fn to_offset(point: Point) -> Offset {
    Offset::new(point.x as f32, point.y as f32)
}
