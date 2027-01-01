//! What one window's renderer retains, by owner, for memory diagnostics.

use super::*;
#[cfg(incular_d3d11)]
use crate::d3d11 as wgpu;
use crate::memory_report::{GpuMemoryEntry, sort_largest_first};

/// Nominal bytes of one clip stencil texel: 1 for `Stencil8`, 4 for the
/// combined depth-stencil format D3D11 uses (D3D12 also pads `Stencil8` to it).
pub(super) const STENCIL_TEXEL_BYTES: u64 = match crate::pipelines::STENCIL_FORMAT {
    wgpu::TextureFormat::Stencil8 => 1,
    _ => 4,
};

impl WgpuRenderer {
    /// What this window's renderer retains, largest first. Texture bytes are
    /// nominal (width x height x bytes per texel) and exclude the backend's
    /// alignment and block overhead; entries marked `(CPU)` are process
    /// heap, not GPU memory. Shared device caches (images, gradients, glyph
    /// pages) are reported once by
    /// [`SharedGpuContext::shared_memory_usage`], not per window.
    #[must_use]
    pub fn memory_usage(&self) -> Vec<GpuMemoryEntry> {
        let surface_texels = u64::from(self.config.width) * u64::from(self.config.height);
        let mut entries = Vec::new();
        let mut push = |name: &str, bytes: u64, count: u64| {
            if bytes > 0 {
                entries.push(GpuMemoryEntry::new(name, bytes, count));
            }
        };
        if self.window_gpu.presentation.configured {
            // The backend keeps the frame being shown plus each queued one.
            let images = u64::from(self.config.desired_maximum_frame_latency) + 1;
            push(
                "Surface swapchain (estimate)",
                surface_texels * 4 * images,
                images,
            );
        }
        #[cfg(all(windows, feature = "dx12"))]
        if let Some(size) = self
            .window_gpu
            .native
            .as_ref()
            .and_then(|window| window.composition.as_ref())
            .and_then(super::native_animation::Composition::animated_size)
        {
            let images = u64::from(self.config.desired_maximum_frame_latency) + 1;
            push(
                "Native animation swapchain (estimate)",
                u64::from(size.width) * u64::from(size.height) * 4 * images,
                images,
            );
        }
        #[cfg(not(incular_d3d11))]
        push(
            "Scroll viewport history",
            self.scroll_reuse.bytes() as u64,
            1,
        );
        if self.window_gpu.stencil.is_some() {
            push(
                "Window clip stencil",
                surface_texels * STENCIL_TEXEL_BYTES,
                1,
            );
        }
        if let Some(target) = &self.presentation_target {
            push("Presentation target", target.bytes() as u64, 1);
        }
        if let Some(targets) = &self.destination_targets {
            push(
                "Destination blend targets",
                targets.bytes() as u64,
                1 + u64::from(targets.second.is_some()),
            );
        }
        let (mip_bytes, mip_count) = self
            .image_cache
            .retained_resources()
            .filter_map(|image| image.mips.as_ref())
            .map(|mip| mip.local_bytes())
            .filter(|&bytes| bytes != 0)
            .fold((0, 0), |(bytes, count), mip| (bytes + mip, count + 1));
        push("Retained image mipmaps", mip_bytes, mip_count);
        #[cfg(not(incular_d3d11))]
        push("Compute tile masks", self.tiles.bytes, self.tiles.count());
        let (image_count, image_bytes) = self.retained_layer_image_usage();
        push("Retained layer images", image_bytes, image_count);
        push(
            "Retained layer groups",
            self.offscreen_cache
                .values()
                .map(|entry| entry.bytes as u64)
                .sum(),
            self.offscreen_cache.len() as u64,
        );
        push(
            "Retained effect results",
            self.effect_cache
                .values()
                .map(|entry| entry.bytes as u64)
                .sum(),
            self.effect_cache.len() as u64,
        );
        push(
            "Recycled target pool",
            self.offscreen_target_pool.bytes() as u64,
            self.offscreen_target_pool.len() as u64,
        );
        let (count, bytes) = self.clip_stacks.usage();
        push("Cached clip stacks", bytes, count);
        #[cfg(not(incular_d3d11))]
        push("Indirect glyph scratch", self.indirect_glyphs.bytes(), 3);
        let (stencil_count, stencil_texels) = self.offscreen_stencils.usage();
        push(
            "Offscreen clip stencils",
            stencil_texels * STENCIL_TEXEL_BYTES,
            stencil_count,
        );
        push(
            "Backdrop captures",
            self.backdrop_capture_targets
                .values()
                .map(|(target, _)| target.bytes() as u64)
                .sum(),
            self.backdrop_capture_targets.len() as u64,
        );
        push(
            "Path meshes",
            self.mesh_arena.reserved,
            self.mesh_arena.buffers(),
        );
        push(
            "Instance buffers",
            (0..self.instance_gpu_last.len())
                .map(|index| self.stream_buffer(index).size())
                .sum(),
            self.instance_gpu_last.len() as u64,
        );
        push(
            "Instance staging (CPU)",
            self.instance_staging
                .iter()
                .map(|data| data.capacity() as u64)
                .sum(),
            self.instance_staging.len() as u64,
        );
        push(
            "Instance shadows (CPU)",
            self.instance_uploaded
                .iter()
                .map(|data| data.capacity() as u64)
                .sum(),
            self.instance_uploaded.len() as u64,
        );
        push(
            "Kept picture batches (CPU)",
            self.picture_batches.bytes(),
            self.picture_batches.count() as u64,
        );
        push(
            "Batch spares (CPU)",
            self.batch_scratch.as_ref().map_or(0, |s| s.bytes()) as u64,
            1,
        );
        push(
            "Upload belt scratch (CPU)",
            self.uploads.scratch_bytes() as u64,
            1,
        );
        sort_largest_first(&mut entries);
        entries
    }

