struct Params {
  source_origin: vec2<f32>,
  source_size: vec2<f32>,
  output_size: vec2<f32>,
  direction: vec2<f32>,
  // Bilinear tap pairs after the centre tap.
  radius: u32,
  mode: u32,
  sampling_mode: u32,
  _padding: u32,
  // [0].x: centre weight. [p], p >= 1: x = first tap k of the pair, y = the
  // pair's linear-filtered offset (k*w_k + (k+1)*w_k1) / (w_k + w_k1),
  // z = w_k, w = w_k1 (zero for a lone last tap).
  weights: array<vec4<f32>, 52>,
};
struct Out { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32> };
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;
@group(0) @binding(2) var<uniform> params: Params;
@vertex fn vs_main(@location(0) quad: vec2<f32>) -> Out {
  var out: Out;
  // Texture rows start at the top; clip-space Y increases upwards.
  out.position = vec4<f32>(quad.x * 2. - 1., 1. - quad.y * 2., 0., 1.);
  out.uv = quad;
  return out;
}
fn inside(px: vec2<f32>) -> bool {
  return (params.sampling_mode & 255u) != 0u ||
    (px.x >= 0. && px.y >= 0. && px.x < params.source_size.x && px.y < params.source_size.y);
}
// The source at `px` (texel units, texel k at [k, k + 1)), bilinear between
// texel centres. The caller handles transparent edges for decal; the
// other tile modes use the bound sampler.
fn fetch(px: vec2<f32>) -> vec4<f32> {
  return textureSampleLevel(source, source_sampler, (px + vec2<f32>(0.5)) / params.source_size, 0.);
}
fn decal_texel(px: vec2<i32>) -> vec4<f32> {
  if (any(px < vec2<i32>(0)) || any(px >= vec2<i32>(params.source_size))) {
    return vec4<f32>(0.);
  }
  return textureLoad(source, px, 0);
}
fn fetch_diagonal(px: vec2<f32>) -> vec4<f32> {
  if ((params.sampling_mode & 255u) != 0u) { return fetch(px); }
  let lower = vec2<i32>(floor(px));
  let f = fract(px);
  let top = mix(decal_texel(lower), decal_texel(lower + vec2<i32>(1, 0)), f.x);
  let bottom = mix(decal_texel(lower + vec2<i32>(0, 1)), decal_texel(lower + vec2<i32>(1, 1)), f.x);
  return mix(top, bottom, f.y);
}
// Taps k and k + 1 on one side (`side` = +1 or -1) of `base`. One linear
// fetch between them when both lie in the source; otherwise only the one
// inside, at its own centre, so a decal edge preserves its transparent tap.
fn pair(base: vec2<f32>, tap: vec4<f32>, side: f32) -> vec4<f32> {
  let first = base + params.direction * (side * tap.x);
  let second = base + params.direction * (side * (tap.x + 1.));
  // One weighted-position fetch is equivalent to two taps only on a
  // texture axis. A diagonal crosses the bilinear interpolation grid.
  if (params.direction.x != 0. && params.direction.y != 0.) {
    return fetch_diagonal(first) * tap.z + fetch_diagonal(second) * tap.w;
  }
  let first_in = inside(first);
  let second_in = tap.w == 0. || inside(second);
  if (first_in && second_in) {
    return fetch(base + params.direction * (side * tap.y)) * (tap.z + tap.w);
  }
  if (first_in) {
    return fetch(first) * tap.z;
  }
  if (inside(second)) {
    return fetch(second) * tap.w;
  }
  return vec4<f32>(0.);
}
// Flutter bounded blur converts the final accumulated premultiplied colour
// to opaque straight colour. Completely transparent input stays transparent.
fn finish(color: vec4<f32>) -> vec4<f32> {
  if (params.mode == 1u && color.a > 0.) {
    return color / color.a;
  }
  return color;
}
// High half of an unsigned product, using 16-bit limbs. This avoids
// platform-dependent float rounding at exact byte boundaries.
fn upper_product(value: vec4<u32>, factor: u32) -> vec4<u32> {
  let lo = value & vec4<u32>(65535u);
  let hi = value >> vec4<u32>(16u);
  let factor_lo = factor & 65535u;
  let factor_hi = factor >> 16u;
  let middle = hi * factor_lo + ((lo * factor_lo) >> vec4<u32>(16u));
  let carry = lo * factor_hi + (middle & vec4<u32>(65535u));
  return hi * factor_hi + (middle >> vec4<u32>(16u)) + (carry >> vec4<u32>(16u));
}
fn exact_coverage(position: vec2<f32>) -> vec4<f32> {
  let base = vec2<i32>(position) - vec2<i32>(round(params.source_origin));
  let step = vec2<i32>(params.direction);
  let dims = vec2<i32>(params.source_size);
  let radius = i32(params.radius);
  // Seed the sum with half the divisor. The impulse combines all three
  // integer boxes before rounding this axis to bytes.
  var sum = vec4<u32>(u32(params.weights[0].x));
  let along_x = step.x != 0;
  let cross = select(base.x, base.y, along_x);
  let cross_limit = select(dims.x, dims.y, along_x);
  if (cross < 0 || cross >= cross_limit) {
    return vec4<f32>(0.);
  }
  let centre = select(base.y, base.x, along_x);
  let limit = select(dims.y, dims.x, along_x);
  let start = max(-radius, -centre);
  let stop = min(radius + 1, limit - centre);
  for (var i = start; i < stop; i++) {
    let at = u32(i + radius);
    let weight = u32(params.weights[1u + at / 4u][at % 4u]);
    let bytes = vec4<u32>(round(textureLoad(source, base + step * i, 0) * 255.));
    sum += bytes * weight;
  }
  return vec4<f32>(upper_product(sum, params._padding)) * (1. / 255.);
}
fn shade(input: Out) -> vec4<f32> {
  if (params.mode == 12u) {
    return exact_coverage(input.position.xy);
  }
  // Interpolated UV addresses output pixel centres (j + 0.5). Floor to the
  // pixel index: subtracting 0.5 instead can land a hair below zero and
  // drop the first source row and column as out of range.
  let base = floor(input.uv * params.output_size) - params.source_origin;
  if (params.mode == 13u) {
    // Box prefilter for a sparse directional kernel. Keeping the output
    // on the original grid avoids averaging the perpendicular direction.
    let centre = (f32(params.radius) - 1.) * 0.5;
    var sum = vec4<f32>(0.);
    for (var i = 0u; i < params.radius; i += 1u) {
      sum += fetch_diagonal(base + params.direction * (f32(i) - centre));
    }
    return sum / f32(params.radius);
  }
  // The farthest tap on either side. The source is a rectangle, so when both
  // ends lie inside it every tap between them does too: interior pixels,
  // nearly all of them, take the same fetches without the per-tap edge tests.
  let reach = params.direction * (params.weights[params.radius].x + 1.);
  if (params.radius > 0u && (params.direction.x == 0. || params.direction.y == 0.) && inside(base - reach) && inside(base + reach)) {
    // One reciprocal serves the whole kernel: each tap is the centre's
    // coordinate moved along the pass direction, a multiply-add per fetch
    // instead of a division.
    let texel = 1. / params.source_size;
    let centre = (base + vec2<f32>(0.5)) * texel;
    let axis = params.direction * texel;
    var sum = textureSampleLevel(source, source_sampler, centre, 0.) * params.weights[0].x;
    for (var p: u32 = 1u; p <= params.radius; p = p + 1u) {
      let tap = params.weights[p];
      let offset = axis * tap.y;
      sum += (textureSampleLevel(source, source_sampler, centre + offset, 0.)
        + textureSampleLevel(source, source_sampler, centre - offset, 0.)) * (tap.z + tap.w);
    }
    return finish(sum);
  }
  var result = vec4<f32>(0.);
  if (inside(base)) {
    result = fetch(base) * params.weights[0].x;
  }
  for (var p: u32 = 1u; p <= params.radius; p = p + 1u) {
    let tap = params.weights[p];
    result += pair(base, tap, 1.) + pair(base, tap, -1.);
  }
  return finish(result);
}
// Bit 8 of `sampling_mode` marks a pass from a colour source into a
// single-channel coverage target: it keeps only alpha, in red. Later passes
// read and write that red channel like any other, channel by channel.
@fragment fn fs_main(input: Out) -> @location(0) vec4<f32> {
  let color = shade(input);
  if ((params.sampling_mode & 256u) != 0u) {
    return vec4<f32>(color.a);
  }
  return color;
}
