// WGPU's nested resource types require additional depth for Send/Sync proofs.
#![recursion_limit = "256"]

//! Retained `wgpu` renderer for renderer-neutral Incular display lists.
//!
//! Shaping remains in `incular-text`. This crate rasterizes its glyph IDs at
//! physical DPI, retains their coverage masks in `R8Unorm` atlas textures, and
//! draws atlas-backed instanced quads in display-list order.
//!
//! The implementation is organized by ownership and rendering responsibility;
//! this module intentionally remains the stable public facade.

#[cfg(incular_d3d11)]
mod d3d11;
// `d3d11` with another backend feature renders through WGPU instead (see
// build.rs); the optional dependency is still enabled, and unused.
#[cfg(all(target_os = "windows", feature = "d3d11", not(incular_d3d11)))]
use windows as _;
// Only native WGPU pipeline creation blocks on its validation scope.
#[cfg(any(incular_d3d11, target_arch = "wasm32"))]
use pollster as _;

mod prelude {
    pub(crate) use crate::glyph_rasterizer::{GlyphHinting, RasterFont as Font};
    pub(crate) use bytemuck::{Pod, Zeroable};
    pub(crate) use incular_assets::FontId;
    pub(crate) use incular_config::TransparencyMode;
    pub(crate) use incular_core::fast_hash::FastHashMap;
    pub(crate) use incular_core::time::Instant;
    pub(crate) use incular_core::{Color, Offset, Rect, Size, Transform};
    pub(crate) use incular_image::{ImageHandle, ImageId};
    pub(crate) use incular_platform::PhysicalSize;
    pub(crate) use incular_rendering as incular_painting;
    pub(crate) use incular_rendering::{
        BlendMode, BlurProfile, Brush, ColorFilter, DisplayList, DropShadowEffect, FillRule,
        GaussianBlur, GlyphRun, GradientId, ImageSampling, LineCap, LineJoin, PaintCommand, Path,
        PathId, RRect, Stroke, blur_bounds, drop_shadow_bounds, gaussian_kernel_weights,
        normalize_opacity, normalize_sigma,
    };
    pub(crate) use kurbo::PathEl;
    pub(crate) use lyon_tessellation::{
        FillOptions, FillRule as LyonFillRule, FillTessellator, VertexBuffers, math::point,
        path::Path as LyonPath,
    };
    pub(crate) use std::collections::hash_map::Entry;
    pub(crate) use std::fmt::Write;
    pub(crate) use std::ops::{Deref, DerefMut};
    pub(crate) use std::sync::{Arc, Mutex};
    pub(crate) use std::time::Duration;
    #[cfg(not(incular_d3d11))]
    pub(crate) use wgpu::util::DeviceExt;
    #[cfg(feature = "gpu-profiling")]
    pub(crate) use wgpu_profiler::{GpuProfiler, GpuProfilerSettings, GpuTimerQueryResult};
}

#[cfg(not(incular_d3d11))]
mod affine_oval;
#[cfg(any(target_os = "linux", target_os = "android"))]
mod backend_policy;
mod batch_vecs;
mod batching;
mod bind_layouts;
#[cfg(not(incular_d3d11))]
mod built_in_shaders;
mod cache_budget;
mod color_glyphs;
mod compositor;
mod compound_aa;
mod constants;
#[cfg(not(incular_d3d11))]
mod convex_clip;
mod deferred_pipeline;
mod diagnostics;
#[cfg(not(incular_d3d11))]
mod driver_workarounds;
#[cfg(all(windows, feature = "dx12", not(feature = "static-dxc")))]
mod dx12_compiler;
mod external_texture;
mod geometry;
mod glyph_position;
mod glyph_rasterizer;
mod glyph_uploads;
mod glyphs;
#[cfg(target_os = "linux")]
mod gpu_preload;
#[cfg(any(target_os = "linux", target_os = "android"))]
mod gpu_startup;
#[cfg(not(incular_d3d11))]
mod hard_curve;
mod image_pages;
mod image_tables;
mod memory_report;
mod pipelines;
#[cfg(incular_precompiled)]
mod precompiled_shaders;
#[cfg(not(target_arch = "wasm32"))]
mod preparation;
mod present_gate;
mod render_passes;
mod render_plan;
mod renderer;
mod resources;
mod surface;

/// The `wgpu` this renderer uses, whose types [`GpuDevice`] lends out. A build
/// that renders through native Direct3D 11 has none.
#[cfg(not(incular_d3d11))]
pub use ::wgpu;
pub use batching::{BatchPlan, RectangleBatch, RectangleInstance};
pub use diagnostics::{
    AcquisitionDisposition, CapturedFrame, DrawCallBreakdown, DrawSource, FrameOutcome,
    FrameSkipReason, GpuCounters, GpuFrameTimings, RenderStats, RendererError,
    SurfaceAcquisitionStatus, unsupported_effect,
};
#[cfg(all(target_os = "linux", feature = "vulkan"))]
pub use external_texture::{DmaBuf, DmaBufPlane};
pub use external_texture::{
    GpuDevice, GpuTexture, GpuTextureError, GpuTextureSource, RgbLayout, TextureAlpha, YuvColor,
    YuvLayout, YuvMatrix, YuvPlane, YuvRange, external_texture,
};
pub use geometry::{PathMesh, tessellate_hairline, tessellate_path};
pub use glyph_rasterizer::GlyphHinting;
pub use glyphs::{
    AtlasEntry, CoverageHistogram, GLYPH_ATLAS_PADDING, GlyphAtlas, GlyphAtlasClass,
    GlyphAtlasMemory, GlyphCacheKey, GlyphInstanceKey, GlyphPrefetch, GlyphRasterDebug,
    GlyphRasterRequest, GlyphSizeClass, RasterizedGlyph, RendererGlyphPages, coverage_histogram,
};
#[cfg(target_os = "linux")]
pub use gpu_preload::GpuPreload;
pub use memory_report::{GpuAllocatorSummary, GpuMemoryEntry, live_decoded_images};
pub use present_gate::PresentGate;
mod picture_capture;
pub use incular_rendering::PictureCaptureError;
pub use picture_capture::PictureCapture;
pub use renderer::{LayerGpuImage, PrefetchBudget, WgpuRenderer};
#[cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]
pub use renderer::{ShaderWarmUp, ShaderWarmUpError};
pub use resources::{
    CachedTexture, DeviceCacheUsage, GradientResourceKey, LocalImageRetention,
    ReclaimStaleTextures, RendererImageCache, RendererImageEntry, SHARED_GRADIENT_TEXEL_BYTES,
    SharedGpuContext, SharedGpuDiagnostics, SharedGpuResourceId, SharedGpuResourceRegistry,
    SharedImageMaintenance, SharedTextureAcquisition, SharedTextureBudget, SharedTextureCache,
    SharedTextureCounters, SharedTextureEviction, WindowGpuPresentation, WindowGpuState,
    prune_vacant_glyph_page_slots, retire_glyph_page_resources, shared_image_texture_bytes,
};
pub use surface::{
    SurfaceAlphaError, SurfaceAlphaPlan, SurfaceAlphaRepresentation, WindowSurfaceTarget,
    select_surface_format,
};

pub(crate) use compositor::*;
pub(crate) use constants::*;
pub(crate) use deferred_pipeline::DeferredPipeline;
#[cfg(feature = "gpu-profiling")]
pub(crate) use diagnostics::{create_gpu_profiler, query_duration_us};
pub(crate) use pipelines::*;
pub(crate) use render_passes::*;
pub(crate) use render_plan::*;
pub(crate) use resources::SharedGpuGradient;
