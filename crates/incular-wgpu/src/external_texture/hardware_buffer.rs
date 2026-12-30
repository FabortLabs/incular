//! Textures backed by an Android `AHardwareBuffer`, as `ImageReader`,
//! `MediaCodec` and the camera fill them.

use std::ffi::CStr;

use ash::{android::external_memory_android_hardware_buffer as extension, vk};
use incular_platform::PhysicalSize;
use ndk::hardware_buffer::{HardwareBufferRef, HardwareBufferUsage};
use ndk::hardware_buffer_format::HardwareBufferFormat;
use wgpu::hal::{MemoryFlags, api::Vulkan, vulkan};

use super::{
    GpuDevice, GpuTexture, GpuTextureError, TextureAlpha, YuvColor, YuvMatrix, YuvRange, lock,
    ycbcr::{self, Source},
};

/// The import and what it depends on beyond Vulkan 1.1.
static EXTENSIONS: [&CStr; 2] = [extension::NAME, ash::ext::queue_family_foreign::NAME];

/// Opens the renderer's device with hardware buffers enabled, which `wgpu`
/// has no feature for. `None` leaves it to `wgpu`: the backend or the driver
/// has no such extension.
pub(crate) fn request_device(
    adapter: &wgpu::Adapter,
    descriptor: &wgpu::DeviceDescriptor<'_>,
) -> Option<Result<(wgpu::Device, wgpu::Queue), wgpu::RequestDeviceError>> {
    ycbcr::request_device(adapter, descriptor, &EXTENSIONS)
}

fn rejected(error: vk::Result) -> GpuTextureError {
    GpuTextureError::Rejected(error.to_string())
}

impl GpuDevice {
    /// Whether [`Self::open_hardware_buffer`] works with this renderer: it
    /// needs Vulkan with
    /// `VK_ANDROID_external_memory_android_hardware_buffer`.
    #[must_use]
    pub fn supports_hardware_buffers(&self) -> bool {
        // SAFETY: the guard only lends the device.
        unsafe { self.device().as_hal::<Vulkan>() }.is_some_and(|device| {
            device
                .enabled_device_extensions()
                .contains(&extension::NAME)
        })
    }

