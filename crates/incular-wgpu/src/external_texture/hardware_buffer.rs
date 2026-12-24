//! Textures backed by an Android `AHardwareBuffer`, as `ImageReader`,
//! `MediaCodec` and the camera fill them.

use std::ffi::CStr;

use ash::{android::external_memory_android_hardware_buffer as extension, vk};
use ndk::hardware_buffer::{HardwareBufferRef, HardwareBufferUsage};
use ndk::hardware_buffer_format::HardwareBufferFormat;
use wgpu::hal::{MemoryFlags, api::Vulkan, vulkan};

use super::{GpuDevice, GpuTexture, GpuTextureError, TextureAlpha};

/// The import and what it depends on beyond Vulkan 1.1.
const EXTENSIONS: [&CStr; 2] = [extension::NAME, ash::ext::queue_family_foreign::NAME];

/// Opens the renderer's device with hardware buffers enabled, which `wgpu`
/// has no feature for. `None` leaves it to `wgpu`: the backend or the driver
/// has no such extension.
pub(crate) fn request_device(
    adapter: &wgpu::Adapter,
    descriptor: &wgpu::DeviceDescriptor<'_>,
) -> Option<Result<(wgpu::Device, wgpu::Queue), wgpu::RequestDeviceError>> {
    // SAFETY: the guard only lends the adapter. The callback adds extensions
    // the driver reports and changes nothing else.
    let opened = unsafe {
        let adapter = adapter.as_hal::<Vulkan>()?;
        let properties = adapter.physical_device_capabilities();
        if properties.properties().api_version < vk::API_VERSION_1_1
            || !EXTENSIONS
                .iter()
                .all(|name| properties.supports_extension(name))
        {
            return None;
        }
        adapter.open_with_callback(
            descriptor.required_features,
            &descriptor.required_limits,
            &descriptor.memory_hints,
            Some(Box::new(|arguments| {
                for name in EXTENSIONS {
                    if !arguments.extensions.contains(&name) {
                        arguments.extensions.push(name);
                    }
                }
            })),
        )
    };
    // Any failure is one `wgpu` runs into and reports as well.
    let opened = opened.ok()?;
    // SAFETY: the device was opened from this adapter with this descriptor.
    Some(unsafe { adapter.create_device_from_hal::<Vulkan>(opened, descriptor) })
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

    /// Shows an `AHardwareBuffer` without copying it. It needs the format
    /// `R8G8B8A8_UNORM` or `R8G8B8X8_UNORM` and the usage
    /// `GPU_SAMPLED_IMAGE`: make an `ImageReader` with
    /// `PixelFormat.RGBA_8888`, as cameras and decoders prefer YUV.
    ///
    /// Keep the `Image` the buffer came from open while it is shown, or its
    /// producer writes into it. Wait for the buffer's acquire fence before
    /// announcing the frame.
    ///
    /// # Errors
    ///
    /// The renderer cannot open hardware buffers, or the driver cannot draw
    /// this one.
    pub fn open_hardware_buffer(
        &self,
        buffer: &HardwareBufferRef,
    ) -> Result<GpuTexture, GpuTextureError> {
        if !self.supports_hardware_buffers() {
            return Err(GpuTextureError::SharedHandlesUnsupported);
        }
        let shape = buffer.describe();
        let alpha = match shape.format {
            HardwareBufferFormat::R8G8B8A8_UNORM => TextureAlpha::Premultiplied,
            HardwareBufferFormat::R8G8B8X8_UNORM => TextureAlpha::Opaque,
            other => return Err(GpuTextureError::UnsupportedFormat(format!("{other:?}"))),
        };
        if shape.layers != 1 {
            return Err(GpuTextureError::UnsupportedShape);
        }
        if !shape.usage.contains(HardwareBufferUsage::GPU_SAMPLED_IMAGE) {
            return Err(GpuTextureError::MissingUsage(
                wgpu::TextureUsages::TEXTURE_BINDING,
            ));
        }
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
            let (image, memory) = import(&device, buffer, size)?;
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
}

/// Makes an image whose memory is the buffer. The memory holds a reference to
/// the buffer until it is freed.
fn import(
    device: &vulkan::Device,
    buffer: &HardwareBufferRef,
    size: wgpu::Extent3d,
) -> Result<(vk::Image, vk::DeviceMemory), GpuTextureError> {
    let raw = device.raw_device();
    let functions = extension::Device::new(device.shared_instance().raw_instance(), raw);
    let mut properties = vk::AndroidHardwareBufferPropertiesANDROID::default();
    // SAFETY: the extension is enabled and the buffer is live.
    unsafe {
        functions.get_android_hardware_buffer_properties(buffer.as_ptr().cast(), &mut properties)
    }
    .map_err(rejected)?;

    let mut external = vk::ExternalMemoryImageCreateInfo::default()
        .handle_types(vk::ExternalMemoryHandleTypeFlags::ANDROID_HARDWARE_BUFFER_ANDROID);
    let info = vk::ImageCreateInfo::default()
        .image_type(vk::ImageType::TYPE_2D)
        .format(vk::Format::R8G8B8A8_UNORM)
        .extent(vk::Extent3D {
            width: size.width,
            height: size.height,
            depth: 1,
        })
        .mip_levels(1)
        .array_layers(1)
        .samples(vk::SampleCountFlags::TYPE_1)
        .tiling(vk::ImageTiling::OPTIMAL)
        .usage(vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_SRC)
        .push_next(&mut external);
    // SAFETY: the description is the one the buffer reports for itself.
    let image = unsafe { raw.create_image(&info, None) }.map_err(rejected)?;

    let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
    let mut source = vk::ImportAndroidHardwareBufferInfoANDROID {
        buffer: buffer.as_ptr().cast(),
        ..Default::default()
    };
    let allocation = vk::MemoryAllocateInfo::default()
        .allocation_size(properties.allocation_size)
        // Every type the driver names for the buffer can hold it.
        .memory_type_index(properties.memory_type_bits.trailing_zeros())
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
