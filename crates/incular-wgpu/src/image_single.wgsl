@group(0) @binding(0) var image: texture_2d<f32>;

// What a texel's alpha means, in `sampling.y` of draws that need no mip level
// there: 0 for straight colors, 1 for premultiplied ones, 2 for an opaque
// texture whose alpha channel holds anything.
fn premultiplied_texel(rgba: vec4<f32>, alpha_kind: f32) -> vec4<f32> {
    if alpha_kind > 1.5 {
        return vec4<f32>(rgba.rgb, 1.);
    }
    return select(vec4<f32>(rgba.rgb * rgba.a, rgba.a), rgba, alpha_kind > 0.5);
}

fn straight_texel(rgba: vec4<f32>, alpha_kind: f32) -> vec4<f32> {
    if alpha_kind > 1.5 {
        return vec4<f32>(rgba.rgb, 1.);
    }
    if alpha_kind > 0.5 {
        // Not clamped: a premultiplied color above its alpha adds light.
        return select(vec4<f32>(0.), vec4<f32>(rgba.rgb / max(rgba.a, 1e-6), rgba.a), rgba.a > 0.);
    }
    return rgba;
}

fn cubic_image(input: Out, uv: vec2<f32>) -> vec4<f32> {
    let dimensions = textureDimensions(image, 0);
    let centred = uv * vec2<f32>(dimensions) - vec2<f32>(0.5);
    let origin = vec2<i32>(floor(centred));
    var first = vec2<i32>(0);
    var last = vec2<i32>(dimensions) - vec2<i32>(1);
    if (input.options & 1u) != 0u {
        first = vec2<i32>(floor(input.source_uv.xy * vec2<f32>(dimensions) + 0.5));
        last = vec2<i32>(floor(input.source_uv.zw * vec2<f32>(dimensions) + 0.5)) - vec2<i32>(1);
    }
    var sum = vec4<f32>(0.);
    for (var y = -1; y <= 2; y += 1) {
        let wy = mitchell(centred.y - f32(origin.y + y));
        for (var x = -1; x <= 2; x += 1) {
            let p = origin + vec2<i32>(x, y);
            let wx = mitchell(centred.x - f32(p.x));
            let rgba = textureLoad(image, clamp(p, first, last), 0);
            // CPU images use straight alpha, but resampling must not pull
            // color out of transparent pixels. Blend the taps premultiplied
            // and return straight color for the image pipeline's blend state.
            sum += premultiplied_texel(rgba, input.sampling.y) * wx * wy;
        }
    }
    let alpha = clamp(sum.a, 0., 1.);
    if (alpha == 0.) {
        return vec4<f32>(0.);
    }
    return vec4<f32>(clamp(sum.rgb, vec3<f32>(0.), vec3<f32>(alpha)) / alpha, alpha);
}

fn linear_tap(coord: vec2<i32>, level: i32, straight_source: bool) -> vec4<f32> {
    let rgba = textureLoad(image, coord, level);
    return select(rgba, vec4<f32>(rgba.rgb * rgba.a, rgba.a), straight_source);
}

fn bilinear_mip(uv: vec2<f32>, level: i32, straight_source: bool) -> vec4<f32> {
    let size = textureDimensions(image, level);
    let centered = uv * vec2<f32>(size) - vec2<f32>(0.5);
    let origin = vec2<i32>(floor(centered));
    let last = vec2<i32>(size) - vec2<i32>(1);
    let a = clamp(origin, vec2<i32>(0), last);
    let b = clamp(origin + vec2<i32>(1), vec2<i32>(0), last);
    let t = fract(centered);
    return mix(
        mix(linear_tap(a, level, straight_source), linear_tap(vec2<i32>(b.x, a.y), level, straight_source), t.x),
        mix(linear_tap(vec2<i32>(a.x, b.y), level, straight_source), linear_tap(b, level, straight_source), t.x),
        t.y,
    );
}

fn mipmapped_image(uv: vec2<f32>, lod: f32) -> vec4<f32> {
    // This path uses the full mip chain of the decoded image. WebGL2
    // cannot query the level count, so derive it from the base size.
    let base = textureDimensions(image, 0);
    let last = i32(floor(log2(f32(max(base.x, base.y)))));
    let lower = min(i32(floor(lod)), last);
    let upper = min(lower + 1, last);
    var sum = bilinear_mip(uv, lower, false);
    let fraction = fract(lod);
    if lower != upper && fraction != 0. {
        sum = mix(sum, bilinear_mip(uv, upper, false), fraction);
    }
    if sum.a > 0. {
        // Flutter's raster stores the filtered sample as 8-bit with
        // round-half-up on exact integer ties. Interpolated UVs land a hair
        // off the texel midpoint, so treat values within 1/1000 of a step
        // below a half as the tie they are.
        let straight = vec4<f32>(sum.rgb / sum.a, sum.a);
        return floor(clamp(straight, vec4<f32>(0.), vec4<f32>(1.)) * 255. + vec4<f32>(0.501)) / 255.;
    }
    return vec4<f32>(0.);
}

fn read_image(input: Out, uv: vec2<f32>) -> vec4<f32> {
    var color: vec4<f32>;
    if input.sampling.x == 3. {
        let sample = bilinear_mip(uv, 0, true);
        color = vec4<f32>(0.);
        if sample.a > 0. {
            color = vec4<f32>(sample.rgb / sample.a, sample.a);
        }
    } else if input.sampling.x > 1.5 {
        // Interpolate in float across the two UNorm levels. Native
        // trilinear samplers can round each bilinear result first.
        color = mipmapped_image(uv, input.sampling.y);
    } else if input.sampling.x > 0.5 {
        color = cubic_image(input, uv);
    } else {
        color = basic_image(input, uv, image);
        // Icon strips below -1 keep a row there instead.
        if input.sampling.x >= -1. {
            color = straight_texel(color, input.sampling.y);
        }
    }
    return color;
}
