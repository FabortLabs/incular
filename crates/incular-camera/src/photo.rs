//! A photo, as JPEG.

use incular_platform::device::{DeviceError, spawn_blocking};
use incular_video::VideoFrame;
use std::fmt;

/// How good the photos are that are made of frames, of 100.
const QUALITY: u8 = 92;

/// A picture as a JPEG file, which `Image::memory` shows and a file or a
/// server takes as it is. Phones may store it sideways and say so in its EXIF
/// data, which Incular and other viewers respect.
#[derive(Clone, PartialEq, Eq)]
pub struct Photo {
    jpeg: Vec<u8>,
}

impl Photo {
    /// Of a file that the system made.
    #[cfg(any(target_os = "android", target_os = "ios", target_arch = "wasm32"))]
    pub(crate) const fn new(jpeg: Vec<u8>) -> Self {
        Self { jpeg }
    }

    #[must_use]
    pub fn jpeg(&self) -> &[u8] {
        &self.jpeg
    }

    #[must_use]
    pub fn into_jpeg(self) -> Vec<u8> {
        self.jpeg
    }

    pub(crate) async fn of_frame(frame: &VideoFrame) -> Result<Self, DeviceError> {
        let pixels = frame.read().await?;
        spawn_blocking(move || {
            let size = pixels.size();
            let mut rgb = pixels.to_rgba();
            // The buffer is given back before the slow part.
            drop(pixels);
            strip_alpha(&mut rgb);
            let mut jpeg = Vec::new();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, QUALITY)
                .encode(
                    &rgb,
                    size.width,
                    size.height,
                    image::ExtendedColorType::Rgb8,
                )
                .map_err(|error| DeviceError::Platform {
                    code: 0,
                    message: error.to_string(),
                })?;
            Ok(Self { jpeg })
        })
        .await
    }
}

/// Moves the colors together in place.
fn strip_alpha(pixels: &mut Vec<u8>) {
    let count = pixels.len() / 4;
    for index in 1..count {
        pixels.copy_within(index * 4..index * 4 + 3, index * 3);
    }
    pixels.truncate(count * 3);
}

impl fmt::Debug for Photo {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Photo")
            .field("bytes", &self.jpeg.len())
            .finish()
    }
}
