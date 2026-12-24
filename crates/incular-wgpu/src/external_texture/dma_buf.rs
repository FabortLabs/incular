//! Textures shared through a Linux dma-buf.

use std::os::fd::OwnedFd;

use wgpu::hal::{MemoryFlags, api::Vulkan};

use super::{GpuDevice, GpuTexture, GpuTextureError, TextureAlpha};

/// An image in a dma-buf with one memory plane, as GBM, VA-API, PipeWire and
/// V4L2 export them.
#[derive(Debug)]
pub struct DmaBuf {
    pub fd: OwnedFd,
    pub width: u32,
    pub height: u32,
    /// A `DRM_FORMAT_*` code. The 8-bit formats `ARGB8888`, `XRGB8888`,
    /// `ABGR8888` and `XBGR8888` can be drawn.
    pub format: u32,
    /// The `DRM_FORMAT_MOD_*` layout of the pixels.
    pub modifier: u64,
    /// Bytes from one row to the next.
    pub stride: u32,
    /// Bytes from the start of the buffer to the first row.
    pub offset: u32,
}

/// The format a DRM code names, and whether its alpha counts. DRM names the
/// channels from the highest byte of a little-endian word, `wgpu` in memory
/// order.
fn format(code: u32) -> Option<(wgpu::TextureFormat, TextureAlpha)> {
    use wgpu::TextureFormat::{Bgra8Unorm, Rgba8Unorm};

    Some(match &code.to_le_bytes() {
        b"AR24" => (Bgra8Unorm, TextureAlpha::Premultiplied),
        b"XR24" => (Bgra8Unorm, TextureAlpha::Opaque),
        b"AB24" => (Rgba8Unorm, TextureAlpha::Premultiplied),
        b"XB24" => (Rgba8Unorm, TextureAlpha::Opaque),
        _ => return None,
    })
}

impl GpuDevice {
    /// Whether [`Self::open_dma_buf`] works with this renderer: it needs
    /// Vulkan and a driver with `VK_EXT_external_memory_dma_buf` and
    /// `VK_EXT_image_drm_format_modifier`.
    #[must_use]
    pub fn supports_dma_bufs(&self) -> bool {
        self.device()
            .features()
            .contains(wgpu::Features::VULKAN_EXTERNAL_MEMORY_DMA_BUF)
    }

    /// Shows a dma-buf without copying it. The layout must be the one the
    /// producer reports; a wrong one shows garbage.
    ///
    /// The devices have separate queues, so the producer must wait until its
    /// work on the buffer is finished before it announces the frame, and
    /// should alternate between a few buffers instead of writing the one on
    /// screen. No fence is waited for.
    ///
    /// # Errors
    ///
    /// The renderer cannot open dma-bufs, or the driver cannot draw this one.
    pub fn open_dma_buf(&self, buffer: DmaBuf) -> Result<GpuTexture, GpuTextureError> {
        if !self.supports_dma_bufs() {
            return Err(GpuTextureError::SharedHandlesUnsupported);
        }
        let (format, alpha) = format(buffer.format).ok_or_else(|| {
            let code = buffer.format.to_le_bytes();
            GpuTextureError::UnsupportedFormat(format!("DRM `{}`", code.escape_ascii()))
        })?;
        let limit = self.device().limits().max_texture_dimension_2d;
        if ![buffer.width, buffer.height]
            .iter()
            .all(|side| (1..=limit).contains(side))
        {
            return Err(GpuTextureError::UnsupportedShape);
        }
        let size = wgpu::Extent3d {
            width: buffer.width,
            height: buffer.height,
            depth_or_array_layers: 1,
        };
        // SAFETY: the guard only lends the device, which has the feature. The
        // descriptor matches the one the texture is wrapped with.
        let texture = unsafe {
            self.device()
                .as_hal::<Vulkan>()
                .ok_or(GpuTextureError::SharedHandlesUnsupported)?
                .texture_from_dmabuf_fd(
                    buffer.fd,
                    &wgpu::hal::TextureDescriptor {
                        label: Some("incular dma-buf"),
                        size,
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format,
                        usage: wgpu::TextureUses::RESOURCE | wgpu::TextureUses::COPY_SRC,
                        memory_flags: MemoryFlags::empty(),
                        view_formats: Vec::new(),
                    },
                    buffer.modifier,
                    u64::from(buffer.stride),
                    u64::from(buffer.offset),
                )
        }
        .map_err(|error| GpuTextureError::Rejected(error.to_string()))?;
        // SAFETY: the texture was made on this device with this descriptor.
        // The storage state names the general layout, the one another device
        // hands an image over in; the renderer's first use keeps its contents.
        let texture = unsafe {
            self.device().create_texture_from_hal::<Vulkan>(
                texture,
                &super::imported_descriptor(size, format),
                wgpu::TextureUses::STORAGE_READ_WRITE,
            )
        };
        Ok(self.import_texture(texture)?.with_alpha(alpha))
    }
}
