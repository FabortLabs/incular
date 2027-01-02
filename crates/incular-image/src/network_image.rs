//! Transport-neutral reading and decoding for HTTP image responses.

use std::collections::BTreeMap;
#[cfg(not(target_arch = "wasm32"))]
use std::{
    future::poll_fn,
    sync::{
        Arc, Condvar, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    task::Poll,
    thread::ThreadId,
};

#[cfg(not(target_arch = "wasm32"))]
use incular_animation::scheduler::{Priority, schedule_async_task};

#[cfg(not(target_arch = "wasm32"))]
use crate::ImageStream;
use crate::{
    ImageChunkEvent, ImageError, ImageHandle, ImageResizeOptions, ImageSource,
    MAX_DECODE_OUTPUT_BYTES, finite_positive_or_one,
};

/// Maximum encoded response body accumulated for an image. Decoded output
/// also passes the image decoder's independent allocation checks.
pub const MAX_NETWORK_IMAGE_ENCODED_BYTES: u64 = 64 * 1024 * 1024;

/// What one response may cost, before anything trusts its contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Limits {
    pub(crate) encoded_bytes: u64,
    pub(crate) decoded_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            encoded_bytes: MAX_NETWORK_IMAGE_ENCODED_BYTES,
            decoded_bytes: MAX_DECODE_OUTPUT_BYTES,
        }
    }
}

/// Decoded bytes that downloads are being decoded into right now, in the
/// whole process.
#[cfg(not(target_arch = "wasm32"))]
static DECODING: (Mutex<u64>, Condvar) = (Mutex::new(0), Condvar::new());

/// A share of [`MAX_DECODE_OUTPUT_BYTES`]. Several large pictures that
/// arrive together are so decoded one after the other, instead of adding up
/// to more memory than a phone has.
#[cfg(not(target_arch = "wasm32"))]
struct DecodeShare(u64);

