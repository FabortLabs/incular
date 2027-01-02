//! Retained layout pools bounded by entry count and by approximate bytes.

use super::{LayoutKey, TextCaretPosition, TextLayout, TextLine};
use incular_core::fast_hash::{FastBuildHasher, FastHasher};
use incular_rendering::{GlyphPosition, GlyphRun};
use lru::LruCache;
use parley::Layout;
use std::{
    hash::{Hash, Hasher},
    mem::size_of,
    num::NonZeroUsize,
    ops::Range,
    sync::Arc,
};

/// Retained layouts kept beyond the largest composed document. A document
/// grows the pool to hold all of its paragraphs plus this many other entries,
/// so a file longer than the base pool cannot evict its own paragraphs before
/// they are reused.
pub(super) const LAYOUT_CACHE_CAPACITY: NonZeroUsize = NonZeroUsize::new(2048).unwrap();

/// Upper bound a pool grows to when its working set keeps missing.
const MAX_RETAINED_LAYOUTS: usize = 1 << 16;

/// Default approximate byte budget shared by an engine's layout pools.
pub(super) const DEFAULT_CACHE_BYTE_BUDGET: usize = 32 << 20;

/// Layout requests in one decay window.
const DECAY_WINDOW: u32 = 1024;

/// Bookkeeping per entry beyond the key and value: the LRU node's links, its
/// hash-map slot, and the evicted-key slot it may later occupy.
const ENTRY_OVERHEAD: usize = 64;

/// Parley keeps clusters, glyphs, runs and styles per source byte; measured
/// at roughly this many bytes for Latin text.
const PARLEY_BYTES_PER_TEXT_BYTE: usize = 72;

/// Approximate heap bytes a retained value keeps alive.
pub(super) trait RetainedBytes {
    fn retained_bytes(&self, key: &LayoutKey<'_>) -> usize;
}

impl RetainedBytes for Arc<TextLayout> {
    fn retained_bytes(&self, _key: &LayoutKey<'_>) -> usize {
        // Shared allocations (a layout also held by a document or a widget)
        // are counted by each holder, so the total is an upper bound.
        let layout = &**self;
        let mut bytes = size_of::<TextLayout>()
            + layout.lines.len() * size_of::<TextLine>()
            + layout.font_runs.len() * size_of::<super::FontRunDebug>()
            + layout.strut.as_ref().map_or(0, |strut| {
                size_of_val(&**strut) + size_of_val(&*strut.content)
            });
        for line in layout.lines.iter() {
            bytes += line.runs.len() * size_of::<Arc<GlyphRun>>()
                + line.clusters.len() * size_of::<super::TextClusterSpan>();
            for run in line.runs.iter() {
                bytes += size_of::<GlyphRun>() + run.glyphs.len() * size_of::<GlyphPosition>();
            }
            if !line
                .runs
                .first()
                .is_some_and(|run| Arc::ptr_eq(&run.glyphs, &line.glyphs))
            {
                bytes += line.glyphs.len() * size_of::<GlyphPosition>();
            }
        }
        // Caret stops retained at layout time. Stops derived lazily later,
        // for the few layouts a caret visits, are not counted.
        if let Some(carets) = layout.caret_positions.get() {
            bytes += carets.len() * size_of::<TextCaretPosition>();
        }
        bytes
    }
}

/// A layout that is the same at every width it fits, with the width it was
/// last requested at.
#[derive(Clone)]
pub(super) struct WidthFreeLayout {
    pub(super) layout: Arc<TextLayout>,
    pub(super) width: Option<u32>,
}

impl RetainedBytes for WidthFreeLayout {
    fn retained_bytes(&self, key: &LayoutKey<'_>) -> usize {
        size_of::<Option<u32>>() + self.layout.retained_bytes(key)
    }
}

/// The layouts of one text retained under one key: one for the width in the
/// key, or without one, some that each hold for a range of widths.
#[derive(Default)]
pub(super) struct WidthLayouts(smallvec::SmallVec<[WidthLayout; 1]>);

struct WidthLayout {
    layout: Arc<TextLayout>,
    /// The width it was last requested at.
    width: Option<f32>,
    /// The widths it holds for besides.
    same: Range<f32>,
}

impl WidthLayouts {
    /// Layouts of one text kept with different breaks, for a paragraph that
    /// is measured at some widths in turn.
    const MAX: usize = 8;

