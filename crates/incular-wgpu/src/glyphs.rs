use super::prelude::*;
use super::*;
use crate::cache_budget::AdaptiveBudget;
use incular_core::fast_hash::FastHashMap;

/// Frames whose glyphs count as in use: evicting a page one of them drew
/// grows the budget instead.
const THRASH_WINDOW_FRAMES: usize = 4;
use incular_assets::FontLocation;

pub(crate) struct PreparedMask {
    metrics: crate::glyph_rasterizer::RasterMetrics,
    bitmap: Vec<u8>,
}

impl PreparedMask {
    fn raster(
        font: &Font,
        key: &GlyphInstanceKey,
        request: GlyphRasterRequest,
        max_pixels: usize,
    ) -> Option<Self> {
        let (metrics, bitmap) = font.rasterize_indexed(
            key.base.glyph,
            request.ppem(),
            key.base.phase,
            key.location(),
            max_pixels,
        )?;
        Some(Self { metrics, bitmap })
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod visible;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use visible::VisibleMasks;

/// Raster key for a font face at its default axis location.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlyphCacheKey {
    pub font: FontId,
    pub glyph: u16,
    /// Whole physical pixels per em, with `fractional_size` in 1/64 pixel units.
    pub physical_size: u16,
    pub fractional_size: u8,
    /// Fractional device origin in quarter pixels (each component is 0..=3).
    pub phase: [u8; 2],
}

/// Every drawn glyph hashes its key, so everything but the font goes to the
/// hasher as one word instead of field by field.
impl std::hash::Hash for GlyphCacheKey {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.font.hash(state);
        let [glyph_low, glyph_high] = self.glyph.to_le_bytes();
        let [size_low, size_high] = self.physical_size.to_le_bytes();
        let [phase_x, phase_y] = self.phase;
        state.write_u64(u64::from_le_bytes([
            glyph_low,
            glyph_high,
            size_low,
            size_high,
            self.fractional_size,
            phase_x,
            phase_y,
            0,
        ]));
    }
}

/// Exact raster identity for a glyph at a shaped font location. The base key
/// remains available for callers that only work with default-face instances.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GlyphInstanceKey {
    base: GlyphCacheKey,
    location: FontLocation,
}

impl GlyphInstanceKey {
    #[must_use]
    pub fn for_run(
        request: GlyphRasterRequest,
        run: &GlyphRun,
        glyph: u16,
        phase: [u8; 2],
    ) -> Self {
        Self {
            base: request.cache_key(run.font.id(), glyph, phase),
            location: run.font.location().clone(),
        }
    }

    #[must_use]
    pub const fn location(&self) -> &FontLocation {
        &self.location
    }
}

impl From<GlyphCacheKey> for GlyphInstanceKey {
    fn from(base: GlyphCacheKey) -> Self {
        Self {
            base,
            location: FontLocation::default(),
        }
    }
}

// Keep the key and hashing of ordinary text unchanged. Only non-default
// instances carry a variable-length coordinate key in the atlas/registry.
#[derive(Debug)]
pub(crate) struct GlyphInstanceMap<V> {
    default_instances: FastHashMap<GlyphCacheKey, V>,
    varied_instances: FastHashMap<GlyphInstanceKey, V>,
}

impl<V> Default for GlyphInstanceMap<V> {
    fn default() -> Self {
        Self {
            default_instances: FastHashMap::default(),
            varied_instances: FastHashMap::default(),
        }
    }
}

impl<V> GlyphInstanceMap<V> {
    pub(crate) fn get(&self, key: &GlyphInstanceKey) -> Option<&V> {
        if key.location.is_default() {
            self.default_instances.get(&key.base)
        } else {
            self.varied_instances.get(key)
        }
    }

    pub(crate) fn insert(&mut self, key: GlyphInstanceKey, value: V) {
        if key.location.is_default() {
            self.default_instances.insert(key.base, value);
        } else {
            self.varied_instances.insert(key, value);
        }
    }

    pub(crate) fn remove(&mut self, key: &GlyphInstanceKey) -> Option<V> {
        if key.location.is_default() {
            self.default_instances.remove(&key.base)
        } else {
            self.varied_instances.remove(key)
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.default_instances.len() + self.varied_instances.len()
    }

    fn retire_where(&mut self, dropping: impl Fn(&V) -> bool, retired: &mut Vec<GlyphInstanceKey>) {
        self.default_instances.retain(|&key, value| {
            let remove = dropping(value);
            if remove {
                retired.push(key.into());
            }
            !remove
        });
        self.varied_instances.retain(|key, value| {
            let remove = dropping(value);
            if remove {
                retired.push(key.clone());
            }
            !remove
        });
    }

    /// Both maps are walked once in their existing iteration order. Write
    /// retired keys directly into the existing drain and track only their
    /// victim ranks for a subsequent stable, page-major permutation.
    fn retire_ranked(
        &mut self,
        victim_rank: impl Fn(&V) -> Option<usize>,
        retired: &mut Vec<GlyphInstanceKey>,
        ranks: &mut Vec<usize>,
    ) {
        self.default_instances.retain(|&key, value| {
            if let Some(rank) = victim_rank(value) {
                retired.push(key.into());
                ranks.push(rank);
                false
            } else {
                true
            }
        });
        self.varied_instances.retain(|key, value| {
            if let Some(rank) = victim_rank(value) {
                retired.push(key.clone());
                ranks.push(rank);
                false
            } else {
                true
            }
        });
    }
}

/// Physical-pixel class used to select and explain raster behavior.  These
/// bounds are intentionally expressed in ppem, never logical widget pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GlyphSizeClass {
    Micro,
    Small,
    Normal,
    Large,
    Huge,
}

pub(crate) const fn size_class(ppem: u16) -> GlyphSizeClass {
    match ppem {
        0..=7 => GlyphSizeClass::Micro,
        8..=15 => GlyphSizeClass::Small,
        16..=95 => GlyphSizeClass::Normal,
        96..=255 => GlyphSizeClass::Large,
        _ => GlyphSizeClass::Huge,
    }
}

/// Which retained atlas pool owns a mask.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GlyphAtlasClass {
    #[default]
    Normal,
    Oversize,
}

/// The renderer's DPI-specific request for a grayscale glyph mask.
///
/// Layout and shaping stay in logical pixels; only this request enters the
/// physical-pixel raster cache.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlyphRasterRequest {
    pub logical_font_size: f32,
    pub scale_factor: f32,
    pub physical_size: u16,
    pub fractional_size: u8,
    pub supported: bool,
}
impl GlyphRasterRequest {
    #[must_use]
    pub fn new(logical_font_size: f32, scale_factor: f64) -> Self {
        let scale_factor = normalized_scale(scale_factor);
        let physical_size = logical_font_size * scale_factor;
        let fixed_size = (physical_size * 64.).round().clamp(64., 4_194_239.) as u32;
        Self {
            logical_font_size,
            scale_factor,
            physical_size: (fixed_size / 64) as u16,
            fractional_size: (fixed_size % 64) as u8,
            supported: physical_size.is_finite()
                && (1. ..=MAX_GLYPH_RASTER_PPEM).contains(&physical_size),
        }
    }

    #[must_use]
    pub fn ppem(self) -> f32 {
        f32::from(self.physical_size) + f32::from(self.fractional_size) / 64.
    }