    /// The retained layer textures themselves (isolated groups and effect
    /// results), largest first, at most `limit`: which layers hold the
    /// offscreen memory, their pixel size and how long they have been idle.
    #[must_use]
    pub fn retained_layer_textures(&self, limit: usize) -> Vec<GpuMemoryEntry> {
        let frame = self.counters.frames;
        let groups = self.offscreen_cache.iter().map(|(layer, entry)| {
            (
                "Layer group",
                layer,
                entry.width,
                entry.height,
                entry.bytes,
                entry.last_used_frame,
            )
        });
        let effects = self.effect_cache.iter().map(|(layer, entry)| {
            (
                "Effect result",
                layer,
                entry.width,
                entry.height,
                entry.bytes,
                entry.last_used_frame,
            )
        });
        let mut entries: Vec<GpuMemoryEntry> = groups
            .chain(effects)
            .map(|(kind, layer, width, height, bytes, last_used)| {
                let idle = frame.saturating_sub(last_used);
                GpuMemoryEntry::new(
                    format!("{kind} {layer:?} {width}x{height}, idle {idle} frames"),
                    bytes as u64,
                    1,
                )
            })
            .collect();
        sort_largest_first(&mut entries);
        entries.truncate(limit);
        entries
    }
}

impl WgpuRenderer {
    /// When [`Self::trim_idle`] is due: two seconds after the last
    /// presented frame, or `None` when no frame was presented since the
    /// last trim. Hosts wake at this deadline instead of polling.
    #[must_use]
    pub fn idle_trim_deadline(&self) -> Option<Instant> {
        self.idle_trim_at
    }

