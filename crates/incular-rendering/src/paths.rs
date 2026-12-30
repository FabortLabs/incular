use crate::geometry::{CornerRadii, RRect, RSuperellipse};
use crate::paint::FillRule;
use incular_core::{IdGenerator, Offset, Rect, Size, Transform};
use kurbo::{BezPath, Line, PathEl, PathSeg, Point, RoundedRect, RoundedRectRadii, Shape};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError, Weak};

#[path = "path_metrics.rs"]
mod metrics;
pub use metrics::{PathMetric, PathMetrics, PathTangent};

static NEXT_PATH_ID: IdGenerator = IdGenerator::new();

pub(crate) fn next_path_id() -> PathId {
    PathId(NEXT_PATH_ID.next())
}

/// Stable identity for immutable path geometry. It deliberately does not
/// encode paint, placement, or transforms.
///
/// Identity follows geometry: while a path is alive, building the same
/// segments again yields the same identity, so a repaint that records
/// unchanged shapes keeps every cache keyed by it (tessellated meshes, GPU
/// buffers, retained pictures) instead of minting replacements.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PathId(u64);
#[derive(Clone, Debug)]
pub struct Path {
    id: PathId,
    geometry: Arc<PathGeometry>,
    fill_rule: FillRule,
    elliptical_rrect: Option<Arc<EllipticalRRectClip>>,
    conics: Option<Arc<ConicPathMetadata>>,
}
#[derive(Debug)]
struct PathGeometry {
    id: PathId,
    path: BezPath,
    implicit_fill_edges: Box<[Line]>,
    tight_bounds: Option<Rect>,
    control_bounds: OnceLock<Option<Rect>>,
    rectilinear_fill: OnceLock<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct ConicSpan {
    first: usize,
    end: usize,
    control: Point,
    weight: f32,
}

#[derive(Debug)]
struct ConicPathMetadata {
    spans: Box<[ConicSpan]>,
    control_bounds: OnceLock<Option<Rect>>,
}
/// Analytic form of a path constructed as a rounded rectangle. Radii
/// are normalized and ordered clockwise from the top left. Placement is
/// retained separately when the path's segments are transformed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EllipticalRRectClip {
    pub rect: Rect,
    pub radii: [[f32; 2]; 4],
    pub transform: Transform,
}

/// Geometry is interned independently of the fill rule and analytic
/// representation. Retained clip comparisons account for all three.
impl PartialEq for Path {
    fn eq(&self, other: &Self) -> bool {
        self.id() == other.id()
            && self.fill_rule == other.fill_rule
            && self.elliptical_rrect == other.elliptical_rrect
            && match (&self.conics, &other.conics) {
                (None, None) => true,
                (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a.spans == b.spans,
                _ => false,
            }
    }
}

/// Geometry hashes are already mixed; the table uses them as they are.
#[derive(Default)]
struct PassThroughHasher(u64);

impl Hasher for PassThroughHasher {
    fn write(&mut self, _bytes: &[u8]) {
        unreachable!("geometry hashes are written as one u64");
    }
    fn write_u64(&mut self, value: u64) {
        self.0 = value;
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

/// Process-wide table of live path geometry, one entry per geometry hash.
/// Entries hold weak references: a geometry stays interned exactly as long
/// as some [`Path`] owns it, and dead entries are swept as the table grows.
#[derive(Default)]
struct InternTable {
    paths: HashMap<u64, Weak<PathGeometry>, BuildHasherDefault<PassThroughHasher>>,
    sweep_at: usize,
}

impl InternTable {
    /// Entries the table may hold before its first sweep.
    const MIN_SWEEP: usize = 256;

    /// The live path owning `path`'s geometry, or `path` itself under a
    /// fresh identity.
    fn intern(&mut self, path: BezPath) -> Path {
        let hash = geometry_hash(path.elements());
        if let Some(geometry) = self.paths.get(&hash).and_then(Weak::upgrade)
            && geometry.path.elements() == path.elements()
        {
            return Path {
                id: geometry.id,
                geometry,
                fill_rule: FillRule::NonZero,
                elliptical_rrect: None,
                conics: None,
            };
        }
        if self.paths.len() >= self.sweep_at.max(Self::MIN_SWEEP) {
            // Drop entries whose geometry no path owns any more. Sweeping
            // only once the table has doubled keeps inserts amortized O(1).
            self.paths
                .retain(|_, geometry| geometry.strong_count() != 0);
            self.sweep_at = self.paths.len().saturating_mul(2);
        }
        let geometry = Arc::new(PathGeometry {
            id: next_path_id(),
            tight_bounds: tight_path_bounds(&path),
            implicit_fill_edges: implicit_fill_edges(&path),
            control_bounds: OnceLock::new(),
            rectilinear_fill: OnceLock::new(),
            path,
        });
        // A dead entry is replaced. So is a live one whose geometry merely
        // shares the hash, without changing its existing identity.
        self.paths.insert(hash, Arc::downgrade(&geometry));
        Path {
            id: geometry.id,
            geometry,
            fill_rule: FillRule::NonZero,
            elliptical_rrect: None,
            conics: None,
        }
    }
}

static INTERNED_PATHS: LazyLock<Mutex<InternTable>> = LazyLock::new(Mutex::default);

/// Hash of the segments' kinds and coordinate bit patterns. Geometry that
/// differs only in the sign of a zero hashes apart and keeps its own
/// identity.
fn geometry_hash(elements: &[PathEl]) -> u64 {
    const SEED: u64 = 0x517c_c1b7_2722_0a95;
    fn add(hash: u64, word: u64) -> u64 {
        (hash.rotate_left(5) ^ word).wrapping_mul(SEED)
    }
    fn point(hash: u64, point: Point) -> u64 {
        add(add(hash, point.x.to_bits()), point.y.to_bits())
    }
    let mut hash = elements.len() as u64;
    for element in elements {
        hash = match *element {
            PathEl::MoveTo(p) => point(add(hash, 1), p),
            PathEl::LineTo(p) => point(add(hash, 2), p),
            PathEl::QuadTo(a, p) => point(point(add(hash, 3), a), p),
            PathEl::CurveTo(a, b, p) => point(point(point(add(hash, 4), a), b), p),
            PathEl::ClosePath => add(hash, 5),
        };
    }
    hash ^ (hash >> 32)
}

/// `None` for bounds that single precision can't hold.
fn as_rect(bounds: kurbo::Rect) -> Option<Rect> {
    let origin = Offset::new(bounds.x0 as f32, bounds.y0 as f32);
    let size = Size::maybe_new(bounds.width() as f32, bounds.height() as f32)?;
    (origin.x.is_finite() && origin.y.is_finite()).then(|| Rect::from_origin_size(origin, size))
}

fn tight_path_bounds(path: &BezPath) -> Option<Rect> {
    if path.is_empty() || !path.is_finite() {
        return None;
    }
    as_rect(path.bounding_box())
}

// WGPU implicitly closes fill contours. Cache the missing ray-crossing
// edges once per unique outline so CPU hit tests use the same geometry.
// Closed paths allocate no edges and run no extra edge tests.
fn implicit_fill_edges(path: &BezPath) -> Box<[Line]> {
    let mut edges = Vec::new();
    let mut contour: Option<(Point, Point)> = None;
    let mut finish = |contour: Option<(Point, Point)>| {
        if let Some((first, last)) = contour
            && first.y != last.y
            && first.is_finite()
            && last.is_finite()
        {
            edges.push(Line::new(last, first));
        }
    };
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(start) => {
                finish(contour.replace((start, start)));
            }
            PathEl::ClosePath => contour = None,
            _ => {
                if let Some((_, last)) = contour.as_mut()
                    && let Some(end) = el.end_point()
                {
                    *last = end;
                }
            }
        }
    }
    finish(contour);
    edges.into_boxed_slice()
}

fn fill_edge_winding(line: &Line, point: Point) -> i32 {
    let Line { p0: a, p1: b } = *line;
    let (low, high, sign) = if a.y < b.y { (a, b, -1) } else { (b, a, 1) };
    // Same half-open Y interval and leftward ray as Kurbo's existing winding.
    if !(low.y..high.y).contains(&point.y) {
        return 0;
    }
    let crossing = (high.x - low.x) * ((point.y - low.y) / (high.y - low.y)) + low.x;
    if point.x >= crossing { sign } else { 0 }
}

// Exact edge fallback for a single line contour, including its implicit
// closing edge. Repeated segments and intersections are left to winding.
fn on_single_polygon_edge(path: &BezPath, point: Point) -> bool {
    let [PathEl::MoveTo(first), remainder @ ..] = path.elements() else {
        return false;
    };
    let open = !matches!(remainder.last(), Some(PathEl::ClosePath));
    let edges = if open {
        remainder
    } else {
        &remainder[..remainder.len() - 1]
    };
    if edges.len() < 2 || edges.iter().any(|edge| !matches!(edge, PathEl::LineTo(_))) {
        return false;
    }
    let implicit = open.then(|| {
        PathSeg::Line(Line::new(
            edges
                .last()
                .and_then(PathEl::end_point)
                .expect("line endpoint"),
            *first,
        ))
    });
    path.segments()
        .chain(implicit)
        .filter(|segment| {
            let PathSeg::Line(line) = segment else {
                return false;
            };
            let direction = line.p1 - line.p0;
            let offset = point - line.p0;
            let distance = offset.dot(direction);
            direction.cross(offset) == 0. && distance > 0. && distance < direction.hypot2()
        })
        .take(2)
        .count()
        == 1
}

impl Path {
    #[must_use]
    pub fn builder() -> PathBuilder {
        PathBuilder::default()
    }
    #[must_use]
    pub fn bez_path(&self) -> &BezPath {
        &self.geometry.path
    }
    /// Lazily measures successive contours. Forced closure contributes to
    /// measurement only; the retained path and its stroke are unchanged.
    #[must_use]
    pub fn compute_metrics(&self, force_closed: bool) -> PathMetrics {
        PathMetrics::new(self.clone(), force_closed)
    }

