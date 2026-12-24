use super::prelude::*;
use kurbo::{BezPath, Circle, Point, Shape};
use std::{borrow::Cow, cell::Cell, collections::HashMap};

/// Flattening tolerance for path outlines, in path units.
const FLATTEN_TOLERANCE: f64 = 0.05;
/// Keep one additional mesh tier rather than minting a mesh for every scale.
/// At 3× and 4× this keeps subdivision within 0.05 physical pixels.
const DETAILED_FILL_TOLERANCE: f64 = FLATTEN_TOLERANCE / 4.;
/// Accuracy of the stroke-to-outline expansion, in path units.
const STROKE_TOLERANCE: f64 = 0.01;
/// Longest antialiasing miter, in half-pixels, at a sharp outline corner.
pub(crate) const MAX_FRINGE_MITER: f32 = 4.;

/// CPU tessellation output. It deliberately contains no GPU objects so the
/// renderer may cache/upload it independently of Incular's Path type.
///
/// The mesh is antialiased by coverage, not multisampling: every outline
/// vertex carries an outward miter direction in [`Self::extrusions`], and
/// the vertex stage moves it by half a physical pixel along that direction
/// (outward for a fringe's outer edge, inward for the interior and the
/// fringe's inner edge). [`Self::coverage`] then ramps from 1 to 0 across
/// the one-pixel fringe, at any scale or transform the mesh is drawn with.
/// In path units the fringe has no area, so [`Self::vertices`] alone is the
/// exact filled shape (what a stencil clip mask uses).
#[derive(Clone, Debug, Default)]
pub struct PathMesh {
    pub vertices: Vec<[f32; 2]>,
    /// Per-vertex extrusion direction in path units; its length is the miter
    /// scale of the outline corner it belongs to.
    pub extrusions: Vec<[f32; 2]>,
    /// Per-vertex coverage: 1 inside the shape, 0 on the fringe's outer edge.
    pub coverage: Vec<f32>,
    pub indices: Vec<u32>,
}

impl PathMesh {
    /// Two triangles covering `rect` exactly, with full coverage and no
    /// antialiasing fringe.
    #[must_use]
    pub fn hard_edge_rect(rect: incular_core::Rect) -> Self {
        let x = rect.origin.x;
        let y = rect.origin.y;
        let right = x + rect.size.width;
        let bottom = y + rect.size.height;
        Self {
            vertices: vec![[x, y], [right, y], [right, bottom], [x, bottom]],
            extrusions: vec![[0.; 2]; 4],
            coverage: vec![1.; 4],
            indices: vec![0, 1, 2, 0, 2, 3],
        }
    }

    /// Interleaved `[x, y, extrude_x, extrude_y, coverage]` vertices, the
    /// layout of the retained path vertex buffer.
    pub(crate) fn gpu_vertices(&self) -> Vec<[f32; 5]> {
        self.vertices
            .iter()
            .zip(&self.extrusions)
            .zip(&self.coverage)
            .map(|((position, extrusion), coverage)| {
                [
                    position[0],
                    position[1],
                    extrusion[0],
                    extrusion[1],
                    *coverage,
                ]
            })
            .collect()
    }

    fn push(&mut self, position: Point, extrusion: [f32; 2], coverage: f32) -> u32 {
        let index = self.vertices.len() as u32;
        self.vertices.push([position.x as f32, position.y as f32]);
        self.extrusions.push(extrusion);
        self.coverage.push(coverage);
        index
    }
}

/// Tessellates a fill, or a stroke expanded to its filled outline, into an
/// antialiased [`PathMesh`].
pub fn tessellate_path(
    path: &incular_painting::Path,
    fill_rule: incular_painting::FillRule,
    stroke: Option<incular_painting::Stroke>,
) -> Option<PathMesh> {
    tessellate_path_with_fringe(path, fill_rule, stroke, false)
}

