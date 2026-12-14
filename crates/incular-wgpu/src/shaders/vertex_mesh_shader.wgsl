struct Out {
  @builtin(position) position: vec4<f32>,
  @location(0) @interpolate(linear) color: vec4<f32>,
  @location(1) @interpolate(flat) edge_ab: vec4<i32>,
  @location(2) @interpolate(flat) edge_bc: vec4<i32>,
  @location(3) @interpolate(flat) edge_ca: vec4<i32>,
  @location(4) @interpolate(flat) scan: u32,
  @location(5) @interpolate(linear) texture: vec2<f32>,
  @location(6) @interpolate(flat) gradient: vec4<f32>,
  @location(7) @interpolate(flat) shading: vec4<f32>,
  @location(8) @interpolate(flat) has_colors: u32,
  @location(9) @interpolate(flat) stop_pairs: vec4<f32>,
  @location(10) @interpolate(flat) inline_stops: u32,
  @location(11) @interpolate(flat) gradient_params: vec4<f32>,
};

@group(0) @binding(0) var gradient_lut: texture_2d<f32>;
@group(0) @binding(1) var gradient_sampler: sampler;

fn place(local: vec2<f32>, affine: vec4<f32>, translation: vec2<f32>) -> vec2<f32> {
  return affine.xy * local.x + affine.zw * local.y + translation;
}

// Hard triangle spans use 26.6 px endpoints and a 16.16 per-row crossing.
// Store first row, exclusive final row, initial crossing and its row step.
fn scan_edge(a: vec2<f32>, b: vec2<f32>) -> vec4<i32> {
  let qa = vec2<i32>(a * 64.);
  let qb = vec2<i32>(b * 64.);
  let origin = select(qb, qa, qa.y <= qb.y);
  let endpoint = select(qa, qb, qa.y <= qb.y);
  let first = (origin.y + 32) >> 6u;
  let end = (endpoint.y + 32) >> 6u;
  if (first == end) { return vec4<i32>(0); }
  let step = i32(f32(endpoint.x - origin.x) * 65536. / f32(endpoint.y - origin.y));
  let phase = (first << 6u) + 32 - origin.y;
  let x = (origin.x + i32(floor(f32(step) * f32(phase) / 65536.))) << 10u;
  return vec4<i32>(first, end, x, step);
}

@vertex fn vs_main(
  @location(0) corner: vec2<f32>,
  @location(1) affine: vec4<f32>,
  @location(2) translation: vec4<f32>,
  @location(3) extent: vec2<u32>, @location(14) edge_data: vec3<f32>,
  @location(4) channels: vec4<u32>,
  @location(5) gradient: vec4<f32>,
  @location(6) options: vec4<f32>,
  @location(7) gradient_ext: vec4<f32>,
  @location(8) local_a: vec2<f32>,
  @location(9) local_b: vec2<f32>,
  @location(10) local_c: vec2<f32>,
  @location(11) packed_color: vec3<u32>,
  @location(12) texture_ab: vec4<f32>,
  @location(13) texture_c: vec2<f32>,
) -> Out {
  let surface = vec4<f32>(vec2<f32>(extent + vec2(1u)), edge_data.xy);
  var color = path_color(channels);
  if (options.x > 0.) { color.a = edge_data.z; }
  let a = place(local_a, affine, translation.xy);
  let b = place(local_b, affine, translation.xy);
  let c = place(local_c, affine, translation.xy);
  let low = min(a, min(b, c));
  let high = max(a, max(b, c));
  let span = high - low;
  let ab = b - a;
  let ac = c - a;
  let twice_area = abs(ab.x * ac.y - ab.y * ac.x);
  // Normal triangles scan only their bounded quad. Keep ratios and signed
  // fixed-point products bounded for huge projections and very thin meshes.
  let finite_range = all(max(abs(low), abs(high)) <= vec2<f32>(8192.));
  let economical = span.x * span.y <= max(16384., 8. * twice_area);
  var out: Out;
  out.scan = u32(finite_range && economical);
  var physical: vec2<f32>;
  if (out.scan != 0u) {
    physical = mix(floor(low), ceil(high), corner);
    out.edge_ab = scan_edge(a, b);
    out.edge_bc = scan_edge(b, c);
    out.edge_ca = scan_edge(c, a);
  } else {
    // The fourth corner repeats the first: the second triangle degenerates.
    physical = select(a, select(b, c, corner.y > 0.), corner.x > 0.);
    out.edge_ab = vec4<i32>(0);
    out.edge_bc = vec4<i32>(0);
    out.edge_ca = vec4<i32>(0);
  }
  out.position = vec4<f32>(
    physical.x / surface.x * 2. - 1., 1. - physical.y / surface.y * 2., 0., 1.,
  );
  out.color = vec4<f32>(color.rgb * color.a, color.a);
  out.texture = texture_ab.xy;
  out.gradient = gradient;
  out.shading = vec4<f32>(options.x, options.w, gradient_ext.x, color.a);
  out.has_colors = u32(surface.z > 0.);
  out.stop_pairs = vec4<f32>(translation.zw, vec2<f32>(channels.xz + channels.yw * 256u));
  out.gradient_params = gradient_ext;
  out.inline_stops = u32(surface.w > 0.);
  let det = ab.x * ac.y - ab.y * ac.x;
  if ((surface.z > 0. || options.x > 0.) && abs(det) > 1e-16) {
    let delta = physical - a;
    let wb = (delta.x * ac.y - delta.y * ac.x) / det;
    let wc = (ab.x * delta.y - ab.y * delta.x) / det;
    let ca = unpack4x8unorm(packed_color.x);
    let cb = unpack4x8unorm(packed_color.y);
    let cc = unpack4x8unorm(packed_color.z);
    let mixed = vec4<f32>(ca.rgb * ca.a, ca.a) * (1. - wb - wc)
              + vec4<f32>(cb.rgb * cb.a, cb.a) * wb
              + vec4<f32>(cc.rgb * cc.a, cc.a) * wc;
    out.color = mixed * select(color.a, 1., options.x > 0.);
    out.texture = texture_ab.xy * (1. - wb - wc) + texture_ab.zw * wb + texture_c * wc;
  }
  return out;
}