    /// Whether all explicit and implicit fill edges follow a local coordinate axis.
    #[must_use]
    pub fn is_rectilinear_fill(&self) -> bool {
        *self.geometry.rectilinear_fill.get_or_init(|| {
            let axis = |line: Line| line.p0.x == line.p1.x || line.p0.y == line.p1.y;
            self.bez_path()
                .segments()
                .all(|segment| matches!(segment, kurbo::PathSeg::Line(line) if axis(line)))
                && self.geometry.implicit_fill_edges.iter().copied().all(axis)
        })
    }

    /// Flutter's `Path.getBounds`: encloses the endpoints and Bézier control
    /// points. Returns no rectangle for an empty or non-finite path.
    #[must_use]
    pub fn bounds(&self) -> Option<Rect> {
        if let Some(conics) = &self.conics {
            return *conics
                .control_bounds
                .get_or_init(|| self.source_control_bounds(&conics.spans));
        }
        *self.geometry.control_bounds.get_or_init(|| {
            let path = self.bez_path();
            let elements = path.elements();
            if reported_control_count(elements) < elements.len() {
                self.source_control_bounds(&[])
            } else {
                (!elements.is_empty() && path.is_finite())
                    .then(|| as_rect(path.control_box()))
                    .flatten()
            }
        })
    }

    fn conic_spans(&self) -> &[ConicSpan] {
        self.conics.as_ref().map_or(&[], |conics| &conics.spans)
    }

    fn with_conic_spans(mut self, spans: Vec<ConicSpan>) -> Self {
        self.conics = (!spans.is_empty()).then(|| {
            Arc::new(ConicPathMetadata {
                spans: spans.into_boxed_slice(),
                control_bounds: OnceLock::new(),
            })
        });
        self
    }

    fn source_control_bounds(&self, conics: &[ConicSpan]) -> Option<Rect> {
        let path = self.bez_path();
        if !path.is_finite() {
            return None;
        }
        let mut bounds: Option<kurbo::Rect> = None;
        let mut add = |point| {
            bounds = Some(
                bounds.map_or(kurbo::Rect::from_points(point, point), |bounds| {
                    bounds.union_pt(point)
                }),
            );
        };
        // Replace each expanded run by the original rational control and
        // endpoint. The cubics are a mesh representation, not input verbs.
        let mut spans = conics.iter().peekable();
        let elements = path.elements();
        for (index, element) in elements[..reported_control_count(elements)]
            .iter()
            .enumerate()
        {
            if let Some(span) = spans.peek()
                && index >= span.first
            {
                if index == span.first {
                    add(span.control);
                }
                if index + 1 == span.end {
                    if let Some(end) = element.end_point() {
                        add(end);
                    }
                    spans.next();
                }
                continue;
            }
            match *element {
                PathEl::MoveTo(p) | PathEl::LineTo(p) => add(p),
                PathEl::QuadTo(c, p) => {
                    add(c);
                    add(p);
                }
                PathEl::CurveTo(a, b, p) => {
                    add(a);
                    add(b);
                    add(p);
                }
                PathEl::ClosePath => {}
            }
        }
        bounds.and_then(as_rect)
    }
    /// Tight bounds of the actual curve geometry, for culling and paint damage.
    #[must_use]
    pub fn tight_bounds(&self) -> Option<Rect> {
        self.geometry.tight_bounds
    }
    #[must_use]
    pub const fn id(&self) -> PathId {
        self.id
    }
    /// How the immutable geometry determines filled area. The default is
    /// nonzero winding, as on Flutter paths.
    #[must_use]
    pub const fn fill_rule(&self) -> FillRule {
        self.fill_rule
    }

    /// Changes the fill interpretation without modifying or reinterning the
    /// path's shared geometry.
    pub fn set_fill_rule(&mut self, rule: FillRule) {
        self.fill_rule = rule;
    }

    #[must_use]
    pub fn with_fill_rule(mut self, rule: FillRule) -> Self {
        self.set_fill_rule(rule);
        self
    }

    /// Tests containment under the path's own fill rule.
    #[must_use]
    pub fn contains_filled(&self, point: Offset) -> bool {
        self.contains(point, self.fill_rule)
    }

