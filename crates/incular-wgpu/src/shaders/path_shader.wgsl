
// Per-instance values are passed flat; only `local` and `coverage` vary
// across the mesh.
struct Out { @builtin(position) position: vec4<f32>, @location(0) local: vec3<f32>, @location(1) @interpolate(flat) color: vec4<f32>, @location(2) @interpolate(flat) gradient: vec4<f32>, @location(3) @interpolate(flat) options: vec4<f32>, @location(4) @interpolate(flat) gradient_ext: vec4<f32>, @location(5) @interpolate(linear) coverage: f32, @location(6) @interpolate(flat) device_mapping: vec3<f32>, @location(7) @interpolate(flat) inverse_linear: vec4<f32> };
@group(0) @binding(0) var gradient_lut: texture_2d<f32>;
@group(0) @binding(1) var gradient_sampler: sampler;
@vertex fn vs_main(@location(0) local: vec2<f32>, @location(1) recorded_axes: vec4<f32>, @location(2) instance_translation: vec4<f32>, @location(3) extent: vec2<u32>, @location(14) edge_data: vec3<f32>, @location(4) channels: vec4<u32>, @location(5) gradient: vec4<f32>, @location(6) options: vec4<f32>, @location(7) gradient_ext: vec4<f32>, @location(8) extrude: vec2<f32>, @location(9) coverage: f32, @location(10) slot: u32) -> Out {
  let surface = vec4<f32>(vec2<f32>(extent + vec2(1u)), edge_data.xy);
  let color = path_color(channels);
  var out: Out;
  // Projected strokes (options.y < 0) never sit in a moving slot.
  let motion = slot_motion(slot);
  let affine = slot_axes(motion, recorded_axes);
  let translation = vec4<f32>(slot_origin(motion, instance_translation.xy), instance_translation.zw);
  // Coverage antialiasing: outline vertices move half a physical pixel
  // along their miter (out for the fringe edge, in for the interior), so
  // the fringe is one device pixel wide at any scale or rotation.
  let reach = vec2<f32>(affine.x * extrude.x + affine.z * extrude.y, affine.y * extrude.x + affine.w * extrude.y);
  // Hairline fringes are built in device space before being cached locally.
  let scale = select(sqrt(max(abs(affine.x * affine.w - affine.y * affine.z), 1e-12)), 1., options.y != 0.);
  let numerator = vec2<f32>(
    affine.x * local.x + affine.z * local.y + translation.x,
    affine.y * local.x + affine.w * local.y + translation.y,
  );
  // Hard-edge draws share the same mesh. With no extrusion, the fringe
  // triangles collapse and only the original interior is rasterized.
  let hard_edge = options.y >= 0. && surface.z != 0.;
  var physical = select(numerator + reach * (0.5 / scale), numerator, hard_edge);
  if hard_edge && surface.z == 2. {
    let lower = floor(numerator);
    physical = lower + step(vec2<f32>(0.5), numerator - lower);
  }
  var w = 1.;
  if options.y < 0. {
    w = dot(translation.zw, local) + surface.z;
    let center = numerator / w;
    // Use the local Jacobian rather than scaling a rasterized source fringe.
    let dx = (affine.xy - center * translation.z) / w;
    let dy = (affine.zw - center * translation.w) / w;
    let tangent = gradient.xy;
    let normal = vec2<f32>(-tangent.y, tangent.x);
    let projected_tangent = dx * tangent.x + dy * tangent.y;
    let projected_normal = dx * normal.x + dy * normal.y;
    let orientation = sign(dx.x * dy.y - dx.y * dy.x);
    let cap_normal = orientation * normalize(vec2<f32>(projected_normal.y, -projected_normal.x));
    let edge_normal = orientation * normalize(vec2<f32>(-projected_tangent.y, projected_tangent.x));
    let cap_shift = 0.5 * dot(extrude, tangent);
    let edge_shift = 0.5 * dot(extrude, normal);
    let determinant = cap_normal.x * edge_normal.y - cap_normal.y * edge_normal.x;
    physical = center + vec2<f32>(
      edge_normal.y * cap_shift - cap_normal.y * edge_shift,
      cap_normal.x * edge_shift - edge_normal.x * cap_shift,
    ) / determinant;
  }
  out.coverage = coverage;
  out.position = vec4<f32>((physical.x / surface.x * 2. - 1.) * w, (1. - physical.y / surface.y * 2.) * w, 0., w);
  out.color = color;
  // Both sides of a horizontal AA fringe share the unexpanded device
  // boundary Y. Keep it alongside the gradient coordinates, independent
  // of the triangle rasterizer's subpixel snapping of the expanded mesh.
  out.local = vec3(local, numerator.y / w);
  out.gradient = gradient;
  out.options = options;
  out.gradient_ext = gradient_ext;
  out.device_mapping = vec3(translation.xy, surface.w);
  out.inverse_linear = vec4(0.);
  // The AA mesh moves its vertices inward or outward while retaining
  // their original local coordinates. Interpolating those coordinates
  // would also move a gradient as the mesh is inset.
  let determinant = affine.x * affine.w - affine.y * affine.z;
  if options.x > 0. && options.y >= 0. && abs(determinant) > 1e-12 {
    out.inverse_linear = vec4(affine.w, -affine.z, -affine.y, affine.x) / determinant;
  }
  return out;
}
fn gradient_sample(p: vec2<f32>, kind: f32, g: vec4<f32>, ext: vec4<f32>) -> vec4<f32> {
    let parameter = gradient_parameter(p, kind, g, ext, false);
    return select(vec4<f32>(0.), lookup(parameter.x), parameter.y > 0.);
}
fn stable_sample(i: Out) -> vec2<f32> {
    let physical = i.position.xy - i.device_mapping.xy;
    if (i.device_mapping.z > 0.) {
        return physical / i.device_mapping.z;
    }
    if (any(i.inverse_linear != vec4(0.))) {
        return vec2(dot(i.inverse_linear.xy, physical), dot(i.inverse_linear.zw, physical));
    }
    return i.local.xy;
}
fn filter_path_source(color: vec4<f32>) -> vec4<f32> { return color; }
fn filter_path_output(color: vec4<f32>, coverage: f32) -> vec4<f32> { return vec4(color.rgb, color.a * coverage); }
fn filter_path_coverage_is_raw() -> bool { return false; }
struct PathSample { color: vec4<f32>, coverage: f32 };
fn draw_path_sample(i: Out) -> PathSample {
  let gradient = vec2<f32>(dpdx(i.coverage), dpdy(i.coverage));
  // Solid fills, the common case, never touch the gradient texture.
  var c = i.color;
  if (i.options.x > 0.) {
    c = gradient_sample(stable_sample(i), i.options.x, i.gradient, i.gradient_ext);
    // The two-texel ramp is the smooth constant-hue endpoint format.
    // Leave exact-stop tables and other path gradients unchanged.
    if (i.options.x == 1. && all(textureDimensions(gradient_lut, 0) == vec2(2u, 1u))) {
      c = dither_gradient_rgb(c, i.position.xy);
    }
  }
  c = filter_path_source(c);
  var a = clamp(i.coverage, 0., 1.);
  let flat_affine = i.options.y == 0. && abs(abs(gradient.y) - 1.) < 0.0005;
  let flat_projected = i.options.y < 0. && i.options.w == 1. && abs(gradient.y) > 0.5;
  if (!filter_path_coverage_is_raw() && (flat_affine || flat_projected) && i.options.x == 0. && c.a == 1.
      && abs(gradient.x) < 0.0005) {
    // A horizontal path edge uses the path scan converter's quarter-pixel
    // row position, not the continuous fractional rect coverage. Snap
    // the edge position, not alpha, so top and bottom edges agree at ties.
    let direction = sign(gradient.y);
    let snapped_y = floor(i.local.z * 4. + 0.5001) * 0.25;
    a = clamp(0.5 + (i.position.y - snapped_y) * direction, 0., 1.);
  }
  // Choose the byte-mask tie consistently at an exact half-covered
  // sample. The path coverage at other locations remains continuous.
  let coverage = select(a, 128. / 255., !filter_path_coverage_is_raw() && a == .5 && i.options.x == 0. && c.a == 1.);
  return PathSample(c, coverage); }

fn draw_color(i: Out) -> vec4<f32> {
  let sample = draw_path_sample(i);
  return filter_path_output(sample.color, sample.coverage);
}

@fragment fn fs_main(input: Out) -> @location(0) vec4<f32> { return draw_color(input); }
