fn compose_image_sample(color: vec4<f32>, opacity: f32, coverage: f32) -> vec4<f32> {
    let alpha = color.a * opacity * coverage;
    let premultiplied = vec4<f32>(color.rgb * alpha, alpha);
    if (coverage < 1.) {
        return floor(premultiplied * 255. + 0.5) / 255.;
    }
    return premultiplied;
}

@fragment fn fs_main(input: Out) -> @location(0) vec4<f32> {
    return draw_color(input);
}
