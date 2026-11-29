//! Transport-neutral reading and decoding for HTTP image responses.

use std::collections::BTreeMap;

use crate::{ImageChunkEvent, ImageError, ImageHandle, ImageSource, finite_positive_or_one};

/// Maximum encoded response body accumulated for an image. Decoded output
/// also passes the image decoder's independent allocation checks.
pub const MAX_NETWORK_IMAGE_ENCODED_BYTES: u64 = 64 * 1024 * 1024;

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

    /// Reads a response using the chosen blocking client. Hosts should call
    /// this on their I/O executor, not their UI thread. A status other than
    /// 200 is drained and released before the typed error is returned.
    /// Success emits cumulative byte events before actual image decoding.
    pub fn load(
        &self,
        client: &dyn NetworkImageHttpClient,
        mut progress: impl FnMut(ImageChunkEvent),
    ) -> Result<ImageHandle, ImageError> {
        let NetworkImageResponse {
            status,
            expected_bytes,
            body,
        } = client.get(self)?;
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
            progress(ImageChunkEvent::new(received, expected_bytes));
        }
        if bytes.is_empty() {
            return Err(ImageError::EmptyNetworkImage {
                uri: self.uri.clone(),
            });
        }
        let mut image = ImageHandle::decode(&bytes, ImageSource::Network(self.uri.clone()))?;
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
