// Stencil mask for a rounded clip: fragments outside the rounded shape are
// discarded so the stencil follows the corners, not the bounding box.
struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) @interpolate(flat) radii: vec4<f32>,
    @location(2) @interpolate(flat) options: vec4<f32>,
    @location(3) @interpolate(flat) device_origin: vec2<f32>,
    @location(4) @interpolate(flat) device_to_local: vec4<f32>,
};

@vertex fn vs_main(
    @location(0) quad: vec2<f32>,
    @location(1) rect: vec4<f32>,
    @location(2) affine: vec4<f32>,
    @location(3) translation: vec2<f32>,
    @location(4) extent: vec2<u32>,
    @location(5) radii: vec4<f32>,
    @location(6) a: vec4<f32>,
    @location(8) gradient: vec4<f32>,
    @location(9) options: vec4<f32>,
    @location(10) gradient_ext: vec4<f32>,
) -> Out {
    let surface = vec2<f32>(extent + vec2(1u));
    var o: Out;
    let axis_x = affine.xy;
    let axis_y = affine.zw;
    let origin = axis_x * rect.x + axis_y * rect.y + translation.xy;
    let determinant = axis_x.x * axis_y.y - axis_x.y * axis_y.x;
    let products = abs(axis_x.x * axis_y.y) + abs(axis_x.y * axis_y.x);
    var q = quad * rect.zw;
    o.device_to_local = vec4(0.);
    o.options = options;
    if (all(radii == vec4(0.)) && (axis_x.y != 0. || axis_y.x != 0.) &&
        abs(determinant) >= 1e-6 * max(products, 1.)) {
        let inverse = vec4(axis_y.y, -axis_x.y, -axis_y.x, axis_x.x) / determinant;
        // Leave a conservative one-device-pixel margin so hardware
        // edge snapping cannot discard a valid center before the test.
        let pad = abs(inverse.xy) + abs(inverse.zw);
        q = quad * (rect.zw + 2. * pad) - pad;
        o.device_to_local = inverse;
        o.options = vec4(options.xy, rect.zw);
    }
    let local = rect.xy + q;
    let p = axis_x * local.x + axis_y * local.y + translation.xy;
    o.position = vec4(p.x / surface.x * 2. - 1., 1. - p.y / surface.y * 2., 0., 1.);
    o.local = quad * options.zw;
    o.radii = radii;
    o.device_origin = origin;
    return o;
}
fn radius_at(p: vec2<f32>, size: vec2<f32>, r: vec4<f32>) -> f32 { if (p.y < size.y*.5) { if (p.x < size.x*.5) { return r.x; } return r.y; } if (p.x >= size.x*.5) { return r.z; } return r.w; }
fn rounded_distance(p: vec2<f32>, size: vec2<f32>, r: vec4<f32>) -> f32 { let q=p-size*.5; let radius=radius_at(p,size,r); let d=abs(q)-(size*.5-vec2(radius)); return length(max(d,vec2(0.)))+min(max(d.x,d.y),0.)-radius; }
@fragment fn fs_main(i: Out) -> @location(0) vec4<f32> {
    if (any(i.device_to_local != vec4(0.))) {
        let p = i.position.xy - i.device_origin;
        let local = p.x * i.device_to_local.xy + p.y * i.device_to_local.zw;
        if (any(local < vec2(0.)) || any(local >= i.options.zw)) { discard; }
    } else if (rounded_distance(i.local, i.options.zw, i.radii) > 0.) {
        discard;
    }
    return vec4<f32>(0.);
}