    #[must_use]
    pub fn cache_key(self, font: FontId, glyph: u16, phase: [u8; 2]) -> GlyphCacheKey {
        GlyphCacheKey {
            font,
            glyph,
            physical_size: self.physical_size,
            fractional_size: self.fractional_size,
            phase: phase.map(|value| value.min(3)),
        }
    }
}
/// Deterministic information for diagnosing a cached glyph without logging on
/// the hot path. Atlas rectangles are physical texels; font size is logical.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlyphRasterDebug {
    pub font: FontId,
    pub glyph: u16,
    pub logical_font_size: f32,
    pub scale_factor: f32,
    pub requested_physical_size: u16,
    pub requested_fractional_size: u8,
    pub atlas_class: GlyphAtlasClass,
    pub bitmap_size: [u16; 2],
    pub bitmap_bytes: usize,
    pub bearing: [i16; 2],
    pub atlas_page: u16,
    pub allocation_rect: [u16; 4],
    pub content_rect: [u16; 4],
    pub uv_rect: [f32; 4],
}
/// Glyph coverage is sampled with bilinear filtering. Padding is intentionally
/// exposed for diagnostics and atlas invariant tests.
pub const GLYPH_ATLAS_PADDING: u16 = ATLAS_PADDING;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtlasEntry {
    pub page: u16,
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
    pub atlas_class: GlyphAtlasClass,
    /// Physical-pixel raster bounds relative to the shaped baseline origin.
    pub bearing_x: i16,
    pub bearing_y: i16,
    /// Page content generation this placement was allocated into. Page
    /// slots are reused across evictions with a bumped generation, so a
    /// placement is only valid alongside a matching slot generation —
    /// resolution paths validate this before drawing, and a mismatch
    /// re-rasterizes instead of sampling replacement glyphs.
    pub generation: u64,
}
impl AtlasEntry {
    #[must_use]
    pub fn uv_rect(self) -> [f32; 4] {
        self.uv_rect_for_side(ATLAS_PAGE_SIZE)
    }

    pub(crate) fn uv_rect_for_side(self, side: u16) -> [f32; 4] {
        // Every page side is a power of two, so the reciprocal and all
        // four scales are exact for these integer texel boundaries.
        let texel = f32::from(side).recip();
        [
            f32::from(self.x) * texel,
            f32::from(self.y) * texel,
            f32::from(self.x + self.width) * texel,
            f32::from(self.y + self.height) * texel,
        ]
    }
    #[must_use]
    pub fn allocation_rect(self) -> [u16; 4] {
        // Zero-area entries (spaces) own no texels and sit at x = y = 0, where
        // subtracting the padding would underflow.
        if self.width == 0 || self.height == 0 {
            return [0; 4];
        }
        [
            self.x - ATLAS_PADDING,
            self.y - ATLAS_PADDING,
            self.width + ATLAS_PADDING * 2,
            self.height + ATLAS_PADDING * 2,
        ]
    }
}
/// What [`GlyphAtlas::prefetch_request`] did with one glyph.
#[derive(Debug)]
pub enum GlyphPrefetch {
    /// The mask was already resident.
    Cached,
    /// The mask was rasterized into free space; its bitmap still has to be
    /// uploaded like any fresh placement.
    Rasterized(RasterizedGlyph),
    /// The atlas had no free space; nothing was rasterized.
    Refused,
    /// The glyph has no mask: unsupported, unparsable or too large.
    Unavailable,
}

#[derive(Clone, Debug)]
pub struct RasterizedGlyph {
    pub entry: AtlasEntry,
    pub bitmap: Option<Vec<u8>>,
}
/// Compact diagnostic for checking that a coverage mask has not accidentally
/// become binary during rasterization.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CoverageHistogram {
    pub transparent: usize,
    pub opaque: usize,
    pub intermediate: usize,
}

#[must_use]
pub fn coverage_histogram(bytes: &[u8]) -> CoverageHistogram {
    let mut histogram = CoverageHistogram::default();
    for &value in bytes {
        match value {
            0 => histogram.transparent += 1,
            u8::MAX => histogram.opaque += 1,
            _ => histogram.intermediate += 1,
        }
    }
    histogram
}