pub(crate) fn tessellate_path_with_fringe(
    path: &incular_painting::Path,
    fill_rule: incular_painting::FillRule,
    stroke: Option<incular_painting::Stroke>,
    extend_concave_fringe: bool,
) -> Option<PathMesh> {
    let boundary = if stroke.is_some() {
        AABoundary::CenteredStroke
    } else {
        AABoundary::OutsetFill
    };
    if let Some(stroke) = stroke
        && let Some(mesh) = forward_stroke_mesh(path.bez_path(), stroke)
    {
        return Some(mesh);
    }
    let (outline, fill_rule) = match stroke {
        Some(stroke) => (
            Cow::Owned(stroke_outline(path.bez_path(), stroke)?),
            FillRule::NonZero,
        ),
        None => (Cow::Borrowed(path.bez_path()), fill_rule),
    };
    tessellate_outline(
        &outline,
        fill_rule,
        boundary,
        extend_concave_fringe,
        FLATTEN_TOLERANCE,
    )
}

pub(crate) fn tessellate_detailed_fill(
    path: &incular_painting::Path,
    fill_rule: incular_painting::FillRule,
) -> Option<PathMesh> {
    tessellate_outline(
        path.bez_path(),
        fill_rule,
        AABoundary::OutsetFill,
        false,
        DETAILED_FILL_TOLERANCE,
    )
}

