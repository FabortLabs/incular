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

// Transform the implicit local ellipse's gradient to framebuffer space.
// Near its boundary, the tangent's intersection with the device pixel
// approximates coverage. At the straight/curved join the gradients coincide.
fn elliptical_corner_weight(
  side: vec2<f32>, radius: vec2<f32>, row_x: vec2<f32>, row_y: vec2<f32>,
) -> f32 {
  if (any(radius <= vec2(0.)) || any(side >= radius)) {
    return 1.;
  }
  let q = (side - radius) / radius;
  let rho = length(q);
  if (rho < 1e-6) {
    return 1.;
  }
  let deriv = q / radius;
  let gradient = deriv.x * row_x + deriv.y * row_y;
  let norm = length(gradient);
  if (norm < 1e-6) {
    return select(0., 1., rho <= 1.);
  }
  return half_plane_coverage((rho - 1.) * rho / norm, gradient / norm);
}

fn elliptical_rrect_clip_weight(point: vec2<f32>, mask: SoftClip) -> f32 {
  let row_x = mask.radii.xy;
  let row_y = mask.radii.zw;
  let delta = point - mask.rect.xy;
  let p = vec2(dot(row_x, delta), dot(row_y, delta));
  let remaining = mask.rect.zw - p;
  let footprint = 0.5 * vec2(
    abs(row_x.x) + abs(row_x.y), abs(row_y.x) + abs(row_y.y),
  );
  let side = min(p, remaining);
  if (any(side <= -footprint)) {
    return 0.;
  }
  let corners = soft_clips[mask.link.z];
  let left = max(corners.rect.x, corners.rect.w);
  let top = max(corners.radii.x, corners.radii.y);
  let right = max(corners.rect.y, corners.rect.z);
  let bottom = max(corners.radii.z, corners.radii.w);
  if (all(p >= max(footprint, vec2(left, top))) &&
      all(remaining >= max(footprint, vec2(right, bottom)))) {
    return 1.;
  }

  var axis_weight = vec2(1.);
  if (side.x < footprint.x) {
    let norm = length(row_x);
    axis_weight.x = half_plane_coverage(-side.x / norm, row_x / norm);
  }
  if (side.y < footprint.y) {
    let norm = length(row_y);
    axis_weight.y = half_plane_coverage(-side.y / norm, row_y / norm);
  }
  let tl = elliptical_corner_weight(p, vec2(corners.rect.x, corners.radii.x), row_x, row_y);
  let tr = elliptical_corner_weight(
    vec2(remaining.x, p.y), vec2(corners.rect.y, corners.radii.y), -row_x, row_y,
  );
  let br = elliptical_corner_weight(
    remaining, vec2(corners.rect.z, corners.radii.z), -row_x, -row_y,
  );
  let bl = elliptical_corner_weight(
    vec2(p.x, remaining.y), vec2(corners.rect.w, corners.radii.w), row_x, -row_y,
  );
  return min(axis_weight.x * axis_weight.y, min(min(tl, tr), min(br, bl)));
}

fn convex_scan_clip_weight(point: vec2<f32>, mask: SoftClip) -> f32 {
  if (all(abs(point - mask.rect.xy) <= mask.rect.zw)) {
    return 1.;
  }
  var vertices: ConvexScanVertices;
  var slopes: ConvexScanSlopes;
  let count = convex_count(mask.link.w);
  for (var i = 0u; i < count; i += 1u) {
    let edge = soft_clips[mask.link.z + i];
    vertices[i] = edge.rect.xy;
    slopes[i] = edge.rect.z;
  }
  return convex_pixel_coverage(point, vertices, mask.link.w, slopes, mask.radii.x);
}

// For a simple polygon, right edges add and left edges subtract
// their area to the left of the crossing. This integrates concave
// corners without painting rectilinear holes or multiplying corners
// that lie on different portions of the same contour.
fn linear_clip_weight(point: vec2<f32>, first: u32, count: u32) -> f32 {
  let origin = point - vec2(0.5);
  var area = 0.;
  for (var i = 0u; i < count; i += 1u) {
    let edge = soft_clips[first + i].rect;
    let a = edge.xy - origin;
    let b = edge.zw - origin;
    let ys = vec2(max(min(a.y, b.y), 0.), min(max(a.y, b.y), 1.));
    if (ys.x >= ys.y || max(a.x, b.x) <= 0.) { continue; }
    let height = sign(b.y - a.y) * (ys.y - ys.x);
    if (min(a.x, b.x) >= 1.) {
      area += height;
    } else {
      let t = (ys - a.y) / (b.y - a.y);
      let xs = vec2(a.x) + t * (b.x - a.x);
      area += height * average_unit_clamp(xs);
    }
  }
  return round(clamp(area, 0., 1.) * 255.) / 255.;
}

fn rect_pixel_area(origin: vec2<f32>, rect: vec4<f32>) -> f32 {
  let span = max(vec2(0.), min(origin + vec2(1.), rect.zw) - max(origin, rect.xy));
  return span.x * span.y;
}

fn paired_rect_clip_weight(point: vec2<f32>, mask: SoftClip) -> f32 {
  let origin = point - vec2(0.5);
  let overlap = vec4(max(mask.rect.xy, mask.radii.xy), min(mask.rect.zw, mask.radii.zw));
  let covered = rect_pixel_area(origin, mask.rect) + rect_pixel_area(origin, mask.radii)
      - (1. + f32(mask.link.z)) * rect_pixel_area(origin, overlap);
  return round(clamp(covered, 0., 1.) * 255.) / 255.;
}

fn clip_weight(point: vec2<f32>) -> f32 {
  var index = soft_clip_index.x;
  var weight = 1.0;
  while (index != 0u) {
    let mask = soft_clips[index];
    if (mask.link.y == 4u) {
      weight *= convex_clip_weight(point, mask.rect, mask.link.z, mask.link.w);
    } else if (mask.link.y == 5u) {
      weight *= elliptical_rrect_clip_weight(point, mask);
    } else if (mask.link.y == 6u) {
      weight *= convex_scan_clip_weight(point, mask);
    } else if (mask.link.y == 7u) {
      weight *= linear_clip_weight(point, mask.link.z, mask.link.w);
    } else if (mask.link.y == 8u) {
      weight *= paired_rect_clip_weight(point, mask);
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
