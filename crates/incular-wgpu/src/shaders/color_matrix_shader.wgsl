struct Out { @builtin(position) position: vec4<f32>, @location(0) uv: vec2<f32> };
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;
@group(0) @binding(2) var<uniform> params: ColorFilterParams;
@vertex fn vs_main(@location(0) quad: vec2<f32>) -> Out {
  var out: Out;
  // Texture rows start at the top; clip-space Y increases upwards.
  out.position = vec4<f32>(quad.x * 2. - 1., 1. - quad.y * 2., 0., 1.);
  out.uv = quad;
  return out;
}
@fragment fn fs_main(input: Out) -> @location(0) vec4<f32> {
  let sample = textureSampleLevel(source, source_sampler, input.uv, 0.);
  let opacity = select(1., bitcast<f32>(params.stage.z), params.stage.w != 0u);
  let filtered = filter_color(sample * opacity, params);
  return vec4<f32>(filtered.rgb * filtered.a, filtered.a);
}
