//! Per-client shared pending and decoded network image variants.

#[cfg(not(target_arch = "wasm32"))]
use std::sync::Arc;
use std::{
    cell::RefCell,
    collections::HashMap,
    fmt,
    hash::{Hash, Hasher},
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

use incular_animation::scheduler::{Priority, schedule_task};
use lru::LruCache;
use smart_default::SmartDefault;

#[cfg(all(feature = "network", not(target_arch = "wasm32")))]
use crate::network_client::BuiltIn;
#[cfg(all(feature = "network", target_arch = "wasm32"))]
use crate::network_fetch::Cancel;
#[cfg(not(target_arch = "wasm32"))]
use crate::network_image::Cancel;
use crate::network_image::Limits;
use crate::stream::WeakImageStream;
use crate::{
    ImageCacheLimits, ImageConfiguration, ImageError, ImageFrameSubscription, ImageHandle,
    ImageProvider, ImageResizeOptions, ImageStream, NetworkImageRequest,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::{NetworkImageHttpClient, NetworkImageJob};

#[cfg(not(target_arch = "wasm32"))]
type SubmitJob = dyn Fn(NetworkImageJob) -> Result<(), ImageError>;

thread_local! {
    static SHARED: RefCell<Option<NetworkImageLoader>> = const { RefCell::new(None) };
}

/// Limits of the built-in downloads. Addresses often come from other people,
/// so the defaults bound what one picture and what all of them can cost.
///
/// ```no_run
/// use incular_image::{NetworkImageLoader, NetworkImageOptions};
///
/// // In `main`, before the application starts.
/// NetworkImageLoader::with_options(NetworkImageOptions {
///     disk_bytes: 512 * 1024 * 1024,
///     ..Default::default()
/// })
/// .make_shared();
/// ```
///
/// In a browser, `memory`, `max_download_bytes` and `max_decoded_bytes`
/// apply. The browser decides the rest, with its own disk cache.
#[derive(Clone, Debug, PartialEq, Eq, SmartDefault)]
pub struct NetworkImageOptions {
    /// How much decoded pictures may take while nothing shows them.
    pub memory: ImageCacheLimits,
    /// The largest file, 32 MiB by default. A longer download is cut off.
    #[default(32 * 1024 * 1024)]
    pub max_download_bytes: u64,
    /// The most memory for one decoded picture, at 4 bytes for each pixel.
    /// 128 MiB by default, or 33 megapixels. A larger picture is refused
    /// from its header, even when it would then be shown small. The limits
    /// of every decoder, [`MAX_DECODE_OUTPUT_BYTES`] among them, still hold.
    ///
    /// [`MAX_DECODE_OUTPUT_BYTES`]: crate::MAX_DECODE_OUTPUT_BYTES
    #[default(128 * 1024 * 1024)]
    pub max_decoded_bytes: u64,
    /// How much downloaded pictures may take on disk between launches,
    /// 128 MiB by default. Zero stores nothing.
    #[default(128 * 1024 * 1024)]
    pub disk_bytes: u64,
    /// Where to store them. By default in the system's cache directory for
    /// this application, by the name of its program on a computer.
    pub disk_directory: Option<PathBuf>,
    /// How many pictures download at the same time, 6 by default. One server
    /// gets at most half of them, so that a slow one does not hold up the
    /// others. Pictures that are on disk do not wait for downloads.
    #[default(6)]
    pub max_downloads: usize,
    /// How many redirects one picture may take, 5 by default.
    #[default(5)]
    pub max_redirects: u32,
    /// How long to wait for a connection, for an answer, and for more of a
    /// picture, 15 seconds by default. A whole download may take ten times
    /// as long, but is given up when it still brings less than a kilobyte a
    /// second after this time.
    #[default(Duration::from_secs(15))]
    pub timeout: Duration,
}

impl NetworkImageOptions {
    fn limits(&self) -> Limits {
        Limits {
            encoded_bytes: self.max_download_bytes,
            decoded_bytes: self.max_decoded_bytes,
        }
    }
}

/// How a loader gets its bytes.
enum Transport {
    #[cfg(not(target_arch = "wasm32"))]
    Blocking {
        client: Arc<dyn NetworkImageHttpClient>,
        submit: Box<SubmitJob>,
    },
    #[cfg(all(feature = "network", not(target_arch = "wasm32")))]
    BuiltIn(Arc<BuiltIn>),
    #[cfg(all(feature = "network", target_arch = "wasm32"))]
    Fetch,
    /// Built without the `network` feature.
    #[cfg(not(feature = "network"))]
    Missing,
}

/// No request starts in this build.
#[cfg(all(not(feature = "network"), target_arch = "wasm32"))]
#[derive(Clone)]
enum Cancel {}

#[cfg(all(not(feature = "network"), target_arch = "wasm32"))]
impl Cancel {
    fn cancel(&self) {
        match *self {}
    }
}

impl Transport {
    /// The client that stores responses, if there is one.
    #[cfg(not(target_arch = "wasm32"))]
    fn client(&self) -> Option<&dyn NetworkImageHttpClient> {
        match self {
            Self::Blocking { client, .. } => Some(client.as_ref()),
            #[cfg(feature = "network")]
            Self::BuiltIn(built_in) => Some(built_in.client()),
            #[cfg(not(feature = "network"))]
            Self::Missing => None,
        }
    }
}

#[cfg(all(feature = "network", not(target_arch = "wasm32")))]
fn built_in(options: &NetworkImageOptions) -> Transport {
    Transport::BuiltIn(Arc::new(BuiltIn::new(options)))
}

#[cfg(all(feature = "network", target_arch = "wasm32"))]
fn built_in(_: &NetworkImageOptions) -> Transport {
    Transport::Fetch
}

#[cfg(not(feature = "network"))]
fn built_in(_: &NetworkImageOptions) -> Transport {
    Transport::Missing
}

/// Hands a prepared request to its transport.
type Start = Box<dyn FnOnce()>;

#[cfg(not(feature = "network"))]
fn missing_transport() -> ImageError {
    ImageError::Provider(
        "This build cannot download images. Turn on the `network-images` feature of `incular`, \
         or give NetworkImageLoader::new a client."
            .into(),
    )
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct Variant {
    request: NetworkImageRequest,
    resize: Option<ImageResizeOptions>,
}

struct Pending {
    generation: u64,
    stream: ImageStream,
    cancel: Cancel,
    /// How many handles the loader itself has on the stream.
    own_holders: usize,
    _subscription: ImageFrameSubscription,
}

impl Pending {
    /// Whether nothing waits for it. Whoever else still has its stream, such
    /// as a precache, keeps it.
    fn is_unwanted(&self) -> bool {
        self.stream.live_listener_count() == 0 && self.stream.holders() <= self.own_holders
    }
}

struct Ready {
    stream: ImageStream,
    bytes: usize,
}

struct State {
    next_generation: u64,
    pending: HashMap<Variant, Pending>,
    /// Requests under way whose result will not be kept, by generation. They
    /// can still be cancelled.
    detached: HashMap<u64, (Variant, Pending)>,
    ready: LruCache<Variant, Ready>,
    retained_bytes: usize,
    live: HashMap<Variant, WeakImageStream>,
    live_sweep: usize,
}

struct Loader {
    transport: Transport,
    limits: Limits,
    cache_limits: ImageCacheLimits,
    state: RefCell<State>,
    #[cfg(debug_assertions)]
    debug_override: RefCell<Option<NetworkImageLoader>>,
}

/// Downloads that nothing can receive any more need not go on.
#[cfg(all(feature = "network", not(target_arch = "wasm32")))]
impl Drop for Loader {
    fn drop(&mut self) {
        if let Transport::BuiltIn(_) = &self.transport {
            let state = self.state.get_mut();
            let detached = state.detached.values().map(|(_, pending)| pending);
            for pending in state.pending.values().chain(detached) {
                pending.cancel.cancel();
            }
        }
    }
}

/// A UI-thread network image loader. [`Self::shared`] serves
/// [`NetworkImage::new`] and needs no set-up; [`Self::new`] takes the
/// application's own HTTP client and executor. Each loader isolates its cache (including pending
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
    /// The loader of this UI thread that [`NetworkImage::new`] uses: the
    /// one given to [`Self::make_shared`], or the built-in one with default
    /// [`NetworkImageOptions`]. It starts no thread and opens no connection
    /// before the first picture.
    #[must_use]
    pub fn shared() -> Self {
        SHARED.with(|shared| {
            shared
                .borrow_mut()
                .get_or_insert_with(|| Self::with_options(NetworkImageOptions::default()))
                .clone()
        })
    }

    /// Makes this the [`Self::shared`] loader. Call it before the
    /// application builds: pictures already on screen keep their loader
    /// until they are built again.
    pub fn make_shared(self) {
        let previous = SHARED.replace(Some(self));
        drop(previous);
    }

    /// The built-in loader with these limits, on every platform. Its
    /// requests fail with an explanation in a build without the `network`
    /// feature (`network-images` in `incular`).
    #[must_use]
    pub fn with_options(options: NetworkImageOptions) -> Self {
        Self::with_transport(built_in(&options), options.limits(), options.memory)
    }

    /// A loader over the application's own client, whose jobs `submit` hands
    /// to background threads.
    #[cfg(not(target_arch = "wasm32"))]
    #[must_use]
    pub fn new(
        client: Arc<dyn NetworkImageHttpClient>,
        submit: impl Fn(NetworkImageJob) -> Result<(), ImageError> + 'static,
    ) -> Self {
        Self::with_limits(client, submit, ImageCacheLimits::default())
    }

    /// The limits apply to decoded cache admission, not to pending work or
    /// decoding. The supplied executor may impose its own work queue bounds.
    #[cfg(not(target_arch = "wasm32"))]
    #[must_use]
    pub fn with_limits(
        client: Arc<dyn NetworkImageHttpClient>,
        submit: impl Fn(NetworkImageJob) -> Result<(), ImageError> + 'static,
        limits: ImageCacheLimits,
    ) -> Self {
        let transport = Transport::Blocking {
            client,
            submit: Box::new(submit),
        };
        Self::with_transport(transport, Limits::default(), limits)
    }

    fn with_transport(
        transport: Transport,
        limits: Limits,
        cache_limits: ImageCacheLimits,
    ) -> Self {
        Self(Rc::new(Loader {
            transport,
            limits,
            cache_limits,
            #[cfg(debug_assertions)]
            debug_override: RefCell::new(None),
            state: RefCell::new(State {
                next_generation: 0,
                pending: HashMap::new(),
                detached: HashMap::new(),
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
    pub fn image(&self, request: impl Into<NetworkImageRequest>) -> NetworkImage {
        NetworkImage {
            loader: self.clone(),
            request: request.into(),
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
            let pending = std::mem::take(&mut state.pending);
            state.detach(pending);
            (
                std::mem::replace(&mut state.ready, LruCache::unbounded()),
                std::mem::take(&mut state.live),
            )
        };
        drop(detached);
    }

    /// Forgets one picture in every size, in memory and in the client's own
    /// store, so that the next widget to show it downloads it again. What is
    /// on screen stays. A browser's own cache is not affected.
    pub fn evict(&self, request: &NetworkImageRequest) {
        let detached = {
            let mut state = self.0.state.borrow_mut();
            let pending: Vec<_> = state
                .pending
                .extract_if(|key, _| key.request == *request)
                .collect();
            state.detach(pending);
            let keys: Vec<_> = state
                .ready
                .iter()
                .filter(|(key, _)| key.request == *request)
                .map(|(key, _)| key.clone())
                .collect();
            let ready: Vec<_> = keys.iter().filter_map(|key| state.ready.pop(key)).collect();
            state.retained_bytes -= ready.iter().map(|entry| entry.bytes).sum::<usize>();
            state.live.retain(|key, _| key.request != *request);
            ready
        };
        drop(detached);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(client) = self.0.transport.client() {
            client.evict(request);
        }
    }

    /// Forgets every picture, in memory and in the client's own store. Use it
    /// when a user signs out.
    ///
    /// Requests with headers, which can hold the user's credentials, are
    /// cancelled, and their images fail. Other downloads, also those that
    /// still wait for their turn, go on for the widgets that show them, but
    /// are not stored. The files are deleted
    /// before this returns. A browser's own cache is not affected.
    pub fn clear_stored(&self) {
        self.clear();
        // Also what an earlier `clear` or `evict` detached.
        let cancelled: Vec<_> = {
            let state = self.0.state.borrow();
            let private = |key: &Variant| key.request.headers().is_some_and(|all| !all.is_empty());
            let detached = state.detached.values();
            detached
                .filter(|(key, pending)| private(key) || pending.is_unwanted())
                .map(|(_, pending)| pending.cancel.clone())
                .collect()
        };
        for cancel in cancelled {
            cancel.cancel();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(client) = self.0.transport.client() {
            client.clear();
        }
    }

    /// Releases the decoded pictures of the [`Self::shared`] loader that
    /// nothing shows. Downloads go on. The runtime calls this when the
    /// system runs out of memory.
    pub fn release_shared_memory() {
        let shared = SHARED.with(|shared| shared.borrow().clone());
        let Some(shared) = shared else { return };
        let ready = {
            let mut state = shared.0.state.borrow_mut();
            state.retained_bytes = 0;
            std::mem::replace(&mut state.ready, LruCache::unbounded())
        };
        drop(ready);
    }

    /// The loading stream of a request, and what cancels and starts it. The
    /// caller first registers the stream, because the work may end at any
    /// time.
    fn prepare(&self, key: &Variant) -> Result<(ImageStream, Cancel, Start), ImageError> {
        match &self.0.transport {
            #[cfg(not(target_arch = "wasm32"))]
            Transport::Blocking { client, .. } => {
                let client = client.clone();
                let (stream, worker, cancel) =
                    key.request.prepare_resolution(key.resize, self.0.limits);
                let loader = self.clone();
                let start = move || {
                    if let Transport::Blocking { submit, .. } = &loader.0.transport {
                        worker.submit(client, submit);
                    }
                };
                Ok((stream, cancel, Box::new(start)))
            }
            #[cfg(all(feature = "network", not(target_arch = "wasm32")))]
            Transport::BuiltIn(built_in) => {
                let built_in = built_in.clone();
                let (stream, worker, cancel) =
                    key.request.prepare_resolution(key.resize, self.0.limits);
                Ok((stream, cancel, Box::new(move || built_in.start(worker))))
            }
            #[cfg(all(feature = "network", target_arch = "wasm32"))]
            Transport::Fetch => {
                // This only queues work for a later turn.
                let (stream, cancel) =
                    crate::network_fetch::start(key.request.clone(), key.resize, self.0.limits);
                Ok((stream, cancel, Box::new(|| {})))
            }
            #[cfg(not(feature = "network"))]
            Transport::Missing => {
                // Browsers without the feature have no other transport.
                let _ = (key, self.0.limits);
                Err(missing_transport())
            }
        }
    }

    /// Cancels a download once every widget that waited for it is gone.
    fn cancel_unwanted(&self, key: &Variant, generation: u64) {
        let pending = {
            let mut state = self.0.state.borrow_mut();
            state
                .under_way(key, generation)
                .is_some_and(Pending::is_unwanted)
                .then(|| state.end(key, generation))
                .flatten()
        };
        if let Some(pending) = &pending {
            pending.cancel.cancel();
        }
        drop(pending);
    }

    /// Loads on this thread, which must not be the UI thread.
    fn load_now(
        &self,
        request: &NetworkImageRequest,
        resize: Option<ImageResizeOptions>,
    ) -> Result<ImageHandle, ImageError> {
        match &self.0.transport {
            #[cfg(not(target_arch = "wasm32"))]
            Transport::Blocking { client, .. } => {
                request.load_events(client.as_ref(), resize, self.0.limits, |_| Ok(()))
            }
            #[cfg(all(feature = "network", not(target_arch = "wasm32")))]
            Transport::BuiltIn(built_in) => {
                request.load_events(built_in.client(), resize, self.0.limits, |_| Ok(()))
            }
            #[cfg(all(feature = "network", target_arch = "wasm32"))]
            Transport::Fetch => {
                let _ = (request, resize);
                Err(ImageError::Provider(
                    "a browser loads network images only in the background; resolve the provider \
                     instead"
                        .into(),
                ))
            }
            #[cfg(not(feature = "network"))]
            Transport::Missing => {
                let _ = (request, resize);
                Err(missing_transport())
            }
        }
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
        let (stream, cancel, start) = match self.prepare(&key) {
            Ok(prepared) => prepared,
            Err(error) => return ImageStream::failed(error).with_debug_label(key.request.uri()),
        };
        let generation = {
            let mut state = self.0.state.borrow_mut();
            state.live.remove(&key);
            state.next_generation = state
                .next_generation
                .checked_add(1)
                .expect("network image generations exhausted");
            state.next_generation
        };
        let loader = Rc::downgrade(&self.0);
        let observed_key = key.clone();
        let subscription = stream.listen_frame(move |result, _| {
            let Some(loader) = loader.upgrade() else {
                return;
            };
            let (pending, evicted) = {
                let mut state = loader.state.borrow_mut();
                let kept = !state.detached.contains_key(&generation);
                let Some(pending) = state.end(&observed_key, generation) else {
                    return;
                };
                let image = result.ok().filter(|_| kept);
                let evicted = image.map_or_else(Vec::new, |image| {
                    state.remember_live(&observed_key, &pending.stream);
                    state.admit(
                        loader.cache_limits,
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
        stream.on_abandoned({
            let loader = Rc::downgrade(&self.0);
            let key = key.clone();
            move || {
                let Some(loader) = loader.upgrade().map(Self) else {
                    return;
                };
                let under_way = |state: &State| state.under_way(&key, generation).is_some();
                if !under_way(&loader.0.state.borrow()) {
                    return;
                }
                // The widget still drops its own handle, or another one takes
                // its place in this frame.
                let key = key.clone();
                drop(schedule_task(
                    move || loader.cancel_unwanted(&key, generation),
                    Priority::ANIMATION,
                ));
            }
        });
        let kept = stream.clone();
        let previous = self.0.state.borrow_mut().pending.insert(
            key,
            Pending {
                generation,
                // All but the one that is returned.
                own_holders: stream.holders() - 1,
                stream: kept,
                cancel,
                _subscription: subscription,
            },
        );
        debug_assert!(previous.is_none(), "one pending generation per variant");
        start();
        stream
    }
}

impl State {
    /// A request that has not ended, whether or not its result is kept.
    fn under_way(&self, key: &Variant, generation: u64) -> Option<&Pending> {
        self.pending
            .get(key)
            .filter(|pending| pending.generation == generation)
            .or_else(|| Some(&self.detached.get(&generation)?.1))
    }

    /// Takes out what [`Self::under_way`] finds. Drop it outside the borrow.
    fn end(&mut self, key: &Variant, generation: u64) -> Option<Pending> {
        if let Some((_, pending)) = self.detached.remove(&generation) {
            return Some(pending);
        }
        self.under_way(key, generation)?;
        self.pending.remove(key)
    }

    fn detach(&mut self, pending: impl IntoIterator<Item = (Variant, Pending)>) {
        let entries = pending.into_iter();
        self.detached
            .extend(entries.map(|entry| (entry.1.generation, entry)));
    }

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

/// An image provider for a web address. Equal URL, scale and headers within
/// a loader reuse its stream. Distinct loaders do not share cached responses;
/// use a shared loader to deduplicate provider requests.
#[derive(Clone)]
pub struct NetworkImage {
    loader: NetworkImageLoader,
    request: NetworkImageRequest,
}

impl NetworkImage {
    /// The picture at an address, or of a whole [`NetworkImageRequest`],
    /// through the [`NetworkImageLoader::shared`] loader.
    #[must_use]
    pub fn new(request: impl Into<NetworkImageRequest>) -> Self {
        NetworkImageLoader::shared().image(request)
    }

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
        self.loader.active().load_now(&self.request, None)
    }

    fn load_resized(
        &self,
        config: &ImageConfiguration,
        options: ImageResizeOptions,
    ) -> Result<ImageHandle, ImageError> {
        self.loader
            .active()
            .load_now(&self.request, Some(options.physical(config)))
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
