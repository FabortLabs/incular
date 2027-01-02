use super::prelude::*;
#[cfg(incular_d3d11)]
use crate::d3d11 as wgpu;
use crate::surface::SurfaceAlphaError;

impl GpuCounters {
    /// Compiled pipelines across every family of this shared target format.
    /// Other windows using the same format observe the same shared counts.
    #[must_use]
    pub const fn total_pipeline_creations(&self) -> u64 {
        self.text_pipeline_creations
            + self.rectangle_pipeline_creations
            + self.image_pipeline_creations
            + self.path_pipeline_creations
            + self.composite_pipeline_creations
            + self.surface_present_pipeline_creations
            + self.stencil_pipeline_creations
    }
}
/// Draw calls by what they draw.
///
/// In [`GpuCounters::draw_breakdown`] every kind but `effects` accumulates
/// as the draws are encoded. [`RenderStats::draw_breakdown`] is one frame's
/// share, with `effects` holding the rest of that frame's draws.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrawCallBreakdown {
    /// Hard-edged, pixel-aligned rectangles.
    pub rectangles: u64,
    /// Rounded and antialiased rectangles, solid or gradient.
    pub rounded_rects: u64,
    /// Text: one draw per glyph-atlas page run.
    pub text: u64,
    /// Images, one draw per image and sampling.
    pub images: u64,
    /// Filled and stroked paths, identical ones instanced together.
    pub paths: u64,
    /// Stencil masks for rounded-rectangle and path clips.
    pub clip_masks: u64,
    /// Layers composited from textures of their own: opacity and effect
    /// groups, retained layer images, shadows and blend modes.
    pub layers: u64,
    /// Everything else: blur and filter passes, backdrop captures and
    /// presentation.
    pub effects: u64,
}

impl DrawCallBreakdown {
    /// The draws counted in `self` but not in `earlier`.
    #[must_use]
    pub const fn since(self, earlier: Self) -> Self {
        Self {
            rectangles: self.rectangles - earlier.rectangles,
            rounded_rects: self.rounded_rects - earlier.rounded_rects,
            text: self.text - earlier.text,
            images: self.images - earlier.images,
            paths: self.paths - earlier.paths,
            clip_masks: self.clip_masks - earlier.clip_masks,
            layers: self.layers - earlier.layers,
            effects: self.effects - earlier.effects,
        }
    }

