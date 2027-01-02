use super::prelude::*;
use super::*;
use crate::cache_budget::AdaptiveBudget;
#[cfg(incular_d3d11)]
use crate::d3d11 as wgpu;
use crate::glyphs::GlyphInstanceMap;
use incular_core::compact_sort::CompactSort as _;
use incular_core::fast_hash::FastHashMap;
use std::collections::BTreeMap;
use std::hash::Hash;
mod governor;
pub use governor::DeviceCacheUsage;
pub(crate) use governor::ViewCharge;

/// Stable, process-local identity for an immutable GPU resource shared by all
/// windows attached to one [`SharedGpuContext`]. It intentionally exposes no
/// native or `wgpu` handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SharedGpuResourceId(u64);
impl SharedGpuResourceId {
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// A headless record of shared-resource identity. The live GPU context uses
/// this same registry when it creates image, glyph, and pipeline resources;
/// keeping it independent of an adapter makes ownership tests display-server
/// free.
#[derive(Debug, Default)]
pub struct SharedGpuResourceRegistry {
    next_identity: u64,
    images: FastHashMap<ImageId, SharedGpuResourceId>,
    glyphs: GlyphInstanceMap<SharedGpuResourceId>,
}
impl SharedGpuResourceRegistry {
    fn allocate(&mut self) -> SharedGpuResourceId {
        self.next_identity = self
            .next_identity
            .checked_add(1)
            .expect("shared GPU resource identity space exhausted");
        SharedGpuResourceId(self.next_identity)
    }
    /// Returns the one context-local identity allocated for `image`.
    pub fn image_identity(&mut self, image: ImageId) -> SharedGpuResourceId {
        if let Some(identity) = self.images.get(&image) {
            return *identity;
        }
        let identity = self.allocate();
        self.images.insert(image, identity);
        identity
    }
    /// Returns the one context-local identity allocated for this DPI-specific
    /// glyph raster key.
    pub fn glyph_identity(&mut self, glyph: GlyphCacheKey) -> SharedGpuResourceId {
        self.glyph_instance_identity(glyph.into())
    }

    pub fn glyph_instance_identity(&mut self, glyph: GlyphInstanceKey) -> SharedGpuResourceId {
        if let Some(identity) = self.glyphs.get(&glyph) {
            return *identity;
        }
        let identity = self.allocate();
        self.glyphs.insert(glyph, identity);
        identity
    }
    #[must_use]
    pub fn image_count(&self) -> usize {
        self.images.len()
    }
    #[must_use]
    pub fn glyph_count(&self) -> usize {
        self.glyphs.len()
    }
    /// Drops the context-local image identity retained for an evicted
    /// texture. A later re-upload allocates a fresh identity; identity
    /// values are never reused, so a stale handle can never alias a new
    /// texture. Glyph identities are untouched by image eviction.
    /// Drops the context-local glyph identity retained for an evicted
    /// placement. Re-resolution re-registers the same key idempotently; a
    /// fresh identity is only allocated when the key was actually absent.
    pub fn remove_glyph(&mut self, glyph: GlyphCacheKey) -> bool {
        self.remove_glyph_instance(&glyph.into())
    }

    pub fn remove_glyph_instance(&mut self, glyph: &GlyphInstanceKey) -> bool {
        self.glyphs.remove(glyph).is_some()
    }
    pub fn remove_image(&mut self, image: ImageId) -> bool {
        self.images.remove(&image).is_some()
    }
}

/// Budget for one device-owned shared texture cache.
///
/// `max_bytes` counts nominal texel bytes per entry, computed with checked
/// arithmetic (per-extent `width × height × 4` for the single-mip
/// `Rgba8Unorm` image textures; a fixed LUT constant for gradients).
/// It is an accounting estimate, not physical GPU memory: row-pitch
/// padding, driver overhead, samplers, and bind groups are not counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SharedTextureBudget {
    pub max_entries: usize,
    pub max_bytes: u64,
}

impl Default for SharedTextureBudget {
    fn default() -> Self {
        Self {
            max_entries: 256,
            max_bytes: 256 * 1024 * 1024,
        }
    }
}

impl SharedTextureBudget {
    #[must_use]
    pub const fn new(max_entries: usize, max_bytes: u64) -> Self {
        Self {
            max_entries,
            max_bytes,
        }
    }
}

/// Nominal texel bytes for one `Rgba8Unorm` texture extent. `None` on
/// arithmetic overflow — callers reject the upload instead of admitting an
/// unaccounted entry.
#[must_use]
pub fn shared_image_texture_bytes(width: u32, height: u32) -> Option<u64> {
    u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|pixels| pixels.checked_mul(4))
}

/// One retained entry: nominal bytes, the last-use tick, and the texture
/// generation the entry was admitted with (the context-local identity
/// value for images; a per-family sequence otherwise). Ticks come from
/// the cache's own monotonic counter, so interleaved renderers share one
/// recency order without any frame clock. The generation binds recency
/// updates to one upload: a touch carrying a superseded generation
/// refreshes nothing, so a stale local entry can never keep a different
/// upload alive in the order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CachedTexture {
    pub bytes: u64,
    pub last_use: u64,
    pub generation: u64,
}

/// One eviction: the dropped entry plus whether its texture stayed alive in
/// renderer bindings, active frames, or submitted work at drop time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SharedTextureEviction<K> {
    pub id: K,
    pub bytes: u64,
    pub live_elsewhere: bool,
}

/// Counters for one device-owned texture cache. Cumulative since
/// construction except where noted; gauges are current values. Together
/// they separate shared-cache retention (`shared_hits`, gauges below) from
/// outstanding ownership elsewhere (`evicted_live`, `stale_touches`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SharedTextureCounters {
    /// Textures uploaded and admitted to the shared map.
    pub admissions: u64,
    /// Shared-map hits across all renderers (each reuses one upload).
    pub shared_hits: u64,
    /// Map entries dropped by budget eviction or limit tightening.
    pub evictions: u64,
    /// Nominal bytes of dropped entries (not freed GPU memory).
    pub evicted_bytes: u64,
    /// Dropped entries still referenced elsewhere at drop time.
    pub evicted_live: u64,
    /// Uploads served without admission (over budget by size).
    pub unadmitted_uploads: u64,
    /// Touches refused because the caller named a superseded generation.
    pub stale_touches: u64,
    /// Times the limits grew because an entry evicted to fit them was
    /// uploaded again within a second of frames.
    pub budget_growths: u64,
}

/// Frames within which re-uploading an entry evicted to fit the limits
/// counts as thrash (about a second at 60 Hz: a scroll back and forth).
const TEXTURE_THRASH_WINDOW_FRAMES: u64 = 60;
/// Budget evictions remembered for the thrash check.
const TEXTURE_RECENT_EVICTIONS: usize = 16;

/// Device-owned admission/eviction/accounting for shared image textures.
/// Holds metadata only — no wgpu types — so the policy is deterministic
/// without a display server. The single instance lives on
/// [`SharedGpuContext`]; every renderer admits and touches through it, so
/// one window's use keeps another window's textures alive and churn in one
/// window evicts oldest-first across both.
///
/// Ownership contract for one retained texture: exactly one cache entry
/// exists per retained texture, keyed by content identity (an [`ImageId`]
/// for image textures, the full gradient description for gradients). The
/// texture stays alive while any of these hold it: the device-owned map
/// (one `Arc` each), a renderer's local map (bounded by that window's
/// unused-frame eviction and released on window disposal), or transient
/// frame locals and in-flight submissions (wgpu keeps submitted work valid
/// after the `Arc` drops, so eviction needs no frame delay). Bind groups
/// reference the texture view at the wgpu level without holding the `Arc`;
/// they keep GPU memory alive invisibly to these counters and die with
/// their owning renderer's local entry. Evicting a map entry therefore
/// drops one reference, never a texture: counters report dropped entries
/// and their nominal bytes, plus how many were still referenced elsewhere.
/// They never claim freed GPU memory.
///
/// The configured limits are a base: they grow by a quarter, up to four
/// times, whenever an entry evicted to fit them is uploaded again within
/// about a second of frames, and step back after a long calm (see
/// [`Self::end_frame`]).
#[derive(Debug)]
pub struct SharedTextureCache<K> {
    /// Distinguishes this owner's eviction revisions from another's, so a
    /// renderer cache can tell which owner it last pruned against.
    instance: u64,
    /// Hard ceiling assigned by the device, independent of local growth.
    grant: u64,
    /// The configured limits, before adaptive growth.
    base: SharedTextureBudget,
    /// Growth over `base`, in percent.
    scale: AdaptiveBudget,
    /// The limits in force: `base` scaled by `scale`.
    limits: SharedTextureBudget,
    /// Frames ended through [`Self::end_frame`].
    frame: u64,
    /// The last budget evictions, with the frame each happened in.
    recent: [(Option<K>, u64); TEXTURE_RECENT_EVICTIONS],
    next_recent: usize,
    entries: FastHashMap<K, CachedTexture>,
    /// Least-recently-used order, keyed by each entry's `last_use` tick; the
    /// smallest tick is evicted first. Length always equals entries length,
    /// so metadata scales with retained entries — themselves capped by the
    /// budget.
    lru: BTreeMap<u64, K>,
    tick: u64,
    retained_bytes: u64,
    /// Bumped once per dropped entry. Host event loops compare this
    /// against their last serviced value to run per-renderer reclamation
    /// only on passes where something actually evicted.
    eviction_revision: u64,
    counters: SharedTextureCounters,
}

impl<K> Default for SharedTextureCache<K> {
    fn default() -> Self {
        Self::with_limits(SharedTextureBudget::default())
    }
}

impl<K> SharedTextureCache<K> {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn with_limits(limits: SharedTextureBudget) -> Self {
        static INSTANCES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        Self {
            instance: INSTANCES.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            grant: u64::MAX,
            base: limits,
            scale: AdaptiveBudget::new(100),
            limits,
            frame: 0,
            recent: std::array::from_fn(|_| (None, 0)),
            next_recent: 0,
            entries: FastHashMap::default(),
            lru: BTreeMap::new(),
            tick: 0,
            retained_bytes: 0,
            eviction_revision: 0,
            counters: SharedTextureCounters::default(),
        }
    }

    /// Eviction revision: advances once per dropped entry. Hosts compare
    /// this across maintenance passes so passes with no evictions touch no
    /// renderer at all.
    #[must_use]
    pub const fn eviction_revision(&self) -> u64 {
        self.eviction_revision
    }

    /// The limits in force: the configured ones, grown while uploads
    /// thrash.
    #[must_use]
    pub const fn limits(&self) -> SharedTextureBudget {
        self.limits
    }

    /// The configured limits adaptive growth starts from and decays to.
    #[must_use]
    pub const fn base_limits(&self) -> SharedTextureBudget {
        self.base
    }

    /// Recomputes the limits in force from the base and the growth.
    fn rescale(&mut self) {
        let percent = self.scale.value();
        let scale = |limit: u64| {
            u64::try_from(u128::from(limit) * u128::from(percent) / 100).unwrap_or(u64::MAX)
        };
        self.limits = SharedTextureBudget {
            max_entries: usize::try_from(scale(self.base.max_entries as u64)).unwrap_or(usize::MAX),
            max_bytes: scale(self.base.max_bytes).min(self.grant),
        };
    }

    #[must_use]
    pub const fn counters(&self) -> SharedTextureCounters {
        self.counters
    }

    #[must_use]
    pub fn retained_entries(&self) -> usize {
        self.entries.len()
    }

    /// Counts one upload served without admission (over budget by size).
    pub fn note_unadmitted_upload(&mut self) {
        self.counters.unadmitted_uploads += 1;
    }
}

impl<K: Copy + Eq + Hash> SharedTextureCache<K> {
    /// Nominal texel bytes currently retained. An accounting estimate, not
    /// physical GPU memory (see [`SharedTextureBudget`]).
    #[must_use]
    pub const fn retained_bytes(&self) -> u64 {
        self.retained_bytes
    }

    /// Whether `bytes` may be admitted under the current limits. Zero
    /// limits, or an entry larger than the whole byte budget, never admit.
    #[must_use]
    pub fn fits(&self, bytes: u64) -> bool {
        self.limits.max_entries > 0 && bytes <= self.limits.max_bytes
    }

    /// Whether the shared map currently retains `id`.
    #[must_use]
    pub fn contains(&self, id: &K) -> bool
    where
        K: Eq + Hash,
    {
        self.entries.contains_key(id)
    }

