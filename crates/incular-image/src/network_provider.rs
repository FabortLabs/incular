//! Per-client shared pending and decoded network image variants.

use std::{
    cell::RefCell,
    collections::HashMap,
    fmt,
    hash::{Hash, Hasher},
    rc::Rc,
    sync::Arc,
};

use lru::LruCache;

use crate::stream::WeakImageStream;
use crate::{
    ImageCacheLimits, ImageConfiguration, ImageError, ImageFrameSubscription, ImageHandle,
    ImageProvider, ImageResizeOptions, ImageStream, NetworkImageHttpClient, NetworkImageJob,
    NetworkImageRequest,
};

type SubmitJob = dyn Fn(NetworkImageJob) -> Result<(), ImageError>;

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct Variant {
    request: NetworkImageRequest,
    resize: Option<ImageResizeOptions>,
}

struct Pending {
    generation: u64,
    stream: ImageStream,
    _subscription: ImageFrameSubscription,
}

struct Ready {
    stream: ImageStream,
    bytes: usize,
}

struct State {
    next_generation: u64,
    pending: HashMap<Variant, Pending>,
    ready: LruCache<Variant, Ready>,
    retained_bytes: usize,
    live: HashMap<Variant, WeakImageStream>,
    live_sweep: usize,
}

struct Loader {
    client: Arc<dyn NetworkImageHttpClient>,
    submit: Box<SubmitJob>,
    limits: ImageCacheLimits,
    state: RefCell<State>,
    #[cfg(debug_assertions)]
    debug_override: RefCell<Option<NetworkImageLoader>>,
}

/// A UI-thread network image loader. The caller supplies a client and its
/// background executor. Each loader isolates its cache (including pending
/// variants) from other clients, so credentials and equivalent-looking URLs
/// are never accidentally shared across application transport contexts.
#[derive(Clone)]
pub struct NetworkImageLoader(Rc<Loader>);

#[cfg(debug_assertions)]
struct RestoreDebugLoader<'a> {
    slot: &'a RefCell<Option<NetworkImageLoader>>,
    previous: Option<NetworkImageLoader>,
}

#[cfg(debug_assertions)]
impl Drop for RestoreDebugLoader<'_> {
    fn drop(&mut self) {
        let outgoing = self.slot.replace(self.previous.take());
        drop(outgoing);
    }
}

impl NetworkImageLoader {
    #[must_use]
    pub fn new(
        client: Arc<dyn NetworkImageHttpClient>,
        submit: impl Fn(NetworkImageJob) -> Result<(), ImageError> + 'static,
    ) -> Self {
        Self::with_limits(client, submit, ImageCacheLimits::default())
    }

    /// The limits apply to decoded cache admission, not to pending work or
    /// decoding. The supplied executor may impose its own work queue bounds.
    #[must_use]
    pub fn with_limits(
        client: Arc<dyn NetworkImageHttpClient>,
        submit: impl Fn(NetworkImageJob) -> Result<(), ImageError> + 'static,
        limits: ImageCacheLimits,
    ) -> Self {
        Self(Rc::new(Loader {
            client,
            submit: Box::new(submit),
            limits,
            #[cfg(debug_assertions)]
            debug_override: RefCell::new(None),
            state: RefCell::new(State {
                next_generation: 0,
                pending: HashMap::new(),
                ready: LruCache::unbounded(),
                retained_bytes: 0,
                live: HashMap::new(),
                live_sweep: 32,
            }),
        }))
    }

    /// Creates a cheap provider descriptor. No request is made until load
    /// or resolution.
    #[must_use]
    pub fn image(&self, request: NetworkImageRequest) -> NetworkImage {
        NetworkImage {
            loader: self.clone(),
            request,
        }
    }

    /// Uses `replacement` for new resolutions through this loader inside
    /// `resolve`, in debug builds only. The replacement keeps its own cache
    /// and executor. Already-started requests are unchanged, and nested
    /// scopes restore the previous loader even if the callback unwinds.
    pub fn with_debug_loader<R>(&self, replacement: &Self, resolve: impl FnOnce() -> R) -> R {
        #[cfg(debug_assertions)]
        let _restore = RestoreDebugLoader {
            slot: &self.0.debug_override,
            previous: self.0.debug_override.replace(Some(replacement.clone())),
        };
        #[cfg(not(debug_assertions))]
        let _ = replacement;
        resolve()
    }

