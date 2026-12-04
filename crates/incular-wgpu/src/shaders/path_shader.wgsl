
// Per-instance values are passed flat; only `local` and `coverage` vary
// across the mesh.
struct Out { @builtin(position) position: vec4<f32>, @location(0) local: vec3<f32>, @location(1) @interpolate(flat) color: vec4<f32>, @location(2) @interpolate(flat) gradient: vec4<f32>, @location(3) @interpolate(flat) options: vec4<f32>, @location(4) @interpolate(flat) gradient_ext: vec4<f32>, @location(5) @interpolate(linear) coverage: f32, @location(6) @interpolate(flat) device_mapping: vec3<f32>, @location(7) @interpolate(flat) inverse_linear: vec4<f32> };
@group(0) @binding(0) var gradient_lut: texture_2d<f32>;
@group(0) @binding(1) var gradient_sampler: sampler;
@vertex fn vs_main(@location(0) local: vec2<f32>, @location(1) affine: vec4<f32>, @location(2) translation: vec4<f32>, @location(3) surface: vec4<f32>, @location(4) color: vec4<f32>, @location(5) gradient: vec4<f32>, @location(6) options: vec4<f32>, @location(7) gradient_ext: vec4<f32>, @location(8) extrude: vec2<f32>, @location(9) coverage: f32) -> Out {
  var out: Out;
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
  var physical = numerator + reach * (0.5 / scale);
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
fn gradient_sample(p: vec2<f32>, kind: f32, g: vec4<f32>, ext: vec4<f32>) -> vec4<f32> { var t=0.; var valid=true; if(kind==1.) { let d=g.zw-g.xy; t=dot(p-g.xy,d)/max(dot(d,d),.0001); } else if(kind==2.) { t=length(p-g.xy)/max(g.z,.0001); } else if(kind==3.) { t=fract((atan2(p.y-g.y,p.x-g.x)-g.z)/6.2831853); } else if(kind==4.) { let r=conical(p,ext.yz,ext.w,g.xy,g.z); t=r.x; valid=r.y>0.; } else if(kind==5.) { let angle=sweep_angle(p - g.xy, ext.yz); let span=g.w-g.z; if(span>0.) { t=(angle-g.z)/span; } else { t=select(-1.,2.,angle>=g.z); } } if(kind!=3.) { valid=valid && !(ext.x==3. && (t<0. || t>1.)); t=tile(t,ext.x); } return select(vec4(0.),lookup(t),valid); }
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