    /// The layout that holds at `width`, and whether it was last requested
    /// at that width.
    pub(super) fn find(&mut self, width: Option<f32>) -> Option<(Arc<TextLayout>, bool)> {
        let index = self.0.iter().position(|retained| {
            same_bits(retained.width, width)
                || width.is_some_and(|width| retained.same.contains(&width))
        })?;
        self.0[..=index].rotate_right(1);
        let retained = &mut self.0[0];
        let same = same_bits(std::mem::replace(&mut retained.width, width), width);
        Some((retained.layout.clone(), same))
    }

    /// Adds a layout, in place of the least recently used one if need be.
    pub(super) fn insert(
        &mut self,
        layout: Arc<TextLayout>,
        width: Option<f32>,
        same: Option<Range<f32>>,
    ) {
        self.0.truncate(Self::MAX - 1);
        let retained = WidthLayout {
            layout,
            width,
            same: same.unwrap_or(0. ..0.),
        };
        self.0.insert(0, retained);
    }
}

/// Whether two widths are one key.
fn same_bits(left: Option<f32>, right: Option<f32>) -> bool {
    left.map(f32::to_bits) == right.map(f32::to_bits)
}

impl RetainedBytes for WidthLayouts {
    fn retained_bytes(&self, key: &LayoutKey<'_>) -> usize {
        let spilled = if self.0.spilled() {
            self.0.capacity() * size_of::<WidthLayout>()
        } else {
            0
        };
        self.0
            .iter()
            .map(|retained| retained.layout.retained_bytes(key))
            .sum::<usize>()
            + spilled
    }
}

impl RetainedBytes for Layout<()> {
    fn retained_bytes(&self, key: &LayoutKey<'_>) -> usize {
        size_of::<Self>() + key.text.len() * PARLEY_BYTES_PER_TEXT_BYTE
    }
}

/// A shaped paragraph, with the width it takes unwrapped once a layout has
/// measured it: a new width breaks the paragraph again, which leaves its
/// natural width as it is.
pub(super) struct ShapedParagraph {
    pub(super) layout: Layout<()>,
    pub(super) natural_width: Option<f32>,
}

impl RetainedBytes for ShapedParagraph {
    fn retained_bytes(&self, key: &LayoutKey<'_>) -> usize {
        size_of::<Option<f32>>() + self.layout.retained_bytes(key)
    }
}

/// One retained value with its key, its accounted size and the decay window
/// that last touched it.
struct Entry<V> {
    /// Owned copy of the key whose hash indexes this entry; a lookup compares
    /// it, so a hash collision is a miss rather than a wrong layout.
    key: LayoutKey<'static>,
    value: V,
    bytes: usize,
    window: u64,
}

/// LRU of retained layouts bounded by entry count and by approximate bytes.
///
/// A cyclic pass over more keys than an LRU holds misses on every access,
/// because each entry is evicted just before its reuse: thousands of labels
/// relaid out at a new width, or the paragraphs of a long file. Keys evicted
/// recently are remembered by hash; missing one of them proves the working
/// set exceeded the capacity, so the pool doubles, up to
/// `MAX_RETAINED_LAYOUTS`.
///
/// Entries are indexed by key hash, so a lookup hashes and compares a key that
/// borrows its text and allocates nothing; only `put` copies the text.
///
/// Growth decays: a window of layout requests that grew nothing, hit at
/// least 95% of lookups and averaged at least two lookups per touched entry
/// shows the working set is far smaller than the pool, so capacity drops
/// back toward the base and the least recently used entries are released.
///
/// Independently, least recently used entries are evicted while the pool's
/// accounted bytes exceed its budget. Entries pinned for a document being
/// composed are exempt, so a long file never evicts its own paragraphs.
pub(super) struct LayoutPool<V = Arc<TextLayout>> {
    // A cold engine pays for neither the cache nor its eviction history.
    entries: Option<LruCache<u64, Entry<V>, KeyHashes>>,
    evicted: Option<LruCache<u64, (), KeyHashes>>,
    capacity: NonZeroUsize,
    pub(super) growths: u64,
    pub(super) shrinks: u64,
    bytes: usize,
    byte_budget: usize,
    /// Entries exempt from byte eviction and decay while a document is being
    /// composed; cleared after a window without one.
    pinned: usize,
    pinned_this_window: bool,
    window: u64,
    window_requests: u32,
    window_lookups: u32,
    window_hits: u32,
    window_touched: u32,
    grew_this_window: bool,
}

impl<V: RetainedBytes> LayoutPool<V> {
    pub(super) fn new(byte_budget: usize) -> Self {
        Self {
            entries: None,
            evicted: None,
            capacity: LAYOUT_CACHE_CAPACITY,
            growths: 0,
            shrinks: 0,
            bytes: 0,
            byte_budget,
            pinned: 0,
            pinned_this_window: false,
            window: 0,
            window_requests: 0,
            window_lookups: 0,
            window_hits: 0,
            window_touched: 0,
            grew_this_window: false,
        }
    }

