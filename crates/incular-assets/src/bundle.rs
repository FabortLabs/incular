//! Flutter's `AssetBundle` (`services/asset_bundle.dart`): named byte
//! resources an application ships with.

mod overrides;
pub use overrides::PathOverrideBundle;

use std::{
    collections::HashMap,
    fmt,
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
};

use crate::{
    AssetManifest, AssetManifestFormat, AssetManifestLoadCallback, FontBytes,
    pending_asset_parse::{ParsedAsset, PendingAssetParse},
};

/// Why an asset could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AssetError {
    /// Flutter's `Unable to load asset`: the bundle has no such key.
    NotFound(String),
    /// The asset is not UTF-8, so it has no string form.
    InvalidUtf8(String),
    /// The bundle's storage failed while reading the key.
    Io { key: String, message: String },
    /// A structured-data parser rejected the asset.
    Parse { key: String, message: String },
    /// The key's cached structured value has a different type than the one
    /// requested.
    TypeMismatch { key: String },
}

impl fmt::Display for AssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(key) => write!(
                f,
                "Unable to load asset: \"{key}\".\nThe asset does not exist or has empty data."
            ),
            Self::InvalidUtf8(key) => write!(f, "Asset \"{key}\" is not UTF-8."),
            Self::Io { key, message } => write!(f, "Unable to load asset \"{key}\": {message}"),
            Self::Parse { key, message } => write!(f, "Unable to parse asset \"{key}\": {message}"),
            Self::TypeMismatch { key } => {
                write!(f, "Asset \"{key}\" is cached as a different type.")
            }
        }
    }
}

impl std::error::Error for AssetError {}

/// A collection of named resources. Keys are `/`-separated relative paths,
/// as in a Flutter pubspec.
pub trait AssetBundle: Send + Sync + 'static {
    /// `AssetBundle.load`: the asset's bytes.
    ///
    /// # Errors
    /// [`AssetError::NotFound`] for an unknown key, or the storage error.
    fn load(&self, key: &str) -> Result<Arc<[u8]>, AssetError>;

    /// `AssetBundle.loadString`: the asset decoded as UTF-8. A caching
    /// bundle keeps the string when `cache` is true.
    ///
    /// # Errors
    /// As [`Self::load`], or [`AssetError::InvalidUtf8`].
    fn load_string(&self, key: &str, cache: bool) -> Result<Arc<str>, AssetError> {
        let _ = cache;
        decode(key, &self.load(key)?)
    }

    /// `AssetBundle.load` as Flutter's future: calls `done` once with the
    /// asset's bytes. The default loads synchronously through [`Self::load`]
    /// and calls `done` before returning. A bundle over a slow source, such
    /// as [`NetworkAssetBundle`](crate::NetworkAssetBundle), calls it later,
    /// possibly on another thread, and never blocks.
    fn load_async(&self, key: &str, done: crate::AssetLoadCallback) {
        done(self.load(key));
    }

    /// A font file's bytes, which text engines keep for as long as the app
    /// runs. A bundle that can map its files instead of copying them returns
    /// the mapping.
    ///
    /// # Errors
    /// As [`Self::load`].
    fn load_font(&self, key: &str) -> Result<FontBytes, AssetError> {
        self.load(key).map(Into::into)
    }

    /// Returns only an already cached manifest, without fetching or parsing.
    fn cached_asset_manifest(&self, _format: AssetManifestFormat) -> Option<AssetManifest> {
        None
    }

    /// Reads a manifest immediately from a synchronous bundle. Applications
    /// with a callback-only transport use [Self::load_asset_manifest].
    fn read_asset_manifest(
        &self,
        format: AssetManifestFormat,
    ) -> Result<AssetManifest, AssetError> {
        AssetManifest::from_bytes(&self.load(format.asset_key())?, format)
    }

    /// Starts a manifest load. The default uses the bundle's asynchronous
    /// byte transport, without caching the decoded result.
    fn load_asset_manifest(
        self: Arc<Self>,
        format: AssetManifestFormat,
        done: AssetManifestLoadCallback,
    ) {
        self.load_async(
            format.asset_key(),
            Box::new(move |bytes| {
                done(bytes.and_then(|bytes| AssetManifest::from_bytes(&bytes, format)))
            }),
        );
    }

    /// Object-safe dispatch used by the shared parsed-value helpers.
    /// A non-caching bundle invokes the loader directly.
    #[doc(hidden)]
    fn load_parsed_asset(
        &self,
        _key: &str,
        _binary: bool,
        load: &mut ParsedAssetLoader<'_>,
    ) -> Result<ParsedAsset, AssetError> {
        load()
    }

    /// `AssetBundle.evict`: forgets anything cached for `key`.
    fn evict(&self, key: &str) {
        let _ = key;
    }

    /// `AssetBundle.clear`: forgets everything cached.
    fn clear(&self) {}
}

