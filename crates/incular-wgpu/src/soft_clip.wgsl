// Each analytic clip is expressed in its containing framebuffer's physical
// pixels. Index zero is the empty stack; other entries link to their parent.
struct SoftClip {
  rect: vec4<f32>,
  radii: vec4<f32>,
  link: vec4<u32>,
}
// The table is a texture of three texels per node, 256 nodes per row
// (`SOFT_CLIPS_PER_ROW`): WebGL2 has no fragment storage buffers.
@group(1) @binding(0) var soft_clip_table: texture_2d<u32>;
@group(1) @binding(1) var<uniform> soft_clip_index: vec4<u32>;

fn soft_clip(index: u32) -> SoftClip {
  let texel = vec2<u32>((index % 256u) * 3u, index / 256u);
  return SoftClip(
    bitcast<vec4<f32>>(textureLoad(soft_clip_table, texel, 0)),
    bitcast<vec4<f32>>(textureLoad(soft_clip_table, texel + vec2(1u, 0u), 0)),
    textureLoad(soft_clip_table, texel + vec2(2u, 0u), 0),
  );
}

// Pixel-square intersection with a half-plane. Along a diagonal the
// projected box is triangular at its extremes, not a linear ramp.
fn half_plane_coverage(distance: f32, normal: vec2<f32>) -> f32 {
  let axis = abs(normal);
  let short = min(axis.x, axis.y);
  let long = max(axis.x, axis.y);
  let width = long + short;
  let x = clamp(0.5 * width - distance, 0., width);
  if (short < 1e-5) {
    return clamp(x / long, 0., 1.);
  }
  if (x < short) {
    return x * x / (2. * long * short);
  }
  if (x > long) {
    let rest = width - x;
    return 1. - rest * rest / (2. * long * short);
  }
  return (x - 0.5 * short) / long;
}

fn convex_clip_weight(point: vec2<f32>, inner: vec4<f32>, first: u32, count: u32) -> f32 {
  if (all(abs(point - inner.xy) <= inner.zw)) {
    return 1.;
  }
  var weight = 1.;
  for (var i = 0u; i < count; i += 1u) {
    let edge = soft_clip(first + i);
    let normal = edge.radii.xy;
    let distance = dot(normal, point - edge.rect.xy);
    // A pixel that meets two edges at a polygon corner uses both
    // coverages. Single-edge pixels use their exact intersection area.
    weight *= half_plane_coverage(distance, normal);
    if (weight == 0.) {
      break;
    }
  }
  return weight;
}

// Transform the implicit local ellipse's gradient to framebuffer space.
// Near its boundary, the tangent's intersection with the device pixel
// approximates coverage. At the straight/curved join the gradients coincide.
fn elliptical_corner_weight(
  side: vec2<f32>, radius: vec2<f32>, row_x: vec2<f32>, row_y: vec2<f32>,
) -> f32 {
  if (any(radius <= vec2(0.)) || any(side >= radius)) {
    return 1.;
  }
  let q = (side - radius) / radius;
  let rho = length(q);
  if (rho < 1e-6) {
    return 1.;
  }
  let deriv = q / radius;
  let gradient = deriv.x * row_x + deriv.y * row_y;
  let norm = length(gradient);
  if (norm < 1e-6) {
    return select(0., 1., rho <= 1.);
  }
  return half_plane_coverage((rho - 1.) * rho / norm, gradient / norm);
}