    /// Every draw counted.
    #[must_use]
    pub const fn total(&self) -> u64 {
        self.rectangles
            + self.rounded_rects
            + self.text
            + self.images
            + self.paths
            + self.clip_masks
            + self.layers
            + self.effects
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GpuCounters {
    pub frames: u64,
    /// Draws encoded in every pass: window frames, offscreen groups and
    /// layer-image captures.
    pub draw_calls: u64,
    /// [`Self::draw_calls`] by what they drew; see [`DrawCallBreakdown`].
    pub draw_breakdown: DrawCallBreakdown,
    /// Rectangle instances in presented window frames.
    pub rectangle_instances: u64,
    /// Glyph instances in presented window frames.
    pub glyph_instances: u64,
    /// Image instances in presented window frames.
    pub image_instances: u64,
    /// Rectangle instance-buffer reallocations (legacy name retained).
    pub buffer_reallocations: u64,
    pub glyph_instance_buffer_reallocations: u64,
    pub glyph_cache_hits: u64,
    pub glyph_cache_misses: u64,
    pub glyphs_rasterized: u64,
    /// Visible-run masks rasterized by CPU helpers, excluding the owner.
    pub glyph_worker_rasters: u64,
    pub glyphs_skipped: u64,
    /// Glyph runs dropped before rasterization because they lie wholly
    /// outside the active clip rectangle.
    pub glyph_runs_culled: u64,
    /// Glyph masks rasterized ahead of being drawn, for text culled just
    /// outside a clip (see `WgpuRenderer::prefetch_glyphs`). Each is also
    /// counted in `glyphs_rasterized`.
    pub glyphs_prefetched: u64,
    /// Prefetches declined because the atlas had no free space: prefetching
    /// never evicts or grows the page budget.
    pub glyph_prefetch_refusals: u64,
    pub glyph_atlas_uploads: u64,
    pub glyph_atlas_pages: u64,
    pub micro_glyph_rasters: u64,
    pub small_glyph_rasters: u64,
    pub normal_glyph_rasters: u64,
    pub large_glyph_rasters: u64,
    pub huge_glyph_rasters: u64,
    pub oversize_glyph_rasters: u64,
    /// Parsed font-table objects created on a `FontId` cache miss.
    pub font_parser_cache_misses: u64,
    pub font_parser_cache_hits: u64,
    /// Retained parsed fonts dropped by entry-limit eviction. Placements,
    /// pages, source handles, and submitted work are unaffected; the next
    /// miss re-parses.
    pub font_parser_evictions: u64,
    pub rasterizer_errors: u64,
    /// Cold raster wall time, counting concurrent masks once per batch.
    pub raster_time_total: Duration,
    pub oversize_cache_hits: u64,
    pub oversize_cache_misses: u64,
    pub atlas_texture_recreations: u64,
    /// Atlas pages retired by budget eviction (entries dropped with them).
    pub glyph_page_evictions: u64,
    /// Glyph resolves skipped because the page budget is full and every
    /// page is protected by the current frame.
    pub glyph_pressure_skips: u64,
    /// Times the glyph page budget grew because a frame needed a page
    /// it would otherwise have evicted (one drawn within the last few frames).
    pub glyph_budget_growths: u64,
    /// The glyph atlas page budget: the configured base, grown while frames
    /// thrash and decayed back after a calm.
    pub glyph_page_budget: u64,
    /// Stale placements (evicted page generations) detected at resolve
    /// time and re-rasterized instead of drawn.
    pub glyph_stale_refreshes: u64,
    /// The text share of [`Self::draw_calls`].
    pub text_draw_calls: u64,
    pub text_pipeline_creations: u64,
    pub rectangle_pipeline_creations: u64,
    pub image_pipeline_creations: u64,
    pub image_cache_hits: u64,
    /// Raw image mip conversions recorded by this renderer.
    pub image_mip_chains_built: u64,
    /// Submitted device-owned mip chains adopted by this renderer.
    pub shared_image_mip_hits: u64,
    pub image_cache_misses: u64,
    pub image_texture_uploads: u64,
    pub image_texture_creations: u64,
    pub image_texture_evictions: u64,
    /// Image bindings currently retained by this renderer. Dropped by host
    /// maintenance once the shared owner evicts them; a live count of zero
    /// after churn proves reclamation without requiring a redraw.
    pub local_image_entries: u64,
    /// Gradient bindings currently retained by this renderer, same
    /// lifecycle as [`Self::local_image_entries`].
    pub local_gradient_entries: u64,
    /// Glyph atlas page bindings currently retained by this renderer,
    /// validated against shared page generations on reclaim.
    pub local_glyph_page_bindings: u64,
    pub image_draw_calls: u64,
    /// Image bind-group changes (including single-image and filtered draws).
    pub image_binds: u64,
    /// Draws indexing a native descriptor array and its static fallback.
    pub indexed_image_draws: u64,
    pub fixed_image_draws: u64,
    /// Multi-image bindings built, and those currently retained.
    pub image_table_creations: u64,
    pub local_image_tables: u64,
    pub rounded_rect_instances: u64,
    pub gradient_instances: u64,
    pub gradient_draw_calls: u64,
    pub gradient_cache_hits: u64,
    pub gradient_cache_misses: u64,
    pub gradient_resource_creations: u64,
    pub gradient_resource_uploads: u64,
    pub gradient_resource_evictions: u64,
    pub linear_gradient_instances: u64,
    pub radial_gradient_instances: u64,
    pub path_tessellation_requests: u64,
    pub path_tessellation_cache_hits: u64,
    pub path_tessellation_cache_misses: u64,
    pub path_fill_tessellations: u64,
    pub path_stroke_tessellations: u64,
    /// Cold path meshes prepared on helper threads (excludes the renderer).
    pub path_worker_tessellations: u64,
    /// Compute coverage masks recorded, 8×8 workgroups and bin upload bytes.
    pub tile_raster_dispatches: u64,
    pub tile_raster_workgroups: u64,
    pub tile_raster_upload_bytes: u64,
    /// Reuses of immutable path coverage without a new dispatch.
    pub tile_raster_hits: u64,
    pub path_cpu_vertices: u64,
    pub path_cpu_indices: u64,
    pub path_gpu_cache_hits: u64,
    pub path_gpu_cache_misses: u64,
    pub path_gpu_uploads: u64,
    pub path_gpu_evictions: u64,
    /// Cumulative physical mesh buffers created, including oversized meshes.
    pub path_buffer_allocations: u64,
    /// Live physical buffers and their capacity versus occupied mesh bytes.
    pub path_buffers: u64,
    pub path_buffer_bytes: u64,
    pub path_mesh_bytes: u64,
    pub path_vertex_buffer_binds: u64,
    pub path_index_buffer_binds: u64,
    pub path_draw_calls: u64,
    /// Path batches drawn as extra instances of the previous path draw
    /// (same mesh, gradient and clip) instead of a draw call of their own.
    pub path_instances_merged: u64,
    pub path_triangles: u64,
    pub path_pipeline_creations: u64,
    pub composite_pipeline_creations: u64,
    /// Final premultiplied->straight presentation pipeline creation. The
    /// pipeline is created once per target format even when a given surface can
    /// present the premultiplied scene directly.
    pub surface_present_pipeline_creations: u64,
    /// Full-surface premultiplied scene targets allocated for postmultiplied
    /// native presentation. Retained until resize.
    pub surface_present_target_creations: u64,
    /// Bytes retained by the current full-surface presentation target,
    /// including its stencil attachment. Zero for direct presentation.
    pub surface_present_cached_bytes: usize,
    /// Frames that required a final premultiplied->straight presentation pass.
    pub surface_present_conversion_passes: u64,
    /// Window clip stencil attachments, allocated by the first frame
    /// that draws a stencil clip. Recreations count attachments released by a
    /// physical surface resize.
    pub stencil_texture_creations: u64,
    pub stencil_texture_recreations: u64,
    pub stencil_pipeline_creations: u64,
    pub clip_rect_pushes: u64,
    pub clip_rrect_pushes: u64,
    /// Zero-radius AA clips with exact device-pixel edges that needed only a scissor.
    pub pixel_aligned_clip_elisions: u64,
    pub clip_path_pushes: u64,
    pub clip_pops: u64,
    pub stencil_mask_draws: u64,
    /// Content runs that loaded a complete previously rasterized stencil stack.
    pub clip_stack_hits: u64,
    /// Additional color passes used to switch immutable stencil stacks.
    pub clip_stack_extra_passes: u64,
    /// Dedicated depth/stencil attachments allocated for complex clip stacks.
    pub clip_stack_allocations: u64,
    pub stencil_depth_max: u64,
    pub clip_culled_draws: u64,
    pub offscreen_group_cache_hits: u64,
    pub offscreen_group_cache_misses: u64,
    pub offscreen_group_rerenders: u64,
    pub offscreen_color_texture_creations: u64,
    pub offscreen_stencil_texture_creations: u64,
    pub offscreen_texture_reuses: u64,
    pub offscreen_texture_evictions: u64,
    /// Times the offscreen cache budget grew because a texture it evicted
    /// to fit was rendered again within a few frames.
    pub offscreen_budget_growths: u64,
    /// The offscreen cache budget in bytes at the last frame.
    pub offscreen_cache_budget_bytes: usize,
    pub offscreen_cached_bytes: usize,
    pub offscreen_peak_cached_bytes: usize,
    pub offscreen_render_passes: u64,
    pub offscreen_composite_draws: u64,
    pub opacity_zero_fast_paths: u64,
    pub opacity_one_fast_paths: u64,
    /// Opacity layers drawn by fading their single image directly instead of
    /// through an isolated group texture.
    pub opacity_content_folds: u64,
    /// Opacity groups restored from disjoint spans without a source target.
    pub opacity_disjoint_rect_folds: u64,
    /// Nested byte-opacity targets eliminated while lowering a new scene.
    pub opacity_nested_folds: u64,
    /// Frames drawn from the batches of an earlier frame: the scene only
    /// moved or faded slots, so only the slot table was rewritten.
    pub slot_table_frames: u64,
    /// Bytes written to the GPU slot table.
    pub slot_table_upload_bytes: u64,
    /// Instances left undrawn at either end of a batch because the slot
    /// table kept them outside the batch's clip this frame.
    pub slot_instances_skipped: u64,
    /// Direct frame encodings that copied proven prior viewport pixels.
    pub scroll_reused_frames: u64,
    /// Viewport pixels copied from history instead of redrawn.
    pub scroll_reused_pixels: u64,
    /// Viewport pixels admitted by the redraw strips (not shader invocations).
    pub scroll_redrawn_pixels: u64,
    /// Texture-copy payload including seeding and refreshing history (4 B/texel).
    pub scroll_copy_bytes: u64,
    /// Additional direct pass for the second, disjoint diagonal strip.
    pub scroll_extra_passes: u64,
    /// Compute dispatches selecting snapped glyphs without a CPU scan.
    pub glyph_compaction_dispatches: u64,
    /// GPU-authored indirect commands (including zero-instance blocks).
    pub glyph_indirect_commands: u64,
    /// Pictures drawn from the batches an earlier frame lowered them to:
    /// the scene changed, but not the picture or where it is drawn.
    pub pictures_reused: u64,
    pub max_offscreen_nesting_depth: u64,
    /// Retained effect/source transitions. Source counters are deliberately
    /// separate from filtered-result counters so parameter animation can be
    /// diagnosed without guessing which stage reran.
    pub effect_source_cache_hits: u64,
    pub effect_source_cache_misses: u64,
    pub effect_source_rerenders: u64,
    pub blur_cache_hits: u64,
    pub blur_cache_misses: u64,
    pub blur_horizontal_passes: u64,
    pub blur_vertical_passes: u64,
    pub blur_kernel_cache_hits: u64,
    pub blur_kernel_cache_misses: u64,
    pub blur_kernel_uploads: u64,
    pub blur_downsample_passes: u64,
    pub blur_upsample_passes: u64,
    /// Backdrop stages that drew their retained result: nothing they read
    /// had changed since it was filtered.
    pub backdrop_results_reused: u64,
    /// Backdrop stages that captured and filtered their backdrop.
    pub backdrop_results_rendered: u64,
    /// Target pixels copied into backdrop captures.
    pub backdrop_capture_texels: u64,
    /// Retained filter outputs patched in place rather than rebuilt.
    pub partial_effect_updates: u64,
    /// Rasterized filter pixels in the two separable convolution passes.
    pub blur_horizontal_texels: u64,
    pub blur_vertical_texels: u64,
    /// Rasterized box-downsample pixels in a separable Gaussian chain.
    pub blur_downsample_texels: u64,
    /// Rasterized pixels in separable morphology passes, per axis.
    pub morphology_horizontal_texels: u64,
    pub morphology_vertical_texels: u64,
    /// Rasterized pixels in pointwise color filter passes.
    pub color_filter_texels: u64,
    /// Pixels of blur results written (the blurred region, not the target).
    pub blur_output_texels: u64,
    /// Fullscreen-quad draw calls in blur/resample filter passes.
    pub filter_raster_draws: u64,
    /// Recordings of effect passes; a blur records all its passes in one.
    /// They go into the frame's command encoder and reach the queue with
    /// its other passes, counted by [`Self::queue_submissions`].
    pub effect_pass_submissions: u64,
    pub drop_shadow_composites: u64,
    pub drop_shadow_blur_reuses: u64,
    pub effect_texture_creations: u64,
    pub effect_texture_pool_hits: u64,
    pub effect_texture_pool_misses: u64,
    pub effect_texture_evictions: u64,
    pub effect_cached_bytes: usize,
    pub effect_peak_bytes: usize,
    pub effect_chain_compilations: u64,
    pub effect_stage_cache_hits: u64,
    pub effect_stage_cache_misses: u64,
    pub effect_stage_rerenders: u64,
    pub effect_stage_fusions: u64,
    pub color_matrix_passes: u64,
    /// Matrix image-filter resamples rendered (`Transform.filterQuality`):
    /// one per stage whose source, map or size changed.
    pub matrix_filter_passes: u64,
    /// Affine magnifier pieces drawn directly instead of resampling a texture.
    pub projective_affine_direct_passes: u64,
    /// Isolated solid strokes projected as meshes instead of filtered images.
    pub projective_stroke_direct_passes: u64,
    /// General backdrop filter chains executed (a colour filter or a
    /// composition over a backdrop): one per stage per frame.
    pub backdrop_filter_chains: u64,
    /// Shader-mask fills rendered: one per mask stage whose retained group
    /// re-rendered. A cached group reuses its masked pixels.
    pub shader_mask_passes: u64,
    pub color_matrix_fused_composites: u64,
    /// Destination texels copied for precise isolated UNORM8 opacity restores.
    pub opacity_restore_destination_texels: u64,
    pub blend_fixed_function_draws: u64,
    pub blend_destination_read_draws: u64,
    pub blend_intermediate_target_creations: u64,
    pub blend_target_reuses: u64,
    pub blend_intermediate_cached_bytes: usize,
    pub blend_intermediate_peak_bytes: usize,
    pub effect_chain_cached_bytes: usize,
    /// Destination-dependent promotion scopes. SrcOver-only frames keep this
    /// at zero; sparse scenes use a tight retained scene scope instead of the
    /// complete presentation surface.
    pub full_frame_intermediate_passes: u64,
    // Task 14 profiler additions: steady-state invariants rely on these being
    // zero between initialization and genuine target-format changes.
    pub render_passes: u64,
    pub queue_submissions: u64,
    pub buffer_uploads: u64,
    pub buffer_upload_bytes: u64,
    /// Queue writes of buffer bytes. Small writes wait for the frame's
    /// submission, and those that continue each other in one buffer go
    /// to the queue as one write.
    pub queue_buffer_writes: u64,
    pub texture_upload_bytes: u64,
    /// Instance streams not uploaded because the buffer already held
    /// exactly the packed bytes.
    pub instance_uploads_reused: u64,
    /// Times the analytic clip table texture was created or grown. Steady
    /// frames update it in place, so this stops climbing once the largest
    /// clip stack has been seen.
    pub soft_clip_table_allocations: u64,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderStats {
    /// Every draw this frame encoded, offscreen groups and effect passes
    /// included: the total of [`Self::draw_breakdown`].
    pub draw_calls: u32,
    /// Every draw this frame encoded, offscreen groups and effect passes
    /// included, by what it drew.
    pub draw_breakdown: DrawCallBreakdown,
    pub rectangle_instances: u32,
    pub glyph_instances: u32,
    pub image_instances: u32,
    pub buffer_reallocated: bool,
    pub glyph_buffer_reallocated: bool,
    pub image_buffer_reallocated: bool,
    pub presented: bool,
    /// Rounded rects plus stencil-mask draws issued this frame.
    pub rounded_rect_instances: u32,
    /// Path draws (fills and strokes) issued this frame.
    pub path_draws: u32,
    /// Total render passes recorded, including offscreen effect passes.
    pub render_passes: u32,
    /// Path triangles submitted this frame (3 vertices each).
    pub path_triangles: u32,
    /// Instance-buffer bytes written this frame.
    pub upload_bytes: u64,
    /// Texture pixel bytes written this frame (glyph atlas, images, LUTs).
    pub texture_upload_bytes: u64,
    /// Queue submissions this frame. A frame submits its offscreen effects
    /// and main pass together, early only when recording runs long.
    pub queue_submissions: u32,
    /// Batching/lowering duration in microseconds.
    pub prepare_us: u32,
    /// Recording duration in microseconds: from the end of lowering to
    /// presentation, less [`Self::submit_us`].
    pub encode_us: u32,
    /// Microseconds in queue submissions after lowering plus presentation.
    pub submit_us: u32,
    /// Render pipelines created during this frame. Initialization and
    /// target-format changes aside, this must remain zero.
    pub pipelines_created: u32,
}

/// A GPU readback of one rendered Incular frame. Pixels are tightly packed,
/// top-to-bottom, straight-alpha RGBA8 regardless of the native surface's
/// channel order or compositor alpha representation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapturedFrame {
    pub width: u32,
    pub height: u32,
    pub rgba8: Vec<u8>,
}
impl RenderStats {
    /// Total instances across every instance-driven pipeline family.
    #[must_use]
    pub const fn total_instances(&self) -> u32 {
        self.rectangle_instances
            + self.glyph_instances
            + self.image_instances
            + self.rounded_rect_instances
    }
}
/// Latest resolved GPU timing sample for one window.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GpuFrameTimings {
    pub frame: u64,
    /// GPU duration of the main ordered UI render pass, in microseconds.
    pub main_pass_us: f64,
}

#[cfg(feature = "gpu-profiling")]
pub(crate) fn create_gpu_profiler(device: &wgpu::Device) -> Result<GpuProfiler, RendererError> {
    GpuProfiler::new(
        device,
        GpuProfilerSettings {
            enable_timer_queries: device.features().contains(wgpu::Features::TIMESTAMP_QUERY),
            // The renderer uses explicit pass queries below. Debug groups can
            // be enabled by a future RenderDoc/debug-marker setting without
            // changing the timing contract.
            enable_debug_groups: false,
            max_num_pending_frames: 3,
        },
    )
    .map_err(|error| RendererError::GpuProfiler(error.to_string()))
}

#[cfg(feature = "gpu-profiling")]
pub(crate) fn query_duration_us(results: &[GpuTimerQueryResult], label: &str) -> Option<f64> {
    results.iter().find_map(|result| {
        if result.label == label {
            result.time.as_ref().and_then(|range| {
                (range.end >= range.start).then_some((range.end - range.start) * 1_000_000.)
            })
        } else {
            query_duration_us(&result.nested_queries, label)
        }
    })
}

#[derive(Debug, thiserror::Error)]
pub enum RendererError {
    #[error("unable to acquire GPU adapter: {0}")]
    Adapter(wgpu::RequestAdapterError),
    /// An explicit adapter override could not satisfy this window's contract.
    #[error(
        "no adapter matching WGPU_ADAPTER_NAME={0:?} supports the requested surface and transparency"
    )]
    AdapterNameNotFound(String),
    #[error("unable to acquire GPU device: {0}")]
    Device(wgpu::RequestDeviceError),
    /// The driver refused to configure the first surface, or a bounded
    /// workaround for one that needs help failed.
    #[error("GPU driver initialization failed: {0}")]
    DriverInitialization(String),
    #[error("unable to create GPU surface: {0}")]
    Surface(wgpu::CreateSurfaceError),
    #[error("GPU surface alpha configuration failed: {0}")]
    SurfaceAlpha(SurfaceAlphaError),
    /// The shared adapter cannot configure presentation for this surface.
    #[error("GPU adapter cannot configure the requested surface")]
    SurfaceConfigurationUnsupported,
    #[error("image {width}x{height} exceeds GPU texture limit {limit}")]
    ImageTooLarge { width: u32, height: u32, limit: u32 },
    #[error("glyph atlas page {page}x{page} exceeds GPU texture limit {limit}")]
    GlyphAtlasPageTooLarge { page: u16, limit: u32 },
    #[error("nested non-rectangular clip depth exceeds 255")]
    StencilDepthOverflow,
    #[error("display list contains an unbalanced clip stack")]
    UnbalancedClipStack,
    /// The isolated source constructed for a Canvas image filter was not a
    /// single balanced picture. Never render its geometry-only placeholder.
    #[error("invalid isolated Canvas image-filter source")]
    InvalidCanvasFilterSource,
    /// No longer produced: every renderer-neutral shader (solid, linear,
    /// radial including focal, and sweep brushes) executes as a mask. Kept
    /// so existing matches compile, and for a future shader kind the
    /// backend cannot execute.
    #[error(
        "shader masks are not executed by this backend; remove the mask or await backend support"
    )]
    UnsupportedShaderMask,
    /// The backend does not execute the requested backdrop blend mode.
    /// SourceOver and disabled or zero-sigma stages are supported. The
    /// native wgpu renderer also supports isolated Source, Multiply and Screen.
    #[error("this backdrop filter blend mode is not supported by the backend")]
    UnsupportedBackdropFilter,
    #[error("opacity group target {width}x{height} exceeds GPU texture limit {limit}")]
    OffscreenTargetTooLarge { width: u32, height: u32, limit: u32 },
    #[error("could not rasterize a retained layer image: {0}")]
    RetainedLayerImage(String),
    /// The device was reset, removed or destroyed. This renderer and every
    /// other one of its [`crate::SharedGpuContext`] stay unusable.
    #[error("the GPU device was lost")]
    DeviceLost,
    /// An external texture cannot be drawn on this renderer's device.
    #[error("could not draw an external texture: {0}")]
    ExternalTexture(#[from] crate::GpuTextureError),
    #[error("GPU surface ran out of memory")]
    OutOfMemory,
    #[error("GPU profiler initialization failed: {0}")]
    GpuProfiler(String),
    /// A built-in render pipeline failed `wgpu` validation during renderer
    /// initialization. Initialization fails cleanly instead of continuing with
    /// a broken renderer; `label` names the pipeline and `reason` carries the
    /// `wgpu` validation message.
    #[error("render pipeline '{label}' failed GPU validation: {reason}")]
    PipelineCreation { label: String, reason: String },
    /// Surface acquisition reported a validation failure. Unlike transient
    /// acquisition results this signals an error worth attending to, so it
    /// travels the error channel instead of becoming an empty success.
    #[error(
        "surface texture acquisition failed GPU validation; address the validation error and retry"
    )]
    SurfaceValidation,
    /// A backend acquisition result disagreed with its neutral
    /// classification when binding the frame texture. Defensive only: the
    /// classifier is total over the backend variants, so this fires solely
    /// on internal inconsistency. It fails loudly rather than presenting
    /// emptiness as success.
    #[error("surface acquisition result disagreed with its classification; attend and retry")]
    SurfaceAcquisitionMismatch,
}