    /// Releases what only an immediately following frame would have reused,
    /// for a window that has stopped rendering: free pool targets, clip
    /// stencils, destination-blend and presentation targets, backdrop
    /// captures and results (recomputed every frame), oversized instance
    /// buffers whose last working set was small, and layer textures
    /// the last frame did not draw. Layer textures the last frame drew stay,
    /// so the next frame of an unchanged scene still composites them
    /// without re-rendering; everything released here is recreated on
    /// demand. Returns the nominal bytes released.
    pub fn trim_idle(&mut self) -> usize {
        self.idle_trim_at = None;
        let released =
            self.batch_scratch.as_mut().map_or(0, |s| s.trim_idle()) + self.uploads.trim_idle();
        self.trim_window_scratch()
            .saturating_add(self.trim_gpu_instances())
            .saturating_add(released)
    }

    /// Also used by active-frame budget settlement. Keep GPU streams out
    /// of that path: replacing one there would alternate between growing
    /// and shrinking it as the visible working set changes.
    fn trim_window_scratch(&mut self) -> usize {
        self.image_tables.clear();
        let (_, before_images) = self.retained_layer_image_usage();
        self.retained_layer_images
            .retain(|_, image| image.is_live());
        self.uniform_layer_images
            .retain(|_, image| image.strong_count() != 0);
        let (_, after_images) = self.retained_layer_image_usage();
        let released_images =
            usize::try_from(before_images.saturating_sub(after_images)).unwrap_or(usize::MAX);
        self.offscreen_budget.reset();
        let last_frame = self.counters.frames.saturating_sub(1);
        self.picture_batches.trim(last_frame);
        let mesh_bytes = self.mesh_arena.reserved;
        self.trim_path_meshes(1);
        let mut released =
            self.offscreen_target_pool.bytes() + (mesh_bytes - self.mesh_arena.reserved) as usize;
        #[cfg(not(incular_d3d11))]
        if self.tiles.bytes != 0 {
            // Release any masks pinned by a slot replay before its cache.
            self.slots.key = None;
            self.slots.batches.clear();
            released += self.tiles.clear();
        }
        #[cfg(not(incular_d3d11))]
        {
            released += self.scroll_reuse.invalidate();
        }
        released += self.trim_instance_staging(None);
        #[cfg(not(incular_d3d11))]
        {
            released += self.indirect_glyphs.trim();
        }
        self.offscreen_target_pool.clear();
        let (_, stencil_texels) = self.offscreen_stencils.usage();
        released += (stencil_texels * STENCIL_TEXEL_BYTES) as usize;
        self.offscreen_stencils.clear();
        released += self.clip_stacks.usage().1 as usize;
        self.clip_stacks = Default::default();
        if self.window_gpu.stencil.take().is_some() {
            released += self.config.width as usize
                * self.config.height as usize
                * STENCIL_TEXEL_BYTES as usize;
        }
        if let Some(targets) = self.destination_targets.take() {
            released += targets.bytes();
            self.counters.blend_intermediate_cached_bytes = 0;
        }
        if let Some(target) = self.presentation_target.take() {
            released += target.bytes();
            self.counters.surface_present_cached_bytes = 0;
        }
        for (_, (target, _)) in self.backdrop_capture_targets.drain() {
            released += target.bytes();
        }
        let stale_groups: Vec<_> = self
            .offscreen_cache
            .iter()
            .filter(|(_, entry)| entry.last_used_frame < last_frame)
            .map(|(layer, _)| *layer)
            .collect();
        for layer in stale_groups {
            if let Some(entry) = self.offscreen_cache.remove(&layer) {
                released += entry.bytes;
                self.counters.offscreen_cached_bytes = self
                    .counters
                    .offscreen_cached_bytes
                    .saturating_sub(entry.bytes);
                self.counters.offscreen_texture_evictions += 1;
            }
        }
        let stale_effects: Vec<_> = self
            .effect_cache
            .iter()
            .filter(|(_, entry)| entry.last_used_frame < last_frame)
            .map(|(layer, _)| *layer)
            .collect();
        for layer in stale_effects {
            if let Some(entry) = self.effect_cache.remove(&layer) {
                released += entry.bytes;
                self.remove_effect_cache_bytes(entry.bytes);
                self.counters.offscreen_texture_evictions += 1;
                self.counters.effect_texture_evictions += 1;
            }
        }
        self.view_charge.bytes.fetch_min(
            self.retained_view_bytes(),
            std::sync::atomic::Ordering::Relaxed,
        );
        released.saturating_add(released_images)
    }
}

