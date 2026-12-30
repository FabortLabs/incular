//! The Vulkan passes that read Android's camera formats, on a format any
//! driver can have.

use wgpu::util::DeviceExt as _;

use super::*;

const SIZE: PhysicalSize = PhysicalSize::new(6, 4);

fn device() -> Option<GpuDevice> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).ok()?;
    let limits = wgpu::Limits::default().or_worse_values_from(&adapter.limits());
    let descriptor = wgpu::DeviceDescriptor {
        required_limits: limits,
        ..Default::default()
    };
    let (device, queue) = request_device(&adapter, &descriptor, &[])?.ok()?;
    Some(GpuDevice::new(&device, &queue))
}

/// A bare NV12 image, with luma counting up from `luma` and color from
/// `chroma`.
fn source(gpu: &GpuDevice, luma: u8, chroma: [u8; 2]) -> Option<Source> {
    let format = vk::Format::G8_B8R8_2PLANE_420_UNORM;
    let mut samples: Vec<u8> = (luma..luma + 24).collect();
    for y in 0..2 {
        samples.extend((0..3).flat_map(|x| [chroma[0] + x, chroma[1] + y]));
    }
    let upload = gpu
        .device()
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: &samples,
            usage: wgpu::BufferUsages::COPY_SRC,
        });
    let mut encoder = gpu.device().create_command_encoder(&Default::default());
    // SAFETY: plain calls on a live device with complete descriptions. The
    // copies lie in the buffer and the planes, and are done on return.
    let source = unsafe {
        let hal = gpu.device().as_hal::<Vulkan>()?;
        let raw = hal.raw_device();
        let instance = hal.shared_instance().raw_instance();
        let physical = hal.raw_physical_device();
        let features = instance
            .get_physical_device_format_properties(physical, format)
            .optimal_tiling_features;
        if !features
            .contains(vk::FormatFeatureFlags::SAMPLED_IMAGE | vk::FormatFeatureFlags::TRANSFER_DST)
        {
            return None;
        }
        // Where the color samples lie makes no difference to the copy.
        let chroma_offset = if features.contains(vk::FormatFeatureFlags::MIDPOINT_CHROMA_SAMPLES) {
            vk::ChromaLocation::MIDPOINT
        } else {
            vk::ChromaLocation::COSITED_EVEN
        };
        let extent = vk::Extent3D {
            width: SIZE.width,
            height: SIZE.height,
            depth: 1,
        };
        let image = raw
            .create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(format)
                    .extent(extent)
                    .mip_levels(1)
                    .array_layers(1)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .usage(vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST),
                None,
            )
            .unwrap();
        let needs = raw.get_image_memory_requirements(image);
        let memory = raw
            .allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(needs.size)
                    .memory_type_index(needs.memory_type_bits.trailing_zeros()),
                None,
            )
            .unwrap();
        raw.bind_image_memory(image, memory, 0).unwrap();
        let buffer = upload.as_hal::<Vulkan>().unwrap().raw_handle();
        encoder.as_hal_mut::<Vulkan, _, _>(|encoder| {
            let commands = encoder.unwrap().raw_handle();
            let barrier = vk::ImageMemoryBarrier::default()
                .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                .new_layout(vk::ImageLayout::GENERAL)
                .image(image)
                .subresource_range(COLOR);
            raw.cmd_pipeline_barrier(
                commands,
                vk::PipelineStageFlags::TOP_OF_PIPE,
                vk::PipelineStageFlags::TRANSFER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[barrier],
            );
            let plane = |aspect, offset, width, height| {
                vk::BufferImageCopy::default()
                    .buffer_offset(offset)
                    .image_subresource(
                        vk::ImageSubresourceLayers::default()
                            .aspect_mask(aspect)
                            .layer_count(1),
                    )
                    .image_extent(vk::Extent3D {
                        width,
                        height,
                        depth: 1,
                    })
            };
            raw.cmd_copy_buffer_to_image(
                commands,
                buffer,
                image,
                vk::ImageLayout::GENERAL,
                &[
                    plane(vk::ImageAspectFlags::PLANE_0, 0, 6, 4),
                    plane(vk::ImageAspectFlags::PLANE_1, 24, 3, 2),
                ],
            );
        });
        Source {
            device: raw.clone(),
            image,
            memory,
            owner: RENDERER_QUEUE_FAMILY,
            format: Format {
                format,
                external: 0,
                chroma_offsets: [chroma_offset; 2],
                components: Default::default(),
            },
            size: SIZE,
        }
    };
    gpu.queue().submit([encoder.finish()]);
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    Some(source)
}

