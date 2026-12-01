fn compose_image_sample(color: vec4<f32>, opacity: f32, coverage: f32) -> vec4<f32> {
    return vec4<f32>(color.rgb, color.a * opacity * coverage);
}

@fragment fn fs_main(input: Out) -> @location(0) vec4<f32> {
    return draw_color(input);
}