    fn active(&self) -> Self {
        #[cfg(debug_assertions)]
        if let Some(replacement) = self.0.debug_override.borrow().as_ref() {
            return replacement.clone();
        }
        self.clone()
    }

    #[must_use]
    pub fn pending_image_count(&self) -> usize {
        self.0.state.borrow().pending.len()
    }

    /// Number of retained decoded variants and their decoded byte count.
    #[must_use]
    pub fn retained(&self) -> (usize, usize) {
        let state = self.0.state.borrow();
        (state.ready.len(), state.retained_bytes)
    }

    /// Distinct variants with an active image-stream listener. A listener
    /// can keep a decoded frame live even after LRU eviction.
    #[must_use]
    pub fn live_image_count(&self) -> usize {
        let state = self.0.state.borrow();
        state
            .pending
            .values()
            .filter(|pending| pending.stream.has_live_image_observers())
            .count()
            + state
                .live
                .values()
                .filter_map(WeakImageStream::upgrade)
                .filter(ImageStream::has_live_image_observers)
                .count()
    }

    /// Whether the unresized request is in flight or decoded in this loader.
    #[must_use]
    pub fn contains_request(&self, request: &NetworkImageRequest) -> bool {
        let key = Variant {
            request: request.clone(),
            resize: None,
        };
        let state = self.0.state.borrow();
        state.pending.contains_key(&key) || state.ready.contains(&key)
    }

    /// Detaches existing pending work and discards retained entries.
    /// Consumers that already obtained a stream may still receive its
    /// result; late completion cannot repopulate a cleared cache.
    pub fn clear(&self) {
        let detached = {
            let mut state = self.0.state.borrow_mut();
            state.retained_bytes = 0;
            state.live_sweep = 32;
            (
                std::mem::take(&mut state.pending),
                std::mem::replace(&mut state.ready, LruCache::unbounded()),
                std::mem::take(&mut state.live),
            )
        };
        drop(detached);
    }

    fn lookup(&self, key: &Variant) -> Option<ImageStream> {
        let mut state = self.0.state.borrow_mut();
        if let Some(pending) = state.pending.get(key) {
            return Some(pending.stream.clone());
        }
        if let Some(cached) = state.ready.get(key) {
            return Some(cached.stream.clone());
        }
        if let Some(live) = state.live.get(key).and_then(WeakImageStream::upgrade)
            && live.has_live_image_observers()
        {
            return Some(live.with_debug_label(key.request.uri()));
        }
        None
    }

    fn resolve_variant(&self, key: Variant) -> ImageStream {
        if let Some(cached) = self.lookup(&key) {
            return cached;
        }
        let generation = {
            let mut state = self.0.state.borrow_mut();
            state.live.remove(&key);
            state.next_generation = state
                .next_generation
                .checked_add(1)
                .expect("network image generations exhausted");
            state.next_generation
        };
        let (stream, job) = key
            .request
            .prepare_resolution(self.0.client.clone(), key.resize);

        let loader = Rc::downgrade(&self.0);
        let observed_key = key.clone();
        let subscription = stream.listen_frame(move |result, _| {
            let Some(loader) = loader.upgrade() else {
                return;
            };
            let (pending, evicted) = {
                let mut state = loader.state.borrow_mut();
                if state
                    .pending
                    .get(&observed_key)
                    .is_none_or(|pending| pending.generation != generation)
                {
                    return;
                }
                let pending = state
                    .pending
                    .remove(&observed_key)
                    .expect("observed generation exists");
                let evicted = result.ok().map_or_else(Vec::new, |image| {
                    state.remember_live(&observed_key, &pending.stream);
                    state.admit(
                        loader.limits,
                        observed_key.clone(),
                        pending.stream.clone(),
                        image.decoded().byte_len(),
                    )
                });
                (pending, evicted)
            };
            // A failed request is already gone before the consumer learns
            // about the error. Drop subscriptions and streams outside the
            // cache borrow so their destructors may use the loader.
            drop((pending, evicted));
        });
        let previous = self.0.state.borrow_mut().pending.insert(
            key,
            Pending {
                generation,
                stream: stream.clone(),
                _subscription: subscription,
            },
        );
        debug_assert!(previous.is_none(), "one pending generation per variant");
        job.submit(|job| (self.0.submit)(job));
        stream
    }
}