    /// Records a shared-map hit for `id` carrying the caller's `generation`.
    /// Refreshes recency only when the generation matches the admitted
    /// entry; a superseded generation counts a stale touch and refreshes
    /// nothing, so a stale local entry can never keep a different upload
    /// alive. Returns false for unknown ids (uncounted).
    pub fn touch(&mut self, id: K, generation: u64) -> bool {
        let Some(entry) = self.entries.get_mut(&id) else {
            return false;
        };
        if entry.generation != generation {
            self.counters.stale_touches += 1;
            return false;
        }
        self.tick = self.tick.saturating_add(1);
        self.lru.remove(&entry.last_use);
        entry.last_use = self.tick;
        self.lru.insert(self.tick, id);
        self.counters.shared_hits += 1;
        true
    }

    /// Admitted generation for `id`, if the shared map retains an entry.
    /// Renderer-local caches compare this against the generation recorded
    /// at admission to detect superseded entries without refreshing them.
    #[must_use]
    pub fn generation(&self, id: K) -> Option<u64> {
        self.entries.get(&id).map(|entry| entry.generation)
    }

    /// Optional representations use spare room in the same image budget.
    /// Never evict another image merely to cache a different representation.
    #[cfg(not(incular_d3d11))]
    fn add_representation(&mut self, id: K, generation: u64, bytes: u64) -> bool {
        let Some(entry) = self.entries.get_mut(&id) else {
            return false;
        };
        if generation != entry.generation
            || bytes > self.limits.max_bytes.saturating_sub(self.retained_bytes)
        {
            return false;
        }
        entry.bytes += bytes;
        self.retained_bytes += bytes;
        true
    }

    /// Admits `id` with nominal `bytes` under `generation`, evicting
    /// least-recently-used entries first while over budget. `is_live`
    /// observes external references (renderer-held `Arc`s) so each eviction
    /// reports whether its texture survives the drop. An already-present id
    /// is treated as a generation-checked touch; an over-budget entry is
    /// refused without effect, so the shared map (whose keys always equal
    /// these entries) never holds what the policy cannot account for.
    pub fn admit(
        &mut self,
        id: K,
        bytes: u64,
        generation: u64,
        is_live: &dyn Fn(K) -> bool,
    ) -> Vec<SharedTextureEviction<K>> {
        if self.entries.contains_key(&id) {
            self.touch(id, generation);
            return Vec::new();
        }
        if !self.fits(bytes) {
            return Vec::new();
        }
        if self.evicted_recently(id) && self.scale.grow(self.frame) {
            self.counters.budget_growths += 1;
            self.rescale();
        }
        self.tick = self.tick.saturating_add(1);
        let tick = self.tick;
        self.entries.insert(
            id,
            CachedTexture {
                bytes,
                last_use: tick,
                generation,
            },
        );
        self.lru.insert(tick, id);
        self.retained_bytes = self.retained_bytes.saturating_add(bytes);
        self.counters.admissions += 1;
        let evicted = self.evict_excess(is_live);
        for eviction in &evicted {
            self.recent[self.next_recent] = (Some(eviction.id), self.frame);
            self.next_recent = (self.next_recent + 1) % TEXTURE_RECENT_EVICTIONS;
        }
        evicted
    }

    /// Whether `id` was evicted to fit the limits within the thrash window,
    /// forgetting it if so.
    fn evicted_recently(&mut self, id: K) -> bool {
        let frame = self.frame;
        self.recent.iter_mut().any(|(slot, evicted_at)| {
            let hit = *slot == Some(id)
                && frame.saturating_sub(*evicted_at) <= TEXTURE_THRASH_WINDOW_FRAMES;
            if hit {
                *slot = None;
            }
            hit
        })
    }

    /// Ends one renderer frame. After a long calm the limits step back
    /// toward the configured base, evicting least-recently-used entries
    /// down to them; returns those evictions for the owner to drop.
    pub fn end_frame(&mut self, is_live: &dyn Fn(K) -> bool) -> Vec<SharedTextureEviction<K>> {
        self.enforce(true, is_live)
    }
    fn enforce(
        &mut self,
        advance: bool,
        is_live: &dyn Fn(K) -> bool,
    ) -> Vec<SharedTextureEviction<K>> {
        self.frame += u64::from(advance);
        if advance && !self.scale.decay(self.frame) && self.retained_bytes <= self.limits.max_bytes
        {
            return Vec::new();
        }
        self.rescale();
        self.evict_excess(is_live)
    }

    /// Drops `id` outright, as one eviction (its owner knows nothing can use
    /// it again). Returns whether an entry was retained.
    pub fn remove(&mut self, id: K) -> bool {
        let Some(entry) = self.entries.remove(&id) else {
            return false;
        };
        self.lru.remove(&entry.last_use);
        self.retained_bytes = self.retained_bytes.saturating_sub(entry.bytes);
        self.eviction_revision = self
            .eviction_revision
            .checked_add(1)
            .expect("eviction revision exhausted");
        self.counters.evictions += 1;
        self.counters.evicted_bytes = self.counters.evicted_bytes.saturating_add(entry.bytes);
        debug_assert_eq!(self.lru.len(), self.entries.len());
        true
    }

    /// Replaces the configured limits, dropping any adaptive growth, and
    /// immediately trims oldest-first to them.
    pub fn set_limits(
        &mut self,
        limits: SharedTextureBudget,
        is_live: &dyn Fn(K) -> bool,
    ) -> Vec<SharedTextureEviction<K>> {
        self.base = limits;
        self.scale.rebase(100);
        self.rescale();
        self.evict_excess(is_live)
    }

    /// Retire every admission without materializing a second list of keys
    /// under memory pressure. The owner drops the resources in the same lock.
    fn trim_for_pressure(&mut self) {
        let count = self.entries.len() as u64;
        self.eviction_revision = self
            .eviction_revision
            .checked_add(count)
            .expect("eviction revision exhausted");
        self.counters.evictions += count;
        self.counters.evicted_bytes = self
            .counters
            .evicted_bytes
            .saturating_add(self.retained_bytes);
        self.retained_bytes = 0;
        self.entries = FastHashMap::default();
        self.lru.clear();
        self.scale.reset();
        self.rescale();
        // Rewarming after a warning is not budget thrash.
        self.recent.fill((None, 0));
        self.next_recent = 0;
    }

    /// Evicts least-recently-used entries until both limits hold. The
    /// just-admitted entry sits at the back, so a fitting admission is
    /// never its own victim.
    fn evict_excess(&mut self, is_live: &dyn Fn(K) -> bool) -> Vec<SharedTextureEviction<K>> {
        let mut evicted = Vec::new();
        while self.entries.len() > self.limits.max_entries
            || self.retained_bytes > self.limits.max_bytes
        {
            let Some((_, oldest)) = self.lru.pop_first() else {
                break;
            };
            if let Some(entry) = self.entries.remove(&oldest) {
                self.retained_bytes = self.retained_bytes.saturating_sub(entry.bytes);
                self.eviction_revision = self
                    .eviction_revision
                    .checked_add(1)
                    .expect("eviction revision exhausted");
                self.counters.evictions += 1;
                self.counters.evicted_bytes =
                    self.counters.evicted_bytes.saturating_add(entry.bytes);
                let live_elsewhere = is_live(oldest);
                if live_elsewhere {
                    self.counters.evicted_live += 1;
                }
                evicted.push(SharedTextureEviction {
                    id: oldest,
                    bytes: entry.bytes,
                    live_elsewhere,
                });
            }
        }
        debug_assert_eq!(self.lru.len(), self.entries.len());
        evicted
    }
}

/// How one renderer-local entry is retained. Shared-backed entries name
/// the texture generation the shared owner admitted, so later coordination
/// can tell "same upload, still current" from "a different upload that
/// reused this identity". Bypassed entries (oversized-for-budget uploads)
/// have no shared entry and no usable generation: shared-generation pruning
/// never applies to them, and only the local age bound releases them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalImageRetention {
    /// Retained in the shared map under this texture generation.
    Shared { generation: u64 },
    /// Served without shared admission; retained locally only. Bounded by
    /// the local age rule below — never by shared generations — with one
    /// honest limit: the age rule counts presented frames, not elapsed
    /// idle time, so a renderer that stops presenting keeps its bypassed
    /// entries until it resumes, reclaims, or is dropped. Idle retention
    /// of bypassed textures is bounded by disposal, not by this variant.
    Bypassed,
}

/// One renderer-local entry: the retained resource plus how it is
/// retained (see [`LocalImageRetention`]).
#[derive(Clone, Debug)]
pub struct RendererImageEntry<R> {
    pub resource: R,
    pub retention: LocalImageRetention,
}

/// One window's local texture retention, coordinated with the shared
/// owner. Generic over the cache key and the retained resource so the
/// coordination logic — frame-use batching, generation-checked refresh,
/// stale pruning, age eviction — is the same code production renderers and
/// headless tests run: production instantiates it with its GPU entry
/// types, tests with plain reference-counted stand-ins.
///
/// A local entry is retention, not proof of use: only ids drained through
/// [`Self::drain_frame_use`] count as used, and only
/// [`Self::sync_with_shared`] refreshes shared recency — at most one shared
/// lock per frame no matter how many draws referenced the textures.
#[derive(Clone, Debug)]
pub struct RendererImageCache<K, R> {
    entries: FastHashMap<K, (RendererImageEntry<R>, LocalImageUse)>,
    /// The shared owner and eviction revision of the last generation prune,
    /// cleared by anything that could add a stale entry. While it matches,
    /// no shared entry was dropped or replaced since (every removal bumps
    /// the revision, and a generation changes only through removal and
    /// readmission), so every retained entry is still current.
    pruned_at: Option<(u64, u64)>,
    /// Ids whose use flag went up this frame, so a frame's sync costs the
    /// textures it drew, not every retained one.
    /// May name entries removed or replaced since; draining skips any id
    /// whose current entry carries no use flag.
    used: Vec<K>,
}

#[derive(Clone, Copy, Debug, Default)]
struct LocalImageUse {
    last_used_frame: u64,
    used_this_frame: bool,
}

impl<K, R> Default for RendererImageCache<K, R> {
    fn default() -> Self {
        Self {
            entries: FastHashMap::default(),
            pruned_at: None,
            used: Vec::new(),
        }
    }
}

impl<K, R> RendererImageCache<K, R> {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl<K: Copy + Eq + Hash, R> RendererImageCache<K, R> {
    #[must_use]
    pub fn contains(&self, id: &K) -> bool {
        self.entries.contains_key(id)
    }

    #[must_use]
    pub fn get(&self, id: &K) -> Option<&RendererImageEntry<R>> {
        self.entries.get(id).map(|(entry, _)| entry)
    }

    /// Mutable access to the whole entry, retention included, so the next
    /// sync checks generations again.
    #[must_use]
    pub fn get_mut(&mut self, id: &K) -> Option<&mut RendererImageEntry<R>> {
        self.pruned_at = None;
        self.entries.get_mut(id).map(|(entry, _)| entry)
    }

    /// Mutable access to an entry's resource, keeping its retention.
    #[must_use]
    pub fn resource_mut(&mut self, id: &K) -> Option<&mut R> {
        self.entries
            .get_mut(id)
            .map(|(entry, _)| &mut entry.resource)
    }

    pub(crate) fn charged_bytes(&self, charge: impl Fn(&RendererImageEntry<R>) -> u64) -> u64 {
        self.entries.values().map(|(entry, _)| charge(entry)).sum()
    }
    pub(crate) fn trim_charged(
        &mut self,
        limit: u64,
        charge: impl Fn(&RendererImageEntry<R>) -> u64,
    ) -> usize {
        let mut charged: Vec<_> = self
            .entries
            .iter()
            .filter_map(|(id, (entry, state))| {
                let bytes = charge(entry);
                (bytes != 0).then_some((*id, state.last_used_frame, bytes))
            })
            .collect();
        // Prefer recent entries; an oversized outlier cannot evict the rest.
        charged.compact_sort_by_key(|(_, frame, bytes)| (std::cmp::Reverse(*frame), *bytes));
        let mut free = limit;
        let before = self.len();
        for (key, _, bytes) in charged {
            if bytes <= free {
                free -= bytes;
            } else {
                self.entries.remove(&key);
            }
        }
        before - self.len()
    }

    pub(crate) fn retained_resources(&self) -> impl Iterator<Item = &R> {
        self.entries.values().map(|(entry, _)| &entry.resource)
    }

    /// Records use of a locally retained entry for `frame`. Returns false
    /// when absent. Takes no shared lock; use is flushed in batch by
    /// [`Self::sync_with_shared`].
    pub fn record_use(&mut self, id: K, frame: u64) -> bool {
        if let Some((_, state)) = self.entries.get_mut(&id) {
            state.last_used_frame = frame;
            if !std::mem::replace(&mut state.used_this_frame, true) {
                self.used.push(id);
            }
            true
        } else {
            false
        }
    }

