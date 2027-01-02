//! Counting where outlines cross.

use kurbo::{BezPath, ParamCurve, PathEl, PathSeg, Point, Rect};

use crate::work::Work;

/// Straight pieces that stand for a curve. Only the order of magnitude of
/// the count matters.
const PIECES: u8 = 4;
/// Work of preparing a piece and going through it.
const PIECE: usize = 32;

/// A straight piece, along the axis the count goes along and across it.
struct Edge {
    from: [f64; 2],
    to: [f64; 2],
}

impl Edge {
    fn start(&self) -> f64 {
        self.from[0].min(self.to[0])
    }

    fn end(&self) -> f64 {
        self.from[0].max(self.to[0])
    }

    /// Whether the ends of `other` are on different sides.
    fn separates(&self, other: &Self) -> bool {
        let along = [self.to[0] - self.from[0], self.to[1] - self.from[1]];
        let side = |[x, y]: [f64; 2]| along[0] * (y - self.from[1]) - along[1] * (x - self.from[0]);
        side(other.from) * side(other.to) < 0.
    }
}

/// How often the segments of `paths` cross each other. `None` when finding
/// out takes more than there is left, or there are more than `most`.
///
/// Filling an outline and combining two take time and memory for each
/// crossing, and n lines can cross n²/2 times: 4,000 make 8 million.
pub(crate) fn crossings<const N: usize>(
    paths: [&BezPath; N],
    most: usize,
    work: &Work,
) -> Option<usize> {
    let bounds = paths
        .iter()
        .map(|path| path.control_box())
        .reduce(|bounds, other| bounds.union(other))?;
    let segments: usize = paths.iter().map(|path| path.elements().len()).sum();
    if !work.take(segments * usize::from(PIECES) * PIECE) {
        return None;
    }
    let mut edges = Vec::with_capacity(segments);
    for path in paths {
        add_edges(path, bounds, &mut edges);
    }
    edges.sort_unstable_by(|first, second| first.start().total_cmp(&second.start()));
    let mut count = 0;
    // The edges that reach the start of the next one.
    let mut open: Vec<&Edge> = Vec::new();
    for edge in &edges {
        let start = edge.start();
        open.retain(|other| other.end() > start);
        if !work.take(2 * open.len()) {
            return None;
        }
        let crossed = |other: &&&Edge| edge.separates(other) && other.separates(edge);
        count += open.iter().filter(crossed).count();
        if count > most {
            return None;
        }
        open.push(edge);
    }
    Some(count)
}

/// Adds the pieces of `path`, closed as filling does, in a square of size 1
/// for `bounds`.
fn add_edges(path: &BezPath, bounds: Rect, edges: &mut Vec<Edge>) {
    let size = bounds.width().max(bounds.height()).max(f64::MIN_POSITIVE);
    let is_wide = bounds.width() >= bounds.height();
    let place = |point: Point| {
        let across = (point.x - bounds.x0) / size;
        let down = (point.y - bounds.y0) / size;
        if is_wide {
            [across, down]
        } else {
            [down, across]
        }
    };
    let mut add = |from: Point, to: Point| {
        if from != to {
            edges.push(Edge {
                from: place(from),
                to: place(to),
            });
        }
    };
    let (mut first, mut last) = (Point::ZERO, Point::ZERO);
    for element in path.elements() {
        let curve = match *element {
            PathEl::MoveTo(to) => {
                add(last, first);
                (first, last) = (to, to);
                continue;
            }
            PathEl::ClosePath => {
                add(last, first);
                last = first;
                continue;
            }
            PathEl::LineTo(to) => {
                add(last, to);
                last = to;
                continue;
            }
            PathEl::QuadTo(control, to) => PathSeg::Quad(kurbo::QuadBez::new(last, control, to)),
            PathEl::CurveTo(one, two, to) => {
                PathSeg::Cubic(kurbo::CubicBez::new(last, one, two, to))
            }
        };
        for piece in 1..=PIECES {
            let to = curve.eval(f64::from(piece) / f64::from(PIECES));
            add(last, to);
            last = to;
        }
    }
    add(last, first);
}