impl State {
    fn remember_live(&mut self, key: &Variant, stream: &ImageStream) {
        if self.live.len() >= self.live_sweep {
            self.live.retain(|_, stream| stream.is_live());
            self.live_sweep = self.live.len().saturating_mul(2).max(32);
        }
        self.live.insert(key.clone(), stream.downgrade());
    }

    fn admit(
        &mut self,
        limits: ImageCacheLimits,
        key: Variant,
        stream: ImageStream,
        bytes: usize,
    ) -> Vec<Ready> {
        let mut evicted = Vec::new();
        if limits.max_entries == 0 || limits.max_bytes == 0 || bytes > limits.max_bytes {
            return evicted;
        }
        while self.ready.len() >= limits.max_entries
            || self.retained_bytes > limits.max_bytes - bytes
        {
            let (_, entry) = self.ready.pop_lru().expect("budget exceeds zero entries");
            self.retained_bytes -= entry.bytes;
            evicted.push(entry);
        }
        self.retained_bytes += bytes;
        let previous = self.ready.put(key, Ready { stream, bytes });
        debug_assert!(previous.is_none(), "one pending generation per variant");
        evicted
    }
}

/// A native application-transport image provider. Equal URL, scale and
/// headers within a loader reuse its stream. Distinct loaders do not share
/// cached responses; use a shared loader to deduplicate provider requests.
#[derive(Clone)]
pub struct NetworkImage {
    loader: NetworkImageLoader,
    request: NetworkImageRequest,
}

impl NetworkImage {
    #[must_use]
    pub fn request(&self) -> &NetworkImageRequest {
        &self.request
    }

    fn variant(&self, resize: Option<ImageResizeOptions>) -> Variant {
        Variant {
            request: self.request.clone(),
            resize,
        }
    }
}

impl fmt::Display for NetworkImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Do not print arbitrary user-supplied header names or values: both
        // may contain credentials, cookies or personal data.
        let headers = match self.request.headers() {
            None => "null",
            Some(headers) if headers.is_empty() => "{}",
            Some(_) => "<redacted>",
        };
        write!(
            f,
            "NetworkImage(\"{}\", scale: {}, webHtmlElementStrategy: never, headers: {headers})",
            self.request.uri(),
            crate::ProviderScale(self.request.scale()),
        )
    }
}

impl fmt::Debug for NetworkImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NetworkImage")
            .field("request", &self.request)
            .finish()
    }
}

impl PartialEq for NetworkImage {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.loader.0, &other.loader.0) && self.request == other.request
    }
}

impl Eq for NetworkImage {}

impl ImageProvider for NetworkImage {
    fn configuration_key_eq(&self, _: &ImageConfiguration, _: &ImageConfiguration) -> bool {
        true
    }

    fn load(&self) -> Result<ImageHandle, ImageError> {
        self.request
            .load(self.loader.active().0.client.as_ref(), |_| {})
    }

    fn load_resized(
        &self,
        config: &ImageConfiguration,
        options: ImageResizeOptions,
    ) -> Result<ImageHandle, ImageError> {
        self.request.load_events(
            self.loader.active().0.client.as_ref(),
            Some(options.physical(config)),
            |_| Ok(()),
        )
    }

    fn hash_identity(&self, state: &mut impl Hasher) {
        Rc::as_ptr(&self.loader.0).hash(state);
        self.request.hash(state);
    }

    fn resolve(&self, _: &ImageConfiguration) -> ImageStream {
        self.loader.active().resolve_variant(self.variant(None))
    }

    fn resolve_cached(
        &self,
        configuration: &ImageConfiguration,
        resize: Option<ImageResizeOptions>,
    ) -> Option<ImageStream> {
        self.loader
            .active()
            .lookup(&self.variant(resize.map(|options| options.physical(configuration))))
    }

    fn resolve_resized(
        &self,
        configuration: &ImageConfiguration,
        options: ImageResizeOptions,
    ) -> ImageStream {
        self.loader
            .active()
            .resolve_variant(self.variant(Some(options.physical(configuration))))
    }
}