    pub(crate) fn closed_rectangle_corners(&self) -> Option<(Point, Point)> {
        let [
            PathEl::MoveTo(a),
            PathEl::LineTo(b),
            PathEl::LineTo(c),
            PathEl::LineTo(d),
            PathEl::ClosePath,
        ] = self.bez_path().elements()
        else {
            return None;
        };
        let axis_aligned = (a.x == b.x && b.y == c.y && c.x == d.x && d.y == a.y)
            || (a.y == b.y && b.x == c.x && c.y == d.y && d.x == a.x);
        (axis_aligned && a.x != c.x && a.y != c.y && a.is_finite() && c.is_finite())
            .then_some((*a, *c))
    }

    /// Renderer-neutral filled-path containment. Single rectangular edges
    /// and extremal joins of a lone filled contour are inclusive as in
    /// Flutter. Open contours close for the fill test without changing
    /// their stroked outline.
    #[must_use]
    pub fn contains(&self, point: Offset, rule: FillRule) -> bool {
        let offset = point;
        let point = Point::new(f64::from(point.x), f64::from(point.y));
        if let Some((a, c)) = self.closed_rectangle_corners() {
            return point.x >= a.x.min(c.x)
                && point.x <= a.x.max(c.x)
                && point.y >= a.y.min(c.y)
                && point.y <= a.y.max(c.y);
        }
        let winding = self.bez_path().winding(point)
            + self
                .geometry
                .implicit_fill_edges
                .iter()
                .map(|edge| fill_edge_winding(edge, point))
                .sum::<i32>();
        let inside = match rule {
            FillRule::NonZero => winding != 0,
            FillRule::EvenOdd => winding.unsigned_abs() % 2 == 1,
        };
        if inside {
            return true;
        }

        // Winding deliberately skips tangent joins. Preserve Flutter's
        // inclusive cardinal boundary on an oval (and equivalent single
        // closed contours) without filling a degenerate path or turning
        // matching edges of two cancelling contours into solid pixels.
        let Some(bounds) = self.tight_bounds() else {
            return false;
        };
        if bounds.size.width <= 0. || bounds.size.height <= 0. || !bounds.contains(offset) {
            return false;
        }
        if on_single_polygon_edge(self.bez_path(), point) {
            return true;
        }
        if !(offset.x == bounds.origin.x
            || offset.x == bounds.origin.x + bounds.size.width
            || offset.y == bounds.origin.y
            || offset.y == bounds.origin.y + bounds.size.height)
        {
            return false;
        }
        let elements = self.bez_path().elements();
        matches!(elements, [PathEl::MoveTo(_), _, .., PathEl::ClosePath])
            && elements
                .iter()
                .any(|segment| segment.end_point() == Some(point))
            && !elements[1..]
                .iter()
                .any(|segment| matches!(segment, PathEl::MoveTo(_)))
            && self.bez_path().area().abs() > 0.
    }

    /// Wraps an already-built Bézier path. Geometry some live path already
    /// owns is shared with it, identity and bounds included; anything else
    /// gets a fresh identity. Clip fallbacks convert analytic shapes through
    /// here; every other construction keeps its existing entry point.
    pub(crate) fn from_bez_path(path: BezPath) -> Self {
        // Poisoning cannot leave the table inconsistent: every entry is
        // complete before it is inserted.
        INTERNED_PATHS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .intern(path)
    }

    /// The part of `outer` outside `inner` under the non-zero rule: Flutter's
    /// even-odd `Path()..addRect(outer)..addPath(inner)` for an `inner` path
    /// of one winding inside `outer`. `inner` is wound against the rectangle.
    #[must_use]
    pub fn rect_excluding(outer: Rect, inner: &Self) -> Self {
        let left = f64::from(outer.origin.x);
        let top = f64::from(outer.origin.y);
        let right = left + f64::from(outer.size.width);
        let bottom = top + f64::from(outer.size.height);
        let mut path = BezPath::new();
        path.move_to((left, top));
        path.line_to((right, top));
        path.line_to((right, bottom));
        path.line_to((left, bottom));
        path.close_path();
        let mut hole = inner.bez_path().clone();
        if hole.area().signum() == path.area().signum() {
            hole = hole.reverse_subpaths();
        }
        path.extend(hole);
        Self::from_bez_path(path)
    }

    /// A clockwise rounded rectangle with independent x/y radii at each
    /// corner. Adjacent radii that exceed an edge are scaled as a group.
    #[must_use]
    pub fn elliptical_rounded_rect(rect: Rect, radii: [[f32; 2]; 4]) -> Self {
        let (left, top) = (rect.origin.x, rect.origin.y);
        let (width, height) = (rect.size.width.max(0.), rect.size.height.max(0.));
        let (right, bottom) = (left + width, top + height);
        let [tl, tr, br, bl] = radii.map(|[x, y]| [x.max(0.), y.max(0.)]);
        let mut scale: f32 = 1.;
        for (sum, limit) in [
            (tl[0] + tr[0], width),
            (bl[0] + br[0], width),
            (tl[1] + bl[1], height),
            (tr[1] + br[1], height),
        ] {
            if sum > limit && sum > 0. {
                scale = scale.min(limit / sum);
            }
        }
        let radii = [tl, tr, br, bl].map(|[x, y]| [x * scale, y * scale]);
        let [tl, tr, br, bl] = radii;
        let weight = std::f32::consts::FRAC_1_SQRT_2;
        let mut builder = Self::builder();
        builder
            .move_to(Offset::new(left + tl[0], top))
            .line_to(Offset::new(right - tr[0], top))
            .conic_to(
                Offset::new(right, top),
                Offset::new(right, top + tr[1]),
                weight,
            )
            .line_to(Offset::new(right, bottom - br[1]))
            .conic_to(
                Offset::new(right, bottom),
                Offset::new(right - br[0], bottom),
                weight,
            )
            .line_to(Offset::new(left + bl[0], bottom))
            .conic_to(
                Offset::new(left, bottom),
                Offset::new(left, bottom - bl[1]),
                weight,
            )
            .line_to(Offset::new(left, top + tl[1]))
            .conic_to(
                Offset::new(left, top),
                Offset::new(left + tl[0], top),
                weight,
            )
            .close();
        let mut path = builder.build();
        if width > 0. && height > 0. && radii.iter().flatten().all(|axis| axis.is_finite()) {
            path.elliptical_rrect = Some(Arc::new(EllipticalRRectClip {
                rect,
                radii,
                transform: Transform::IDENTITY,
            }));
        }
        path
    }