    /// Reads the entry in place, marking it most recently used. `digest` is
    /// the key's [`digest`], which a caller asking several pools has already.
    pub(super) fn get_with<R>(
        &mut self,
        key: &LayoutKey<'_>,
        digest: u64,
        read: impl FnOnce(&mut V) -> R,
    ) -> Option<R> {
        self.window_lookups = self.window_lookups.saturating_add(1);
        let entries = self.entries.as_mut()?;
        let hash = place(digest, key.width);
        if let Some(entry) = entries.get_mut(&hash)
            && entry.key == *key
        {
            self.window_hits = self.window_hits.saturating_add(1);
            if entry.window != self.window {
                entry.window = self.window;
                self.window_touched = self.window_touched.saturating_add(1);
            }
            return Some(read(&mut entry.value));
        }
        self.note_miss(hash);
        None
    }

    /// Removes and returns the entry, for values used mutably and put back.
    /// `key` takes over the entry's own text, so [`Self::put`] need not copy
    /// the paragraph again.
    pub(super) fn take(&mut self, key: &mut LayoutKey<'_>) -> Option<V> {
        self.window_lookups = self.window_lookups.saturating_add(1);
        let entries = self.entries.as_mut()?;
        let hash = key_hash(key);
        if entries.peek(&hash).is_none_or(|entry| entry.key != *key) {
            self.note_miss(hash);
            return None;
        }
        let entry = entries.pop(&hash)?;
        self.window_hits = self.window_hits.saturating_add(1);
        if entry.window != self.window {
            self.window_touched = self.window_touched.saturating_add(1);
        }
        self.bytes -= entry.bytes;
        key.text = entry.key.text;
        Some(entry.value)
    }

    fn note_miss(&mut self, hash: u64) {
        if self
            .evicted
            .as_mut()
            .and_then(|history| history.pop(&hash))
            .is_some()
        {
            let doubled = self.capacity().saturating_mul(2);
            if self.reserve(doubled.min(MAX_RETAINED_LAYOUTS)) {
                self.growths += 1;
                self.grew_this_window = true;
            }
        }
    }

    pub(super) fn put(&mut self, key: LayoutKey<'_>, value: V) {
        let bytes =
            key.text.len() + size_of::<Entry<V>>() + ENTRY_OVERHEAD + value.retained_bytes(&key);
        // An unpinned outlier must not flush the whole hot set or leave
        // an oversized last entry behind, including on a zero-byte grant.
        if bytes > self.byte_budget && self.pinned == 0 {
            return;
        }
        let hash = key_hash(&key);
        let entry = Entry {
            key: key.into_owned(),
            value,
            bytes,
            window: self.window,
        };
        self.insert(hash, entry);
    }