#[derive(Default)]
struct AtlasPage {
    /// Actual square texture side. A shared atlas can start with a
    /// dimensionless sentinel while there is no mask to upload.
    side: u16,
    next_x: u16,
    next_y: u16,
    row_height: u16,
    class: GlyphAtlasClass,
    content_area: u32,
    allocated_area: u32,
    /// Whether this slot currently holds live content. Budget tightening
    /// retires slots in place — index-stable but vacant — instead of
    /// compacting indices beneath retained references.
    resident: bool,
    /// Content epoch of this slot. Bumped whenever the slot's content is
    /// retired (eviction reuse or budget tightening); placements name the
    /// epoch they were allocated into.
    generation: u64,
    /// Atlas tick of the most recent resolve that hit or placed into this
    /// page. Drives least-recently-used victim selection; shared across
    /// renderer clients like the texture-cache ticks.
    last_use: u64,
}
impl AtlasPage {
    fn normal() -> Self {
        Self {
            side: ATLAS_PAGE_SIZE,
            class: GlyphAtlasClass::Normal,
            resident: true,
            ..Self::default()
        }
    }
    fn oversize() -> Self {
        Self {
            side: ATLAS_PAGE_SIZE,
            class: GlyphAtlasClass::Oversize,
            resident: true,
            ..Self::default()
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GlyphAtlasMemory {
    pub normal_pages: u16,
    pub normal_bytes: usize,
    pub normal_content_area: u64,
    pub normal_allocated_area: u64,
    pub oversize_pages: u16,
    pub oversize_bytes: usize,
    pub oversize_content_area: u64,
    pub oversize_allocated_area: u64,
}
/// One retained parsed rasterizer object with its recency stamp. The
/// parsed `Font` is a CPU-only rasterizer built from application-owned
/// source bytes; it retains a font-table parser and shared bytes, not all outlines. Dropping the entry
/// releases cache ownership only — placements, pages, handles, and
/// submitted work are unaffected, and the next miss re-parses.
struct ParsedFont {
    font: Font,
    last_use: u64,
}

/// CPU metadata for retained atlas pages. `WgpuRenderer` maps each live page
/// index lazily to one persistent `R8Unorm` texture. Placements name their
/// page-content generation and are validated on resolve: evicted pages are
/// reused under a bumped generation, and stale placements re-rasterize
/// instead of sampling whatever replaced them.
pub struct GlyphAtlas {
    pages: Vec<AtlasPage>,
    /// The shared renderer chooses one smaller first page for light
    /// workloads; directly constructed atlases keep their fixed UV API.
    compact_first_page: bool,
    entries: GlyphInstanceMap<AtlasEntry>,
    /// Parsed rasterizer objects by stable font identity
    /// (the parser's face index preserves TTC/OTC faces, and the
    /// `FontId` itself hashes the face index, so faces never alias).
    /// Bounded by [`Self::max_fonts`] least-recently-used entries: every
    /// resolve — hit or miss, across all renderer clients sharing this
    /// atlas — refreshes the requested font's recency, but a hit never
    /// parses merely to serve an already-cached glyph. The bound counts
    /// entries, not bytes (see `DEFAULT_MAX_PARSED_FONTS`).
    fonts: incular_core::fast_hash::FastHashMap<FontId, ParsedFont>,
    /// The font whose recency stamp is the newest. Glyphs of one run share a
    /// font, so a hit for this font again leaves the recency order as it is
    /// and skips the font map altogether.
    newest_font: Option<FontId>,
    /// Device-owned retention limit for parsed rasterizer fonts. A zero
    /// limit parses transiently for the current request without retaining,
    /// so supported text still renders while every miss re-parses.
    max_fonts: usize,
    /// How new fonts fit their outlines to the pixel grid.
    hinting: GlyphHinting,
    counters: GpuCounters,
    /// Device-owned page budget over *live* pages. Its base is the
    /// configured limit ([`Self::set_max_pages`]); it grows while frames
    /// evict pages they just used and decays back after a calm. Lowering
    /// the budget retires excess unprotected pages eagerly; protected
    /// excess stays pending (`over_budget`) and enforces at explicit
    /// frame-protection release (and defensively on resolve), without
    /// waiting for another allocation. Every retirement funnels through the
    /// drained placement/identity path instead of stranding identities.
    budget: AdaptiveBudget,
    /// Live residency exceeds the budget: tightening left protected excess.
    over_budget: bool,
    /// Resolving for [`Self::prefetch_request`]: placements take free space
    /// only, never growing the budget or evicting a page.
    prefetching: bool,
    /// Frames released through [`Self::release_frame_protection`].
    frame: u64,
    /// The atlas tick at each of the last [`THRASH_WINDOW_FRAMES`] frame
    /// releases, by `frame % THRASH_WINDOW_FRAMES`. A page used after the
    /// oldest one was used by one of those frames.
    frame_ticks: [u64; THRASH_WINDOW_FRAMES],
    tick: u64,
    eviction_revision: u64,
    /// Placement keys retired by eviction since the last drain. Drained by
    /// the shared-context resolve path, which drops their registry
    /// identities; kept as an explicit buffer (rather than returned from
    /// allocation) so the allocation signature stays total.
    retired_keys: Vec<GlyphInstanceKey>,
    #[cfg(test)]
    trim_probe: TrimProbe,
}
impl Default for GlyphAtlas {
    fn default() -> Self {
        Self::new()
    }
}
impl GlyphAtlas {
    #[must_use]
    pub fn new() -> Self {
        Self::with_max_pages(DEFAULT_MAX_GLYPH_ATLAS_PAGES)
    }

    /// Builds an atlas with an explicit page budget, for tests and hosts
    /// that tune residency. See [`Self::set_max_pages`] for the eager
    /// enforcement contract.
    #[must_use]
    pub fn with_max_pages(max_pages: usize) -> Self {
        Self {
            pages: if max_pages == 0 {
                Vec::new()
            } else {
                vec![AtlasPage::normal()]
            },
            compact_first_page: false,
            entries: Default::default(),
            fonts: Default::default(),
            newest_font: None,
            counters: GpuCounters {
                glyph_atlas_pages: u64::from(max_pages != 0),
                ..GpuCounters::default()
            },
            budget: AdaptiveBudget::new(max_pages as u64),
            over_budget: false,
            prefetching: false,
            frame: 0,
            frame_ticks: [0; THRASH_WINDOW_FRAMES],
            max_fonts: DEFAULT_MAX_PARSED_FONTS,
            hinting: GlyphHinting::native(),
            tick: 0,
            eviction_revision: 0,
            retired_keys: Vec::new(),
            #[cfg(test)]
            trim_probe: TrimProbe::default(),
        }
    }

    /// Fits glyphs as `hinting` says instead of as Flutter's text is on this
    /// platform. Call it on a new atlas: glyphs already in it stay as they are.
    #[must_use]
    pub fn with_hinting(mut self, hinting: GlyphHinting) -> Self {
        self.hinting = hinting;
        self.fonts.clear();
        self.newest_font = None;
        self
    }

    /// A renderer owns its own UV conversion and physical page textures.
    pub(crate) fn for_shared_renderer() -> Self {
        let mut atlas = Self::new();
        atlas.compact_first_page = true;
        atlas.pages[0].side = 0;
        atlas
    }

    pub(crate) fn page_side(&self, page: u16, generation: u64) -> Option<u16> {
        self.pages.get(usize::from(page)).and_then(|slot| {
            (slot.resident && slot.generation == generation && slot.side != 0).then_some(slot.side)
        })
    }

    /// Replaces the parsed-font retention limit and immediately evicts
    /// least-recently-used excess. Eviction drops parsed objects only;
    /// placements, pages, source handles, and submitted work are untouched.
    /// A zero limit retains nothing and parses transiently per request.
    pub fn set_max_fonts(&mut self, max_fonts: usize) {
        self.max_fonts = max_fonts;
        self.evict_fonts();
    }

    /// Retained parsed-font count against the [`Self::set_max_fonts`]
    /// entry limit. Test and diagnostics surface for retention assertions.
    #[must_use]
    pub fn font_count(&self) -> usize {
        self.fonts.len()
    }

    #[must_use]
    pub const fn max_fonts(&self) -> usize {
        self.max_fonts
    }

    /// Evicts least-recently-used parsed fonts beyond the entry limit.
    /// Recency stamps come from a saturating tick: every insert and touch
    /// bumps it first, so stamps are distinct in practice and the minimum
    /// selects deterministically regardless of map iteration order. The
    /// tick saturates rather than wraps, so distinctness is not guaranteed
    /// indefinitely — tick/counter exhaustion handling belongs to the
    /// existing identity/counter work, not to this eviction path, which
    /// stays correct under ties (any least-recently-used victim satisfies
    /// the entry limit). Eviction metadata is the per-entry stamp plus the
    /// `font_parser_evictions` counter — no unbounded log.
    fn evict_fonts(&mut self) {
        while self.fonts.len() > self.max_fonts {
            let victim = self
                .fonts
                .iter()
                .min_by(|a, b| a.1.last_use.cmp(&b.1.last_use))
                .map(|(id, _)| *id);
            let Some(victim) = victim else {
                break;
            };
            self.fonts.remove(&victim);
            self.counters.font_parser_evictions += 1;
        }
    }

    /// Parses the run's font from application-owned source bytes without
    /// retaining anything. Collection faces resolve through the run's face
    /// index, matching the `FontId` identity, and parse failures (including
    /// out-of-range faces) yield `None` with existing error behavior.
    fn parse_font(run: &GlyphRun, hinting: GlyphHinting) -> Option<Font> {
        Font::new(run.font.bytes().clone(), run.font.face_index(), hinting)
    }

    /// Whole-device purge: the owner clears all registry keys together.
    /// Retire resident slots in place, keeping their monotonically increasing
    /// generations. No per-page scans of the full placement map are needed.
    pub(crate) fn trim_for_pressure(&mut self) {
        self.entries = GlyphInstanceMap::default();
        self.retired_keys = Vec::new();
        self.counters.font_parser_evictions += self.fonts.len() as u64;
        self.fonts = Default::default();
        self.newest_font = None;
        self.budget.reset();
        self.over_budget = false;
        for index in 0..self.pages.len() {
            if self.pages[index].resident {
                self.retire_page(index);
            }
        }
    }

    /// Replaces the page budget, as the base it grows from and decays back
    /// to, and immediately retires resident unprotected pages down to it,
    /// least-recently-used first. Protected
    /// pages may temporarily exceed the limit; the excess stays pending
    /// and enforces when [`Self::release_frame_protection`] is called after
    /// submission, even if no further text is resolved. Retired
    /// slots go vacant in place — indices never compact — with a bumped
    /// generation, dropped placements (reported through
    /// [`Self::take_retired_instance_keys`]), and an advanced
    /// [`Self::eviction_revision`] so host maintenance reclaims idle
    /// renderer bindings. A zero budget retires everything unprotected
    /// and admits no new placements.
    pub fn set_max_pages(&mut self, max_pages: usize, protected: &std::collections::HashSet<u16>) {
        self.budget.rebase(max_pages as u64);
        self.enforce_budget(protected);
    }

    /// Ends the caller's frame protection and retires pending excess pages.
    /// Call after submission, even when no further text will be resolved.
    /// Shared owners must drain retired identities and release vacant GPU
    /// slots before publishing the resulting eviction revision.
    ///
    /// Also ends the frame for the adaptive budget: after a long run of
    /// frames that evicted no page they had just used, and while recent
    /// frames drew fewer pages than it allows, the budget steps back toward
    /// its configured base and the least-recently-used excess retires.
    pub fn release_frame_protection(&mut self) {
        self.frame_ticks[(self.frame % THRASH_WINDOW_FRAMES as u64) as usize] = self.tick;
        self.frame += 1;
        if self.recently_drawn_pages() < self.max_pages() && self.budget.decay(self.frame) {
            self.over_budget = true;
        }
        if self.over_budget {
            self.enforce_budget(&std::collections::HashSet::new());
        }
    }

    /// The current page budget: the configured base, grown while frames
    /// thrash.
    #[must_use]
    pub const fn max_pages(&self) -> usize {
        self.budget.value() as usize
    }

    /// Live content generation of `page`, if the slot is resident.
    /// Renderer page tables and host reclamation compare against this;
    /// `None` means the slot was never allocated or was retired vacant by
    /// budget tightening, so no old identity can resolve to new contents.
    #[must_use]
    pub fn page_generation(&self, page: u16) -> Option<u64> {
        self.pages
            .get(usize::from(page))
            .filter(|slot| slot.resident)
            .map(|slot| slot.generation)
    }

    /// Marks `pages` used, as a resolve that hit each would, when every
    /// one still holds the content generation it names. Returns false,
    /// touching nothing, when any was retired or reused since: placements
    /// resolved into it no longer name the glyphs they did.
    pub(crate) fn touch_pages(&mut self, pages: &[(u16, u64)]) -> bool {
        if pages
            .iter()
            .any(|&(page, generation)| self.page_generation(page) != Some(generation))
        {
            return false;
        }
        self.tick = self.tick.saturating_add(1);
        for &(page, _) in pages {
            if let Some(slot) = self.pages.get_mut(usize::from(page)) {
                slot.last_use = self.tick;
            }
        }
        true
    }

    /// Eviction revision: advances once per retired page. Hosts compare
    /// this across maintenance passes alongside the texture revisions.
    #[must_use]
    pub const fn eviction_revision(&self) -> u64 {
        self.eviction_revision
    }

    /// Drains placement keys retired by eviction or budget tightening
    /// since the last drain, for registry-identity cleanup by the owning
    /// resolve path. Exposed so hosts and ownership tests drive the same
    /// production drain the shared context uses.
    #[must_use]
    /// Cumulative resolves served from a live placement.
    pub(crate) const fn cache_hits(&self) -> u64 {
        self.counters.glyph_cache_hits
    }
    /// Drains retired default-instance placements. Call
    /// [Self::take_retired_instance_keys] instead when tracking all instances.
    pub fn take_retired_keys(&mut self) -> Vec<GlyphCacheKey> {
        self.take_retired_instance_keys()
            .into_iter()
            .filter_map(|key| key.location.is_default().then_some(key.base))
            .collect()
    }

    pub(crate) const fn has_retired_keys(&self) -> bool {
        !self.retired_keys.is_empty()
    }

    pub fn take_retired_instance_keys(&mut self) -> Vec<GlyphInstanceKey> {
        std::mem::take(&mut self.retired_keys)
    }
    #[must_use]
    pub const fn counters(&self) -> GpuCounters {
        GpuCounters {
            glyph_page_budget: self.budget.value(),
            ..self.counters
        }
    }
    /// Allocated page slots, resident or vacant. Slot capacity, not live
    /// residency: indices stay stable across tightening, so this only
    /// grows. Compare [`Self::live_page_count`] for budget accounting.
    #[must_use]
    pub const fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// Live (resident) pages against the [`Self::with_max_pages`] budget.
    /// Tightening retires slots to vacant without compacting, so this —
    /// not [`Self::page_count`] and not the cumulative
    /// `glyph_atlas_pages` counter — is the residency measure.
    #[must_use]
    pub fn live_page_count(&self) -> usize {
        self.pages.iter().filter(|page| page.resident).count()
    }
    #[must_use]
    pub fn entry(&self, key: GlyphCacheKey) -> Option<AtlasEntry> {
        self.instance_entry(&key.into())
    }

    #[must_use]
    pub fn instance_entry(&self, key: &GlyphInstanceKey) -> Option<AtlasEntry> {
        self.entries.get(key).copied()
    }
    /// Texture residency: vacant slots and the empty shared-atlas sentinel
    /// back no texture. Slot capacity is [`Self::page_count`].
    #[must_use]
    pub fn memory(&self) -> GlyphAtlasMemory {
        let mut memory = GlyphAtlasMemory::default();
        for page in self
            .pages
            .iter()
            .filter(|page| page.resident && page.side != 0)
        {
            let page_bytes = usize::from(page.side).pow(2);
            match page.class {
                GlyphAtlasClass::Normal => {
                    memory.normal_pages += 1;
                    memory.normal_bytes += page_bytes;
                    memory.normal_content_area += u64::from(page.content_area);
                    memory.normal_allocated_area += u64::from(page.allocated_area);
                }
                GlyphAtlasClass::Oversize => {
                    memory.oversize_pages += 1;
                    memory.oversize_bytes += page_bytes;
                    memory.oversize_content_area += u64::from(page.content_area);
                    memory.oversize_allocated_area += u64::from(page.allocated_area);
                }
            }
        }
        memory
    }
    pub fn lookup_or_rasterize(
        &mut self,
        run: &GlyphRun,
        glyph: u16,
        scale: f64,
        protected: &std::collections::HashSet<u16>,
    ) -> Option<RasterizedGlyph> {
        self.lookup_or_rasterize_at(run, glyph, scale, [0, 0], protected)
    }

    /// Resolves a mask rasterized at a quarter-pixel device origin. The caller
    /// places its quad on the integer device grid; the mask contains the phase.
    pub fn lookup_or_rasterize_at(
        &mut self,
        run: &GlyphRun,
        glyph: u16,
        scale: f64,
        phase: [u8; 2],
        protected: &std::collections::HashSet<u16>,
    ) -> Option<RasterizedGlyph> {
        self.lookup_or_rasterize_request(
            run,
            GlyphRasterRequest::new(run.font_size, scale),
            glyph,
            phase,
            protected,
        )
    }

    /// [`Self::lookup_or_rasterize_request`] for a glyph that is not on
    /// screen yet but likely will be soon. A miss is rasterized only into
    /// free atlas space: prefetching never grows the page budget and never
    /// evicts a page, so it cannot push out a glyph a frame draws. When the
    /// atlas has no room it refuses before rasterizing.
    ///
    /// Prefetch work is counted only in `glyphs_prefetched` and
    /// `glyph_prefetch_refusals`, so the frame counters keep describing
    /// frames. `protected` still guards pages a pending budget tightening
    /// would otherwise retire.
    pub fn prefetch_request(
        &mut self,
        run: &GlyphRun,
        request: GlyphRasterRequest,
        glyph: u16,
        phase: [u8; 2],
        protected: &std::collections::HashSet<u16>,
    ) -> GlyphPrefetch {
        if self.over_budget {
            self.enforce_budget(protected);
        }
        // Most prefetched glyphs are resident already. They change no
        // counter, so they skip saving and restoring all of them below.
        if self.max_pages() != 0
            && request.supported
            && self
                .serve_resident(&GlyphInstanceKey::for_run(request, run, glyph, phase))
                .is_some()
        {
            return GlyphPrefetch::Cached;
        }
        let frame_counters = self.counters;
        self.prefetching = true;
        let raster = self.lookup_or_rasterize_request(run, request, glyph, phase, protected);
        self.prefetching = false;
        let refused =
            self.counters.glyph_prefetch_refusals != frame_counters.glyph_prefetch_refusals;
        let rasterized = self.counters.glyphs_rasterized != frame_counters.glyphs_rasterized;
        let outcome = match raster {
            _ if refused => GlyphPrefetch::Refused,
            None => GlyphPrefetch::Unavailable,
            Some(raster) if rasterized => GlyphPrefetch::Rasterized(raster),
            Some(_) => GlyphPrefetch::Cached,
        };
        self.counters = GpuCounters {
            // Pages a prefetch opened exist; the counter is cumulative.
            glyph_atlas_pages: self.counters.glyph_atlas_pages,
            glyphs_prefetched: frame_counters.glyphs_prefetched
                + u64::from(matches!(outcome, GlyphPrefetch::Rasterized(_))),
            glyph_prefetch_refusals: frame_counters.glyph_prefetch_refusals + u64::from(refused),
            ..frame_counters
        };
        outcome
    }

    /// Whether a prefetched glyph could be placed without evicting: a live
    /// page slot is free under the budget, or any normal page can fit the
    /// smallest non-empty padded mask. The allocator still verifies the
    /// real dimensions after rasterization.
    fn prefetch_room(&self) -> bool {
        const MIN: u16 = 1 + 2 * ATLAS_PADDING;
        self.live_page_count() < self.max_pages()
            || self.pages.iter().rev().any(|page| {
                page.resident
                    && page.class == GlyphAtlasClass::Normal
                    && (page.side == 0
                        || (page.next_x + MIN <= page.side && page.next_y + MIN <= page.side)
                        || page
                            .next_y
                            .saturating_add(page.row_height)
                            .saturating_add(MIN)
                            <= page.side)
            })
    }

    /// [`Self::lookup_or_rasterize_at`] with the raster request already
    /// computed. A run's glyphs share one font size and scale, so a caller
    /// resolving a whole run builds `request` once
    /// (`GlyphRasterRequest::new(run.font_size, scale)`) instead of per glyph.
    pub fn lookup_or_rasterize_request(
        &mut self,
        run: &GlyphRun,
        request: GlyphRasterRequest,
        glyph: u16,
        phase: [u8; 2],
        protected: &std::collections::HashSet<u16>,
    ) -> Option<RasterizedGlyph> {
        self.lookup_prepared(run, request, glyph, phase, protected, None)
    }

    /// The live placement of `key`, marking its page and font used.
    ///
    /// The slot may have been evicted and reused for different content since
    /// the placement resolved, so its generation is checked: a mismatch must
    /// rasterize again instead of sampling replacement glyphs through stale
    /// coordinates.
    fn serve_resident(&mut self, key: &GlyphInstanceKey) -> Option<AtlasEntry> {
        let entry = *self.entries.get(key)?;
        let page = self
            .pages
            .get_mut(usize::from(entry.page))
            .filter(|page| page.resident && page.generation == entry.generation)?;
        self.tick = self.tick.saturating_add(1);
        page.last_use = self.tick;
        // Retention recency without parsing: an already-cached glyph never
        // parses its font merely to be served. If the font is still retained
        // its recency refreshes; if it was evicted earlier, nothing happens
        // and the hit still serves.
        if self.newest_font != Some(key.base.font) {
            if let Some(parsed) = self.fonts.get_mut(&key.base.font) {
                parsed.last_use = self.tick;
            }
            self.newest_font = Some(key.base.font);
        }
        Some(entry)
    }

    pub(crate) fn lookup_prepared(
        &mut self,
        run: &GlyphRun,
        request: GlyphRasterRequest,
        glyph: u16,
        phase: [u8; 2],
        protected: &std::collections::HashSet<u16>,
        prepared: Option<PreparedMask>,
    ) -> Option<RasterizedGlyph> {
        // Pending tightening enforces against this resolve's protection
        // set first — even on a cache hit — so released protection sheds
        // excess residency without waiting for an unrelated allocation.
        // Skipped while slot capacity fits the budget, which implies live
        // residency fits too.
        if self.over_budget {
            self.enforce_budget(protected);
        }
        if self.max_pages() == 0 {
            self.counters.glyph_pressure_skips += 1;
            return None;
        }
        if !request.supported {
            self.counters.glyphs_skipped += 1;
            return None;
        }
        let key = GlyphInstanceKey::for_run(request, run, glyph, phase);
        if let Some(entry) = self.serve_resident(&key) {
            self.counters.glyph_cache_hits += 1;
            if entry.atlas_class == GlyphAtlasClass::Oversize {
                self.counters.oversize_cache_hits += 1;
            }
            return Some(RasterizedGlyph {
                entry,
                bitmap: None,
            });
        }
        // What is left under this key names a slot reused since.
        if self.entries.remove(&key).is_some() {
            self.counters.glyph_stale_refreshes += 1;
        }
        if self.prefetching && !self.prefetch_room() {
            self.counters.glyph_prefetch_refusals += 1;
            return None;
        }
        self.counters.glyph_cache_misses += 1;
        // A zero retention limit parses transiently for this request
        // without retaining, so supported text renders while every miss
        // re-parses. Failed parses keep existing behavior: `None` with no
        // retention counters beyond the miss above.
        let unretained: Option<Font>;
        let font = if self.max_fonts == 0 {
            let parsed = Self::parse_font(run, self.hinting)?;
            self.counters.font_parser_cache_misses += 1;
            unretained = Some(parsed);
            unretained.as_ref().expect("parsed font just stored")
        } else {
            let inserted = match self.fonts.entry(key.base.font) {
                Entry::Occupied(slot) => {
                    self.counters.font_parser_cache_hits += 1;
                    self.tick = self.tick.saturating_add(1);
                    let tick = self.tick;
                    slot.into_mut().last_use = tick;
                    false
                }
                Entry::Vacant(slot) => {
                    let parsed = Self::parse_font(run, self.hinting)?;
                    self.counters.font_parser_cache_misses += 1;
                    self.tick = self.tick.saturating_add(1);
                    let tick = self.tick;
                    slot.insert(ParsedFont {
                        font: parsed,
                        last_use: tick,
                    });
                    true
                }
            };
            self.newest_font = Some(key.base.font);
            if inserted {
                // The fresh entry holds the newest stamp, so it can never
                // be its own eviction victim below.
                self.evict_fonts();
            }
            &self
                .fonts
                .get(&key.base.font)
                .expect("parsed font just ensured")
                .font
        };
        // Replace only the CPU raster. Generation checks, parser
        // recency, page allocation and admission remain in request order.
        let PreparedMask { metrics, bitmap } = match prepared {
            Some(mask) => mask,
            None => {
                let started = Instant::now();
                let mask = PreparedMask::raster(font, &key, request, MAX_GLYPH_BITMAP_BYTES)?;
                self.counters.raster_time_total = self
                    .counters
                    .raster_time_total
                    .saturating_add(started.elapsed());
                mask
            }
        };
        let bitmap_bytes = metrics.width.checked_mul(metrics.height)?;
        if bitmap_bytes > MAX_GLYPH_BITMAP_BYTES || bitmap.len() != bitmap_bytes {
            self.counters.glyphs_skipped += 1;
            return None;
        }
        let width = u16::try_from(metrics.width).ok()?;
        let height = u16::try_from(metrics.height).ok()?;
        self.counters.glyphs_rasterized += 1;
        match size_class(request.physical_size) {
            GlyphSizeClass::Micro => self.counters.micro_glyph_rasters += 1,
            GlyphSizeClass::Small => self.counters.small_glyph_rasters += 1,
            GlyphSizeClass::Normal => self.counters.normal_glyph_rasters += 1,
            GlyphSizeClass::Large => self.counters.large_glyph_rasters += 1,
            GlyphSizeClass::Huge => self.counters.huge_glyph_rasters += 1,
        }
        let bearing_x = clamp_i16(metrics.xmin);
        let bearing_y = clamp_i16(metrics.ymin);
        // Spaces deliberately have a cache entry but no texture write or quad.
        if width == 0 || height == 0 {
            let entry = AtlasEntry {
                page: 0,
                x: 0,
                y: 0,
                width: 0,
                height: 0,
                atlas_class: GlyphAtlasClass::Normal,
                bearing_x,
                bearing_y,
                generation: self.pages.first().map_or(0, |page| page.generation),
            };
            self.entries.insert(key, entry);
            return Some(RasterizedGlyph {
                entry,
                bitmap: None,
            });
        }
        let entry = self.allocate(width, height, bearing_x, bearing_y, protected)?;
        self.tick = self.tick.saturating_add(1);
        let tick = self.tick;
        if let Some(page) = self.pages.get_mut(usize::from(entry.page)) {
            page.last_use = tick;
        }
        if entry.atlas_class == GlyphAtlasClass::Oversize {
            self.counters.oversize_glyph_rasters += 1;
            self.counters.oversize_cache_misses += 1;
        }
        self.entries.insert(key, entry);
        self.counters.glyph_atlas_uploads += 1;
        Some(RasterizedGlyph {
            entry,
            bitmap: Some(bitmap),
        })
    }
    /// Returns cache metadata for a glyph already requested at `scale`.
    #[must_use]
    pub fn debug_glyph(&self, run: &GlyphRun, glyph: u16, scale: f64) -> Option<GlyphRasterDebug> {
        let request = GlyphRasterRequest::new(run.font_size, scale);
        let entry = self.instance_entry(&GlyphInstanceKey::for_run(request, run, glyph, [0, 0]))?;
        Some(GlyphRasterDebug {
            font: run.font.id(),
            glyph,
            logical_font_size: request.logical_font_size,
            scale_factor: request.scale_factor,
            requested_physical_size: request.physical_size,
            requested_fractional_size: request.fractional_size,
            atlas_class: entry.atlas_class,
            bitmap_size: [entry.width, entry.height],
            bitmap_bytes: usize::from(entry.width) * usize::from(entry.height),
            bearing: [entry.bearing_x, entry.bearing_y],
            atlas_page: entry.page,
            allocation_rect: entry.allocation_rect(),
            content_rect: [entry.x, entry.y, entry.width, entry.height],
            uv_rect: entry.uv_rect_for_side(
                self.page_side(entry.page, entry.generation)
                    .unwrap_or(ATLAS_PAGE_SIZE),
            ),
        })
    }
    pub(crate) fn allocate(
        &mut self,
        width: u16,
        height: u16,
        bearing_x: i16,
        bearing_y: i16,
        protected: &std::collections::HashSet<u16>,
    ) -> Option<AtlasEntry> {
        if self.max_pages() == 0 {
            self.counters.glyph_pressure_skips += 1;
            return None;
        }
        let stored_width = width.checked_add(ATLAS_PADDING * 2)?;
        let stored_height = height.checked_add(ATLAS_PADDING * 2)?;
        if stored_width > ATLAS_PAGE_SIZE || stored_height > ATLAS_PAGE_SIZE {
            return None;
        }
        let stored_area = u32::from(stored_width) * u32::from(stored_height);
        let page_area = u32::from(ATLAS_PAGE_SIZE) * u32::from(ATLAS_PAGE_SIZE);
        if stored_area >= page_area / OVERSIZE_PAGE_AREA_DIVISOR {
            let page_index = self.fresh_or_evict(true, protected)?;
            let page = &mut self.pages[page_index];
            page.class = GlyphAtlasClass::Oversize;
            page.side = ATLAS_PAGE_SIZE;
            let entry = AtlasEntry {
                page: page_index.try_into().ok()?,
                x: ATLAS_PADDING,
                y: ATLAS_PADDING,
                width,
                height,
                atlas_class: GlyphAtlasClass::Oversize,
                bearing_x,
                bearing_y,
                generation: page.generation,
            };
            page.next_x = stored_width;
            page.row_height = stored_height;
            page.content_area = u32::from(width) * u32::from(height);
            page.allocated_area = stored_area;
            return Some(entry);
        }
        if let Some(entry) = self.place_normal(
            width,
            height,
            stored_width,
            stored_height,
            bearing_x,
            bearing_y,
        ) {
            return Some(entry);
        }
        let page_index = self.fresh_or_evict(false, protected)?;
        let side = self.normal_side(page_index, stored_width, stored_height);
        let page = &mut self.pages[page_index];
        page.class = GlyphAtlasClass::Normal;
        page.side = side;
        let entry = AtlasEntry {
            page: page_index.try_into().ok()?,
            x: page.next_x + ATLAS_PADDING,
            y: page.next_y + ATLAS_PADDING,
            width,
            height,
            atlas_class: GlyphAtlasClass::Normal,
            bearing_x,
            bearing_y,
            generation: page.generation,
        };
        page.next_x += stored_width;
        page.row_height = page.row_height.max(stored_height);
        page.content_area += u32::from(width) * u32::from(height);
        page.allocated_area += stored_area;
        Some(entry)
    }

    /// Prefer the same newest normal page as before. Only when it cannot
    /// fit, probe earlier resident normal pages in reverse index order.
    /// Appending to a live page never disturbs placed content, so protection
    /// applies to eviction only, never to placement. No scratch or repacking.
    fn place_normal(
        &mut self,
        width: u16,
        height: u16,
        stored_width: u16,
        stored_height: u16,
        bearing_x: i16,
        bearing_y: i16,
    ) -> Option<AtlasEntry> {
        let newest = self
            .pages
            .iter()
            .rposition(|page| page.resident && page.class == GlyphAtlasClass::Normal)?;
        let mut place = |index| {
            self.place_normal_on(
                index,
                [width, height],
                [stored_width, stored_height],
                [bearing_x, bearing_y],
            )
        };
        place(newest).or_else(|| (0..newest).rev().find_map(place))
    }

    fn place_normal_on(
        &mut self,
        index: usize,
        [width, height]: [u16; 2],
        [stored_width, stored_height]: [u16; 2],
        [bearing_x, bearing_y]: [i16; 2],
    ) -> Option<AtlasEntry> {
        let slot = u16::try_from(index).ok()?;
        let page = &self.pages[index];
        if !page.resident || page.class != GlyphAtlasClass::Normal {
            return None;
        }
        let side = if page.side == 0 {
            self.normal_side(index, stored_width, stored_height)
        } else {
            page.side
        };
        if stored_width > side {
            return None;
        }
        // Do not discard space or change the sentinel on a failed probe.
        let (x, y, row_height) = if page.next_x + stored_width > side {
            (0, page.next_y.saturating_add(page.row_height), 0)
        } else {
            (page.next_x, page.next_y, page.row_height)
        };
        if y + stored_height > side {
            return None;
        }
        let page = &mut self.pages[index];
        page.side = side;
        let entry = AtlasEntry {
            page: slot,
            x: x + ATLAS_PADDING,
            y: y + ATLAS_PADDING,
            width,
            height,
            atlas_class: GlyphAtlasClass::Normal,
            bearing_x,
            bearing_y,
            generation: page.generation,
        };
        page.next_x = x + stored_width;
        page.next_y = y;
        page.row_height = row_height.max(stored_height);
        page.content_area += u32::from(width) * u32::from(height);
        page.allocated_area += u32::from(stored_width) * u32::from(stored_height);
        Some(entry)
    }

    fn normal_side(&self, page: usize, stored_width: u16, stored_height: u16) -> u16 {
        const COMPACT_SIDE: u16 = ATLAS_PAGE_SIZE / 2;
        if self.compact_first_page
            && page == 0
            && self.max_pages() > 1
            && self.live_page_count() == 1
            && stored_width <= COMPACT_SIDE
            && stored_height <= COMPACT_SIDE
        {
            COMPACT_SIDE
        } else {
            ATLAS_PAGE_SIZE
        }
    }

    /// Finds a page slot for one placement: a vacant slot reused first
    /// while live residency is under budget, a fresh slot while slot
    /// capacity is under budget, otherwise an evicted victim reused in
    /// place. Reuse keeps the generation bumped at retirement and the
    /// cursor reset there, so no retired identity can name the new
    /// content. Returns `None` — a counted pressure skip, never a loop —
    /// when the budget admits no pages at all or every live page is
    /// protected by the current frame.
    fn fresh_or_evict(
        &mut self,
        oversize: bool,
        protected: &std::collections::HashSet<u16>,
    ) -> Option<usize> {
        if self.prefetching {
            let slot = self.free_slot(oversize);
            if slot.is_none() {
                self.counters.glyph_prefetch_refusals += 1;
            }
            return slot;
        }
        if self.live_page_count() >= self.max_pages() && self.thrashing(protected) {
            // Evicting would drop glyphs a recent frame drew, which that
            // frame's next draw would rasterize again: grow instead.
            if self.budget.grow(self.frame) {
                self.counters.glyph_budget_growths += 1;
            }
        }
        if let Some(slot) = self.free_slot(oversize) {
            return Some(slot);
        }
        let victim = self.evict_victim(protected);
        if victim.is_none() {
            self.counters.glyph_pressure_skips += 1;
        }
        victim
    }

    /// A page slot under the budget without evicting: a vacant slot reused
    /// first, then a fresh one while slot capacity allows.
    fn free_slot(&mut self, oversize: bool) -> Option<usize> {
        if self.live_page_count() >= self.max_pages() {
            return None;
        }
        if let Some(vacant) = self.pages.iter().position(|page| !page.resident) {
            if let Some(page) = self.pages.get_mut(vacant) {
                page.resident = true;
            }
            return Some(vacant);
        }
        if self.pages.len() < self.max_pages() {
            self.pages.push(if oversize {
                AtlasPage::oversize()
            } else {
                AtlasPage::normal()
            });
            self.counters.glyph_atlas_pages += 1;
            return Some(self.pages.len() - 1);
        }
        None
    }

    /// Apply the post-submit grant without changing the rasterizer's own
    /// working-set budget (a zero grant must still allow the next draw).
    pub(crate) fn trim_resident_pages(&mut self, pages: usize) {
        self.trim_pages(pages, &Default::default());
    }

    fn enforce_budget(&mut self, protected: &std::collections::HashSet<u16>) {
        self.trim_pages(self.max_pages(), protected);
    }

    /// Retire least-recently-used unprotected pages. Retired slots go
    /// vacant in place; fully protected excess stays pending. Do no work
    /// at the steady budget, and keep the allocation-free single-victim
    /// path. A multi-victim trim sorts the eligible slots once, then sweeps
    /// both glyph maps once instead of once per selected page.
    fn trim_pages(&mut self, limit: usize, protected: &std::collections::HashSet<u16>) {
        self.over_budget = false;
        let live = self.live_page_count();
        let excess = live.saturating_sub(limit);
        if excess == 0 {
            return;
        }
        if excess == 1 {
            if let Some(victim) = self.eligible_victims(protected).min().map(|(_, i)| i) {
                self.retire_page(victim);
            } else {
                self.over_budget = true;
            }
            return;
        }
        let mut victims: Vec<_> = self.eligible_victims(protected).collect();
        victims.sort_unstable();
        victims.truncate(excess);
        self.over_budget = victims.len() < excess;
        match victims.as_slice() {
            [] => return,
            &[(_, victim)] => {
                self.retire_page(victim);
                return;
            }
            _ => {}
        }
        // Page slots are already an index-stable table. A transient dense
        // rank lookup avoids an extra hash/probe for each glyph. Append the
        // retired identities directly to the existing drain; only a word
        // per retired key is needed to restore the old page-major order.
        let mut rank = vec![usize::MAX; self.pages.len()];
        for (i, &(_, slot)) in victims.iter().enumerate() {
            rank[slot] = i;
        }
        let start = self.retired_keys.len();
        // Pressure often retires every page (or all but a protected one).
        // Reserve at most one word per live key then, rather than growing
        // past the table's entry count. Partial trims grow on demand.
        let mut ranks = if victims.len() >= live.saturating_sub(1) {
            Vec::with_capacity(self.entries.len())
        } else {
            Vec::new()
        };
        #[cfg(test)]
        self.record_trim_sweep();
        self.entries.retire_ranked(
            |entry| {
                rank.get(usize::from(entry.page))
                    .copied()
                    .filter(|&i| i != usize::MAX)
            },
            &mut self.retired_keys,
            &mut ranks,
        );
        // Stable counting permutation, default then varied iteration order
        // within each LRU victim. No duplicate key buffer or comparison sort.
        let mut offsets = vec![0; victims.len()];
        for &i in &ranks {
            offsets[i] += 1;
        }
        let mut next = 0;
        for count in &mut offsets {
            let end = next + *count;
            *count = next;
            next = end;
        }
        for i in &mut ranks {
            let dest = offsets[*i];
            offsets[*i] += 1;
            *i = dest;
        }
        let keys = &mut self.retired_keys[start..];
        for i in 0..ranks.len() {
            while ranks[i] != i {
                let dest = ranks[i];
                keys.swap(i, dest);
                ranks.swap(i, dest);
            }
        }
        #[cfg(test)]
        {
            self.trim_probe.scratch_bytes = self.trim_probe.scratch_bytes.max(
                victims.capacity() * std::mem::size_of::<(u64, usize)>()
                    + rank.capacity() * std::mem::size_of::<usize>()
                    + ranks.capacity() * std::mem::size_of::<usize>()
                    + offsets.capacity() * std::mem::size_of::<usize>(),
            );
        }
        for (_, slot) in victims {
            self.record_page_eviction();
            self.vacate_page(slot);
        }
    }

    fn eligible_victims<'a>(
        &'a self,
        protected: &'a std::collections::HashSet<u16>,
    ) -> impl Iterator<Item = (u64, usize)> + 'a {
        self.pages
            .iter()
            .enumerate()
            .filter(|(index, page)| {
                page.resident
                    && u16::try_from(*index)
                        .ok()
                        .is_none_or(|slot| !protected.contains(&slot))
            })
            .map(|(index, page)| (page.last_use, index))
    }

    /// Drops one slot's placements for the retired-keys drain, reporting
    /// each eviction through the revision and counter that drive host
    /// maintenance. Shared by in-place eviction reuse and vacancy
    /// retirement; the caller sets the slot's resulting state.
    fn drop_page_placements(&mut self, index: usize) {
        #[cfg(test)]
        self.record_trim_sweep();
        self.entries.retire_where(
            |entry| usize::from(entry.page) == index,
            &mut self.retired_keys,
        );
        self.record_page_eviction();
    }

    fn record_page_eviction(&mut self) {
        self.eviction_revision = self
            .eviction_revision
            .checked_add(1)
            .expect("eviction revision exhausted");
        self.counters.glyph_page_evictions += 1;
    }

    /// Retires one slot to vacant: placements drop for the
    /// registry-identity drain, the generation bumps so retired identities
    /// can never name a future reuse of this index, the allocator cursor
    /// resets, and the slot leaves live residency without compacting.
    /// Submitted work stays valid through the wgpu lifetime contract;
    /// renderer bindings re-resolve or reclaim through host maintenance.
    fn retire_page(&mut self, index: usize) {
        self.drop_page_placements(index);
        self.vacate_page(index);
    }

    fn vacate_page(&mut self, index: usize) {
        if let Some(page) = self.pages.get_mut(index) {
            page.generation = page
                .generation
                .checked_add(1)
                .expect("glyph atlas page generation exhausted");
            page.resident = false;
            page.class = GlyphAtlasClass::Normal;
            page.next_x = 0;
            page.next_y = 0;
            page.row_height = 0;
            page.content_area = 0;
            page.allocated_area = 0;
        }
    }

    /// The tick before the oldest frame that still counts as recent.
    fn window_start(&self) -> u64 {
        self.frame_ticks[(self.frame % THRASH_WINDOW_FRAMES as u64) as usize]
    }

    /// Resident pages one of the last few frames drew.
    fn recently_drawn_pages(&self) -> usize {
        let window_start = self.window_start();
        self.pages
            .iter()
            .filter(|page| page.resident && page.last_use > window_start)
            .count()
    }

    /// Whether the page eviction would take next was used within the last
    /// few frames, or no page can be evicted at all: the frames' glyphs no
    /// longer fit the budget.
    fn thrashing(&self, protected: &std::collections::HashSet<u16>) -> bool {
        let window_start = self.window_start();
        self.pages
            .iter()
            .enumerate()
            .filter(|(index, page)| {
                page.resident
                    && u16::try_from(*index)
                        .ok()
                        .is_none_or(|slot| !protected.contains(&slot))
            })
            .map(|(_, page)| page.last_use)
            .min()
            .is_none_or(|last_use| last_use > window_start)
    }

    /// Retires the least-recently-used unprotected page: drops its
    /// placements (reported through [`Self::take_retired_instance_keys`] for
    /// identity cleanup), bumps its generation so no stale placement can
    /// name the replacement content, and resets its allocator cursor.
    /// Returns `None` — a counted pressure skip, never a loop — when every
    /// page is protected or the budget admits no pages at all.
    fn evict_victim(&mut self, protected: &std::collections::HashSet<u16>) -> Option<usize> {
        let victim = self.eligible_victims(protected).min()?.1;
        self.drop_page_placements(victim);
        if let Some(page) = self.pages.get_mut(victim) {
            page.generation = page
                .generation
                .checked_add(1)
                .expect("glyph atlas page generation exhausted");
            page.next_x = 0;
            page.next_y = 0;
            page.row_height = 0;
            page.content_area = 0;
            page.allocated_area = 0;
        }
        Some(victim)
    }
}

/// One renderer-local atlas slot: the retained binding resources plus the
/// content generation they were built for. The generation is what lets
/// host reclamation and bind-time validation tell current content from a
/// superseded epoch of the same page index.
#[derive(Clone, Debug)]
pub struct GlyphPageSlot<T> {
    pub resource: T,
    pub generation: u64,
}

/// Renderer-local atlas page table: index-stable slots validated by
/// content generation. A slot whose generation no longer matches the
/// shared page is never sampled — it is replaced on next ensure or
/// released by [`Self::reclaim`] — so reusing a page index can never
/// display a different glyph through an old reference.
///
/// Frame atomicity makes this sound: lowering, binding, and submission
/// run synchronously within one render call on the owning thread, so no
/// slot changes between a bind and its draw. Replacement always goes
/// through [`Self::ensure`] with a freshly resolved generation, and
/// release only happens between frames (host maintenance) or at frame end
/// (see below).
#[derive(Clone, Debug)]
pub struct RendererGlyphPages<T> {
    slots: Vec<Option<GlyphPageSlot<T>>>,
}

impl<T> Default for RendererGlyphPages<T> {
    fn default() -> Self {
        Self { slots: Vec::new() }
    }
}

impl<T> RendererGlyphPages<T> {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Retained (non-empty) slot count.
    #[must_use]
    pub fn len(&self) -> usize {
        self.slots.iter().flatten().count()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.slots.iter().all(Option::is_none)
    }

