//! Font handles, asset bundles and non-raster resource foundations for
//! Incular.
//!
//! Raster image loading deliberately lives in `incular-image`, which keeps
//! renderer and widget users from depending on unrelated asset categories.

use std::{
    fmt,
    sync::{Arc, OnceLock},
};

mod app_files;
mod bundle;
mod consolidate_response;
mod manifest;
mod network;
pub mod notices;
mod pending_asset_parse;
mod root_bundle;
mod typed;
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
pub use app_files::open_packaged;
#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
pub use app_files::{AppFiles, AppFilesError, AssetsConfig, FontFiles, FontsConfig};
pub use app_files::{
    AppFont, INDEX_KEY, PACKAGE_DIRECTORY, StartupFamily, StartupFiles, app_asset_bundle,
    app_fonts, font_problem, set_app_asset_bundle, startup_keys,
};
pub use bundle::{
    AssetBundle, AssetError, CachingAssetBundle, DirectoryAssetBundle, MemoryAssetBundle,
    PathOverrideBundle,
};
pub use consolidate_response::{
    ConsolidateResponseError, HttpResponseCompressionState, HttpResponseOptions,
    consolidate_http_client_response_bytes, consolidate_http_client_response_bytes_with_progress,
};
pub use manifest::{AssetManifest, AssetManifestFormat, AssetManifestLoadCallback, AssetMetadata};
pub use network::{
    AssetFetchCallback, AssetFetcher, AssetLoadCallback, AssetResponse, NetworkAssetBundle,
    resolve_url,
};
pub use notices::{
    LicenseNoticeFormat, load_license_notices, register_license_notices,
    register_root_license_notices,
};

pub use root_bundle::{configured_root_asset_bundle, replace_root_asset_bundle, root_asset_bundle};
pub use typed::TypedAsset;

/// Inter Regular and Bold, under the SIL Open Font License 1.1. It covers
/// Latin, Greek and Cyrillic.
#[cfg(feature = "inter")]
pub static INTER: &[u8] = include_bytes!("../fonts/Inter.ttc");

/// Stable renderer-independent identity for a loaded font asset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FontId(pub u64);

/// Immutable, cheaply cloned font source bytes. The source may be a heap
/// allocation or a read-only file mapping owned by system font discovery, so
/// sharing a handle never copies the font file.
#[derive(Clone)]
pub struct FontBytes(Arc<dyn AsRef<[u8]> + Send + Sync>);

impl FontBytes {
    /// Shares an existing byte source without copying it.
    #[must_use]
    pub fn from_shared(source: Arc<dyn AsRef<[u8]> + Send + Sync>) -> Self {
        Self(source)
    }
}
impl std::ops::Deref for FontBytes {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        (*self.0).as_ref()
    }
}
impl AsRef<[u8]> for FontBytes {
    fn as_ref(&self) -> &[u8] {
        self
    }
}
impl PartialEq for FontBytes {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || **self == **other
    }
}
impl Eq for FontBytes {}
impl From<Arc<[u8]>> for FontBytes {
    fn from(bytes: Arc<[u8]>) -> Self {
        Self(Arc::new(bytes))
    }
}
impl From<Vec<u8>> for FontBytes {
    fn from(bytes: Vec<u8>) -> Self {
        Self(Arc::new(bytes))
    }
}
impl From<&'static [u8]> for FontBytes {
    fn from(bytes: &'static [u8]) -> Self {
        Self(Arc::new(bytes))
    }
}
impl<const N: usize> From<[u8; N]> for FontBytes {
    fn from(bytes: [u8; N]) -> Self {
        Self(Arc::new(bytes))
    }
}

/// OpenType variation coordinates in the face's axis order, after the face's
/// axis normalization and mapping. Values store the exact signed 2.14 bits.
///
/// Trailing zero coordinates are implicit. An empty location is the default
/// instance and needs no allocation.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct FontLocation(Option<Arc<Box<[i16]>>>);

