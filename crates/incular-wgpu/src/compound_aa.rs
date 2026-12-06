//! Bounded straight compound-stroke scan conversion for retained filter sources.
//! Scans coverage into disjoint spans and leaves paint/compositing on wgpu.

use crate::RectangleInstance;
use crate::prelude::*;

const PIXEL: i64 = 1 << 16;
const QUARTER: i64 = PIXEL / 4;
const EDGE_BUDGET: usize = 64;
const SPAN_BUDGET: usize = 12_288;
const BOUNDARY_COLUMN_BUDGET: usize = 12_288;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Span {
    y: i32,
    x0: i32,
    x1: i32,
    alpha: u8,
}

#[derive(Clone, Copy, Debug)]
struct Edge {
    y0: i64,
    y1: i64,
    x: i64,
    dx: i64,
    inverse: i64,
    direction: i32,
}

impl Edge {
    fn new(a: [f32; 2], b: [f32; 2]) -> Option<Self> {
        let point = |[x, y]: [f32; 2]| {
            (
                i64::from((x * 256.) as i32) << 8,
                (i64::from((y * 256.) as i32) + 32).div_euclid(64) * QUARTER,
            )
        };
        let ((x0, y0), (x1, y1)) = (point(a), point(b));
        let (x0, y0, x1, y1, direction) = if y0 <= y1 {
            (x0, y0, x1, y1, 1)
        } else {
            (x1, y1, x0, y0, -1)
        };
        if y0 == y1 {
            return None;
        }
        let dx = (x1 - x0) >> 10;
        let dy = (y1 - y0) >> 10;
        let slope = fixed_ratio(dx, dy);
        let inverse = match slope.abs() {
            0 => i64::from(i32::MAX),
            v if v < 1_024 => (1 << 22) / v,
            _ => fixed_ratio(dy, dx).abs(),
        };
        Some(Self {
            y0,
            y1,
            x: x0,
            dx: slope,
            inverse,
            direction,
        })
    }
}

fn fixed_ratio(n: i64, d: i64) -> i64 {
    if (8..1_024).contains(&d.abs()) && n.abs() < 131_072 {
        (n * ((1 << 22) / d.abs()) * d.signum()) >> 6
    } else {
        (n << 16) / d
    }
}

fn clip_line(a: [f32; 2], b: [f32; 2], width: i32, height: i32, out: &mut Vec<Edge>) {
    let [width, height] = [width as f32, height as f32];
    let all = |f: fn(f32, f32) -> f32, axis| f(a[axis], b[axis]);
    if a[1] == b[1] || all(f32::max, 1) <= 0. || all(f32::min, 1) >= height {
        return;
    }
    let interpolate = |a: [f32; 2], b: [f32; 2], axis: usize, at: f32| {
        let other = 1 - axis;
        let f = |v| f64::from(v);
        (f(a[other])
            + (f(at) - f(a[axis])) * (f(b[other]) - f(a[other])) / (f(b[axis]) - f(a[axis])))
            as f32
    };
    let clip_y = |[x, y]: [f32; 2]| {
        let limit = y.clamp(0., height);
        [
            if limit == y {
                x
            } else {
                interpolate(a, b, 1, limit)
            },
            limit,
        ]
    };
    let (a, b) = (clip_y(a), clip_y(b));
    // A segment wholly past the right clip cannot change visible winding.
    // Do not introduce its Y events by projecting it onto the clip edge;
    // span pairs that reach the boundary are closed there by the sweep.
    if a[0].min(b[0]) >= width {
        return;
    }
    let emit = |out: &mut Vec<Edge>, mut a: [f32; 2], mut b: [f32; 2]| {
        a[0] = a[0].clamp(0., width);
        b[0] = b[0].clamp(0., width);
        if let Some(edge) = Edge::new(a, b) {
            out.push(edge);
        }
    };
    let mut last = a;
    for x in if a[0] < b[0] {
        [0., width]
    } else {
        [width, 0.]
    } {
        if a[0].min(b[0]) < x && x < a[0].max(b[0]) {
            let hit = [x, interpolate(a, b, 0, x)];
            emit(out, last, hit);
            last = hit;
        }
    }
    emit(out, last, b);
}