pub(crate) const fn supports_backdrop_blend(mode: BlendMode) -> bool {
    matches!(mode, BlendMode::SrcOver)
        || (!cfg!(incular_d3d11)
            && matches!(
                mode,
                BlendMode::Src | BlendMode::Multiply | BlendMode::Screen
            ))
}

/// Reports the explicit unsupported outcome for one flattened command:
/// stages the backend cannot execute yet. Shader masks are not reported:
/// every brush shader executes as a mask.
/// Lowering consults this single decision site for every command, so hosts
/// and tools can also query the support boundary without rendering. Returns `None` for everything
/// the backend handles, including supported backdrop blend modes and
/// pass-through stages (disabled and zero-sigma backdrop filters).
///
/// Limits: this examines one command only, not whether a whole scene
/// will execute. It ignores traversal context, so a stage under a fully
/// clipped subtree still reports (lowering skips such stages instead of
/// failing). It also ignores resource limits, which surface as their own
/// errors. The conservative direction is deliberate: a reported command
/// fails if reached, while an unreported command may still fail for
/// unrelated reasons.
#[must_use]
pub fn unsupported_effect(command: &PaintCommand) -> Option<RendererError> {
    match command {
        PaintCommand::PushBackdropFilter {
            effect,
            blend_mode,
            enabled,
            ..
        } => (effect.is_active(*enabled) && !supports_backdrop_blend(*blend_mode))
            .then_some(RendererError::UnsupportedBackdropFilter),
        _ => None,
    }
}