    /// Recognizes a single closed, axis-aligned oval from its four exact
    /// quarter conics. Additional contours, lines, and arbitrary curves
    /// are not inferred from their bounds.
    #[doc(hidden)]
    #[must_use]
    pub fn axis_aligned_oval_bounds(&self) -> Option<Rect> {
        let [a, b, c, d] = self.conic_spans() else {
            return None;
        };
        let elements = self.bez_path().elements();
        let Some(PathEl::MoveTo(start)) = elements.first() else {
            return None;
        };
        if a.first != 1
            || a.end != b.first
            || b.end != c.first
            || c.end != d.first
            || elements.get(d.end..) != Some(&[PathEl::ClosePath])
        {
            return None;
        }
        let spans = [a, b, c, d];
        let ends = spans.map(|span| elements[span.end - 1].end_point());
        let [Some(e0), Some(e1), Some(e2), Some(e3)] = ends else {
            return None;
        };
        if e3 != *start
            || spans
                .iter()
                .any(|span| span.weight != std::f32::consts::FRAC_1_SQRT_2)
        {
            return None;
        }
        let ends = [e0, e1, e2, e3];
        let mut left = f64::INFINITY;
        let mut top = f64::INFINITY;
        let mut right = f64::NEG_INFINITY;
        let mut bottom = f64::NEG_INFINITY;
        for end in ends {
            if !end.is_finite() {
                return None;
            }
            left = left.min(end.x);
            top = top.min(end.y);
            right = right.max(end.x);
            bottom = bottom.max(end.y);
        }
        if right <= left || bottom <= top {
            return None;
        }
        let vertical = |p: Point| p.y == top || p.y == bottom;
        let horizontal = |p: Point| p.x == left || p.x == right;
        // Constructors may round the midpoint to f32 before recording
        // it. Match that exact value, not a geometric tolerance.
        let mx = ((left as f32 + right as f32) * 0.5) as f64;
        let my = ((top as f32 + bottom as f32) * 0.5) as f64;
        for (i, &to) in ends.iter().enumerate() {
            let from = ends[(i + 3) % 4];
            let (x, y) = if vertical(from) && from.x == mx && horizontal(to) && to.y == my {
                (to.x, from.y)
            } else if vertical(to) && to.x == mx && horizontal(from) && from.y == my {
                (from.x, to.y)
            } else {
                return None;
            };
            if spans[i].control != Point::new(x, y) || ends[(i + 2) % 4] == to {
                return None;
            }
        }
        as_rect(kurbo::Rect::new(left, top, right, bottom))
    }

    /// Returns the analytic shape only if this path was built as a rounded
    /// rectangle (a generic contour is never guessed from its bounds).
    #[must_use]
    pub fn elliptical_rrect_clip(&self) -> Option<&EllipticalRRectClip> {
        self.elliptical_rrect.as_deref()
    }

    /// Returns a copy of this path with an affine transform applied to its
    /// geometry.  The result is a distinct immutable mesh candidate, sharing
    /// identity only with live paths of that same geometry.  This is used by
    /// higher-level icon primitives to fit a canonical 24px path into the
    /// requested logical size without changing pointer/layout coordinates.
    #[must_use]
    pub fn transformed(&self, transform: Transform) -> Self {
        let mut path = self.bez_path().clone();
        let affine = transform.to_kurbo();
        path.apply_affine(affine);
        let spans = self
            .conic_spans()
            .iter()
            .map(|span| ConicSpan {
                control: affine * span.control,
                ..*span
            })
            .collect();
        let mut transformed = Self::from_bez_path(path)
            .with_fill_rule(self.fill_rule)
            .with_conic_spans(spans);
        transformed.elliptical_rrect = self.elliptical_rrect.as_ref().map(|shape| {
            Arc::new(EllipticalRRectClip {
                transform: transform.then(shape.transform),
                ..**shape
            })
        });
        transformed
    }
}
impl Default for Path {
    fn default() -> Self {
        PathBuilder::default().build()
    }
}
/// Options for an SVG-style elliptical arc to an endpoint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArcToPointOptions {
    /// Horizontal and vertical radii. A negative component is treated as
    /// its magnitude; either zero component makes the arc a straight line.
    pub radius: Offset,
    /// Clockwise rotation of the ellipse axis in degrees.
    pub rotation_degrees: f32,
    /// Use the longer of the two possible arcs.
    pub large_arc: bool,
    /// Sweep clockwise in screen coordinates.
    pub clockwise: bool,
}

impl Default for ArcToPointOptions {
    fn default() -> Self {
        Self {
            radius: Offset::ZERO,
            rotation_degrees: 0.,
            large_arc: false,
            clockwise: true,
        }
    }
}

#[derive(Default)]
pub struct PathBuilder {
    path: BezPath,
    conics: Vec<ConicSpan>,
}
impl PathBuilder {
    fn current_point(&self) -> Point {
        let elements = self.path.elements();
        match elements.last() {
            None => Point::ORIGIN,
            Some(PathEl::ClosePath) => elements
                .iter()
                .rev()
                .find_map(|element| match element {
                    PathEl::MoveTo(start) => Some(*start),
                    _ => None,
                })
                .unwrap_or(Point::ORIGIN),
            Some(element) => element.end_point().unwrap_or(Point::ORIGIN),
        }
    }

    /// Flutter begins an implicit contour at zero, or at the starting point
    /// of the contour just closed. A drawable Kurbo contour needs that move.
    fn ensure_open_contour(&mut self) {
        if matches!(self.path.elements().last(), None | Some(PathEl::ClosePath)) {
            self.path.move_to(self.current_point());
        }
    }

    pub fn move_to(&mut self, p: Offset) -> &mut Self {
        if let Some(PathEl::MoveTo(current)) = self.path.elements_mut().last_mut() {
            // An undrawn contour contributes only its last move to Flutter's
            // bounds. Replacing it also preserves the recorded span indices.
            *current = point(p);
        } else {
            self.path.move_to(point(p));
        }
        self
    }
    /// Starts a contour at an offset from the current point.
    pub fn relative_move_to(&mut self, delta: Offset) -> &mut Self {
        self.move_to(relative_point(self.current_point(), delta))
    }

    pub fn line_to(&mut self, p: Offset) -> &mut Self {
        self.ensure_open_contour();
        self.path.line_to(point(p));
        self
    }
    /// Adds a line to an offset from the current point.
    pub fn relative_line_to(&mut self, delta: Offset) -> &mut Self {
        self.line_to(relative_point(self.current_point(), delta))
    }

    pub fn quadratic_to(&mut self, c: Offset, p: Offset) -> &mut Self {
        self.ensure_open_contour();
        self.path.quad_to(point(c), point(p));
        self
    }
    /// Adds a quadratic with both offsets relative to the original point.
    pub fn relative_quadratic_to(&mut self, control: Offset, end: Offset) -> &mut Self {
        let origin = self.current_point();
        self.quadratic_to(relative_point(origin, control), relative_point(origin, end))
    }

    pub fn cubic_to(&mut self, a: Offset, b: Offset, p: Offset) -> &mut Self {
        self.ensure_open_contour();
        self.path.curve_to(point(a), point(b), point(p));
        self
    }
    /// Adds a cubic with all three offsets relative to the original point.
    pub fn relative_cubic_to(&mut self, a: Offset, b: Offset, end: Offset) -> &mut Self {
        let origin = self.current_point();
        self.cubic_to(
            relative_point(origin, a),
            relative_point(origin, b),
            relative_point(origin, end),
        )
    }