fn elliptical_rrect_clip_weight(point: vec2<f32>, mask: SoftClip) -> f32 {
  let row_x = mask.radii.xy;
  let row_y = mask.radii.zw;
  let delta = point - mask.rect.xy;
  let p = vec2(dot(row_x, delta), dot(row_y, delta));
  let remaining = mask.rect.zw - p;
  let footprint = 0.5 * vec2(
    abs(row_x.x) + abs(row_x.y), abs(row_y.x) + abs(row_y.y),
  );
  let side = min(p, remaining);
  if (any(side <= -footprint)) {
    return 0.;
  }
  let corners = soft_clip(mask.link.z);
  let left = max(corners.rect.x, corners.rect.w);
  let top = max(corners.radii.x, corners.radii.y);
  let right = max(corners.rect.y, corners.rect.z);
  let bottom = max(corners.radii.z, corners.radii.w);
  if (all(p >= max(footprint, vec2(left, top))) &&
      all(remaining >= max(footprint, vec2(right, bottom)))) {
    return 1.;
  }

  var axis_weight = vec2(1.);
  if (side.x < footprint.x) {
    let norm = length(row_x);
    axis_weight.x = half_plane_coverage(-side.x / norm, row_x / norm);
  }
  if (side.y < footprint.y) {
    let norm = length(row_y);
    axis_weight.y = half_plane_coverage(-side.y / norm, row_y / norm);
  }
  let tl = elliptical_corner_weight(p, vec2(corners.rect.x, corners.radii.x), row_x, row_y);
  let tr = elliptical_corner_weight(
    vec2(remaining.x, p.y), vec2(corners.rect.y, corners.radii.y), -row_x, row_y,
  );
  let br = elliptical_corner_weight(
    remaining, vec2(corners.rect.z, corners.radii.z), -row_x, -row_y,
  );
  let bl = elliptical_corner_weight(
    vec2(p.x, remaining.y), vec2(corners.rect.w, corners.radii.w), row_x, -row_y,
  );
  return min(axis_weight.x * axis_weight.y, min(min(tl, tr), min(br, bl)));
}

fn convex_scan_clip_weight(point: vec2<f32>, mask: SoftClip) -> f32 {
  if (all(abs(point - mask.rect.xy) <= mask.rect.zw)) {
    return 1.;
  }
  var vertices: ConvexScanVertices;
  var slopes: ConvexScanSlopes;
  let count = convex_count(mask.link.w);
  for (var i = 0u; i < count; i += 1u) {
    let edge = soft_clip(mask.link.z + i);
    vertices[i] = edge.rect.xy;
    slopes[i] = edge.rect.z;
  }
  return convex_pixel_coverage(point, vertices, mask.link.w, slopes, mask.radii.x);
}

// For a simple polygon, right edges add and left edges subtract
// their area to the left of the crossing. This integrates concave
// corners without painting rectilinear holes or multiplying corners
// that lie on different portions of the same contour.
fn linear_clip_weight(point: vec2<f32>, first: u32, count: u32) -> f32 {
  let origin = point - vec2(0.5);
  var area = 0.;
  for (var i = 0u; i < count; i += 1u) {
    let edge = soft_clip(first + i).rect;
    let a = edge.xy - origin;
    let b = edge.zw - origin;
    let ys = vec2(max(min(a.y, b.y), 0.), min(max(a.y, b.y), 1.));
    if (ys.x >= ys.y || max(a.x, b.x) <= 0.) { continue; }
    let height = sign(b.y - a.y) * (ys.y - ys.x);
    if (min(a.x, b.x) >= 1.) {
      area += height;
    } else {
      let t = (ys - a.y) / (b.y - a.y);
      let xs = vec2(a.x) + t * (b.x - a.x);
      area += height * average_unit_clamp(xs);
    }
  }
  return round(clamp(area, 0., 1.) * 255.) / 255.;
}

fn rect_pixel_area(origin: vec2<f32>, rect: vec4<f32>) -> f32 {
  let span = max(vec2(0.), min(origin + vec2(1.), rect.zw) - max(origin, rect.xy));
  return span.x * span.y;
}

// A partial row is covered in integer quarter-row/half-row steps.
// The full-width run keeps its row weight; an edge cell multiplies the
// truncated horizontal byte by each partial-row byte separately.
fn rect_span_alpha(pixel_x: f32, lo: f32, hi: f32, quarters: u32) -> u32 {
  let width = min(pixel_x + 1., hi) - max(pixel_x, lo);
  if (width <= 0.) { return 0u; }
  if (width >= 1.) {
    return min(quarters * 64u, 255u);
  }
  let byte = min(u32(256. * width), 255u);
  return switch_rect_weight(byte, quarters);
}

fn switch_rect_weight(byte: u32, quarters: u32) -> u32 {
  switch quarters {
    case 1u: { return byte >> 2u; }
    case 2u: { return byte >> 1u; }
    case 3u: { return (byte >> 2u) + (byte >> 1u); }
    case 4u: { return (byte * 255u) >> 8u; }
    default: { return 0u; }
  }
}