/// Why a frame attempt produced no presentation. Renderer-neutral: hosts
/// schedule retries and settle pending work from these reasons without
/// touching `wgpu` types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameSkipReason {
    /// The surface is not configured (zero-sized surface): nothing could
    /// be acquired. The host waits for resize rather than spinning.
    UnconfiguredSurface,
    /// The backend timed out waiting for the next frame: transient
    /// congestion, retry on the next scheduled attempt.
    AcquisitionTimeout,
    /// The backend reported the window occluded and acquired nothing. The
    /// host retries with backoff: its own occlusion tracking parks windows
    /// it knows are hidden, and the backend's view can lag the platform's
    /// (a window just shown on macOS is not yet visible to Metal).
    SurfaceOccluded,
    /// The surface reported outdated configuration: the renderer already
    /// reconfigured inline, so the next attempt acquires fresh.
    SurfaceReconfigured,
    /// The surface was lost: the renderer already recreated and
    /// reconfigured it inline, so the next attempt acquires fresh.
    SurfaceRecreated,
}

impl FrameSkipReason {
    /// Whether the host should schedule another attempt. Unconfigured
    /// surfaces wait for a resize instead: retrying would spin full-frame
    /// work that cannot present. Occluded acquisitions retry, because the
    /// unocclusion event can arrive before the skipped frame settles and
    /// would otherwise leave the window parked for good. Recovered surfaces
    /// and timeouts retry on the next scheduled frame;
    /// each attempt performs at most one inline recovery, so retries are
    /// host-paced, never an in-call loop.
    #[must_use]
    pub const fn should_request_retry(&self) -> bool {
        match self {
            Self::UnconfiguredSurface => false,
            Self::AcquisitionTimeout
            | Self::SurfaceOccluded
            | Self::SurfaceReconfigured
            | Self::SurfaceRecreated => true,
        }
    }

