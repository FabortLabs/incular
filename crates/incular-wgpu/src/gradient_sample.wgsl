// Both storage forms use filterable RGBA8, so the same texture binding
// and retained shared cache work for every gradient shape.
fn gradient_table_texel(index: u32, width: u32) -> vec4<f32> {
    return textureLoad(gradient_lut, vec2<i32>(i32(index % width), i32(index / width)), 0);
}

fn gradient_table_word(index: u32, width: u32) -> u32 {
    let bytes = vec4<u32>(round(gradient_table_texel(index, width) * 255.));
    return bytes.x | (bytes.y << 8u) | (bytes.z << 16u) | (bytes.w << 24u);
}

fn gradient_table_offset(index: u32, width: u32) -> f32 {
    return bitcast<f32>(gradient_table_word(2u * index + 1u, width));
}

fn sample_exact_gradient(t: f32, width: u32) -> vec4<f32> {
    let count = gradient_table_word(0u, width);
    if (t < gradient_table_offset(0u, width)) {
        return gradient_table_texel(2u, width);
    }
    // Upper bound on stop position. At a duplicate interior position,
    // pick its last color and do not interpolate across the discontinuity.
    var lo = 1u;
    var hi = count;
    while (lo < hi) {
        let mid = lo + (hi - lo) / 2u;
        if (gradient_table_offset(mid, width) <= t) {
            lo = mid + 1u;
        } else {
            hi = mid;
        }
    }
    let left = lo - 1u;
    let color = gradient_table_texel(2u * left + 2u, width);
    if (lo == count) {
        return color;
    }
    let a = gradient_table_offset(left, width);
    let b = gradient_table_offset(lo, width);
    return mix(color, gradient_table_texel(2u * lo + 2u, width), (t - a) / (b - a));
}

fn lookup(sample_t: f32) -> vec4<f32> {
    let dimensions = textureDimensions(gradient_lut, 0);
    if (dimensions.y > 1u) {
        // A clamped gradient can jump at 0 or 1. Keep the raw parameter
        // long enough to distinguish the exact endpoint from its outside.
        return sample_exact_gradient(sample_t, dimensions.x);
    }
    let t = clamp(sample_t, 0., 1.);
    // The smooth table bakes samples at i / (width - 1); use centers.
    let width = f32(dimensions.x);
    let u = (t * (width - 1.) + .5) / width;
    return textureSampleLevel(gradient_lut, gradient_sampler, vec2(u, .5), 0.);
}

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