pub(super) fn decode(key: &str, bytes: &[u8]) -> Result<Arc<str>, AssetError> {
    std::str::from_utf8(bytes)
        .map(Arc::from)
        .map_err(|_| AssetError::InvalidUtf8(key.to_owned()))
}

impl dyn AssetBundle {
    /// `AssetBundle.loadStructuredData`: the asset's string parsed by
    /// `parser`, without caching. Use `load_cached_structured_data`
    /// for a shared value retained by a caching bundle.
    ///
    /// # Errors
    /// As [`AssetBundle::load_string`], or the parser's message as
    /// [`AssetError::Parse`].
    pub fn load_structured_data<T, E: fmt::Display>(
        &self,
        key: &str,
        parser: impl FnOnce(&str) -> Result<T, E>,
    ) -> Result<T, AssetError> {
        let text = self.load_string(key, false)?;
        parser(&text).map_err(|error| AssetError::Parse {
            key: key.to_owned(),
            message: error.to_string(),
        })
    }

    /// Parses a named asset from its raw bytes, without caching the value.
    ///
    /// # Errors
    ///
    /// As [AssetBundle::load], or the binary parser's error.
    pub fn load_structured_binary_data<T, E: fmt::Display>(
        &self,
        key: &str,
        parser: impl FnOnce(&[u8]) -> Result<T, E>,
    ) -> Result<T, AssetError> {
        let data = self.load(key)?;
        parser(&data).map_err(|error| parse_error(key, error))
    }

    /// Parses UTF-8 text, sharing the cached value when this bundle supports
    /// caching. This works through an erased handle such as the root bundle.
    ///
    /// # Errors
    /// A text load or parser error, or a different parsed type already
    /// cached for the key. Failed parses are not cached.
    pub fn load_cached_structured_data<T: Send + Sync + 'static, E: fmt::Display>(
        &self,
        key: &str,
        parser: impl FnOnce(&str) -> Result<T, E>,
    ) -> Result<Arc<T>, AssetError> {
        self.load_shared_parsed(key, StructuredKind::Text, || {
            self.load_structured_data(key, parser)
        })
    }

    /// The binary equivalent of `load_cached_structured_data`.
    /// Parsed binary and text values are cached separately.
    ///
    /// # Errors
    /// A byte load or parser error, or a different binary type already
    /// cached for the key. Failed parses are not cached.
    pub fn load_cached_structured_binary_data<T: Send + Sync + 'static, E: fmt::Display>(
        &self,
        key: &str,
        parser: impl FnOnce(&[u8]) -> Result<T, E>,
    ) -> Result<Arc<T>, AssetError> {
        self.load_shared_parsed(key, StructuredKind::Binary, || {
            self.load_structured_binary_data(key, parser)
        })
    }

    fn load_shared_parsed<T: Send + Sync + 'static>(
        &self,
        key: &str,
        kind: StructuredKind,
        load: impl FnOnce() -> Result<T, AssetError>,
    ) -> Result<Arc<T>, AssetError> {
        let mut load = Some(load);
        self.load_parsed_asset(key, matches!(kind, StructuredKind::Binary), &mut || {
            let value = load.take().expect("structured asset loader called twice")()?;
            Ok(Arc::new(value))
        })?
        .downcast::<T>()
        .map_err(|_| AssetError::TypeMismatch {
            key: key.to_owned(),
        })
    }
}

/// A bundle held in memory, for bundled `include_bytes!` data and tests.
#[derive(Clone, Default)]
pub struct MemoryAssetBundle {
    assets: HashMap<String, Arc<[u8]>>,
}

impl MemoryAssetBundle {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds or replaces the asset at `key`.
    #[must_use]
    pub fn with(mut self, key: impl Into<String>, bytes: impl Into<Arc<[u8]>>) -> Self {
        self.insert(key, bytes);
        self
    }

    /// Adds or replaces the asset at `key`.
    pub fn insert(&mut self, key: impl Into<String>, bytes: impl Into<Arc<[u8]>>) {
        self.assets.insert(key.into(), bytes.into());
    }
}

impl fmt::Debug for MemoryAssetBundle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut keys: Vec<_> = self.assets.keys().collect();
        keys.sort();
        f.debug_struct("MemoryAssetBundle")
            .field("keys", &keys)
            .finish()
    }
}