    /// Inserts (or replaces) a locally retained entry, recording use for
    /// `frame`. Shared entries must carry the identity value current at
    /// admission, so later syncs can prove the entry still names it;
    /// bypassed entries carry [`LocalImageRetention::Bypassed`].
    pub fn insert(&mut self, id: K, resource: R, retention: LocalImageRetention, frame: u64) {
        if retention != LocalImageRetention::Bypassed {
            // Admission may already be stale against the shared owner.
            self.pruned_at = None;
        }
        let replaced = self.entries.insert(
            id,
            (
                RendererImageEntry {
                    resource,
                    retention,
                },
                LocalImageUse {
                    last_used_frame: frame,
                    used_this_frame: true,
                },
            ),
        );
        if !replaced.is_some_and(|(_, state)| state.used_this_frame) {
            self.used.push(id);
            // Entries removed and readmitted while no sync runs leave stale
            // ids behind; rebuild the list from the flags before it outgrows
            // the map.
            if self.used.len() > 2 * self.entries.len() + 64 {
                self.used = self
                    .entries
                    .iter()
                    .filter(|(_, (_, state))| state.used_this_frame)
                    .map(|(id, _)| *id)
                    .collect();
            }
        }
    }

    /// Takes this frame's used `(id, retention)` pairs, clearing use flags.
    /// Deduplicated by construction: an id drawn many times appears once.
    pub fn drain_frame_use(&mut self) -> Vec<(K, LocalImageRetention)> {
        let mut used = Vec::new();
        self.drain_frame_use_with(|id, retention| used.push((id, retention)));
        used
    }

    /// Visits this frame's used `(id, retention)` pairs, clearing use flags,
    /// without walking unused entries (unless most were used) or allocating.
    fn drain_frame_use_with(&mut self, mut visit: impl FnMut(K, LocalImageRetention)) {
        // When most entries were drawn, one pass over the map beats a
        // lookup per id.
        if self.used.len() * 2 > self.entries.len() {
            self.used.clear();
            for (id, (entry, state)) in &mut self.entries {
                if std::mem::replace(&mut state.used_this_frame, false) {
                    visit(*id, entry.retention);
                }
            }
            return;
        }
        for id in self.used.drain(..) {
            // An id evicted, or evicted and readmitted, since its use was
            // recorded resolves to the current entry; its flag dedupes it.
            if let Some((entry, state)) = self.entries.get_mut(&id)
                && std::mem::replace(&mut state.used_this_frame, false)
            {
                visit(id, entry.retention);
            }
        }
    }

    /// Drops shared-backed entries whose generation differs or is gone,
    /// returning the dropped `(id, resource)` pairs for the caller to
    /// release. Bypassed entries are never generation-pruned — they have no
    /// shared generation — and are bounded by age eviction instead.
    /// Dropping is always safe: submitted GPU work outlives the handles by
    /// the wgpu lifetime contract, and the next use re-resolves to the
    /// current shared generation.
    pub fn prune_stale(&mut self, current_generation: &dyn Fn(K) -> Option<u64>) -> Vec<(K, R)> {
        let stale: Vec<K> = self
            .entries
            .iter()
            .filter(|(id, (entry, _))| match entry.retention {
                LocalImageRetention::Shared { generation } => {
                    current_generation(**id) != Some(generation)
                }
                LocalImageRetention::Bypassed => false,
            })
            .map(|(id, _)| *id)
            .collect();
        let mut dropped = Vec::with_capacity(stale.len());
        for id in stale {
            if let Some((entry, _)) = self.entries.remove(&id) {
                dropped.push((id, entry.resource));
            }
        }
        dropped
    }

    /// Reclaims entries the shared owner no longer retains, without needing
    /// frame activity: drops locally stale entries against the live shared
    /// generations and returns the dropped `(id, resource)` pairs. This is
    /// the production idle-reclamation orchestration — it reads generations
    /// from the shared policy itself rather than taking an arbitrary
    /// comparison closure — for renderers that present no frames while
    /// shared churn moves on. Safe on idle clients for the same reason as
    /// [`Self::prune_stale`].
    pub fn reclaim_stale(&mut self, shared: &SharedTextureCache<K>) -> Vec<(K, R)> {
        let stamp = (shared.instance, shared.eviction_revision);
        if self.pruned_at == Some(stamp) {
            return Vec::new();
        }
        let dropped = self.prune_stale(&|id| shared.generation(id));
        self.pruned_at = Some(stamp);
        dropped
    }

    /// Drops entries unused for more than `max_unused_frames`, returning
    /// how many went. This is the age half of local retention; generation
    /// staleness is handled by [`Self::prune_stale`]. The bound counts
    /// presented frames, not wall-clock idle time: a renderer presenting
    /// no frames retains everything until it resumes, reclaims, or drops.
    /// Do not read this as an idle-retention bound.
    pub fn evict_unused(&mut self, frame: u64, max_unused_frames: u64) -> usize {
        let before = self.entries.len();
        self.entries.retain(|_, (_, state)| {
            frame.saturating_sub(state.last_used_frame) <= max_unused_frames
        });
        before - self.entries.len()
    }

    /// Coordinates one frame with the shared owner: flushes this frame's
    /// batched use as generation-checked touches (shared-backed entries
    /// only; bypassed entries never contact shared state), then drops
    /// locally stale entries. Returns `(refreshed, pruned_ids)`. Holds no
    /// lock itself; the caller passes the (already locked) shared policy
    /// once, so a frame costs at most one shared acquisition no matter how
    /// many draws ran.
    ///
    /// Coherence granularity is one frame: protection lands when the sync
    /// runs, so a churn admission earlier in the same frame can still evict
    /// an entry whose touch has not landed yet. That entry's owner
    /// re-resolves on its next use (a shared hit on the replacement, or a
    /// counted re-upload), so the system converges instead of sticking.
    pub fn sync_with_shared(&mut self, shared: &mut SharedTextureCache<K>) -> (usize, Vec<K>) {
        let mut refreshed = 0;
        self.drain_frame_use_with(|id, retention| {
            if let LocalImageRetention::Shared { generation } = retention
                && shared.touch(id, generation)
            {
                refreshed += 1;
            }
        });
        let pruned: Vec<K> = self
            .reclaim_stale(shared)
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        (refreshed, pruned)
    }
}

/// Renderer capability driven by host event-loop maintenance: release
/// locally retained textures the shared owner dropped, returning how many
/// went. This is the dispatch interface hosts program against; fakes
/// implement it behind the same dispatch in tests.
pub trait ReclaimStaleTextures {
    fn reclaim_stale_textures(&mut self) -> usize;
}

/// Host-side maintenance dispatch for shared image retention. Tracks the
/// shared eviction revision across passes so passes with no evictions
/// touch no renderer: `maintain` returns 0 without calling any client.
/// Otherwise it drives reclamation on every client and returns the total
/// released. The revision is read before any client runs and no shared
/// lock is held while clients run, so an eviction landing mid-pass is
/// picked up — with a fresh comparison — on the next pass instead of
/// being missed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SharedImageMaintenance {
    last_seen_eviction_revision: u64,
}

impl SharedImageMaintenance {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Runs one maintenance pass against `eviction_revision` (read from
    /// [`SharedGpuContext::image_eviction_revision`]). Returns textures
    /// released across all clients, or 0 without contacting any client
    /// when nothing evicted since the last pass.
    pub fn maintain<'a>(
        &mut self,
        eviction_revision: u64,
        clients: impl IntoIterator<Item = &'a mut dyn ReclaimStaleTextures>,
    ) -> usize {
        if eviction_revision == self.last_seen_eviction_revision {
            return 0;
        }
        self.last_seen_eviction_revision = eviction_revision;
        clients
            .into_iter()
            .map(|client| client.reclaim_stale_textures())
            .sum()
    }
}

/// Read-only shared GPU ownership diagnostics. Counts describe one
/// application/device, rather than any individual presentation surface.
/// Image-texture counters come from the device-owned admission policy:
/// `shared_image_*` describe retained map entries and dropped entries,
/// never freed GPU memory — an evicted entry still referenced elsewhere
/// (renderer bindings, active frames, submitted work) frees nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SharedGpuDiagnostics {
    pub device_generation: u64,
    pub pipeline_variants: usize,
    /// Successfully compiled pipelines; unused deferred descriptors are excluded.
    pub pipeline_count: usize,
    pub shared_image_resources: usize,
    pub shared_glyph_resources: usize,
    pub shared_gradient_resources: usize,
    pub glyph_atlas_pages: usize,
    /// Nominal texel bytes retained in the shared image map. An accounting
    /// estimate, not physical GPU memory (see [`SharedTextureBudget`]).
    pub shared_image_texel_bytes: u64,
    /// Map entries dropped by image-texture budget eviction.
    pub shared_image_evictions: u64,
    /// Dropped entries still referenced elsewhere at drop time.
    pub shared_image_evicted_live: u64,
    /// Uploads served without shared admission (over budget by size).
    pub shared_image_unadmitted: u64,
    /// Touches refused because the caller named a superseded generation.
    pub shared_image_stale_touches: u64,
    /// Nominal texel bytes retained in the shared gradient map. An
    /// accounting estimate, not physical GPU memory.
    pub shared_gradient_texel_bytes: u64,
    /// Map entries dropped by gradient budget eviction.
    pub shared_gradient_evictions: u64,
    /// Dropped gradient entries still referenced elsewhere at drop time.
    pub shared_gradient_evicted_live: u64,
    /// Gradient uploads served without shared admission.
    pub shared_gradient_unadmitted: u64,
    /// Gradient touches refused on superseded generations.
    pub shared_gradient_stale_touches: u64,
    /// Glyph atlas pages retired by eviction or tightening (cumulative).
    /// Residency itself is `glyph_atlas_pages` above; this counter proves
    /// turnover happened.
    pub glyph_page_evictions: u64,
}

/// Per-window presentation state that is independent of the shared GPU
/// device. It deliberately remains useful in headless tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowGpuPresentation {
    pub physical_size: PhysicalSize,
    pub surface_generation: u64,
    pub configured: bool,
    pub presented_frames: u64,
    pub skipped_frames: u64,
    /// Frames settled as [`crate::FrameOutcome::Unchanged`]: the surface
    /// already showed the requested scene, so nothing was drawn.
    pub unchanged_frames: u64,
}
impl WindowGpuPresentation {
    #[must_use]
    pub const fn new(physical_size: PhysicalSize) -> Self {
        let configured = !physical_size.is_zero();
        Self {
            physical_size,
            surface_generation: if configured { 1 } else { 0 },
            configured,
            presented_frames: 0,
            skipped_frames: 0,
            unchanged_frames: 0,
        }
    }
    /// Updates only this window's physical presentation state. A zero-sized
    /// surface is intentionally left unconfigured until it becomes valid.
    pub fn resize(&mut self, physical_size: PhysicalSize) -> bool {
        self.physical_size = physical_size;
        self.configured = !physical_size.is_zero();
        if self.configured {
            self.surface_generation = self
                .surface_generation
                .checked_add(1)
                .expect("GPU surface generation exhausted");
        }
        self.configured
    }
    /// Records a recoverable surface loss. Device loss belongs to the shared
    /// context; this method cannot affect another window's surface state.
    pub fn surface_lost(&mut self) {
        if self.configured {
            self.surface_generation = self
                .surface_generation
                .checked_add(1)
                .expect("GPU surface generation exhausted");
        }
    }
    pub fn record_present(&mut self) {
        self.presented_frames = self.presented_frames.saturating_add(1);
    }
    pub fn record_skipped(&mut self) {
        self.skipped_frames = self.skipped_frames.saturating_add(1);
    }
    pub fn record_unchanged(&mut self) {
        self.unchanged_frames = self.unchanged_frames.saturating_add(1);
    }
}

pub(crate) struct NativeGpuSurface {
    #[cfg(all(windows, feature = "dx12"))]
    pub(crate) composition: Option<crate::renderer::native_animation::Composition>,
    pub(crate) target: WindowSurfaceTarget,
    pub(crate) surface: wgpu::Surface<'static>,
}

/// Presentation state for one native window, or unconfigured state for a
/// renderer used exclusively for offscreen images.
pub struct WindowGpuState {
    pub(crate) native: Option<NativeGpuSurface>,
    pub(crate) config: wgpu::SurfaceConfiguration,
    pub(crate) transparency_mode: TransparencyMode,
    pub(crate) background_color: Color,
    pub(crate) alpha_plan: SurfaceAlphaPlan,
    /// Full-window clip stencil, allocated by the first frame that draws a
    /// stencil clip and released on resize. Most UIs never need it.
    pub(crate) stencil: Option<crate::renderer::WindowStencil>,
    pub(crate) presentation: WindowGpuPresentation,
    /// The frame a renderer without a surface draws into once it has a size.
    pub(crate) headless_frame: Option<wgpu::Texture>,
}
impl WindowGpuState {
    #[must_use]
    pub const fn presentation(&self) -> WindowGpuPresentation {
        self.presentation
    }

