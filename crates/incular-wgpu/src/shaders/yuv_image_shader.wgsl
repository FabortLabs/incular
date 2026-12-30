// A YUV frame, from planes it is stored in. `sampling.y` of its draws is
// `YuvCode`: how the planes hold the samples, and which conversion applies.
@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(2) var<uniform> filter_params: ColorFilterParams;
@group(0) @binding(3) var chroma: texture_2d<f32>;
@group(0) @binding(4) var second_chroma: texture_2d<f32>;
// Three rows of `(y, u, v, 1)` weights per conversion.
@group(0) @binding(5) var<uniform> conversions: array<vec4<f32>, 36>;

fn premultiplied_texel(texel: vec4<f32>, _unused: f32) -> vec4<f32> {
    return vec4<f32>(texel.rgb, 1.);
}

fn read_image(input: Out, uv: vec2<f32>) -> vec4<f32> {
    var luma: vec4<f32>;
    if input.sampling.x > 0.5 {
        // Chroma has less detail than any filter could keep.
        luma = cubic_image(input, uv);
    } else {
        luma = basic_image(input, uv, image);
    }
    // Of an odd size, the last color sample covers pixels past the edge.
    let size = textureDimensions(image, 0);
    let pairs = textureDimensions(chroma, 0);
    let covered = pairs * ((size + pairs - vec2<u32>(1u)) / pairs);
    let scale = vec2<f32>(size) / vec2<f32>(covered);
    var color = input;
    // A crop through the pixels of a color sample keeps all of it.
    let crop = input.source_uv * scale.xyxy * vec2<f32>(pairs).xyxy;
    color.source_uv = vec4<f32>(floor(crop.xy + 0.01), ceil(crop.zw - 0.01))
        / vec2<f32>(pairs).xyxy;
    let color_uv = uv * scale;
    let first = basic_image(color, color_uv, chroma);
    let code = u32(input.sampling.y);
    let packing = code / 32u;
    var yuv = vec3<f32>(luma.r, first.rg);
    if packing == 1u {
        yuv = vec3<f32>(luma.r, first.gr);
    } else if packing == 2u {
        yuv = vec3<f32>(luma.r, first.r, basic_image(color, color_uv, second_chroma).r);
    } else if packing == 3u {
        yuv = vec3<f32>(luma.r, first.ga);
    } else if packing == 4u {
        yuv = vec3<f32>(luma.g, first.rb);
    }
    let row = (code % 32u) * 3u;
    let sample = vec4<f32>(yuv, 1.);
    let rgb = vec3<f32>(
        dot(conversions[row], sample),
        dot(conversions[row + 1u], sample),
        dot(conversions[row + 2u], sample),
    );
    return vec4<f32>(clamp(rgb, vec3<f32>(0.), vec3<f32>(1.)), 1.);
}

fn compose_image_sample(color: vec4<f32>, opacity: f32, coverage: f32) -> vec4<f32> {
    // Set in the parameters of draws without a filter.
    if filter_params.stage.w != 0u {
        let alpha = opacity * coverage;
        let premultiplied = vec4<f32>(color.rgb * alpha, alpha);
        if coverage < 1. {
            return floor(premultiplied * 255. + 0.5) / 255.;
        }
        return premultiplied;
    }
    let filtered = filter_color(vec4<f32>(color.rgb * opacity, opacity), filter_params);
    let enclosing_opacity = bitcast<f32>(filter_params.stage.z);
    let alpha = filtered.a * enclosing_opacity * coverage;
    return vec4<f32>(filtered.rgb * alpha, alpha);
}

@fragment fn fs_main(input: Out) -> @location(0) vec4<f32> {
    return draw_color(input);
}
