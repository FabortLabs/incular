@group(0) @binding(2) var<uniform> path_filter_params: ColorFilterParams;

fn filter_path_source(color: vec4<f32>) -> vec4<f32> {
    return filter_color(vec4<f32>(color.rgb * color.a, color.a), path_filter_params);
}
