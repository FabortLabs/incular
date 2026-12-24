
// Everything but `local` is constant across an instance's quad, so it is
// passed flat: no per-fragment interpolation, and the exact instance value.
struct Out { @builtin(position) position: vec4<f32>, @location(0) local: vec2<f32>, @location(1) @interpolate(flat) radii: vec4<f32>, @location(2) @interpolate(flat) a: vec4<f32>, @location(3) @interpolate(flat) gradient: vec4<f32>, @location(4) @interpolate(flat) options: vec4<f32>, @location(5) @interpolate(flat) gradient_ext: vec4<f32>, @location(6) @interpolate(flat) device_rect: vec3<f32> };
@group(0) @binding(0) var gradient_lut: texture_2d<f32>;
@group(0) @binding(1) var gradient_sampler: sampler;
// The quad grows one device unit past the shape so the outer half of the
// one-pixel analytic edge ramp is rasterized (Skia's analytic rect/rrect AA).
fn vertex(quad: vec2<f32>, rect: vec4<f32>, recorded_axes: vec4<f32>, instance_translation: vec2<f32>, surface: vec4<f32>, radii: vec4<f32>, a: vec4<f32>, gradient: vec4<f32>, options: vec4<f32>, gradient_ext: vec4<f32>, slot: u32) -> Out { var o: Out;
  let motion = slot_motion(slot);
  let affine = slot_axes(motion, recorded_axes);
  let translation = slot_origin(motion, instance_translation);
  let device=options.zw; let per_unit=select(vec2(0.),rect.zw/max(device,vec2(1e-6)),device>vec2(0.)); let q=quad*(device+vec2(2.))-vec2(1.); let local=rect.xy+q*per_unit; let p=vec2<f32>(affine.x*local.x+affine.z*local.y+translation.x,affine.y*local.x+affine.w*local.y+translation.y); o.position=vec4(p.x/surface.x*2.-1.,1.-p.y/surface.y*2.,0.,1.); o.local=q; o.radii=radii; o.a=a; o.gradient=gradient; o.options=options; o.gradient_ext=gradient_ext;
    let origin = vec2(affine.x*rect.x+affine.z*rect.y, affine.y*rect.x+affine.w*rect.y) + translation.xy;
    o.device_rect = vec3(origin, surface.w);
    return o;
}
fn radius_at(p: vec2<f32>, size: vec2<f32>, r: vec4<f32>) -> f32 { if (p.y < size.y*.5) { if (p.x < size.x*.5) { return r.x; } return r.y; } if (p.x >= size.x*.5) { return r.z; } return r.w; }
fn rounded_distance(p: vec2<f32>, size: vec2<f32>, r: vec4<f32>) -> f32 { let q=p-size*.5; let radius=radius_at(p,size,r); let d=abs(q)-(size*.5-vec2(radius)); return length(max(d,vec2(0.)))+min(max(d.x,d.y),0.)-radius; }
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
// How much `rounded_distance` grows over a device pixel along the normal of the
// outer contour, which both edges of a concentric stroke use. The slope of the
// distance itself, taken from a neighboring pixel, is wrong in a corner of a
// pixel or two and depends on the driver. `local` is linear, so its is exact.
fn normal_pixel_size(p: vec2<f32>, size: vec2<f32>, r: vec4<f32>) -> f32 {
    let q = p - size * .5;
    let d = abs(q) - (size * .5 - vec2(radius_at(p, size, r)));
    let corner = max(d, vec2(0.));
    let side = select(vec2(0., 1.), vec2(1., 0.), d.x > d.y);
    let normal = select(side, corner, all(corner > vec2(0.))) * select(vec2(-1.), vec2(1.), q >= vec2(0.));
    let slope = vec2(dot(normal, dpdx(p)), dot(normal, dpdy(p)));
    return max(length(slope) / length(normal), 1e-4);
}
fn ring_coverage(outer: f32, inner: f32) -> f32 {
    let width = max(inner - outer, 0.);
    if (width < 1.) {
        // Both antialiased edges describe the same band. Multiplying their
        // ramps would still leave a visible outline as the width tends to
        // zero. Spread the subpixel band around its center, scaled by width.
        return width * clamp(1. - abs((inner + outer) * .5), 0., 1.);
    }
    return min(clamp(.5 - outer, 0., 1.), clamp(.5 + inner, 0., 1.));
}
// Skia's analytic rect coverage along one axis: a one-pixel ramp at each
// edge; an extent under one pixel is drawn one pixel wide at its centre with
// coverage scaled by the extent.
fn axis_coverage(c: f32, extent: f32, unit: f32) -> f32 { let lo=-c/unit; let hi=(extent-c)/unit; let w=hi-lo; if (w >= 1.) { return min(clamp(.5-lo,0.,1.),clamp(hi+.5,0.,1.)); } let m=(lo+hi)*.5; return w*min(clamp(1.-m,0.,1.),clamp(m+1.,0.,1.)); }
fn draw_color(i: Out) -> vec4<f32> {
    let size = i.options.zw;
    let width = i.options.y;
    let unit = max(length(fwidth(i.local)) * .70710678, 1e-4);
    let square = all(i.radii == vec4(0.));
    let box_cov = axis_coverage(i.local.x, size.x, unit) *
        axis_coverage(i.local.y, size.y, unit);
    let inner_size = max(size - vec2(2. * width), vec2(0.));
    let inner_box = axis_coverage(i.local.x - width, inner_size.x, unit) *
        axis_coverage(i.local.y - width, inner_size.y, unit);

    let outer_d = rounded_distance(i.local, size, i.radii);
    let normal_unit = normal_pixel_size(i.local, size, i.radii);
    let outer = outer_d / normal_unit;
    var edge = clamp(.5 - outer, 0., 1.);
    if (width > 0. && all(inner_size > vec2(0.))) {
        let inner_d = rounded_distance(
            i.local - vec2(width), inner_size, max(i.radii - vec4(width), vec4(0.))
        );
        edge = ring_coverage(outer, inner_d / normal_unit);
    }
    if (square) {
        edge = select(box_cov, max(box_cov - inner_box, 0.), width > 0.);
    }

    // Solid fills, the common case, never touch the gradient texture.
    var color = i.a;
    if (i.options.x > 0.) {
        let sample = select(i.local, i.position.xy - i.device_rect.xy, i.device_rect.z == 2.);
        color = gradient_sample(sample, i.options.x, i.gradient, i.gradient_ext);
    }
    return vec4(color.rgb, color.a * edge);
}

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
