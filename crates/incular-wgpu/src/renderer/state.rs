use super::*;
#[cfg(incular_d3d11)]
use crate::d3d11 as wgpu;
use crate::resources::NativeGpuSurface;
use crate::surface::{configure_new_surface, configure_surface};
use incular_core::fast_hash::FastHashMap;
use std::collections::HashSet;
#[cfg(feature = "gpu-profiling")]
use std::collections::VecDeque;

/// Owns one window's surface, transient buffers, and retained compositor
/// caches. Device-level resources are borrowed from [`SharedGpuContext`].
/// Colors and coverage are straight alpha and use ordinary source-alpha
/// blending.
pub struct WgpuRenderer {
    pub(super) shared: SharedGpuContext,
    pub(super) preparing_nested: bool,
    pub(crate) view_charge: Arc<crate::resources::ViewCharge>,
    pub(super) renderer_ticket: Arc<()>,
    pub(super) window_gpu: WindowGpuState,
    pub(super) device: wgpu::Device,
    pub(super) queue: wgpu::Queue,
    #[cfg(feature = "gpu-profiling")]
    pub(super) gpu_profiler: GpuProfiler,
    /// Armed by `render_composited`; consumed by the next top-level pass.
    #[cfg(feature = "gpu-profiling")]
    pub(super) profiler_next_pass: bool,
    /// Renderer frame ids waiting for `wgpu-profiler`'s asynchronous mapping.
    #[cfg(feature = "gpu-profiling")]
    pub(super) profiler_frames: VecDeque<u64>,
    pub(super) latest_gpu_timing: Option<GpuFrameTimings>,
    pub(super) capture_requested: bool,
    pub(super) present_gate: Option<Arc<crate::PresentGate>>,
    /// The scene (and scale) the surface currently shows, while its
    /// contents are known to be intact. A frame asking for the same scene
    /// again is settled as [`FrameOutcome::Unchanged`] without any GPU work.
    pub(super) presented_scene: Option<PresentedScene>,
    #[cfg(not(incular_d3d11))]
    pub(super) scroll_reuse: super::scroll_reuse::ScrollReuse,
    /// Slots of the scene lowered last; see `slots.rs`.
    pub(super) slots: super::slots::SlotFrame,
    /// The slot draws being lowered belong to: zero outside every slot
    /// and inside isolated groups, which render without the table.
    pub(super) lowering_slot: u32,
    /// The GPU slot table this window's draws read.
    pub(super) slot_buffer: wgpu::Buffer,
    #[cfg(not(incular_d3d11))]
    pub(super) slot_page: wgpu::Texture,
    /// Binds `slot_buffer` to register b13 for the scene pass.
    #[cfg(incular_d3d11)]
    pub(super) slot_bind_group: wgpu::BindGroup,
    /// Alpha of the opacity slot whose group the next `PushOpacity` opens.
    pub(super) slot_opacity: Option<f32>,
    pub(super) last_capture: Option<Result<CapturedFrame, String>>,
    pub(super) owned_layer_images: Arc<std::sync::atomic::AtomicUsize>,
    pub(super) capture_supported: bool,
    pub(super) rectangle_pipeline: DeferredPipeline,
    pub(super) text_pipeline: DeferredPipeline,
    pub(super) clear_text_pipeline: DeferredPipeline,
    pub(super) snapped_text_pipeline: DeferredPipeline,
    pub(super) snapped_clear_text_pipeline: DeferredPipeline,
    #[cfg(not(incular_d3d11))]
    pub(super) tiles: super::tile_raster::TileRaster,
    pub(super) table_pipeline: Option<crate::image_tables::TablePipeline>,
    pub(super) image_tables: FastHashMap<crate::image_tables::ImageTable, wgpu::BindGroup>,
    pub(super) image_pipeline: DeferredPipeline,
    pub(super) filtered_image_pipeline: DeferredPipeline,
    pub(super) yuv_image_pipeline: DeferredPipeline,
    pub(super) rounded_rect_pipeline: DeferredPipeline,
    pub(super) square_rect_pipeline: DeferredPipeline,
    pub(super) solid_rounded_rect_pipeline: DeferredPipeline,
    pub(super) solid_square_rect_pipeline: DeferredPipeline,
    pub(super) path_pipeline: DeferredPipeline,
    pub(super) vertex_mesh_pipeline: DeferredPipeline,
    pub(super) filtered_path_pipeline: DeferredPipeline,
    pub(super) erase_path_pipeline: DeferredPipeline,
    pub(super) src_in_rgb_path_pipeline: DeferredPipeline,
    pub(super) erase_alpha_path_pipeline: DeferredPipeline,
    pub(super) dst_atop_rgb_path_pipeline: DeferredPipeline,
    pub(super) add_alpha_path_pipeline: DeferredPipeline,
    pub(super) src_out_rgb_path_pipeline: DeferredPipeline,
    pub(super) src_out_alpha_path_pipeline: DeferredPipeline,
    pub(super) covered_path_blend_pipelines:
        [DeferredPipeline; crate::pipelines::COVERED_PATH_BLEND_MODES.len()],
    pub(super) convex_path_pipeline: DeferredPipeline,
    pub(super) composite_pipeline: DeferredPipeline,
    pub(super) straight_alpha_present_pipeline: DeferredPipeline,
    pub(super) fixed_blend_pipelines: Vec<DeferredPipeline>,
    pub(super) blur_pipeline: DeferredPipeline,
    pub(super) resample_pipeline: DeferredPipeline,
    pub(super) alpha_blur_pipeline: DeferredPipeline,
    pub(super) alpha_resample_pipeline: DeferredPipeline,
    pub(super) color_matrix_pipeline: DeferredPipeline,
    pub(super) blend_pipeline: DeferredPipeline,
    pub(super) stencil_rrect_increment_pipeline: DeferredPipeline,
    pub(super) stencil_rrect_decrement_pipeline: DeferredPipeline,
    pub(super) stencil_path_increment_pipeline: DeferredPipeline,
    pub(super) stencil_path_decrement_pipeline: DeferredPipeline,
    pub(super) mesh: wgpu::Buffer,
    pub(super) instances: wgpu::Buffer,
    pub(super) instance_capacity: usize,
    pub(super) glyph_instances: wgpu::Buffer,
    #[cfg(not(incular_d3d11))]
    pub(super) indirect_glyphs: super::indirect_glyphs::IndirectGlyphs,
    pub(super) image_instances: wgpu::Buffer,
    pub(super) image_instance_capacity: usize,
    pub(super) rounded_rect_instances: wgpu::Buffer,
    pub(super) rounded_rect_instance_capacity: usize,
    pub(super) path_instances: wgpu::Buffer,
    pub(super) path_instance_capacity: usize,
    pub(super) composite_instances: wgpu::Buffer,
    pub(super) composite_instance_capacity: usize,
    pub(super) gpu_path_cache:
        incular_core::fast_hash::FastHashMap<PathMeshKey, super::mesh_arena::GpuPathMesh>,
    pub(super) mesh_arena: super::mesh_arena::MeshArena,
    /// Paths the renderer builds itself for oval clips and transformed
    /// rectangles, kept by shape and size so one shape keeps one identity
    /// (and one tessellated mesh) from frame to frame and across positions.
    pub(super) shape_paths: incular_core::fast_hash::FastHashMap<ShapePathKey, RetainedShapePath>,
    pub(super) gradient_bind_group_layout: wgpu::BindGroupLayout,
    pub(super) gradient_sampler: wgpu::Sampler,
    pub(super) gradient_cache: RendererImageCache<GradientResourceKey, Arc<SharedGpuGradient>>,
    pub(super) solid_gradient: GpuGradient,
    #[cfg(not(incular_d3d11))]
    pub(super) opacity_ramp: GpuGradient,
    pub(super) atlas_bind_group_layout: wgpu::BindGroupLayout,
    pub(super) atlas_sampler: wgpu::Sampler,
    pub(super) image_bind_group_layout: wgpu::BindGroupLayout,
    pub(super) image_samplers: FastHashMap<ImageSampling, wgpu::Sampler>,
    /// This window's image retention, coordinated with the shared owner
    /// through [`RendererImageCache`]: frame use is recorded locally
    /// without shared locks and flushed in one batch per frame.
    pub(super) image_cache: RendererImageCache<ImageId, GpuImage>,
    pub(super) composite_bind_group_layout: wgpu::BindGroupLayout,
    #[cfg(not(incular_d3d11))]
    pub(super) soft_clips: Vec<GpuSoftClip>,
    #[cfg(not(incular_d3d11))]
    pub(super) soft_clip_layout: wgpu::BindGroupLayout,
    #[cfg(not(incular_d3d11))]
    pub(super) no_soft_clip: SoftClipBindings,
    /// Created on the first pass that pushes a clip.
    #[cfg(not(incular_d3d11))]
    pub(super) soft_clip_table: Option<SoftClipTable>,
    pub(super) composite_sampler: wgpu::Sampler,
    pub(super) blur_bind_group_layout: wgpu::BindGroupLayout,
    pub(super) blur_sampler: wgpu::Sampler,
    pub(super) matrix_mip_sampler: wgpu::Sampler,
    pub(super) tiled_blur_samplers: [wgpu::Sampler; 2],
    /// `effect_param_slots` effect-pass parameter blocks,
    /// `effect_param_stride` bytes apart, bound with a dynamic offset.
    pub(super) blur_params: wgpu::Buffer,
    pub(super) effect_param_stride: u64,
    pub(super) effect_param_slots: u64,
    /// The next free slot of `blur_params`. Slots are not reused until the
    /// passes that read them are submitted.
    pub(super) effect_param_slot: u64,
    pub(super) blur_kernel_cache: FastHashMap<BlurKernelKey, BlurKernel>,
    pub(super) color_matrix_bind_group_layout: wgpu::BindGroupLayout,
    pub(super) color_matrix_sampler: wgpu::Sampler,
    pub(super) blend_bind_group_layout: wgpu::BindGroupLayout,
    pub(super) blend_sampler: wgpu::Sampler,
    pub(super) destination_targets: Option<DestinationTargets>,
    /// Full-surface retained scene target used only when the native compositor
    /// requires straight/postmultiplied RGB.
    pub(super) presentation_target: Option<OffscreenTarget>,
    pub(super) retained_layer_images:
        incular_core::fast_hash::FastHashMap<usize, super::layer_images::RetainedLayerImage>,
    pub(super) uniform_layer_images: super::layer_images::UniformLayerRasterCache,
    pub(super) offscreen_cache:
        incular_core::fast_hash::FastHashMap<incular_painting::LayerId, OffscreenCacheEntry>,
    pub(super) effect_cache:
        incular_core::fast_hash::FastHashMap<incular_painting::LayerId, EffectCacheEntry>,
    #[cfg(not(incular_d3d11))]
    pub(super) raw_image_mipper: Option<super::image_mips::RawImageMipper>,
    #[cfg(not(incular_d3d11))]
    pub(super) pending_image_mips: Vec<super::image_mips::PendingImageMip>,
    pub(super) offscreen_target_pool: OffscreenTargetPool,
    /// Clip stencils for offscreen passes, shared by pass size.
    pub(super) offscreen_stencils: StencilAttachments,
    pub(super) clip_stacks: super::clip_stacks::ClipStacks,
    /// Byte budget of the offscreen and effect caches, grown on thrash.
    pub(super) offscreen_budget: crate::cache_budget::OffscreenBudget,
    pub(super) device_generation: u64,
    pub(super) target_width: u32,
    pub(super) target_height: u32,
    pub(super) target_origin: Offset,
    /// The scene point at the surface's top left corner; see
    /// [`Self::set_scene_origin`].
    pub(super) scene_origin: Offset,
    pub(super) offscreen_nesting_depth: u64,
    /// Opacity of the folded layers enclosing the commands being lowered:
    /// applied to the one image such layers contain. 1 outside them.
    pub(super) content_opacity: f32,
    pub(super) image_paint_filter: Option<incular_painting::ColorFilter>,
    pub(super) image_paint_opacity: f32,
    /// This frame's backdrop captures in paint order, keyed for sharing.
    pub(super) backdrop_captures: incular_painting::BackdropCaptures,
    /// The render target lowering is painting into, for backdrop sharing:
    /// 0 for the frame, a fresh value for each isolated group.
    pub(super) backdrop_scope: u64,
    pub(super) next_backdrop_scope: u64,
    pub(super) canvas_group_count: u32,
    /// Backdrops captured this frame, by the stage that captured them, with
    /// the target pixels each covers.
    pub(super) backdrop_capture_targets: incular_core::fast_hash::FastHashMap<
        incular_painting::LayerId,
        (OffscreenTarget, PixelRect),
    >,
    /// The target pixels each capturing stage copies: its own filter input,
    /// grown during lowering to cover every stage that shares the capture.
    pub(super) backdrop_capture_regions:
        incular_core::fast_hash::FastHashMap<incular_painting::LayerId, PixelRect>,
    pub(super) atlas_pages: RendererGlyphPages<GpuAtlasPage>,
    /// Atlas pages with batches emitted this frame. Shared eviction skips
    /// these victims: replacing a page mid-frame would rebind already
    /// emitted batches to the replacement content at submit time.
    pub(super) frame_pinned_glyph_pages: HashSet<u16>,
    /// Masks prepared ahead for text just outside the clips.
    pub(super) glyph_prefetch: super::glyph_prefetch::GlyphPrefetch,
    /// Microseconds spent in `queue.submit` since the frame began encoding,
    /// reported as part of `RenderStats::submit_us`.
    pub(super) submit_us: u32,
    /// Lowered batches of unchanged pictures, drawn again next lowering.
    pub(super) picture_batches: PictureBatches,
    /// CPU staging for the six per-frame instance streams, kept between
    /// uploads so packing a frame reuses last frame's storage.
    pub(super) instance_staging: [Vec<u8>; 6],
    /// Deferred shrink targets for staging and shadow, zero when not due.
    pub(super) pending_trim: [usize; 12],
    /// Largest individual packed pass and largest submission extent.
    pub(super) instance_staging_peak: [usize; 6],
    pub(super) instance_shadow_peak: [usize; 6],
    /// Highest stream offset submitted since the last presentation, and the
    /// corresponding working set of the last presented frame (including
    /// retained replays that do not run CPU cache maintenance).
    pub(super) instance_gpu_peak: [usize; 6],
    pub(super) instance_gpu_last: [usize; 6],
    /// Known prefix of each stream and the buffer it belongs to. A single
    /// shadow covers every pass, even when the pass boundaries move.
    pub(super) instance_uploaded: [Vec<u8>; 6],
    pub(super) instance_uploaded_to: [Option<wgpu::Buffer>; 6],
    /// Lengths of the retained window batches' streams at buffer offset
    /// zero. Lives outside SlotFrame because layer captures temporarily
    /// replace that frame but write to the same buffers.
    pub(super) retained_instance_bytes: Option<[u64; 6]>,
    /// Where each stream's next upload goes, and the buffer that offset is
    /// in. Recorded passes are submitted together at the end of a frame
    /// and queue writes land before the submission, so every upload of a
    /// frame needs bytes of its own.
    pub(super) instance_cursor: [(Option<wgpu::Buffer>, u64); 6],
    /// Passes recorded since the last submission. See
    /// [`Self::flush_commands`].
    pub(super) commands: super::frame_commands::CommandSlot,
    pub(super) graph: super::frame_graph::FrameGraph,
    /// Small buffer writes waiting for the next submission.
    pub(super) uploads: super::upload_belt::UploadBelt,
    /// Scoped onto the render thread during lowering, returned before
    /// budget settlement. None only while a scope is active.
    pub(super) batch_scratch: Option<crate::batch_vecs::Spares>,
    /// Staging for single composite instances drawn outside a batch list.
    pub(super) composite_upload: Vec<u8>,
    /// When [`Self::trim_idle`] is due: set by every presented frame, taken
    /// by the trim.
    pub(super) idle_trim_at: Option<Instant>,
    pub(super) counters: GpuCounters,
    /// Spare stacks for `lower_commands_into`, one per nesting level.
    pub(super) lowering_stacks: Vec<super::lowering::LoweringStacks>,
    pub(super) color_glyph_run: super::color_glyph_run::ColorGlyphRun,
    /// Pictures that started draws in the last lowered frame, while
    /// attribution is on (`set_draw_attribution`).
    pub(super) draw_sources: Option<Vec<crate::DrawSource>>,
}
impl Deref for WgpuRenderer {
    type Target = WindowGpuState;