    /// Flutter `Path.conicTo`: a rational quadratic Bézier with weight
    /// `weight`, drawn as cubics. The conic is halved twice (Skia's
    /// `SkConic::chop`) and each quarter becomes the cubic whose handles
    /// sit `4w / (3(1 + w))` of the way to its control point: for a
    /// circular arc of angle θ (weight `cos(θ/2)`) that is the usual
    /// `(4/3)·tan(θ/4)·r` handle length.
    pub fn conic_to(&mut self, control: Offset, end: Offset, weight: f32) -> &mut Self {
        if weight <= 0. {
            return self.line_to(end);
        }
        if !weight.is_finite() {
            return self.line_to(control).line_to(end);
        }
        if weight == 1. {
            return self.quadratic_to(control, end);
        }
        self.ensure_open_contour();
        let start = self
            .path
            .elements()
            .last()
            .and_then(PathEl::end_point)
            .expect("drawing has an open contour");
        let weight = f64::from(weight);
        fn append_conic(
            path: &mut BezPath,
            p0: Point,
            p1: Point,
            p2: Point,
            weight: f64,
            depth: u8,
        ) {
            if depth == 0 {
                let k = 4.0 * weight / (3.0 * (1.0 + weight));
                path.curve_to(p0.lerp(p1, k), p2.lerp(p1, k), p2);
                return;
            }
            let scale = 1.0 / (1.0 + weight);
            let middle = ((p0.to_vec2() + p1.to_vec2() * (2.0 * weight) + p2.to_vec2())
                * (0.5 * scale))
                .to_point();
            let half = ((1.0 + weight) / 2.0).sqrt();
            let left_control = ((p0.to_vec2() + p1.to_vec2() * weight) * scale).to_point();
            let right_control = ((p1.to_vec2() * weight + p2.to_vec2()) * scale).to_point();
            append_conic(path, p0, left_control, middle, half, depth - 1);
            append_conic(path, middle, right_control, p2, half, depth - 1);
        }
        let first = self.path.elements().len();
        let control = point(control);
        append_conic(&mut self.path, start, control, point(end), weight, 2);
        self.conics.push(ConicSpan {
            first,
            end: self.path.elements().len(),
            control,
            weight: weight as f32,
        });
        self
    }

    /// Adds a conic with its control and endpoint relative to the current point.
    pub fn relative_conic_to(&mut self, control: Offset, end: Offset, weight: f32) -> &mut Self {
        let origin = self.current_point();
        self.conic_to(
            relative_point(origin, control),
            relative_point(origin, end),
            weight,
        )
    }

    /// Traces an oval arc from `start_angle` through `sweep_angle` in radians.
    /// Positive angles are clockwise from the right edge. A nonempty path
    /// connects to the arc unless `force_move_to` starts a separate contour.
    pub fn arc_to(
        &mut self,
        oval: Rect,
        start_angle: f32,
        sweep_angle: f32,
        force_move_to: bool,
    ) -> &mut Self {
        self.arc_to_degrees(
            oval,
            oval_arc_degrees(start_angle),
            oval_arc_degrees(sweep_angle),
            force_move_to,
        )
    }

    fn arc_to_degrees(
        &mut self,
        oval: Rect,
        start: f32,
        sweep: f32,
        force_move_to: bool,
    ) -> &mut Self {
        if !start.is_finite() || !sweep.is_finite() || !valid_oval_arc(oval) {
            return self;
        }
        let start = start % 360.;
        let separate = force_move_to || self.path.elements().is_empty();
        let width = oval.size.width;
        let height = oval.size.height;
        let center = Offset::new(
            (oval.origin.x + (oval.origin.x + width)) * 0.5,
            (oval.origin.y + (oval.origin.y + height)) * 0.5,
        );
        if (start == 0. && sweep == 0.) || (width == 0. && height == 0.) {
            let end = Offset::new(oval.origin.x + width, center.y);
            return if separate {
                self.move_to(end)
            } else {
                self.line_to(end)
            };
        }

        // The reference determines the arc by directional endpoint vectors,
        // not by reducing the sweep modulo a turn. In particular, opposite
        // rounding at a noncardinal full turn can select a tiny or long arc.
        let end_radians = (start + sweep) * (std::f32::consts::PI / 180.);
        let start = oval_arc_unit(start * (std::f32::consts::PI / 180.));
        let mut end = oval_arc_unit(end_radians);
        if start == end && sweep.abs() > 359. && sweep.abs() < 360. {
            let mut end_radians = end_radians;
            while start == end {
                end_radians -= (1. / 512_f32).copysign(sweep);
                end = oval_arc_unit(end_radians);
            }
        }
        let (rx, ry) = (width * 0.5, height * 0.5);
        if start == end {
            let (sin, cos) = end_radians.sin_cos();
            return self.join_oval_arc(
                Offset::new(center.x + rx * cos, center.y + ry * sin),
                separate,
            );
        }

        let direction = if sweep > 0. { 1. } else { -1. };
        let x = start.0 * end.0 + start.1 * end.1;
        let y = (start.0 * end.1 - start.1 * end.0) * direction;
        if (0. ..=OVAL_ARC_NEAR).contains(&y) && x > 0. {
            return self.join_oval_arc(
                Offset::new(center.x + rx * end.0, center.y + ry * end.1),
                separate,
            );
        }

        // Trace the complete quarter turns first in the arc's own frame.
        // Each control lies at the intersection of its endpoints' tangents.
        let quarter_count = if y == 0. {
            2
        } else if y > 0. {
            usize::from(x <= 0.)
        } else if x < 0. {
            2
        } else {
            3
        };
        let map = |(x, y): (f32, f32)| {
            let y = y * direction;
            Offset::new(
                (rx * start.0 * x + rx * -start.1 * y) + center.x,
                (ry * start.1 * x + ry * start.0 * y) + center.y,
            )
        };
        let last = OVAL_ARC_CARDINALS[quarter_count];
        let dot = last.0 * x + last.1 * y;
        let tail = if dot < 1. {
            let weight = ((1. + dot) * 0.5).sqrt();
            let (u, v) = (last.0 + x, last.1 + y);
            let scale = (1. / f64::from(weight)) / f64::from(u).hypot(f64::from(v));
            let control = ((f64::from(u) * scale) as f32, (f64::from(v) * scale) as f32);
            (control != last).then_some((control, weight))
        } else {
            None
        };
        if quarter_count == 0 && tail.is_none() {
            return self.join_oval_arc(
                Offset::new(center.x + rx * end.0, center.y + ry * end.1),
                separate,
            );
        }
        self.join_oval_arc(map(OVAL_ARC_CARDINALS[0]), separate);
        for index in 0..quarter_count {
            let (a, b) = (OVAL_ARC_CARDINALS[index], OVAL_ARC_CARDINALS[index + 1]);
            self.conic_to(
                map((a.0 + b.0, a.1 + b.1)),
                map(b),
                std::f32::consts::FRAC_1_SQRT_2,
            );
        }
        if let Some((control, weight)) = tail {
            self.conic_to(map(control), map((x, y)), weight);
        }
        self
    }

