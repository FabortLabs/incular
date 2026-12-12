//! Typed decoding over the bundle's existing byte transports.

use std::sync::Arc;

use crate::{AssetBundle, AssetError, FontBytes};

/// A value decoded from shared asset bytes. Implement this for application formats.
pub trait TypedAsset: Sized {
    /// Decodes the logical key's contents, retaining the buffer when useful.
    ///
    /// # Errors
    /// Return an [AssetError::Parse] for invalid content.
    fn decode_asset(key: &str, bytes: Arc<[u8]>) -> Result<Self, AssetError>;
}

impl TypedAsset for FontBytes {
    fn decode_asset(_: &str, bytes: Arc<[u8]>) -> Result<Self, AssetError> {
        Ok(bytes.into())
    }
}

impl TypedAsset for Arc<[u8]> {
    fn decode_asset(_: &str, bytes: Arc<[u8]>) -> Result<Self, AssetError> {
        Ok(bytes)
    }
}

impl TypedAsset for Arc<str> {
    fn decode_asset(key: &str, bytes: Arc<[u8]>) -> Result<Self, AssetError> {
        crate::bundle::decode(key, &bytes)
    }
}

impl dyn AssetBundle {
    /// Reads and decodes a fresh value. For shared parsed values use
    /// [Self::load_cached_structured_binary_data].
    ///
    /// # Errors
    /// Returns the transport or decoder error.
    pub fn load_typed<T: TypedAsset>(&self, key: &str) -> Result<T, AssetError> {
        T::decode_asset(key, self.load(key)?)
    }

    /// Starts [AssetBundle::load_async] on first poll and decodes on the
    /// polling thread. Synchronous bundles may complete inline.
    ///
    /// # Errors
    /// Returns transport and decoder errors, including a dropped callback.
    pub async fn load_typed_async<T: TypedAsset>(&self, key: &str) -> Result<T, AssetError> {
        let (sender, receiver) = futures_channel::oneshot::channel();
        self.load_async(
            key,
            Box::new(move |result| {
                let _ = sender.send(result);
            }),
        );
        let bytes = receiver.await.map_err(|_| AssetError::Io {
            key: key.into(),
            message: "asset transport dropped its callback".into(),
        })??;
        T::decode_asset(key, bytes)
    }
}