    fn deref(&self) -> &Self::Target {
        &self.window_gpu
    }
}
impl DerefMut for WgpuRenderer {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.window_gpu
    }
}
impl WgpuRenderer {
    pub(super) fn scene_background_clear(&self) -> wgpu::Color {
        let [red, green, blue, alpha] = incular_painting::working_rgba(self.background_color);
        wgpu::Color {
            r: f64::from(red * alpha),
            g: f64::from(green * alpha),
            b: f64::from(blue * alpha),
            a: f64::from(alpha),
        }
    }

    /// Creates a renderer retaining its native window through an owned target.
    pub async fn new(
        target: WindowSurfaceTarget,
        size: PhysicalSize,
        transparency_mode: TransparencyMode,
        background_color: Color,
    ) -> Result<Self, RendererError> {
        let shared = SharedGpuContext::new(target.clone(), transparency_mode).await?;
        Self::new_with_shared(shared, target, size, transparency_mode, background_color).await
    }
    /// Creates a renderer for one native window using an existing shared GPU
    /// device context. No `wgpu::Instance`, adapter, device, or queue is
    /// recreated by this method.
    pub async fn new_with_shared(
        shared: SharedGpuContext,
        target: WindowSurfaceTarget,
        size: PhysicalSize,
        transparency_mode: TransparencyMode,
        background_color: Color,
    ) -> Result<Self, RendererError> {
        let surface = shared.create_surface(target.clone())?;
        let device = shared.inner.device.clone();
        let queue = shared.inner.queue.clone();
        let texture_limit = device.limits().max_texture_dimension_2d;
        if texture_limit < u32::from(ATLAS_PAGE_SIZE) {
            return Err(RendererError::GlyphAtlasPageTooLarge {
                page: ATLAS_PAGE_SIZE,
                limit: texture_limit,
            });
        }
        let capabilities = surface.get_capabilities(&shared.inner.adapter);
        let mut config = surface
            .get_default_config(&shared.inner.adapter, size.width.max(1), size.height.max(1))
            .ok_or(RendererError::SurfaceConfigurationUnsupported)?;
        let alpha_plan = SurfaceAlphaPlan::select(transparency_mode, &capabilities.alpha_modes)
            .map_err(RendererError::SurfaceAlpha)?;
        config.alpha_mode = alpha_plan.composite_mode();
        config.format = select_surface_format(config.format, &capabilities.formats);
        // Retained windows submit only on change. Keeping one frame queued
        // avoids an extra full-size swapchain image on native backends.
        config.desired_maximum_frame_latency = 1;
        // Surface readback is optional in wgpu. Request it only when the
        // adapter advertises COPY_SRC; the renderer reports capture as
        // unavailable on surfaces that cannot be copied safely.
        let capture_supported = surface_capture_supported(&capabilities, config.format);
        if capture_supported {
            config.usage |= wgpu::TextureUsages::COPY_SRC;
        }
        #[cfg(all(windows, feature = "dx12"))]
        let (surface, composition) = super::native_animation::Composition::attach(
            &shared,
            &target,
            surface,
            &config,
            background_color,
        );
        if !size.is_zero() {
            configure_new_surface(&surface, &device, &config)?;
        }
        // Device-level resources (layouts, samplers, unit quad, gradient LUT,
        // and deferred pipelines) are shared by all windows on a target format.
        // Pipelines compile on first use; validation failures propagate as
        // labeled renderer errors rather than uncaptured-error panics.
        let pipelines = match shared.pipeline_resources(config.format) {
            Some(pipelines) => pipelines,
            None => {
                let created =
                    create_shared_pipeline_resources(&device, &queue, config.format).await?;
                #[cfg(not(any(incular_d3d11, target_arch = "wasm32")))]
                created.warm_window_pipelines();
                shared.register_pipeline_resources(config.format, created);
                shared
                    .pipeline_resources(config.format)
                    .expect("pipeline resources were just registered")
            }
        };
        Self::from_shared_pipeline_resources(
            shared,
            Some(NativeGpuSurface {
                target,
                surface,
                #[cfg(all(windows, feature = "dx12"))]
                composition,
            }),
            config,
            alpha_plan,
            transparency_mode,
            background_color,
            size,
            device,
            queue,
            pipelines,
        )
    }
    /// Creates an offscreen-only renderer for retained layer images. It
    /// does not open a native window or configure a swapchain.
    pub async fn new_headless() -> Result<Self, RendererError> {
        Self::new_headless_with_shared(SharedGpuContext::new_headless(false).await?).await
    }