fn paired_rect_row_alpha(pixel_x: f32, limits: vec4<f32>, xor: bool, quarters: u32) -> u32 {
  let a = limits.xy;
  let b = limits.zw;
  let left = select(b, a, a.x <= b.x);
  let right = select(a, b, a.x <= b.x);
  if (left.y <= right.x) {
    return rect_span_alpha(pixel_x, left.x, left.y, quarters)
        + rect_span_alpha(pixel_x, right.x, right.y, quarters);
  }
  let end = max(left.y, right.y);
  if (xor) {
    return rect_span_alpha(pixel_x, left.x, right.x, quarters)
        + rect_span_alpha(pixel_x, min(left.y, right.y), end, quarters);
  }
  return rect_span_alpha(pixel_x, left.x, end, quarters);
}

fn paired_rect_clip_weight(point: vec2<f32>, mask: SoftClip) -> f32 {
  let origin = point - vec2(0.5);
  let a = mask.rect;
  let b = mask.radii;
  let xor = mask.link.z != 0u;
  // Most pixels are either entirely inside or entirely outside each rect.
  // Keep the cheap truth-table case before evaluating fractional rows.
  let cover_a = rect_pixel_area(origin, a);
  let cover_b = rect_pixel_area(origin, b);
  if ((cover_a == 0. || cover_a == 1.) && (cover_b == 0. || cover_b == 1.)) {
    return select(max(cover_a, cover_b), abs(cover_a - cover_b), xor);
  }
  var alpha = 0u;
  var top = origin.y;
  let finish = top + 1.;
  for (var i = 0u; i < 5u && top < finish; i += 1u) {
    let possible = vec4(a.y, a.w, b.y, b.w);
    let after = select(vec4(finish), possible, possible > vec4(top));
    let bottom = min(finish, min(min(after.x, after.y), min(after.z, after.w)));
    let active_a = top >= a.y && top < a.w;
    let active_b = top >= b.y && top < b.w;
    let quarters = u32((bottom - top) * 4.);
    if (active_a && active_b) {
      alpha += paired_rect_row_alpha(origin.x, vec4(a.xz, b.xz), xor, quarters);
    } else if (active_a || active_b) {
      let range = select(b.xz, a.xz, active_a);
      alpha += rect_span_alpha(origin.x, range.x, range.y, quarters);
    }
    top = bottom;
  }
  // The reference run mask discards the faintest cells and saturates
  // near-opaque cells after accumulating the row contributions.
  if (alpha < 8u) { return 0.; }
  if (alpha > 247u) { return 1.; }
  return f32(alpha) / 255.;
}

// For a straight nonconvex contour the run mask evaluates line crossings
// in fixed precision, without the compact convex scan's horizontal snap.
fn scan_ceil(value: i32) -> i32 {
  return (value + 65535) >> 16u;
}

fn scan_triangle(width: i32, inverse: i32) -> i32 {
  let w = u32(max(width, 0)) >> 11u;
  return i32((w * w * (u32(inverse) >> 11u) >> 8u) & 255u);
}

fn scan_one_span(low: i32, high: i32, height: i32) -> i32 {
  let alpha = ((low + high) >> 9u);
  return (alpha * height) >> 8u;
}

// Only the pixel at local x = 0 is needed. Return the alpha to
// subtract along the given boundary, including the two-cell shortcut.
fn scan_outside(low: i32, high: i32, inverse: i32, height: i32, left: bool) -> i32 {
  let first = low >> 16u;
  let last = scan_ceil(high);
  if (first > 0 || last <= 0) { return 0; }
  let count = last - first;
  let l = low - (first << 16u);
  let r = high - (first << 16u);
  if (count == 1) {
    if (left) { return scan_one_span(l, r, height); }
    return scan_one_span(65536 - l, 65536 - r, height);
  }
  let w0 = 65536 - l;
  let w1 = r - ((count - 1) << 16u);
  let col = -first;
  if (count == 2) {
    if (left) {
      return select(scan_triangle(w1, inverse), height - scan_triangle(w0, inverse), col == 0);
    }
    return select(height - scan_triangle(w1, inverse), scan_triangle(w0, inverse), col == 0);
  }
  let width = u32(select(w0, w1, left));
  let projected = (width * u32(inverse)) >> 16u;
  let from_outer = select(col, count - 1 - col, left);
  if (from_outer == 0) { return i32((width * projected) >> 25u); }
  if (from_outer == count - 1) {
    return height - scan_triangle(select(w1, w0, left), inverse);
  }
  return i32((projected + (u32(inverse) >> 1u) + u32(from_outer - 1) * u32(inverse)) >> 8u);
}

