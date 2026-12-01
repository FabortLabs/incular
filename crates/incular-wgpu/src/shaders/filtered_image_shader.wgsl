@group(0) @binding(2) var<uniform> filter_params: ColorFilterParams;

fn compose_image_sample(color: vec4<f32>, opacity: f32, coverage: f32) -> vec4<f32> {
    // Color filtering only sees the paint's alpha, not the geometry or an
    // enclosing opacity layer. Coverage is always outside the filter.
    let alpha = color.a * opacity;
    let filtered = filter_color(vec4<f32>(color.rgb * alpha, alpha), filter_params);
    let enclosing_opacity = bitcast<f32>(filter_params.stage.z);
    return vec4<f32>(filtered.rgb, filtered.a * enclosing_opacity * coverage);
}

@fragment fn fs_main(input: Out) -> @location(0) vec4<f32> {
    return draw_color(input);
}
