//! Textures backed by an `IOSurface`, which macOS and iOS share between
//! processes and frameworks.

use incular_platform::PhysicalSize;
use objc2_io_surface::IOSurfaceRef;
use objc2_metal::{MTLDevice as _, MTLPixelFormat, MTLTextureDescriptor, MTLTextureUsage};
use wgpu::TextureFormat;
use wgpu::hal::{CopyExtent, api::Metal, metal};

use super::{GpuDevice, GpuTexture, GpuTextureError, YuvColor, YuvLayout, YuvRange};

impl GpuDevice {
    /// Shows an `IOSurface` without copying it, for example the one behind a
    /// `CVPixelBuffer` of a video or the camera. It needs one of the pixel
    /// formats `BGRA` and `RGBA`, or a YUV one: `420v` and `420f`, which
    /// cameras and decoders prefer, their 10-bit forms `x420` and `xf20`, or
    /// `y420` and `f420` with three planes.
    ///
    /// The format says which range a YUV frame has. Its matrix is an
    /// attachment of the pixel buffer, `kCVImageBufferYCbCrMatrixKey`: pass it
    /// on with [`GpuTexture::with_yuv_color`] if it is not BT.709.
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
        let code = surface.pixel_format().to_be_bytes();
        let unsupported =
            || GpuTextureError::UnsupportedFormat(format!("IOSurface `{}`", code.escape_ascii()));
        let side = |length: usize| u32::try_from(length).ok().filter(|length| *length > 0);
        let size = PhysicalSize::new(
            side(surface.width()).ok_or(GpuTextureError::UnsupportedShape)?,
            side(surface.height()).ok_or(GpuTextureError::UnsupportedShape)?,
        );
        let (layout, range) = match &code {
            b"BGRA" | b"RGBA" => {
                let format = if &code == b"BGRA" {
                    TextureFormat::Bgra8Unorm
                } else {
                    TextureFormat::Rgba8Unorm
                };
                return self.import_texture(self.open_surface_plane(surface, 0, format, size)?);
            }
            b"420v" => (YuvLayout::Nv12, YuvRange::Limited),
            b"420f" => (YuvLayout::Nv12, YuvRange::Full),
            b"x420" => (YuvLayout::P010, YuvRange::Limited),
            b"xf20" => (YuvLayout::P010, YuvRange::Full),
            b"y420" => (YuvLayout::I420, YuvRange::Limited),
            b"f420" => (YuvLayout::I420, YuvRange::Full),
            _ => return Err(unsupported()),
        };
        if layout == YuvLayout::P010 && !self.has_16_bit_textures() {
            return Err(unsupported());
        }
        if surface.plane_count() != layout.plane_count() {
            return Err(GpuTextureError::InvalidPlanes);
        }
        let planes = layout
            .textures(size)
            .enumerate()
            .map(|(index, plane)| self.open_surface_plane(surface, index, plane.format, plane.size))
            .collect::<Result<_, _>>()?;
        Ok(self
            .import_yuv_planes(layout, size, planes)?
            .with_yuv_color(YuvColor {
                range,
                ..YuvColor::default()
            }))
    }

    fn open_surface_plane(
        &self,
        surface: &IOSurfaceRef,
        plane: usize,
        format: TextureFormat,
        size: PhysicalSize,
    ) -> Result<wgpu::Texture, GpuTextureError> {
        let pixels = match format {
            TextureFormat::Bgra8Unorm => MTLPixelFormat::BGRA8Unorm,
            TextureFormat::Rgba8Unorm => MTLPixelFormat::RGBA8Unorm,
            TextureFormat::R8Unorm => MTLPixelFormat::R8Unorm,
            TextureFormat::Rg8Unorm => MTLPixelFormat::RG8Unorm,
            TextureFormat::R16Unorm => MTLPixelFormat::R16Unorm,
            TextureFormat::Rg16Unorm => MTLPixelFormat::RG16Unorm,
            other => return Err(GpuTextureError::UnsupportedFormat(format!("{other:?}"))),
        };
        let size = wgpu::Extent3d {
            width: size.width,
            height: size.height,
            depth_or_array_layers: 1,
        };
        // SAFETY: the sizes were checked, and the descriptor is a new object
        // only this thread uses.
        let shape = unsafe {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                pixels,
                size.width as usize,
                size.height as usize,
                false,
            )
        };
        shape.setUsage(MTLTextureUsage::ShaderRead);
        // SAFETY: the guard only lends the device.
        let raw = unsafe { self.device().as_hal::<Metal>() }
            .ok_or(GpuTextureError::SharedHandlesUnsupported)?
            .raw_device()
            .newTextureWithDescriptor_iosurface_plane(&shape, surface, plane)
            .ok_or_else(|| GpuTextureError::Rejected("Metal cannot use the IOSurface".into()))?;
        let kind = objc2_metal::MTLTexture::textureType(&*raw);
        // SAFETY: the texture is one of this device with the format and size
        // given here. Metal tracks its state by itself.
        Ok(unsafe {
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
        })
    }
}
