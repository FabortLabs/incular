//! Shell-independent host core for Incular.
//!
//! Every native shell drives the runtime the same way: one [`HostSurface`] per
//! presented window owns the WGPU renderer, the window metrics it was laid out
//! with, and the [`PresentationRetry`] pacing for skipped frames. The Winit
//! shell (`incular-desktop`, used by desktop and the web) and the mobile
//! embedder shell (`incular-mobile`, used by Android and iOS) differ only in
//! where events, surfaces and frame ticks come from.
//!
//! On native targets a [`Compositor`] can take presentation off the UI thread:
//! [`HostSurface::threaded`] surfaces queue frames there and settle them as
//! they finish.
//!
//! Nothing here touches Winit, raw window handles or OS APIs, except for the
//! `media` feature's player, the permission prompts, the network status and the
//! notifications that iOS and macOS share. Shells hand in an
//! [`incular_wgpu::WindowSurfaceTarget`] and portable runtime events.

#[cfg(any(target_os = "macos", target_os = "ios"))]
mod apple_network;
#[cfg(any(target_os = "macos", target_os = "ios"))]
mod apple_notifications;
#[cfg(any(target_os = "macos", target_os = "ios"))]
mod apple_permissions;
#[cfg(not(target_arch = "wasm32"))]
mod compositor;
mod frame_rate;
#[cfg(feature = "media")]
mod media;
mod platform_views;
mod retry;
pub use frame_rate::FramePacer;
mod surface;

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub use apple_network::install_network;
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub use apple_notifications::install_notifications;
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub use apple_permissions::install_permissions;
#[cfg(not(target_arch = "wasm32"))]
pub use compositor::{COMPOSITOR_THREAD_ENV, Completion, Compositor};
pub use incular_wgpu::PresentGate;
#[cfg(all(feature = "media", any(target_os = "macos", target_os = "ios")))]
pub use media::install_media_player;
#[cfg(all(feature = "media", unix))]
pub use media::upload_frame;
#[cfg(feature = "media")]
pub use media::{MediaEventSender, MediaFile, MediaLink};
pub use platform_views::{
    NativeViewFactories, NativeViewHost, NativeViewRequest, NativeViewSlot, NativeViews,
};
pub use retry::{HiddenTrim, HiddenTrimStep, PresentationRetry};
pub use surface::{HostSurface, PresentOutcome, RendererGuard, ResizeOutcome};

use incular_platform::PhysicalSize;
use incular_runtime::{GpuResourceSummary, RenderFrameMetrics};
use incular_wgpu::{
    RenderStats, RendererError, SharedGpuContext, WgpuRenderer, WindowSurfaceTarget,
};

/// Converts renderer statistics into the runtime's frame metrics.
#[must_use]
pub fn render_metrics(stats: &RenderStats) -> RenderFrameMetrics {
    RenderFrameMetrics {
        draw_calls: stats.draw_calls,
        instances: stats.total_instances(),
        render_passes: stats.render_passes,
        path_triangles: stats.path_triangles,
        upload_bytes: stats.upload_bytes,
        texture_upload_bytes: stats.texture_upload_bytes,
        pipelines_created: stats.pipelines_created,
        queue_submissions: stats.queue_submissions,
        prepare_us: stats.prepare_us,
        encode_us: stats.encode_us,
        submit_us: stats.submit_us,
        ..RenderFrameMetrics::default()
    }
}

/// Creates a renderer for `target`, starting the shared device context on
/// first use. Native shells resolve this inline with a blocking executor;
/// browsers resolve adapters and devices on later page tasks.
///
/// # Errors
///
/// Returns the renderer error when no adapter, device or surface satisfies
/// the requested transparency mode.
pub async fn create_renderer(
    shared: Option<SharedGpuContext>,
    target: WindowSurfaceTarget,
    size: PhysicalSize,
    transparency_mode: incular_config::TransparencyMode,
    background_color: incular_core::Color,
) -> Result<(WgpuRenderer, SharedGpuContext), RendererError> {
    let shared = match shared {
        Some(shared) => shared,
        None => {
            return SharedGpuContext::new_renderer(
                target,
                size,
                transparency_mode,
                background_color,
            )
            .await;
        }
    };
    let renderer = shared
        .create_renderer(target, size, transparency_mode, background_color)
        .await?;
    Ok((renderer, shared))
}

/// Answers a runtime GPU-resource query from one renderer and the shared
/// device context it renders with.
#[must_use]
pub fn gpu_resource_summary(
    renderer: &WgpuRenderer,
    shared: Option<&SharedGpuContext>,
) -> GpuResourceSummary {
    let counters = renderer.counters();
    let diagnostics = shared.map(SharedGpuContext::diagnostics);
    let allocator = shared.and_then(SharedGpuContext::allocator_report);
    GpuResourceSummary {
        window_stencil_creations: counters.stencil_texture_creations,
        window_stencil_recreations: counters.stencil_texture_recreations,
        allocator_live_bytes: allocator
            .as_ref()
            .map(|report| report.total_allocated_bytes),
        allocator_reserved_bytes: allocator.as_ref().map(|report| report.total_reserved_bytes),
        shared_image_entries: diagnostics
            .as_ref()
            .map(|diagnostics| diagnostics.shared_image_resources as u64)
            .unwrap_or_default(),
        shared_image_evictions: diagnostics
            .as_ref()
            .map(|diagnostics| diagnostics.shared_image_evictions)
            .unwrap_or_default(),
        shared_gradient_entries: diagnostics
            .as_ref()
            .map(|diagnostics| diagnostics.shared_gradient_resources as u64)
            .unwrap_or_default(),
        shared_gradient_evictions: diagnostics
            .as_ref()
            .map(|diagnostics| diagnostics.shared_gradient_evictions)
            .unwrap_or_default(),
        glyph_live_pages: diagnostics
            .as_ref()
            .map(|diagnostics| diagnostics.glyph_atlas_pages as u64)
            .unwrap_or_default(),
        glyph_page_evictions: diagnostics
            .as_ref()
            .map(|diagnostics| diagnostics.glyph_page_evictions)
            .unwrap_or_default(),
        glyphs_rasterized: counters.glyphs_rasterized,
        backdrop_filters_rendered: counters.backdrop_results_rendered,
        backdrop_filters_reused: counters.backdrop_results_reused,
        slot_table_frames: counters.slot_table_frames,
        slot_instances_skipped: counters.slot_instances_skipped,
        local_image_entries: counters.local_image_entries,
        local_gradient_entries: counters.local_gradient_entries,
        local_glyph_pages: counters.local_glyph_page_bindings,
    }
}