fn floor_x(x: i64) -> i64 {
    x.div_euclid(PIXEL)
}
fn ceil_x(x: i64) -> i64 {
    floor_x(x + PIXEL - 1)
}

fn triangle(width: i64, inverse: i64) -> i64 {
    let width = width >> 11;
    ((width * width * (inverse >> 11)) >> 8) & 255
}

#[derive(Clone, Copy)]
struct Side {
    a: i64,
    b: i64,
    inverse: i64,
}

impl Side {
    fn alpha(self, x: i64, h: i64, left: bool, separated: bool) -> i64 {
        let low = self.a.min(self.b) - x * PIXEL;
        let high = self.a.max(self.b) - x * PIXEL;
        if low >= PIXEL {
            return if left { 0 } else { h };
        }
        if high <= 0 {
            return if left { h } else { 0 };
        }
        let l = floor_x(low);
        let r = ceil_x(high);
        let d = self.inverse;
        if r == l + 1 {
            let mean = (low + high) / 2 - l * PIXEL;
            let inside = if left { PIXEL - mean } else { mean };
            if separated {
                let value = (inside >> 8).min(255);
                return if h == 255 { value } else { (value * h) >> 8 };
            }
            return h - ((((PIXEL - inside) >> 8) * h) >> 8);
        }
        if r == l + 2 {
            let middle = (l + 1) * PIXEL;
            let right_cell = l < 0;
            let area = triangle(
                if right_cell {
                    high - middle
                } else {
                    middle - low
                },
                d,
            );
            return if right_cell == left { h - area } else { area };
        }
        let initial = (l + 1) * PIXEL - low;
        let terminal = high - (r - 1) * PIXEL;
        let cell = -l;
        let count = r - l;
        if (left && cell == 0) || (!left && cell == count - 1) {
            return h.min(triangle(if left { initial } else { terminal }, d));
        }
        let width = if left { terminal } else { initial };
        let endpoint = (width * d) >> 16;
        let distance = if left { count - 1 - cell } else { cell };
        let outside = if distance == 0 {
            (width * endpoint) >> 25
        } else {
            (endpoint + (d >> 1) + (distance - 1) * d) >> 8
        };
        (h - outside).max(0)
    }
}

#[derive(Clone, Copy)]
struct Trapezoid {
    left: Side,
    right: Side,
    height: i64,
}
impl Trapezoid {
    fn new(l: Edge, r: Edge, shift: u32) -> Option<Self> {
        if l.x > r.x {
            return None;
        }
        let mut left = Side {
            a: l.x,
            b: l.x + (l.dx >> shift),
            inverse: l.inverse,
        };
        let mut right = Side {
            a: r.x,
            b: r.x + (r.dx >> shift),
            inverse: r.inverse,
        };
        if left.b > right.b {
            let tip = (left.a.min(left.b).max(right.a.min(right.b))
                + left.a.max(left.b).min(right.a.max(right.b)))
            .div_euclid(2);
            left.b = tip;
            right.b = tip;
        }
        let height = (255 * (PIXEL >> shift) + PIXEL / 2) >> 16;
        Some(Self {
            left,
            right,
            height,
        })
    }
    fn alpha(self, x: i64) -> i64 {
        let (l, r, h) = (self.left, self.right, self.height);
        if floor_x(l.a.min(l.b)) == x && ceil_x(r.a.max(r.b)) == x + 1 {
            let coverage = (((r.a - l.a + r.b - l.b) / 2) >> 8).min(255);
            return if h == 255 {
                coverage
            } else {
                (coverage * h) >> 8
            };
        }
        let separated = ceil_x(l.a.max(l.b)) <= floor_x(r.a.min(r.b));
        (l.alpha(x, h, true, separated) + r.alpha(x, h, false, separated) - h).clamp(0, 255)
    }
}

#[derive(Clone, Copy)]
struct Delta {
    x: i64,
    coverage: i64,
    accumulated: i64,
}