fn quantized_span_in_pixel(left: vec3<i32>, right: vec3<i32>, height: i32) -> i32 {
  if (left.x > right.x) { return 0; }
  var lower_left = left.y;
  var lower_right = right.y;
  if (lower_left > lower_right) {
    let overlap_lo = max(min(left.x, left.y), min(right.x, right.y));
    let overlap_hi = min(max(left.x, left.y), max(right.x, right.y));
    lower_left = (overlap_lo + overlap_hi) >> 1u;
    lower_right = lower_left;
  }
  let l0 = min(left.x, lower_left);
  let l1 = max(left.x, lower_left);
  let r0 = min(right.x, lower_right);
  let r1 = max(right.x, lower_right);
  let start = scan_ceil(l1);
  let end = r0 >> 16u;
  if ((l0 >> 16u) > 0 || scan_ceil(r1) <= 0) { return 0; }
  if (start <= end && start <= 0 && end > 0) { return height; }
  if (start <= end && start > 0) {
    let count = start - (l0 >> 16u);
    if (count == 1) { return scan_one_span((start << 16u) - l0, (start << 16u) - l1, height); }
    if (count == 2) {
      let first = ((start - 1) << 16u) - l0;
      let second = l1 - l0 - first;
      return select(height - scan_triangle(second, left.z), scan_triangle(first, left.z), start == 2);
    }
    return max(0, height - scan_outside(l0, l1, left.z, height, true));
  }
  if (start <= end) {
    let count = scan_ceil(r1) - end;
    if (count == 1) { return scan_one_span(r0 - (end << 16u), r1 - (end << 16u), height); }
    if (count == 2) {
      let first = ((end + 1) << 16u) - r0;
      let second = r1 - r0 - first;
      return select(scan_triangle(second, right.z), height - scan_triangle(first, right.z), end == 0);
    }
    return max(0, height - scan_outside(r0, r1, right.z, height, false));
  }
  if (scan_ceil(r1) - (l0 >> 16u) == 1) {
    return scan_one_span(r0 - l0, r1 - l1, height);
  }
  return max(0, height - scan_outside(l0, l1, left.z, height, true)
      - scan_outside(r0, r1, right.z, height, false));
}

fn advance_scan(slope: i32, quarter_rows: i32) -> i32 {
  return slope * (quarter_rows >> 2u) + ((slope * (quarter_rows & 3)) >> 2u);
}

fn linear_crossings(data: SoftClip, origin: vec2<f32>, top: f32, rows: i32, prefix: vec2<i32>) -> vec4<i32> {
  let slope = bitcast<i32>(data.link.x);
  let delta_y = i32((top - data.rect.y) * 4.);
  let splits = prefix - vec2<i32>(data.radii.xy);
  // Moving in separate half and quarter steps drops low slope bits.
  // Recover that accumulated loss from the edge and row prefixes.
  let loss = ((slope & 3) * splits.x + 2 * (slope & 1) * splits.y) >> 2u;
  let u = i32((data.rect.x - origin.x) * 65536.) + advance_scan(slope, delta_y) - loss;
  let v = u + advance_scan(slope, rows);
  return vec4(u, v, i32(data.link.y), slope);
}

fn local_crossings(edge: vec4<i32>) -> vec3<i32> {
  // Far-away crossings determine winding, but contribute no partial area.
  return vec3(clamp(edge.xy, vec2(-8388608), vec2(8388608)), edge.z);
}

struct DirectedCrossing {
  coords: vec4<i32>,
  winding: i32,
}

fn scan_inside(winding: i32, even_odd: bool) -> bool {
  return select(winding != 0, (winding & 1) != 0, even_odd);
}

