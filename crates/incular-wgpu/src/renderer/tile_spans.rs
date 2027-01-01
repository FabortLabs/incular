//! Small, sparse integer-rectilinear fills can use the existing hard-rect
//! stream instead of retaining and dispatching a bounding-box-sized mask.
//! Sweep only vertical-edge event bands, not the covered pixels or rows.

use super::*;
use std::collections::BTreeMap;

const MAX_EDGES: usize = 512;
const MAX_SPANS: usize = 512;
const MAX_CROSSINGS: usize = 16_384;

pub(super) type Edge = (i32, i32, i32);

/// A disjoint, half-open rectangle in physical pixels: left/top/right/bottom.
type Span = [i32; 4];

fn filled(winding: i32, rule: FillRule) -> bool {
    match rule {
        FillRule::NonZero => winding != 0,
        FillRule::EvenOdd => winding % 2 != 0,
    }
}

fn push_band(
    spans: &mut Vec<Span>,
    band: &mut Vec<Span>,
    previous: &mut Option<usize>,
) -> Option<()> {
    if let Some(start) = *previous
        && spans.len() - start == band.len()
        && spans[start..]
            .iter()
            .zip(band.iter())
            .all(|(a, b)| a[0] == b[0] && a[2] == b[2] && a[3] == b[1])
    {
        for (a, b) in spans[start..].iter_mut().zip(band.drain(..)) {
            a[3] = b[3];
        }
    } else {
        if spans.len() + band.len() > MAX_SPANS {
            return None;
        }
        *previous = Some(spans.len());
        spans.append(band);
    }
    Some(())
}

fn sweep(rect: [i32; 4], edges: &[Edge], rule: FillRule) -> Option<Vec<Span>> {
    let [left, top, right, bottom] = rect;
    let pixels = i64::from(right - left) * i64::from(bottom - top);
    if edges.len() > MAX_EDGES || pixels < 512 {
        return None;
    }
    let mut events = Vec::with_capacity(edges.len() * 2);
    for &(x, y, to) in edges {
        let lo = y.min(to).max(top);
        let hi = y.max(to).min(bottom);
        if x >= right || lo >= hi {
            continue;
        }
        let x = x.max(left);
        let delta = if y < to { 1 } else { -1 };
        events.push((lo, x, delta));
        events.push((hi, x, -delta));
    }
    events.sort_unstable();
    let mut active = BTreeMap::<i32, i32>::new();
    let mut cursor = 0;
    let mut spans = Vec::new();
    let mut band = Vec::new();
    let mut previous = None;
    let mut inspected = 0;
    let mut covered = 0i64;
    while cursor < events.len() {
        let y = events[cursor].0;
        while let Some(&(_, x, delta)) = events.get(cursor).filter(|e| e.0 == y) {
            let value = active.entry(x).or_default();
            *value += delta;
            if *value == 0 {
                active.remove(&x);
            }
            cursor += 1;
        }
        let Some(&(next, _, _)) = events.get(cursor) else {
            break;
        };
        inspected += active.len();
        if inspected > MAX_CROSSINGS {
            return None;
        }
        let mut winding = 0;
        let mut start = left;
        for (&x, &delta) in &active {
            let was = filled(winding, rule);
            winding += delta;
            let now = filled(winding, rule);
            if !was && now {
                start = x;
            } else if was && !now && start < x {
                band.push([start, y, x, next]);
            }
        }
        if filled(winding, rule) && start < right {
            band.push([start, y, right, next]);
        }
        for &[x, y, r, b] in &band {
            covered += i64::from(r - x) * i64::from(b - y);
        }
        // Keep dense inputs on the original compute/mesh path.
        // The accepted stream occupies at most one quarter of the dense
        // mask's byte cost, and remains small relative to the source edges.
        if covered * 4 > pixels {
            return None;
        }
        push_band(&mut spans, &mut band, &mut previous)?;
    }
    let instance_bytes = spans.len() * std::mem::size_of::<GpuInstance>();
    if spans.is_empty() || instance_bytes as i64 > pixels || spans.len() > edges.len() * 2 {
        return None;
    }
    Some(spans)
}

pub(super) fn batch(
    rect: [i32; 4],
    edges: &[Edge],
    rule: FillRule,
    color: Color,
    scale: f32,
    clip: ClipState,
) -> Option<DrawBatch> {
    // Preserve all original tile eligibility, but do not introduce the hard
    // rectangle stream into any stencil or soft-clip pass.
    if !matches!(clip, ClipState::Unbounded | ClipState::Rect(_))
        || clip.soft_index() != 0
        || !scale.is_finite()
        || scale <= 0.
    {
        return None;
    }
    let spans = sweep(rect, edges, rule)?;
    let mut instances = Vec::with_capacity(spans.len());
    for [x, y, r, b] in spans {
        let [x, y, w, h] = [x as f32, y as f32, (r - x) as f32, (b - y) as f32];
        let origin = Offset::new(x / scale, y / scale);
        if !origin.x.is_finite() || !origin.y.is_finite() {
            return None;
        }
        let rect = Rect::from_origin_size(origin, Size::maybe_new(w / scale, h / scale)?);
        // The standard rectangle encoder multiplies by the pass scale.
        // Only admit values which reproduce the exact physical endpoints.
        if rect.origin.x * scale != x
            || rect.origin.y * scale != y
            || rect.size.width * scale != w
            || rect.size.height * scale != h
            || (rect.origin.x + rect.size.width) * scale != x + w
            || (rect.origin.y + rect.size.height) * scale != y + h
        {
            return None;
        }
        instances.push(RectangleInstance { rect, color });
    }
    Some(DrawBatch::Rectangles {
        clip,
        instances,
        bounds: BatchBounds::new(rect.map(|v| v as f32), 0),
    })
}

#[cfg(test)]
#[path = "../../tests/unit/tile_spans.rs"]
mod tests;