impl SharedGpuContext {
    /// Drops regenerable caches on a memory warning, including those of
    /// windows that are not rendering. Pass every live renderer on this
    /// device, with compositor access excluded for the duration of the call.
    /// An empty iterator is valid when all surfaces have been detached.
    ///
    /// Returns whether the device caches were also trimmed. Omitted or
    /// still-recording windows can be using atlas placements, so only the
    /// supplied, fully submitted renderers on this device are trimmed in
    /// that case. Submitted work, owned captures and application images
    /// remain valid; this releases cache ownership, not necessarily VRAM.
    pub fn trim_memory_pressure<'a>(
        &self,
        renderers: impl IntoIterator<Item = &'a mut WgpuRenderer>,
    ) -> bool {
        // Do not immediately refill even when only some views can trim.
        self.inner
            .prediction
            .pause
            .store(60, std::sync::atomic::Ordering::Relaxed);
        self.trim_caches(renderers, true)
    }

    /// Drops the regenerable caches of windows that cannot be seen, and those
    /// of the device when `renderers` are all it has: the same resources as
    /// [`Self::trim_memory_pressure`], but the system is not short of memory,
    /// so cache budgets and preparation of coming frames stay as they are.
    /// Pass each hidden renderer, with compositor access excluded for the
    /// call. Surfaces stay configured, so the window system keeps the last
    /// picture until the next frame rebuilds what it draws.
    ///
    /// Returns whether the device caches were also trimmed: not while a
    /// window outside `renderers` can still draw from them.
    pub fn trim_hidden<'a>(
        &self,
        renderers: impl IntoIterator<Item = &'a mut WgpuRenderer>,
    ) -> bool {
        let trimmed = self.trim_caches(renderers, false);
        // A hidden window submits nothing, and WGPU lets go of what finished
        // frames used only on a submission or a poll: without this one, most
        // image textures would stay until the window is seen again.
        #[cfg(not(incular_d3d11))]
        let _ = self.inner.device.poll(wgpu::PollType::Poll);
        trimmed
    }

    fn trim_caches<'a>(
        &self,
        renderers: impl IntoIterator<Item = &'a mut WgpuRenderer>,
        pressure: bool,
    ) -> bool {
        let mut trimmed = 0;
        for renderer in renderers {
            if Arc::ptr_eq(&renderer.renderer_ticket, &self.inner.renderer_tickets)
                && renderer.commands.fully_submitted()
                && renderer.frame_pinned_glyph_pages.is_empty()
            {
                renderer.trim_window_for_pressure();
                trimmed += 1;
            }
        }
        let mut resources = self.inner.resources.lock().expect("shared resource lock");
        // The context owns one ticket. Each mutable borrow covers a distinct
        // renderer; a new renderer needs this same lock to resolve resources.
        if Arc::strong_count(&self.inner.renderer_tickets) != trimmed + 1 {
            return false;
        }
        resources.trim_for_pressure();
        if pressure {
            resources.pressure_budget();
        }
        true
    }
}