    /// [`Self::new_headless`] on the renderer that draws with the CPU: WARP
    /// on Windows and Mesa's lavapipe on Linux. Its pictures do not depend on
    /// the machine's GPU. Where the system has none, as on macOS, this uses
    /// the GPU.
    ///
    /// Every system's own text looks a little different, so `hinting` says
    /// which one's to draw.
    pub async fn new_headless_software(hinting: GlyphHinting) -> Result<Self, RendererError> {
        let shared = SharedGpuContext::new_headless(true).await?;
        shared.set_glyph_hinting(hinting);
        Self::new_headless_with_shared(shared).await
    }

    /// Creates an offscreen renderer sharing a device and its caches with
    /// other surfaces or offscreen renderers.
    pub async fn new_headless_with_shared(shared: SharedGpuContext) -> Result<Self, RendererError> {
        let device = shared.inner.device.clone();
        let queue = shared.inner.queue.clone();
        let texture_limit = device.limits().max_texture_dimension_2d;
        if texture_limit < u32::from(ATLAS_PAGE_SIZE) {
            return Err(RendererError::GlyphAtlasPageTooLarge {
                page: ATLAS_PAGE_SIZE,
                limit: texture_limit,
            });
        }
        let size = PhysicalSize::new(0, 0);
        // Scene shaders already emit encoded working-space color. Unlike a
        // constrained surface, headless rendering can always avoid a second
        // sRGB encode by choosing the ordinary unorm attachment.
        let format = if cfg!(incular_d3d11) {
            // The only format its readback knows.
            wgpu::TextureFormat::Bgra8Unorm
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };
        let alpha_plan = SurfaceAlphaPlan::select(
            TransparencyMode::Transparent,
            &[wgpu::CompositeAlphaMode::PreMultiplied],
        )
        .map_err(RendererError::SurfaceAlpha)?;
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            format,
            width: 1,
            height: 1,
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: alpha_plan.composite_mode(),
            view_formats: Vec::new(),
            color_space: Default::default(),
            desired_maximum_frame_latency: 1,
        };
        if shared.pipeline_resources(format).is_none() {
            shared.register_pipeline_resources(
                format,
                create_shared_pipeline_resources(&device, &queue, format).await?,
            );
        }
        let pipelines = shared
            .pipeline_resources(format)
            .expect("registered headless pipelines");
        Self::from_shared_pipeline_resources(
            shared,
            None,
            config,
            alpha_plan,
            TransparencyMode::Transparent,
            Color::TRANSPARENT,
            size,
            device,
            queue,
            pipelines,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "constructor takes each owned handle once and moves it into the struct literal"
    )]
    pub(super) fn from_shared_pipeline_resources(
        shared: SharedGpuContext,
        native: Option<NativeGpuSurface>,
        config: wgpu::SurfaceConfiguration,
        alpha_plan: SurfaceAlphaPlan,
        transparency_mode: TransparencyMode,
        background_color: Color,
        size: PhysicalSize,
        device: wgpu::Device,
        queue: wgpu::Queue,
        pipelines: Arc<SharedPipelineResources>,
    ) -> Result<Self, RendererError> {
        let instances = create_instance_buffer(&device, 1);
        let glyph_instances = create_glyph_buffer(&device, size_of::<GpuGlyphInstance>());
        let image_instances = create_image_buffer(&device, 1);
        let rounded_rect_instances = create_rrect_buffer(&device, 1);
        let path_instances = create_path_instance_buffer(&device, 1);
        let composite_instances = create_composite_buffer(&device, 1);
        let slot_buffer = crate::pipelines::create_slot_buffer(&device);
        #[cfg(not(incular_d3d11))]
        let slot_page = super::slots::page(&device, 0);
        // Direct3D 11 binds a constant buffer only once it holds data.
        // An array here would embed 64 KiB of zeros in every app.
        #[cfg(incular_d3d11)]
        queue.write_buffer(
            &slot_buffer,
            0,
            &vec![0; crate::pipelines::SLOT_TABLE_BYTES as usize],
        );
        let effect_param_stride = effect_param_stride(&device);
        let blur_params = create_effect_params(&device, effect_param_stride * EFFECT_PARAM_SLOTS);
        let target_width = config.width;
        let target_height = config.height;
        let device_generation = shared.inner.device_generation;
        let capture_supported = config.usage.contains(wgpu::TextureUsages::COPY_SRC)
            && capture_format_supported(config.format);
        #[cfg(feature = "gpu-profiling")]
        let gpu_profiler = create_gpu_profiler(&device)?;
        let renderer = Self {
            preparing_nested: false,
            #[cfg(not(incular_d3d11))]
            tiles: super::tile_raster::TileRaster::new(&device, &shared.inner.adapter),
            view_charge: shared.register_view(),
            renderer_ticket: Arc::clone(&shared.inner.renderer_tickets),
            present_gate: None,
            mesh_arena: super::mesh_arena::MeshArena::new(&device, &shared.inner.adapter),
            shared,
            window_gpu: WindowGpuState {
                native,
                config,
                transparency_mode,
                background_color,
                alpha_plan,
                stencil: None,
                presentation: WindowGpuPresentation::new(size),
                headless_frame: None,
            },
            device: device.clone(),
            queue,
            #[cfg(feature = "gpu-profiling")]
            gpu_profiler,
            #[cfg(feature = "gpu-profiling")]
            profiler_next_pass: false,
            #[cfg(feature = "gpu-profiling")]
            profiler_frames: VecDeque::new(),
            latest_gpu_timing: None,
            capture_requested: false,
            presented_scene: None,
            #[cfg(not(incular_d3d11))]
            scroll_reuse: Default::default(),
            slots: super::slots::SlotFrame::default(),
            lowering_slot: 0,
            slot_buffer: slot_buffer.clone(),
            #[cfg(not(incular_d3d11))]
            slot_page: slot_page.clone(),
            #[cfg(incular_d3d11)]
            slot_bind_group: crate::pipelines::slot_bind_group(&device, &slot_buffer),
            slot_opacity: None,
            last_capture: None,
            owned_layer_images: Arc::default(),
            capture_supported,
            rectangle_pipeline: pipelines.rectangle_pipeline.clone(),
            text_pipeline: pipelines.text_pipeline.clone(),
            clear_text_pipeline: pipelines.clear_text_pipeline.clone(),
            snapped_text_pipeline: pipelines.snapped_text_pipeline.clone(),
            snapped_clear_text_pipeline: pipelines.snapped_clear_text_pipeline.clone(),
            table_pipeline: pipelines.table_pipeline.clone(),
            image_tables: FastHashMap::default(),
            image_pipeline: pipelines.image_pipeline.clone(),
            filtered_image_pipeline: pipelines.filtered_image_pipeline.clone(),
            yuv_image_pipeline: pipelines.yuv_image_pipeline.clone(),
            rounded_rect_pipeline: pipelines.rounded_rect_pipeline.clone(),
            square_rect_pipeline: pipelines.square_rect_pipeline.clone(),
            solid_rounded_rect_pipeline: pipelines.solid_rounded_rect_pipeline.clone(),
            solid_square_rect_pipeline: pipelines.solid_square_rect_pipeline.clone(),
            path_pipeline: pipelines.path_pipeline.clone(),
            vertex_mesh_pipeline: pipelines.vertex_mesh_pipeline.clone(),
            filtered_path_pipeline: pipelines.filtered_path_pipeline.clone(),
            erase_path_pipeline: pipelines.erase_path_pipeline.clone(),
            src_in_rgb_path_pipeline: pipelines.src_in_rgb_path_pipeline.clone(),
            erase_alpha_path_pipeline: pipelines.erase_alpha_path_pipeline.clone(),
            dst_atop_rgb_path_pipeline: pipelines.dst_atop_rgb_path_pipeline.clone(),
            add_alpha_path_pipeline: pipelines.add_alpha_path_pipeline.clone(),
            src_out_rgb_path_pipeline: pipelines.src_out_rgb_path_pipeline.clone(),
            src_out_alpha_path_pipeline: pipelines.src_out_alpha_path_pipeline.clone(),
            covered_path_blend_pipelines: pipelines.covered_path_blend_pipelines.clone(),
            convex_path_pipeline: pipelines.convex_path_pipeline.clone(),
            composite_pipeline: pipelines.composite_pipeline.clone(),
            straight_alpha_present_pipeline: pipelines.straight_alpha_present_pipeline.clone(),
            fixed_blend_pipelines: pipelines.fixed_blend_pipelines.clone(),
            blur_pipeline: pipelines.blur_pipeline.clone(),
            resample_pipeline: pipelines.resample_pipeline.clone(),
            alpha_blur_pipeline: pipelines.alpha_blur_pipeline.clone(),
            alpha_resample_pipeline: pipelines.alpha_resample_pipeline.clone(),
            color_matrix_pipeline: pipelines.color_matrix_pipeline.clone(),
            blend_pipeline: pipelines.blend_pipeline.clone(),
            stencil_rrect_increment_pipeline: pipelines.stencil_rrect_increment_pipeline.clone(),
            stencil_rrect_decrement_pipeline: pipelines.stencil_rrect_decrement_pipeline.clone(),
            stencil_path_increment_pipeline: pipelines.stencil_path_increment_pipeline.clone(),
            stencil_path_decrement_pipeline: pipelines.stencil_path_decrement_pipeline.clone(),
            mesh: pipelines.mesh.clone(),
            instances,
            instance_capacity: 1,
            glyph_instances,
            #[cfg(not(incular_d3d11))]
            indirect_glyphs: super::indirect_glyphs::IndirectGlyphs::new(&device),
            image_instances,
            image_instance_capacity: 1,
            rounded_rect_instances,
            rounded_rect_instance_capacity: 1,
            path_instances,
            path_instance_capacity: 1,
            composite_instances,
            composite_instance_capacity: 1,
            gpu_path_cache: Default::default(),
            shape_paths: Default::default(),
            gradient_bind_group_layout: pipelines.gradient_bind_group_layout.clone(),
            gradient_sampler: pipelines.gradient_sampler.clone(),
            gradient_cache: RendererImageCache::new(),
            solid_gradient: pipelines.solid_gradient.clone(),
            #[cfg(not(incular_d3d11))]
            opacity_ramp: pipelines.opacity_ramp.clone(),
            atlas_bind_group_layout: pipelines.atlas_bind_group_layout.clone(),
            atlas_sampler: pipelines.atlas_sampler.clone(),
            image_bind_group_layout: pipelines.image_bind_group_layout.clone(),
            image_samplers: pipelines.image_samplers.clone(),
            image_cache: RendererImageCache::new(),
            composite_bind_group_layout: pipelines.composite_bind_group_layout.clone(),
            #[cfg(not(incular_d3d11))]
            soft_clips: Vec::new(),
            #[cfg(not(incular_d3d11))]
            soft_clip_layout: pipelines.soft_clip_layout.clone(),
            #[cfg(not(incular_d3d11))]
            no_soft_clip: SoftClipTable::new(
                &device,
                &pipelines.soft_clip_layout,
                1,
                &slot_buffer,
                &slot_page,
            )
            .bindings,
            #[cfg(not(incular_d3d11))]
            soft_clip_table: None,
            composite_sampler: pipelines.composite_sampler.clone(),
            blur_bind_group_layout: pipelines.blur_bind_group_layout.clone(),
            blur_sampler: pipelines.blur_sampler.clone(),
            matrix_mip_sampler: pipelines.matrix_mip_sampler.clone(),
            tiled_blur_samplers: pipelines.tiled_blur_samplers.clone(),
            blur_params,
            effect_param_stride,
            effect_param_slots: EFFECT_PARAM_SLOTS,
            effect_param_slot: 0,
            blur_kernel_cache: FastHashMap::default(),
            color_matrix_bind_group_layout: pipelines.color_matrix_bind_group_layout.clone(),
            color_matrix_sampler: pipelines.color_matrix_sampler.clone(),
            blend_bind_group_layout: pipelines.blend_bind_group_layout.clone(),
            blend_sampler: pipelines.blend_sampler.clone(),
            destination_targets: None,
            presentation_target: None,
            retained_layer_images: Default::default(),
            uniform_layer_images: Default::default(),
            offscreen_cache: Default::default(),
            effect_cache: Default::default(),
            #[cfg(not(incular_d3d11))]
            raw_image_mipper: None,
            #[cfg(not(incular_d3d11))]
            pending_image_mips: Vec::new(),
            offscreen_target_pool: OffscreenTargetPool::default(),
            offscreen_stencils: StencilAttachments::default(),
            clip_stacks: Default::default(),
            offscreen_budget: Default::default(),
            device_generation,
            target_width,
            target_height,
            target_origin: Offset::ZERO,
            scene_origin: Offset::ZERO,
            offscreen_nesting_depth: 0,
            content_opacity: 1.,
            image_paint_filter: None,
            image_paint_opacity: 1.,
            backdrop_captures: incular_painting::BackdropCaptures::new(),
            backdrop_scope: 0,
            next_backdrop_scope: 0,
            canvas_group_count: 0,
            backdrop_capture_targets: Default::default(),
            backdrop_capture_regions: Default::default(),
            atlas_pages: RendererGlyphPages::new(),
            frame_pinned_glyph_pages: HashSet::new(),
            glyph_prefetch: Default::default(),
            submit_us: 0,
            picture_batches: PictureBatches::default(),
            instance_staging: Default::default(),
            pending_trim: [0; 12],
            instance_staging_peak: [0; 6],
            instance_shadow_peak: [0; 6],
            instance_gpu_peak: [0; 6],
            instance_gpu_last: [0; 6],
            instance_uploaded: Default::default(),
            instance_uploaded_to: Default::default(),
            retained_instance_bytes: None,
            instance_cursor: Default::default(),
            commands: Default::default(),
            graph: Default::default(),
            uploads: Default::default(),
            batch_scratch: Some(Default::default()),
            composite_upload: Vec::new(),
            idle_trim_at: None,
            counters: GpuCounters::default(),
            lowering_stacks: Vec::new(),
            color_glyph_run: Default::default(),
            draw_sources: None,
        };
        #[cfg(all(not(incular_d3d11), not(target_arch = "wasm32")))]
        let renderer = {
            let mut renderer = renderer;
            if std::env::var("INCULAR_EXPERIMENTAL_SCROLL_REUSE").as_deref() == Ok("1") {
                renderer.set_experimental_scroll_reuse(true);
            }
            renderer
        };
        Ok(renderer)
    }
    /// Opts into compute-tiled rasterization for eligible hard-edge fills.
    /// Returns whether the active device supports this experiment. Existing
    /// retained pixels remain valid; new lowerings use the selected path.
    pub fn set_experimental_tile_raster(&mut self, enabled: bool) -> bool {
        #[cfg(not(incular_d3d11))]
        {
            self.tiles
                .select(&self.device, &self.shared.inner.adapter, enabled)
        }
        #[cfg(incular_d3d11)]
        {
            let _ = enabled;
            false
        }
    }

    /// Opts into bounded scroll-pixel reuse for eligible direct frames.
    /// Returns false if disabled or if this backend/surface cannot safely
    /// copy its frame. The default is always full redraw.
    pub fn set_experimental_scroll_reuse(&mut self, enabled: bool) -> bool {
        #[cfg(incular_d3d11)]
        {
            let _ = enabled;
            false
        }
        #[cfg(not(incular_d3d11))]
        {
            if enabled == self.scroll_reuse.enabled {
                return enabled;
            }
            if enabled
                && (self.shared.inner.gpu.is_lost()
                    || cfg!(target_arch = "wasm32")
                    || self.shared.inner.adapter.get_info().backend != wgpu::Backend::Vulkan
                    || !matches!(
                        self.config.format,
                        wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Bgra8Unorm
                    )
                    || !self.config.usage.contains(wgpu::TextureUsages::COPY_SRC)
                    || self.alpha_plan.requires_straight_alpha_conversion()
                    || self.window_gpu.native.as_ref().is_some_and(|native| {
                        !native
                            .surface
                            .get_capabilities(&self.shared.inner.adapter)
                            .usages
                            .contains(wgpu::TextureUsages::COPY_DST)
                    }))
            {
                return false;
            }
            let before = self.config.usage;
            if enabled {
                self.scroll_reuse.added_copy_dst = !before.contains(wgpu::TextureUsages::COPY_DST);
                self.config.usage.insert(wgpu::TextureUsages::COPY_DST);
            } else if self.scroll_reuse.added_copy_dst {
                self.config.usage.remove(wgpu::TextureUsages::COPY_DST);
                self.scroll_reuse.added_copy_dst = false;
            }
            self.scroll_reuse.enabled = enabled;
            self.scroll_reuse.invalidate();
            self.presented_scene = None;
            if self.window_gpu.presentation.configured
                && before != self.config.usage
                && !self.shared.inner.gpu.is_lost()
            {
                self.configure_frame_target(PhysicalSize::new(
                    self.config.width,
                    self.config.height,
                ));
            }
            enabled
        }
    }

    /// Records, per lowered frame, which retained picture started each
    /// draw batch, for [`Self::draw_sources`]. Off by default; diagnostics
    /// tools turn it on while they show draw calls.
    pub fn set_draw_attribution(&mut self, enabled: bool) {
        match (enabled, &self.draw_sources) {
            (true, None) => self.draw_sources = Some(Vec::new()),
            (false, Some(_)) => self.draw_sources = None,
            _ => {}
        }
    }

    /// The pictures that started draw batches in the last lowered frame,
    /// in painter order, one entry per visit. Empty unless
    /// [`Self::set_draw_attribution`] is on. A frame redrawn from the
    /// previous lowering keeps that lowering's sources.
    #[must_use]
    pub fn draw_sources(&self) -> &[crate::DrawSource] {
        self.draw_sources.as_deref().unwrap_or_default()
    }

    #[must_use]
    pub fn counters(&self) -> GpuCounters {
        let mut counters = self.counters_snapshot();
        counters.texture_upload_bytes += self
            .shared
            .inner
            .texture_upload_bytes
            .load(std::sync::atomic::Ordering::Relaxed);
        counters
    }
    pub(super) fn counters_snapshot(&self) -> GpuCounters {
        let mut counters = self.counters;
        counters.path_buffer_allocations = self.mesh_arena.allocations;
        counters.path_buffers = self.mesh_arena.buffers();
        counters.path_buffer_bytes = self.mesh_arena.reserved;
        counters.path_mesh_bytes = self.mesh_arena.occupied;
        // Pipeline counts belong to this format's shared device resources.
        // Deferred contracts do not count until compilation succeeds.
        counters.rectangle_pipeline_creations = u64::from(self.rectangle_pipeline.is_created())
            + u64::from(self.rounded_rect_pipeline.is_created())
            + u64::from(self.square_rect_pipeline.is_created())
            + u64::from(self.solid_rounded_rect_pipeline.is_created())
            + u64::from(self.solid_square_rect_pipeline.is_created());
        counters.text_pipeline_creations = u64::from(self.text_pipeline.is_created())
            + u64::from(self.clear_text_pipeline.is_created())
            + u64::from(self.snapped_text_pipeline.is_created())
            + u64::from(self.snapped_clear_text_pipeline.is_created());
        counters.image_pipeline_creations = u64::from(self.image_pipeline.is_created())
            + u64::from(self.filtered_image_pipeline.is_created())
            + u64::from(self.yuv_image_pipeline.is_created())
            + u64::from(
                self.table_pipeline
                    .as_ref()
                    .is_some_and(|p| p.pipeline.is_created()),
            );
        counters.local_image_tables = self.image_tables.len() as u64;
        counters.path_pipeline_creations = u64::from(self.path_pipeline.is_created())
            + u64::from(self.convex_path_pipeline.is_created())
            + u64::from(self.vertex_mesh_pipeline.is_created());
        counters.surface_present_pipeline_creations =
            u64::from(self.straight_alpha_present_pipeline.is_created());
        counters.composite_pipeline_creations = [
            &self.composite_pipeline,
            &self.blur_pipeline,
            &self.resample_pipeline,
            &self.alpha_blur_pipeline,
            &self.alpha_resample_pipeline,
            &self.color_matrix_pipeline,
            &self.blend_pipeline,
        ]
        .into_iter()
        .chain(self.fixed_blend_pipelines.iter())
        .filter(|pipeline| pipeline.is_created())
        .count() as u64;
        counters.stencil_pipeline_creations = [
            &self.stencil_rrect_increment_pipeline,
            &self.stencil_rrect_decrement_pipeline,
            &self.stencil_path_increment_pipeline,
            &self.stencil_path_decrement_pipeline,
        ]
        .into_iter()
        .filter(|pipeline| pipeline.is_created())
        .count() as u64;
        counters.local_image_entries = self.image_cache.len() as u64;
        counters.local_gradient_entries = self.gradient_cache.len() as u64;
        counters.local_glyph_page_bindings = self.atlas_pages.len() as u64;
        let atlas = self.shared.glyph_counters();
        counters.glyph_cache_hits = atlas.glyph_cache_hits;
        counters.glyph_cache_misses = atlas.glyph_cache_misses;
        counters.glyphs_rasterized = atlas.glyphs_rasterized;
        counters.glyphs_skipped = atlas.glyphs_skipped;
        counters.glyphs_prefetched = atlas.glyphs_prefetched;
        counters.glyph_prefetch_refusals = atlas.glyph_prefetch_refusals;
        counters.glyph_atlas_uploads = atlas.glyph_atlas_uploads;
        counters.glyph_atlas_pages = atlas.glyph_atlas_pages;
        counters.micro_glyph_rasters = atlas.micro_glyph_rasters;
        counters.small_glyph_rasters = atlas.small_glyph_rasters;
        counters.normal_glyph_rasters = atlas.normal_glyph_rasters;
        counters.large_glyph_rasters = atlas.large_glyph_rasters;
        counters.huge_glyph_rasters = atlas.huge_glyph_rasters;
        counters.oversize_glyph_rasters = atlas.oversize_glyph_rasters;
        counters.font_parser_cache_hits = atlas.font_parser_cache_hits;
        counters.font_parser_cache_misses = atlas.font_parser_cache_misses;
        counters.font_parser_evictions = atlas.font_parser_evictions;
        counters.rasterizer_errors = atlas.rasterizer_errors;
        counters.raster_time_total = atlas.raster_time_total;
        counters.oversize_cache_hits = atlas.oversize_cache_hits;
        counters.oversize_cache_misses = atlas.oversize_cache_misses;
        counters.glyph_budget_growths = atlas.glyph_budget_growths;
        counters.glyph_page_budget = atlas.glyph_page_budget;
        counters
    }
    /// The shared application-owned GPU context used by this window.
    #[must_use]
    pub fn shared_context(&self) -> SharedGpuContext {
        self.shared.clone()
    }
    /// Presentation state owned by this renderer's window only.
    #[must_use]
    pub const fn window_gpu_state(&self) -> &WindowGpuState {
        &self.window_gpu
    }
    /// Returns effect cache state for the latest lowered command stream.
    /// This is intentionally textual and exposes no GPU handles; it is useful
    /// alongside `LayerTree::debug_tree()` when diagnosing retained effects.
    #[must_use]
    pub fn effect_debug_tree(&self, list: &DisplayList, scale_factor: f64) -> String {
        let scale = normalized_scale(scale_factor);
        let mut out = String::new();
        for command in incular_rendering::expand_pictures(list.commands()) {
            match command {
                PaintCommand::PushBlur {
                    layer,
                    blur,
                    bounds,
                    placement,
                    ..
                } => {
                    let source_warm = self.offscreen_cache.contains_key(layer);
                    let result = self.effect_cache.get(layer);
                    let physical = result
                        .map(|entry| (entry.width, entry.height))
                        .unwrap_or_else(|| {
                            let support = placement
                                .as_deref()
                                .map_or(*blur, |p| blur.projected_support(*p));
                            physical_debug_size(
                                blur_bounds(*bounds, support.sigma_x, support.sigma_y),
                                scale,
                            )
                        });
                    let _ = writeln!(
                        out,
                        "Blur#{layer:?} sigma=({:.3},{:.3}) source_cache={} blur_cache={} physical_bounds={}x{}",
                        blur.sigma_x,
                        blur.sigma_y,
                        if source_warm { "warm" } else { "cold" },
                        if blur.sigma_x <= f32::EPSILON && blur.sigma_y <= f32::EPSILON {
                            "identity"
                        } else if result.is_some() {
                            "warm"
                        } else {
                            "cold"
                        },
                        physical.0,
                        physical.1,
                    );
                }
                PaintCommand::PushDropShadow {
                    layer,
                    shadow,
                    bounds,
                    ..
                } => {
                    let source_warm = self.offscreen_cache.contains_key(layer);
                    let result = self.effect_cache.get(layer);
                    let physical = result
                        .map(|entry| (entry.width, entry.height))
                        .unwrap_or_else(|| {
                            physical_debug_size(
                                blur_bounds(*bounds, shadow.sigma_x, shadow.sigma_y),
                                scale,
                            )
                        });
                    let _ = writeln!(
                        out,
                        "DropShadow#{layer:?} sigma=({:.3},{:.3}) offset=({:.3},{:.3}) source_cache={} mask_cache={} physical_bounds={}x{}",
                        shadow.sigma_x,
                        shadow.sigma_y,
                        shadow.offset.x,
                        shadow.offset.y,
                        if source_warm { "warm" } else { "cold" },
                        if shadow.sigma_x <= f32::EPSILON && shadow.sigma_y <= f32::EPSILON {
                            "identity"
                        } else if result.is_some() {
                            "warm"
                        } else {
                            "cold"
                        },
                        physical.0,
                        physical.1,
                    );
                }
                PaintCommand::PushColorFilter { layer, filter, .. } => {
                    let source_warm = self.offscreen_cache.contains_key(layer);
                    let result = self.effect_cache.get(layer);
                    let matrix = filter.to_matrix();
                    let cache = if filter.is_identity() {
                        "identity"
                    } else if result.is_some() {
                        "warm"
                    } else {
                        "cold"
                    };
                    let _ = writeln!(
                        out,
                        "ColorMatrix#{layer:?} source_cache={} stage_cache={} m00={:.3} m11={:.3} m22={:.3} m33={:.3}",
                        if source_warm { "warm" } else { "cold" },
                        cache,
                        matrix[0],
                        matrix[6],
                        matrix[12],
                        matrix[18],
                    );
                }
                PaintCommand::PushBlend { layer, mode, .. } => {
                    let source_warm = self.offscreen_cache.contains_key(layer);
                    let _ = writeln!(
                        out,
                        "Blend#{layer:?} mode={mode:?} source_cache={} path={}",
                        if source_warm { "warm" } else { "cold" },
                        if mode.requires_destination_read() {
                            "destination-read"
                        } else {
                            "fixed-function-compatible"
                        },
                    );
                }
                _ => {}
            }
        }
        out
    }
    #[must_use]
    pub fn physical_size(&self) -> PhysicalSize {
        self.window_gpu.presentation.physical_size
    }
    /// True while a native visual owns the last timed scene. The host
    /// compositor can sleep instead of scheduling intermediate redraws.
    #[must_use]
    pub fn native_animation_delegated(&self) -> bool {
        #[cfg(all(windows, feature = "dx12"))]
        return self
            .window_gpu
            .native
            .as_ref()
            .and_then(|n| n.composition.as_ref())
            .is_some_and(super::native_animation::Composition::active);
        #[cfg(not(all(windows, feature = "dx12")))]
        false
    }

    /// Shows the scene from `origin` on: that point, in the scene's logical
    /// coordinates, lands on the surface's top left corner. Zero by default.
    ///
    /// A window that shows one part of a larger scene, such as an open popup,
    /// draws that part's commands as they are. Wrapping them in a transform
    /// instead would misplace their effects, whose bounds are recorded in
    /// scene coordinates.
    pub fn set_scene_origin(&mut self, origin: Offset) {
        if self.scene_origin != origin {
            self.scene_origin = origin;
            #[cfg(not(incular_d3d11))]
            self.scroll_reuse.invalidate();
            self.presented_scene = None;
            self.slots.key = None;
        }
    }

    pub fn resize(&mut self, size: PhysicalSize) {
        #[cfg(not(incular_d3d11))]
        if size != self.physical_size() || size.is_zero() {
            self.scroll_reuse.invalidate();
        }
        if !self.window_gpu.presentation.resize(size) {
            return;
        }
        self.config.width = size.width;
        self.config.height = size.height;
        self.presented_scene = None;
        self.configure_frame_target(size);
        if self.window_gpu.stencil.take().is_some() {
            self.counters.stencil_texture_recreations += 1;
        }
        self.destination_targets = None;
        self.presentation_target = None;
        self.offscreen_stencils.clear();
        self.clip_stacks = Default::default();
        self.counters.surface_present_cached_bytes = 0;
        self.counters.blend_intermediate_cached_bytes = 0;
    }

    fn configure_frame_target(&mut self, size: PhysicalSize) {
        if let Some(native) = &self.window_gpu.native {
            configure_surface(&native.surface, &self.device, &self.config);
        } else {
            self.window_gpu.headless_frame =
                Some(self.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("headless frame"),
                    size: wgpu::Extent3d {
                        width: size.width,
                        height: size.height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.config.format,
                    usage: self.config.usage,
                    view_formats: &[],
                }));
        }
    }

    pub(super) fn refresh_surface_alpha_plan(&mut self) -> Result<(), RendererError> {
        let Some(native) = &self.window_gpu.native else {
            return Err(RendererError::SurfaceConfigurationUnsupported);
        };
        let capabilities = native.surface.get_capabilities(&self.shared.inner.adapter);
        let alpha_plan =
            SurfaceAlphaPlan::select(self.transparency_mode, &capabilities.alpha_modes)
                .map_err(RendererError::SurfaceAlpha)?;
        self.config.alpha_mode = alpha_plan.composite_mode();
        self.capture_supported = surface_capture_supported(&capabilities, self.config.format);
        self.config.usage.remove(wgpu::TextureUsages::COPY_SRC);
        if self.capture_supported {
            self.config.usage.insert(wgpu::TextureUsages::COPY_SRC);
        }
        #[cfg(not(incular_d3d11))]
        {
            self.scroll_reuse.invalidate();
            if self.scroll_reuse.enabled
                && (!capabilities
                    .usages
                    .contains(wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST)
                    || alpha_plan.requires_straight_alpha_conversion())
            {
                self.scroll_reuse.enabled = false;
                if self.scroll_reuse.added_copy_dst {
                    self.config.usage.remove(wgpu::TextureUsages::COPY_DST);
                    self.scroll_reuse.added_copy_dst = false;
                }
            }
        }
        self.presented_scene = None;
        if self.alpha_plan != alpha_plan {
            self.presentation_target = None;
            self.counters.surface_present_cached_bytes = 0;
        }
        self.alpha_plan = alpha_plan;
        Ok(())
    }
}

