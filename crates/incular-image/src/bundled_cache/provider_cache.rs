//! Custom provider keys on the bounded decoded cache and pending-job lifecycle.

use std::{
    any::Any,
    fmt,
    hash::{Hash, Hasher},
    marker::PhantomData,
    rc::Rc,
};

use super::*;

trait KeyValue: Send + Sync {
    fn as_any(&self) -> &dyn Any;
    fn equals(&self, other: &dyn KeyValue) -> bool;
    fn write_hash(&self, state: &mut dyn Hasher);
}

impl<K: Eq + Hash + Send + Sync + 'static> KeyValue for K {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn equals(&self, other: &dyn KeyValue) -> bool {
        other.as_any().downcast_ref::<K>() == Some(self)
    }

    fn write_hash(&self, mut state: &mut dyn Hasher) {
        self.hash(&mut state);
    }
}

#[derive(Clone)]
pub(super) struct ProviderKey(Arc<dyn KeyValue>);

impl PartialEq for ProviderKey {
    fn eq(&self, other: &Self) -> bool {
        self.0.equals(other.0.as_ref())
    }
}

impl Eq for ProviderKey {}

impl Hash for ProviderKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.as_any().type_id().hash(state);
        self.0.write_hash(state);
    }
}

impl fmt::Debug for ProviderKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProviderKey").finish_non_exhaustive()
    }
}

struct ProviderCompletion(Option<ImageLoadCallback>);

impl ProviderCompletion {
    fn finish(mut self, result: Result<ImageHandle, ImageError>) {
        if let Some(done) = self.0.take() {
            done(result);
        }
    }
}

impl Drop for ProviderCompletion {
    fn drop(&mut self) {
        if let Some(done) = self.0.take() {
            done(Err(ImageError::Provider(
                "custom image loader abandoned its completion".into(),
            )));
        }
    }
}

/// A UI-thread cache for application-defined provider keys. Ready images
/// share the decoded cache's byte and entry limits; pending jobs share one
/// loader without occupying the decoded pixel budget.
///
/// Key equality and hashing must be stable and may not reenter the cache.
/// Loaders run outside the cache lock. Completion may be reported from
/// another thread while listeners and eviction stay on the initiating UI thread.
pub struct ProviderImageCache<K> {
    core: BundleImageCache,
    ui_owner: Rc<()>,
    _key: PhantomData<fn() -> K>,
}

impl<K> Clone for ProviderImageCache<K> {
    fn clone(&self) -> Self {
        Self {
            core: self.core.clone(),
            ui_owner: self.ui_owner.clone(),
            _key: PhantomData,
        }
    }
}

impl<K> Default for ProviderImageCache<K> {
    fn default() -> Self {
        Self::with_limits(ImageCacheLimits::default())
    }
}

impl<K> ProviderImageCache<K> {
    #[must_use]
    pub fn with_limits(limits: ImageCacheLimits) -> Self {
        Self {
            core: BundleImageCache::with_limits(limits),
            ui_owner: Rc::new(()),
            _key: PhantomData,
        }
    }

    /// Changes the decoded image limits and immediately trims retained pixels.
    pub fn set_limits(&self, limits: ImageCacheLimits) {
        self.core.set_limits(limits);
    }

    /// The number and bytes of retained decoded images.
    #[must_use]
    pub fn retained(&self) -> (usize, usize) {
        self.core.retained()
    }

    /// Detaches pending and ready entries, without canceling observers.
    pub fn clear(&self) {
        self.core.clear();
    }
}

impl<K> Drop for ProviderImageCache<K> {
    fn drop(&mut self) {
        if Rc::strong_count(&self.ui_owner) == 1 {
            live_streams::clear(&self.core);
        }
    }
}

impl<K: Clone + Eq + Hash + Send + Sync + 'static> ProviderImageCache<K> {
    fn key(value: K) -> BundleDecodeKey {
        BundleDecodeKey {
            source: DecodeSource::Provider(ProviderKey(Arc::new(value))),
            resize: None,
        }
    }

    /// Resolves an existing stream or starts the supplied loader on a miss.
    /// No loader is called for retained pixels or a pending source. An
    /// error reported after the loader returns remains pending until it is
    /// evicted or cleared. An error reported before the loader returns is
    /// retryable immediately. Dropping a completion callback reports an error
    /// instead of leaving listeners waiting forever.
    #[must_use]
    pub fn resolve(&self, key: K, load: impl FnOnce(ImageLoadCallback)) -> ImageStream {
        let key = Self::key(key);
        self.core.resolve_cached_key(&key).unwrap_or_else(|| {
            self.core.start_stream_with_loader(key, |_, done| {
                let guard = ProviderCompletion(Some(done));
                load(Box::new(move |result| guard.finish(result)));
            })
        })
    }

    /// The pending, retained, and live-observer states of this provider key.
    #[must_use]
    pub fn status(&self, key: &K) -> BundleImageCacheStatus {
        self.core.status_for_decode_key(&Self::key(key.clone()))
    }

    /// Resolves a provider key then checks the cache without starting a load
    /// or changing eviction order. Key failures reach the caller's reporting
    /// hook exactly once and yield no status.
    pub async fn obtain_status_on_error(
        &self,
        key: impl Future<Output = Result<K, ImageError>>,
        report: impl FnOnce(ImageError),
    ) -> Option<BundleImageCacheStatus> {
        status_or_report(key.await.map(|key| self.status(&key)), report)
    }

    /// Evicts the current lookup entry, not the stream held by listeners.
    pub fn evict(&self, key: &K) -> bool {
        self.core.evict_decode_key(Self::key(key.clone()), true)
    }
}
