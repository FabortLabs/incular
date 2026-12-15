//! The device mutex serializes grant changes and reservations, not eviction
//! of local state. Inactive windows keep their last charge until they settle
//! or drop. Never count shared backing once per window.
use super::*;
use incular_core::cache_budget::{CacheClock, CacheReuse, grants};
use std::sync::{
    Weak,
    atomic::{AtomicU64, Ordering::Relaxed},
};

const MIB: u64 = 1 << 20;
const PAGE: u64 = (ATLAS_PAGE_SIZE as u64).pow(2);

#[derive(Default)]
pub(crate) struct ViewCharge {
    pub(crate) bytes: AtomicU64,
    pub(crate) target: AtomicU64,
    pub(crate) hits: AtomicU64,
}
struct Window {
    view: Weak<ViewCharge>,
    grant: u64,
    reuse: CacheReuse,
}
pub(super) struct Governor {
    clock: CacheClock,
    reuse: [CacheReuse; 3],
    windows: Vec<Window>,
    grants: [u64; 4],
}
impl Default for Governor {
    fn default() -> Self {
        Self {
            clock: CacheClock::new(512 * MIB),
            reuse: Default::default(),
            windows: Vec::new(),
            grants: [0; 4],
        }
    }
}

/// Cache ownership in nominal bytes. Excludes active output, caller-owned
/// captures, commands, native driver overhead and submitted references.
#[derive(Clone, Copy, Debug)]
pub struct DeviceCacheUsage {
    pub configured: u64,
    pub available: u64,
    /// Shared RGBA, gradient LUT, glyph and decoded icon staging grants.
    pub grants: [u64; 4],
    pub shared_bytes: [u64; 4],
    pub view_bytes: u64,
    pub views: usize,
}

impl SharedGpuResources {
    pub(crate) fn rebalance(&mut self, sample: bool) {
        let policy = &mut self.governor;
        policy.windows.retain(|w| w.view.strong_count() != 0);
        if sample {
            // The renderer touches newly admitted entries once at submit.
            // Do not let a scan of cold uploads masquerade as reuse.
            let actual = |c: SharedTextureCounters| c.shared_hits.saturating_sub(c.admissions);
            policy.reuse[0].sample(actual(self.image_textures.counters));
            policy.reuse[1].sample(actual(self.gradient_textures.counters));
            policy.reuse[2].sample(self.glyph_atlas.cache_hits());
            for window in &mut policy.windows {
                if let Some(view) = window.view.upgrade() {
                    window.reuse.sample(view.hits.load(Relaxed));
                }
            }
        }
        // Half is reserved for per-view caches. Within the shared half,
        // favor photos over small gradient LUTs and integral glyph pages.
        let half = policy.clock.available() / 2;
        let mut shares = grants(
            half,
            &[
                (u64::MAX, policy.reuse[0].weight() * 8),
                (4 * MIB, policy.reuse[1].weight()),
                (32 * MIB, policy.reuse[2].weight() * 2),
                (2 * MIB, 32),
            ],
        );
        shares[0] += shares[2] % PAGE;
        shares[2] -= shares[2] % PAGE;
        // Keep one whole mask page when there is room alongside
        // visible images. Otherwise integer rounding can turn a modest
        // pressure response into a full re-raster on every frame.
        if shares[2] == 0 && half >= 2 * PAGE && shares[0] >= PAGE {
            shares[0] -= PAGE;
            shares[2] = PAGE;
        }
        policy.grants.copy_from_slice(&shares);
        self.image_textures.grant = shares[0];
        self.gradient_textures.grant = shares[1];
        self.image_textures.rescale();
        self.gradient_textures.rescale();
        let mut staging = 0;
        self.image_pages.retain(|p| {
            if staging + p.bytes() > shares[3] {
                return false;
            }
            staging += p.bytes();
            true
        });
        let claims: Vec<_> = policy
            .windows
            .iter()
            .map(|w| (u64::MAX, w.reuse.weight()))
            .collect();
        for (w, grant) in policy.windows.iter_mut().zip(grants(half, &claims)) {
            w.grant = grant;
            if let Some(view) = w.view.upgrade() {
                view.target.store(grant, Relaxed);
            }
        }
    }

    pub(crate) fn pressure_budget(&mut self) {
        self.governor.clock.pressure();
        self.rebalance(false);
    }

    pub(crate) fn can_prefetch_glyphs(&self) -> bool {
        self.glyph_atlas.live_page_count() as u64 * PAGE < self.governor.grants[2]
    }

    pub(crate) fn icon_fits(&self, bytes: u64) -> bool {
        self.image_pages.iter().map(|p| p.bytes()).sum::<u64>() + bytes <= self.governor.grants[3]
    }