    /// Shows an `AHardwareBuffer`: RGBA of 8 bits without copying it, and the
    /// YUV formats that cameras and decoders prefer. The buffer needs the usage
    /// `GPU_SAMPLED_IMAGE`: make an `ImageReader` with `PRIVATE` or
    /// `YUV_420_888`, and `USAGE_GPU_SAMPLED_IMAGE`.
    ///
    /// Only the driver can read its YUV formats, so the GPU copies the samples
    /// into textures the renderer keeps for this, 1.5 bytes a pixel. That
    /// happens in this call: open a buffer again when it has a new frame. What
    /// the driver says of the colors is set; [`GpuTexture::with_yuv_color`]
    /// overrides it. Ten-bit frames are shown in eight.
    ///
    /// Keep the `Image` the buffer came from open while it is shown, or its
    /// producer writes into it; of a YUV frame, until the queue has done what
    /// was submitted when this returns. Wait for the buffer's acquire fence
    /// before the call.
    ///
    /// # Errors
    ///
    /// The renderer cannot open hardware buffers, or the driver cannot draw
    /// this one, for example because its content is protected.
    pub fn open_hardware_buffer(
        &self,
        buffer: &HardwareBufferRef,
    ) -> Result<GpuTexture, GpuTextureError> {
        if !self.supports_hardware_buffers() {
            return Err(GpuTextureError::SharedHandlesUnsupported);
        }
        let shape = buffer.describe();
        if shape.layers != 1 {
            return Err(GpuTextureError::UnsupportedShape);
        }
        if !shape.usage.contains(HardwareBufferUsage::GPU_SAMPLED_IMAGE) {
            return Err(GpuTextureError::MissingUsage(
                wgpu::TextureUsages::TEXTURE_BINDING,
            ));
        }
        let unsupported = || GpuTextureError::UnsupportedFormat(format!("{:?}", shape.format));
        if shape.usage.contains(HardwareBufferUsage::PROTECTED_CONTENT) {
            return Err(unsupported());
        }
        let alpha = match shape.format {
            HardwareBufferFormat::R8G8B8A8_UNORM => TextureAlpha::Premultiplied,
            HardwareBufferFormat::R8G8B8X8_UNORM => TextureAlpha::Opaque,
            // The number is often one of the vendor's; the driver knows more.
            _ => {
                return self
                    .convert_hardware_buffer(buffer)?
                    .ok_or_else(unsupported);
            }
        };
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let size = wgpu::Extent3d {
            width: shape.width,
            height: shape.height,
            depth_or_array_layers: 1,
        };
        let texture = {
            // SAFETY: the guard only lends the device.
            let device = unsafe { self.device().as_hal::<Vulkan>() }
                .ok_or(GpuTextureError::SharedHandlesUnsupported)?;
            let layout = BufferLayout::of(&device, buffer)?;
            let raw = vk::Format::R8G8B8A8_UNORM;
            let (image, memory) = import(&device, buffer, size, &layout, raw, 0)?;
            // SAFETY: the image is live, matches the descriptor, and it and
            // its memory belong to nothing else.
            unsafe {
                device.texture_from_raw(
                    image,
                    &wgpu::hal::TextureDescriptor {
                        label: Some("incular hardware buffer"),
                        size,
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format,
                        usage: wgpu::TextureUses::RESOURCE | wgpu::TextureUses::COPY_SRC,
                        memory_flags: MemoryFlags::empty(),
                        view_formats: Vec::new(),
                    },
                    None,
                    vulkan::TextureMemory::Dedicated(memory),
                )
            }
        };
        // SAFETY: the texture was made on this device with this descriptor.
        // The storage state names the general layout, the one other users of
        // the buffer leave it in; the first use here keeps its contents.
        let texture = unsafe {
            self.device().create_texture_from_hal::<Vulkan>(
                texture,
                &super::imported_descriptor(size, format),
                wgpu::TextureUses::STORAGE_READ_WRITE,
            )
        };
        Ok(self.import_texture(texture)?.with_alpha(alpha))
    }

    /// Copies the planes of a YUV buffer. `None` if the driver does not call
    /// it one.
    fn convert_hardware_buffer(
        &self,
        buffer: &HardwareBufferRef,
    ) -> Result<Option<GpuTexture>, GpuTextureError> {
        let shape = buffer.describe();
        let (source, color) = {
            // SAFETY: the guard only lends the device.
            let device = unsafe { self.device().as_hal::<Vulkan>() }
                .ok_or(GpuTextureError::SharedHandlesUnsupported)?;
            let layout = BufferLayout::of(&device, buffer)?;
            let Some(color) = layout.color else {
                return Ok(None);
            };
            // A driver may offer a format of Vulkan's and its own.
            let external = if layout.format.format == vk::Format::UNDEFINED {
                layout.format.external
            } else {
                0
            };
            let format = ycbcr::Format {
                external,
                ..layout.format
            };
            let size = wgpu::Extent3d {
                width: shape.width,
                height: shape.height,
                depth_or_array_layers: 1,
            };
            let (image, memory) = import(&device, buffer, size, &layout, format.format, external)?;
            let source = Source {
                device: device.raw_device().clone(),
                image,
                memory,
                owner: vk::QUEUE_FAMILY_FOREIGN_EXT,
                format,
                size: PhysicalSize::new(shape.width, shape.height),
            };
            (source, color)
        };
        let frame = lock(&self.0.ycbcr).convert(self, source)?;
        Ok(Some(frame.with_yuv_color(color)))
    }
}

/// What the driver says of a buffer.
struct BufferLayout {
    allocation_size: u64,
    memory_types: u32,
    format: ycbcr::Format,
    /// `None` unless the buffer holds YUV.
    color: Option<YuvColor>,
}

