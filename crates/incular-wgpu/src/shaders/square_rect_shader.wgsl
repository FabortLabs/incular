// The rounded-rectangle shader for instances without corner radii: the same
// vertex stage, gradients and analytic edge coverage, without the rounded
// distance fields a square shape never uses. A fragment here computes
// exactly what `rrect_shader.wgsl` computes for a square instance, so the
// renderer picks between the two per run of instances.

// Everything but `local` is constant across an instance's quad, so it is
// passed flat: no per-fragment interpolation, and the exact instance value.
struct Out { @builtin(position) position: vec4<f32>, @location(0) local: vec2<f32>, @location(1) @interpolate(flat) radii: vec4<f32>, @location(2) @interpolate(flat) a: vec4<f32>, @location(3) @interpolate(flat) gradient: vec4<f32>, @location(4) @interpolate(flat) options: vec4<f32>, @location(5) @interpolate(flat) gradient_ext: vec4<f32>, @location(6) @interpolate(flat) hard: f32, @location(7) @interpolate(flat) device_rect: vec3<f32>, @location(8) @interpolate(flat) device_to_local: vec4<f32> };
@group(0) @binding(0) var gradient_lut: texture_2d<f32>;
@group(0) @binding(1) var gradient_sampler: sampler;
// The quad grows one device unit past the shape so the outer half of the
// one-pixel analytic edge ramp is rasterized (Skia's analytic rect/rrect AA).
fn vertex(quad: vec2<f32>, rect: vec4<f32>, recorded_axes: vec4<f32>, instance_translation: vec2<f32>, surface: vec4<f32>, radii: vec4<f32>, a: vec4<f32>, gradient: vec4<f32>, options: vec4<f32>, gradient_ext: vec4<f32>, slot: u32) -> Out { var o: Out;
  let motion = slot_motion(slot);
  let affine = slot_axes(motion, recorded_axes);
  let translation = slot_origin(motion, instance_translation);
  let device=options.zw; let per_unit=select(vec2(0.),rect.zw/max(device,vec2(1e-6)),device>vec2(0.)); var pad=vec2(select(1.,0.,surface.z>0.));
  o.device_to_local = vec4(0.);
  let mode = select(surface.w, motion.rectangle_mode,
      motion.rectangle_mode != 0. && (surface.w == 1. || surface.w == 3.));
  if (mode == 3.) {
    // Inverse image of one device pixel in local coordinates. Conservatively
    // include the complete fringe even under downscaling or shear.
    let axis_x = affine.xy * per_unit.x;
    let axis_y = affine.zw * per_unit.y;
    let determinant = axis_x.x * axis_y.y - axis_x.y * axis_y.x;
    o.device_to_local = vec4(axis_y.y, -axis_x.y, -axis_y.x, axis_x.x) / determinant;
    pad = max(
        vec2(1.),
        (vec2(abs(axis_y.y) + abs(axis_y.x), abs(axis_x.y) + abs(axis_x.x))) * (0.5 / abs(determinant)),
    );
  }
  let q=quad*(device+2.*pad)-pad; let local=rect.xy+q*per_unit; let p=vec2<f32>(affine.x*local.x+affine.z*local.y+translation.x,affine.y*local.x+affine.w*local.y+translation.y); o.position=vec4(p.x/surface.x*2.-1.,1.-p.y/surface.y*2.,0.,1.); o.local=q; o.radii=radii; o.a=a; o.gradient=gradient; o.options=options; o.gradient_ext=gradient_ext; o.hard=surface.z;
  let origin = vec2<f32>(
    affine.x * rect.x + affine.z * rect.y + translation.x,
    affine.y * rect.x + affine.w * rect.y + translation.y,
  );
  o.device_rect = vec3<f32>(origin, mode);
  return o; }