impl AssetBundle for MemoryAssetBundle {
    fn load(&self, key: &str) -> Result<Arc<[u8]>, AssetError> {
        self.assets
            .get(key)
            .cloned()
            .ok_or_else(|| AssetError::NotFound(key.to_owned()))
    }
}

/// A bundle read from a directory, as Flutter's platform bundle reads the
/// application's packaged assets. Keys may not leave the directory.
#[derive(Clone, Debug)]
pub struct DirectoryAssetBundle {
    root: PathBuf,
}

impl DirectoryAssetBundle {
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

impl AssetBundle for DirectoryAssetBundle {
    fn load(&self, key: &str) -> Result<Arc<[u8]>, AssetError> {
        let mut path = self.root.clone();
        for part in key.split('/') {
            // Empty, current and parent segments would reach outside the root.
            if matches!(part, "" | "." | "..") || part.contains('\\') {
                return Err(AssetError::NotFound(key.to_owned()));
            }
            path.push(part);
        }
        std::fs::read(&path)
            .map(Arc::from)
            .map_err(|error| match error.kind() {
                std::io::ErrorKind::NotFound => AssetError::NotFound(key.to_owned()),
                _ => AssetError::Io {
                    key: key.to_owned(),
                    message: error.to_string(),
                },
            })
    }
}

fn parse_error(key: &str, error: impl fmt::Display) -> AssetError {
    AssetError::Parse {
        key: key.to_owned(),
        message: error.to_string(),
    }
}

type PendingManifest = Arc<Mutex<Vec<AssetManifestLoadCallback>>>;

type ParsedAssetLoader<'a> = dyn FnMut() -> Result<ParsedAsset, AssetError> + 'a;
type StructuredCache = HashMap<Arc<str>, ParsedAsset>;
type PendingStructuredCache = HashMap<Arc<str>, Arc<PendingAssetParse>>;

#[derive(Clone, Copy)]
enum StructuredKind {
    Text,
    Binary,
}

#[derive(Default)]
struct CachedAssets {
    strings: HashMap<String, Arc<str>>,
    structured: StructuredCache,
    binary: StructuredCache,
    pending_text: PendingStructuredCache,
    pending_binary: PendingStructuredCache,
    pending_manifests: HashMap<&'static str, PendingManifest>,
    generation: u64,
}

impl CachedAssets {
    fn structured_cache(&self, kind: StructuredKind) -> &StructuredCache {
        match kind {
            StructuredKind::Text => &self.structured,
            StructuredKind::Binary => &self.binary,
        }
    }

    fn structured_cache_mut(&mut self, kind: StructuredKind) -> &mut StructuredCache {
        match kind {
            StructuredKind::Text => &mut self.structured,
            StructuredKind::Binary => &mut self.binary,
        }
    }

    fn pending(&mut self, kind: StructuredKind) -> &mut PendingStructuredCache {
        match kind {
            StructuredKind::Text => &mut self.pending_text,
            StructuredKind::Binary => &mut self.pending_binary,
        }
    }
}

enum ParsedLookup<'a> {
    Cached(ParsedAsset),
    Pending(Arc<PendingAssetParse>),
    Start(StructuredParse<'a>),
}

struct StructuredParse<'a> {
    cache: &'a Mutex<CachedAssets>,
    key: Arc<str>,
    kind: StructuredKind,
    pending: Arc<PendingAssetParse>,
    completed: bool,
}

impl StructuredParse<'_> {
    fn complete(mut self, outcome: Result<ParsedAsset, AssetError>) {
        self.completed = true;
        self.publish(outcome);
    }

    fn publish(&self, outcome: Result<ParsedAsset, AssetError>) {
        let previous = {
            let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
            let pending = cache.pending(self.kind);
            if pending
                .get(&self.key)
                .is_some_and(|value| Arc::ptr_eq(value, &self.pending))
            {
                pending.remove(&self.key);
                outcome.as_ref().ok().and_then(|value| {
                    cache
                        .structured_cache_mut(self.kind)
                        .insert(self.key.clone(), value.clone())
                })
            } else {
                // Eviction or clear retired this parser's entry. Existing
                // waiters still finish, but a new read owns its own parse.
                None
            }
        };
        self.pending.complete(outcome);
        // User-defined destructors must run outside both cache locks.
        drop(previous);
    }
}

impl Drop for StructuredParse<'_> {
    fn drop(&mut self) {
        if !self.completed {
            self.publish(Err(AssetError::Parse {
                key: self.key.to_string(),
                message: "structured asset parser panicked".into(),
            }));
        }
    }
}

