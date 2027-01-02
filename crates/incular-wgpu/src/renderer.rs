use super::prelude::*;
use super::*;

mod backdrop;
mod backdrop_cache;
mod canvas_filters;
mod capture;
mod clip_coverage;
mod clip_stacks;
mod color_glyph_run;
use clip_coverage::StencilPass;
pub(crate) use clip_coverage::WindowStencil;
mod effect_damage;
mod effects;
mod external_textures;
use external_textures::Placement;
mod frame;
mod frame_budget;
mod frame_commands;
mod frame_graph;
mod glyph_prefetch;
pub use frame_budget::PrefetchBudget;
#[cfg(not(incular_d3d11))]
mod image_mips;
#[cfg(not(incular_d3d11))]
pub(crate) mod indirect_glyphs;
mod instance_stream;
mod layer_images;
mod lowering;
mod matrix_filter;
mod memory;
mod mesh_arena;
mod mesh_ranges;
mod morphology;
#[cfg(any(test, all(windows, feature = "dx12")))]
pub(crate) mod native_animation;
#[cfg(not(incular_d3d11))]
mod opacity_rects;
#[cfg(not(target_arch = "wasm32"))]
mod path_run;
mod picture_cache;
use picture_cache::PictureBatches;
mod rendering;
mod resource_prefetch;
mod resources;
#[cfg(not(incular_d3d11))]
mod scroll_reuse;
#[cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]
mod shader_warm_up;
mod slots;
mod stencil_merge;
use slots::{LoweredScene, SlotFrame, SlotReach, slot_holds_still};
mod state;
#[cfg(not(incular_d3d11))]
mod tile_raster;
mod upload_belt;
mod viewport_stretch;
#[cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]
pub use shader_warm_up::{ShaderWarmUp, ShaderWarmUpError};

pub use capture::LayerGpuImage;
pub use state::WgpuRenderer;

/// One isolated effect layer being lowered: its child commands plus the
/// placement every effect stage shares.
#[derive(Clone, Copy)]
struct LayerGroup<'a> {
    commands: &'a [PaintCommand],
    scale: f32,
    layer: incular_painting::LayerId,
    generation: u64,
    bounds: Rect,
    parent_clip: ClipState,
    translation: Offset,
}

/// The mask a shader-mask group draws over its child: Flutter's
/// `ShaderMaskLayer` paints the child into an isolated layer, then draws
/// `mask_size` at `mask_transform` with `shader` and `blend_mode` into that
/// same layer.
struct ShaderMaskStage<'a> {
    shader: &'a Brush,
    blend_mode: BlendMode,
    mask_size: Size,
    mask_transform: Transform,
}

impl ShaderMaskStage<'_> {
    fn placement_in_target(&self, translation: Offset) -> Transform {
        Transform::translation(translation).then(self.mask_transform)
    }
}

/// A matrix image filter over a subtree (Flutter `ImageFilter.matrix` in an
/// `ImageFilterLayer`, which `Transform.filterQuality` produces): the child
/// renders untransformed and is resampled through `matrix`, applied in the
/// coordinates `stage` maps to the target, with `sampling`.
#[derive(Clone, Copy)]
struct MatrixFilterStage {
    matrix: Transform,
    stage: Transform,
    sampling: incular_painting::ImageSampling,
    /// What the result covers, in target logical coordinates.
    filtered_bounds: Rect,
}