fn record_interval(events: &mut Vec<Delta>, x0: i64, x1: i64, coverage: i64, partial: bool) {
    if x0 >= x1 || coverage <= 0 {
        return;
    }
    let accumulated = i64::from(partial);
    events.push(Delta {
        x: x0,
        coverage,
        accumulated,
    });
    events.push(Delta {
        x: x1,
        coverage: -coverage,
        accumulated: -accumulated,
    });
}

fn emit_row(events: &mut Vec<Delta>, out: &mut Vec<Span>, y: i32) {
    events.sort_unstable_by_key(|event| event.x);
    let (mut start, mut coverage, mut accumulated) = (0, 0, 0);
    for event in events.drain(..) {
        if start != event.x && coverage > 0 {
            let alpha = match (accumulated > 0, coverage.clamp(0, 255)) {
                (true, v) if v < 8 => 0,
                (true, v) if v > 247 => 255,
                (_, v) => v as u8,
            };
            if alpha != 0 {
                let (x0, x1) = (start as i32, event.x as i32);
                if let Some(last) = out
                    .last_mut()
                    .filter(|last| last.y == y && last.x1 == x0 && last.alpha == alpha)
                {
                    last.x1 = x1;
                } else {
                    out.push(Span { y, x0, x1, alpha });
                }
            }
        }
        start = event.x;
        coverage += event.coverage;
        accumulated += event.accumulated;
    }
}

/// Scan only active contour edges; wide opaque interiors add two events,
/// not one operation per pixel. Excessive trapezoid work uses the mesh path.
fn scan(segments: &[([f32; 2], [f32; 2])], width: i32, height: i32) -> Option<Vec<Span>> {
    if segments.len() > EDGE_BUDGET
        || !(1..=16_384).contains(&width)
        || !(1..=4_096).contains(&height)
        || segments.iter().any(|(a, b)| {
            a.iter()
                .chain(b)
                .any(|p| !p.is_finite() || p.abs() > 16_384.)
        })
    {
        return None;
    }
    let mut edges = Vec::with_capacity(segments.len());
    let fully_inside = segments
        .iter()
        .flat_map(|(a, b)| [a, b])
        .all(|&[x, y]| (0. ..=width as f32).contains(&x) && (0. ..=height as f32).contains(&y));
    for &(a, b) in segments {
        if fully_inside {
            edges.extend(Edge::new(a, b));
        } else {
            clip_line(a, b, width, height, &mut edges);
        }
    }
    edges.sort_by_key(|e| (e.y0, e.x, e.dx));
    let mut active: Vec<Edge> = Vec::new();
    let mut pairs: Vec<(Edge, Edge)> = Vec::new();
    let mut waiting = edges.into_iter().peekable();
    let mut spans = Vec::new();
    let mut events = Vec::new();
    let mut y = waiting.peek().map_or(0, |edge| edge.y0);
    let mut row = (y / PIXEL) as i32;
    let mut boundary_columns = 0;
    loop {
        active.retain(|e| e.y1 > y);
        while waiting.peek().is_some_and(|edge| edge.y0 <= y) {
            active.push(waiting.next()?);
        }
        if active.is_empty() {
            let Some(next) = waiting.peek() else {
                break;
            };
            y = next.y0;
            continue;
        }
        let current_row = (y / PIXEL) as i32;
        if current_row != row {
            emit_row(&mut events, &mut spans, row);
            if spans.len() > SPAN_BUDGET {
                return None;
            }
            row = current_row;
        }
        // Once an edge is active, coincident X values retain the sweep
        // order. Breaking a tie by slope can skip a quarter-row crossing.
        active.sort_by_key(|e| e.x);
        let scan_end = active
            .iter()
            .map(|e| e.y1)
            .min()?
            .min((i64::from(row) + 1) * PIXEL);
        let mut stop = waiting.peek().map_or(scan_end, |e| scan_end.min(e.y0));
        if active
            .windows(2)
            .any(|w| w[0].x + w[0].dx > w[1].x + w[1].dx)
        {
            stop = stop.min(y + QUARTER);
        }
        let shift = match (stop - y) / QUARTER {
            1 | 3 => 2,
            2 => 1,
            4 => 0,
            _ => return None,
        };
        let stride = PIXEL >> shift;
        let mut winding = 0;
        let mut left = active[0];
        pairs.clear();
        for &edge in &active {
            let before = winding;
            winding += edge.direction;
            if before == 0 && winding != 0 {
                left = edge;
            }
            if before != 0 && winding == 0 {
                pairs.push((left, edge));
            }
        }
        if winding != 0 {
            pairs.push((
                left,
                Edge {
                    y0: y,
                    y1: y + stride,
                    x: i64::from(width) * PIXEL,
                    dx: 0,
                    inverse: 0,
                    direction: 0,
                },
            ));
        }
        let mut prev_end = 0;
        for (index, &(left, right)) in pairs.iter().enumerate() {
            let Some(strip) = Trapezoid::new(left, right, shift) else {
                continue;
            };
            let l = strip.left;
            let r = strip.right;
            let start = floor_x(l.a.min(l.b)).clamp(0, i64::from(width));
            let end = ceil_x(r.a.max(r.b)).clamp(0, i64::from(width));
            let next = pairs.get(index + 1).is_some_and(|&(edge, _)| {
                edge.y0 < stop && right.x + PIXEL >= edge.x - edge.dx.abs()
            });
            let partial = stride != PIXEL || prev_end > floor_x(l.a.min(l.b)) || next;
            let inner_start = ceil_x(l.a.max(l.b)).clamp(start, end.max(start));
            let inner_end = floor_x(r.a.min(r.b)).clamp(inner_start, end.max(inner_start));
            let boundary = (inner_start - start) + (end - inner_end).max(0);
            boundary_columns += boundary as usize;
            if boundary_columns > BOUNDARY_COLUMN_BUDGET {
                return None;
            }
            for x in (start..inner_start).chain(inner_end..end) {
                record_interval(&mut events, x, x + 1, strip.alpha(x), partial);
            }
            record_interval(&mut events, inner_start, inner_end, strip.height, partial);
            prev_end = end;
        }
        for edge in &mut active {
            edge.x += edge.dx >> shift;
        }
        y += stride;
    }
    emit_row(&mut events, &mut spans, row);
    (spans.len() <= SPAN_BUDGET).then_some(spans)
}