/// Tessellates a zero-width stroke of `path` as an outline exactly one device
/// pixel wide under `local_to_device`, in `path`'s own coordinates.
///
/// Returns `None` when the transform is singular or the path has no visible
/// segment.
#[must_use]
pub fn tessellate_hairline(
    path: &incular_painting::Path,
    stroke: incular_painting::Stroke,
    local_to_device: Transform,
) -> Option<PathMesh> {
    let device_to_local = local_to_device.inverse()?;
    let mut device_path = path.bez_path().clone();
    device_path.apply_affine(local_to_device.to_kurbo());
    let outline = stroke_outline(
        &device_path,
        Stroke {
            width: 1.,
            ..stroke
        },
    )?;
    let mut mesh = tessellate_outline(
        &outline,
        FillRule::NonZero,
        AABoundary::DirectHairline,
        false,
        FLATTEN_TOLERANCE,
    )?;
    // Compute the antialias fringe in device space too: an average
    // affine scale is not enough for one-pixel coverage under shear.
    // Cache back in path space so gradients and scrolling keep working.
    for vertex in &mut mesh.vertices {
        let local = device_to_local.transform_point(Offset::new(vertex[0], vertex[1]));
        *vertex = [local.x, local.y];
    }
    for extrusion in &mut mesh.extrusions {
        let local = device_to_local.transform_vector(Offset::new(extrusion[0], extrusion[1]));
        *extrusion = [local.x, local.y];
    }
    Some(mesh)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AABoundary {
    OutsetFill,
    CenteredStroke,
    DirectHairline,
}

fn tessellate_outline(
    outline: &BezPath,
    fill_rule: FillRule,
    boundary: AABoundary,
    extend_concave_fringe: bool,
    tolerance: f64,
) -> Option<PathMesh> {
    let even_odd = fill_rule == FillRule::EvenOdd;
    let contours = flatten_contours(outline, tolerance);
    if contours.is_empty() {
        return None;
    }
    let resolve_boundary = boundary != AABoundary::DirectHairline;
    let compare_two_sides = resolve_boundary && contours.len() > 1;
    let needs_resolved_boundary = Cell::new(false);
    let miters: Vec<Vec<[f32; 2]>> = contours
        .iter()
        .map(|contour| {
            let (sign, is_internal) =
                contour_orientation(contour, &contours, even_odd, compare_two_sides);
            if is_internal {
                needs_resolved_boundary.set(true);
            }
            contour_miters(contour, sign)
        })
        .collect();

    // Interior: the flattened outline, each endpoint carrying its miter so
    // the vertex stage can pull the interior half a pixel inside the edge.
    let mut builder = LyonPath::builder_with_attributes(2);
    for (contour, miters) in contours.iter().zip(&miters) {
        builder.begin(lyon_point(contour[0]), &miters[0][..]);
        for (point, miter) in contour.iter().zip(miters).skip(1) {
            builder.line_to(lyon_point(*point), &miter[..]);
        }
        builder.end(true);
    }
    let lyon = builder.build();
    let mut interior: VertexBuffers<([f32; 2], [f32; 2]), u32> = VertexBuffers::new();
    FillTessellator::new()
        .tessellate_path(
            &lyon,
            &FillOptions::default().with_fill_rule(if even_odd {
                LyonFillRule::EvenOdd
            } else {
                LyonFillRule::NonZero
            }),
            &mut lyon_tessellation::BuffersBuilder::new(
                &mut interior,
                |mut vertex: lyon_tessellation::FillVertex| {
                    if resolve_boundary
                        && !needs_resolved_boundary.get()
                        && vertex.sources().nth(1).is_some()
                    {
                        needs_resolved_boundary.set(true);
                    }
                    let position = vertex.position();
                    let attributes = vertex.interpolated_attributes();
                    (
                        [position.x, position.y],
                        [
                            attributes.first().copied().unwrap_or(0.),
                            attributes.get(1).copied().unwrap_or(0.),
                        ],
                    )
                },
            ),
        )
        .ok()?;
    drop_flat_triangles(&mut interior);
    if interior.indices.is_empty() {
        return None;
    }
    if needs_resolved_boundary.get() {
        return Some(tessellated_boundary_mesh(
            interior,
            boundary == AABoundary::CenteredStroke,
            extend_concave_fringe,
        ));
    }
    let fringe: usize = contours.iter().map(Vec::len).sum();
    let vertex_count = interior.vertices.len() + 2 * fringe;
    let mut mesh = PathMesh {
        vertices: Vec::with_capacity(vertex_count),
        extrusions: Vec::with_capacity(vertex_count),
        coverage: Vec::with_capacity(vertex_count),
        indices: Vec::new(),
    };
    for (position, miter) in interior.vertices {
        mesh.push(
            Point::new(f64::from(position[0]), f64::from(position[1])),
            [-miter[0], -miter[1]],
            1.,
        );
    }
    mesh.indices = interior.indices;
    mesh.indices.reserve(6 * fringe);

    for (contour, miters) in contours.iter().zip(&miters) {
        push_fringe(&mut mesh, contour, miters);
    }
    Some(mesh)
}

/// A quad strip straddling every edge of `contour`, opaque on its inner side
/// and transparent on its outer side.
fn push_fringe(mesh: &mut PathMesh, contour: &[Point], miters: &[[f32; 2]]) {
    let base = mesh.vertices.len() as u32;
    for (point, miter) in contour.iter().zip(miters) {
        mesh.push(*point, [-miter[0], -miter[1]], 1.);
        mesh.push(*point, *miter, 0.);
    }
    let count = contour.len() as u32;
    for index in 0..count {
        let next = (index + 1) % count;
        let (inner, outer) = (base + index * 2, base + index * 2 + 1);
        let (next_inner, next_outer) = (base + next * 2, base + next * 2 + 1);
        mesh.indices
            .extend([inner, outer, next_outer, inner, next_outer, next_inner]);
    }
}

/// The mesh of a stroke that keeps going right, or left, such as a wave or a
/// chart's line: a strip along the path. It cannot cross itself, so it needs
/// no general tessellation, whose triangles reach along the strip and turn
/// over when the antialiasing pulls their corners inward.
///
/// Returns `None` for other paths, for caps that add to the ends and for
/// corners a strip cannot follow.
fn forward_stroke_mesh(path: &BezPath, stroke: incular_painting::Stroke) -> Option<PathMesh> {
    let half = f64::from(stroke.width) * 0.5;
    let elements = path.elements();
    if !(half.is_finite() && half > 0.)
        || stroke.cap != LineCap::Butt
        || elements.len() < 3
        || elements[1..]
            .iter()
            .any(|element| matches!(element, PathEl::MoveTo(_) | PathEl::ClosePath))
    {
        return None;
    }
    let mut line: Vec<Point> = Vec::new();
    kurbo::flatten(
        elements.iter().copied(),
        FLATTEN_TOLERANCE * 0.5,
        |element| {
            if let PathEl::MoveTo(point) | PathEl::LineTo(point) = element
                && line.last().is_none_or(|last| last.distance(point) >= 1e-6)
            {
                line.push(point);
            }
        },
    );
    if line.len() < 3 {
        return None;
    }
    let direction = (line[1].x - line[0].x).signum();
    let forward = |delta: kurbo::Vec2| delta.x.is_finite() && delta.x * direction > 0.;
    if !line.windows(2).all(|pair| forward(pair[1] - pair[0])) {
        return None;
    }
    let count = line.len();
    let mut contour = vec![Point::ZERO; count * 2];
    for index in 0..count {
        let before = (index > 0).then(|| line[index] - line[index - 1]);
        let after = (index + 1 < count).then(|| line[index + 1] - line[index]);
        let offset = match (before, after) {
            (Some(before), Some(after)) => {
                let (from, to) = (outward_normal(before), outward_normal(after));
                let bisector = (from + to) / (from + to).hypot();
                let cosine = bisector.dot(from);
                // Beyond this the joins of the stroke differ from a miter.
                if !cosine.is_finite() || half * (cosine.recip() - 1.) > FLATTEN_TOLERANCE {
                    return None;
                }
                // The inner side must not fold over itself.
                let shortening = half * (1. - cosine * cosine).max(0.).sqrt() / cosine;
                if shortening >= before.hypot().min(after.hypot()) {
                    return None;
                }
                bisector / cosine
            }
            (Some(only), None) | (None, Some(only)) => outward_normal(only),
            (None, None) => return None,
        } * half;
        contour[index] = line[index] + offset;
        contour[count * 2 - 1 - index] = line[index] - offset;
    }
    // Walking the outward side first keeps the shape on a known hand.
    let miters = contour_miters(&contour, 1.);
    let mut mesh = PathMesh::default();
    mesh.vertices.reserve(contour.len() * 3);
    mesh.extrusions.reserve(contour.len() * 3);
    mesh.coverage.reserve(contour.len() * 3);
    mesh.indices.reserve(contour.len() * 9);
    for (point, miter) in contour.iter().zip(&miters) {
        mesh.push(*point, [-miter[0], -miter[1]], 1.);
    }
    let last = count as u32 * 2 - 1;
    for index in 0..count as u32 - 1 {
        let (a, b, c, d) = (index, index + 1, last - index - 1, last - index);
        mesh.indices.extend([a, b, c, a, c, d]);
    }
    push_fringe(&mut mesh, &contour, &miters);
    Some(mesh)
}

/// A curved outline can cross itself, or overlap another contour. The
/// winding-rule tessellation has already resolved which parts are filled.
/// Extruding the input contour at those crossings uses arbitrarily mixed
/// normals and can move opaque triangles outside the fill. Use the actual
/// exposed triangle edges instead for intersecting or redundant fills.
/// A regular stroke keeps its centered fringe on those exposed edges;
/// otherwise moving an interior vertex along an unrelated contour's
/// normal makes even remote, unoccluded spans unexpectedly opaque.
fn tessellated_boundary_mesh(
    interior: VertexBuffers<([f32; 2], [f32; 2]), u32>,
    center_fringe: bool,
    extend_concave_fringe: bool,
) -> PathMesh {
    let point_at = |i: u32| {
        let [x, y] = interior.vertices[i as usize].0;
        Point::new(f64::from(x), f64::from(y))
    };
    let mut exposed = HashMap::<(u32, u32), (u32, u32)>::new();
    for triangle in interior.indices.as_chunks::<3>().0 {
        let [a, mut b, mut c] = [triangle[0], triangle[1], triangle[2]];
        let signed = (point_at(b) - point_at(a)).cross(point_at(c) - point_at(a));
        if signed == 0. {
            continue;
        }
        if signed < 0. {
            std::mem::swap(&mut b, &mut c);
        }
        for (from, to) in [(a, b), (b, c), (c, a)] {
            let key = (from.min(to), from.max(to));
            if exposed.remove(&key).is_none() {
                exposed.insert(key, (from, to));
            }
        }
    }
    let mut edges: Vec<_> = exposed.into_values().collect();
    edges.sort_unstable();
    #[derive(Clone, Copy, Default)]
    struct Join {
        incoming: Option<(kurbo::Vec2, f64)>,
        outgoing: Option<(kurbo::Vec2, f64)>,
        branched: bool,
    }
    let mut joins = vec![Join::default(); interior.vertices.len()];
    for &(from, to) in &edges {
        let edge = point_at(to) - point_at(from);
        let length = edge.hypot();
        let normal = if length > 0. {
            kurbo::Vec2::new(edge.y, -edge.x) / length
        } else {
            kurbo::Vec2::ZERO
        };
        let begin = &mut joins[from as usize];
        begin.branched |= begin.outgoing.replace((normal, length)).is_some();
        let end = &mut joins[to as usize];
        end.branched |= end.incoming.replace((normal, length)).is_some();
    }
    let mut mesh = PathMesh::default();
    mesh.vertices.reserve(interior.vertices.len() + edges.len());
    mesh.extrusions
        .reserve(interior.vertices.len() + edges.len());
    mesh.coverage.reserve(interior.vertices.len() + edges.len());
    let mut miters = Vec::with_capacity(joins.len());
    for (i, join) in joins.iter().enumerate() {
        // Point contacts may have more than two boundary edges. Do not
        // move the common point toward one of the otherwise separate fills.
        let [x, y] = if join.branched {
            [0.; 2]
        } else {
            match (join.incoming, join.outgoing) {
                (Some((a, a_length)), Some((b, b_length))) => {
                    let minimum = f64::from(MAX_FRINGE_MITER);
                    // A short extrusion at a shallow notch puts the
                    // wrong coverage on the entire adjoining strip.
                    // Allow its full miter if both edges are long enough,
                    // capped so the half-pixel fringe moves the vertex
                    // by no more than half of either adjoining edge.
                    // Convex tips and minified/anisotropic paths keep
                    // the ordinary cap.
                    let limit = if center_fringe && extend_concave_fringe && a.cross(b) < 0. {
                        minimum.max(a_length.min(b_length))
                    } else {
                        minimum
                    };
                    fringe_miter_with_limit(a, b, limit)
                }
                (Some((n, _)), None) | (None, Some((n, _))) => [n.x as f32, n.y as f32],
                _ => [0.; 2],
            }
        };
        miters.push([x, y]);
        // Arbitrarily thin filled wedges can collapse when inset. Keep
        // the old outset-only AA for fills; strokes center the AA strip
        // on their outline so overlapping segments don't gain weight.
        let inner = if center_fringe { [-x, -y] } else { [0.; 2] };
        mesh.push(point_at(i as u32), inner, 1.);
    }
    let mut outer_vertices = vec![None; joins.len()];
    mesh.indices = interior.indices;
    mesh.indices.reserve(6 * edges.len());
    for (from, to) in edges {
        let mut outer = |id: u32| {
            *outer_vertices[id as usize].get_or_insert_with(|| {
                let [x, y] = interior.vertices[id as usize].0;
                mesh.push(
                    Point::new(f64::from(x), f64::from(y)),
                    miters[id as usize],
                    0.,
                )
            })
        };
        let outer_from = outer(from);
        let outer_to = outer(to);
        mesh.indices
            .extend([from, outer_from, outer_to, from, outer_to, to]);
    }
    mesh
}

fn outward_normal(delta: kurbo::Vec2) -> kurbo::Vec2 {
    let length = delta.hypot();
    if length <= 0. {
        kurbo::Vec2::ZERO
    } else {
        kurbo::Vec2::new(delta.y, -delta.x) / length
    }
}

fn fringe_miter(previous: kurbo::Vec2, next: kurbo::Vec2) -> [f32; 2] {
    fringe_miter_with_limit(previous, next, f64::from(MAX_FRINGE_MITER))
}

fn fringe_miter_with_limit(previous: kurbo::Vec2, next: kurbo::Vec2, limit: f64) -> [f32; 2] {
    let sum = previous + next;
    let length = sum.hypot();
    let miter = if length < 1e-6 {
        if previous.hypot() > 0. {
            previous
        } else {
            next
        }
    } else {
        let bisector = sum / length;
        let cosine = bisector.dot(previous).max(1. / limit);
        bisector / cosine
    };
    [miter.x as f32, miter.y as f32]
}

fn lyon_point(at: Point) -> lyon_tessellation::math::Point {
    point(at.x as f32, at.y as f32)
}

/// The filled outline a stroke covers, so strokes share the fill's
/// antialiasing.
pub(crate) fn stroke_outline(path: &BezPath, stroke: incular_painting::Stroke) -> Option<BezPath> {
    if !(stroke.width.is_finite() && stroke.width > 0.) {
        return None;
    }
    // Kurbo omits a single zero-length segment. A Flutter round or
    // square cap instead leaves a point mark, including one measured in
    // device coordinates for a hairline.
    if let [PathEl::MoveTo(a), PathEl::LineTo(b)] = path.elements()
        && a == b
        && stroke.cap != LineCap::Butt
    {
        let radius = f64::from(stroke.width) * 0.5;
        let outline = if stroke.cap == LineCap::Round {
            Circle::new(*a, radius).to_path(STROKE_TOLERANCE)
        } else {
            kurbo::Rect::new(a.x - radius, a.y - radius, a.x + radius, a.y + radius)
                .to_path(STROKE_TOLERANCE)
        };
        return Some(outline);
    }
    let style = kurbo::Stroke::new(f64::from(stroke.width))
        .with_caps(match stroke.cap {
            LineCap::Butt => kurbo::Cap::Butt,
            LineCap::Round => kurbo::Cap::Round,
            LineCap::Square => kurbo::Cap::Square,
        })
        .with_join(match stroke.join {
            LineJoin::Miter => kurbo::Join::Miter,
            LineJoin::Round => kurbo::Join::Round,
            LineJoin::Bevel => kurbo::Join::Bevel,
        })
        .with_miter_limit(f64::from(stroke.miter_limit.max(1.01)));
    Some(kurbo::stroke(
        path.iter(),
        &style,
        &kurbo::StrokeOpts::default(),
        STROKE_TOLERANCE,
    ))
}

/// Closed polylines of the outline. Fill semantics close open subpaths;
/// repeated points and contours without area are dropped.
fn flatten_contours(outline: &BezPath, tolerance: f64) -> Vec<Vec<Point>> {
    fn finish(current: &mut Vec<Point>, contours: &mut Vec<Vec<Point>>) {
        let mut contour = std::mem::take(current);
        contour.dedup_by(|a, b| a.distance(*b) < 1e-6);
        while contour.len() > 1
            && contour
                .first()
                .zip(contour.last())
                .is_some_and(|(first, last)| first.distance(*last) < 1e-6)
        {
            contour.pop();
        }
        if contour.len() >= 3
            && contour
                .iter()
                .all(|point| point.x.is_finite() && point.y.is_finite())
        {
            contours.push(contour);
        }
    }
    let mut contours = Vec::new();
    let mut current = Vec::new();
    kurbo::flatten(outline.iter(), tolerance, |element| match element {
        PathEl::MoveTo(point) => {
            finish(&mut current, &mut contours);
            current.push(point);
        }
        PathEl::LineTo(point) => current.push(point),
        PathEl::ClosePath => finish(&mut current, &mut contours),
        PathEl::QuadTo(..) | PathEl::CurveTo(..) => {}
    });
    finish(&mut current, &mut contours);
    contours
}

/// Finds the filled side of a contour at its longest edge. For a
/// multi-contour fill, also detects contours hidden inside another fill:
/// the sampled edge has the same fill state on both sides.
fn contour_orientation(
    contour: &[Point],
    contours: &[Vec<Point>],
    even_odd: bool,
    compare_two_sides: bool,
) -> (f64, bool) {
    let count = contour.len();
    let (start, end) = (0..count)
        .map(|index| (contour[index], contour[(index + 1) % count]))
        .max_by(|(a0, a1), (b0, b1)| a0.distance(*a1).total_cmp(&b0.distance(*b1)))
        .expect("contours have edges");
    let delta = end - start;
    let length = delta.hypot();
    if length <= 0. {
        return (1., false);
    }
    let left = kurbo::Vec2::new(-delta.y, delta.x) / length;
    let displacement = left * (length * 1e-3).clamp(1e-5, 1e-2);
    let midpoint = start.midpoint(end);
    let filled = |point| {
        let winding = winding_number(point, contours);
        if even_odd {
            winding % 2 != 0
        } else {
            winding != 0
        }
    };
    let left_filled = filled(midpoint + displacement);
    let is_internal = compare_two_sides && left_filled == filled(midpoint - displacement);
    (if left_filled { 1. } else { -1. }, is_internal)
}

/// Removes triangles without height, which fill nothing.
///
/// Edges that touch one sweep line from both sides, such as a wave's crests
/// about its centre, are joined by them over many waves. Pulling the corners
/// half a pixel inward gives them height and draws a solid bar.
fn drop_flat_triangles(interior: &mut VertexBuffers<([f32; 2], [f32; 2]), u32>) {
    let VertexBuffers { vertices, indices } = interior;
    let mut kept = 0;
    for start in (0..indices.len()).step_by(3) {
        let corners = [indices[start], indices[start + 1], indices[start + 2]];
        let [a, b, c] = corners.map(|index| {
            let [x, y] = vertices[index as usize].0;
            Point::new(f64::from(x), f64::from(y))
        });
        let longest = a.distance(b).max(b.distance(c)).max(c.distance(a));
        let reach = [a, b, c]
            .iter()
            .fold(0_f64, |reach, at| reach.max(at.x.abs()).max(at.y.abs()));
        // Heights within the rounding of the coordinates are none.
        let flat = (b - a).cross(c - a).abs() <= 4. * f64::from(f32::EPSILON) * reach * longest;
        if !flat {
            indices.copy_within(start..start + 3, kept);
            kept += 3;
        }
    }
    indices.truncate(kept);
}

fn winding_number(point: Point, contours: &[Vec<Point>]) -> i32 {
    let mut winding = 0;
    for contour in contours {
        let count = contour.len();
        for index in 0..count {
            let (a, b) = (contour[index], contour[(index + 1) % count]);
            let side = (b - a).cross(point - a);
            if a.y <= point.y {
                if b.y > point.y && side > 0. {
                    winding += 1;
                }
            } else if b.y <= point.y && side < 0. {
                winding -= 1;
            }
        }
    }
    winding
}

/// Outward miter vector at every vertex of `contour`: the bisector of its
/// two edges' outward normals, lengthened so the fringe keeps half a pixel
/// of width along both edges, and capped at sharp corners.
fn contour_miters(contour: &[Point], sign: f64) -> Vec<[f32; 2]> {
    let count = contour.len();
    let normal =
        |index: usize| outward_normal(contour[(index + 1) % count] - contour[index]) * sign;
    (0..count)
        .map(|index| fringe_miter(normal((index + count - 1) % count), normal(index)))
        .collect()
}