    /// Returns the retained resource for `page` without checking its
    /// generation. Callers bind only what [`Self::ensure`] validated in
    /// the same frame, which is sound by frame atomicity (see above).
    #[must_use]
    pub fn get(&self, page: u16) -> Option<&T> {
        self.slots
            .get(usize::from(page))?
            .as_ref()
            .map(|slot| &slot.resource)
    }

    /// Retained generation for `page`, if the slot is occupied. Lets
    /// callers detect a superseded binding without rebuilding it.
    #[must_use]
    pub fn generation(&self, page: u16) -> Option<u64> {
        self.slots
            .get(usize::from(page))?
            .as_ref()
            .map(|slot| slot.generation)
    }

    /// Returns the retained resource for `page`, replacing the slot when
    /// its generation differs (or the slot is empty). Replacement drops
    /// the old texture and bind group; submitted work stays valid through
    /// the wgpu lifetime contract. Callers must pass a freshly resolved
    /// generation — and, while lowering, only for pages outside the
    /// frame-pinned set — so a replacement can never strand an
    /// already-emitted batch of the same frame.
    pub fn ensure(&mut self, page: u16, generation: u64, create: impl FnOnce() -> T) -> &T {
        let index = usize::from(page);
        if self.slots.len() <= index {
            self.slots.resize_with(index + 1, || None);
        }
        let stale = !matches!(
            &self.slots[index],
            Some(slot) if slot.generation == generation
        );
        if stale {
            self.slots[index] = Some(GlyphPageSlot {
                resource: create(),
                generation,
            });
        }
        &self.slots[index]
            .as_ref()
            .expect("slot just ensured")
            .resource
    }

