//! Textures shared through a Linux dma-buf.

use std::os::fd::OwnedFd;

use ash::vk;
use wgpu::hal::{MemoryFlags, api::Vulkan, vulkan};

use incular_platform::PhysicalSize;

use super::{GpuDevice, GpuTexture, GpuTextureError, TextureAlpha, YuvLayout};

/// An image in one or more dma-bufs, as GBM, VA-API, PipeWire and V4L2 export
/// them.
#[derive(Debug)]
pub struct DmaBuf {
    pub width: u32,
    pub height: u32,
    /// A `DRM_FORMAT_*` code. The 8-bit formats `ARGB8888`, `XRGB8888`,
    /// `ABGR8888` and `XBGR8888` can be drawn, and the YUV formats `NV12`,
    /// `NV21`, `P010`, `YUV420`, `YVU420`, `YUV422`, `YUV444`, `YUYV` and
    /// `UYVY`.
    pub format: u32,
    /// The `DRM_FORMAT_MOD_*` layout of the pixels.
    pub modifier: u64,
    /// The memory planes in the order the format names them.
    pub planes: Vec<DmaBufPlane>,
}

/// Where one plane of a [`DmaBuf`] lies.
#[derive(Debug)]
pub struct DmaBufPlane {
    /// Planes in one buffer each take a duplicate of its descriptor.
    pub fd: OwnedFd,
    /// Bytes from one row to the next.
    pub stride: u32,
    /// Bytes from the start of the buffer to the first row.
    pub offset: u32,
}

/// What a DRM code names. DRM lists the channels from the highest byte of a
/// little-endian word, `wgpu` in memory order.
enum Format {
    Rgb(wgpu::TextureFormat, TextureAlpha),
    Yuv(YuvLayout),
    /// Three planes with V before U.
    SwappedI420,
}