fn surface_capture_supported(
    capabilities: &wgpu::SurfaceCapabilities,
    format: wgpu::TextureFormat,
) -> bool {
    capabilities.usages.contains(wgpu::TextureUsages::COPY_SRC) && capture_format_supported(format)
}

/// Whether frames in this format can be read back for capture.
fn capture_format_supported(format: wgpu::TextureFormat) -> bool {
    matches!(
        format,
        wgpu::TextureFormat::Rgba8Unorm
            | wgpu::TextureFormat::Rgba8UnormSrgb
            | wgpu::TextureFormat::Bgra8Unorm
            | wgpu::TextureFormat::Bgra8UnormSrgb
    )
}

/// Bytes between effect parameter blocks: one block, rounded up to the
/// device's dynamic uniform offset alignment.
pub(super) fn create_effect_params(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("incular gaussian parameters"),
        size,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn effect_param_stride(device: &wgpu::Device) -> u64 {
    let size = std::mem::size_of::<GpuBlurParams>() as u64;
    let align = u64::from(device.limits().min_uniform_buffer_offset_alignment).max(1);
    size.div_ceil(align) * align
}

/// What the surface shows: a scene at a scale, with the slot table it was
/// presented with.
pub(super) type PresentedScene = (
    incular_painting::SceneRevision,
    f32,
    Option<incular_painting::SlotRevision>,
);