    /// Adds a separate oval arc. A full-turn sweep from near a cardinal
    /// position adds a single closed oval. A zero sweep adds nothing.
    pub fn add_arc(&mut self, oval: Rect, start_angle: f32, sweep_angle: f32) -> &mut Self {
        let (start, sweep) = (oval_arc_degrees(start_angle), oval_arc_degrees(sweep_angle));
        if !start.is_finite()
            || !sweep.is_finite()
            || !valid_oval_arc(oval)
            || oval.size.width == 0.
            || oval.size.height == 0.
            || sweep == 0.
        {
            return self;
        }
        let quarter = start / 90.;
        let nearest = quarter.round();
        if sweep.abs() < 360. || (quarter - nearest).abs() > OVAL_ARC_NEAR {
            return self.arc_to(oval, start_angle, sweep_angle, true);
        }

        self.add_oval_contour(oval, nearest.rem_euclid(4.) as usize, sweep > 0.)
    }

    /// Adds a separate closed oval. It starts at the right midpoint and
    /// proceeds toward the bottom midpoint for a regular rectangle.
    pub fn add_oval(&mut self, oval: Rect) -> &mut Self {
        self.add_oval_contour(oval, 0, true)
    }

    fn add_oval_contour(&mut self, oval: Rect, mut index: usize, clockwise: bool) -> &mut Self {
        let left = oval.origin.x;
        let right = left + oval.size.width;
        let top = oval.origin.y;
        let bottom = top + oval.size.height;
        let (x, y) = ((left + right) * 0.5, (top + bottom) * 0.5);
        let ends = [
            Offset::new(right, y),
            Offset::new(x, bottom),
            Offset::new(left, y),
            Offset::new(x, top),
        ];
        let controls = [
            Offset::new(right, bottom),
            Offset::new(left, bottom),
            Offset::new(left, top),
            Offset::new(right, top),
        ];
        self.move_to(ends[index]);
        for _ in 0..4 {
            let (control, next) = if clockwise {
                (index, (index + 1) % 4)
            } else {
                let next = (index + 3) % 4;
                (next, next)
            };
            self.conic_to(
                controls[control],
                ends[next],
                std::f32::consts::FRAC_1_SQRT_2,
            );
            index = next;
        }
        self.close()
    }

    fn join_oval_arc(&mut self, at: Offset, separate: bool) -> &mut Self {
        if separate {
            return self.move_to(at);
        }
        // Compare the last stored point, which stays at the preceding
        // segment's end after close. Drawing still starts at the close origin.
        let last = self.last_stored_point();
        if (last.x as f32 - at.x).abs() > OVAL_ARC_NEAR
            || (last.y as f32 - at.y).abs() > OVAL_ARC_NEAR
        {
            self.line_to(at);
        }
        self
    }

    fn last_stored_point(&self) -> Point {
        self.path
            .elements()
            .iter()
            .rev()
            .find_map(PathEl::end_point)
            .unwrap_or(Point::ORIGIN)
    }

    /// Connects the current point to `end` with an SVG-style elliptical arc.
    /// This mirrors Flutter's `Path.arcToPoint`, including growing the radii
    /// when the requested ellipse is too small to connect the endpoints.
    pub fn arc_to_point(&mut self, end: Offset, options: ArcToPointOptions) -> &mut Self {
        let start = self.current_point();
        let start = Offset::new(start.x as f32, start.y as f32);
        let (mut rx, mut ry) = (options.radius.x.abs(), options.radius.y.abs());
        if ![
            start.x,
            start.y,
            end.x,
            end.y,
            rx,
            ry,
            options.rotation_degrees,
        ]
        .into_iter()
        .all(f32::is_finite)
        {
            return self;
        }
        if start == end || rx == 0. || ry == 0. {
            return self.line_to(end);
        }

        // Normalize the selected ellipse into a unit circle. When the chord
        // is longer than its diameter, expand both axes by the same amount.
        let (cos, sin) = oval_arc_unit(options.rotation_degrees.to_radians());
        let (dx, dy) = ((start.x - end.x) * 0.5, (start.y - end.y) * 0.5);
        let (x, y) = (cos * dx + sin * dy, -sin * dx + cos * dy);
        let scale = (x * x) / (rx * rx) + (y * y) / (ry * ry);
        if scale > 1. {
            let scale = scale.sqrt();
            rx *= scale;
            ry *= scale;
        }
        let to_unit = |p: Offset| {
            Offset::new(
                (cos / rx) * p.x + (sin / rx) * p.y,
                (-sin / ry) * p.x + (cos / ry) * p.y,
            )
        };
        let a = to_unit(start);
        let b = to_unit(end);
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let squared = dx * dx + dy * dy;
        if squared == 0. {
            return self.line_to(end);
        }
        // The two centers are the chord midpoint plus or minus a
        // perpendicular displacement. Select the one matching both flags.
        let side = if options.clockwise != options.large_arc {
            1.
        } else {
            -1.
        };
        let half_distance = ((1. / squared - 0.25).max(0.)).sqrt() * side;
        let center = Offset::new(
            (a.x + b.x) * 0.5 - dy * half_distance,
            (a.y + b.y) * 0.5 + dx * half_distance,
        );
        let start_theta = (a.y - center.y).atan2(a.x - center.x);
        let end_theta = (b.y - center.y).atan2(b.x - center.x);
        let mut sweep = end_theta - start_theta;
        use std::f32::consts::{FRAC_PI_2, PI, TAU};
        if options.clockwise && sweep < 0. {
            sweep += TAU;
        } else if !options.clockwise && sweep > 0. {
            sweep -= TAU;
        }
        if !sweep.is_finite() {
            return self;
        }
        if sweep.abs() < PI / 1_000_000. {
            return self.line_to(end);
        }

        let count = (sweep.abs() / (TAU / 3.)).ceil() as usize;
        let step = sweep / count as f32;
        let tangent = (step * 0.5).tan();
        let weight = (0.5 + step.cos() * 0.5).sqrt();
        let integral = (FRAC_PI_2 - step.abs()).abs() <= OVAL_ARC_NEAR
            && [rx, ry, end.x, end.y].into_iter().all(|n| n.fract() == 0.);
        let to_path = |(x, y): (f32, f32)| {
            let x = x + center.x;
            let y = y + center.y;
            let p = Offset::new(
                (cos * rx) * x - (sin * ry) * y,
                (sin * rx) * x + (cos * ry) * y,
            );
            if integral {
                let round = |n: f32| (f64::from(n) + 0.5).floor() as f32;
                Offset::new(round(p.x), round(p.y))
            } else {
                p
            }
        };
        let mut theta = start_theta;
        for index in 1..=count {
            theta += step;
            let (x, y) = oval_arc_unit(theta);
            // Intersect the endpoint tangents to obtain the rational conic's control.
            let control = to_path((x + tangent * y, y - tangent * x));
            let endpoint = if index == count { end } else { to_path((x, y)) };
            self.conic_to(control, endpoint, weight);
        }
        self
    }

    /// Endpoint arc with its target offset from the last recorded point.
    pub fn relative_arc_to_point(
        &mut self,
        delta: Offset,
        options: ArcToPointOptions,
    ) -> &mut Self {
        self.arc_to_point(relative_point(self.last_stored_point(), delta), options)
    }

