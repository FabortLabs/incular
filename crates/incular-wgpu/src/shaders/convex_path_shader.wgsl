// Opaque triangles and quadrilaterals rendered into their conservative
// device-space bounding box. The retained unit quad reuses the path
// instance stream; unused gradient words carry the polygon's vertices.
struct Out {
  @builtin(position) position: vec4<f32>,
  @location(0) @interpolate(flat) color: vec4<f32>,
  @location(1) @interpolate(flat) first: vec4<f32>,
  @location(2) @interpolate(flat) last: vec4<f32>,
  @location(3) @interpolate(flat) count: u32,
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

// A long diagonal may cross exactly two neighboring pixels on a full
// scanline. Round the small covered and uncovered triangles separately.
// A negative sentinel keeps all other cases on ordinary strip integration.
fn two_pixel_edge_alpha(crossings: vec2<f32>, slope: f32, is_left: bool) -> f32 {
  let low = min(crossings.x, crossings.y);
  let high = max(crossings.x, crossings.y);
  let first = floor(low);
  if ((first != 0. && first != -1.) || ceil(high) != first + 2. || slope == 0.) {
    return -1.;
  }
  let middle = first + 1.;
  let second = first < 0.;
  let width = select(middle - low, high - middle, second);
  // The slope arrived in 16.16 precision; quantize its reciprocal to
  // 1/32 before resolving the small area. Crossings are already on 1/16.
  let reciprocal = floor(32. / abs(slope)) / 32.;
  let triangle = floor(width * width * reciprocal * 128.);
  return select(triangle, 255. - triangle, second == is_left) / 255.;
}

fn convex_pixel_coverage(center: vec2<f32>, corners: array<vec2<f32>, 4>, count: u32,
    slopes: vec4<f32>, phase_margin: f32) -> f32 {
  // Fast accept/reject against the original edges, allowing for the
  // fixed-slope drift plus a scanline rounding its crossing to 1/16 px.
  var inside = true;
  for (var i = 0u; i < count; i += 1u) {
    let edge = corners[(i + 1u) % count] - corners[i];
    let distance = cross2(edge, center - corners[i]);
    let reach = 0.5 * (abs(edge.x) + abs(edge.y)) + abs(edge.y) * phase_margin;
    if (distance <= -reach) { return 0.; }
    inside = inside && distance >= reach;
  }
  if (inside) { return 1.; }

  // Each row is split at a vertex Y so its two edges remain linear
  // throughout the strip. Snap their horizontal intersections at both
  // strip bounds, not the polygon vertices: a sloped scanline may use
  // a different subpixel phase from the edge's original endpoint.
  let origin = center - vec2(0.5);
  var area = 0.;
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
    var left_slope = 0.;
    var right_slope = 0.;
    for (var i = 0u; i < count; i += 1u) {
      let start = corners[i] - origin;
      let end = corners[(i + 1u) % count] - origin;
      if (middle > min(start.y, end.y) && middle < max(start.y, end.y)) {
        let anchor = select(end, start, start.y < end.y);
        let x = anchor.x + (vec2(top, bottom) - anchor.y) * slopes[i];
        let snapped = floor(x * 16. + 0.5) / 16.;
        if (snapped.x + snapped.y < left.x + left.y) {
          left = snapped;
          left_slope = slopes[i];
        }
        if (snapped.x + snapped.y > right.x + right.y) {
          right = snapped;
          right_slope = slopes[i];
        }
      }
    }
    if (left.x + left.y < right.x + right.y) {
      if (top == 0. && bottom == 1.
          && ceil(max(left.x, left.y)) <= floor(min(right.x, right.y))) {
        let l = two_pixel_edge_alpha(left, left_slope, true);
        if (l >= 0.) { return l; }
        let r = two_pixel_edge_alpha(right, right_slope, false);
        if (r >= 0.) { return r; }
      }
      area += (bottom - top) * (average_unit_clamp(right) - average_unit_clamp(left));
    }
    top = bottom;
  }
  return clamp(area, 0., 1.);
}

fn draw_color(i: Out) -> vec4<f32> {
  let corners = array<vec2<f32>, 4>(i.first.xy, i.first.zw, i.last.xy, i.last.zw);
  let area = convex_pixel_coverage(i.position.xy, corners, i.count, i.slopes, i.phase_margin);
  var color = i.color;
  if (i.count == 3u && i.last.w == 1.) {
    let t = clamp(dot(i.position.xy - i.first.xy, i.ramp_basis) + i.slopes.w, 0., 1.);
    color.a = mix(color.a, i.last.z, t);
    color = dither_gradient_rgb(color, i.position.xy);
  }
  return vec4(color.rgb, color.a * (round(area * 255.) / 255.));
}

@fragment fn fs_main(i: Out) -> @location(0) vec4<f32> { return draw_color(i); }