    /// Skips always keep pending simulator/capture work eligible for a
    /// later attempt; only the error channel fails waiters.
    #[must_use]
    pub const fn retains_pending_work(&self) -> bool {
        true
    }
}

/// The settled result of one frame attempt: submitted and presented with
/// its statistics, already on screen, or skipped with its reason. Hosts must
/// not infer presentation from counters or default statistics — match this
/// type. Failures keep traveling the existing `RendererError` channel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FrameOutcome {
    Presented(RenderStats),
    /// The surface already shows the requested scene (same
    /// [`incular_rendering::SceneRevision`] and scale, contents intact), so
    /// nothing was drawn or presented. The frame is settled: the window
    /// shows what was asked for.
    Unchanged,
    Skipped(FrameSkipReason),
}

impl FrameOutcome {
    /// Whether the window shows the requested scene after this attempt:
    /// a fresh presentation or an unchanged one.
    #[must_use]
    pub const fn presented(&self) -> bool {
        matches!(self, Self::Presented(_) | Self::Unchanged)
    }

    /// Statistics for a presented frame; `None` when unchanged or skipped.
    /// There are no statistics for attempts that drew nothing.
    #[must_use]
    pub const fn stats(&self) -> Option<&RenderStats> {
        match self {
            Self::Presented(stats) => Some(stats),
            Self::Unchanged | Self::Skipped(_) => None,
        }
    }