/// Flutter's `CachingAssetBundle`: keeps strings, and parsed structured
/// data, until they are evicted. Bytes are not cached, as in Flutter.
/// Overlapping synchronous structured reads for the same key and data kind
/// share one parse. Errors reach waiting readers without caching a failure.
pub struct CachingAssetBundle<B> {
    inner: B,
    cache: Mutex<CachedAssets>,
}

impl<B: AssetBundle> CachingAssetBundle<B> {
    #[must_use]
    pub fn new(inner: B) -> Self {
        Self {
            inner,
            cache: Mutex::default(),
        }
    }

    /// `CachingAssetBundle.loadStructuredData`: the parsed value, cached by
    /// key until evicted. A failed parse caches nothing.
    ///
    /// # Errors
    /// As [`AssetBundle::load_string`], the parser's message as
    /// [`AssetError::Parse`], or [`AssetError::TypeMismatch`] when a value of
    /// another type is cached for `key` (where Flutter's cast throws).
    pub fn load_structured_data<T: Clone + Send + Sync + 'static, E: fmt::Display>(
        &self,
        key: &str,
        parser: impl FnOnce(&str) -> Result<T, E>,
    ) -> Result<T, AssetError> {
        self.load_cached_structured(key, StructuredKind::Text, || {
            let text = self.load_string(key, false)?;
            parser(&text).map_err(|error| parse_error(key, error))
        })
    }

    /// Parses a binary asset once per cache generation. Text, parsed text
    /// and parsed binary assets each have a separate cache namespace.
    ///
    /// # Errors
    ///
    /// As [AssetBundle::load], a parser error, or a cached type mismatch.
    pub fn load_structured_binary_data<T: Clone + Send + Sync + 'static, E: fmt::Display>(
        &self,
        key: &str,
        parser: impl FnOnce(&[u8]) -> Result<T, E>,
    ) -> Result<T, AssetError> {
        self.load_cached_structured(key, StructuredKind::Binary, || {
            let bytes = self.load(key)?;
            parser(&bytes).map_err(|error| parse_error(key, error))
        })
    }

    fn load_cached_structured<T: Clone + Send + Sync + 'static>(
        &self,
        key: &str,
        kind: StructuredKind,
        fetch_and_parse: impl FnOnce() -> Result<T, AssetError>,
    ) -> Result<T, AssetError> {
        let value = match self.lookup_parsed(key, kind) {
            ParsedLookup::Cached(value) => value,
            ParsedLookup::Pending(pending) => pending.wait(key)?,
            ParsedLookup::Start(parser) => {
                let result = fetch_and_parse();
                parser.complete(
                    result
                        .as_ref()
                        .map(|value| Arc::new(value.clone()) as ParsedAsset)
                        .map_err(Clone::clone),
                );
                return result;
            }
        };
        value
            .downcast_ref::<T>()
            .cloned()
            .ok_or_else(|| AssetError::TypeMismatch {
                key: key.to_owned(),
            })
    }

    fn lookup_parsed(&self, key: &str, kind: StructuredKind) -> ParsedLookup<'_> {
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(value) = cache.structured_cache(kind).get(key) {
            return ParsedLookup::Cached(value.clone());
        }
        let entries = cache.pending(kind);
        if let Some(pending) = entries.get(key) {
            return ParsedLookup::Pending(pending.clone());
        }
        let key: Arc<str> = Arc::from(key);
        let pending = Arc::new(PendingAssetParse::new());
        entries.insert(key.clone(), pending.clone());
        ParsedLookup::Start(StructuredParse {
            cache: &self.cache,
            key,
            kind,
            pending,
            completed: false,
        })
    }
}

impl<B: fmt::Debug> fmt::Debug for CachingAssetBundle<B> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CachingAssetBundle")
            .field("inner", &self.inner)
            .finish_non_exhaustive()
    }
}

impl<B: AssetBundle> AssetBundle for CachingAssetBundle<B> {
    fn load(&self, key: &str) -> Result<Arc<[u8]>, AssetError> {
        self.inner.load(key)
    }

    fn load_async(&self, key: &str, done: crate::AssetLoadCallback) {
        self.inner.load_async(key, done);
    }

    fn load_font(&self, key: &str) -> Result<FontBytes, AssetError> {
        self.inner.load_font(key)
    }