    /// Adds a separate closed rectangle, starting at its supplied origin
    /// and tracing its width first. The original winding is preserved.
    pub fn add_rect(&mut self, rect: Rect) -> &mut Self {
        let left = rect.origin.x;
        let top = rect.origin.y;
        let right = left + rect.size.width;
        let bottom = top + rect.size.height;
        self.add_polygon(
            &[
                rect.origin,
                Offset::new(right, top),
                Offset::new(right, bottom),
                Offset::new(left, bottom),
            ],
            true,
        )
    }

    /// Adds the vertices as a separate contour. An empty slice does nothing.
    /// An open polygon leaves its closing edge unstroked.
    pub fn add_polygon(&mut self, vertices: &[Offset], close: bool) -> &mut Self {
        let Some((&start, rest)) = vertices.split_first() else {
            return self;
        };
        self.move_to(start);
        for &vertex in rest {
            self.line_to(vertex);
        }
        if close {
            self.close();
        }
        self
    }

    /// Adds a separate closed contour for a rounded rectangle. Unlike
    /// [Self::add_rect], it starts on the lower-left part of the left edge.
    pub fn add_rrect(&mut self, shape: RRect) -> &mut Self {
        let radii = shape.radii;
        self.add_elliptical_rrect(
            shape.rect,
            [
                radii.top_left,
                radii.top_right,
                radii.bottom_right,
                radii.bottom_left,
            ]
            .map(|radius| Size::new(radius, radius)),
        )
    }