    /// Releases slots whose generation differs from the live shared
    /// generations (or which have none), returning how many went. Safe
    /// between frames; the next `ensure` rebuilds on demand.
    pub fn reclaim(&mut self, current_generation: &dyn Fn(u16) -> Option<u64>) -> usize {
        let mut dropped = 0;
        for (index, slot) in self.slots.iter_mut().enumerate() {
            let stale = match slot {
                Some(entry) => {
                    u16::try_from(index).ok().and_then(current_generation) != Some(entry.generation)
                }
                None => false,
            };
            if stale {
                *slot = None;
                dropped += 1;
            }
        }
        dropped
    }
}

#[cfg(test)]
#[path = "../tests/unit/compact_page.rs"]
mod tests;

#[cfg(test)]
#[derive(Default, Debug, Clone, Copy)]
struct TrimProbe {
    sweeps: u64,
    live_visits: u64,
    capacity_sum: u64,
    scratch_bytes: usize,
}

#[cfg(test)]
impl GlyphAtlas {
    fn record_trim_sweep(&mut self) {
        self.trim_probe.sweeps += 1;
        self.trim_probe.live_visits += self.entries.len() as u64;
        self.trim_probe.capacity_sum += (self.entries.default_instances.capacity()
            + self.entries.varied_instances.capacity())
            as u64;
    }
}

#[cfg(test)]
#[path = "../tests/unit/glyph_atlas_cost.rs"]
mod atlas_cost_tests;
