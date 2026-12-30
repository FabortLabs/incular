//! Final shader source assembly, shared by the build and embedded-IR test.

pub fn with_shared_functions(name: &str, base: String) -> String {
    let base = match name {
        "path_shader" | "filtered_path_shader" | "convex_path_shader" | "vertex_mesh_shader" => {
            format!("{}\n{base}", include_str!("src/path_color.wgsl"))
        }
        _ => base,
    };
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
                concat!(
                    include_str!("src/image_single.wgsl"),
                    include_str!("src/image_cubic.wgsl"),
                    include_str!("src/image_mitchell.wgsl")
                ),
                include_str!("src/convex_scan_coverage.wgsl")
            );
        }
        "yuv_image_shader" => {
            return format!(
                "const CONVEX_SCAN_POINTS = 8u;\n{base}\n{}\n{}\n{}\n{}\n{}\n{}",
                include_str!("src/image_sampling.wgsl"),
                include_str!("src/image_cubic.wgsl"),
                include_str!("src/image_mitchell.wgsl"),
                include_str!("src/artistic_blend.wgsl"),
                include_str!("src/color_filter_math.wgsl"),
                include_str!("src/convex_scan_coverage.wgsl"),
            );
        }
        "filtered_image_shader" => {
            return format!(
                "const CONVEX_SCAN_POINTS = 8u;\n{base}\n{}\n{}\n{}\n{}\n{}",
                include_str!("src/image_sampling.wgsl"),
                concat!(
                    include_str!("src/image_single.wgsl"),
                    include_str!("src/image_cubic.wgsl"),
                    include_str!("src/image_mitchell.wgsl")
                ),
                include_str!("src/artistic_blend.wgsl"),
                include_str!("src/color_filter_math.wgsl"),
                include_str!("src/convex_scan_coverage.wgsl"),
            );
        }
        _ => return base,
    };
    format!("{base}\n{shared}")
}