#[cfg(not(target_arch = "wasm32"))]
impl DecodeShare {
    fn wait_for(bytes: u64) -> Self {
        let (used, released) = &DECODING;
        let used = used.lock().unwrap_or_else(PoisonError::into_inner);
        // The first one always fits, whatever its size.
        let mut used = released
            .wait_while(used, |used| {
                *used > 0 && used.saturating_add(bytes) > MAX_DECODE_OUTPUT_BYTES
            })
            .unwrap_or_else(PoisonError::into_inner);
        *used = used.saturating_add(bytes);
        Self(bytes)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for DecodeShare {
    fn drop(&mut self) {
        let (used, released) = &DECODING;
        let mut used = used.lock().unwrap_or_else(PoisonError::into_inner);
        *used = used.saturating_sub(self.0);
        drop(used);
        released.notify_all();
    }
}

/// Decodes a whole response body within `limits`.
pub(crate) fn decode(
    bytes: &[u8],
    request: &NetworkImageRequest,
    resize: Option<ImageResizeOptions>,
    limits: Limits,
) -> Result<ImageHandle, ImageError> {
    // Only the header is read here. A body without a readable one fails in
    // the decoder, which says why.
    let decoded_bytes = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()
        .and_then(|reader| reader.into_dimensions().ok())
        .map_or(0, |(width, height)| {
            (u64::from(width) * u64::from(height)).saturating_mul(4)
        });
    if decoded_bytes > limits.decoded_bytes {
        return Err(ImageError::NetworkImageTooLarge {
            uri: request.uri.clone(),
            bytes: decoded_bytes,
            limit: limits.decoded_bytes,
        });
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _share = DecodeShare::wait_for(decoded_bytes);
    let mut image =
        ImageHandle::decode_variant(bytes, ImageSource::Network(request.uri.clone()), resize)?;
    image.set_decoded_scale(request.scale());
    Ok(image)
}

/// Blocking HTTP work submitted to the application's background executor.
pub type NetworkImageJob = Box<dyn FnOnce() + Send>;

#[cfg(not(target_arch = "wasm32"))]
const PROGRESS_BATCH: usize = 16;

#[cfg(not(target_arch = "wasm32"))]
enum Delivery {
    Progress(ImageChunkEvent),
    Finished(Result<ImageHandle, ImageError>),
}

/// Tells a request under way that nobody waits for it any more.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Default)]
pub(crate) struct Cancel(Arc<AtomicBool>);

#[cfg(not(target_arch = "wasm32"))]
impl Cancel {
    pub(crate) fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    fn check(&self) -> Result<(), ImageError> {
        if self.0.load(Ordering::Acquire) {
            return Err(ImageError::Io("the download was cancelled".into()));
        }
        Ok(())
    }
}

/// One request on its way through background threads. Dropping it fails the
/// image.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct Worker {
    request: NetworkImageRequest,
    resize: Option<ImageResizeOptions>,
    limits: Limits,
    /// The UI thread.
    owner: ThreadId,
    cancel: Cancel,
    send: tokio::sync::mpsc::Sender<Delivery>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Worker {
    /// Hands the whole request to an application's executor.
    pub(crate) fn submit(
        self,
        client: Arc<dyn NetworkImageHttpClient>,
        submit: impl FnOnce(NetworkImageJob) -> Result<(), ImageError>,
    ) {
        let errors = self.send.clone();
        if let Err(error) = submit(Box::new(move || self.run(client.as_ref()))) {
            let _ = errors.try_send(Delivery::Finished(Err(error)));
        }
    }

    /// Loads the image and delivers it.
    pub(crate) fn run(self, client: &dyn NetworkImageHttpClient) {
        if std::thread::current().id() == self.owner {
            // An inline executor cannot await consumer capacity while
            // on the very thread that owns the consumer.
            let _ = self.send.try_send(Delivery::Finished(Err(ImageError::Io(
                "network image executor must run on a background thread".into(),
            ))));
            return;
        }
        let result = self.cancel.check().and_then(|()| {
            self.request
                .load_events(client, self.resize, self.limits, |event| self.report(event))
        });
        let _ = self.send.blocking_send(Delivery::Finished(result));
    }

    /// Delivers the image from a response that `client` had stored. Returns
    /// the worker when it was no usable image after all.
    #[cfg(feature = "network")]
    pub(crate) fn finish_with(
        self,
        response: NetworkImageResponse,
        client: &dyn NetworkImageHttpClient,
    ) -> Option<Self> {
        let image = self
            .request
            .receive(response, self.resize, self.limits, &mut |event| {
                self.report(event)
            });
        match image {
            Ok(image) => {
                let _ = self.send.blocking_send(Delivery::Finished(Ok(image)));
                None
            }
            Err(error) => {
                if is_no_picture(&error) {
                    client.evict(&self.request);
                }
                Some(self)
            }
        }
    }

    #[cfg(feature = "network")]
    pub(crate) fn request(&self) -> &NetworkImageRequest {
        &self.request
    }

    fn report(&self, event: ImageChunkEvent) -> Result<(), ImageError> {
        self.cancel.check()?;
        self.send
            .blocking_send(Delivery::Progress(event))
            .map_err(|_| ImageError::Io("network image progress consumer stopped".into()))
    }
}

/// An image request's resolved URI, optional headers and decoded pixel scale.
/// Header order does not affect request identity; absent and explicitly empty
/// headers are distinct, as in Flutter.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct NetworkImageRequest {
    uri: String,
    headers: Option<BTreeMap<String, String>>,
    scale_bits: u64,
}

impl std::fmt::Debug for NetworkImageRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Arbitrary headers such as Authorization and Cookie can be private.
        f.debug_struct("NetworkImageRequest")
            .field("uri", &self.uri)
            .field("header_count", &self.headers.as_ref().map(BTreeMap::len))
            .field("scale", &self.scale())
            .finish()
    }
}

impl From<&str> for NetworkImageRequest {
    fn from(uri: &str) -> Self {
        Self::new(uri)
    }
}

impl From<String> for NetworkImageRequest {
    fn from(uri: String) -> Self {
        Self::new(uri)
    }
}

