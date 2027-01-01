//! Transport-neutral reading and decoding for HTTP image responses.

use std::collections::BTreeMap;
#[cfg(not(target_arch = "wasm32"))]
use std::{future::poll_fn, sync::Arc, task::Poll};

#[cfg(not(target_arch = "wasm32"))]
use incular_animation::scheduler::{Priority, schedule_async_task};

#[cfg(not(target_arch = "wasm32"))]
use crate::ImageStream;
use crate::{
    ImageChunkEvent, ImageError, ImageHandle, ImageResizeOptions, ImageSource,
    finite_positive_or_one,
};

/// Maximum encoded response body accumulated for an image. Decoded output
/// also passes the image decoder's independent allocation checks.
pub const MAX_NETWORK_IMAGE_ENCODED_BYTES: u64 = 64 * 1024 * 1024;

/// Blocking HTTP work submitted to the application's background executor.
pub type NetworkImageJob = Box<dyn FnOnce() + Send>;

#[cfg(not(target_arch = "wasm32"))]
const PROGRESS_BATCH: usize = 16;

#[cfg(not(target_arch = "wasm32"))]
enum Delivery {
    Progress(ImageChunkEvent),
    Finished(Result<ImageHandle, ImageError>),
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct PendingNetworkImageJob {
    job: NetworkImageJob,
    errors: tokio::sync::mpsc::Sender<Delivery>,
}

#[cfg(not(target_arch = "wasm32"))]
impl PendingNetworkImageJob {
    pub(crate) fn submit(self, submit: impl FnOnce(NetworkImageJob) -> Result<(), ImageError>) {
        if let Err(error) = submit(self.job) {
            let _ = self.errors.try_send(Delivery::Finished(Err(error)));
        }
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
        let mut trace = incular_core::http_diagnostics::HttpTrace::begin_adapter(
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
        self.load_events(client, None, |event| {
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
        let (stream, pending) = self.prepare_resolution(client, None);
        pending.submit(submit);
        stream
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn prepare_resolution(
        &self,
        client: Arc<dyn NetworkImageHttpClient>,
        resize: Option<ImageResizeOptions>,
    ) -> (ImageStream, PendingNetworkImageJob) {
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
        let request = self.clone();
        let worker = send.clone();
        let job = Box::new(move || {
            if std::thread::current().id() == owner {
                // An inline executor cannot await consumer capacity while
                // on the very thread that owns the consumer.
                let _ = worker.try_send(Delivery::Finished(Err(ImageError::Io(
                    "network image executor must run on a background thread".into(),
                ))));
                return;
            }
            let result = request.load_events(client.as_ref(), resize, |event| {
                worker
                    .blocking_send(Delivery::Progress(event))
                    .map_err(|_| ImageError::Io("network image progress consumer stopped".into()))
            });
            let _ = worker.blocking_send(Delivery::Finished(result));
        });
        (stream, PendingNetworkImageJob { job, errors: send })
    }

    pub(crate) fn load_events(
        &self,
        client: &dyn NetworkImageHttpClient,
        resize: Option<ImageResizeOptions>,
        mut progress: impl FnMut(ImageChunkEvent) -> Result<(), ImageError>,
    ) -> Result<ImageHandle, ImageError> {
        let NetworkImageResponse {
            status,
            expected_bytes,
            body,
        } = self.get_observed(client)?;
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
        if expected_bytes.is_some_and(|total| total > MAX_NETWORK_IMAGE_ENCODED_BYTES) {
            return Err(ImageError::NetworkBodyTooLarge {
                limit: MAX_NETWORK_IMAGE_ENCODED_BYTES,
            });
        }

        let mut bytes = Vec::new();
        for chunk in body {
            let chunk = chunk?;
            let received = (bytes.len() as u64).saturating_add(chunk.len() as u64);
            if received > MAX_NETWORK_IMAGE_ENCODED_BYTES {
                return Err(ImageError::NetworkBodyTooLarge {
                    limit: MAX_NETWORK_IMAGE_ENCODED_BYTES,
                });
            }
            if received as usize > bytes.capacity() {
                let grown = (bytes.capacity() as u64)
                    .saturating_mul(2)
                    .max(received)
                    .min(MAX_NETWORK_IMAGE_ENCODED_BYTES);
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
        let mut image =
            ImageHandle::decode_variant(&bytes, ImageSource::Network(self.uri.clone()), resize)?;
        image.set_decoded_scale(self.scale());
        Ok(image)
    }
}

/// Application HTTP adapter. It owns URI validation, redirects,
/// authentication, content decoding and timeouts. A response's byte
/// packets and reported total must describe the same byte representation.
pub trait NetworkImageHttpClient: Send + Sync {
    fn get(&self, request: &NetworkImageRequest) -> Result<NetworkImageResponse, ImageError>;
}

/// A lazy HTTP response. Dropping the body lets the adapter cancel, close
/// or release its connection, including when an image exceeds its limit.
pub struct NetworkImageResponse {
    status: u16,
    expected_bytes: Option<u64>,
    body: Box<dyn Iterator<Item = Result<Vec<u8>, ImageError>> + Send>,
}

impl NetworkImageResponse {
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
