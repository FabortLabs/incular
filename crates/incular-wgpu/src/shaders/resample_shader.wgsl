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
fn box_axis(start: f32, size: f32, factor: f32) -> vec2<f32> {
  if (factor == 1.) {
    // This axis keeps its texel grid; a neighbouring texel may not
    // contribute, even when the other dimension is downsampled.
    let covered = (params.sampling_mode & 255u) != 0u || (start >= 0. && start < size);
    return vec2<f32>(start + 0.5, select(0., 1., covered));
  }
  if ((params.sampling_mode & 255u) != 0u) {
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
fn matrix_decal_at_level(
  uv: vec2<f32>,
  level: f32,
  size: vec2<f32>,
  filtered_axes: vec2<bool>,
) -> vec4<f32> {
  let px = uv * size;
  let left = clamp(px + vec2<f32>(0.5), vec2<f32>(0.), vec2<f32>(1.));
  let right = clamp(size + vec2<f32>(0.5) - px, vec2<f32>(0.), vec2<f32>(1.));
  let inside = uv >= vec2<f32>(0.) & uv < vec2<f32>(1.);
  var decal = left * right;
  if (level > 0.) {
    // A coarse mip footprint can extend coverage outward, but it must
    // not erase opaque source pixels whose base taps are fully inside.
    let base = uv * params.source_size;
    let base_left = clamp(base + vec2<f32>(0.5), vec2<f32>(0.), vec2<f32>(1.));
    let base_right = clamp(params.source_size + vec2<f32>(0.5) - base, vec2<f32>(0.), vec2<f32>(1.));
    decal = max(decal, base_left * base_right);
  }
  // On an unscaled axis the mip footprint must not fade the retained
  // first or last source row. Its original capture extent still clips.
  let coverage = select(select(vec2<f32>(0.), vec2<f32>(1.), inside), decal, filtered_axes);
  if (coverage.x * coverage.y == 0.) {
    return vec4<f32>(0.);
  }
  return textureSampleLevel(source, source_sampler, uv, level) * (coverage.x * coverage.y);
}

fn matrix_decal_bilinear(px: vec2<f32>) -> vec4<f32> {
  return matrix_decal_at_level(px / params.source_size, 0., params.source_size, vec2<bool>(true));
}

fn matrix_decal_mipmap(px: vec2<f32>, level: f32) -> vec4<f32> {
  if (level == 0.) {
    return matrix_decal_bilinear(px);
  }
  let uv = px / params.source_size;
  let high = ceil(level);
  let high_size = vec2<f32>(textureDimensions(source, u32(high)));
  let jacobian = params.weights[0];
  let filtered_axes = vec2<f32>(
    length(jacobian.xz),
    length(jacobian.yw),
  ) > vec2<f32>(1.00001);
  let tap = uv * high_size;
  let half_texel = vec2<f32>(0.5);
  if (all(tap >= half_texel) && all(tap <= high_size - half_texel)) {
    // Neither level has an out-of-image tap: one hardware trilinear read.
    return textureSampleLevel(source, source_sampler, uv, level);
  }
  let high_color = matrix_decal_at_level(uv, high, high_size, filtered_axes);
  if (level == high) {
    return high_color;
  }
  let low = floor(level);
  let low_size = vec2<f32>(textureDimensions(source, u32(low)));
  let low_color = matrix_decal_at_level(
    uv, low, low_size, select(filtered_axes, vec2<bool>(true), low == 0.),
  );
  return mix(low_color, high_color, level - low);
}

// One-dimensional kernel for a level that has an odd dimension. The
// neighboring output centers retain their original two-texel stride.
fn matrix_mip_tap(extent: u32, index: u32) -> f32 {
  if (extent <= 1u) {
    return select(0., 1., index == 0u);
  }
  if (extent % 2u == 0u) {
    return select(0., 0.5, index < 2u);
  }
  return select(0.25, 0.5, index == 1u);
}

fn matrix_mip_store(color: vec4<f32>) -> vec4<f32> {
  if (params._padding == 0u) {
    return color;
  }
  // Byte mip levels pack the two-axis integer box or triangle sum by
  // truncating each premultiplied channel. Their weights are exact
  // sixteenths at worst; recover the integer numerator first.
  let numerator = vec4<u32>(round(color * 4080.));
  return vec4<f32>(numerator / 16u) * (1. / 255.);
}

// The aligned 2:1 byte path has no partial footprint at an outer edge.
// Widen the four premultiplied bytes before summing and truncate once,
// rather than rounding the average in each sampled mip level.
fn matrix_half_box(position: vec2<f32>) -> vec4<f32> {
  let first = vec2<i32>(floor(position) * 2. + params.weights[1].xy);
  if (any(first < vec2<i32>(0)) || any(first + vec2<i32>(1) >= vec2<i32>(params.source_size))) {
    return vec4<f32>(0.);
  }
  let sum = textureLoad(source, first, 0)
    + textureLoad(source, first + vec2<i32>(1, 0), 0)
    + textureLoad(source, first + vec2<i32>(0, 1), 0)
    + textureLoad(source, first + vec2<i32>(1, 1), 0);
  // Four normalized byte texels sum within half a level of the exact
  // integer sum. Recover that sum before division, not its average.
  return vec4<f32>(vec4<u32>(round(sum * 255.)) / 4u) / 255.;
}

fn matrix_rotated_coverage(position: vec2<f32>, source_px: vec2<f32>) -> vec4<f32> {
  let guard = vec2<f32>(1.);
  let size = params.source_size;
  if (any(source_px < -guard) || any(source_px >= size + guard)) {
    return vec4<f32>(0.);
  }
  // Interior samples still need just one hardware bilinear read.
  var coverage = 1.;
  if (any(source_px < guard) || any(source_px >= size - guard)) {
    let a = params.weights[2];
    let b = params.weights[3];
    let c = params.weights[4];
    let d = params.weights[5];
    let polygon = ConvexScanVertices(a.xy, a.zw, b.xy, b.zw, c.xy, c.zw, d.xy, d.zw);
    let s = params.weights[6];
    let t = params.weights[7];
    let slopes = ConvexScanSlopes(s.x, s.y, s.z, s.w, t.x, t.y, t.z, t.w);
    let scan = params.weights[8];
    coverage = convex_pixel_coverage(position, polygon, u32(scan.x), slopes, scan.y);
    if (coverage == 0.) {
      return vec4<f32>(0.);
    }
  }
  // The quad owns geometric coverage. Clamp the filter taps at the
  // texture extent so a transparent outside tap cannot fade it twice.
  return textureSampleLevel(source, source_sampler, source_px / size, 0.) * coverage;
}

// A separable rectangle morphology pass. Coordinates refer to integer
// device texels, including the offset between source and output origins.
// Transparent exterior is neutral for dilation and absorbing for erosion.
fn morphology(centre: vec2<f32>, axis: u32, dilate: bool) -> vec4<f32> {
  let size = vec2<i32>(params.source_size);
  let cross_axis = 1u - axis;
  if (centre[cross_axis] < 0 || centre[cross_axis] >= params.source_size[cross_axis]) {
    return vec4<f32>(0.);
  }
  let radius = f32(params.radius);
  let first = centre[axis] - radius;
  let last = centre[axis] + radius;
  if (!dilate && (first < 0 || last >= params.source_size[axis])) {
    return vec4<f32>(0.);
  }
  var value = vec4<f32>(select(1., 0., dilate));
  let fixed = vec2<i32>(centre);
  for (var i = i32(max(0., first)); i <= i32(min(f32(size[axis] - 1), last)); i += 1) {
    // A scalar `select` instead of `tap[axis] = i`: FXC (D3D12 without DXC)
    // rejects writes through a dynamic vector index (error X3500), and a
    // `vec2<bool>` mask on integers becomes a `mix` GLSL ES 3.00 lacks.
    let tap = select(vec2<i32>(fixed.x, i), vec2<i32>(i, fixed.y), axis == 0u);
    let sample = textureLoad(source, tap, 0);
    if (dilate) {
      value = max(value, sample);
    } else {
      value = min(value, sample);
      if (value.a == 0.) {
        return vec4<f32>(0.);
      }
    }
  }
  return value;
}

// Tail integral of a continuous three-box profile. The rectangle fast
// mask quantizes each axial coverage before multiplying the two bytes.
fn rect_mask_tail(value: f32) -> f32 {
  let x = abs(value);
  var tail = 0.;
  if (x <= 0.5) {
    tail = 0.5 - 0.75 * x + x * x * x / 3.;
  } else if (x < 1.5) {
    let edge = 1.5 - x;
    tail = edge * edge * edge / 6.;
  }
  return select(tail, 1. - tail, value < 0.);
}

fn rect_mask_axis(pixel: f32, origin: f32, size: f32) -> u32 {
  let profile_size = u32(params.direction.y);
  let padding = f32(profile_size / 2u);
  let extent = size + 2. * padding;
  let local = floor(pixel - origin + padding);
  if (local < 0. || local >= extent) {
    return 0u;
  }
  let inner = extent - f32(profile_size) - f32((profile_size & 0xfffffffeu) - 1u);
  let index = max(0., floor((abs(2. * local + 1. - extent) - inner) * 0.5));
  if (index == 0.) {
    return 255u;
  }
  let x = (padding - index - 0.5) / (2. * params.direction.x);
  return 255u - u32(255. * rect_mask_tail(x));
}

fn rect_mask_prefix(index: u32) -> u32 {
  return u32(params.weights[index / 4u][index % 4u]);
}

fn rect_discrete_mass(pixel: f32, origin: f32, size: f32) -> u32 {
  let local = i32(floor(pixel - origin));
  let r = i32(params.radius);
  let n = 2 * r + 1;
  let first = u32(clamp(r - local, 0, n));
  let after = u32(clamp(r + i32(size) - local, 0, n));
  return rect_mask_prefix(after) - rect_mask_prefix(first);
}

fn rect_mask_byte(numerator: u32) -> u32 {
  // Rounded high word of a fixed-point product. Work in 16-bit parts
  // because the WebGPU shader cannot depend on 64-bit integer support.
  let a0 = numerator & 0xffffu;
  let a1 = numerator >> 16u;
  let b0 = u32(params.direction.x);
  let b1 = u32(params.direction.y);
  let low = a0 * b0;
  let mid0 = a0 * b1;
  let mid1 = a1 * b0;
  let carry = ((low >> 16u) + (mid0 & 0xffffu) + (mid1 & 0xffffu) + 0x8000u) >> 16u;
  return a1 * b1 + (mid0 >> 16u) + (mid1 >> 16u) + carry;
}

// Inverse stretch across the whole viewport as in Flutter 3.50.0's
// widgets/shaders/stretch_effect.frag. The end case mirrors the start.
fn viewport_stretch(position: vec2<f32>) -> vec4<f32> {
  let linear = params.weights[0];
  let local = vec2<f32>(
    linear.x * position.x + linear.z * position.y,
    linear.y * position.x + linear.w * position.y,
  ) + params.weights[1].xy;
  if (any(local < vec2<f32>(0.)) || any(local >= params.source_size)) {
    return vec4<f32>(0.);
  }
  let axis = select(0u, 1u, params.direction.y != 0.);
  let strength = params.direction.x;
  let magnitude = abs(strength);
  let reversed = strength < 0.;
  let pos = local[axis] / params.source_size[axis];
  let remaining = select(1. - pos, pos, reversed);
  let weight = mix(1., remaining, 0.7);
  let sample_position = 1. / (1. + magnitude) - remaining / (1. + magnitude * weight);
  let sample_texel = i32(floor(select(sample_position, 1. - sample_position, reversed) * params.source_size[axis]));
  let floored = vec2<i32>(floor(local));
  let texel = select(vec2<i32>(floored.x, sample_texel), vec2<i32>(sample_texel, floored.y),
      axis == 0u);
  return textureLoad(source, clamp(texel, vec2<i32>(0), vec2<i32>(params.source_size) - vec2<i32>(1)), 0);
}

fn sample_bounded_source(position: vec2<f32>) -> vec4<f32> {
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
  if (params.mode == 17u &&
      (any(source_px < vec2<f32>(0.5)) || any(source_px > params.source_size - vec2<f32>(0.5)))) {
    return matrix_decal_bilinear(source_px);
  }
  if (any(source_px < vec2<f32>(0.)) || any(source_px >= params.source_size)) {
    return vec4<f32>(0.);
  }
  return textureSampleLevel(source, source_sampler, source_px / params.source_size, 0.);
}

fn shade(input: Out) -> vec4<f32> {
  if (params.mode == 15u) {
    return matrix_half_box(input.position.xy);
  }
  if (params.mode == 14u) {
    return viewport_stretch(input.position.xy);
  }
  if (params.mode == 10u || params.mode == 11u) {
    return morphology(
      floor(input.position.xy) - params.source_origin,
      select(0u, 1u, params.direction.y != 0.), params.mode == 10u,
    );
  }
  if (params.mode == 5u || params.mode == 17u) {
    let center = floor(input.uv * params.output_size) + vec2<f32>(0.5);
    if (params.mode == 17u) {
      let position = center * params.direction;
      // The bounded prefilter averages four neighboring
      // taps. Each tap obeys the local sampling rectangle independently.
      return 0.25 * (
        sample_bounded_source(position + vec2(-1., -1.)) +
        sample_bounded_source(position + vec2( 1., -1.)) +
        sample_bounded_source(position + vec2(-1.,  1.)) +
        sample_bounded_source(position + vec2( 1.,  1.))
      );
    }
    return sample_bounded_source(center);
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
      let row = box_axis(start.y + 2. * f32(y), params.source_size.y, factor.y);
      if (row.y == 0.) {
        continue;
      }
      for (var x: i32 = 0; x < taps.x; x = x + 1) {
        let column = box_axis(start.x + 2. * f32(x), params.source_size.x, factor.x);
        if (column.y == 0.) {
          continue;
        }
        let uv = vec2<f32>(column.x, row.x) * texel;
        sum += textureSampleLevel(source, source_sampler, uv, 0.) * (column.y * row.y);
      }
    }
    return sum / (factor.x * factor.y);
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
    return matrix_mip_store(sum / ((end.x - start.x) * (end.y - start.y)));
  }
  if (params.mode == 12u || params.mode == 13u) {
    let xy = input.position.xy;
    var raw = 0u;
    if (params.mode == 12u) {
      let horizontal = rect_mask_axis(xy.x, params.source_origin.x, params.source_size.x);
      let vertical = rect_mask_axis(xy.y, params.source_origin.y, params.source_size.y);
      raw = (horizontal * vertical + 127u) / 255u;
    } else {
      let horizontal = rect_discrete_mass(xy.x, params.source_origin.x, params.source_size.x);
      let vertical = rect_discrete_mass(xy.y, params.source_origin.y, params.source_size.y);
      raw = rect_mask_byte(rect_mask_byte(255u * horizontal) * vertical);
    }
    let color = textureLoad(source, vec2<i32>(params.source_size * 0.5), 0);
    return color * (f32(raw) / 255.);
  }
  if (params.mode == 9u) {
    let size = vec2<u32>(params.source_size);
    let start = vec2<u32>(floor(input.uv * params.output_size)) * 2u;
    var sum = vec4<f32>(0.);
    for (var y = 0u; y < 3u; y += 1u) {
      let wy = matrix_mip_tap(size.y, y);
      if (wy == 0.) {
        continue;
      }
      for (var x = 0u; x < 3u; x += 1u) {
        let wx = matrix_mip_tap(size.x, x);
        if (wx > 0.) {
          let p = vec2<i32>(start + vec2<u32>(x, y));
          sum += textureLoad(source, p, 0) * wx * wy;
        }
      }
    }
    return matrix_mip_store(sum);
  }
  // UV already addresses output pixel centers. Keep source coordinates in
  // that convention so upsampling retains coverage at the first texel.
  var px = input.uv * params.output_size * params.direction - params.source_origin;
  if (params.mode == 2u || params.mode == 4u || params.mode == 6u || params.mode == 8u || params.mode == 16u) {
    // An affine resample (ImageFilter.matrix): the output pixel position
    // maps through [a c e; b d f], packed in the first weights. Mode 4
    // samples the nearest texel (FilterQuality.none).
    let position = select(input.uv * params.output_size, input.position.xy, params.mode == 16u);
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
  if (params.mode == 16u) {
    return matrix_rotated_coverage(input.position.xy, px);
  }
  let level = select(0., params.weights[1].z, params.mode == 6u);
  if ((params.sampling_mode & 255u) == 0u && params.mode == 6u) {
    let color = matrix_decal_mipmap(px, level);
    if (level > 0. && params._padding != 0u) {
      // Pack the reconstructed byte sample with the reference's half-up
      // rule instead of relying on the texture attachment's rounding mode.
      // The tiny sub-byte guard covers float error from normalized taps
      // just below a true half, e.g. 2.499999 instead of 2.5.
      return floor(color * 255. + 0.5001) * (1. / 255.);
    }
    return color;
  }
  if ((params.sampling_mode & 255u) == 0u && params.mode == 2u) {
    return matrix_decal_bilinear(px);
  }
  if ((params.sampling_mode & 255u) == 0u &&
      (px.x < 0. || px.y < 0. || px.x >= params.source_size.x || px.y >= params.source_size.y)) {
    return vec4<f32>(0.);
  }
  if (params.mode == 8u) {
    return cubic_matrix(px);
  }
  return textureSampleLevel(source, source_sampler, px / params.source_size, level);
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
