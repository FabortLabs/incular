
struct Out { @builtin(position) position: vec4<f32>, @location(0) @interpolate(flat) color: vec4<f32> };
@vertex fn vs_main(@location(0) quad: vec2<f32>, @location(1) rect: vec4<f32>, @location(2) color: vec4<f32>) -> Out {
  var out: Out;
  out.position = vec4<f32>(rect.xy + quad * rect.zw, 0., 1.);
  // Match the compositor's UNORM8 source bytes before the blend unit
  // can round the source-alpha product at implementation precision.
  out.color = vec4<f32>(round(color.rgb * color.a * 255.) / 255., color.a);
  return out;
}
fn draw_color(input: Out) -> vec4<f32> { return input.color; }

@fragment fn fs_main(input: Out) -> @location(0) vec4<f32> { return draw_color(input); }