impl From<&String> for NetworkImageRequest {
    fn from(uri: &String) -> Self {
        Self::new(uri)
    }
}

impl NetworkImageRequest {
    /// Takes an absolute URI resolved by the caller or its URL library.
    #[must_use]
    pub fn new(uri: impl Into<String>) -> Self {
        Self {
            uri: uri.into(),
            headers: None,
            scale_bits: 1_f64.to_bits(),
        }
    }

    #[must_use]
    pub fn with_headers(mut self, headers: BTreeMap<String, String>) -> Self {
        self.headers = Some(headers);
        self
    }

    /// Adds one header, such as `Authorization`. Responses to requests with
    /// different headers are never shown for each other.
    ///
    /// When the server redirects to another origin, native platforms send it
    /// none of these headers. A browser holds back only `Authorization`, and
    /// sends the others if that origin allows them.
    #[must_use]
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers
            .get_or_insert_default()
            .insert(name.into(), value.into());
        self
    }

    #[must_use]
    pub fn with_scale(mut self, scale: f64) -> Self {
        self.scale_bits = finite_positive_or_one(scale).to_bits();
        self
    }

    #[must_use]
    pub fn uri(&self) -> &str {
        &self.uri
    }

    #[must_use]
    pub fn headers(&self) -> Option<&BTreeMap<String, String>> {
        self.headers.as_ref()
    }

    #[must_use]
    pub fn scale(&self) -> f64 {
        f64::from_bits(self.scale_bits)
    }

    fn get_observed(
        &self,
        client: &dyn NetworkImageHttpClient,
    ) -> Result<NetworkImageResponse, ImageError> {
        use incular_core::http_diagnostics::HttpTrace;
        // Built-in clients observe the actual network boundary, not a
        // logical load which might be fulfilled from disk.
        if !HttpTrace::is_observing() || client.observes_http_attempts() {
            return client.get(self);
        }
        let mut trace = HttpTrace::begin_adapter(
            "GET",
            &self.uri,
            self.headers.iter().flatten().map(|(name, _)| name.as_str()),
        );
        if !trace.is_recording() {
            return client.get(self);
        }
        let mut response = match client.get(self) {
            Ok(response) => response,
            Err(error) => {
                trace.finish(false);
                return Err(error);
            }
        };
        trace.response(response.status, []);
        response.body = Box::new(ObservedBody {
            body: response.body,
            trace: Some(trace),
        });
        Ok(response)
    }

    /// Reads a response using the chosen blocking client. Hosts should call
    /// this on their I/O executor, not their UI thread. A status other than
    /// 200 is drained and released before the typed error is returned.
    /// Success emits cumulative byte events before actual image decoding.
    pub fn load(
        &self,
        client: &dyn NetworkImageHttpClient,
        mut progress: impl FnMut(ImageChunkEvent),
    ) -> Result<ImageHandle, ImageError> {
        self.load_events(client, None, Limits::default(), |event| {
            progress(event);
            Ok(())
        })
    }

    /// Starts a request on the caller-selected background executor and
    /// publishes ordered byte events and the terminal result on this UI
    /// thread. The executor must not run the job inline. Use an executor
    /// that remains active while this UI thread is pumping scheduled tasks.
    /// Requests started here are not cached.
    #[cfg(not(target_arch = "wasm32"))]
    #[must_use]
    pub fn resolve_on(
        &self,
        client: Arc<dyn NetworkImageHttpClient>,
        submit: impl FnOnce(NetworkImageJob) -> Result<(), ImageError>,
    ) -> ImageStream {
        let (stream, worker, _) = self.prepare_resolution(None, Limits::default());
        worker.submit(client, submit);
        stream
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn prepare_resolution(
        &self,
        resize: Option<ImageResizeOptions>,
        limits: Limits,
    ) -> (ImageStream, Worker, Cancel) {
        let cancel = Cancel::default();
        let owner = std::thread::current().id();
        let (stream, completion) = ImageStream::loading();
        let stream = stream.with_debug_label(self.uri.as_str());
        // Backpressure bounds the number of pending progress packets
        // without dropping or merging HTTP body events.
        let (send, mut receive) = tokio::sync::mpsc::channel(PROGRESS_BATCH);
        drop(schedule_async_task(
            move || async move {
                let mut progress_count = 0;
                while let Some(event) = receive.recv().await {
                    match event {
                        Delivery::Progress(event) => {
                            completion.report_chunk(event);
                            progress_count += 1;
                            if progress_count == PROGRESS_BATCH {
                                progress_count = 0;
                                // Even a fast worker must yield the UI after
                                // one batch, rather than consuming a whole
                                // response's tiny packets in one task poll.
                                let mut first_poll = true;
                                poll_fn(|cx| {
                                    if std::mem::take(&mut first_poll) {
                                        cx.waker().wake_by_ref();
                                        Poll::Pending
                                    } else {
                                        Poll::Ready(())
                                    }
                                })
                                .await;
                            }
                        }
                        Delivery::Finished(result) => {
                            match result {
                                Ok(image) => completion.complete(image),
                                Err(error) => completion.fail(error),
                            };
                            return;
                        }
                    }
                }
                completion.fail(ImageError::Io(
                    "network image executor stopped before delivering a response".into(),
                ));
            },
            Priority::ANIMATION,
        ));
        let worker = Worker {
            request: self.clone(),
            resize,
            limits,
            owner,
            cancel: cancel.clone(),
            send,
        };
        (stream, worker, cancel)
    }

    pub(crate) fn load_events(
        &self,
        client: &dyn NetworkImageHttpClient,
        resize: Option<ImageResizeOptions>,
        limits: Limits,
        mut progress: impl FnMut(ImageChunkEvent) -> Result<(), ImageError>,
    ) -> Result<ImageHandle, ImageError> {
        let mut response = self.get_observed(client)?;
        loop {
            let settle = response.settle.take();
            let error = match self.receive(response, resize, limits, &mut progress) {
                Ok(image) => {
                    if let Some(settle) = settle {
                        (settle.accept)();
                    }
                    return Ok(image);
                }
                Err(error) => error,
            };
            let Some(settle) = settle else {
                if is_no_picture(&error) {
                    client.evict(self);
                }
                return Err(error);
            };
            // Nothing of the failed response was stored. Better an old
            // picture than none.
            let Some(instead) = settle.instead else {
                return Err(error);
            };
            response = instead();
        }
    }

    /// Reads one response to its end and decodes it.
    fn receive(
        &self,
        response: NetworkImageResponse,
        resize: Option<ImageResizeOptions>,
        limits: Limits,
        progress: &mut impl FnMut(ImageChunkEvent) -> Result<(), ImageError>,
    ) -> Result<ImageHandle, ImageError> {
        let NetworkImageResponse {
            status,
            expected_bytes,
            body,
            ..
        } = response;
        if status != 200 {
            for chunk in body {
                // Consume each fragment without retaining the error body.
                drop(chunk?);
            }
            return Err(ImageError::NetworkStatus {
                status,
                uri: self.uri.clone(),
            });
        }
        let limit = limits.encoded_bytes;
        if expected_bytes.is_some_and(|total| total > limit) {
            return Err(ImageError::NetworkBodyTooLarge { limit });
        }

        let mut bytes = Vec::new();
        for chunk in body {
            let chunk = chunk?;
            let received = (bytes.len() as u64).saturating_add(chunk.len() as u64);
            if received > limit {
                return Err(ImageError::NetworkBodyTooLarge { limit });
            }
            if received as usize > bytes.capacity() {
                let grown = (bytes.capacity() as u64)
                    .saturating_mul(2)
                    .max(received)
                    .min(limit);
                bytes
                    .try_reserve_exact(grown as usize - bytes.len())
                    .map_err(|_| ImageError::NetworkBodyAllocation { bytes: grown })?;
            }
            bytes.extend_from_slice(&chunk);
            progress(ImageChunkEvent::new(received, expected_bytes))?;
        }
        if bytes.is_empty() {
            return Err(ImageError::EmptyNetworkImage {
                uri: self.uri.clone(),
            });
        }
        decode(&bytes, self, resize, limits)
    }
}

