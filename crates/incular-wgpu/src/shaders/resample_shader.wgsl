struct Params {
  source_origin: vec2<f32>,
  source_size: vec2<f32>,
  output_size: vec2<f32>,
  direction: vec2<f32>,
  radius: u32,
  mode: u32,
  sampling_mode: u32,
  _padding: u32,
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
// One axis of a 2-texel box tap starting at texel `start`: the sample
// coordinate and how many of the two texels lie inside `size`. Both inside
// samples the boundary between them (a 50/50 bilinear mix); one inside
// samples that texel's centre, so the transparent outside never blends in.
fn box_axis(start: f32, size: f32) -> vec2<f32> {
  if (params.sampling_mode != 0u) {
    return vec2<f32>(start + 1., 2.);
  }
  let first = start >= 0. && start < size;
  let second = start + 1. >= 0. && start + 1. < size;
  if (first && second) {
    return vec2<f32>(start + 1., 2.);
  }
  if (first) {
    return vec2<f32>(start + 0.5, 1.);
  }
  if (second) {
    return vec2<f32>(start + 1.5, 1.);
  }
  return vec2<f32>(0., 0.);
}
// Mitchell-Netravali reconstruction, B=C=1/3, as used by Flutter's
// high quality matrix filters. The source contains premultiplied colors.
fn mitchell(distance: f32) -> f32 {
  let x = abs(distance);
  if (x < 1.) {
    return ((7. * x - 12.) * x * x + 16. / 3.) / 6.;
  }
  if (x < 2.) {
    return (((-7. / 3. * x + 12.) * x - 20.) * x + 32. / 3.) / 6.;
  }
  return 0.;
}
fn cubic_matrix(px: vec2<f32>) -> vec4<f32> {
  let centred = px - vec2<f32>(0.5);
  let origin = vec2<i32>(floor(centred));
  let last = vec2<i32>(params.source_size) - vec2<i32>(1);
  var sum = vec4<f32>(0.);
  for (var y = -1; y <= 2; y += 1) {
    let wy = mitchell(centred.y - f32(origin.y + y));
    for (var x = -1; x <= 2; x += 1) {
      let p = origin + vec2<i32>(x, y);
      let wx = mitchell(centred.x - f32(p.x));
      sum += textureLoad(source, clamp(p, vec2<i32>(0), last), 0) * wx * wy;
    }
  }
  let alpha = clamp(sum.a, 0., 1.);
  return vec4<f32>(clamp(sum.rgb, vec3<f32>(0.), vec3<f32>(alpha)), alpha);
}
// A decal filter samples transparent texels beyond the captured source.
// The hardware sampler clamps those taps to the edge texel instead. Near
// the edge, scale its contribution by the bilinear in-image tap weight.
fn matrix_decal_bilinear(px: vec2<f32>) -> vec4<f32> {
  let left = clamp(px + vec2<f32>(0.5), vec2<f32>(0.), vec2<f32>(1.));
  let right = clamp(params.source_size + vec2<f32>(0.5) - px, vec2<f32>(0.), vec2<f32>(1.));
  let coverage = left.x * left.y * right.x * right.y;
  if (coverage == 0.) {
    return vec4<f32>(0.);
  }
  return textureSampleLevel(source, source_sampler, px / params.source_size, 0.) * coverage;
}

@fragment fn fs_main(input: Out) -> @location(0) vec4<f32> {
  if (params.mode == 5u) {
    // A bounded blur masks the pre-filter copy of the backdrop, not the
    // output. Test texel centres in widget-local coordinates to preserve the
    // actual quad, including rotation/skew, rather than its enclosing box.
    let position = floor(input.uv * params.output_size) + vec2<f32>(0.5);
    let linear = params.weights[0];
    let offset = params.weights[1].xy;
    let rect = params.weights[2];
    let local = vec2<f32>(
      linear.x * position.x + linear.z * position.y,
      linear.y * position.x + linear.w * position.y,
    ) + offset;
    if (!(all(rect.xy < rect.zw) && all(local >= rect.xy) && all(local <= rect.zw))) {
      return vec4<f32>(0.);
    }
    let source_px = position - params.source_origin;
    if (any(source_px < vec2<f32>(0.)) || any(source_px >= params.source_size)) {
      return vec4<f32>(0.);
    }
    return textureSampleLevel(source, source_sampler, source_px / params.source_size, 0.);
  }
  if (params.mode == 3u) {
    // Box downsample by `direction` (the factor): the average of the
    // factor x factor source block under this output pixel, in 2x2
    // bilinear taps. Decal samples transparent outside the source; other
    // modes use the bound sampler.
    let factor = params.direction;
    let start = floor(input.uv * params.output_size) * factor - params.source_origin;
    let taps = max(vec2<i32>(factor * 0.5), vec2<i32>(1));
    // One reciprocal for every tap of the block.
    let texel = 1. / params.source_size;
    var sum = vec4<f32>(0.);
    for (var y: i32 = 0; y < taps.y; y = y + 1) {
      let row = box_axis(start.y + 2. * f32(y), params.source_size.y);
      if (row.y == 0.) {
        continue;
      }
      for (var x: i32 = 0; x < taps.x; x = x + 1) {
        let column = box_axis(start.x + 2. * f32(x), params.source_size.x);
        if (column.y == 0.) {
          continue;
        }
        let uv = vec2<f32>(column.x, row.x) * texel;
        sum += textureSampleLevel(source, source_sampler, uv, 0.) * (column.y * row.y);
      }
    }
    return sum / (f32(taps.x) * f32(taps.y) * 4.);
  }
  if (params.mode == 7u) {
    // Resize into the next mip level by pixel area. On odd dimensions the
    // last source row/column still contributes; no texels are discarded.
    let span = params.source_size / params.output_size;
    let start = floor(input.uv * params.output_size) * span;
    let end = min(start + span, params.source_size);
    let first = vec2<i32>(floor(start));
    let after = vec2<i32>(ceil(end));
    var sum = vec4<f32>(0.);
    for (var y = first.y; y < after.y; y += 1) {
      let h = min(end.y, f32(y + 1)) - max(start.y, f32(y));
      for (var x = first.x; x < after.x; x += 1) {
        let w = min(end.x, f32(x + 1)) - max(start.x, f32(x));
        sum += textureLoad(source, vec2<i32>(x, y), 0) * w * h;
      }
    }
    return sum / ((end.x - start.x) * (end.y - start.y));
  }
  // UV already addresses output pixel centers. Keep source coordinates in
  // that convention so upsampling retains coverage at the first texel.
  var px = input.uv * params.output_size * params.direction - params.source_origin;
  if (params.mode == 2u || params.mode == 4u || params.mode == 6u || params.mode == 8u) {
    // An affine resample (ImageFilter.matrix): the output pixel position
    // maps through [a c e; b d f], packed in the first weights. Mode 4
    // samples the nearest texel (FilterQuality.none).
    let position = input.uv * params.output_size;
    let linear = params.weights[0];
    let offset = params.weights[1].xy;
    px = vec2<f32>(
      linear.x * position.x + linear.z * position.y,
      linear.y * position.x + linear.w * position.y,
    ) + offset;
    if (params.mode == 4u) {
      px = floor(px) + vec2<f32>(0.5);
    }
  }
  let level = select(0., params.weights[1].z, params.mode == 6u);
  // Minifying mip filters retain their existing finite surface policy.
  // Apply decal reconstruction to ordinary bilinear samples, including
  // Medium when it does not activate the mip chain.
  if (params.sampling_mode == 0u && level == 0. && (params.mode == 2u || params.mode == 6u)) {
    return matrix_decal_bilinear(px);
  }
  if (params.sampling_mode == 0u &&
      (px.x < 0. || px.y < 0. || px.x >= params.source_size.x || px.y >= params.source_size.y)) {
    return vec4<f32>(0.);
  }
  if (params.mode == 8u) {
    return cubic_matrix(px);
  }
  return textureSampleLevel(source, source_sampler, px / params.source_size, level);
}