    // Limit retention, NOT rasterization: a zero grant must not make text
    // disappear. Only the final active recorder may retire shared placements.
    fn shed_glyphs(&mut self) {
        let pages = (self.governor.grants[2] / PAGE) as usize;
        if self.glyph_atlas.live_page_count() > pages {
            self.glyph_atlas.trim_resident_pages(pages);
            self.retire_glyph_resources();
        }
    }
}

impl SharedGpuContext {
    #[must_use]
    pub fn cache_usage(&self) -> DeviceCacheUsage {
        let r = self.inner.resources.lock().expect("shared resource lock");
        let policy = &r.governor;
        let windows = policy.windows.iter().filter_map(|w| w.view.upgrade());
        let atlas = r.glyph_atlas.memory();
        DeviceCacheUsage {
            configured: policy.clock.limit(),
            available: policy.clock.available(),
            grants: policy.grants,
            shared_bytes: [
                r.image_textures.retained_bytes(),
                r.gradient_textures.retained_bytes(),
                (atlas.normal_bytes + atlas.oversize_bytes) as u64,
                r.image_pages.iter().map(|p| p.bytes()).sum(),
            ],
            view_bytes: windows.clone().map(|v| v.bytes.load(Relaxed)).sum(),
            views: windows.count(),
        }
    }

    /// Tighten or expand this device's retention limit, including idle views.
    /// Supply every live renderer as for trim_memory_pressure. Incomplete or
    /// foreign sets fail without modifying the device.
    pub fn set_cache_budget<'a>(
        &self,
        bytes: u64,
        renderers: impl IntoIterator<Item = &'a mut WgpuRenderer>,
    ) -> bool {
        let mut views: Vec<_> = renderers.into_iter().collect();
        {
            let mut r = self.inner.resources.lock().expect("shared resource lock");
            if Arc::strong_count(&self.inner.renderer_tickets) != views.len() + 1
                || views.iter().any(|v| !v.can_resize_cache(self))
            {
                return false;
            }
            for v in &mut views {
                v.view_charge.bytes.store(0, Relaxed);
            }
            r.governor.clock.set_limit(bytes);
            r.rebalance(false);
            r.trim_texture_grants(false);
            r.shed_glyphs();
        }
        for v in views {
            v.reclaim_stale_textures();
            v.settle_view_budget(false);
        }
        true
    }
    pub(crate) fn register_view(&self) -> Arc<ViewCharge> {
        let view = Arc::new(ViewCharge::default());
        let mut r = self.inner.resources.lock().expect("shared resource lock");
        r.governor.windows.push(Window {
            view: Arc::downgrade(&view),
            reuse: Default::default(),
            grant: 0,
        });
        r.rebalance(false);
        view
    }
    pub(crate) fn reserve(&self, view: &Arc<ViewCharge>, sample: bool) -> u64 {
        let mut r = self.inner.resources.lock().expect("shared resource lock");
        if sample && r.governor.clock.sample_due() {
            r.rebalance(true);
            r.trim_texture_grants(false);
        }
        if self.inner.recording.load(Relaxed) <= 1 {
            r.shed_glyphs();
        } else if r.glyph_atlas.live_page_count() as u64 * PAGE > r.governor.grants[2] {
            self.inner.deferred_trim.store(true, Relaxed);
        }
        let policy = &r.governor;
        let mut remaining = policy.clock.available() / 2;
        let mut grant = 0;
        for w in &policy.windows {
            if w.view.as_ptr() == Arc::as_ptr(view) {
                grant = w.grant;
            } else if let Some(other) = w.view.upgrade() {
                remaining = remaining.saturating_sub(other.bytes.load(Relaxed));
            }
        }
        let reserved = remaining.min(grant);
        view.bytes.store(reserved, Relaxed);
        reserved
    }
}

pub(crate) struct Recording(pub(crate) SharedGpuContext);
impl Drop for Recording {
    fn drop(&mut self) {
        // Overlapping submissions can both finish their budget sweeps
        // before either drops its recording guard. The last guard owns
        // the deferred sweep, unless another recorder has taken over.
        let device = &self.0.inner;
        if device
            .recording
            .fetch_sub(1, std::sync::atomic::Ordering::AcqRel)
            == 1
            && device.deferred_trim.load(Relaxed)
            && let Ok(mut resources) = device.resources.lock()
            && device.recording.load(Relaxed) == 0
        {
            device.deferred_trim.store(false, Relaxed);
            resources.shed_glyphs();
        }
    }
}
impl SharedGpuContext {
    pub(crate) fn start_recording(&self) -> Recording {
        self.inner.recording.fetch_add(1, Relaxed);
        Recording(self.clone())
    }
}
