
struct Out { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32>, @location(1) @interpolate(flat) alpha: f32, @location(2) @interpolate(flat) color: vec4<f32>, @location(3) @interpolate(flat) mode: f32, @location(4) @interpolate(flat) clip_rect: vec4<f32>, @location(5) @interpolate(flat) clip_radii: vec4<f32>, @location(6) @interpolate(flat) clip_shape: u32,
  @location(7) @interpolate(flat) project_u: vec4<f32>,
  @location(8) @interpolate(flat) project_v: vec4<f32>,
  @location(9) @interpolate(flat) source_uv: vec4<f32>,
};
@group(0) @binding(0) var group_texture: texture_2d<f32>;
@group(0) @binding(1) var target_sampler: sampler;
@vertex fn vs_main(@location(0) quad: vec2<f32>, @location(1) rect: vec4<f32>, @location(2) uv: vec4<f32>, @location(3) alpha: f32, @location(4) color: vec4<f32>, @location(5) options: vec4<f32>, @location(6) clip_rect: vec4<f32>, @location(7) clip_radii: vec4<f32>, @location(8) slot: u32) -> Out {
  var out: Out;
  if (options.x < 0.) {
    let homogeneous = rect.xyz * quad.x + clip_radii.xyz * quad.y + color.xyz;
    out.position = vec4<f32>(homogeneous.xy, 0., homogeneous.z);
  } else {
    out.position = vec4<f32>(rect.xy + quad * rect.zw, 0., 1.);
  }
  out.uv = uv.xy + quad * (uv.zw - uv.xy);
  // A composite in an opacity slot fades with the slot's alpha.
  out.alpha = alpha * slot_motion(slot).opacity;
  out.color = color;
  out.mode = options.x;
  out.clip_rect = clip_rect;
  out.clip_radii = clip_radii;
  out.clip_shape = u32(options.y);
  out.project_u = vec4<f32>(rect.xyz, options.z);
  out.project_v = vec4<f32>(clip_radii.xyz, options.w);
  out.source_uv = uv;
  return out;
}
// Rasterization quantizes quad vertices before interpolating UVs. Solving
// the plane at the actual sample keeps a transparent texture margin from
// changing the weights of the visible source pixels.
fn projective_decal_uv(input: Out) -> vec2<f32> {
  let sample = vec2<f32>(
    input.position.x * input.project_u.w - 1.,
    1. - input.position.y * input.project_v.w,
  );
  let u = input.project_u.xy - sample * input.project_u.z;
  let v = input.project_v.xy - sample * input.project_v.z;
  let delta = sample * input.color.z - input.color.xy;
  let det = u.x * v.y - u.y * v.x;
  if (!(abs(det) >= 1e-14 && abs(det) < 1e30)) {
    return vec2<f32>(-2.);
  }
  let local = vec2<f32>(delta.x * v.y - delta.y * v.x, u.x * delta.y - u.y * delta.x) / det;
  return input.source_uv.xy + local * (input.source_uv.zw - input.source_uv.xy);
}

fn sample_projective_decal(uv: vec2<f32>) -> vec4<f32> {
  let extent = vec2<f32>(textureDimensions(group_texture));
  let point = uv * extent;
  // The texture is sampled with clamp-to-edge. Multiply by the combined
  // weight of its in-range taps, so the other texels act as transparent.
  let weight = clamp(point + vec2<f32>(0.5), vec2<f32>(0.), vec2<f32>(1.))
             * clamp(extent + vec2<f32>(0.5) - point, vec2<f32>(0.), vec2<f32>(1.));
  return textureSampleLevel(group_texture, target_sampler, uv, 0.) * (weight.x * weight.y);
}

// Offscreen color is premultiplied. Multiplying both stored RGB and alpha by
// the group alpha exactly once preserves overlap semantics at the parent.
fn draw_color(input: Out) -> vec4<f32> {
  // Converting each premultiplied byte through the native sampler
  // preserves the backend's UNORM expansion at half-byte blend ties.
  // A CPU division by 255 and a GPU sample need not round identically.
  if (input.mode == 3.) {
    return vec4<f32>(
      textureSampleLevel(group_texture, target_sampler, vec2(input.color.r, 0.5), 0.).r,
      textureSampleLevel(group_texture, target_sampler, vec2(input.color.g, 0.5), 0.).g,
      textureSampleLevel(group_texture, target_sampler, vec2(input.color.b, 0.5), 0.).b,
      textureSampleLevel(group_texture, target_sampler, vec2(input.color.a, 0.5), 0.).a,
    ) * input.alpha;
  }
  var sample: vec4<f32>;
  if (input.mode < -1.5) {
    sample = sample_projective_decal(projective_decal_uv(input));
  } else {
    sample = textureSampleLevel(group_texture, target_sampler, input.uv, 0.);
  }
  let alpha = input.alpha * analytic_coverage(input.position.xy, input.clip_rect, input.clip_radii, input.clip_shape);
  if (input.mode > 1.5) {
    let in_source = all(input.uv >= vec2<f32>(0.)) && all(input.uv < vec2<f32>(1.));
    return select(input.color, sample, in_source) * alpha;
  }
  if (input.mode > 0.5) {
    // A blurred shadow keeps its coverage in the red channel of a
    // single-channel target (options.z = 1); an unblurred one samples the
    // colour source itself.
    let coverage = select(sample.a, sample.r, input.project_u.w > 0.5);
    let a = coverage * input.color.a * alpha;
    return vec4<f32>(input.color.rgb * a, a);
  }
  return vec4<f32>(sample.rgb * alpha, sample.a * alpha);
}

@fragment fn fs_main(input: Out) -> @location(0) vec4<f32> { return draw_color(input); }
