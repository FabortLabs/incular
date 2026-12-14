// Match working_rgba's correctly rounded byte / 255, including halfway
// alpha products. A single reciprocal multiply (including hardware UNORM
// fetch on some drivers) is one ULP high for many channels. The high term
// below is exact: byte * 65793 fits in 24 bits. Keep the residual separate.
fn path_color(channels: vec4<u32>) -> vec4<f32> {
    let high = vec4<f32>(channels * 65793u) * (1. / 16777216.);
    let low = vec4<f32>(channels) * (1. / (255. * 16777216.));
    return high + low;
}