fn linear_quantized_weight(point: vec2<f32>, mask: SoftClip) -> f32 {
  let first = mask.link.z;
  let count = mask.link.w;
  let even_odd = mask.radii.x != 0.;
  let origin = point - vec2(0.5);
  let finish = origin.y + 1.;
  let scheduled = mask.rect.y != 0.;
  var prefix = vec2<i32>(0);
  var cuts = 0u;
  if (scheduled) {
    let row = origin.y - mask.rect.x;
    if (row < 0. || row >= mask.rect.y) { return 0.; }
    let phase = soft_clip(first + count + u32(row)).link;
    prefix = vec2<i32>(phase.xy);
    cuts = phase.z;
  }
  // Interior and empty pixels are the common cases. If the row crosses
  // neither a vertex nor an edge at this cell, a winding test is enough.
  var simple_pixel = cuts == 0u;
  var right_winding = 0;
  for (var i = 0u; simple_pixel && i < count; i += 1u) {
    let data = soft_clip(first + i);
    if ((data.rect.y > origin.y && data.rect.y < finish) ||
        (data.rect.w > origin.y && data.rect.w < finish)) {
      simple_pixel = false;
      break;
    }
    if (data.rect.y > origin.y || data.rect.w < finish) { continue; }
    let e = linear_crossings(data, origin, origin.y, 4, prefix);
    if (max(e.x, e.y) <= 0) { continue; }
    if (min(e.x, e.y) >= 65536) {
      right_winding += bitcast<i32>(data.link.z);
    } else {
      simple_pixel = false;
      break;
    }
  }
  if (simple_pixel) { return select(0., 1., scan_inside(right_winding, even_odd)); }

  var top = origin.y;
  var alpha = 0;
  for (var band = 0u; band < 4u && top < finish; band += 1u) {
    var bottom = finish;
    if (scheduled) {
      let passed = u32((top - origin.y) * 4.);
      let future = (cuts | 16u) & (0xffffffffu << (passed + 1u));
      // Only the four quarter-row boundaries can be the next cut.
      var next_quarter = select(4u, 3u, (future & 8u) != 0u);
      next_quarter = select(next_quarter, 2u, (future & 4u) != 0u);
      next_quarter = select(next_quarter, 1u, (future & 2u) != 0u);
      bottom = origin.y + 0.25 * f32(next_quarter);
    } else {
      for (var i = 0u; i < count; i += 1u) {
        let data = soft_clip(first + i).rect;
        if (data.y > top && data.y < bottom) { bottom = data.y; }
        if (data.w > top && data.w < bottom) { bottom = data.w; }
      }
      if (bottom - top == 0.75) { bottom = top + 0.25; }
    }
    var sorted: array<DirectedCrossing, 8>;
    var n = 0u;
    var quarters = i32((bottom - top) * 4.);
    for (var i = 0u; i < count; i += 1u) {
      let data = soft_clip(first + i);
      if (top < data.rect.y || top >= data.rect.w) { continue; }
      let entry = linear_crossings(data, origin, top, quarters, prefix);
      var j = n;
      while (j > 0u) {
        let prev = sorted[j - 1u];
        if (prev.coords.x < entry.x || (prev.coords.x == entry.x && prev.coords.w <= entry.w)) { break; }
        sorted[j] = prev;
        j -= 1u;
      }
      sorted[j] = DirectedCrossing(entry, bitcast<i32>(data.link.z));
      n += 1u;
    }
    // A one-row lookahead can reorder close edges even if their
    // actual meeting lies outside this strip. The pinned scan takes
    // a quarter-row step when that reordering is possible.
    if (!scheduled && quarters > 1) {
      for (var i = 1u; i < n; i += 1u) {
        let left = sorted[i - 1u].coords;
        let right = sorted[i].coords;
        if (left.x + left.w > right.x + right.w) {
          bottom = top + 0.25;
          quarters = 1;
          for (var j = 0u; j < n; j += 1u) {
            let edge = sorted[j].coords;
            sorted[j].coords.y = edge.x + advance_scan(edge.w, 1);
          }
          break;
        }
      }
    }
    let height = min(quarters * 64, 255);
    var winding = 0;
    var left = vec4<i32>(0);
    for (var i = 0u; i < n; i += 1u) {
      let edge = sorted[i];
      let was_inside = scan_inside(winding, even_odd);
      winding += edge.winding;
      if (was_inside != scan_inside(winding, even_odd)) {
        if (was_inside) {
          alpha += quantized_span_in_pixel(local_crossings(left), local_crossings(edge.coords), height);
        } else {
          left = edge.coords;
        }
      }
    }
    if (scheduled) {
      if (quarters == 1) { prefix.x += 1; }
      if (quarters == 2) { prefix.y += 1; }
    }
    top = bottom;
  }
  if (alpha < 8) { return 0.; }
  if (alpha > 247) { return 1.; }
  return f32(alpha) / 255.;
}

