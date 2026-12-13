// Match the 8×8 ordered gradient phase at the physical sample. Round
// premultiplied RGB toward neighboring destination bytes without changing
// alpha; geometry and soft clips weight alpha independently afterward.
fn dither_gradient_rgb(color: vec4<f32>, point: vec2<f32>) -> vec4<f32> {
    if (color.a == 0.) { return color; }
    let x = u32(point.x);
    let y = u32(point.y) ^ x;
    let rank = ((y & 1u) << 5u) | ((x & 1u) << 4u) |
        ((y & 2u) << 2u) | ((x & 2u) << 1u) |
        ((y & 4u) >> 1u) | ((x & 4u) >> 2u);
    let adjustment = (f32(rank) - 31.5) / (64. * 255.);
    let premul = clamp(color.rgb * color.a + adjustment, vec3(0.), vec3(color.a));
    return vec4(premul / color.a, color.a);
}