fn format(code: u32) -> Option<Format> {
    use wgpu::TextureFormat::{Bgra8Unorm, Rgba8Unorm};

    Some(match &code.to_le_bytes() {
        b"AR24" => Format::Rgb(Bgra8Unorm, TextureAlpha::Premultiplied),
        b"XR24" => Format::Rgb(Bgra8Unorm, TextureAlpha::Opaque),
        b"AB24" => Format::Rgb(Rgba8Unorm, TextureAlpha::Premultiplied),
        b"XB24" => Format::Rgb(Rgba8Unorm, TextureAlpha::Opaque),
        b"NV12" => Format::Yuv(YuvLayout::Nv12),
        b"NV21" => Format::Yuv(YuvLayout::Nv21),
        b"P010" => Format::Yuv(YuvLayout::P010),
        b"YU12" => Format::Yuv(YuvLayout::I420),
        b"YV12" => Format::SwappedI420,
        b"YU16" => Format::Yuv(YuvLayout::I422),
        b"YU24" => Format::Yuv(YuvLayout::I444),
        b"YUYV" => Format::Yuv(YuvLayout::Yuy2),
        b"UYVY" => Format::Yuv(YuvLayout::Uyvy),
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
    /// producer reports; a wrong one shows garbage. One that this driver cannot
    /// read, such as the tiles of another vendor's GPU, is an error. YUV
    /// buffers are opened a plane at a time, which drivers can do for linear
    /// and tiled layouts but not for all compressed ones; see [`GpuTexture::with_yuv_color`] for
    /// their colors.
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
        let unsupported = || {
            let code = buffer.format.to_le_bytes();
            GpuTextureError::UnsupportedFormat(format!("DRM `{}`", code.escape_ascii()))
        };
        let format = format(buffer.format).ok_or_else(unsupported)?;
        let limit = self.device().limits().max_texture_dimension_2d;
        if ![buffer.width, buffer.height]
            .iter()
            .all(|side| (1..=limit).contains(side))
        {
            return Err(GpuTextureError::UnsupportedShape);
        }
        if matches!(format, Format::Yuv(YuvLayout::P010)) && !self.has_16_bit_textures() {
            return Err(unsupported());
        }
        let size = PhysicalSize::new(buffer.width, buffer.height);
        let mut planes = buffer.planes;
        let layout = match format {
            Format::Rgb(format, alpha) => {
                let [plane] = <[DmaBufPlane; 1]>::try_from(planes)
                    .map_err(|_| GpuTextureError::InvalidPlanes)?;
                let texture = self.open_plane(plane, buffer.modifier, format, size)?;
                return Ok(self.import_texture(texture)?.with_alpha(alpha));
            }
            Format::Yuv(layout) => layout,
            Format::SwappedI420 => YuvLayout::I420,
        };
        if planes.len() != layout.plane_count() {
            return Err(GpuTextureError::InvalidPlanes);
        }
        if matches!(format, Format::SwappedI420) {
            planes.swap(1, 2);
        }
        let textures = layout
            .textures(size)
            .enumerate()
            .map(|(index, texture)| {
                let plane = &planes[layout.memory_plane(index)];
                let fd = plane
                    .fd
                    .try_clone()
                    .map_err(|error| GpuTextureError::Rejected(error.to_string()))?;
                let plane = DmaBufPlane { fd, ..*plane };
                self.open_plane(plane, buffer.modifier, texture.format, texture.size)
            })
            .collect::<Result<_, _>>()?;
        self.import_yuv_planes(layout, size, textures)
    }

    fn open_plane(
        &self,
        plane: DmaBufPlane,
        modifier: u64,
        format: wgpu::TextureFormat,
        size: PhysicalSize,
    ) -> Result<wgpu::Texture, GpuTextureError> {
        // SAFETY: the guard only lends the device.
        let device = unsafe { self.device().as_hal::<Vulkan>() }
            .ok_or(GpuTextureError::SharedHandlesUnsupported)?;
        if !can_open(&device, format, modifier, size) {
            return Err(GpuTextureError::Rejected(format!(
                "the driver cannot draw {format:?} in the memory layout {modifier:#x}"
            )));
        }
        let size = wgpu::Extent3d {
            width: size.width,
            height: size.height,
            depth_or_array_layers: 1,
        };
        // SAFETY: the device has the feature. The descriptor matches the one
        // the texture is wrapped with.
        let texture = unsafe {
            device.texture_from_dmabuf_fd(
                plane.fd,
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
                modifier,
                u64::from(plane.stride),
                u64::from(plane.offset),
            )
        }
        .map_err(|error| GpuTextureError::Rejected(error.to_string()))?;
        drop(device);
        // SAFETY: the texture was made on this device with this descriptor.
        // The storage state names the general layout, the one another device
        // hands an image over in; the renderer's first use keeps its contents.
        Ok(unsafe {
            self.device().create_texture_from_hal::<Vulkan>(
                texture,
                &super::imported_descriptor(size, format),
                wgpu::TextureUses::STORAGE_READ_WRITE,
            )
        })
    }
}

/// Asks the driver whether it can read an image that lies like this, in one
/// memory plane. It need not notice when the image is made, and would then
/// show garbage.
fn can_open(
    device: &vulkan::Device,
    format: wgpu::TextureFormat,
    modifier: u64,
    size: PhysicalSize,
) -> bool {
    let format = match format {
        wgpu::TextureFormat::Rgba8Unorm => vk::Format::R8G8B8A8_UNORM,
        wgpu::TextureFormat::Bgra8Unorm => vk::Format::B8G8R8A8_UNORM,
        wgpu::TextureFormat::R8Unorm => vk::Format::R8_UNORM,
        wgpu::TextureFormat::Rg8Unorm => vk::Format::R8G8_UNORM,
        wgpu::TextureFormat::R16Unorm => vk::Format::R16_UNORM,
        wgpu::TextureFormat::Rg16Unorm => vk::Format::R16G16_UNORM,
        _ => return false,
    };
    let instance = device.shared_instance().raw_instance();
    let physical = device.raw_physical_device();

    let mut list = vk::DrmFormatModifierPropertiesListEXT::default();
    // SAFETY: the physical device is live and has the modifier extension.
    // Without an array the driver only counts the entries.
    unsafe {
        instance.get_physical_device_format_properties2(
            physical,
            format,
            &mut vk::FormatProperties2::default().push_next(&mut list),
        );
    }
    let mut known = vec![
        vk::DrmFormatModifierPropertiesEXT::default();
        list.drm_format_modifier_count as usize
    ];
    let mut list = vk::DrmFormatModifierPropertiesListEXT::default()
        .drm_format_modifier_properties(&mut known);
    // SAFETY: as before, with room for as many entries as the list says.
    unsafe {
        instance.get_physical_device_format_properties2(
            physical,
            format,
            &mut vk::FormatProperties2::default().push_next(&mut list),
        );
    }
    if !known.iter().any(|known| {
        known.drm_format_modifier == modifier && known.drm_format_modifier_plane_count == 1
    }) {
        return false;
    }

    // The same description `wgpu` makes the image with.
    let mut layout = vk::PhysicalDeviceImageDrmFormatModifierInfoEXT::default()
        .drm_format_modifier(modifier)
        .sharing_mode(vk::SharingMode::EXCLUSIVE);
    let mut memory = vk::PhysicalDeviceExternalImageFormatInfo::default()
        .handle_type(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
    let image = vk::PhysicalDeviceImageFormatInfo2::default()
        .format(format)
        .ty(vk::ImageType::TYPE_2D)
        .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
        .usage(vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_SRC)
        .push_next(&mut layout)
        .push_next(&mut memory);
    let mut external = vk::ExternalImageFormatProperties::default();
    let mut limits = vk::ImageFormatProperties2::default().push_next(&mut external);
    // SAFETY: the physical device is live, both chains are complete, and it
    // has the extensions their structures come from.
    let supported = unsafe {
        instance.get_physical_device_image_format_properties2(physical, &image, &mut limits)
    }
    .is_ok();
    let largest = limits.image_format_properties.max_extent;
    supported
        && size.width <= largest.width
        && size.height <= largest.height
        && external
            .external_memory_properties
            .external_memory_features
            .contains(vk::ExternalMemoryFeatureFlags::IMPORTABLE)
}