    /// Concrete native-compositor alpha contract selected for this surface.
    #[must_use]
    pub const fn alpha_plan(&self) -> SurfaceAlphaPlan {
        self.alpha_plan
    }

    #[must_use]
    pub const fn transparency_mode(&self) -> TransparencyMode {
        self.transparency_mode
    }

    #[must_use]
    pub const fn background_color(&self) -> Color {
        self.background_color
    }
}

/// Device-wide GPU ownership. Cloning this value never creates another
/// `Instance`, `Adapter`, `Device`, or `Queue`; it merely gives another window
/// access to the same application-owned GPU context.
#[derive(Clone)]
pub struct SharedGpuContext {
    pub(crate) inner: Arc<SharedGpuContextInner>,
}
pub(crate) struct SharedGpuContextInner {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    startup: Option<crate::backend_policy::StartupState>,
    #[cfg(not(incular_d3d11))]
    pub(crate) glyph_compaction: std::sync::OnceLock<Option<wgpu::ComputePipeline>>,
    pub(crate) prediction: Arc<crate::deferred_pipeline::Prediction>,
    recording: std::sync::atomic::AtomicUsize,
    deferred_trim: std::sync::atomic::AtomicBool,
    /// One ticket here and one per live renderer. Context clones and owned
    /// captures hold none. Used by pressure and explicit reconfiguration.
    pub(crate) renderer_tickets: Arc<()>,
    pub(crate) instance: wgpu::Instance,
    pub(crate) adapter: wgpu::Adapter,
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    /// The same device as external texture sources see it.
    pub(crate) gpu: crate::GpuDevice,
    pub(crate) device_generation: u64,
    /// Shared pipeline sets by surface format: one entry per configured
    /// format, created once on first renderer init and never evicted.
    /// Retention is bounded by construction, so there is deliberately no
    /// budget or eviction machinery here:
    /// - Keys are only surface-advertised `TextureFormat`s, written solely
    ///   by renderer initialization (`register_pipeline_resources`) and
    ///   read solely by renderer initialization (`pipeline_resources`) —
    ///   never per frame, draw, or resource. Retention is bounded by the
    ///   supported format-key space: entries only arise for formats the
    ///   surface stack actually configures, not one per adapter, window,
    ///   or frame.
    /// - Each entry holds the closed `pipeline_contracts()` registry (12
    ///   fixed classes + 11 Porter-Duff blends + 4 clip-mask directions =
    ///   27 contracts), each compiled at most once on first use per format.
    /// - Renderers clone shared deferred entries and wgpu resource handles
    ///   (reference-counted ownership, never duplicate GPU allocations),
    ///   so dropping shared-cache ownership cannot invalidate an active
    ///   renderer or submitted work; dropping every renderer and the
    ///   context releases everything. No removal path exists.
    /// - Racing first initializations for one format may each build a set,
    ///   but registration keeps the first (`or_insert_with`) and drops the
    ///   loser unretained: duplicate retention is impossible, at most
    ///   transient duplicate creation work.
    ///
    /// Pipeline memory is driver-opaque: diagnostics report entry counts
    /// (`pipeline_variants`, `pipeline_count`) and tracked ownership,
    /// never invented GPU-byte estimates.
    pub(crate) pipelines: Mutex<FastHashMap<wgpu::TextureFormat, Arc<SharedPipelineResources>>>,
    pub(crate) resources: Mutex<SharedGpuResources>,
    /// Bytes written for retained device-level textures (images, gradient
    /// LUTs). These uploads happen once per resource rather than per frame.
    pub(crate) texture_upload_bytes: std::sync::atomic::AtomicU64,
}
impl Drop for SharedGpuContextInner {
    fn drop(&mut self) {
        // Every renderer of the device is gone.
        self.gpu.retire();
    }
}
pub(crate) struct SharedGpuResources {
    governor: governor::Governor,
    pub(crate) registry: SharedGpuResourceRegistry,
    pub(crate) images: FastHashMap<ImageId, Arc<SharedGpuImage>>,
    pub(crate) image_pages: Vec<crate::image_pages::ImagePage>,
    /// Device-owned admission/eviction/accounting for `images`. The map
    /// keys always equal the policy entries: every admission and eviction
    /// updates both together, and oversized uploads bypass both.
    pub(crate) image_textures: SharedTextureCache<ImageId>,
    /// Who can still draw each admitted image. Every decode has its own
    /// [`ImageId`], so once all handles are gone the texture can never be
    /// requested again and is released instead of waiting for LRU pressure.
    pub(crate) image_owners: FastHashMap<ImageId, incular_image::WeakImageHandle>,
    pub(crate) gradients: FastHashMap<GradientResourceKey, Arc<SharedGpuGradient>>,
    /// Device-owned admission/eviction/accounting for `gradients`, under
    /// the same map-keys-equal-policy-entries invariant.
    pub(crate) gradient_textures: SharedTextureCache<GradientResourceKey>,
    /// Per-family admission sequence for gradients, which carry no registry
    /// identity. Bumped once per gradient admission; unlike registry
    /// identities it is scoped to this cache and only needs uniqueness
    /// within one key's re-upload history.
    pub(crate) gradient_generation: u64,
    pub(crate) glyph_atlas: GlyphAtlas,
    pub(crate) glyph_pages: Vec<Option<SharedGpuAtlasPage>>,
    glyph_uploads: crate::glyph_uploads::GlyphUploads,
    pub(crate) color_glyphs: crate::color_glyphs::ColorGlyphs,
    /// Atlas eviction revision at the last shared texture-slot prune, so
    /// resolves without intervening retirements skip the scan.
    pub(crate) glyph_prune_revision: u64,
}
pub(crate) struct SharedGpuImage {
    pub(crate) identity: SharedGpuResourceId,
    /// Published only after the producer's conversion commands are on the
    /// shared queue, so another renderer's submit reads initialized data.
    #[cfg(not(incular_d3d11))]
    pub(crate) shared_mips: std::sync::OnceLock<Arc<crate::pipelines::GpuImageMips>>,
    pub(crate) _texture: wgpu::Texture,
    pub(crate) view: wgpu::TextureView,
    pub(crate) width: u32,
    pub(crate) height: u32,
}
/// What one renderer acquisition of a shared texture established: the
/// renderer-integration handoff between shared upload and local retention
/// (this crate's API class is backend, covering custom rendering
/// integrations that acquire from the shared context the same way).
/// `uploaded` reports a fresh GPU upload versus shared reuse — an
/// independent fact, kept separate. Admission has one authoritative
/// representation, the `generation`: `Some` names the admitted upload for
/// local retention bookkeeping (registry identity for images, admission
/// sequence for gradients), `None` means the upload bypassed admission.
/// A contradictory state is unrepresentable in every build, not merely
/// debug-asserted.
pub struct SharedTextureAcquisition<R> {
    pub(crate) resource: R,
    pub(crate) uploaded: bool,
    pub(crate) generation: Option<u64>,
}

impl<R> SharedTextureAcquisition<R> {
    /// Builds an acquisition. Admission follows from `generation` alone:
    /// `Some` admits, `None` bypasses. There is no separate admission flag
    /// to contradict it.
    pub fn new(resource: R, uploaded: bool, generation: Option<u64>) -> Self {
        Self {
            resource,
            uploaded,
            generation,
        }
    }

    /// Whether the upload was admitted to shared retention. Derived from
    /// the generation; see the type documentation.
    #[must_use]
    pub fn admitted(&self) -> bool {
        self.generation.is_some()
    }

    /// Splits an acquisition into the `(resource, retention)` pair the
    /// renderer inserts locally. The shared handle moves over unchanged —
    /// generic over `R`, this conversion cannot name (and therefore cannot
    /// re-wrap or clone) any inner handle — so liveness checks observe
    /// renderer ownership, and retention follows admission exactly.
    pub fn into_local_parts(self) -> (R, LocalImageRetention) {
        let retention = self
            .generation
            .map_or(LocalImageRetention::Bypassed, |generation| {
                LocalImageRetention::Shared { generation }
            });
        (self.resource, retention)
    }
}

/// Image-texture acquisition: admitted uploads additionally carry a
/// registry identity; bypassed uploads hold a fresh per-upload identity
/// with no registry entry.
pub(crate) type SharedImageAcquisition = SharedTextureAcquisition<Arc<SharedGpuImage>>;

/// Gradient-texture acquisition. Gradients carry no registry identity at
/// all; generations come from the per-family admission sequence.
pub(crate) type SharedGradientAcquisition = SharedTextureAcquisition<Arc<SharedGpuGradient>>;
pub(crate) struct SharedGpuGradient {
    pub(crate) resource: GpuGradient,
}
/// Shared-cache key for one gradient lookup texture: the normalized stops
/// identity plus the target surface format. Stops identities are minted
/// per construction (clones intentionally share), so distinct descriptions
/// never alias — even byte-identical stops built separately upload
/// separately — while geometry (kind, endpoints) flows to shaders through
/// instance parameters, never through this key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GradientResourceKey {
    pub gradient: GradientId,
    /// A bind group is pipeline-layout compatible only within this explicit
    /// target-format pipeline variant.
    pub format: wgpu::TextureFormat,
}

/// Texel bytes of an ordinary smooth gradient's 256-sample RGBA8 LUT.
/// Exact stop tables use their actual texture byte count.
pub const SHARED_GRADIENT_TEXEL_BYTES: u64 = 256 * 4;
pub(crate) struct SharedGpuAtlasPage {
    pub(crate) texture: wgpu::Texture,
    pub(crate) generation: u64,
}

/// A WGPU instance, with the choice that depends on how it was configured.
#[cfg(not(incular_d3d11))]
pub(crate) struct GpuInstance {
    instance: wgpu::Instance,
    /// Whether devices of it may draw glyphs indirectly.
    indirect: bool,
}

#[cfg(not(incular_d3d11))]
impl GpuInstance {
    /// Loads the graphics drivers. `adjust` changes the usual configuration.
    pub(crate) fn new(adjust: impl FnOnce(&mut wgpu::InstanceDescriptor)) -> Self {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
        // The Android emulator's host-GPU Vulkan driver (gfxstream,
        // `vulkan.ranchu.so`) segfaults in `vkSetDebugUtilsObjectNameEXT`,
        // which wgpu calls for every labelled object in debug builds. Labels
        // only help native GPU debuggers, which Android rarely attaches.
        #[cfg(target_os = "android")]
        descriptor.flags.remove(wgpu::InstanceFlags::DEBUG);
        #[cfg(all(windows, feature = "dx12", not(feature = "static-dxc")))]
        crate::dx12_compiler::prefer_dxc(&mut descriptor.backend_options.dx12.shader_compiler);
        adjust(&mut descriptor);
        let indirect = crate::renderer::indirect_glyphs::configure(&mut descriptor);
        let instance = wgpu::Instance::new(descriptor);
        Self { instance, indirect }
    }
}