type Segment64 = ([f64; 2], [f64; 2]);

pub(crate) struct CompoundStrokeSource {
    segments: Vec<Segment64>,
    pub(crate) bounds: Rect,
    color: Color,
}

impl CompoundStrokeSource {
    pub(crate) fn from_commands(
        commands: &[PaintCommand],
        initial: Transform,
        scale: f32,
    ) -> Option<Self> {
        if commands.len() > 16 || !scale.is_finite() || scale <= 0. {
            return None;
        }
        let mut transform = initial;
        let mut stack = Vec::new();
        let mut draw = None;
        for command in commands {
            match command {
                PaintCommand::PushTransform { transform: local } => {
                    stack.push(transform);
                    transform = transform.then(*local);
                }
                PaintCommand::PopTransform => transform = stack.pop()?,
                PaintCommand::PushSurfacePartition { .. } | PaintCommand::PopSurfacePartition => {}
                PaintCommand::StrokePath {
                    path,
                    brush: Brush::Solid(color),
                    stroke,
                } if draw.is_none() && color.alpha == 255 => {
                    draw = Some((path.as_ref(), *color, *stroke, transform));
                }
                _ => return None,
            }
        }
        if !stack.is_empty() {
            return None;
        }
        let (path, color, stroke, transform) = draw?;
        let path = path.bez_path();
        let input = path.elements();
        if input.len() > 20
            || input
                .iter()
                .filter(|v| matches!(v, PathEl::MoveTo(_)))
                .count()
                < 2
            || input
                .iter()
                .any(|v| !matches!(v, PathEl::MoveTo(_) | PathEl::LineTo(_) | PathEl::ClosePath))
        {
            return None;
        }
        let outline = crate::geometry::stroke_outline(path, stroke)?;
        let transform = transform.to_kurbo();
        let place = |p| {
            let p: kurbo::Point = transform * p;
            [p.x, p.y]
        };
        let (mut start, mut prev) = (None, None);
        let mut segments = Vec::new();
        let (mut min, mut max) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for e in outline.elements() {
            match *e {
                PathEl::MoveTo(p) => {
                    if prev.is_some() {
                        return None;
                    }
                    start = Some(place(p));
                    prev = start;
                }
                PathEl::LineTo(p) => {
                    let point = place(p);
                    segments.push((prev.replace(point)?, point));
                }
                PathEl::ClosePath => segments.push((prev.take()?, start.take()?)),
                _ => return None,
            }
        }
        if prev.is_some() || segments.is_empty() || segments.len() > EDGE_BUDGET {
            return None;
        }
        for (a, b) in &segments {
            for i in 0..2 {
                if !a[i].is_finite() || !b[i].is_finite() {
                    return None;
                }
                min[i] = min[i].min(a[i]).min(b[i]);
                max[i] = max[i].max(a[i]).max(b[i]);
            }
        }
        let bounds = Rect::from_origin_size(
            Offset::new(min[0] as f32, min[1] as f32),
            Size::maybe_new((max[0] - min[0]) as f32, (max[1] - min[1]) as f32)?,
        );
        let (w, h) = (
            (bounds.size.width * scale).ceil(),
            (bounds.size.height * scale).ceil(),
        );
        // The small-mask raster variant has different quantization.
        // This scan is confined to the bounded ordinary compound variant.
        if (w <= 32. && w * h <= 1_024.) || h > 4_096. || w > 16_384. || h < 10. {
            return None;
        }
        Some(Self {
            segments,
            bounds,
            color,
        })
    }