    #[must_use]
    pub const fn skip_reason(&self) -> Option<FrameSkipReason> {
        match self {
            Self::Presented(_) | Self::Unchanged => None,
            Self::Skipped(reason) => Some(*reason),
        }
    }

    /// Host retry scheduling for this outcome. Presented frames never
    /// re-request; skips defer to their reason.
    #[must_use]
    pub const fn requests_retry(&self) -> bool {
        match self {
            Self::Presented(_) | Self::Unchanged => false,
            Self::Skipped(reason) => reason.should_request_retry(),
        }
    }
}

/// Renderer-neutral mirror of the installed `wgpu` (30.x) surface
/// acquisition results, so decision code accepts injected backend results
/// in headless tests. Production converts each `CurrentSurfaceTexture`
/// at the acquire boundary (`SurfaceAcquisitionStatus::of`); the two
/// frame-carrying results bind their texture in the renderer and are
/// covered by actual GPU presentation, while the five texture-less
/// results are constructible anywhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceAcquisitionStatus {
    Ready,
    ReadySuboptimal,
    Timeout,
    Occluded,
    Outdated,
    Lost,
    Validation,
}

/// What one acquisition attempt settles to: present now (reconfiguring a
/// suboptimal surface only after its frame presents, per `wgpu` rules),
/// skip after inline recovery with another attempt pending, or fail.
/// Exactly one inline recovery happens per attempt — recovery never loops
/// inside a single render call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcquisitionDisposition {
    Present { reconfigure_after_present: bool },
    Deferred(FrameSkipReason),
    Failed,
}

