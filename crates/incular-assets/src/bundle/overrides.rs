//! Exact, single-hop key overrides scoped to one bundle.

use super::{
    Arc, AssetBundle, AssetError, AssetManifest, AssetManifestFormat, AssetManifestLoadCallback,
    HashMap, ParsedAsset, ParsedAssetLoader,
};
use crate::{AssetLoadCallback, FontBytes};

/// Routes logical keys to alternate paths in a shared bundle. Unmapped
/// keys pass through. Aliases share their target's cache and transport errors
/// identify the physical path. Wrap this bundle in [super::CachingAssetBundle]
/// to cache an overridden manifest under its standard key.
#[derive(Clone)]
pub struct PathOverrideBundle {
    inner: Arc<dyn AssetBundle>,
    paths: HashMap<String, String>,
}

impl PathOverrideBundle {
    /// Wraps an existing bundle without changing its mappings.
    #[must_use]
    pub fn new(inner: Arc<dyn AssetBundle>) -> Self {
        Self {
            inner,
            paths: HashMap::new(),
        }
    }

    /// Adds or replaces one exact mapping. Targets are never remapped.
    #[must_use]
    pub fn with_override(mut self, key: impl Into<String>, target: impl Into<String>) -> Self {
        self.paths.insert(key.into(), target.into());
        self
    }

    fn resolve<'a>(&'a self, key: &'a str) -> &'a str {
        self.paths.get(key).map_or(key, String::as_str)
    }
}

impl AssetBundle for PathOverrideBundle {
    fn load(&self, key: &str) -> Result<Arc<[u8]>, AssetError> {
        self.inner.load(self.resolve(key))
    }

    fn load_string(&self, key: &str, cache: bool) -> Result<Arc<str>, AssetError> {
        self.inner.load_string(self.resolve(key), cache)
    }

    fn load_async(&self, key: &str, done: AssetLoadCallback) {
        self.inner.load_async(self.resolve(key), done);
    }

    fn load_font(&self, key: &str) -> Result<FontBytes, AssetError> {
        self.inner.load_font(self.resolve(key))
    }

    fn load_parsed_asset(
        &self,
        key: &str,
        binary: bool,
        load: &mut ParsedAssetLoader<'_>,
    ) -> Result<ParsedAsset, AssetError> {
        self.inner
            .load_parsed_asset(self.resolve(key), binary, load)
    }

    fn cached_asset_manifest(&self, format: AssetManifestFormat) -> Option<AssetManifest> {
        if self.paths.contains_key(format.asset_key()) {
            return None;
        }
        self.inner.cached_asset_manifest(format)
    }

    fn read_asset_manifest(
        &self,
        format: AssetManifestFormat,
    ) -> Result<AssetManifest, AssetError> {
        match self.paths.get(format.asset_key()) {
            Some(path) => AssetManifest::from_bytes(&self.inner.load(path)?, format),
            None => self.inner.read_asset_manifest(format),
        }
    }

    fn load_asset_manifest(
        self: Arc<Self>,
        format: AssetManifestFormat,
        done: AssetManifestLoadCallback,
    ) {
        match self.paths.get(format.asset_key()) {
            Some(path) => self.inner.load_async(
                path,
                Box::new(move |bytes| {
                    done(bytes.and_then(|bytes| AssetManifest::from_bytes(&bytes, format)))
                }),
            ),
            None => Arc::clone(&self.inner).load_asset_manifest(format, done),
        }
    }

    fn evict(&self, key: &str) {
        self.inner.evict(self.resolve(key));
    }

    fn clear(&self) {
        self.inner.clear();
    }
}
