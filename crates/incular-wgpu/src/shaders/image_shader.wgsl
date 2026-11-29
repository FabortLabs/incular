struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) opacity: f32,
    @location(2) @interpolate(flat) source_uv: vec4<f32>,
    @location(3) @interpolate(flat) clamp_to_source: f32,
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
    return out;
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
    let color = textureSample(image, image_sampler, uv);
    return vec4<f32>(color.rgb, color.a * input.opacity);
}

@fragment fn fs_main(input: Out) -> @location(0) vec4<f32> {
    return draw_color(input);
}