impl WgpuRenderer {
    fn trim_window_for_pressure(&mut self) {
        self.trim_slot_tables();
        self.view_charge
            .bytes
            .store(0, std::sync::atomic::Ordering::Relaxed);
        self.picture_batches = Default::default();
        self.glyph_prefetch = Default::default();
        self.retained_layer_images = Default::default();
        self.uniform_layer_images = Default::default();
        self.counters.image_texture_evictions += self.image_cache.len() as u64;
        self.counters.gradient_resource_evictions += self.gradient_cache.len() as u64;
        self.graph = Default::default();
        self.image_cache = Default::default();
        self.image_tables = Default::default();
        self.gradient_cache = Default::default();
        self.atlas_pages = Default::default();
        self.counters.path_gpu_evictions += self.gpu_path_cache.len() as u64;
        self.gpu_path_cache = Default::default();
        self.shape_paths = Default::default();
        self.mesh_arena.clear();

        // Unlike an idle trim, release even the last frame's cached results.
        self.counters.offscreen_texture_evictions +=
            (self.offscreen_cache.len() + self.effect_cache.len()) as u64;
        self.counters.effect_texture_evictions += self.effect_cache.len() as u64;
        self.offscreen_cache = Default::default();
        self.effect_cache = Default::default();
        self.counters.offscreen_cached_bytes = 0;
        self.counters.effect_cached_bytes = 0;
        self.counters.effect_chain_cached_bytes = 0;
        self.trim_idle();
        self.counters.offscreen_cache_budget_bytes = self.offscreen_budget.bytes();
        self.blur_kernel_cache = Default::default();
        self.uploads = Default::default();
        self.batch_scratch = Some(Default::default());
        self.instance_staging = Default::default();
        self.instance_uploaded = Default::default();
        self.instance_uploaded_to = Default::default();
        self.instance_cursor = Default::default();
        self.pending_trim = [0; 12];
        self.instance_staging_peak = Default::default();
        self.instance_shadow_peak = Default::default();
        self.instance_gpu_peak = Default::default();
        #[cfg(not(incular_d3d11))]
        {
            self.soft_clip_table = None;
            self.soft_clips = Vec::new();
        }
    }
}

fn image_charge(entry: &RendererImageEntry<GpuImage>) -> u64 {
    let gpu = &entry.resource;
    let local = if entry.retention == LocalImageRetention::Bypassed {
        u64::from(gpu.resource.width) * u64::from(gpu.resource.height) * 4
    } else {
        0
    };
    local + gpu.mips.as_ref().map_or(0, |m| m.local_bytes())
}

impl WgpuRenderer {
    /// This window's (target, last settled charge) in nominal bytes.
    /// An idle sibling can retain its old charge; reservations never spend
    /// those bytes twice. Shared resources appear only in device usage.
    #[must_use]
    pub fn view_cache_usage(&self) -> (u64, u64) {
        use std::sync::atomic::Ordering::Relaxed;
        (
            self.view_charge.target.load(Relaxed),
            self.view_charge.bytes.load(Relaxed),
        )
    }

    pub(crate) fn can_resize_cache(&self, context: &SharedGpuContext) -> bool {
        Arc::ptr_eq(&self.renderer_ticket, &context.inner.renderer_tickets)
            && self.commands.fully_submitted()
            && self.frame_pinned_glyph_pages.is_empty()
    }

    fn retained_view_bytes(&self) -> u64 {
        let (_, layers) = self.retained_layer_image_usage();
        #[cfg(not(incular_d3d11))]
        let layers = layers + self.tiles.bytes;
        let backdrop = self
            .backdrop_capture_targets
            .values()
            .map(|(target, _)| target.bytes() as u64)
            .sum::<u64>();
        // GPU instance streams are draw working storage, not an evictable
        // cache grant. They are reported separately and trimmed on host idle.
        let buffers = self
            .instance_uploaded
            .iter()
            .chain(&self.instance_staging)
            .map(|d| d.capacity() as u64)
            .sum::<u64>();
        let buffers = buffers
            + self.uploads.scratch_bytes() as u64
            + self.batch_scratch.as_ref().map_or(0, |s| s.bytes()) as u64;
        #[cfg(not(incular_d3d11))]
        let buffers = buffers + self.indirect_glyphs.bytes();
        let bypass = self.gradient_cache.charged_bytes(|entry| {
            u64::from(entry.retention == LocalImageRetention::Bypassed)
                * SHARED_GRADIENT_TEXEL_BYTES
        });
        let (_, texels) = self.offscreen_stencils.usage();
        #[cfg(not(incular_d3d11))]
        let scroll = self.scroll_reuse.bytes() as u64;
        #[cfg(incular_d3d11)]
        let scroll = 0;
        layers
            + scroll
            + backdrop
            + buffers
            + bypass
            + self.image_cache.charged_bytes(image_charge)
            + self.mesh_arena.reserved
            + self.picture_batches.bytes()
            + self.counters.offscreen_cached_bytes as u64
            + self.offscreen_target_pool.bytes() as u64
            + texels * STENCIL_TEXEL_BYTES
            + self.clip_stacks.usage().1
    }