impl SharedGpuContext {
    /// Waits for the submitted work of every window, at most `timeout`.
    /// Returns whether all of it finished. The Direct3D 11 renderer cannot
    /// wait and always returns false.
    pub fn wait_for_submitted_work(&self, timeout: std::time::Duration) -> bool {
        #[cfg(incular_d3d11)]
        {
            let _ = timeout;
            false
        }
        #[cfg(not(incular_d3d11))]
        self.inner
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(timeout),
            })
            .is_ok()
    }

    /// Creates the one device context to be shared by every desktop window in
    /// an application. The owned target and transparency mode select an adapter
    /// that satisfies the first window's presentation contract. The temporary
    /// surface and target are released before this method returns; the shared
    /// context does not retain the first window.
    pub async fn new(
        target: WindowSurfaceTarget,
        transparency_mode: TransparencyMode,
    ) -> Result<Self, RendererError> {
        #[cfg(incular_d3d11)]
        {
            let (instance, adapter, device, queue) = crate::d3d11::open_device(false)?;
            let surface = target
                .create_surface(&instance)
                .map_err(RendererError::Surface)?;
            SurfaceAlphaPlan::select(
                transparency_mode,
                &surface.get_capabilities(&adapter).alpha_modes,
            )
            .map_err(RendererError::SurfaceAlpha)?;
            Ok(Self::from_device(instance, adapter, device, queue))
        }
        #[cfg(not(incular_d3d11))]
        Self::select_backend(target, transparency_mode).await
    }

    #[cfg(not(incular_d3d11))]
    async fn select_backend(
        target: WindowSurfaceTarget,
        transparency_mode: TransparencyMode,
    ) -> Result<Self, RendererError> {
        // Avoid loading every vendor's Vulkan/OpenGL runtime for an ordinary
        // Windows window. Explicit backend/adapter choices keep WGPU's behavior.
        // Retry the broader set only when DX12 cannot meet the surface contract.
        let backends = wgpu::Instance::enabled_backend_features();
        if backends.is_empty() {
            return Err(RendererError::BackendUnsupported(
                "no WGPU backend was compiled".into(),
            ));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(requested) = std::env::var_os("WGPU_BACKEND") {
            let selected = wgpu::Backends::from_comma_list(&requested.to_string_lossy());
            if !selected.intersects(backends) {
                return Err(RendererError::BackendUnsupported(
                    requested.to_string_lossy().into_owned(),
                ));
            }
        }
        // Browsers can expose WebGPU without an adapter (blocklisted or
        // GPU-less machines), and a canvas that handed out a WebGPU context
        // never yields a WebGL2 one. Probe for an adapter before the surface
        // claims the canvas, and use WebGL2 when there is none.
        if cfg!(target_arch = "wasm32")
            && backends.contains(wgpu::Backends::BROWSER_WEBGPU)
            && backends.contains(wgpu::Backends::GL)
            && std::env::var_os("WGPU_BACKEND").is_none()
        {
            let chosen = if wgpu::util::is_browser_webgpu_supported().await {
                wgpu::Backends::BROWSER_WEBGPU
            } else {
                wgpu::Backends::GL
            };
            return Self::new_with_backends(target, transparency_mode, Some(chosen)).await;
        }
        if cfg!(target_os = "windows")
            && backends.contains(wgpu::Backends::DX12)
            && backends.intersects(wgpu::Backends::VULKAN | wgpu::Backends::GL)
            && std::env::var_os("WGPU_BACKEND").is_none()
            && std::env::var_os("WGPU_ADAPTER_NAME").is_none()
        {
            match Self::new_with_backends(
                target.clone(),
                transparency_mode,
                Some(wgpu::Backends::DX12),
            )
            .await
            {
                Err(
                    RendererError::Adapter(_)
                    | RendererError::Surface(_)
                    | RendererError::SurfaceAlpha(_)
                    | RendererError::SurfaceConfigurationUnsupported,
                ) => {}
                Ok(shared)
                    if shared.inner.adapter.get_info().device_type == wgpu::DeviceType::Cpu => {}
                result => return result,
            }
        }
        #[cfg(any(target_os = "linux", target_os = "android"))]
        if let Some(backend) = crate::backend_policy::current() {
            // Each native driver gets a separate instance and surface. In
            // particular an Android Vulkan surface cannot be reused by GLES.
            return crate::backend_policy::try_backends(
                backend,
                async |backend| {
                    let startup = crate::backend_policy::StartupState::new(backend);
                    let _journal = startup.guard();
                    let mut shared =
                        Self::new_with_backends(target.clone(), transparency_mode, Some(backend))
                            .await?;
                    if shared.gpu().is_lost() {
                        return Err(RendererError::DeviceLost);
                    }
                    // No clone escapes new_with_backends until we return.
                    Arc::get_mut(&mut shared.inner)
                        .expect("fresh context")
                        .startup = Some(startup);
                    Ok(shared)
                },
                |failed| {
                    crate::backend_policy::give_up(failed)
                        .then(crate::backend_policy::current)
                        .flatten()
                },
            )
            .await;
        }
        Self::new_with_backends(target, transparency_mode, None).await
    }

    /// Advances the native automatic backend round after repeated device
    /// losses. Explicit overrides and single-backend platforms never change.
    #[must_use]
    pub fn give_up_backend() -> bool {
        #[cfg(any(target_os = "linux", target_os = "android"))]
        {
            crate::backend_policy::give_up_current()
        }
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        {
            false
        }
    }

    /// Opens the first renderer and its shared device together. A renderer
    /// initialization failure may require a different backend even when its
    /// adapter/device opened successfully. Drop the previous surface and
    /// device before attempting the next; retain the owned native target.
    pub async fn new_renderer(
        target: WindowSurfaceTarget,
        size: PhysicalSize,
        transparency_mode: TransparencyMode,
        background_color: Color,
    ) -> Result<(WgpuRenderer, Self), RendererError> {
        let shared = Self::new(target.clone(), transparency_mode).await?;
        Self::finish_first_renderer(shared, target, size, transparency_mode, background_color).await
    }

    #[cfg(target_os = "linux")]
    pub async fn new_renderer_preloaded(
        preload: crate::GpuPreload,
        target: WindowSurfaceTarget,
        size: PhysicalSize,
        transparency_mode: TransparencyMode,
        background_color: Color,
    ) -> Result<(WgpuRenderer, Self), RendererError> {
        let shared = Self::new_preloaded(preload, target.clone(), transparency_mode).await?;
        Self::finish_first_renderer(shared, target, size, transparency_mode, background_color).await
    }

    #[cfg(target_os = "linux")]
    pub async fn new_preloaded(
        preload: crate::GpuPreload,
        target: WindowSurfaceTarget,
        transparency_mode: TransparencyMode,
    ) -> Result<Self, RendererError> {
        let Some((instance, backend)) = preload.finish() else {
            return Self::new(target, transparency_mode).await;
        };
        let startup = backend.map(crate::backend_policy::StartupState::new);
        let journal = startup
            .as_ref()
            .and_then(crate::backend_policy::StartupState::guard);
        let result = match instance {
            Ok(instance) => Self::on_instance(instance, target.clone(), transparency_mode).await,
            Err(()) => Err(RendererError::DriverInitialization(
                "GPU preload worker failed".into(),
            )),
        };
        drop(journal);
        match result {
            Ok(mut shared) => {
                Arc::get_mut(&mut shared.inner)
                    .expect("fresh context")
                    .startup = startup;
                Ok(shared)
            }
            Err(error) => {
                if backend.is_some_and(crate::backend_policy::give_up) {
                    Self::new(target, transparency_mode).await
                } else {
                    Err(error)
                }
            }
        }
    }

    async fn finish_first_renderer(
        shared: Self,
        target: WindowSurfaceTarget,
        size: PhysicalSize,
        transparency_mode: TransparencyMode,
        background_color: Color,
    ) -> Result<(WgpuRenderer, Self), RendererError> {
        let result = shared
            .create_renderer(target.clone(), size, transparency_mode, background_color)
            .await
            .and_then(|renderer| {
                if shared.gpu().is_lost() {
                    Err(RendererError::DeviceLost)
                } else {
                    Ok(renderer)
                }
            });
        #[cfg(any(target_os = "linux", target_os = "android"))]
        if let Err(error) = &result
            && shared.try_alternate_startup_backend(error, true)
        {
            // Once is enough: the alternate's own failure is terminal for
            // this startup round. Release all old surface/device objects.
            drop(result);
            drop(shared);
            let alternate = Self::new(target.clone(), transparency_mode).await?;
            let renderer = alternate
                .create_renderer(target, size, transparency_mode, background_color)
                .await
                .and_then(|renderer| {
                    if alternate.gpu().is_lost() {
                        Err(RendererError::DeviceLost)
                    } else {
                        Ok(renderer)
                    }
                });
            if let Err(error) = &renderer {
                let _ = alternate.try_alternate_startup_backend(error, true);
            }
            return renderer.map(|renderer| (renderer, alternate));
        }
        result.map(|renderer| (renderer, shared))
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    pub(crate) fn startup_guard(&self) -> Option<crate::gpu_startup::Guard> {
        self.inner.startup.as_ref()?.guard()
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    pub(crate) fn note_startup_presented(&self) {
        if let Some(startup) = &self.inner.startup {
            startup.presented();
        }
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    pub(crate) fn try_alternate_startup_backend(
        &self,
        error: &RendererError,
        creating: bool,
    ) -> bool {
        self.inner
            .startup
            .as_ref()
            .is_some_and(|startup| startup.advance_after(error, creating))
    }

    /// If this device was lost before presenting, give the remaining native
    /// backend a turn. The renderer and host may notice the same loss on
    /// different threads; both see one decision.
    #[doc(hidden)]
    #[must_use]
    pub fn recover_startup_loss(&self) -> bool {
        #[cfg(any(target_os = "linux", target_os = "android"))]
        if self.gpu().is_lost()
            && let Some(startup) = &self.inner.startup
        {
            let _ = startup.advance_after(&RendererError::DeviceLost, false);
            return startup.switched();
        }
        false
    }

    #[cfg(not(incular_d3d11))]
    async fn new_with_backends(
        target: WindowSurfaceTarget,
        transparency_mode: TransparencyMode,
        backends: Option<wgpu::Backends>,
    ) -> Result<Self, RendererError> {
        let instance = GpuInstance::new(|descriptor| {
            // Probe the same alpha contract the animation visual will use.
            // wgpu defaults to opaque-only HWND swapchains. Keep an explicit
            // presentation-system override and non-opted-in windows untouched.
            #[cfg(all(windows, feature = "dx12"))]
            if target.native_animation
                && transparency_mode == TransparencyMode::Transparent
                && wgpu::Dx12SwapchainKind::from_env().is_none()
            {
                descriptor.backend_options.dx12.presentation_system =
                    wgpu::Dx12SwapchainKind::DxgiFromVisual;
            }
            if let Some(backends) = backends {
                descriptor.backends = backends;
            }
        });
        Self::on_instance(instance, target, transparency_mode).await
    }

    #[cfg(not(incular_d3d11))]
    async fn on_instance(
        GpuInstance { instance, indirect }: GpuInstance,
        target: WindowSurfaceTarget,
        transparency_mode: TransparencyMode,
    ) -> Result<Self, RendererError> {
        let surface = target
            .create_surface(&instance)
            .map_err(RendererError::Surface)?;
        let power_preference = wgpu::PowerPreference::from_env().unwrap_or_default();
        let requested_name = std::env::var("WGPU_ADAPTER_NAME")
            .ok()
            .filter(|name| !name.trim().is_empty());
        let adapter = if let Some(name) = requested_name {
            let query = name.trim().to_lowercase();
            let candidates = instance
                .enumerate_adapters(wgpu::Backends::all())
                .await
                .into_iter()
                .filter(|adapter| adapter.get_info().name.to_lowercase().contains(&query))
                .filter(|adapter| adapter.is_surface_supported(&surface))
                .filter(|adapter| {
                    adapter_supports_window_transparency(&surface, adapter, transparency_mode)
                });
            // Unlike wgpu's convenience environment helper, a bad override
            // returns a typed error. Never silently choose a different GPU.
            select_fallback_adapter(candidates, power_preference)
                .ok_or(RendererError::AdapterNameNotFound(name))?
        } else {
            let preferred_adapter = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    compatible_surface: Some(&surface),
                    power_preference,
                    ..Default::default()
                })
                .await
                .map_err(RendererError::Adapter)?;
            if adapter_supports_window_transparency(&surface, &preferred_adapter, transparency_mode)
            {
                preferred_adapter
            } else {
                let candidates = instance
                    .enumerate_adapters(wgpu::Backends::all())
                    .await
                    .into_iter()
                    .filter(|adapter| adapter.is_surface_supported(&surface))
                    .filter(|adapter| {
                        adapter_supports_window_transparency(&surface, adapter, transparency_mode)
                    });
                select_fallback_adapter(candidates, power_preference).ok_or(
                    RendererError::SurfaceAlpha(match transparency_mode {
                        TransparencyMode::Transparent => {
                            crate::surface::SurfaceAlphaError::TransparentCompositingUnsupported
                        }
                        TransparencyMode::Opaque => {
                            crate::surface::SurfaceAlphaError::NoOpaqueCompositingMode
                        }
                    }),
                )?
            }
        };
        let (device, queue) = Self::request_device(&adapter, indirect).await?;
        if cfg!(target_os = "windows")
            && crate::driver_workarounds::needs_present_bootstrap(&adapter.get_info())
        {
            let modules = crate::pipelines::shader_modules(
                &device,
                "AMD presentation bootstrap",
                crate::built_in_shaders::BOOTSTRAP_SHADER,
                crate::bind_layouts::ResourceSet::None,
                "vs_main",
                "fs_main",
            );
            crate::driver_workarounds::bootstrap_presentation(
                &surface,
                &adapter,
                &device,
                &queue,
                transparency_mode,
                modules,
            )
            .await?;
        }
        Ok(Self::from_device(instance, adapter, device, queue))
    }

    #[cfg(incular_d3d11)]
    pub(crate) async fn new_headless(prefer_software: bool) -> Result<Self, RendererError> {
        let (instance, adapter, device, queue) = crate::d3d11::open_device(prefer_software)?;
        Ok(Self::from_device(instance, adapter, device, queue))
    }

    /// A GPU context for offscreen recording without a native display surface,
    /// on the system's software renderer if it is preferred.
    #[cfg(not(incular_d3d11))]
    pub(crate) async fn new_headless(prefer_software: bool) -> Result<Self, RendererError> {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
        #[cfg(all(windows, feature = "dx12", not(feature = "static-dxc")))]
        crate::dx12_compiler::prefer_dxc(&mut descriptor.backend_options.dx12.shader_compiler);
        let indirect = crate::renderer::indirect_glyphs::configure(&mut descriptor);
        let instance = wgpu::Instance::new(descriptor);
        let options = wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::from_env().unwrap_or_default(),
            force_fallback_adapter: prefer_software,
            ..Default::default()
        };
        let mut adapter = instance.request_adapter(&options).await;
        // Apple's systems have no software renderer. Elsewhere its absence is
        // an error, because the GPU would draw something else unnoticed.
        if cfg!(target_vendor = "apple") && prefer_software && adapter.is_err() {
            adapter = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    force_fallback_adapter: false,
                    ..options
                })
                .await;
        }
        let adapter = adapter.map_err(RendererError::Adapter)?;
        let (device, queue) = Self::request_device(&adapter, indirect).await?;
        Ok(Self::from_device(instance, adapter, device, queue))
    }

    /// Fits glyphs as `hinting` says. For a new context, whose atlas is empty.
    pub(crate) fn set_glyph_hinting(&self, hinting: crate::GlyphHinting) {
        let mut resources = self.inner.resources.lock().expect("shared resource lock");
        let atlas = std::mem::take(&mut resources.glyph_atlas);
        resources.glyph_atlas = atlas.with_hinting(hinting);
    }

    #[cfg(not(incular_d3d11))]
    async fn request_device(
        adapter: &wgpu::Adapter,
        indirect: bool,
    ) -> Result<(wgpu::Device, wgpu::Queue), RendererError> {
        // GPU timing is opt-in (enabled by desktop DevTools). Ordinary apps
        // do not allocate query pools or readback buffers just to paint.
        // Unsupported adapters still report unavailable instead of failing.
        let adapter_features = adapter.features();
        let mut required_features = wgpu::Features::default();
        let views = crate::bind_layouts::IMAGE_VIEWS as u32;
        let indexing = crate::image_tables::indexing_features();
        let indexed = !cfg!(target_arch = "wasm32")
            && adapter_features.contains(indexing)
            && adapter.limits().max_binding_array_elements_per_shader_stage >= views
            && adapter.limits().max_sampled_textures_per_shader_stage > views
            && std::env::var_os("INCULAR_GPU_DISABLE_BINDING_ARRAYS").is_none();
        if indexed {
            required_features |= indexing;
        }
        if indirect && crate::renderer::indirect_glyphs::supported(adapter) {
            required_features |= crate::renderer::indirect_glyphs::features();
        }
        if cfg!(feature = "gpu-profiling")
            && adapter_features.contains(wgpu::Features::TIMESTAMP_QUERY)
        {
            required_features |= wgpu::Features::TIMESTAMP_QUERY;
        }
        // Cost nothing until an application imports a texture: frames of
        // cameras and decoders in one two-plane texture, and their 10-bit
        // samples.
        #[cfg(not(target_arch = "wasm32"))]
        {
            required_features |= adapter_features
                & (wgpu::Features::TEXTURE_FORMAT_NV12
                    | wgpu::Features::TEXTURE_FORMAT_P010
                    | wgpu::Features::TEXTURE_FORMAT_16BIT_NORM);
        }
        #[cfg(target_os = "linux")]
        {
            required_features |= adapter_features & wgpu::Features::VULKAN_EXTERNAL_MEMORY_DMA_BUF;
        }
        // Built-in pipelines pass precompiled DXIL or Metal libraries to the
        // driver.
        #[cfg(incular_precompiled)]
        {
            required_features |= crate::precompiled_shaders::required_features(adapter);
        }
        // The common UI path needs far fewer live descriptors. Applications
        // retaining unusually many bind groups can opt back into a larger
        // heap without changing any image, gradient or glyph capability.
        let max_non_sampler_bindings = std::env::var("INCULAR_GPU_MAX_NON_SAMPLER_BINDINGS")
            .ok()
            .and_then(|value| value.parse::<u32>().ok())
            .filter(|value| *value > 0)
            .unwrap_or(8_192);
        let descriptor = wgpu::DeviceDescriptor {
            label: Some("incular shared device"),
            required_features,
            // DX12 eagerly allocates this descriptor heap. The WGPU
            // default reserves one million live non-sampler bindings,
            // far beyond retained UI caches, and costs substantial iGPU
            // system RAM even when almost all descriptors are unused.
            // A higher opt-in limit keeps unusually large applications
            // supported while ordinary windows reserve less memory.
            // Browser adapters (WebGL2 in particular) are below WGPU's
            // native defaults; request exactly what the adapter offers.
            required_limits: if cfg!(target_arch = "wasm32") {
                adapter.limits()
            } else {
                // Some native adapters sit just below WGPU's defaults
                // (the iOS simulator allows 15 inter-stage variables,
                // not 16); never request more than the adapter has.
                wgpu::Limits {
                    max_non_sampler_bindings,
                    max_binding_array_elements_per_shader_stage: if indexed { views } else { 0 },
                    ..Default::default()
                }
                .or_worse_values_from(&adapter.limits())
            },
            // Fixed 4 MiB suballocation blocks, WGPU's smallest. Anything
            // larger (layer targets, big images) gets a dedicated block of
            // exactly its size that is returned the moment it is freed.
            // Growing blocks (up to 64 MiB) left a UI's few large,
            // short-lived targets scattered over mostly empty blocks:
            // about 100 MiB reserved beyond what was allocated. This is
            // a block-size hint, not a cap on app resources.
            memory_hints: wgpu::MemoryHints::Manual {
                suballocated_device_memory_block_size: GPU_MEMORY_BLOCK_BYTES
                    ..GPU_MEMORY_BLOCK_BYTES,
            },
            ..Default::default()
        };
        #[cfg(all(target_os = "android", feature = "vulkan"))]
        if let Some(device) =
            crate::external_texture::hardware_buffer::request_device(adapter, &descriptor)
        {
            return device.map_err(RendererError::Device);
        }
        adapter
            .request_device(&descriptor)
            .await
            .map_err(RendererError::Device)
    }

    fn from_device(
        instance: wgpu::Instance,
        adapter: wgpu::Adapter,
        device: wgpu::Device,
        queue: wgpu::Queue,
    ) -> Self {
        Self {
            inner: Arc::new(SharedGpuContextInner {
                #[cfg(any(target_os = "linux", target_os = "android"))]
                startup: None,
                #[cfg(not(incular_d3d11))]
                glyph_compaction: Default::default(),
                prediction: Arc::default(),
                recording: Default::default(),
                deferred_trim: Default::default(),
                renderer_tickets: Arc::new(()),
                instance,
                adapter,
                gpu: crate::GpuDevice::new(&device, &queue),
                device,
                queue,
                device_generation: 1,
                pipelines: Mutex::new(FastHashMap::default()),
                resources: Mutex::new(SharedGpuResources {
                    governor: Default::default(),
                    registry: SharedGpuResourceRegistry::default(),
                    images: FastHashMap::default(),
                    image_owners: FastHashMap::default(),
                    image_pages: Vec::new(),
                    image_textures: SharedTextureCache::new(),
                    gradients: FastHashMap::default(),
                    gradient_textures: SharedTextureCache::new(),
                    gradient_generation: 0,
                    glyph_atlas: GlyphAtlas::for_shared_renderer(),
                    glyph_pages: Vec::new(),
                    glyph_uploads: crate::glyph_uploads::GlyphUploads::default(),
                    color_glyphs: crate::color_glyphs::ColorGlyphs::default(),
                    glyph_prune_revision: 0,
                }),
                texture_upload_bytes: std::sync::atomic::AtomicU64::new(0),
            }),
        }
    }
    /// The device and queue of this context, as sources of external textures
    /// are given them.
    #[must_use]
    pub fn gpu(&self) -> &crate::GpuDevice {
        &self.inner.gpu
    }

    /// Whether the device draws on the CPU, for want of a GPU that works.
    #[must_use]
    pub fn is_software(&self) -> bool {
        #[cfg(incular_d3d11)]
        return self.inner.adapter.software;
        #[cfg(not(incular_d3d11))]
        return self.inner.adapter.get_info().device_type == wgpu::DeviceType::Cpu;
    }

    /// Creates a renderer for one additional native surface without creating a
    /// second device context.
    pub async fn create_renderer(
        &self,
        target: WindowSurfaceTarget,
        size: PhysicalSize,
        transparency_mode: TransparencyMode,
        background_color: Color,
    ) -> Result<WgpuRenderer, RendererError> {
        #[cfg(any(target_os = "linux", target_os = "android"))]
        let _journal = self.startup_guard();
        WgpuRenderer::new_with_shared(
            self.clone(),
            target,
            size,
            transparency_mode,
            background_color,
        )
        .await
    }
    /// Snapshot of the backend allocator, when supported. Reserved blocks may
    /// exceed live resource bytes. This excludes driver and presentation memory
    /// and is intentionally queried on demand rather than once per frame.
    #[must_use]
    pub fn allocator_report(&self) -> Option<wgpu::AllocatorReport> {
        self.inner.device.generate_allocator_report()
    }

    #[must_use]
    pub fn diagnostics(&self) -> SharedGpuDiagnostics {
        let pipelines = self.inner.pipelines.lock().expect("shared pipeline lock");
        let resources = self.inner.resources.lock().expect("shared resource lock");
        // The shared image map keys always equal the policy entries:
        // admission and eviction update both together, and oversized
        // uploads bypass both.
        debug_assert_eq!(
            resources.registry.image_count(),
            resources.image_textures.retained_entries()
        );
        let image_counters = resources.image_textures.counters();
        let gradient_counters = resources.gradient_textures.counters();
        SharedGpuDiagnostics {
            device_generation: self.inner.device_generation,
            pipeline_variants: pipelines.len(),
            pipeline_count: pipelines
                .values()
                .map(|resources| resources.created_count())
                .sum(),
            shared_image_resources: resources.registry.image_count(),
            shared_glyph_resources: resources.registry.glyph_count(),
            shared_gradient_resources: resources.gradients.len(),
            glyph_atlas_pages: resources.glyph_atlas.live_page_count(),
            shared_image_texel_bytes: resources.image_textures.retained_bytes(),
            shared_image_evictions: image_counters.evictions,
            shared_image_evicted_live: image_counters.evicted_live,
            shared_image_unadmitted: image_counters.unadmitted_uploads,
            shared_image_stale_touches: image_counters.stale_touches,
            shared_gradient_texel_bytes: resources.gradient_textures.retained_bytes(),
            shared_gradient_evictions: gradient_counters.evictions,
            shared_gradient_evicted_live: gradient_counters.evicted_live,
            shared_gradient_unadmitted: gradient_counters.unadmitted_uploads,
            shared_gradient_stale_touches: gradient_counters.stale_touches,
            glyph_page_evictions: resources.glyph_atlas.counters().glyph_page_evictions,
        }
    }
    /// Eviction revision of the device-owned image-texture cache: advances
    /// once per dropped entry. Host event loops service per-renderer
    /// reclamation only when this moves, so idle passes cost one integer
    /// comparison and no renderer visits.
    #[must_use]
    pub fn image_eviction_revision(&self) -> u64 {
        self.inner
            .resources
            .lock()
            .expect("shared resource lock")
            .image_textures
            .eviction_revision()
    }

    /// Marks atlas `pages` used by a draw resolved in an earlier frame, when
    /// each still holds the generation it names; see
    /// [`crate::GlyphAtlas::touch_pages`].
    pub(crate) fn touch_glyph_pages(&self, pages: &[(u16, u64)]) -> bool {
        self.inner
            .resources
            .lock()
            .expect("shared resource lock")
            .glyph_atlas
            .touch_pages(pages)
    }

    /// Combined texture-eviction revision across the image, gradient, and
    /// glyph-page caches: the saturating sum of all three revisions. Any
    /// family's eviction strictly advances it (none ever decreases), so one
    /// comparison gates host maintenance for all — while no family evicts,
    /// no renderer is visited at all.
    #[must_use]
    pub fn texture_eviction_revision(&self) -> u64 {
        let resources = self.inner.resources.lock().expect("shared resource lock");
        resources
            .image_textures
            .eviction_revision()
            .checked_add(resources.gradient_textures.eviction_revision())
            .and_then(|revision| revision.checked_add(resources.glyph_atlas.eviction_revision()))
            .expect("combined GPU eviction revision exhausted")
    }

    /// Whether the shared gradient map currently retains `key`. Used by
    /// renderer debug assertions to verify admitted acquisitions.
    pub(crate) fn gradient_textures_contains(&self, key: &GradientResourceKey) -> bool {
        self.inner
            .resources
            .lock()
            .expect("shared resource lock")
            .gradient_textures
            .contains(key)
    }

    /// Current shared texture for an image, or none after eviction. Icons
    /// on one page share an identity. If another sampling mode also needed
    /// a standalone texture, prefer its identity while it is resident.
    #[must_use]
    pub fn image_resource_identity(&self, image: ImageId) -> Option<SharedGpuResourceId> {
        let resources = self.inner.resources.lock().expect("shared resource lock");
        let ids = &resources.registry.images;
        ids.get(&image).copied().or_else(|| {
            let page = resources
                .image_pages
                .iter()
                .find_map(|p| p.texture_for(image))?;
            ids.get(&page).copied()
        })
    }
    #[must_use]
    pub fn glyph_resource_identity(&self, glyph: GlyphCacheKey) -> Option<SharedGpuResourceId> {
        self.glyph_instance_resource_identity(&glyph.into())
    }

    #[must_use]
    pub fn glyph_instance_resource_identity(
        &self,
        glyph: &GlyphInstanceKey,
    ) -> Option<SharedGpuResourceId> {
        self.inner
            .resources
            .lock()
            .expect("shared resource lock")
            .registry
            .glyphs
            .get(glyph)
            .copied()
    }
    pub(crate) fn create_surface(
        &self,
        target: WindowSurfaceTarget,
    ) -> Result<wgpu::Surface<'static>, RendererError> {
        target
            .create_surface(&self.inner.instance)
            .map_err(RendererError::Surface)
    }
    /// Clones the retained pipeline set for `format`, if a renderer has
    /// already created and registered it. Shared reuse path: every later
    /// window on the same format binds these objects instead of building
    /// its own set.
    pub(crate) fn pipeline_resources(
        &self,
        format: wgpu::TextureFormat,
    ) -> Option<Arc<SharedPipelineResources>> {
        self.inner
            .pipelines
            .lock()
            .expect("shared pipeline lock")
            .get(&format)
            .cloned()
    }
    /// Retains one pipeline set per surface format, keeping the first set
    /// when racing initializations build two (the loser drops unretained).
    /// Entries are never removed: the format key space is bounded by
    /// configured surfaces (see the `pipelines` field), so no eviction
    /// budget applies.
    pub(crate) fn register_pipeline_resources(
        &self,
        format: wgpu::TextureFormat,
        resources: SharedPipelineResources,
    ) {
        self.inner
            .pipelines
            .lock()
            .expect("shared pipeline lock")
            .entry(format)
            .or_insert_with(|| Arc::new(resources));
    }
    pub(crate) fn image_resource(
        &self,
        image: &ImageHandle,
    ) -> Result<SharedImageAcquisition, RendererError> {
        let mut resources = self.inner.resources.lock().expect("shared resource lock");
        self.acquire_image(image, &mut resources)
    }

    /// Optional uploads may use only the first half of the ordinary base
    /// budget. Never compete for a busy cache, refresh an existing entry,
    /// trigger adaptive growth, or evict a visible texture. Keep the check
    /// and admission under one lock, including across renderer windows.
    /// `None` means a visible user holds the lock: retry this same image
    /// on a subsequent frame rather than skipping it or blocking.
    pub(crate) fn prefetch_image(&self, image: &ImageHandle) -> Option<bool> {
        let decoded = image.decoded();
        let mut resources = self.inner.resources.try_lock().ok()?;
        let cache = &resources.image_textures;
        let base = cache.base_limits();
        if cache.retained_entries() >= base.max_entries / 2
            || cache
                .retained_bytes()
                .saturating_add(decoded.pixels().len() as u64)
                > base.max_bytes.min(cache.grant) / 2
            || cache.contains(&image.id())
            || cache.recent.iter().any(|(id, _)| *id == Some(image.id()))
            || resources
                .image_pages
                .iter()
                .any(|page| page.texture_for(image.id()).is_some())
        {
            return Some(false);
        }
        Some(
            self.acquire_image(image, &mut resources)
                .is_ok_and(|entry| entry.uploaded),
        )
    }

    fn acquire_image(
        &self,
        image: &ImageHandle,
        resources: &mut SharedGpuResources,
    ) -> Result<SharedImageAcquisition, RendererError> {
        let id = image.id();
        // Split field borrows up front: the liveness closure below observes
        // the texture map while admission mutates the policy.
        let SharedGpuResources {
            images,
            image_textures,
            registry,
            image_owners,
            ..
        } = resources;
        let hit = images.get(&id).cloned();
        if let Some(resource) = hit {
            // Cross-renderer reuse: one window's use refreshes the shared
            // recency order, keeping another window's textures alive. The
            // generation comes from the retained entry itself, so a hit
            // always names the current upload.
            let generation = image_textures.generation(id);
            if let Some(generation) = generation {
                image_textures.touch(id, generation);
            }
            return Ok(SharedImageAcquisition::new(resource, false, generation));
        }
        let decoded = image.decoded();
        let limit = self.inner.device.limits().max_texture_dimension_2d;
        if decoded.width() > limit || decoded.height() > limit {
            return Err(RendererError::ImageTooLarge {
                width: decoded.width(),
                height: decoded.height(),
                limit,
            });
        }
        let bytes = shared_image_texture_bytes(decoded.width(), decoded.height()).ok_or(
            RendererError::ImageTooLarge {
                width: decoded.width(),
                height: decoded.height(),
                limit,
            },
        )?;
        // Oversized-for-budget textures still upload (the caller needs them
        // now and the renderer's local frame-evicted cache retains them),
        // but bypass shared admission: the shared map keys always equal the
        // policy entries, and one giant texture must not evict the working
        // set. Such uploads get a fresh identity without a registry entry.
        let admitted = image_textures.fits(bytes);
        let texture = self.inner.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("incular shared image texture"),
            size: wgpu::Extent3d {
                width: decoded.width(),
                height: decoded.height(),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.inner.texture_upload_bytes.fetch_add(
            decoded.pixels().len() as u64,
            std::sync::atomic::Ordering::Relaxed,
        );
        self.inner.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            decoded.pixels().as_ref(),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(decoded.width() * 4),
                rows_per_image: Some(decoded.height()),
            },
            wgpu::Extent3d {
                width: decoded.width(),
                height: decoded.height(),
                depth_or_array_layers: 1,
            },
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let resource = Arc::new(SharedGpuImage {
            identity: if admitted {
                registry.image_identity(id)
            } else {
                registry.allocate()
            },
            _texture: texture,
            view,
            #[cfg(not(incular_d3d11))]
            shared_mips: Default::default(),
            width: decoded.width(),
            height: decoded.height(),
        });
        if admitted {
            // The map holds one reference; anything above one means a
            // renderer, an active frame, or submitted work still references
            // the texture. Evictions are reported as entry drops, never as
            // texture freeings.
            let generation = resource.identity.get();
            let evicted = image_textures.admit(id, bytes, generation, &|candidate| {
                images
                    .get(&candidate)
                    .is_some_and(|held| Arc::strong_count(held) > 1)
            });
            for eviction in &evicted {
                images.remove(&eviction.id);
                image_owners.remove(&eviction.id);
                registry.remove_image(eviction.id);
            }
            images.insert(id, Arc::clone(&resource));
            image_owners.insert(id, image.downgrade());
        } else {
            image_textures.note_unadmitted_upload();
        }
        let generation = admitted.then(|| resource.identity.get());
        Ok(SharedImageAcquisition::new(resource, true, generation))
    }
    #[cfg(not(incular_d3d11))]
    pub(crate) fn publish_image_mips(
        &self,
        id: ImageId,
        source: &Arc<SharedGpuImage>,
        conversion: Arc<crate::pipelines::GpuImageMips>,
    ) {
        let mut resources = self.inner.resources.lock().expect("shared resource lock");
        if source.shared_mips.get().is_some()
            || !resources
                .images
                .get(&id)
                .is_some_and(|current| Arc::ptr_eq(current, source))
            || !resources.image_textures.add_representation(
                id,
                source.identity.get(),
                conversion.bytes,
            )
        {
            return;
        }
        conversion.mark_shared();
        // The device lock serializes publishers, and readers cannot see
        // this slot until its bytes have been charged to this generation.
        assert!(source.shared_mips.set(conversion).is_ok());
    }

    /// Starts resolving the masks of `run`'s glyphs: one acquisition of the
    /// shared lock for the whole run, instead of one per glyph. The resolver
    /// holds the lock until it is dropped, so the caller must not call back
    /// into this context while it lives.
    pub(crate) fn resolve_glyph_run<'a>(
        &'a self,
        run: &'a GlyphRun,
        scale: f64,
    ) -> GlyphRunResolver<'a> {
        self.glyph_resolver(
            run,
            scale,
            self.inner.resources.lock().expect("shared resource lock"),
        )
    }

    fn glyph_resolver<'a>(
        &'a self,
        run: &'a GlyphRun,
        scale: f64,
        resources: std::sync::MutexGuard<'a, SharedGpuResources>,
    ) -> GlyphRunResolver<'a> {
        GlyphRunResolver {
            context: self,
            resources,
            run,
            // A run's glyphs share one font, size and scale.
            request: GlyphRasterRequest::new(run.font_size, scale),
            pinned_page: None,
            #[cfg(not(target_arch = "wasm32"))]
            masks: Default::default(),
        }
    }

    /// Speculation must not wait for another window to finish preparing
    /// its visible run. The caller preserves its cursor on contention.
    pub(crate) fn try_resolve_glyph_run<'a>(
        &'a self,
        run: &'a GlyphRun,
        scale: f64,
    ) -> Option<GlyphRunResolver<'a>> {
        Some(self.glyph_resolver(run, scale, self.inner.resources.try_lock().ok()?))
    }

    pub(crate) fn set_glyph_page_budget(
        &self,
        max_pages: usize,
        protected: &std::collections::HashSet<u16>,
    ) {
        let mut resources = self.inner.resources.lock().expect("shared resource lock");
        resources
            .glyph_uploads
            .flush(&self.inner.device, &self.inner.queue);
        resources.glyph_atlas.set_max_pages(max_pages, protected);
        resources.retire_glyph_resources();
    }

    pub(crate) fn release_glyph_frame_protection(&self) {
        let mut resources = self.inner.resources.lock().expect("shared resource lock");
        resources
            .glyph_uploads
            .flush(&self.inner.device, &self.inner.queue);
        resources.glyph_atlas.release_frame_protection();
        resources.retire_glyph_resources();
    }
    pub(crate) fn glyph_counters(&self) -> GpuCounters {
        self.inner
            .resources
            .lock()
            .expect("shared resource lock")
            .glyph_atlas
            .counters()
    }
    pub(crate) fn gradient_resource(
        &self,
        id: GradientId,
        format: wgpu::TextureFormat,
        upload: &GradientTextureUpload,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
    ) -> SharedGradientAcquisition {
        let mut resources = self.inner.resources.lock().expect("shared resource lock");
        let key = GradientResourceKey {
            gradient: id,
            format,
        };
        // Split field borrows up front: the liveness closure below observes
        // the texture map while admission mutates the policy.
        let SharedGpuResources {
            gradients,
            gradient_textures,
            gradient_generation,
            ..
        } = &mut *resources;
        let hit = gradients.get(&key).cloned();
        if let Some(resource) = hit {
            // The generation comes from the retained entry itself, so a hit
            // always names the current upload.
            let generation = gradient_textures.generation(key);
            if let Some(generation) = generation {
                gradient_textures.touch(key, generation);
            }
            return SharedGradientAcquisition::new(resource, false, generation);
        }
        let bytes = (upload.pixels.len() as u64) * 4;
        let admitted = gradient_textures.fits(bytes);
        self.inner
            .texture_upload_bytes
            .fetch_add(bytes, std::sync::atomic::Ordering::Relaxed);
        let resource = Arc::new(SharedGpuGradient {
            resource: create_gradient_resource(
                &self.inner.device,
                &self.inner.queue,
                layout,
                sampler,
                &upload.pixels,
                upload.size,
            ),
        });
        let generation = if admitted {
            *gradient_generation = gradient_generation
                .checked_add(1)
                .expect("shared gradient generation exhausted");
            Some(*gradient_generation)
        } else {
            None
        };
        if admitted {
            let evicted = gradient_textures.admit(
                key,
                bytes,
                generation.expect("admitted uploads name a generation"),
                &|candidate| {
                    gradients
                        .get(&candidate)
                        .is_some_and(|held| Arc::strong_count(held) > 1)
                },
            );
            for eviction in &evicted {
                gradients.remove(&eviction.id);
            }
            gradients.insert(key, Arc::clone(&resource));
        } else {
            gradient_textures.note_unadmitted_upload();
        }
        SharedGradientAcquisition::new(resource, true, generation)
    }
}

