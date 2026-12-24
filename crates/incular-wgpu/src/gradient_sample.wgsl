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
    // The smooth table holds samples at i / (width - 1). Blend them here: a
    // GPU filters textures in steps of 1/256, which shows as wrong bytes.
    let last = dimensions.x - 1u;
    let position = clamp(sample_t, 0., 1.) * f32(last);
    let left = min(u32(position), last - min(last, 1u));
    return mix(
        gradient_table_texel(left, dimensions.x),
        gradient_table_texel(min(left + 1u, last), dimensions.x),
        position - f32(left),
    );
}