/// Whether a whole body arrived that will never be a picture.
fn is_no_picture(error: &ImageError) -> bool {
    matches!(
        error,
        ImageError::Decode(_)
            | ImageError::InvalidDimensions
            | ImageError::EmptyNetworkImage { .. }
    )
}

/// Application HTTP adapter. It owns URI validation, redirects,
/// authentication, content decoding and timeouts. A response's byte
/// packets and reported total must describe the same byte representation.
pub trait NetworkImageHttpClient: Send + Sync {
    fn get(&self, request: &NetworkImageRequest) -> Result<NetworkImageResponse, ImageError>;

    /// True when this adapter instruments its actual transport attempts with
    /// `incular_core::http_diagnostics::HttpTrace`. Incular then does not
    /// also report an opaque adapter request (which could be a cache hit).
    /// The default preserves the logical adapter observation for injected
    /// clients whose real network boundary is not visible to Incular.
    fn observes_http_attempts(&self) -> bool {
        false
    }

    /// Forgets a response that this client stored for `request`. Called when
    /// its bytes were not a usable image, and by
    /// [`NetworkImageLoader::evict`](crate::NetworkImageLoader::evict).
    /// Clients that store nothing need not implement it.
    fn evict(&self, _request: &NetworkImageRequest) {}

    /// Forgets every response that this client stored. Called on the UI
    /// thread by
    /// [`NetworkImageLoader::clear_stored`](crate::NetworkImageLoader::clear_stored).
    fn clear(&self) {}
}

