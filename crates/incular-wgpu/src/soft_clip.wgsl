// Each analytic clip is expressed in its containing framebuffer's physical
// pixels. Index zero is the empty stack; other entries link to their parent.
struct SoftClip {
  rect: vec4<f32>,
  radii: vec4<f32>,
  link: vec4<u32>,
}
@group(1) @binding(0) var<storage, read> soft_clips: array<SoftClip>;
@group(1) @binding(1) var<uniform> soft_clip_index: vec4<u32>;

// Pixel-square intersection with a half-plane. Along a diagonal the
// projected box is triangular at its extremes, not a linear ramp.
fn half_plane_coverage(distance: f32, normal: vec2<f32>) -> f32 {
  let axis = abs(normal);
  let short = min(axis.x, axis.y);
  let long = max(axis.x, axis.y);
  let width = long + short;
  let x = clamp(0.5 * width - distance, 0., width);
  if (short < 1e-5) {
    return clamp(x / long, 0., 1.);
  }
  if (x < short) {
    return x * x / (2. * long * short);
  }
  if (x > long) {
    let rest = width - x;
    return 1. - rest * rest / (2. * long * short);
  }
  return (x - 0.5 * short) / long;
}

fn convex_clip_weight(point: vec2<f32>, inner: vec4<f32>, first: u32, count: u32) -> f32 {
  if (all(abs(point - inner.xy) <= inner.zw)) {
    return 1.;
  }
  var weight = 1.;
  for (var i = 0u; i < count; i += 1u) {
    let edge = soft_clips[first + i];
    let normal = edge.radii.xy;
    let distance = dot(normal, point - edge.rect.xy);
    // A pixel that meets two edges at a polygon corner uses both
    // coverages. Single-edge pixels use their exact intersection area.
    weight *= half_plane_coverage(distance, normal);
    if (weight == 0.) {
      break;
    }
  }
  return weight;
}

fn clip_weight(point: vec2<f32>) -> f32 {
  var index = soft_clip_index.x;
  var weight = 1.0;
  while (index != 0u) {
    let mask = soft_clips[index];
    if (mask.link.y == 4u) {
      weight *= convex_clip_weight(point, mask.rect, mask.link.z, mask.link.w);
    } else {
      weight *= analytic_coverage(point, mask.rect, mask.radii, mask.link.y);
    }
    if (weight == 0.0) {
      break;
    }
    index = mask.link.x;
  }
  return weight;
}