fn tile(t: f32, mode: f32) -> f32 { if (mode == 1.) { return fract(t); } if (mode == 2.) { let p = fract(t * .5); return 1. - abs(p * 2. - 1.); } return t; }
fn conical(p: vec2<f32>, f: vec2<f32>, fr: f32, c: vec2<f32>, r: f32) -> vec2<f32> { let cd=c-f; let dr=r-fr; let pd=p-f; let a=dot(cd,cd)-dr*dr; let b=dot(pd,cd)+fr*dr; let cc=dot(pd,pd)-fr*fr; if (abs(a) <= 1.1920929e-7) { if (b == 0.) { return vec2(0.,0.); } let t=cc/(2.*b); return vec2(t, select(0.,1.,fr+t*dr>=0.)); } let disc=b*b-a*cc; if (disc < 0.) { return vec2(0.,0.); } let root=sqrt(disc); let hi=max((b+root)/a,(b-root)/a); let lo=min((b+root)/a,(b-root)/a); if (fr+hi*dr >= 0.) { return vec2(hi,1.); } if (fr+lo*dr >= 0.) { return vec2(lo,1.); } return vec2(0.,0.); }
// Rotate the sample into gradient space before atan2. Subtracting
// two approximate angles can wrap points exactly on the start ray to the
// opposite color. Normalize roundoff in the cross product at that ray.
fn sweep_angle(p: vec2<f32>, basis: vec2<f32>) -> f32 {
    let projected_x = dot(p, basis);
    let y_product = p.y * basis.x;
    let x_product = p.x * basis.y;
    let projected_y = y_product - x_product;
    let roundoff = (abs(y_product) + abs(x_product)) * 2.3841858e-7;
    if (projected_x >= 0. && abs(projected_y) <= roundoff) {
        return 0.;
    }
    return fract(atan2(projected_y, projected_x) / 6.2831853) * 6.2831853;
}
fn radial_parameter(point: vec2<f32>, g: vec4<f32>, mask_target: bool) -> f32 {
    let radius = max(g.z, 0.0001);
    if (mask_target) {
        // The mask's radial paint is evaluated in the shader's unit
        // coordinate space before measuring distance.
        let scale = 1. / radius;
        return length(point * scale - g.xy * scale);
    }
    return length(point - g.xy) / radius;
}
fn gradient_sample(p: vec2<f32>, kind: f32, g: vec4<f32>, ext: vec4<f32>, mask_target: bool) -> vec4<f32> { var t=0.; var valid=true; if(kind==1.) { let d=g.zw-g.xy; t=dot(p-g.xy,d)/max(dot(d,d),.0001); } else if(kind==2.) { t=radial_parameter(p, g, mask_target); } else if(kind==3.) { t=fract((atan2(p.y-g.y,p.x-g.x)-g.z)/6.2831853); } else if(kind==4.) { let r=conical(p,ext.yz,ext.w,g.xy,g.z); t=r.x; valid=r.y>0.; } else if(kind==5.) { let angle=sweep_angle(p - g.xy, ext.yz); let span=g.w-g.z; if(span>0.) { t=(angle-g.z)/span; } else { t=select(-1.,2.,angle>=g.z); } } if(kind!=3.) { valid=valid && !(ext.x==3. && (t<0. || t>1.)); t=tile(t,ext.x); } return select(vec4(0.),lookup(t),valid); }
// Skia's analytic rect coverage along one axis: a one-pixel ramp at each
// edge; an extent under one pixel is drawn one pixel wide at its centre with
// coverage scaled by the extent.
fn axis_coverage(c: f32, extent: f32, unit: f32) -> f32 { let lo=-c/unit; let hi=(extent-c)/unit; let w=hi-lo; if (w >= 1.) { return min(clamp(.5-lo,0.,1.),clamp(hi+.5,0.,1.)); } let m=(lo+hi)*.5; return w*min(clamp(1.-m,0.,1.),clamp(m+1.,0.,1.)); }
// At a single edge, the projection of a uniform pixel onto one axis
// is the sum of two uniform distributions. Its CDF gives the fraction
// below a threshold, including triangular tails for a rotated edge.
fn pixel_projection_cdf(threshold: f32, steps: vec2<f32>) -> f32 {
    let high = max(abs(steps.x), abs(steps.y));
    let low = min(abs(steps.x), abs(steps.y));
    if (low <= 1e-6) {
        return clamp(.5 + threshold / max(high, 1e-6), 0., 1.);
    }
    let x = threshold + (high + low) * .5;
    if (x <= 0.) { return 0.; }
    if (x >= high + low) { return 1.; }
    if (x < low) { return .5 * x * x / (high * low); }
    if (x <= high) { return (x - .5 * low) / high; }
    let tail = high + low - x;
    return 1. - .5 * tail * tail / (high * low);
}