impl FontLocation {
    #[must_use]
    pub fn from_normalized_coordinates(coordinates: &[i16]) -> Self {
        let end = coordinates.iter().rposition(|&value| value != 0);
        Self(end.map(|end| Arc::new(Box::from(&coordinates[..=end]))))
    }

    #[must_use]
    pub fn coordinates(&self) -> &[i16] {
        self.0
            .as_deref()
            .map(|location| &**location)
            .unwrap_or_default()
    }

    #[must_use]
    pub const fn is_default(&self) -> bool {
        self.0.is_none()
    }
}

/// Font bytes and their stable identity. Paths are deliberately not part of
/// the public identity: system discovery and bundled assets both produce this
/// same handle.
///
/// Every shaped glyph run stores one, so a handle is three words: what the
/// runs of a face have in common is shared.
#[derive(Clone, PartialEq, Eq)]
pub struct FontHandle {
    id: FontId,
    face: Arc<FontFace>,
    location: FontLocation,
}

struct FontFace {
    bytes: FontBytes,
    index: u32,
    /// Read from the table directory the first time a renderer asks.
    has_color_glyphs: OnceLock<bool>,
}

impl PartialEq for FontFace {
    fn eq(&self, other: &Self) -> bool {
        self.index == other.index && self.bytes == other.bytes
    }
}

impl Eq for FontFace {}

/// Whether the face at `index` of a font file has a table with colour glyphs.
fn has_color_tables(bytes: &[u8], index: u32) -> bool {
    let u32_at = |at: usize| {
        let bytes = bytes.get(at..at.checked_add(4)?)?;
        Some(u32::from_be_bytes(bytes.try_into().ok()?) as usize)
    };
    let scan = || {
        let face = if bytes.starts_with(b"ttcf") {
            u32_at(12 + 4 * index as usize)?
        } else {
            0
        };
        // The table count is the first half of the word after the version.
        let tables = u32_at(face.checked_add(4)?)? >> 16;
        Some((0..tables).any(|table| {
            let record = face + 12 + 16 * table;
            matches!(
                bytes.get(record..record + 4),
                Some(b"COLR" | b"sbix" | b"CBDT")
            )
        }))
    };
    scan().unwrap_or(false)
}

impl FontHandle {
    #[must_use]
    pub fn new(id: FontId, bytes: impl Into<FontBytes>) -> Self {
        Self::with_face_index(id, bytes, 0)
    }
    /// Creates a handle for a face in an OpenType collection. The caller owns
    /// the identity: collection index must be included in `id`.
    #[must_use]
    pub fn with_face_index(id: FontId, bytes: impl Into<FontBytes>, face_index: u32) -> Self {
        Self {
            id,
            face: Arc::new(FontFace {
                bytes: bytes.into(),
                index: face_index,
                has_color_glyphs: OnceLock::new(),
            }),
            location: FontLocation::default(),
        }
    }
    /// Selects the shaped instance without changing the face identity used
    /// to retain and share parsed font tables.
    #[must_use]
    pub fn with_location(mut self, location: FontLocation) -> Self {
        self.location = location;
        self
    }
    #[must_use]
    pub const fn location(&self) -> &FontLocation {
        &self.location
    }
    #[must_use]
    pub const fn id(&self) -> FontId {
        self.id
    }
    #[must_use]
    pub fn bytes(&self) -> &FontBytes {
        &self.face.bytes
    }
    #[must_use]
    pub fn face_index(&self) -> u32 {
        self.face.index
    }
    /// Whether the font holds colour glyphs, as emoji fonts do: a `COLR`
    /// table, or `sbix` or `CBDT` bitmaps. Not every glyph of such a font has
    /// a colour version.
    #[must_use]
    pub fn has_color_glyphs(&self) -> bool {
        *self
            .face
            .has_color_glyphs
            .get_or_init(|| has_color_tables(&self.face.bytes, self.face.index))
    }
}
impl fmt::Debug for FontHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FontHandle")
            .field("id", &self.id)
            .field("face_index", &self.face.index)
            .field("location", &self.location)
            .finish_non_exhaustive()
    }
}