/// Drops shared glyph-page slots with no live atlas page, returning how
/// many went. The production retirement path for shared page textures:
/// the shared-context resolve path runs this after draining retired
/// placement identities. Generic over the slot payload so the same path
/// runs with stand-in resources where GPU creation is unavailable.
/// Submitted work stays valid through the wgpu lifetime contract; only
/// vacant pages prune, and pages go vacant solely through budget
/// tightening or eviction turnover — never while frame-pinned.
pub fn prune_vacant_glyph_page_slots<T>(
    slots: &mut [Option<T>],
    page_generation: &dyn Fn(u16) -> Option<u64>,
) -> usize {
    let mut dropped = 0;
    for (index, slot) in slots.iter_mut().enumerate() {
        let vacant = u16::try_from(index)
            .ok()
            .and_then(page_generation)
            .is_none();
        if vacant && slot.is_some() {
            *slot = None;
            dropped += 1;
        }
    }
    dropped
}

/// Applies atlas retirement to its associated identities and shared resources.
/// Backend owners call this after budget changes, protection release, and
/// resolves (including failed resolves). Live frame clones remain valid;
/// vacant slots drop only the shared owner's references.
pub fn retire_glyph_page_resources<T>(
    atlas: &mut GlyphAtlas,
    registry: &mut SharedGpuResourceRegistry,
    slots: &mut [Option<T>],
    last_revision: &mut u64,
) -> usize {
    // Every resolved glyph asks, and hardly any retired a placement.
    if atlas.has_retired_keys() {
        for key in atlas.take_retired_instance_keys() {
            registry.remove_glyph_instance(&key);
        }
    }
    if *last_revision == atlas.eviction_revision() {
        return 0;
    }
    *last_revision = atlas.eviction_revision();
    prune_vacant_glyph_page_slots(slots, &|page| atlas.page_generation(page))
}