/// The rows of a plane, without padding.
fn read(gpu: &GpuDevice, texture: &wgpu::Texture) -> Vec<u8> {
    let size = texture.size();
    let row = size.width * texture.format().block_copy_size(None).unwrap();
    let buffer = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 256 * u64::from(size.height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device().create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(256),
                rows_per_image: None,
            },
        },
        size,
    );
    gpu.queue().submit([encoder.finish()]);
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, Result::unwrap);
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    let mapped = buffer.slice(..).get_mapped_range().unwrap();
    mapped
        .chunks(256)
        .flat_map(|padded| padded[..row as usize].to_vec())
        .collect()
}

#[test]
fn the_passes_copy_every_sample_unchanged() {
    let Some(gpu) = device() else {
        eprintln!("Not tested: no Vulkan device with sampler conversions");
        return;
    };
    let mut converter = Converter::default();
    let mut convert = |luma, chroma| {
        let source = source(&gpu, luma, chroma)?;
        Some(converter.convert(&gpu, source).expect("it converts"))
    };
    let Some(first) = convert(16, [100, 200]) else {
        eprintln!("Not tested: this driver has no NV12 images");
        return;
    };
    let check = |frame: &GpuTexture, luma: u8, [u, v]: [u8; 2]| {
        let planes: Vec<_> = frame.planes().map(|plane| read(&gpu, plane)).collect();
        assert_eq!(planes[0], (luma..luma + 24).collect::<Vec<_>>());
        let color: Vec<_> = (0..2)
            .flat_map(|y| (0..3).flat_map(move |x| [u + x, v + y]))
            .collect();
        assert_eq!(planes[1], color);
    };
    check(&first, 16, [100, 200]);

    // A frame that is still shown is not written over; a free one is.
    let second = convert(90, [3, 60]).unwrap();
    check(&second, 90, [3, 60]);
    check(&first, 16, [100, 200]);
    assert!(!Arc::ptr_eq(&first.shared, &second.shared));
    let freed = Arc::as_ptr(&first.shared);
    drop(first);
    let third = convert(40, [7, 8]).unwrap();
    assert_eq!(Arc::as_ptr(&third.shared), freed);
    check(&third, 40, [7, 8]);
    check(&second, 90, [3, 60]);
    assert_eq!(converter.targets.len(), 2);
    assert_eq!(converter.pipelines.len(), 1);

    converter.release_textures();
    assert!(converter.targets.is_empty());
    check(&second, 90, [3, 60]);
}

#[test]
fn sources_of_two_sizes_keep_their_textures() {
    let Some(gpu) = device() else {
        eprintln!("Not tested: no Vulkan device with sampler conversions");
        return;
    };
    let mut converter = Converter::default();
    let mut encoder = gpu.device().create_command_encoder(&Default::default());
    let mut target = |width| {
        let size = PhysicalSize::new(width, 4);
        let target = converter.target(&gpu, size, &mut encoder).unwrap();
        assert_eq!(target.size(), size);
        (Arc::as_ptr(&target.shared), converter.targets.len())
    };
    let (small, _) = target(6);
    let (large, _) = target(8);
    for _ in 0..4 {
        assert_eq!(target(6), (small, 2));
        assert_eq!(target(8), (large, 2));
    }
    // One source has stopped.
    for _ in 0..KEPT_FOR {
        assert_eq!(target(6), (small, 2));
    }
    assert_eq!(target(6), (small, 1));
}