    /// Adds Flutter's `Path.addRRect` contour with independent horizontal
    /// and vertical radii, ordered clockwise from the upper-left corner.
    /// All radii shrink together if the corners would overlap.
    pub fn add_elliptical_rrect(&mut self, rect: Rect, radii: [Size; 4]) -> &mut Self {
        let (x0, y0) = (rect.origin.x, rect.origin.y);
        let (x1, y1) = (x0 + rect.size.width, y0 + rect.size.height);
        if ![x0, y0, x1, y1].into_iter().all(f32::is_finite) {
            return self;
        }
        let (left, right) = (x0.min(x1), x0.max(x1));
        let (top, bottom) = (y0.min(y1), y0.max(y1));
        let [tl, tr, br, bl] = radii.map(|radius| {
            if radius.width.is_finite()
                && radius.height.is_finite()
                && radius.width > 0.
                && radius.height > 0.
            {
                [f64::from(radius.width), f64::from(radius.height)]
            } else {
                [0.; 2]
            }
        });
        let width = f64::from(right) - f64::from(left);
        let height = f64::from(bottom) - f64::from(top);
        let scale = [
            (width, tl[0] + tr[0]),
            (width, bl[0] + br[0]),
            (height, tl[1] + bl[1]),
            (height, tr[1] + br[1]),
        ]
        .into_iter()
        .filter(|&(_, sum)| sum > 0.)
        .fold(1_f64, |scale, (edge, sum)| scale.min(edge / sum));
        let [[tlx, tly], [trx, try_], [brx, bry], [blx, bly]] =
            [tl, tr, br, bl].map(|r| r.map(|axis| (axis * scale) as f32));
        let start = Offset::new(left, bottom - bly);
        self.move_to(start);
        let mut previous = start;
        let weight = std::f32::consts::FRAC_1_SQRT_2;
        for (index, (from, control, to)) in [
            (
                Offset::new(left, top + tly),
                Offset::new(left, top),
                Offset::new(left + tlx, top),
            ),
            (
                Offset::new(right - trx, top),
                Offset::new(right, top),
                Offset::new(right, top + try_),
            ),
            (
                Offset::new(right, bottom - bry),
                Offset::new(right, bottom),
                Offset::new(right - brx, bottom),
            ),
            (
                Offset::new(left + blx, bottom),
                Offset::new(left, bottom),
                start,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            if from != previous && (index != 3 || from != start) {
                self.line_to(from);
            }
            if to != from {
                self.conic_to(control, to, weight);
            }
            previous = to;
        }
        self.close()
    }

    /// Adds a closed rounded rectangle, its arcs as cubics within 0.01
    /// logical pixels.
    pub fn rounded_rect(&mut self, rect: Rect, radii: CornerRadii) -> &mut Self {
        let radii = radii.normalized(rect.size);
        if radii.is_zero() {
            let shape = kurbo::Rect::new(
                f64::from(rect.origin.x),
                f64::from(rect.origin.y),
                f64::from(rect.origin.x + rect.size.width),
                f64::from(rect.origin.y + rect.size.height),
            )
            .abs();
            self.path.extend(shape.path_elements(0.01));
            return self;
        }
        let shape = RoundedRect::new(
            f64::from(rect.origin.x),
            f64::from(rect.origin.y),
            f64::from(rect.origin.x + rect.size.width),
            f64::from(rect.origin.y + rect.size.height),
            RoundedRectRadii::new(
                f64::from(radii.top_left),
                f64::from(radii.top_right),
                f64::from(radii.bottom_right),
                f64::from(radii.bottom_left),
            ),
        );
        self.path.extend(shape.path_elements(0.01));
        self
    }

    /// Flutter `Path.addRSuperellipse` for circular corner radii: a closed
    /// rounded superellipse, the corner shape of iOS.
    pub fn rounded_superellipse(&mut self, rect: Rect, radii: CornerRadii) -> &mut Self {
        crate::rsuperellipse::rounded_superellipse(self, rect, radii);
        self
    }

    /// Adds an RSuperellipse with independent x/y radii. Corners are
    /// specified clockwise starting at the upper left.
    pub fn rounded_superellipse_elliptical(
        &mut self,
        rect: Rect,
        radii: [incular_core::Size; 4],
    ) -> &mut Self {
        crate::rsuperellipse::rounded_superellipse_elliptical(self, rect, radii);
        self
    }

    /// Adds the closed contour of a typed rounded superellipse.
    pub fn add_rsuperellipse(&mut self, shape: RSuperellipse) -> &mut Self {
        self.rounded_superellipse_elliptical(shape.rect, shape.radii)
    }

    /// Adds every contour of `path`, as Flutter `Path.addPath` with no
    /// offset.
    pub fn append(&mut self, path: &Path) -> &mut Self {
        if matches!(path.bez_path().elements().first(), Some(PathEl::MoveTo(_))) {
            let elements = self.path.elements();
            if matches!(elements.last(), Some(PathEl::MoveTo(_))) {
                self.path.truncate(elements.len() - 1);
            }
        }
        self.append_elements(path, 0)
    }

    /// Adds separate contours, applying the optional affine transform
    /// before offsetting them. It never draws a connecting segment.
    pub fn add_path(
        &mut self,
        path: &Path,
        offset: Offset,
        transform: Option<Transform>,
    ) -> &mut Self {
        let transform =
            Transform::translation(offset).then(transform.unwrap_or(Transform::IDENTITY));
        if transform == Transform::IDENTITY {
            self.append(path)
        } else {
            self.append(&path.transformed(transform))
        }
    }

    /// Extends the current contour with the first contour of `path`,
    /// connecting the two when needed. Later contours remain separate.
    /// The optional affine transform is applied before the offset.
    pub fn extend_with_path(
        &mut self,
        path: &Path,
        offset: Offset,
        transform: Option<Transform>,
    ) -> &mut Self {
        let transform =
            Transform::translation(offset).then(transform.unwrap_or(Transform::IDENTITY));
        if transform == Transform::IDENTITY {
            self.extend_contour(path)
        } else {
            self.extend_contour(&path.transformed(transform))
        }
    }

    fn extend_contour(&mut self, path: &Path) -> &mut Self {
        let Some(PathEl::MoveTo(start)) = path.bez_path().elements().first() else {
            return self.append(path);
        };
        if self.path.elements().is_empty() {
            return self.append(path);
        }
        self.ensure_open_contour();
        if self.current_point() != *start {
            self.path.line_to(*start);
        }
        self.append_elements(path, 1)
    }

    fn append_elements(&mut self, path: &Path, skip: usize) -> &mut Self {
        let base = self.path.elements().len();
        self.conics
            .extend(path.conic_spans().iter().map(|span| ConicSpan {
                first: base + (span.first - skip),
                end: base + (span.end - skip),
                ..*span
            }));
        self.path
            .extend(path.bez_path().elements()[skip..].iter().copied());
        self
    }

    pub fn close(&mut self) -> &mut Self {
        if !matches!(self.path.elements().last(), None | Some(PathEl::ClosePath)) {
            self.path.close_path();
        }
        self
    }

    /// Clears all contours and restores the implicit origin, retaining
    /// the builder's allocated storage for the next outline.
    pub fn reset(&mut self) -> &mut Self {
        self.path.truncate(0);
        self.conics.clear();
        self
    }
    #[must_use]
    pub fn build(self) -> Path {
        Path::from_bez_path(self.path).with_conic_spans(self.conics)
    }
}

pub(crate) fn canvas_arc_path(
    oval: Rect,
    start: f32,
    sweep: f32,
    use_center: bool,
    fill: bool,
) -> Option<Path> {
    let mut start = oval_arc_degrees(start);
    let mut sweep = oval_arc_degrees(sweep);
    if !valid_oval_arc(oval)
        || oval.size.width <= 0.
        || oval.size.height <= 0.
        || !start.is_finite()
        || !sweep.is_finite()
        || sweep == 0.
    {
        return None;
    }
    let mut path = Path::builder();
    if sweep.abs() >= 360. && (fill || !use_center) {
        path.add_oval(oval);
        return Some(path.build());
    }
    let mut separate = !use_center;
    if use_center {
        path.move_to(oval.origin + Offset::new(oval.size.width * 0.5, oval.size.height * 0.5));
    }
    // Path.arcTo measures angular endpoints and cannot draw an entire
    // turn in one verb. Canvas arcs retain the turns and both radii.
    start %= 360.;
    if sweep.abs() > 3600. {
        sweep = 3600_f32.copysign(sweep) + sweep % 360.;
    }
    while sweep.abs() >= 360. {
        let half = 180_f32.copysign(sweep);
        path.arc_to_degrees(oval, start, half, separate);
        path.arc_to_degrees(oval, start + half, half, false);
        sweep -= 2. * half;
        separate = false;
    }
    if sweep != 0. {
        path.arc_to_degrees(oval, start, sweep, separate);
    }
    if use_center {
        path.close();
    }
    Some(path.build())
}

const OVAL_ARC_NEAR: f32 = 1. / 4096.;
const OVAL_ARC_CARDINALS: [(f32, f32); 4] = [(1., 0.), (0., 1.), (-1., 0.), (0., -1.)];

fn oval_arc_degrees(radians: f32) -> f32 {
    radians * 180. / std::f32::consts::PI
}

fn valid_oval_arc(oval: Rect) -> bool {
    oval.origin.x.is_finite()
        && oval.origin.y.is_finite()
        && oval.size.width.is_finite()
        && oval.size.height.is_finite()
        && oval.size.width >= 0.
        && oval.size.height >= 0.
}

fn oval_arc_unit(radians: f32) -> (f32, f32) {
    let (sin, cos) = radians.sin_cos();
    let snap = |value: f32| {
        if value.abs() <= 1. / 65536. {
            0.
        } else {
            value
        }
    };
    (snap(cos), snap(sin))
}

fn point(offset: Offset) -> Point {
    Point::new(f64::from(offset.x), f64::from(offset.y))
}

fn reported_control_count(elements: &[PathEl]) -> usize {
    // Flutter keeps a trailing move as the current point, but does not add
    // it to already-recorded bounds until a drawable verb or close uses it.
    elements.len()
        - usize::from(elements.len() > 1 && matches!(elements.last(), Some(PathEl::MoveTo(_))))
}

fn relative_point(origin: Point, delta: Offset) -> Offset {
    Offset::new(
        (origin.x + f64::from(delta.x)) as f32,
        (origin.y + f64::from(delta.y)) as f32,
    )
}

/// Target world-space curve deviation for analytic clip fallbacks: a
/// tenth of a logical pixel after the world transform is applied.
const CLIP_PATH_WORLD_TOLERANCE: f64 = 0.1;

/// Local-space arc-subdivision tolerance for one world transform,
/// targeting [`CLIP_PATH_WORLD_TOLERANCE`] in world space. kurbo
/// subdivides arcs into cubics in the shape's local space, so the local
/// tolerance divides the target by the transform's magnification bound;
/// the floor bounds segment counts where magnification exceeds 100x,
/// past which the world bound relaxes linearly instead. Tolerance is a
/// pure function of the world transform, so memoized fallback paths stay
/// valid exactly while their world does.
pub(crate) fn fallback_tolerance(world: Transform) -> f64 {
    (CLIP_PATH_WORLD_TOLERANCE / f64::from(world.magnification_bound())).clamp(1e-3, 1.0)
}

/// Exact local-space path of an axis-aligned rect: straight edges only,
/// so no tolerance applies.
pub(crate) fn rect_as_path(rect: Rect) -> Path {
    let mut builder = PathBuilder::default();
    builder
        .move_to(rect.origin)
        .line_to(Offset::new(rect.origin.x + rect.size.width, rect.origin.y))
        .line_to(Offset::new(
            rect.origin.x + rect.size.width,
            rect.origin.y + rect.size.height,
        ))
        .line_to(Offset::new(rect.origin.x, rect.origin.y + rect.size.height))
        .close();
    builder.build()
}

/// Local-space path of a rounded rect, arcs subdivided into cubics
/// within `tolerance`. Used only where uniform corner radii cannot
/// survive the world transform; an approximation by construction, never
/// an exact curve.
pub(crate) fn rrect_as_path(rect: Rect, radii: CornerRadii, tolerance: f64) -> Path {
    let shape = RoundedRect::new(
        f64::from(rect.origin.x),
        f64::from(rect.origin.y),
        f64::from(rect.origin.x + rect.size.width),
        f64::from(rect.origin.y + rect.size.height),
        RoundedRectRadii::new(
            f64::from(radii.top_left),
            f64::from(radii.top_right),
            f64::from(radii.bottom_right),
            f64::from(radii.bottom_left),
        ),
    );
    Path::from_bez_path(shape.to_path(tolerance))
}