/// Resolves the glyph masks of one run while holding the shared resource
/// lock (see [`SharedGpuContext::resolve_glyph_run`]).
pub(crate) struct GlyphRunResolver<'a> {
    context: &'a SharedGpuContext,
    resources: std::sync::MutexGuard<'a, SharedGpuResources>,
    run: &'a GlyphRun,
    request: GlyphRasterRequest,
    /// The page the run pinned last. A run's glyphs nearly always share one
    /// atlas page, so this skips the protection set for all but the first.
    pinned_page: Option<u16>,
    #[cfg(not(target_arch = "wasm32"))]
    masks: crate::glyphs::VisibleMasks,
}

impl GlyphRunResolver<'_> {
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn prepare_visible(
        &mut self,
        surface: crate::render_plan::GlyphSurface,
        start: usize,
    ) -> u64 {
        self.masks.prepare(
            &mut self.resources.glyph_atlas,
            self.run,
            self.request,
            surface,
            start,
        )
    }

    /// The placement and physical page UVs of `glyph` rasterized at `phase`,
    /// and whether this call rasterized its mask.
    ///
    /// A placement with pixels pins its page in `protected_pages` before the
    /// next glyph resolves: shared eviction must not reuse a page while an
    /// emitted batch still references its content, or the replacement would
    /// rebind under those batches at submit time.
    pub(crate) fn resolve(
        &mut self,
        glyph: u16,
        phase: [u8; 2],
        protected_pages: &mut std::collections::HashSet<u16>,
    ) -> Option<(AtlasEntry, [f32; 4], bool)> {
        let resources = &mut *self.resources;
        let hits_before = resources.glyph_atlas.cache_hits();
        let raster = resources.glyph_atlas.lookup_prepared(
            self.run,
            self.request,
            glyph,
            phase,
            protected_pages,
            #[cfg(not(target_arch = "wasm32"))]
            self.masks.take(glyph, phase),
            #[cfg(target_arch = "wasm32")]
            None,
        );
        // A live placement was registered when it was rasterized and stays
        // registered until its page retires, so a hit has nothing to add.
        let served_from_cache = resources.glyph_atlas.cache_hits() != hits_before;
        // Retire placement identities evicted while resolving above, then
        // (re-)register this key. Re-registration is idempotent, so the
        // stale-refresh path below neither leaks nor duplicates identities.
        resources.retire_glyph_resources();
        let mut raster = raster?;
        if !served_from_cache {
            resources
                .registry
                .glyph_instance_identity(GlyphInstanceKey::for_run(
                    self.request,
                    self.run,
                    glyph,
                    phase,
                ));
        }
        let fresh = raster.bitmap.is_some();
        if let Some(bitmap) = raster.bitmap.take() {
            let texture = self.context.glyph_texture_locked(
                resources,
                raster.entry.page,
                raster.entry.generation,
            );
            resources.glyph_uploads.push(
                &self.context.inner.device,
                &self.context.inner.queue,
                texture,
                raster.entry,
                bitmap,
            );
        }
        if raster.entry.width > 0
            && raster.entry.height > 0
            && self.pinned_page != Some(raster.entry.page)
        {
            self.pinned_page = Some(raster.entry.page);
            protected_pages.insert(raster.entry.page);
        }
        let uv = resources
            .glyph_atlas
            .page_side(raster.entry.page, raster.entry.generation)
            .map_or([0.; 4], |side| raster.entry.uv_rect_for_side(side));
        Some((raster.entry, uv, fresh))
    }

    /// Prepares the mask of `glyph` at `phase` for a later frame without
    /// drawing it (see [`crate::GlyphAtlas::prefetch_request`]), staging a
    /// fresh mask's upload. A fresh placement pins its page in `protected`,
    /// so a later prefetch in the same pass cannot retire it. The bitmap goes
    /// to the upload, not to the caller.
    pub(crate) fn prefetch(
        &mut self,
        glyph: u16,
        phase: [u8; 2],
        protected: &mut std::collections::HashSet<u16>,
    ) -> crate::GlyphPrefetch {
        let resources = &mut *self.resources;
        if !resources.can_prefetch_glyphs() {
            return crate::GlyphPrefetch::Refused;
        }
        let mut outcome =
            resources
                .glyph_atlas
                .prefetch_request(self.run, self.request, glyph, phase, protected);
        resources.retire_glyph_resources();
        let crate::GlyphPrefetch::Rasterized(raster) = &mut outcome else {
            return outcome;
        };
        resources
            .registry
            .glyph_instance_identity(GlyphInstanceKey::for_run(
                self.request,
                self.run,
                glyph,
                phase,
            ));
        if let Some(bitmap) = raster.bitmap.take() {
            let texture = self.context.glyph_texture_locked(
                resources,
                raster.entry.page,
                raster.entry.generation,
            );
            resources.glyph_uploads.push(
                &self.context.inner.device,
                &self.context.inner.queue,
                texture,
                raster.entry,
                bitmap,
            );
        }
        if raster.entry.width > 0 && raster.entry.height > 0 {
            protected.insert(raster.entry.page);
        }
        outcome
    }
}