fn hard_rect_hole(point: vec2<f32>, first: u32) -> f32 {
  let row = i32(floor(point.y));
  let column = i32(floor(point.x));
  var inside = false;
  for (var i = 0u; i < 4u; i += 1u) {
    let edge = soft_clip(first + i);
    let top = i32(edge.rect.x);
    if (row >= top && row < i32(edge.rect.y)) {
      let fixed_x = bitcast<i32>(edge.link.x) + (row - top) * bitcast<i32>(edge.link.y);
      let boundary = (fixed_x + 32768) >> 16u;
      inside = inside != (column >= boundary);
    }
  }
  return select(1., 0., inside);
}

// A side consists of consecutive, nonoverlapping row intervals sorted
// by their exclusive ends. Only its current chord needs to be evaluated.
fn hard_oval_side(row: i32, first: u32, count: u32, missing: i32) -> i32 {
  var lo = 0u;
  var hi = count;
  while (lo < hi) {
    let mid = lo + (hi - lo) / 2u;
    if (row < i32(soft_clip(first + mid).rect.y)) {
      hi = mid;
    } else {
      lo = mid + 1u;
    }
  }
  if (lo >= count) { return missing; }
  let edge = soft_clip(first + lo);
  let top = i32(edge.rect.x);
  if (row < top) { return missing; }
  let x = bitcast<i32>(edge.link.x) + (row - top) * bitcast<i32>(edge.link.y);
  return (x + 32768) >> 16u;
}

fn hard_oval_weight(point: vec2<f32>, mask: SoftClip) -> f32 {
  let row = i32(floor(point.y));
  let column = i32(floor(point.x));
  let left = hard_oval_side(row, mask.link.z, mask.link.w, 2147483647);
  let right = hard_oval_side(row, mask.link.z + mask.link.w, u32(mask.rect.x), -2147483647);
  if (left == 2147483647 || right == -2147483647) { return 0.; }
  return select(0., 1., column >= min(left, right) && column < max(left, right));
}

fn clip_weight(point: vec2<f32>) -> f32 {
  var index = soft_clip_index.x;
  var weight = 1.0;
  while (index != 0u) {
    let mask = soft_clip(index);
    if (mask.link.y == 4u) {
      weight *= convex_clip_weight(point, mask.rect, mask.link.z, mask.link.w);
    } else if (mask.link.y == 5u) {
      weight *= elliptical_rrect_clip_weight(point, mask);
    } else if (mask.link.y == 6u) {
      weight *= convex_scan_clip_weight(point, mask);
    } else if (mask.link.y == 7u) {
      weight *= linear_clip_weight(point, mask.link.z, mask.link.w);
    } else if (mask.link.y == 8u) {
      weight *= paired_rect_clip_weight(point, mask);
    } else if (mask.link.y == 9u) {
      weight *= linear_quantized_weight(point, mask);
    } else if (mask.link.y == 10u) {
      if (mask.link.z == 0u) {
        let inside = all(point >= mask.rect.xy) && all(point < mask.rect.zw);
        weight *= select(1., 0., inside);
      } else {
        // A standalone rectangle resolves into coverage before the
        // clip operation, unlike two contours in a single filled path.
        let area = rect_pixel_area(point - vec2(0.5), mask.rect);
        weight *= 1. - floor(area * 255. + 0.5) / 255.;
      }
    } else if (mask.link.y == 11u) {
      weight *= 1. - convex_scan_clip_weight(point, mask);
    } else if (mask.link.y == 12u) {
      weight *= hard_rect_hole(point, mask.link.z);
    } else if (mask.link.y == 13u) {
      weight *= hard_oval_weight(point, mask);
    } else {
      weight *= analytic_coverage(point, mask.rect, mask.radii, mask.link.y);
    }
    if (weight == 0.0) {
      break;
    }
    index = mask.link.x;
  }
  return weight;
}
