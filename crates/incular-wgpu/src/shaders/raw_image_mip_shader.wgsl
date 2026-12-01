// Mip copies store encoded-space premultiplied RGBA, as Flutter's raster
// image filtering does. The ordinary image upload remains straight alpha.
@group(0) @binding(0) var source: texture_2d<f32>;

@vertex fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let corners = array<vec2<f32>, 3>(vec2<f32>(-1., -1.), vec2<f32>(3., -1.), vec2<f32>(-1., 3.));
    return vec4<f32>(corners[index], 0., 1.);
}

@fragment fn fs_base(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = textureLoad(source, vec2<i32>(position.xy), 0);
    return vec4<f32>(pixel.rgb * pixel.a, pixel.a);
}

fn tap_count(extent: i32) -> i32 {
    return select(2 + extent % 2, 1, extent == 1);
}

fn tap_weight(count: i32, index: i32) -> f32 {
    if count <= 2 {
        return 1. / f32(count);
    }
    return select(0.25, 0.5, index == 1);
}

@fragment fn fs_mip(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let dimensions = vec2<i32>(textureDimensions(source, 0));
    let last = dimensions - vec2<i32>(1);
    let origin = vec2<i32>(position.xy) * 2;
    let taps = vec2<i32>(tap_count(dimensions.x), tap_count(dimensions.y));
    var sum = vec4<f32>(0.);
    for (var y = 0; y < taps.y; y += 1) {
        let wy = tap_weight(taps.y, y);
        for (var x = 0; x < taps.x; x += 1) {
            let wx = tap_weight(taps.x, x);
            sum += textureLoad(source, min(origin + vec2<i32>(x, y), last), 0) * wx * wy;
        }
    }
    // Match the pinned raster's integer mip averages on a new UNorm level.
    return floor(clamp(sum, vec4<f32>(0.), vec4<f32>(1.)) * 255. + vec4<f32>(0.00001)) / 255.;
}
