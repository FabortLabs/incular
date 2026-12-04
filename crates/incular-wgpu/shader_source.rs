//! Final shader source assembly, shared by the build and embedded-IR test.

pub fn with_shared_functions(name: &str, base: String) -> String {
    let shared = match name {
        "blend_shader" => include_str!("src/artistic_blend.wgsl"),
        "vertex_mesh_shader" => {
            return format!(
                "{base}\n{}\n{}\n{}\n{}\n{}",
                include_str!("src/artistic_blend.wgsl"),
                include_str!("src/color_filter_math.wgsl"),
                include_str!("src/gradient_sample.wgsl"),
                include_str!("src/gradient_dither.wgsl"),
                include_str!("src/gradient_geometry.wgsl"),
            );
        }
        "color_matrix_shader" => {
            return format!(
                "{base}\n{}\n{}",
                include_str!("src/artistic_blend.wgsl"),
                include_str!("src/color_filter_math.wgsl")
            );
        }
        "composite_shader" => include_str!("src/clip_math.wgsl"),
        "filtered_path_shader" => {
            let common = include_str!("src/shaders/path_shader.wgsl");
            let identity = "fn filter_path_source(color: vec4<f32>) -> vec4<f32> { return color; }";
            let (before, after) = common.split_once(identity).expect("path filter hook");
            let output = "fn filter_path_output(color: vec4<f32>, coverage: f32) -> vec4<f32> { return vec4(color.rgb, color.a * coverage); }";
            let (before_output, after_output) = after.split_once(output).expect("path output hook");
            let raw = "fn filter_path_coverage_is_raw() -> bool { return false; }";
            let (before_raw, end) = after_output.split_once(raw).expect("path coverage hook");
            return format!(
                "{before}\n{base}\n{before_output}\n{before_raw}\n{end}\n{}\n{}\n{}\n{}\n{}",
                include_str!("src/gradient_sample.wgsl"),
                include_str!("src/gradient_dither.wgsl"),
                include_str!("src/artistic_blend.wgsl"),
                include_str!("src/color_filter_math.wgsl"),
                include_str!("src/gradient_geometry.wgsl"),
            );
        }
        "path_shader" => {
            return format!(
                "{base}\n{}\n{}\n{}",
                include_str!("src/gradient_sample.wgsl"),
                include_str!("src/gradient_dither.wgsl"),
                include_str!("src/gradient_geometry.wgsl"),
            );
        }
        "rrect_shader" | "square_rect_shader" => {
            return format!(
                "{base}\n{}\n{}",
                include_str!("src/gradient_sample.wgsl"),
                include_str!("src/gradient_dither.wgsl"),
            );
        }
        "convex_path_shader" | "resample_shader" => {
            let (points, sampling_or_color) = if name == "resample_shader" {
                (8, include_str!("src/image_mitchell.wgsl"))
            } else {
                (8, include_str!("src/gradient_dither.wgsl"))
            };
            return format!(
                "const CONVEX_SCAN_POINTS = {points}u;\n{base}\n{sampling_or_color}\n{}",
                include_str!("src/convex_scan_coverage.wgsl"),
            );
        }
        "image_shader" => {
            return format!(
                "const CONVEX_SCAN_POINTS = 8u;\n{base}\n{}\n{}\n{}",
                include_str!("src/image_sampling.wgsl"),
                include_str!("src/image_mitchell.wgsl"),
                include_str!("src/convex_scan_coverage.wgsl")
            );
        }
        "filtered_image_shader" => {
            return format!(
                "const CONVEX_SCAN_POINTS = 8u;\n{base}\n{}\n{}\n{}\n{}\n{}",
                include_str!("src/image_sampling.wgsl"),
                include_str!("src/image_mitchell.wgsl"),
                include_str!("src/artistic_blend.wgsl"),
                include_str!("src/color_filter_math.wgsl"),
                include_str!("src/convex_scan_coverage.wgsl"),
            );
        }
        _ => return base,
    };
    format!("{base}\n{shared}")
}

pub fn with_soft_clip(name: &str, base: String, native_d3d11: bool) -> String {
    if native_d3d11
        || !matches!(
            name,
            "rect_shader"
                | "square_rect_shader"
                | "rrect_shader"
                | "path_shader"
                | "convex_path_shader"
                | "image_shader"
                | "filtered_image_shader"
                | "filtered_path_shader"
                | "text_shader"
                | "composite_shader"
                | "blend_shader"
                | "vertex_mesh_shader"
        )
    {
        return base;
    }

    let base = if matches!(name, "convex_path_shader" | "image_shader" | "filtered_image_shader") {
        base
    } else {
        format!(
            "const CONVEX_SCAN_POINTS = 8u;\n{base}\n{}",
            include_str!("src/convex_scan_coverage.wgsl")
        )
    };

    if name == "filtered_path_shader" {
        return format!(
            "{base}\n{}\n{}\n@fragment fn fs_clipped(input: Out) -> @location(0) vec4<f32> {{ let sample = draw_path_sample(input); return filter_path_output(sample.color, sample.coverage * clip_weight(input.position.xy)); }}",
            include_str!("src/clip_math.wgsl"),
            include_str!("src/soft_clip.wgsl"),
        );
    }

    if name == "blend_shader" {
        return format!(
            "{base}\n{}\n{}\n
@fragment fn fs_clipped(input: Out) -> @location(0) vec4<f32> {{
  let dst = read_blend_destination(input);
  var weight = clip_weight(input.position.xy);
  let index = soft_clip_index.x;
  if (index != 0u) {{
    let clip = soft_clips[index];
    if (clip.link.y == 2u && clip.link.x == 0u) {{
      // The standalone rectangular AA mask stores byte coverage.
      // Quantize before interpolating so Clear removes the same alpha
      // that Source would add at a half-covered pixel.
      weight = floor(weight * 255. + 0.5) / 255.;
    }}
  }}
  return mix(dst, blend_draw(input, dst), weight);
}}",
            include_str!("src/clip_math.wgsl"),
            include_str!("src/soft_clip.wgsl"),
        );
    }

    // Composite already shares clip math and outputs premultiplied color.
    // The other source shaders output straight color and only weight alpha.
    let (math, coverage) = if name == "composite_shader" {
        ("", "color * weight")
    } else if name == "vertex_mesh_shader" {
        (include_str!("src/clip_math.wgsl"), "color * weight")
    } else {
        (
            include_str!("src/clip_math.wgsl"),
            "vec4<f32>(color.rgb, color.a * weight)",
        )
    };
    format!(
        "{base}\n{math}\n{}\n@fragment fn fs_clipped(input: Out) -> @location(0) vec4<f32> {{ let color = draw_color(input); let weight = clip_weight(input.position.xy); return {coverage}; }}",
        include_str!("src/soft_clip.wgsl")
    )
}
