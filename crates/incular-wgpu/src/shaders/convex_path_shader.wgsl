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
  let physical = unit * affine.xw + translation.xy;
  let ndc = physical / surface.xy * vec2(2., -2.) + vec2(-1., 1.);
  return Out(vec4(ndc, 0., 1.), color, first, last, u32(options.z));
}

fn cross2(a: vec2<f32>, b: vec2<f32>) -> f32 {
  return a.x * b.y - a.y * b.x;
}

fn convex_pixel_coverage(center: vec2<f32>, corners: array<vec2<f32>, 4>, count: u32) -> f32 {
  // Work relative to the pixel center to avoid subtracting large absolute
  // products. A square clipped by four half-planes has at most eight vertices.
  var polygon: array<vec2<f32>, 8>;
  polygon[0] = vec2(-0.5, -0.5);
  polygon[1] = vec2(0.5, -0.5);
  polygon[2] = vec2(0.5, 0.5);
  polygon[3] = vec2(-0.5, 0.5);
  var len = 4u;
  var boundary = false;
  for (var edge = 0u; edge < count; edge += 1u) {
    let anchor = corners[edge] - center;
    let delta = corners[(edge + 1u) % count] - corners[edge];
    let distance = cross2(delta, -anchor);
    let reach = (abs(delta.x) + abs(delta.y)) * 0.5;
    if (distance <= -reach) { return 0.; }
    if (distance >= reach) { continue; }
    boundary = true;

    var next: array<vec2<f32>, 8>;
    var next_len = 0u;
    var previous = polygon[len - 1u];
    var previous_distance = cross2(delta, previous - anchor);
    for (var vertex = 0u; vertex < len; vertex += 1u) {
      let point = polygon[vertex];
      let current_distance = cross2(delta, point - anchor);
      if ((previous_distance < 0. && current_distance > 0.) ||
          (previous_distance > 0. && current_distance < 0.)) {
        next[next_len] = mix(previous, point, previous_distance / (previous_distance - current_distance));
        next_len += 1u;
      }
      if (current_distance >= 0.) {
        next[next_len] = point;
        next_len += 1u;
      }
      previous = point;
      previous_distance = current_distance;
    }
    if (next_len < 3u) { return 0.; }
    polygon = next;
    len = next_len;
  }
  if (!boundary) { return 1.; }
  var area = 0.;
  for (var vertex = 0u; vertex < len; vertex += 1u) {
    area += cross2(polygon[vertex], polygon[(vertex + 1u) % len]);
  }
  return clamp(area * 0.5, 0., 1.);
}

fn draw_color(i: Out) -> vec4<f32> {
  let corners = array<vec2<f32>, 4>(i.first.xy, i.first.zw, i.last.xy, i.last.zw);
  let area = convex_pixel_coverage(i.position.xy, corners, i.count);
  return vec4(i.color.rgb, round(area * 255.) / 255.);
}

@fragment fn fs_main(i: Out) -> @location(0) vec4<f32> { return draw_color(i); }