    /// Only run after submission, never between nested layer captures.
    /// Reserve under the shared lock, then drop view resources without it.
    pub(crate) fn settle_view_budget(&mut self, advance: bool) {
        use std::sync::atomic::Ordering::Relaxed;
        if !self.commands.fully_submitted() || !self.frame_pinned_glyph_pages.is_empty() {
            return;
        }
        let c = &self.counters;
        self.view_charge.hits.store(
            c.image_cache_hits
                + c.path_gpu_cache_hits
                + c.offscreen_group_cache_hits
                + c.effect_stage_cache_hits
                + c.clip_stack_hits
                + c.effect_texture_pool_hits,
            Relaxed,
        );
        let limit = self.shared.reserve(&self.view_charge, advance);
        let mut bytes = self.retained_view_bytes();
        if bytes > limit && !self.image_cache.is_empty() {
            // Bypass an oversized private mip chain or unadmitted texture
            // before it can flush smaller hot entries in unrelated families.
            let removed = self.image_cache.trim_charged(0, |entry| {
                let cost = image_charge(entry);
                if cost > limit { cost } else { 0 }
            });
            if removed != 0 {
                // Descriptor sets own their views even after a private texture
                // leaves the cache. Do not retain it outside the view grant.
                self.image_tables.clear();
                self.counters.image_texture_evictions += removed as u64;
                self.slots.key = None;
                self.slots.batches = Vec::new();
                bytes = self.retained_view_bytes();
            }
        }
        if bytes > limit {
            // Drop cold and recyclable scratch before disturbing useful entries.
            self.trim_window_scratch();
            bytes = self.retained_view_bytes();
        }
        if bytes > limit {
            self.uploads = Default::default();
            self.batch_scratch = Some(Default::default());
            self.instance_uploaded_to = Default::default();
            self.instance_uploaded = Default::default();
            self.instance_staging = Default::default();
            self.picture_batches = Default::default();
            bytes = self.retained_view_bytes();
        }
        if bytes > limit {
            // Local evictions are invisible to the shared generation stamp.
            // Invalidate retained batch references before releasing their data.
            self.slots.key = None;
            self.slots.batches = Vec::new();
            let image_bytes = self.image_cache.charged_bytes(image_charge);
            let allowance = image_bytes.saturating_sub(bytes - limit);
            self.counters.image_texture_evictions +=
                self.image_cache.trim_charged(allowance, image_charge) as u64;
            self.counters.gradient_resource_evictions +=
                self.gradient_cache.trim_charged(0, |entry| {
                    u64::from(entry.retention == LocalImageRetention::Bypassed)
                        * SHARED_GRADIENT_TEXEL_BYTES
                }) as u64;
            bytes = self.retained_view_bytes();
        }
        if bytes > limit {
            self.trim_layers(
                self.counters
                    .offscreen_cached_bytes
                    .saturating_sub((bytes - limit) as usize),
            );
            self.offscreen_target_pool.clear();
            bytes = self.retained_view_bytes();
        }
        if bytes > limit {
            self.retained_layer_images.clear();
            self.uniform_layer_images.clear();
            bytes = self.retained_view_bytes();
        }
        if bytes > limit {
            // Retire complete pages: returning ranges inside live pages
            // would not release the charged GPU allocation.
            self.trim_path_meshes(0);
            bytes = self.retained_view_bytes();
        }
        debug_assert!(bytes <= limit);
        self.view_charge.bytes.store(bytes, Relaxed);
    }
}