impl SharedGpuResources {
    /// All renderer bindings have been dropped, but submissions can still
    /// own the old allocations. Never reset identity or generation sequences.
    pub(crate) fn trim_for_pressure(&mut self) {
        self.image_textures.trim_for_pressure();
        self.gradient_textures.trim_for_pressure();
        self.images = FastHashMap::default();
        self.image_owners = FastHashMap::default();
        self.image_pages = Vec::new();
        self.gradients = FastHashMap::default();
        self.registry.images = FastHashMap::default();
        self.registry.glyphs = GlyphInstanceMap::default();
        self.glyph_atlas.trim_for_pressure();
        self.glyph_pages = Vec::new();
        self.glyph_uploads = Default::default();
        self.color_glyphs = Default::default();
        self.glyph_prune_revision = self.glyph_atlas.eviction_revision();
    }

    /// Ends one renderer frame for the shared texture caches, so their
    /// adaptive limits can step back after a calm, and drops what that
    /// evicts. Renderers release their local bindings on their next sync or
    /// reclaim, like any other shared eviction.
    pub(crate) fn end_texture_frame(&mut self) {
        self.trim_texture_grants(true);
    }
    fn trim_texture_grants(&mut self, advance: bool) {
        let Self {
            images,
            image_textures,
            image_owners,
            registry,
            gradients,
            gradient_textures,
            ..
        } = self;
        let evicted = image_textures.enforce(advance, &|candidate| {
            images
                .get(&candidate)
                .is_some_and(|held| Arc::strong_count(held) > 1)
        });
        for eviction in &evicted {
            images.remove(&eviction.id);
            image_owners.remove(&eviction.id);
            registry.remove_image(eviction.id);
        }
        let evicted = gradient_textures.enforce(advance, &|candidate| {
            gradients
                .get(&candidate)
                .is_some_and(|held| Arc::strong_count(held) > 1)
        });
        for eviction in &evicted {
            gradients.remove(&eviction.id);
        }
    }

    /// Drops shared image textures whose every [`ImageHandle`] is gone,
    /// returning how many. Renderers release their local bindings on their
    /// next sync or reclaim, like any other shared eviction.
    pub(crate) fn release_dropped_images(&mut self) -> usize {
        self.image_pages.retain(crate::image_pages::ImagePage::live);
        let before = self.image_owners.len();
        let (images, registry, image_textures) = (
            &mut self.images,
            &mut self.registry,
            &mut self.image_textures,
        );
        self.image_owners.retain(|id, owner| {
            if !owner.is_dropped() {
                return true;
            }
            images.remove(id);
            registry.remove_image(*id);
            image_textures.remove(*id);
            false
        });
        before - self.image_owners.len()
    }

    fn retire_glyph_resources(&mut self) {
        retire_glyph_page_resources(
            &mut self.glyph_atlas,
            &mut self.registry,
            &mut self.glyph_pages,
            &mut self.glyph_prune_revision,
        );
    }
}

impl SharedGpuContext {
    pub(crate) fn shared_glyph_texture(&self, page: u16, generation: u64) -> wgpu::Texture {
        let mut resources = self.inner.resources.lock().expect("shared resource lock");
        self.glyph_texture_locked(&mut resources, page, generation)
    }

    pub(crate) fn flush_glyph_uploads(&self) {
        let mut resources = self.inner.resources.lock().expect("shared resource lock");
        resources
            .glyph_uploads
            .flush(&self.inner.device, &self.inner.queue);
    }

    fn glyph_texture_locked(
        &self,
        resources: &mut SharedGpuResources,
        page: u16,
        generation: u64,
    ) -> wgpu::Texture {
        while resources.glyph_pages.len() <= usize::from(page) {
            resources.glyph_pages.push(None);
        }
        let replace = !matches!(
            &resources.glyph_pages[usize::from(page)],
            Some(slot) if slot.generation == generation
        );
        if replace {
            let side = resources
                .glyph_atlas
                .page_side(page, generation)
                .expect("glyph texture requires a live mask placement");
            resources.glyph_pages[usize::from(page)] = Some(SharedGpuAtlasPage {
                texture: self.inner.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("incular shared glyph atlas page"),
                    size: wgpu::Extent3d {
                        width: u32::from(side),
                        height: u32::from(side),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::R8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                }),
                generation,
            });
        }
        resources.glyph_pages[usize::from(page)]
            .as_ref()
            .expect("glyph texture slot just ensured")
            .texture
            .clone()
    }
}

#[cfg(not(incular_d3d11))]
fn adapter_supports_window_transparency(
    surface: &wgpu::Surface<'_>,
    adapter: &wgpu::Adapter,
    transparency_mode: TransparencyMode,
) -> bool {
    SurfaceAlphaPlan::select(
        transparency_mode,
        &surface.get_capabilities(adapter).alpha_modes,
    )
    .is_ok()
}

#[cfg(not(incular_d3d11))]
fn select_fallback_adapter(
    mut candidates: impl Iterator<Item = wgpu::Adapter>,
    preference: wgpu::PowerPreference,
) -> Option<wgpu::Adapter> {
    match preference {
        wgpu::PowerPreference::None => candidates.next(),
        wgpu::PowerPreference::LowPower => {
            candidates.max_by_key(|adapter| low_power_rank(adapter.get_info().device_type))
        }
        wgpu::PowerPreference::HighPerformance => {
            candidates.max_by_key(|adapter| high_performance_rank(adapter.get_info().device_type))
        }
    }
}

#[cfg(not(incular_d3d11))]
const fn low_power_rank(device_type: wgpu::DeviceType) -> u8 {
    match device_type {
        wgpu::DeviceType::IntegratedGpu => 5,
        wgpu::DeviceType::DiscreteGpu => 4,
        wgpu::DeviceType::VirtualGpu => 3,
        wgpu::DeviceType::Other => 2,
        wgpu::DeviceType::Cpu => 1,
    }
}

#[cfg(not(incular_d3d11))]
const fn high_performance_rank(device_type: wgpu::DeviceType) -> u8 {
    match device_type {
        wgpu::DeviceType::DiscreteGpu => 5,
        wgpu::DeviceType::IntegratedGpu => 4,
        wgpu::DeviceType::VirtualGpu => 3,
        wgpu::DeviceType::Other => 2,
        wgpu::DeviceType::Cpu => 1,
    }
}