    pub(crate) fn instances(
        &self,
        origin: Offset,
        width: u32,
        height: u32,
        scale: f32,
    ) -> Option<Vec<RectangleInstance>> {
        let physical = |[x, y]: [f64; 2]| {
            [
                ((x - f64::from(origin.x)) * f64::from(scale)) as f32,
                ((y - f64::from(origin.y)) * f64::from(scale)) as f32,
            ]
        };
        let segments: Vec<_> = self
            .segments
            .iter()
            .map(|&(a, b)| (physical(a), physical(b)))
            .collect();
        Some(
            scan(&segments, width as i32, height as i32)?
                .into_iter()
                .map(|span| RectangleInstance {
                    rect: Rect::from_origin_size(
                        Offset::new(span.x0 as f32 / scale, span.y as f32 / scale),
                        Size::new((span.x1 - span.x0) as f32 / scale, scale.recip()),
                    ),
                    color: Color {
                        alpha: span.alpha,
                        ..self.color
                    },
                })
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_overlapping_contours_emit_one_opaque_span_per_row() {
        let corners = |left, right| [[left, 0.], [right, 0.], [right, 2.], [left, 2.]];
        let mut edges = Vec::new();
        for contour in [corners(100., 14000.), corners(7000., 16000.)] {
            edges.extend((0..4).map(|i| (contour[i], contour[(i + 1) % 4])));
        }
        assert_eq!(
            scan(&edges, 16_384, 2).unwrap(),
            [
                Span {
                    y: 0,
                    x0: 100,
                    x1: 16_000,
                    alpha: 255
                },
                Span {
                    y: 1,
                    x0: 100,
                    x1: 16_000,
                    alpha: 255
                },
            ],
        );
        assert!(scan(&edges, 16_385, 2).is_none());
    }

    #[test]
    fn a_contour_crossing_the_right_clip_closes_at_the_viewport() {
        let points = [[6., 0.], [40., 0.], [40., 2.], [6., 2.]];
        let edges = std::array::from_fn::<_, 4, _>(|i| (points[i], points[(i + 1) % 4]));
        assert_eq!(
            scan(&edges, 16, 2).unwrap(),
            [
                Span {
                    y: 0,
                    x0: 6,
                    x1: 16,
                    alpha: 255
                },
                Span {
                    y: 1,
                    x0: 6,
                    x1: 16,
                    alpha: 255
                },
            ],
        );
    }
}
