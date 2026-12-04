// Opaque triangles and quadrilaterals rendered into their conservative
// device-space bounding box. The retained unit quad reuses the path
// instance stream; unused gradient words carry the polygon's vertices.
struct Out {
  @builtin(position) position: vec4<f32>,
  @location(0) @interpolate(flat) color: vec4<f32>,
  @location(1) @interpolate(flat) first: vec4<f32>,
  @location(2) @interpolate(flat) last: vec4<f32>,
  @location(3) @interpolate(flat) count: u32,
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
  return Out(vec4(ndc, 0., 1.), color, first, last, u32(options.z));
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

fn convex_pixel_coverage(center: vec2<f32>, corners: array<vec2<f32>, 4>, count: u32) -> f32 {
  // Fast accept/reject against the original edges, allowing for the
  // largest horizontal displacement when a scanline rounds to 1/16 px.
  var inside = true;
  for (var i = 0u; i < count; i += 1u) {
    let edge = corners[(i + 1u) % count] - corners[i];
    let distance = cross2(edge, center - corners[i]);
    let reach = 0.5 * (abs(edge.x) + abs(edge.y)) + abs(edge.y) / 32.;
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
    for (var i = 0u; i < count; i += 1u) {
      let start = corners[i] - origin;
      let end = corners[(i + 1u) % count] - origin;
      if (middle > min(start.y, end.y) && middle < max(start.y, end.y)) {
        let factor = (vec2(top, bottom) - start.y) / (end.y - start.y);
        let x = start.x + factor * (end.x - start.x);
        let snapped = floor(x * 16. + 0.5) / 16.;
        if (snapped.x + snapped.y < left.x + left.y) { left = snapped; }
        if (snapped.x + snapped.y > right.x + right.y) { right = snapped; }
      }
    }
    if (left.x + left.y < right.x + right.y) {
      area += (bottom - top) * (average_unit_clamp(right) - average_unit_clamp(left));
    }
    top = bottom;
  }
  return clamp(area, 0., 1.);
}

fn draw_color(i: Out) -> vec4<f32> {
  let corners = array<vec2<f32>, 4>(i.first.xy, i.first.zw, i.last.xy, i.last.zw);
  let area = convex_pixel_coverage(i.position.xy, corners, i.count);
  return vec4(i.color.rgb, round(area * 255.) / 255.);
}

@fragment fn fs_main(i: Out) -> @location(0) vec4<f32> { return draw_color(i); }