    /// Whether the key is retained. Unlike a lookup, this is no use of it.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn contains(&self, key: &LayoutKey<'_>) -> bool {
        self.entries
            .as_ref()
            .and_then(|entries| entries.peek(&key_hash(key)))
            .is_some_and(|entry| entry.key == *key)
    }

    /// Takes over the entries of another engine's pool, the least recently
    /// used first.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn absorb(&mut self, other: Self) {
        let Some(mut entries) = other.entries else {
            return;
        };
        while let Some((hash, entry)) = entries.pop_lru() {
            let window = self.window;
            self.insert(hash, Entry { window, ..entry });
        }
    }

    fn insert(&mut self, hash: u64, entry: Entry<V>) {
        let capacity = self.capacity;
        let entries = self.entries.get_or_insert_with(|| growing_lru(capacity));
        self.bytes += entry.bytes;
        if let Some((evicted, entry)) = entries.push(hash, entry) {
            self.bytes -= entry.bytes;
            // A replaced key is still cached; only a capacity eviction proves
            // the working set did not fit.
            if !entries.contains(&evicted) {
                self.evicted
                    .get_or_insert_with(|| growing_lru(capacity))
                    .put(evicted, ());
            }
        }
        // Byte evictions are not remembered: missing such a key proves the
        // budget, not the capacity, is too small, and growing cannot help.
        while self.bytes > self.byte_budget && self.len() > self.pinned {
            self.pop_lru();
        }
    }

    fn pop_lru(&mut self) {
        if let Some((_, entry)) = self.entries.as_mut().and_then(LruCache::pop_lru) {
            self.bytes -= entry.bytes;
        }
    }

    /// Grows to at least `capacity` entries; returns whether it grew.
    pub(super) fn reserve(&mut self, capacity: usize) -> bool {
        match NonZeroUsize::new(capacity) {
            Some(capacity) if capacity > self.capacity => {
                self.resize(capacity);
                true
            }
            _ => false,
        }
    }

    /// Keeps `entries` exempt from byte eviction and decay for at least the
    /// next full window.
    pub(super) fn pin(&mut self, entries: usize) {
        self.pinned = self.pinned.max(entries);
        self.pinned_this_window = true;
    }

    /// Counts one layout request toward the decay window, and shrinks the
    /// pool at the end of a window that proved it oversized.
    pub(super) fn tick(&mut self) {
        self.window_requests += 1;
        if self.window_requests < DECAY_WINDOW {
            return;
        }
        let (lookups, hits, touched) = (
            self.window_lookups as usize,
            self.window_hits as usize,
            self.window_touched as usize,
        );
        // Touched entries were reused within the window on average, so it
        // spanned the working set rather than a slice of a longer cycle, and
        // `touched` estimates the working set.
        let oversized = !self.grew_this_window
            && hits * 20 >= lookups * 19
            && touched * 2 <= lookups
            && self.capacity() > LAYOUT_CACHE_CAPACITY.get();
        if oversized {
            let floor = if self.pinned > 0 {
                self.pinned + LAYOUT_CACHE_CAPACITY.get()
            } else {
                LAYOUT_CACHE_CAPACITY.get()
            };
            // Headroom over the observed working set, as growth would leave.
            let target = (touched * 4).max(floor).next_power_of_two();
            if target < self.capacity() {
                self.shrink(target);
            }
        }
        if !self.pinned_this_window {
            self.pinned = 0;
        }
        self.pinned_this_window = false;
        self.grew_this_window = false;
        self.window += 1;
        self.window_requests = 0;
        self.window_lookups = 0;
        self.window_hits = 0;
        self.window_touched = 0;
    }

    /// Lowers capacity and releases the entries beyond it.
    fn shrink(&mut self, capacity: usize) {
        while self.len() > capacity {
            self.pop_lru();
        }
        if self.pinned == 0 {
            // A proven small working set does not need all of the slots we
            // leave available for future growth. Release part of the stale
            // tail, retaining the previous and current windows and enough
            // room in the live set beyond what this window actually touched.
            let keep = capacity
                .div_ceil(2)
                .max((self.window_touched as usize).saturating_mul(4));
            let oldest_recent = self.window.saturating_sub(1);
            while self.len() > keep
                && self
                    .entries
                    .as_ref()
                    .and_then(LruCache::peek_lru)
                    .is_some_and(|(_, entry)| entry.window < oldest_recent)
            {
                self.pop_lru();
            }
        }
        let capacity = NonZeroUsize::new(capacity).unwrap_or(LAYOUT_CACHE_CAPACITY);
        // The hit window proved that the larger working set is gone.
        // Its remembered misses should not re-grow the freshly shrunk pool;
        // start collecting evidence again only if this smaller pool evicts.
        self.evicted = None;
        self.resize(capacity);
        self.shrinks += 1;
    }

    fn resize(&mut self, capacity: NonZeroUsize) {
        self.capacity = capacity;
        if let Some(entries) = &mut self.entries {
            entries.resize(capacity);
        }
        if let Some(evicted) = &mut self.evicted {
            evicted.resize(capacity);
        }
    }

    fn len(&self) -> usize {
        self.entries.as_ref().map_or(0, LruCache::len)
    }

    pub(super) const fn capacity(&self) -> usize {
        self.capacity.get()
    }

    pub(super) const fn bytes(&self) -> usize {
        self.bytes
    }

    /// Whether a value of `bytes`, just taken out, fits the budget twice, and
    /// pinned entries don't already hold more than it.
    pub(super) const fn has_room_beside(&self, bytes: usize) -> bool {
        self.bytes <= self.byte_budget && bytes <= self.byte_budget / 2
    }

    pub(super) fn set_byte_budget(&mut self, bytes: usize) {
        self.byte_budget = bytes;
        while self.bytes > self.byte_budget && self.len() > self.pinned {
            self.pop_lru();
        }
        // Memory pressure empties a pool this way: give its tables back too.
        if self.len() == 0 {
            self.clear();
        }
    }

    pub(super) fn clear(&mut self) {
        self.entries = None;
        self.evicted = None;
        self.bytes = 0;
    }
}

