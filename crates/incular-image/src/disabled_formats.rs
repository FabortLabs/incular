//! Stand-ins for the animated decoders of formats a build leaves out. They
//! keep the playback API the same and report the format as unsupported, as
//! the still-image decoder does, without linking the codec.

use std::{convert::Infallible, num::NonZeroUsize, sync::Arc};

use crate::{DecodedImageFrame, ImageError};

fn disabled(format: &str, feature: &str) -> ImageError {
    ImageError::Decode(format!(
        "{format} decoding is not built in; enable the `{feature}` feature"
    ))
}

macro_rules! disabled_decoder {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        pub struct $name(Infallible);

        impl $name {
            #[must_use]
            pub fn frame_count(&self) -> NonZeroUsize {
                match self.0 {}
            }

            #[must_use]
            pub fn repetition_count(&self) -> Option<usize> {
                match self.0 {}
            }

            pub fn decode_next(&mut self) -> Result<DecodedImageFrame, ImageError> {
                match self.0 {}
            }
        }
    };
}

#[cfg(not(feature = "gif"))]
disabled_decoder!(
    /// GIF playback is not in this build: [`Self::from_bytes`] always fails.
    AnimatedGifDecoder
);

#[cfg(not(feature = "gif"))]
impl AnimatedGifDecoder {
    pub fn from_bytes(_: Arc<[u8]>) -> Result<Self, ImageError> {
        Err(disabled("GIF", "gif"))
    }
}

#[cfg(not(feature = "webp"))]
disabled_decoder!(
    /// WebP playback is not in this build: [`Self::from_bytes`] always fails.
    AnimatedWebpDecoder
);

#[cfg(not(feature = "webp"))]
impl AnimatedWebpDecoder {
    pub fn from_bytes(_: Arc<[u8]>) -> Result<Option<Self>, ImageError> {
        Err(disabled("WebP", "webp"))
    }
}
