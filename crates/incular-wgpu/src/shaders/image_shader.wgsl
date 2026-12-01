struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) opacity: f32,
    @location(2) @interpolate(flat) source_uv: vec4<f32>,
    @location(3) @interpolate(flat) clamp_to_source: f32,
    @location(4) @interpolate(flat) sampling: vec2<f32>,
};
@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var image_sampler: sampler;
@vertex fn vs_main(
    @location(0) quad: vec2<f32>,
    @location(1) rect: vec4<f32>,
    @location(2) affine: vec4<f32>,
    @location(3) translation: vec4<f32>,
    @location(4) surface: vec4<f32>,
    @location(5) uv: vec4<f32>,
) -> Out {
    var out: Out;
    let local = rect.xy + quad * rect.zw;
    let p = vec2<f32>(
        affine.x * local.x + affine.z * local.y + translation.x,
        affine.y * local.x + affine.w * local.y + translation.y,
    );
    out.position = vec4<f32>(p.x / surface.x * 2. - 1., 1. - p.y / surface.y * 2., 0., 1.);
    out.uv = uv.xy + quad * (uv.zw - uv.xy);
    out.opacity = 1. - surface.z;
    out.source_uv = uv;
    out.clamp_to_source = surface.w;
    out.sampling = translation.zw;
    return out;
}

fn cubic_image(uv: vec2<f32>) -> vec4<f32> {
    let dimensions = textureDimensions(image, 0);
    let centred = uv * vec2<f32>(dimensions) - vec2<f32>(0.5);
    let origin = vec2<i32>(floor(centred));
    let last = vec2<i32>(dimensions) - vec2<i32>(1);
    var sum = vec4<f32>(0.);
    for (var y = -1; y <= 2; y += 1) {
        let wy = mitchell(centred.y - f32(origin.y + y));
        for (var x = -1; x <= 2; x += 1) {
            let p = origin + vec2<i32>(x, y);
            let wx = mitchell(centred.x - f32(p.x));
            let rgba = textureLoad(image, clamp(p, vec2<i32>(0), last), 0);
            // CPU images use straight alpha, but resampling must not pull
            // color out of transparent pixels. Blend the taps premultiplied
            // and return straight color for the image pipeline's blend state.
            sum += vec4<f32>(rgba.rgb * rgba.a, rgba.a) * wx * wy;
        }
    }
    let alpha = clamp(sum.a, 0., 1.);
    if (alpha == 0.) {
        return vec4<f32>(0.);
    }
    return vec4<f32>(clamp(sum.rgb, vec3<f32>(0.), vec3<f32>(alpha)) / alpha, alpha);
}

fn bilinear_mip(uv: vec2<f32>, level: i32) -> vec4<f32> {
    let size = textureDimensions(image, level);
    let centered = uv * vec2<f32>(size) - vec2<f32>(0.5);
    let origin = vec2<i32>(floor(centered));
    let last = vec2<i32>(size) - vec2<i32>(1);
    let a = clamp(origin, vec2<i32>(0), last);
    let b = clamp(origin + vec2<i32>(1), vec2<i32>(0), last);
    let t = fract(centered);
    return mix(
        mix(textureLoad(image, a, level), textureLoad(image, vec2<i32>(b.x, a.y), level), t.x),
        mix(textureLoad(image, vec2<i32>(a.x, b.y), level), textureLoad(image, b, level), t.x),
        t.y,
    );
}

fn mipmapped_image(uv: vec2<f32>, lod: f32) -> vec4<f32> {
    let last = i32(textureNumLevels(image)) - 1;
    let lower = min(i32(floor(lod)), last);
    let upper = min(lower + 1, last);
    var sum = bilinear_mip(uv, lower);
    let fraction = fract(lod);
    if lower != upper && fraction != 0. {
        sum = mix(sum, bilinear_mip(uv, upper), fraction);
    }
    if sum.a > 0. {
        return vec4<f32>(sum.rgb / sum.a, sum.a);
    }
    return vec4<f32>(0.);
}

// Samples work in the encoded color space. Scaling straight alpha by the
// folded opacity has the same source-over result as an isolated layer.
fn draw_color(input: Out) -> vec4<f32> {
    var uv = input.uv;
    if input.clamp_to_source > 0. {
        let texel = 1. / vec2<f32>(textureDimensions(image, 0));
        let inset = min(0.5 * texel, 0.5 * (input.source_uv.zw - input.source_uv.xy));
        uv = clamp(uv, input.source_uv.xy + inset, input.source_uv.zw - inset);
    }
    var color: vec4<f32>;
    if input.sampling.x > 1.5 {
        // Interpolate in float across the two UNorm levels. Native
        // trilinear samplers can round each bilinear result first.
        color = mipmapped_image(uv, input.sampling.y);
    } else if input.sampling.x > 0.5 {
        color = cubic_image(uv);
    } else {
        color = textureSampleLevel(image, image_sampler, uv, 0.);
    }
    return vec4<f32>(color.rgb, color.a * input.opacity);
}

@fragment fn fs_main(input: Out) -> @location(0) vec4<f32> {
    return draw_color(input);
}
