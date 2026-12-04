// Opaque triangles and quadrilaterals rendered into their conservative
// device-space bounding box. The retained unit quad reuses the path
// instance stream; unused gradient words carry the polygon's vertices.
struct Out {
  @builtin(position) position: vec4<f32>,
  @location(0) @interpolate(flat) color: vec4<f32>,
  @location(1) @interpolate(flat) first: vec4<f32>,
  @location(2) @interpolate(flat) last: vec4<f32>,
  @location(3) @interpolate(flat) shape: u32,
  @location(4) @interpolate(flat) slopes: vec4<f32>,
  @location(5) @interpolate(flat) phase_margin: f32,
  @location(6) @interpolate(flat) ramp_basis: vec2<f32>,
};

@vertex fn vs_main(
  @location(0) unit: vec2<f32>,
  @location(1) affine: vec4<f32>,
  @location(2) translation: vec4<f32>,
  @location(3) surface: vec4<f32>,
  @location(4) color: vec4<f32>,
  @location(5) first: vec4<f32>,
  @location(6) options: vec4<f32>,
  @location(7) last: vec4<f32>,
) -> Out {
  var physical = unit * affine.xw + translation.xy;
  if (affine.y != 0. || affine.z != 0.) {
    physical = unit.x * affine.xy + unit.y * affine.zw + translation.xy;
  }
  let ndc = physical / surface.xy * vec2(2., -2.) + vec2(-1., 1.);
  return Out(vec4(ndc, 0., 1.), color, first, last, u32(options.z),
      vec4(translation.zw, surface.zw), options.w, options.xy);
}

fn cross2(a: vec2<f32>, b: vec2<f32>) -> f32 {
  return a.x * b.y - a.y * b.x;
}

// Integral of clamp(x, 0, 1). The linear tail avoids loss of
// precision from subtracting two large squared distances.
fn integrated_unit_clamp(x: f32) -> f32 {
  if (x <= 0.) { return 0.; }
  if (x >= 1.) { return x - 0.5; }
  return 0.5 * x * x;
}

fn average_unit_clamp(ends: vec2<f32>) -> f32 {
  if (max(ends.x, ends.y) <= 0.) { return 0.; }
  if (min(ends.x, ends.y) >= 1.) { return 1.; }
  let delta = ends.y - ends.x;
  if (abs(delta) < 1e-6) { return clamp(ends.x, 0., 1.); }
  return (integrated_unit_clamp(ends.y) - integrated_unit_clamp(ends.x)) / delta;
}

fn reciprocal_for_edge(slope: f32, edge: u32, shape: u32) -> f32 {
  if (slope == 0.) { return 0.; }
  let code = (shape >> (4u + 2u * edge)) & 3u;
  let correction = select(0., select(1., -1., code == 1u), code != 0u);
  return (floor(32. / abs(slope)) + correction) / 32.;
}

fn unit_byte(width: f32) -> i32 {
  return min(i32(clamp(width, 0., 1.) * 256.), 255);
}

fn weight_byte(coverage: i32, height: i32) -> i32 {
  return select((coverage * height) >> 8u, coverage, height == 255);
}

fn wide_side_byte(low: f32, high: f32, first: f32, last: f32, height: i32,
    is_left: bool, a: vec2<f32>, b: vec2<f32>) -> i32 {
  let delta = select(a - b, b - a, a.y < b.y);
  let dx = u32(abs(floor(delta.x * 64.)));
  let dy = u32(delta.y * 64.);
  if (dx == 0u || dy == 0u || dy >= dx || dy > 65535u) { return -1; }

  // A slope spanning three or more columns needs full 16.16 precision
  // for the interior ramp. Only its outermost small triangle uses the
  // short-edge reciprocal buckets.
  var inverse = (dy << 16u) / dx;
  if (dx >= 8u && dx < 1024u) {
    inverse = (dy * ((1u << 22u) / dx)) >> 6u;
  }
  let span = i32(last - first);
  let column = i32(-first);
  let first_width = u32((first + 1. - low) * 65536.);
  let last_width = u32((high - last + 1.) * 65536.);
  let opposite_outer = select(column == span - 1, column == 0, is_left);
  if (opposite_outer) {
    let width = select(last_width, first_width, is_left) >> 11u;
    return min(height, i32((width * width * (inverse >> 11u)) >> 8u));
  }

  let width = select(first_width, last_width, is_left);
  let endpoint = (width * inverse) >> 16u;
  let distance = select(column, span - 1 - column, is_left);
  var outside = 0;
  if (distance == 0) {
    outside = i32((width * endpoint) >> 25u);
  } else {
    outside = i32((endpoint + (inverse >> 1u) + u32(distance - 1) * inverse) >> 8u);
  }
  return max(0, height - outside);
}

fn strip_side_byte(crossings: vec2<f32>, slope: f32, edge: u32, shape: u32, height: i32,
    is_left: bool, separated: bool, corners: array<vec2<f32>, 4>) -> i32 {
  let low = min(crossings.x, crossings.y);
  let high = max(crossings.x, crossings.y);
  if (low >= 1.) { return select(height, 0, is_left); }
  if (high <= 0.) { return select(0, height, is_left); }
  let first = floor(low);
  let last = ceil(high);
  if (last == first + 1.) {
    let mean = (low + high) * 0.5 - first;
    let inner = select(mean, 1. - mean, is_left);
    if (separated) {
      return weight_byte(unit_byte(inner), height);
    }
    // Both edges touch this cell. Remove each outside portion from
    // the strip's byte coverage rather than rounding their difference.
    return height - ((unit_byte(1. - inner) * height) >> 8u);
  }
  if (last == first + 2. && slope != 0.) {
    let inverse = reciprocal_for_edge(slope, edge, shape);
    let middle = first + 1.;
    let second = first < 0.;
    let width = select(middle - low, high - middle, second);
    let triangle = min(i32(width * width * inverse * 128.), height);
    return select(triangle, height - triangle, second == is_left);
  }
  if (last >= first + 3.) {
    return wide_side_byte(low, high, first, last, height, is_left,
        corners[edge], corners[(edge + 1u) % (shape & 7u)]);
  }
  return -1;
}

