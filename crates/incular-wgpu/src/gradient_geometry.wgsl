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
fn gradient_parameter(
    p: vec2<f32>, kind: f32, g: vec4<f32>, ext: vec4<f32>, mesh_linear: bool,
) -> vec2<f32> {
    var t = 0.;
    var valid = true;
    if (kind == 1.) {
        let direction = g.zw - g.xy;
        let squared = dot(direction, direction);
        let projected = dot(p - g.xy, direction);
        if (mesh_linear) {
            // A short mesh gradient retains its interpolation range.
            t = 1.;
            if (squared > 1.1920929e-7) {
                t = projected / squared;
            }
        } else {
            t = projected / max(squared, .0001);
        }
    } else if (kind == 2.) {
        t = length(p - g.xy) / max(g.z, .0001);
    } else if (kind == 3.) {
        t = fract((atan2(p.y - g.y, p.x - g.x) - g.z) / 6.2831853);
    } else if (kind == 4.) {
        let solution = conical(p, ext.yz, ext.w, g.xy, g.z);
        t = solution.x;
        valid = solution.y > 0.;
    } else if (kind == 5.) {
        let angle = sweep_angle(p - g.xy, ext.yz);
        let span = g.w - g.z;
        if (span > 0.) {
            t = (angle - g.z) / span;
        } else {
            t = select(-1., 2., angle >= g.z);
        }
    }
    if (kind != 3.) {
        valid = valid && !(ext.x == 3. && (t < 0. || t > 1.));
        t = tile(t, ext.x);
    }
    return vec2(t, select(0., 1., valid));
}