/// The pools' maps are keyed by [`key_hash`] values, already well mixed.
type KeyHashes = FastBuildHasher;

/// An LRU of up to `capacity` entries whose table grows with its contents.
/// `LruCache::with_hasher` allocates slots for the whole capacity up front:
/// 70 KB for each base pool, however few labels an application shows.
fn growing_lru<V>(capacity: NonZeroUsize) -> LruCache<u64, V, KeyHashes> {
    let mut entries = LruCache::unbounded_with_hasher(KeyHashes::default());
    entries.resize(capacity);
    entries
}

fn key_hash(key: &LayoutKey<'_>) -> u64 {
    place(digest(key), key.width)
}

/// A key's place in the pool's index. The digest is well mixed already, and
/// the index hashes the result once more, so spreading the width is enough.
fn place(digest: u64, width: Option<u32>) -> u64 {
    const SPREAD: u64 = 0x9e37_79b9_7f4a_7c15;
    let width = width.map_or(0, |width| u64::from(width) + 1);
    digest ^ width.wrapping_mul(SPREAD)
}

/// Hashes everything in a key but its width. A document layout hashes every paragraph on each edit, so this uses the
/// fast hasher: SipHash took about a twelfth of an edit in a 5,000-line text
/// area.
pub(super) fn digest(key: &LayoutKey<'_>) -> u64 {
    let mut hasher = FastHasher::default();
    key.hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
#[path = "../../tests/unit/layout_pool.rs"]
mod tests;
