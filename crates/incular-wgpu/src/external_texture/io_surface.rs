//! Textures backed by an `IOSurface`, which macOS and iOS share between
//! processes and frameworks.

use objc2_io_surface::IOSurfaceRef;
use objc2_metal::{MTLDevice as _, MTLPixelFormat, MTLTextureDescriptor, MTLTextureUsage};
use wgpu::hal::{CopyExtent, api::Metal, metal};

use super::{GpuDevice, GpuTexture, GpuTextureError};

impl GpuDevice {
    /// Shows an `IOSurface` without copying it, for example the one behind a
    /// `CVPixelBuffer` of a video or the camera. It needs the pixel format
    /// `BGRA` or `RGBA`; ask the producer for it, as most prefer YUV.
    ///
    /// The surface stays alive as long as the texture, but its producer may
    /// reuse it earlier: keep the `CVPixelBuffer` or the use count too while
    /// it is shown.
    ///
    /// # Errors
    ///
    /// The backend is not Metal, or the surface has a format that cannot be
    /// drawn.
    pub fn open_io_surface(&self, surface: &IOSurfaceRef) -> Result<GpuTexture, GpuTextureError> {
        let code = surface.pixel_format();
        let (format, pixels) = match &code.to_be_bytes() {
            b"BGRA" => (wgpu::TextureFormat::Bgra8Unorm, MTLPixelFormat::BGRA8Unorm),
            b"RGBA" => (wgpu::TextureFormat::Rgba8Unorm, MTLPixelFormat::RGBA8Unorm),
            other => {
                return Err(GpuTextureError::UnsupportedFormat(format!(
                    "IOSurface `{}`",
                    other.escape_ascii()
                )));
            }
        };
        let (width, height) = (surface.width(), surface.height());
        let side = |length: usize| u32::try_from(length).ok().filter(|length| *length > 0);
        let size = wgpu::Extent3d {
            width: side(width).ok_or(GpuTextureError::UnsupportedShape)?,
            height: side(height).ok_or(GpuTextureError::UnsupportedShape)?,
            depth_or_array_layers: 1,
        };
        // SAFETY: the sizes were checked, and the descriptor is a new object
        // only this thread uses.
        let shape = unsafe {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                pixels, width, height, false,
            )
        };
        shape.setUsage(MTLTextureUsage::ShaderRead);
        // SAFETY: the guard only lends the device.
        let raw = unsafe { self.device().as_hal::<Metal>() }
            .ok_or(GpuTextureError::SharedHandlesUnsupported)?
            .raw_device()
            .newTextureWithDescriptor_iosurface_plane(&shape, surface, 0)
            .ok_or_else(|| GpuTextureError::Rejected("Metal cannot use the IOSurface".into()))?;
        let kind = objc2_metal::MTLTexture::textureType(&*raw);
        // SAFETY: the texture is one of this device with the format and size
        // given here. Metal tracks its state by itself.
        let texture = unsafe {
            let texture = metal::Device::texture_from_raw(
                raw,
                format,
                kind,
                1,
                1,
                CopyExtent {
                    width: size.width,
                    height: size.height,
                    depth: 1,
                },
                None,
            );
            self.device().create_texture_from_hal::<Metal>(
                texture,
                &super::imported_descriptor(size, format),
                wgpu::TextureUses::RESOURCE,
            )
        };
        self.import_texture(texture)
    }
}