impl SurfaceAcquisitionStatus {
    /// Total mapping from the backend result. Matches `wgpu` 30 semantics:
    /// suboptimal textures stay usable for this frame; outdated surfaces
    /// reconfigure inline; lost surfaces recreate inline; timeouts and
    /// occlusion skip; validation failures fail. Update both arms if the
    /// backend adds a variant — the compiler enforces it here.
    #[must_use]
    pub fn of(result: &::wgpu::CurrentSurfaceTexture) -> Self {
        match result {
            ::wgpu::CurrentSurfaceTexture::Success(_) => Self::Ready,
            ::wgpu::CurrentSurfaceTexture::Suboptimal(_) => Self::ReadySuboptimal,
            ::wgpu::CurrentSurfaceTexture::Timeout => Self::Timeout,
            ::wgpu::CurrentSurfaceTexture::Occluded => Self::Occluded,
            ::wgpu::CurrentSurfaceTexture::Outdated => Self::Outdated,
            ::wgpu::CurrentSurfaceTexture::Lost => Self::Lost,
            ::wgpu::CurrentSurfaceTexture::Validation => Self::Validation,
        }
    }
    #[cfg(incular_d3d11)]
    pub(crate) fn of_native(result: &wgpu::CurrentSurfaceTexture) -> Self {
        match result {
            wgpu::CurrentSurfaceTexture::Success(_) => Self::Ready,
            wgpu::CurrentSurfaceTexture::Lost => Self::Lost,
        }
    }