pub fn with_soft_clip(name: &str, base: String, native_d3d11: bool, web: bool) -> String {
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
                | "yuv_image_shader"
                | "filtered_path_shader"
                | "text_shader"
                | "composite_shader"
                | "blend_shader"
                | "vertex_mesh_shader"
        )
    {
        return base;
    }

    // WebGL2 lacks noperspective varyings. Mesh positions have constant w.
    // For projected paths, undo perspective interpolation with reciprocal w.
    let base = if web && matches!(name, "path_shader" | "filtered_path_shader") {
        base.replace("@interpolate(linear) ", "")
            .replace("out.coverage = coverage;", "out.coverage = coverage * w;")
            .replace("i.coverage", "(i.coverage * i.position.w)")
    } else if web && name == "vertex_mesh_shader" {
        base.replace("@interpolate(linear) ", "")
    } else {
        base
    };
    let base = if matches!(
        name,
        "convex_path_shader" | "image_shader" | "filtered_image_shader" | "yuv_image_shader"
    ) {
        base
    } else {
        format!(
            "const CONVEX_SCAN_POINTS = 8u;\n{base}\n{}",
            include_str!("src/convex_scan_coverage.wgsl")
        )
    };
    let soft_clip = include_str!("src/soft_clip.wgsl");

    if name == "filtered_path_shader" {
        return format!(
            "{base}\n{}\n{soft_clip}\n@fragment fn fs_clipped(input: Out) -> @location(0) vec4<f32> {{ let sample = draw_path_sample(input); return filter_path_output(sample.color, sample.coverage * clip_weight(input.position.xy)); }}",
            include_str!("src/clip_math.wgsl"),
        );
    }

    if name == "blend_shader" {
        return format!(
            "{base}\n{}\n{soft_clip}\n
@fragment fn fs_clipped(input: Out) -> @location(0) vec4<f32> {{
  let dst = read_blend_destination(input);
  var weight = clip_weight(input.position.xy);
  let index = soft_clip_index.x;
  if (index != 0u) {{
    let clip = soft_clip(index);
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
        );
    }

    // Premultiplied sources apply clip coverage to every channel.
    // Straight-alpha sources apply clip coverage only to alpha.
    let (math, coverage) = if name == "composite_shader" {
        ("", "color * weight")
    } else if matches!(
        name,
        "rect_shader"
            | "vertex_mesh_shader"
            | "image_shader"
            | "filtered_image_shader"
            | "yuv_image_shader"
    ) {
        (include_str!("src/clip_math.wgsl"), "color * weight")
    } else {
        (
            include_str!("src/clip_math.wgsl"),
            "vec4<f32>(color.rgb, color.a * weight)",
        )
    };
    format!(
        "{base}\n{math}\n{soft_clip}\n@fragment fn fs_clipped(input: Out) -> @location(0) vec4<f32> {{ let color = draw_color(input); let weight = clip_weight(input.position.xy); return {coverage}; }}",
    )
}

/// Content shaders whose instances can sit in a slot.
pub fn reads_slots(name: &str) -> bool {
    matches!(
        name,
        "square_rect_shader"
            | "rrect_shader"
            | "path_shader"
            | "filtered_path_shader"
            | "image_shader"
            | "filtered_image_shader"
            | "yuv_image_shader"
            | "text_shader"
            | "composite_shader"
    )
}

/// Binding of the slot table: the clip group on WGPU, and a register of its
/// own on Direct3D 11, which binds no second group and whose Shader Model 5
/// has no register spaces.
pub(crate) use super::bind_layouts::SLOT_TABLE_BINDING;

/// Prepends the slot table and its motion functions to shaders that read it.
pub fn with_slots(name: &str, base: String, native_d3d11: bool) -> String {
    if !reads_slots(name) {
        return base;
    }
    let group = if native_d3d11 { 0 } else { 1 };
    let (vectors, read) = if native_d3d11 {
        (
            4096,
            "fn slot_read(i: u32) -> vec4<f32> { return slot_table[i]; }",
        )
    } else {
        (
            1024,
            r"@group(1) @binding(12) var slot_page: texture_2d<u32>;
        fn slot_read(i: u32) -> vec4<f32> {
            if i < 1024u { return slot_table[i]; }
            let pixel = vec2<i32>(i32(i % 1024u), i32(i / 1024u - 1u));
            return bitcast<vec4<f32>>(textureLoad(slot_page, pixel, 0));
        }",
        )
    };
    format!(
        "@group({group}) @binding({SLOT_TABLE_BINDING}) var<uniform> slot_table: array<vec4<f32>, {vectors}>;\n{read}\n{}\n{base}",
        include_str!("src/slot_table.wgsl")
    )
}

/// Non-uniform descriptor indexing is optional. WebGL2 needs statically
/// named resources instead, not a dynamically indexed sampler array.
#[allow(
    dead_code,
    reason = "some shader checks only compile the single-image shaders"
)]
pub fn image_table(indexed: bool, web: bool) -> String {
    use super::bind_layouts::IMAGE_VIEWS;
    use std::fmt::Write;
    let mut base = format!(
        "const CONVEX_SCAN_POINTS = 8u;\n{}\n{}\n{}\n",
        include_str!("src/shaders/image_shader.wgsl"),
        include_str!("src/image_sampling.wgsl"),
        include_str!("src/convex_scan_coverage.wgsl")
    );
    if indexed {
        writeln!(
            base,
            "@group(0) @binding(0) var images: binding_array<texture_2d<f32>, {IMAGE_VIEWS}>;"
        )
        .unwrap();
        // Keep the non-uniform descriptor access in the function that
        // samples it. Passing the selected texture as a function argument
        // loses NonUniform on the image operand in SPIR-V.
        base = base.replace(
            "fn basic_image(input: Out, point: vec2<f32>, source: texture_2d<f32>) -> vec4<f32> {",
            "fn read_image(input: Out, point: vec2<f32>) -> vec4<f32> { let source = images[u32(input.sampling.y)];",
        );
    } else {
        for i in 0..IMAGE_VIEWS {
            writeln!(
                base,
                "@group(0) @binding({}) var image{i}: texture_2d<f32>;",
                i + 2
            )
            .unwrap();
        }
        base.push_str("fn read_image(input: Out, uv: vec2<f32>) -> vec4<f32> { switch u32(input.sampling.y) {");
        for i in 1..IMAGE_VIEWS {
            writeln!(
                base,
                "case {i}u: {{ return basic_image(input, uv, image{i}); }}"
            )
            .unwrap();
        }
        base.push_str("default: { return basic_image(input, uv, image0); } } }");
    }
    let mut shader = with_soft_clip(
        "image_shader",
        with_slots("image_shader", base, false),
        false,
        web,
    );
    if indexed {
        shader.insert_str(0, "enable wgpu_binding_array;\n");
    }
    shader
}
