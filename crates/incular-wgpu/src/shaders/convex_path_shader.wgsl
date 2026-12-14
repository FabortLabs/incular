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
  @location(3) extent: vec2<u32>, @location(14) edge_data: vec3<f32>,
  @location(4) channels: vec4<u32>,
  @location(5) first: vec4<f32>,
  @location(6) options: vec4<f32>,
  @location(7) last: vec4<f32>,
) -> Out {
  let surface = vec4<f32>(vec2<f32>(extent + vec2(1u)), edge_data.xy);
  var color = path_color(channels);
  if ((u32(options.z) & (1u << 21u)) != 0u) { color.a = edge_data.z; }
  var physical = unit * affine.xw + translation.xy;
  if (affine.y != 0. || affine.z != 0.) {
    physical = unit.x * affine.xy + unit.y * affine.zw + translation.xy;
  }
  let ndc = physical / surface.xy * vec2(2., -2.) + vec2(-1., 1.);
  return Out(vec4(ndc, 0., 1.), color, first, last, u32(options.z),
      vec4(translation.zw, surface.zw), options.w, options.xy);
}

fn draw_color(i: Out) -> vec4<f32> {
  if (i.shape & 0x800000u) != 0u {
    let coverage = hard_convex_quad_coverage(i.position.xy, i.first, i.last, i.slopes);
    return vec4(i.color.rgb, i.color.a * coverage);
  }
  let corners = ConvexScanVertices(i.first.xy, i.first.zw, i.last.xy, i.last.zw, vec2(0.), vec2(0.), vec2(0.), vec2(0.));
  let slopes = ConvexScanSlopes(i.slopes.x, i.slopes.y, i.slopes.z, i.slopes.w, 0., 0., 0., 0.);
  var color = i.color;
  var breaks = vec2<u32>(0u);
  var neighbor_terminal = 0.;
  if (i.shape & (1u << 21u)) != 0u {
    breaks = vec2<u32>(i.ramp_basis);
    neighbor_terminal = color.a;
    color.a = 1.;
  }
  let area = convex_pixel_coverage_with_breaks(i.position.xy, corners, i.shape, slopes,
      i.phase_margin, breaks, neighbor_terminal, true);
  if ((i.shape & 7u) == 3u && i.last.w == 1.) {
    let t = clamp(dot(i.position.xy - i.first.xy, i.ramp_basis) + i.slopes.w, 0., 1.);
    color.a = mix(color.a, i.last.z, t);
    color = dither_gradient_rgb(color, i.position.xy);
  }
  return vec4(color.rgb, color.a * (round(area * 255.) / 255.));
}

@fragment fn fs_main(i: Out) -> @location(0) vec4<f32> { return draw_color(i); }
