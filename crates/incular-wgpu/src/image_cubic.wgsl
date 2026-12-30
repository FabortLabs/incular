// Mitchell filtering of `image`. The including shader says with
// `premultiplied_texel` what a texel means.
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