    fn load_parsed_asset(
        &self,
        key: &str,
        binary: bool,
        load: &mut ParsedAssetLoader<'_>,
    ) -> Result<ParsedAsset, AssetError> {
        let kind = if binary {
            StructuredKind::Binary
        } else {
            StructuredKind::Text
        };
        match self.lookup_parsed(key, kind) {
            ParsedLookup::Cached(value) => Ok(value),
            ParsedLookup::Pending(pending) => pending.wait(key),
            ParsedLookup::Start(parser) => {
                let result = load();
                parser.complete(result.clone());
                result
            }
        }
    }

    fn cached_asset_manifest(&self, format: AssetManifestFormat) -> Option<AssetManifest> {
        let key = format.asset_key();
        self.cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .structured_cache(manifest_kind(format))
            .get(key)
            .and_then(|value| value.downcast_ref::<AssetManifest>())
            .cloned()
    }

    fn read_asset_manifest(
        &self,
        format: AssetManifestFormat,
    ) -> Result<AssetManifest, AssetError> {
        let key = format.asset_key();
        self.load_cached_structured(key, manifest_kind(format), || {
            AssetManifest::from_bytes(&self.load(key)?, format)
        })
    }

    fn load_asset_manifest(
        self: Arc<Self>,
        format: AssetManifestFormat,
        done: AssetManifestLoadCallback,
    ) {
        let key = format.asset_key();
        let kind = manifest_kind(format);
        let (pending, generation) = {
            let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(value) = cache.structured_cache(kind).get(key).cloned() {
                drop(cache);
                done(cached_manifest(&value, key));
                return;
            }
            if let Some(pending) = cache.pending_manifests.get(key) {
                pending
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(done);
                return;
            }
            let pending = Arc::new(Mutex::new(vec![done]));
            cache.pending_manifests.insert(key, pending.clone());
            (pending, cache.generation)
        };
        let bundle = Arc::downgrade(&self);
        self.inner.load_async(
            key,
            Box::new(move |bytes| {
                let mut result = bytes.and_then(|bytes| AssetManifest::from_bytes(&bytes, format));
                if let Some(bundle) = bundle.upgrade() {
                    let mut cache = bundle.cache.lock().unwrap_or_else(PoisonError::into_inner);
                    if cache
                        .pending_manifests
                        .get(key)
                        .is_some_and(|current| Arc::ptr_eq(current, &pending))
                    {
                        cache.pending_manifests.remove(key);
                        if cache.generation == generation
                            && let Ok(value) = &result
                        {
                            // A synchronous typed reader might have populated
                            // the same key while the asynchronous read ran.
                            let value = cache
                                .structured_cache_mut(kind)
                                .entry(Arc::from(key))
                                .or_insert_with(|| Arc::new(value.clone()));
                            result = cached_manifest(value, key);
                        }
                    }
                }
                let callbacks =
                    std::mem::take(&mut *pending.lock().unwrap_or_else(PoisonError::into_inner));
                for callback in callbacks {
                    callback(result.clone());
                }
            }),
        );
    }

    fn load_string(&self, key: &str, cache: bool) -> Result<Arc<str>, AssetError> {
        if !cache {
            return decode(key, &self.inner.load(key)?);
        }
        let generation = {
            let cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(text) = cache.strings.get(key) {
                return Ok(text.clone());
            }
            cache.generation
        };
        let text = decode(key, &self.inner.load(key)?)?;
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        if cache.generation == generation {
            cache.strings.insert(key.to_owned(), text.clone());
        }
        Ok(text)
    }

    fn evict(&self, key: &str) {
        let removed = {
            let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
            cache.generation = cache.generation.wrapping_add(1);
            (
                cache.strings.remove(key),
                cache.structured.remove(key),
                cache.binary.remove(key),
                cache.pending_text.remove(key),
                cache.pending_binary.remove(key),
                cache.pending_manifests.remove(key),
            )
        };
        drop(removed);
        self.inner.evict(key);
    }

    fn clear(&self) {
        let removed = {
            let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
            let generation = cache.generation.wrapping_add(1);
            std::mem::replace(
                &mut *cache,
                CachedAssets {
                    generation,
                    ..CachedAssets::default()
                },
            )
        };
        drop(removed);
        self.inner.clear();
    }
}

fn cached_manifest(value: &ParsedAsset, key: &str) -> Result<AssetManifest, AssetError> {
    value
        .downcast_ref::<AssetManifest>()
        .cloned()
        .ok_or_else(|| AssetError::TypeMismatch {
            key: key.to_owned(),
        })
}

const fn manifest_kind(format: AssetManifestFormat) -> StructuredKind {
    match format {
        AssetManifestFormat::Binary => StructuredKind::Binary,
        AssetManifestFormat::WebJson => StructuredKind::Text,
    }
}
