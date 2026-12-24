//! Fast hashing for maps keyed by process-local values.
//!
//! The framework's hottest maps are keyed by small process-local values:
//! element, render and semantic ids, glyph placements, path meshes and
//! retained text layouts. Their keys come from the application itself, not
//! from a network peer, so they need no protection against crafted
//! collisions, and the default SipHash spends most of each lookup on that
//! protection. [`FastHasher`] is foldhash's fast hasher (hashbrown's own
//! default) with a fixed seed, so a value hashes the same in every run.
//! Don't use it for maps whose keys an attacker controls.
//!
//! An earlier multiply-rotate ("Fx") hasher lost the high bits of each
//! 8-byte word: 3,000 labels such as `"label 1234"` had 112 full 64-bit
//! collisions, and `"ab"` hashed like `"ab\0"`. foldhash mixes strings
//! properly at the same speed for integer keys.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, Hasher};

use foldhash::fast::{FixedState, FoldHasher};

/// Seed of every [`FastHasher`]; fixed so hashes are reproducible.
const SEED: u64 = 0x517c_c1b7_2722_0a95;

/// A fast, deterministic, non-cryptographic hasher; see the
/// [module docs](self).
#[derive(Clone)]
pub struct FastHasher(FoldHasher<'static>);

impl Default for FastHasher {
    #[inline]
    fn default() -> Self {
        FastBuildHasher::default().build_hasher()
    }
}

impl Hasher for FastHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        self.0.write(bytes);
    }
    #[inline]
    fn write_u8(&mut self, value: u8) {
        self.0.write_u8(value);
    }
    #[inline]
    fn write_u16(&mut self, value: u16) {
        self.0.write_u16(value);
    }
    #[inline]
    fn write_u32(&mut self, value: u32) {
        self.0.write_u32(value);
    }
    #[inline]
    fn write_u64(&mut self, value: u64) {
        self.0.write_u64(value);
    }
    #[inline]
    fn write_u128(&mut self, value: u128) {
        self.0.write_u128(value);
    }
    #[inline]
    fn write_usize(&mut self, value: usize) {
        self.0.write_usize(value);
    }
    #[inline]
    fn finish(&self) -> u64 {
        self.0.finish()
    }
}

/// Builds [`FastHasher`]s for [`FastHashMap`] and [`FastHashSet`].
#[derive(Clone, Debug)]
pub struct FastBuildHasher(FixedState);

impl Default for FastBuildHasher {
    #[inline]
    fn default() -> Self {
        Self(FixedState::with_seed(SEED))
    }
}

impl BuildHasher for FastBuildHasher {
    type Hasher = FastHasher;

    #[inline]
    fn build_hasher(&self) -> FastHasher {
        FastHasher(self.0.build_hasher())
    }
}

/// A [`HashMap`] hashed with [`FastHasher`].
pub type FastHashMap<K, V> = HashMap<K, V, FastBuildHasher>;
/// A [`HashSet`] hashed with [`FastHasher`].
pub type FastHashSet<K> = HashSet<K, FastBuildHasher>;

/// Removes `key` from a table that is empty most of the time, such as one
/// for a rare kind of state per element or layer. An empty table would still
/// hash the key and probe for it, which adds up when a whole page leaves.
#[inline]
pub fn remove_rare<K: Eq + std::hash::Hash, V>(
    table: &mut FastHashMap<K, V>,
    key: &K,
) -> Option<V> {
    if table.is_empty() {
        None
    } else {
        table.remove(key)
    }
}
