struct ImageColorParams {
    paint: ColorFilterParams,
    atlas_color: vec4<f32>,
};
@group(0) @binding(2) var<uniform> filter_params: ImageColorParams;

fn compose_image_sample(color: vec4<f32>, opacity: f32, coverage: f32) -> vec4<f32> {
    // Color filtering only sees the paint's alpha, not the geometry or an
    // enclosing opacity layer. Coverage is always outside the filter.
    let alpha = color.a * opacity;
    var source = vec4<f32>(color.rgb * alpha, alpha);
    if (filter_params.paint.stage.w != 0u) {
        let texel = vec4<f32>(color.rgb * color.a, color.a);
        source = blend(filter_params.paint.stage.w - 1u, texel, filter_params.atlas_color) * opacity;
    }
    let filtered = filter_color(source, filter_params.paint);
    let enclosing_opacity = bitcast<f32>(filter_params.paint.stage.z);
    let output_alpha = filtered.a * enclosing_opacity * coverage;
    let premultiplied = vec4<f32>(filtered.rgb * output_alpha, output_alpha);
    if (filter_params.paint.stage.w != 0u) {
        // Rasterize atlas blend results to the destination byte grid before source-over.
        return floor(premultiplied * 255. + 0.5) / 255.;
    }
    return premultiplied;
}

@fragment fn fs_main(input: Out) -> @location(0) vec4<f32> {
    return draw_color(input);
}
