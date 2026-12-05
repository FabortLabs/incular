//! Final shader source assembly, shared by the build and embedded-IR test.

pub fn with_shared_functions(name: &str, base: String) -> String {
    let shared = match name {
        "blend_shader" => include_str!("src/artistic_blend.wgsl"),
        "color_matrix_shader" => {
            return format!(
                "{base}\n{}\n{}",
                include_str!("src/artistic_blend.wgsl"),
                include_str!("src/color_filter_math.wgsl")
            );
        }
        "composite_shader" => include_str!("src/clip_math.wgsl"),
        "path_shader" | "rrect_shader" | "square_rect_shader" => {
            include_str!("src/gradient_sample.wgsl")
        }
        "resample_shader" => include_str!("src/image_mitchell.wgsl"),
        "image_shader" => {
            return format!(
                "{base}\n{}\n{}",
                include_str!("src/image_sampling.wgsl"),
                include_str!("src/image_mitchell.wgsl")
            );
        }
        "filtered_image_shader" => {
            return format!(
                "{base}\n{}\n{}\n{}\n{}",
                include_str!("src/image_sampling.wgsl"),
                include_str!("src/image_mitchell.wgsl"),
                include_str!("src/artistic_blend.wgsl"),
                include_str!("src/color_filter_math.wgsl"),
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
                | "image_shader"
                | "filtered_image_shader"
                | "text_shader"
                | "composite_shader"
        )
    {
        return base;
    }

    // Composite already shares clip math and outputs premultiplied color.
    // The other source shaders output straight color and only weight alpha.
    let (math, coverage) = if name == "composite_shader" {
        ("", "color * weight")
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

/// Content shaders whose instances can sit in a slot.
pub fn reads_slots(name: &str) -> bool {
    matches!(
        name,
        "square_rect_shader"
            | "rrect_shader"
            | "path_shader"
            | "image_shader"
            | "filtered_image_shader"
            | "text_shader"
            | "composite_shader"
    )
}

/// Binding of the slot table: the clip group on WGPU, and a register of its
/// own on Direct3D 11, which binds no second group and whose Shader Model 5
/// has no register spaces.
pub const SLOT_TABLE_BINDING: u32 = 13;

/// Prepends the slot table and its motion functions to shaders that read it.
pub fn with_slots(name: &str, base: String, native_d3d11: bool) -> String {
    if !reads_slots(name) {
        return base;
    }
    let group = if native_d3d11 { 0 } else { 1 };
    format!(
        "@group({group}) @binding({SLOT_TABLE_BINDING}) var<uniform> slot_table: array<vec4<f32>, 1024>;\n{}\n{base}",
        include_str!("src/slot_table.wgsl")
    )
}