fn crossed(edge: vec4<i32>, row: i32, column: i32) -> bool {
  if (row < edge.x || row >= edge.y) { return false; }
  let x = edge.z + (row - edge.x) * edge.w;
  return column >= ((x + 32768) >> 16u);
}

fn unpack_pair(value: f32) -> vec2<f32> {
  let packed = u32(value);
  return vec2<f32>(f32(packed & 255u), f32(packed >> 8u)) / 255.;
}

fn draw_color(input: Out) -> vec4<f32> {
  if (input.scan != 0u) {
    let pixel = vec2<i32>(floor(input.position.xy));
    let ab = crossed(input.edge_ab, pixel.y, pixel.x);
    let bc = crossed(input.edge_bc, pixel.y, pixel.x);
    let ca = crossed(input.edge_ca, pixel.y, pixel.x);
    if ((ab != bc) == ca) { discard; }
  }
  let vertex = clamp(input.color, vec4<f32>(0.), vec4<f32>(1.));
  if (input.shading.x == 0.) {
    if (input.has_colors != 0u) {
      // Round the premultiplied interpolant before fixed-function blending.
      // Some UNorm target implementations lose precision near half a byte.
      return floor(vertex * 255. + 0.5) / 255.;
    }
    return vertex;
  }
  let sample = gradient_parameter(
    input.texture, input.shading.x, input.gradient, input.gradient_params, true,
  );
  let t = sample.x;
  var rgba = vec4<f32>(0.);
  if (sample.y > 0.) {
    if (input.inline_stops != 0u) {
      let a = vec4<f32>(unpack_pair(input.stop_pairs.x), unpack_pair(input.stop_pairs.y));
      let b = vec4<f32>(unpack_pair(input.stop_pairs.z), unpack_pair(input.stop_pairs.w));
      rgba = mix(a, b, clamp(t, 0., 1.));
    } else {
      rgba = lookup(t);
    }
  }
  let src = vec4<f32>(rgba.rgb * rgba.a, rgba.a);
  var result = src;
  if (input.has_colors != 0u) {
    result = blend(u32(input.shading.y), src, vertex);
  }
  result *= input.shading.w;
  // Flutter enables ordered RGB dither when a shader is present, even
  // when the requested mode chooses the vertex color as the result.
  let dithered = dither_gradient_rgb(vec4<f32>(straight_rgb(result), result.a), input.position.xy);
  let premultiplied = vec4<f32>(dithered.rgb * dithered.a, dithered.a);
  return floor(premultiplied * 255. + 0.5) / 255.;
}

@fragment fn fs_main(input: Out) -> @location(0) vec4<f32> {
  return draw_color(input);
}