fn clip_pixel_polygon(
    points: ptr<function, array<vec2<f32>, 8>>,
    count: u32,
    axis: u32,
    edge: f32,
    sign: f32,
) -> u32 {
    if (count == 0u) { return 0u; }
    var clipped: array<vec2<f32>, 8>;
    var used = 0u;
    var previous = (*points)[count - 1u];
    var previous_distance = (previous[axis] - edge) * sign;
    for (var index = 0u; index < count; index++) {
        let point = (*points)[index];
        let distance = (point[axis] - edge) * sign;
        // On-edge endpoints are already retained. Counting them as a
        // crossing would duplicate vertices and defeat the 8-point bound.
        if ((distance < 0. && previous_distance > 0.) ||
            (distance > 0. && previous_distance < 0.)) {
            let t = previous_distance / (previous_distance - distance);
            clipped[used] = mix(previous, point, t);
            used += 1u;
        }
        if (distance >= 0.) {
            clipped[used] = point;
            used += 1u;
        }
        previous = point;
        previous_distance = distance;
    }
    *points = clipped;
    return used;
}

fn affine_rectangle_coverage(local: vec2<f32>, size: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>) -> f32 {
    let radius = .5 * (abs(dx) + abs(dy));
    let above_min = local >= radius;
    let below_max = local <= size - radius;
    let along = vec2(above_min.x && below_max.x, above_min.y && below_max.y);
    if (all(along)) { return 1.; }
    if (any(local < -radius) || any(local > size + radius)) { return 0.; }
    if (along.x) {
        let steps = vec2(dx.y, dy.y);
        return pixel_projection_cdf(size.y - local.y, steps) - pixel_projection_cdf(-local.y, steps);
    }
    if (along.y) {
        let steps = vec2(dx.x, dy.x);
        return pixel_projection_cdf(size.x - local.x, steps) - pixel_projection_cdf(-local.x, steps);
    }

    // Where two edges cross a pixel their coverages are correlated.
    // Clip the four corners in pixel-relative coordinates and integrate the
    // clipped area, rather than multiplying two independent ramps.
    var polygon: array<vec2<f32>, 8>;
    polygon[0] = .5 * (-dx - dy);
    polygon[1] = .5 * ( dx - dy);
    polygon[2] = .5 * ( dx + dy);
    polygon[3] = .5 * (-dx + dy);
    var count = clip_pixel_polygon(&polygon, 4u, 0u, -local.x, 1.);
    count = clip_pixel_polygon(&polygon, count, 0u, size.x - local.x, -1.);
    count = clip_pixel_polygon(&polygon, count, 1u, -local.y, 1.);
    count = clip_pixel_polygon(&polygon, count, 1u, size.y - local.y, -1.);
    if (count < 3u) { return 0.; }
    var twice_area = 0.;
    var previous = polygon[count - 1u];
    for (var index = 0u; index < count; index++) {
        let point = polygon[index];
        twice_area += previous.x * point.y - previous.y * point.x;
        previous = point;
    }
    let pixel_area = abs(dx.x * dy.y - dx.y * dy.x);
    return clamp(.5 * abs(twice_area) / max(pixel_area, 1e-9), 0., 1.);
}