/// A lazy HTTP response. Dropping the body lets the adapter cancel, close
/// or release its connection, including when an image exceeds its limit.
pub struct NetworkImageResponse {
    status: u16,
    expected_bytes: Option<u64>,
    body: Box<dyn Iterator<Item = Result<Vec<u8>, ImageError>> + Send>,
    settle: Option<Settle>,
}

/// What follows once a response turned out to be a picture or not.
struct Settle {
    accept: Box<dyn FnOnce() + Send>,
    /// An older response to show when this one fails.
    instead: Option<Box<dyn FnOnce() -> NetworkImageResponse + Send>>,
}

impl NetworkImageResponse {
    /// Calls `accept` once the body was decoded as a picture. Otherwise the
    /// response `instead` makes takes its place.
    #[cfg(all(feature = "network", not(target_arch = "wasm32")))]
    pub(crate) fn settled_by(
        mut self,
        accept: impl FnOnce() + Send + 'static,
        instead: Option<impl FnOnce() -> Self + Send + 'static>,
    ) -> Self {
        self.settle = Some(Settle {
            accept: Box::new(accept),
            instead: instead.map(|instead| Box::new(instead) as _),
        });
        self
    }

    #[must_use]
    pub fn new(
        status: u16,
        expected_bytes: Option<u64>,
        body: impl Iterator<Item = Result<Vec<u8>, ImageError>> + Send + 'static,
    ) -> Self {
        Self {
            status,
            expected_bytes,
            body: Box::new(body),
            settle: None,
        }
    }
}

/// Record actual bytes consumed, not an advertised Content-Length. An early
/// body drop is a cancellation, a failed iterator is a transport failure.
struct ObservedBody {
    body: Box<dyn Iterator<Item = Result<Vec<u8>, ImageError>> + Send>,
    trace: Option<incular_core::http_diagnostics::HttpTrace>,
}

impl Iterator for ObservedBody {
    type Item = Result<Vec<u8>, ImageError>;
    fn next(&mut self) -> Option<Self::Item> {
        let next = self.body.next();
        if let Some(trace) = &mut self.trace {
            match &next {
                Some(Ok(chunk)) => trace.received(chunk.len() as u64),
                _ => {
                    if let Some(trace) = self.trace.take() {
                        trace.finish(next.is_none());
                    }
                }
            }
        }
        next
    }
}
