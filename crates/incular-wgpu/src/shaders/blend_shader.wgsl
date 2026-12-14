
struct Out { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32>, @location(1) @interpolate(flat) alpha: f32, @location(2) @interpolate(flat) options: vec4<f32>, @location(3) @interpolate(flat) destination_origin: vec3<f32>, @location(4) @interpolate(flat) nested: vec3<f32> };
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var destination: texture_2d<f32>;
@group(0) @binding(2) var blend_sampler: sampler;
@vertex fn vs_main(@location(0) quad: vec2<f32>, @location(1) rect: vec4<f32>, @location(2) uv: vec4<f32>, @location(3) alpha: f32, @location(4) color: vec4<f32>, @location(5) options: vec4<f32>, @location(6) restore_weights: vec4<f32>) -> Out {
  var out: Out;
  out.position = vec4<f32>(rect.xy + quad * rect.zw, 0., 1.);
  out.uv = uv.xy + quad * (uv.zw - uv.xy);
  out.alpha = alpha;
  out.options = options;
  out.destination_origin = color.xyz;
  out.nested = restore_weights.xyz;
  return out;
}
fn straight_rgb(value: vec4<f32>) -> vec3<f32> {
  let alpha = clamp(value.a, 0., 1.);
  let rgb = clamp(value.rgb / max(alpha, .000001), vec3<f32>(0.), vec3<f32>(1.));
  return select(vec3<f32>(0.), rgb, alpha > .000001);
}
fn read_blend_destination(input: Out) -> vec4<f32> {
  let origin = select(vec2<f32>(0.), input.destination_origin.xy, input.options.w != 0.);
  let dst_uv = (input.position.xy - origin) / max(input.options.yz, vec2<f32>(1.));
  return textureSampleLevel(destination, blend_sampler, dst_uv, 0.);
}
const SOLID_RECT_RESTORE: f32 = 2.;
fn blend_draw(input: Out, dst_sample: vec4<f32>) -> vec4<f32> {
  var src_texel = vec4<f32>(0.);
  if (input.options.w != SOLID_RECT_RESTORE) {
    src_texel = textureSampleLevel(source, blend_sampler, input.uv, 0.);
  }
  if (input.options.w != 0.) {
    // Isolated byte-opacity restoration truncates after adding the two
    // premultiplied weighted inputs, not after a floating-point SrcOver.
    var src_bytes = vec4<u32>(round(clamp(src_texel, vec4<f32>(0.), vec4<f32>(1.)) * 255.));
    if (input.options.w == SOLID_RECT_RESTORE) {
      // Disjoint spans: exact premultiplied UNORM8 source
      // bytes packed in the otherwise unused flat blend-mode field.
      let rgb = u32(input.options.x);
      src_bytes = vec4<u32>(rgb & 255u, (rgb >> 8u) & 255u, rgb >> 16u, u32(input.destination_origin.z));
    }
    // Intermediate restores are against transparent black. Preserve each
    // byte truncation separately, innermost first; multiplying alphas is wrong.
    if (input.nested.x != 0.) {
      for (var i = 0u; i < 3u; i++) {
        if (input.nested[i] == 0.) { break; }
        src_bytes = (src_bytes * u32(input.nested[i])) >> vec4<u32>(8u);
      }
    }
    let dst_bytes = vec4<u32>(round(clamp(dst_sample, vec4<f32>(0.), vec4<f32>(1.)) * 255.));
    let w = u32(round(input.alpha * 255.)) + 1u;
    let v = 65535u - src_bytes.a * w;
    let d = (v + (v >> 8u)) >> 8u;
    let result = min((src_bytes * w + dst_bytes * d) >> vec4<u32>(8u), vec4<u32>(255u));
    return vec4<f32>(result) / 255.;
  }
  let src_sample = src_texel * input.alpha;
  let mode = u32(input.options.x + .5);
  let as_ = clamp(src_sample.a, 0., 1.);
  let ad = clamp(dst_sample.a, 0., 1.);
  let ao = clamp(as_ + ad - as_ * ad, 0., 1.);
  var out = vec4<f32>(0.);
  if (mode == 0u) { out = vec4<f32>(src_sample.rgb + dst_sample.rgb * (1. - as_), ao); }
  else if (mode == 1u) { out = src_sample; }
  else if (mode == 2u) { out = vec4<f32>(dst_sample.rgb + src_sample.rgb * (1. - ad), ao); }
  else if (mode == 3u) { out = vec4<f32>(src_sample.rgb * ad, as_ * ad); }
  else if (mode == 4u) { out = vec4<f32>(dst_sample.rgb * as_, ad * as_); }
  else if (mode == 5u) { out = vec4<f32>(src_sample.rgb * (1. - ad), as_ * (1. - ad)); }
  else if (mode == 6u) { out = vec4<f32>(dst_sample.rgb * (1. - as_), ad * (1. - as_)); }
  else if (mode == 7u) { out = vec4<f32>(src_sample.rgb * ad + dst_sample.rgb * (1. - as_), ad); }
  else if (mode == 8u) { out = vec4<f32>(dst_sample.rgb * as_ + src_sample.rgb * (1. - ad), as_); }
  else if (mode == 9u) { out = vec4<f32>(src_sample.rgb * (1. - ad) + dst_sample.rgb * (1. - as_), clamp(as_ + ad - 2. * as_ * ad, 0., 1.)); }
  else if (mode == 10u) { out = vec4<f32>(min(src_sample.rgb + dst_sample.rgb, vec3<f32>(1.)), min(as_ + ad, 1.)); }
  else if (mode == 27u) { out = vec4<f32>(0.); }
  else if (mode == 28u) { out = dst_sample; }
  // Modulate (Skia kModulate): premultiplied component-wise product.
  else if (mode == 22u) { out = src_sample * dst_sample; }
  else {
    let blended = artistic(mode, straight_rgb(src_sample), straight_rgb(dst_sample));
    out = vec4<f32>(clamp(src_sample.rgb * (1. - ad) + dst_sample.rgb * (1. - as_) + as_ * ad * blended, vec3<f32>(0.), vec3<f32>(1.)), ao);
  }
  return clamp(out, vec4<f32>(0.), vec4<f32>(1.));
}

@fragment fn fs_main(input: Out) -> @location(0) vec4<f32> {
  return blend_draw(input, read_blend_destination(input));
}
