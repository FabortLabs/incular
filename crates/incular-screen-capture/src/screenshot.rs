//! One picture of the screen.

use image::{ExtendedColorType, ImageEncoder as _, codecs::png::PngEncoder};
use incular_image::ImageHandle;
use incular_platform::{
    PhysicalSize,
    device::{DeviceError, DeviceFuture, spawn_blocking},
};
use incular_video::FramePixels;
use std::fmt;

/// A picture of the screen. Clones share its pixels.
#[derive(Clone)]
pub struct Screenshot {
    image: ImageHandle,
}

impl Screenshot {
    pub(crate) fn new(pixels: &FramePixels) -> Self {
        Self {
            image: pixels.to_image(),
        }
    }

    /// The picture for an `Image` widget.
    #[must_use]
    pub const fn image(&self) -> &ImageHandle {
        &self.image
    }

    #[must_use]
    pub fn size(&self) -> PhysicalSize {
        let image = self.image.decoded();
        PhysicalSize::new(image.width(), image.height())
    }

    /// The pixels in opaque RGBA of 8 bits a channel, from the top left and
    /// without gaps between the rows.
    #[must_use]
    pub fn rgba(&self) -> &[u8] {
        self.image.decoded().pixels()
    }

    /// The picture as a PNG file, to save or send. It is compressed in the
    /// background.
    pub fn to_png(&self) -> DeviceFuture<Vec<u8>> {
        let this = self.clone();
        spawn_blocking(move || {
            let size = this.size();
            let mut png = Vec::new();
            PngEncoder::new(&mut png)
                .write_image(
                    this.rgba(),
                    size.width,
                    size.height,
                    ExtendedColorType::Rgba8,
                )
                .map_err(|error| DeviceError::Platform {
                    code: 0,
                    message: error.to_string(),
                })?;
            Ok(png)
        })
    }
}

impl PartialEq for Screenshot {
    /// Whether both show the same pixels.
    fn eq(&self, other: &Self) -> bool {
        self.size() == other.size() && self.rgba() == other.rgba()
    }
}

impl fmt::Debug for Screenshot {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Screenshot")
            .field("size", &self.size())
            .finish()
    }
}