fn draw_color(i: Out) -> vec4<f32> { let size=i.options.zw; let width=i.options.y; let dx=dpdx(i.local); let dy=dpdy(i.local); let unit=max(length(abs(dx)+abs(dy))*.70710678,1e-4); let box_cov=axis_coverage(i.local.x,size.x,unit)*axis_coverage(i.local.y,size.y,unit); var edge=box_cov; if(width>0.) { let inner_size=max(size-vec2(2.*width),vec2(0.)); let inner_box=axis_coverage(i.local.x-width,inner_size.x,unit)*axis_coverage(i.local.y-width,inner_size.y,unit); edge=max(box_cov-inner_box,0.); }
  if (i.device_rect.z == 1.) {
    // Only used by translated fill rectangles. Fixed-function rasterizer
    // precision can move the interpolated local coordinate at the edge.
    // Compare the actual device-pixel center with the flat physical bounds.
    let p = i.position.xy - i.device_rect.xy;
    let coverage = axis_coverage(p.x, size.x, 1.) * axis_coverage(p.y, size.y, 1.);
    // The software reference encodes edge coverage with 256 steps, with
    // full coverage saturated at byte 255, before applying source alpha.
    edge = min(floor(coverage * 256. + 0.5), 255.) / 255.;
  }
  if (i.device_rect.z == 3.) {
    // Use the exact inverse of the submitted affine at the physical pixel
    // center. Rasterizer interpolation and derivatives can perturb small
    // corner coverages or disagree across the quad's triangle seam.
    let p = i.position.xy - i.device_rect.xy;
    let inverse_x = i.device_to_local.xy;
    let inverse_y = i.device_to_local.zw;
    let local = p.x * inverse_x + p.y * inverse_y;
    edge = affine_rectangle_coverage(local, size, inverse_x, inverse_y);
  }
  // Solid fills, the common case, never touch the gradient texture.
  var color=i.a;
  if (i.options.x > 0.) {
    // A translated gradient can use the actual device-pixel center,
    // avoiding interpolation error at exact hard stops and sweep seams.
    let sample = select(i.local, i.position.xy - i.device_rect.xy, i.device_rect.z == 2.);
    color = gradient_sample(sample, i.options.x, i.gradient, i.gradient_ext, i.hard > 1.);
    if (i.hard > 1.) {
        color = dither_gradient_rgb(color, i.position.xy);
    }
  }
  return vec4(color.rgb,color.a*select(edge,1.,i.hard>0.)); }

// Gradient instances carry every brush lane.
@vertex fn vs_main(@location(0) quad: vec2<f32>, @location(1) rect: vec4<f32>, @location(2) affine: vec4<f32>, @location(3) instance_translation: vec2<f32>, @location(4) extent: vec2<u32>, @location(5) radii: vec4<f32>, @location(6) a: vec4<f32>, @location(8) gradient: vec4<f32>, @location(9) options: vec4<f32>, @location(10) gradient_ext: vec4<f32>, @location(11) tag: vec2<u32>) -> Out {
    let slot = tag.x;
    let surface = vec4<f32>(vec2<f32>(extent + vec2(1u)), f32((tag.y >> 8u) & 127u), f32(tag.y & 255u));
    return vertex(quad, rect, affine, instance_translation, surface, radii, a, gradient, options, gradient_ext, slot); }
// Solid instances (`GpuSolidRRectInstance`) omit the gradient lanes, which a
// solid fill never reads; the fragment stage is shared.
@vertex fn vs_solid(@location(0) quad: vec2<f32>, @location(1) rect: vec4<f32>, @location(2) affine: vec4<f32>, @location(3) instance_translation: vec2<f32>, @location(4) extent: vec2<u32>, @location(5) radii: vec4<f32>, @location(6) a: vec4<f32>, @location(9) solid: vec3<f32>, @location(11) tag: vec2<u32>) -> Out {
    let slot = tag.x;
    let surface = vec4<f32>(vec2<f32>(extent + vec2(1u)), f32((tag.y >> 8u) & 127u), f32(tag.y & 255u));
    return vertex(quad, rect, affine, instance_translation, surface, radii, a, vec4(0.), vec4(0., solid), vec4(0.), slot); }
@fragment fn fs_main(input: Out) -> @location(0) vec4<f32> { return draw_color(input); }