impl BufferLayout {
    fn of(device: &vulkan::Device, buffer: &HardwareBufferRef) -> Result<Self, GpuTextureError> {
        let functions =
            extension::Device::new(device.shared_instance().raw_instance(), device.raw_device());
        let mut format = vk::AndroidHardwareBufferFormatPropertiesANDROID::default();
        let mut properties =
            vk::AndroidHardwareBufferPropertiesANDROID::default().push_next(&mut format);
        // SAFETY: the extension is enabled and the buffer is live.
        unsafe {
            functions
                .get_android_hardware_buffer_properties(buffer.as_ptr().cast(), &mut properties)
        }
        .map_err(rejected)?;
        let (allocation_size, memory_types) =
            (properties.allocation_size, properties.memory_type_bits);
        let vk::ComponentMapping { r, g, b, a } = format.sampler_ycbcr_conversion_components;
        let matrix = match format.suggested_ycbcr_model {
            vk::SamplerYcbcrModelConversion::YCBCR_601 => Some(YuvMatrix::Bt601),
            vk::SamplerYcbcrModelConversion::YCBCR_709 => Some(YuvMatrix::Bt709),
            vk::SamplerYcbcrModelConversion::YCBCR_2020 => Some(YuvMatrix::Bt2020),
            _ => None,
        };
        let range = if format.suggested_ycbcr_range == vk::SamplerYcbcrRange::ITU_FULL {
            YuvRange::Full
        } else {
            YuvRange::Limited
        };
        Ok(Self {
            allocation_size,
            memory_types,
            format: ycbcr::Format {
                format: format.format,
                external: format.external_format,
                chroma_offsets: [
                    format.suggested_x_chroma_offset,
                    format.suggested_y_chroma_offset,
                ],
                components: [r, g, b, a],
            },
            color: matrix.map(|matrix| YuvColor { matrix, range }),
        })
    }
}

/// Makes an image whose memory is the buffer. The memory holds a reference to
/// the buffer until it is freed. An `external` format is one only the driver
/// knows, with `format` undefined.
fn import(
    device: &vulkan::Device,
    buffer: &HardwareBufferRef,
    size: wgpu::Extent3d,
    layout: &BufferLayout,
    format: vk::Format,
    external: u64,
) -> Result<(vk::Image, vk::DeviceMemory), GpuTextureError> {
    let raw = device.raw_device();
    // Images of external formats can only be sampled.
    let usage = if format == vk::Format::R8G8B8A8_UNORM {
        vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_SRC
    } else {
        vk::ImageUsageFlags::SAMPLED
    };
    let mut external_format = vk::ExternalFormatANDROID::default().external_format(external);
    let mut external = vk::ExternalMemoryImageCreateInfo::default()
        .handle_types(vk::ExternalMemoryHandleTypeFlags::ANDROID_HARDWARE_BUFFER_ANDROID);
    let info = vk::ImageCreateInfo::default()
        .image_type(vk::ImageType::TYPE_2D)
        .format(format)
        .extent(vk::Extent3D {
            width: size.width,
            height: size.height,
            depth: 1,
        })
        .mip_levels(1)
        .array_layers(1)
        .samples(vk::SampleCountFlags::TYPE_1)
        .tiling(vk::ImageTiling::OPTIMAL)
        .usage(usage)
        .push_next(&mut external)
        .push_next(&mut external_format);
    // SAFETY: the description is the one the buffer reports for itself.
    let image = unsafe { raw.create_image(&info, None) }.map_err(rejected)?;

    let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
    let mut source = vk::ImportAndroidHardwareBufferInfoANDROID {
        buffer: buffer.as_ptr().cast(),
        ..Default::default()
    };
    let allocation = vk::MemoryAllocateInfo::default()
        .allocation_size(layout.allocation_size)
        // Every type the driver names for the buffer can hold it.
        .memory_type_index(layout.memory_types.trailing_zeros())
        .push_next(&mut dedicated)
        .push_next(&mut source);
    // SAFETY: size and type are the driver's own for this buffer. Whatever
    // fails, everything made so far is released exactly once.
    unsafe {
        let memory = match raw.allocate_memory(&allocation, None) {
            Ok(memory) => memory,
            Err(error) => {
                raw.destroy_image(image, None);
                return Err(rejected(error));
            }
        };
        if let Err(error) = raw.bind_image_memory(image, memory, 0) {
            raw.destroy_image(image, None);
            raw.free_memory(memory, None);
            return Err(rejected(error));
        }
        Ok((image, memory))
    }
}