    /// The real decision code: production acquisition and headless tests
    /// both run injected or observed statuses through this function.
    #[must_use]
    pub const fn disposition(&self) -> AcquisitionDisposition {
        match self {
            Self::Ready => AcquisitionDisposition::Present {
                reconfigure_after_present: false,
            },
            Self::ReadySuboptimal => AcquisitionDisposition::Present {
                reconfigure_after_present: true,
            },
            Self::Timeout => AcquisitionDisposition::Deferred(FrameSkipReason::AcquisitionTimeout),
            Self::Occluded => AcquisitionDisposition::Deferred(FrameSkipReason::SurfaceOccluded),
            Self::Outdated => {
                AcquisitionDisposition::Deferred(FrameSkipReason::SurfaceReconfigured)
            }
            Self::Lost => AcquisitionDisposition::Deferred(FrameSkipReason::SurfaceRecreated),
            Self::Validation => AcquisitionDisposition::Failed,
        }
    }
}

/// One retained picture's share of a frame's draws: how many draw batches
/// it started. Draws that joined a batch an earlier picture started are
/// not counted again, so a picture with many sources between two
/// joinable ones is what breaks batching.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawSource {
    /// The picture layer whose commands started the batches.
    pub picture: incular_painting::LayerId,
    pub batches: u32,
}