fn convex_pixel_coverage(center: vec2<f32>, corners: array<vec2<f32>, 4>, shape: u32,
    slopes: vec4<f32>, phase_margin: f32) -> f32 {
  let count = shape & 7u;
  // A triangle still uses the whole axis-aligned cover quad. Its last
  // row may need to repair two edges that crossed after rounding.
  let tip_y = max(corners[0].y, max(corners[1].y, corners[2].y));
  let trailing_triangle = count == 3u && center.y - 0.5 < tip_y && center.y + 0.5 >= tip_y;
  // Fast accept/reject against the original edges, allowing for the
  // fixed-slope drift plus a scanline rounding its crossing to 1/16 px.
  var inside = true;
  for (var i = 0u; i < count; i += 1u) {
    let edge = corners[(i + 1u) % count] - corners[i];
    let distance = cross2(edge, center - corners[i]);
    let reach = 0.5 * (abs(edge.x) + abs(edge.y)) + abs(edge.y) * phase_margin;
    if (distance <= -reach && !trailing_triangle) { return 0.; }
    inside = inside && distance >= reach;
  }
  if (inside && !trailing_triangle) { return 1.; }

  // Each row is split at a vertex Y so its two edges remain linear
  // throughout the strip. Snap their horizontal intersections at both
  // strip bounds, not the polygon vertices: a sloped scanline may use
  // a different subpixel phase from the edge's original endpoint.
  let origin = center - vec2(0.5);
  var area = 0.;
  var byte_coverage = 0;
  var partial_row = false;
  var top = 0.;
  for (var slice = 0u; slice <= count && top < 1.; slice += 1u) {
    var bottom = 1.;
    for (var i = 0u; i < count; i += 1u) {
      let y = corners[i].y - origin.y;
      if (y > top && y < bottom) { bottom = y; }
    }
    let middle = (top + bottom) * 0.5;
    var left = vec2(1e10);
    var right = vec2(-1e10);
    var left_edge = 0u;
    var right_edge = 0u;
    for (var i = 0u; i < count; i += 1u) {
      let start = corners[i] - origin;
      let end = corners[(i + 1u) % count] - origin;
      if (middle > min(start.y, end.y) && middle < max(start.y, end.y)) {
        let anchor = select(end, start, start.y < end.y);
        let x = anchor.x + (vec2(top, bottom) - anchor.y) * slopes[i];
        let snapped = floor(x * 16. + 0.5) / 16.;
        if (snapped.x + snapped.y < left.x + left.y) {
          left = snapped;
          left_edge = i;
        }
        if (snapped.x + snapped.y > right.x + right.y) {
          right = snapped;
          right_edge = i;
        }
      }
    }
    if (trailing_triangle && left.x <= right.x && left.y > right.y) {
      // Close the two rounded edges at one point inside their shared
      // horizontal interval instead of subtracting crossing trapezoids.
      let shared_from = max(min(left.x, left.y), min(right.x, right.y));
      let shared_to = min(max(left.x, left.y), max(right.x, right.y));
      let tip = (shared_from + shared_to) * 0.5;
      left.y = tip;
      right.y = tip;
    }
    if (left.x + left.y < right.x + right.y) {
      let height = bottom - top;
      let full = i32(floor(height * 255. + 0.5));
      partial_row = partial_row || height < 1.;
      let l0 = min(left.x, left.y);
      let r1 = max(right.x, right.y);
      if (floor(l0) == 0. && ceil(r1) == 1.) {
        byte_coverage += weight_byte(unit_byte((right.x + right.y - left.x - left.y) * 0.5), full);
      } else {
        let separated = ceil(max(left.x, left.y)) <= floor(min(right.x, right.y));
        let l = strip_side_byte(left, slopes[left_edge], left_edge, shape, full, true, separated, corners);
        let r = strip_side_byte(right, slopes[right_edge], right_edge, shape, full, false, separated, corners);
        if (l >= 0 && r >= 0) {
          byte_coverage += max(0, l + r - full);
        } else {
          area += height * (average_unit_clamp(right) - average_unit_clamp(left));
        }
      }
    }
    top = bottom;
  }
  let bytes = min(byte_coverage + i32(round(clamp(area, 0., 1.) * 255.)), 255);
  if (partial_row && (shape & 8u) != 0u) {
    // Wide paths resolve partial rows as runs, whereas short masks
    // preserve faint cells at the same location.
    if (bytes < 8) { return 0.; }
    if (bytes > 247) { return 1.; }
  }
  return f32(bytes) / 255.;
}

fn draw_color(i: Out) -> vec4<f32> {
  let corners = array<vec2<f32>, 4>(i.first.xy, i.first.zw, i.last.xy, i.last.zw);
  let area = convex_pixel_coverage(i.position.xy, corners, i.shape, i.slopes, i.phase_margin);
  var color = i.color;
  if ((i.shape & 7u) == 3u && i.last.w == 1.) {
    let t = clamp(dot(i.position.xy - i.first.xy, i.ramp_basis) + i.slopes.w, 0., 1.);
    color.a = mix(color.a, i.last.z, t);
    color = dither_gradient_rgb(color, i.position.xy);
  }
  return vec4(color.rgb, color.a * (round(area * 255.) / 255.));
}

@fragment fn fs_main(i: Out) -> @location(0) vec4<f32> { return draw_color(i); }
