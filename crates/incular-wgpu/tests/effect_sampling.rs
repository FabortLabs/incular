//! Exercise the embedded effect shaders on an asymmetric texture. Identity
//! passes must preserve both row order and pixel centers, including the edges.
use std::{borrow::Cow, time::Duration};
use wgpu::util::DeviceExt;

#[allow(dead_code)]
#[path = "../src/built_in_shaders.rs"]
mod built_in_shaders;

/// `GpuBlurParams` in 32-bit words: 12 header words, then 52 `vec4` tap slots.
const PARAM_WORDS: usize = 12 + 52 * 4;

fn device() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let Ok(adapter) =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
    else {
        assert_ne!(
            std::env::var("INCULAR_WGPU_REQUIRE_GPU").as_deref(),
            Ok("1"),
            "GPU required"
        );
        return None;
    };
    Some(pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap())
}

fn identity_pass(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    shader: &[u8],
    params: &[u8],
    pixels: &[u8],
) -> Vec<u8> {
    effect_pass_with_address(
        device,
        queue,
        shader,
        params,
        pixels,
        wgpu::AddressMode::ClampToEdge,
    )
}

fn effect_pass_with_address(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    shader: &[u8],
    params: &[u8],
    pixels: &[u8],
    address: wgpu::AddressMode,
) -> Vec<u8> {
    let size = wgpu::Extent3d {
        width: 8,
        height: 8,
        depth_or_array_layers: 1,
    };
    let descriptor = wgpu::TextureDescriptor {
        label: Some("effect sampling regression"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    };
    let source = device.create_texture(&descriptor);
    queue.write_texture(
        source.as_image_copy(),
        pixels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(32),
            rows_per_image: Some(8),
        },
        size,
    );
    read_effect(
        device,
        queue,
        shader,
        params,
        &source.create_view(&Default::default()),
        address,
        false,
    )
}

fn read_effect(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    shader: &[u8],
    params: &[u8],
    source_view: &wgpu::TextureView,
    address: wgpu::AddressMode,
    trilinear: bool,
) -> Vec<u8> {
    let size = wgpu::Extent3d {
        width: 8,
        height: 8,
        depth_or_array_layers: 1,
    };
    let destination = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("effect sampling output"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let destination_view = destination.create_view(&Default::default());
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("effect pixel readback"),
        size: 256 * 8,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    record_effect(
        device,
        &mut encoder,
        shader,
        params,
        source_view,
        &destination_view,
        address,
        trilinear,
    );
    encoder.copy_texture_to_buffer(
        destination.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(256),
                rows_per_image: Some(8),
            },
        },
        size,
    );
    let submission = queue.submit(Some(encoder.finish()));
    let (send, receive) = std::sync::mpsc::channel();
    readback
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            send.send(result).unwrap();
        });
    device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(Duration::from_secs(10)),
        })
        .unwrap();
    receive
        .recv_timeout(Duration::from_secs(10))
        .unwrap()
        .unwrap();
    let mapped = readback.slice(..).get_mapped_range().unwrap();
    let output = mapped
        .as_chunks::<256>()
        .0
        .iter()
        .flat_map(|row| &row[..32])
        .copied()
        .collect();
    drop(mapped);
    readback.unmap();
    output
}

#[allow(clippy::too_many_arguments)]
fn record_effect(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    shader: &[u8],
    params: &[u8],
    source_view: &wgpu::TextureView,
    destination_view: &wgpu::TextureView,
    address: wgpu::AddressMode,
    trilinear: bool,
) {
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        address_mode_u: address,
        address_mode_v: address,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: if trilinear {
            wgpu::MipmapFilterMode::Linear
        } else {
            wgpu::MipmapFilterMode::Nearest
        },
        ..Default::default()
    });
    let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("identity effect parameters"),
        contents: params,
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let module: naga::Module = built_in_shaders::decode_module(shader);
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("production effect shader"),
        source: wgpu::ShaderSource::Naga(Cow::Owned(module)),
    });
    let attributes = wgpu::vertex_attr_array![0 => Float32x2];
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("identity effect pass"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: 8,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &attributes,
            })],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8Unorm,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    });
    let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("identity effect bindings"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(source_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&sampler),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: uniform.as_entire_binding(),
            },
        ],
    });
    let quad: [[f32; 2]; 6] = [[0., 0.], [1., 0.], [0., 1.], [0., 1.], [1., 0.], [1., 1.]];
    let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("effect quad"),
        contents: bytemuck::cast_slice(&quad),
        usage: wgpu::BufferUsages::VERTEX,
    });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: destination_view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bindings, &[]);
        pass.set_vertex_buffer(0, vertices.slice(..));
        pass.draw(0..6, 0..1);
    }
}
#[test]
fn identity_effects_preserve_orientation_and_pixel_centers() {
    let Some((device, queue)) = device() else {
        return;
    };
    let pixels: Vec<u8> = (0..8)
        .flat_map(|y| (0..8).flat_map(move |x| [x * 29, y * 31, (x + y) * 15, 255]))
        .collect();
    // `GpuColorMatrixParams`: the 4x5 matrix, then the stage words (0, a plain
    // matrix stage, with no blend mode) and the unused blend color.
    let mut matrix = [0_f32; 28];
    matrix[..20].copy_from_slice(&incular_rendering::ColorFilter::identity().to_matrix());
    let mut blur = [0_u32; PARAM_WORDS];
    for (index, value) in [(2, 8_f32), (3, 8.), (4, 8.), (5, 8.), (6, 1.), (12, 1.)] {
        blur[index] = value.to_bits();
    }
    let mut resample = blur;
    resample[7] = 1_f32.to_bits();
    resample[9] = 1;
    for (name, shader, params) in [
        (
            "color matrix",
            built_in_shaders::COLOR_MATRIX_SHADER,
            bytemuck::cast_slice(&matrix),
        ),
        (
            "blur",
            built_in_shaders::BLUR_SHADER,
            bytemuck::cast_slice(&blur),
        ),
        (
            "resample",
            built_in_shaders::RESAMPLE_SHADER,
            bytemuck::cast_slice(&resample),
        ),
    ] {
        let actual = identity_pass(&device, &queue, shader, params, &pixels);
        for (index, (&actual, &expected)) in actual.iter().zip(&pixels).enumerate() {
            assert!(
                actual.abs_diff(expected) <= 1,
                "{name}: byte {index}: {actual} != {expected}"
            );
        }
    }
}

#[test]
fn resampling_preserves_scaled_edge_coverage_and_pixel_centers() {
    let Some((device, queue)) = device() else {
        return;
    };
    let pixels: Vec<u8> = (0..8)
        .flat_map(|y| (0..8).flat_map(move |x| [x * 29, y * 31, (x + y) * 15, 255]))
        .collect();
    for factor in [0.5_f32, 2.0] {
        let mut params = [0_u32; PARAM_WORDS];
        for (index, value) in [
            (2, 8_f32),
            (3, 8.),
            (4, 8.),
            (5, 8.),
            (6, factor),
            (7, factor),
        ] {
            params[index] = value.to_bits();
        }
        params[9] = 1;
        let actual = identity_pass(
            &device,
            &queue,
            built_in_shaders::RESAMPLE_SHADER,
            bytemuck::cast_slice(&params),
            &pixels,
        );
        for y in 0..8 {
            for x in 0..8 {
                let source_x = (x as f32 + 0.5) * factor;
                let source_y = (y as f32 + 0.5) * factor;
                let expected = if source_x >= 8. || source_y >= 8. {
                    [0_u8; 4]
                } else {
                    let cell_x = (source_x - 0.5).clamp(0., 7.);
                    let cell_y = (source_y - 0.5).clamp(0., 7.);
                    [
                        (cell_x * 29.).round() as u8,
                        (cell_y * 31.).round() as u8,
                        ((cell_x + cell_y) * 15.).round() as u8,
                        255,
                    ]
                };
                let pixel = &actual[(y * 8 + x) * 4..][..4];
                for (&actual, expected) in pixel.iter().zip(expected) {
                    assert!(
                        actual.abs_diff(expected) <= 1,
                        "factor {factor}, pixel ({x}, {y}): {pixel:?} != {expected:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn affine_resampling_reads_the_mapped_pixel_and_nothing_outside() {
    let Some((device, queue)) = device() else {
        return;
    };
    let pixels: Vec<u8> = (0..8)
        .flat_map(|y| (0..8).flat_map(move |x| [x * 29, y * 31, (x + y) * 15, 255]))
        .collect();
    // A backdrop matrix sampling that reads two pixels right and one down:
    // [a c e; b d f] = [1 0 2; 0 1 1].
    let mut params = [0_u32; PARAM_WORDS];
    for (index, value) in [
        (2, 8_f32),
        (3, 8.),
        (4, 8.),
        (5, 8.),
        (6, 1.),
        (7, 1.),
        (12, 1.),
        (15, 1.),
        (16, 2.),
        (17, 1.),
    ] {
        params[index] = value.to_bits();
    }
    params[9] = 2;
    let actual = identity_pass(
        &device,
        &queue,
        built_in_shaders::RESAMPLE_SHADER,
        bytemuck::cast_slice(&params),
        &pixels,
    );
    for y in 0..8_usize {
        for x in 0..8_usize {
            let expected: [u8; 4] = if x + 2 >= 8 || y + 1 >= 8 {
                [0; 4]
            } else {
                pixels[((y + 1) * 8 + x + 2) * 4..][..4].try_into().unwrap()
            };
            let pixel = &actual[(y * 8 + x) * 4..][..4];
            for (&actual, expected) in pixel.iter().zip(expected) {
                assert!(
                    actual.abs_diff(expected) <= 1,
                    "pixel ({x}, {y}): {pixel:?} != {expected:?}"
                );
            }
        }
    }
}

fn gradient_pixels() -> Vec<u8> {
    (0..8)
        .flat_map(|y| (0..8).flat_map(move |x| [x * 29, y * 31, (x + y) * 15, 255]))
        .collect()
}

/// The paired kernel the renderer uploads for `sigma`: the centre weight,
/// then taps k, k + 1 merged into one linear fetch.
fn paired_kernel(sigma: f32, params: &mut [u32; PARAM_WORDS]) {
    let full = incular_rendering::gaussian_kernel_weights(sigma);
    let radius = (full.len() - 1) / 2;
    let center = radius;
    params[12] = full[center].to_bits();
    let mut pairs = 0;
    for first in (1..=radius).step_by(2) {
        let near = full[center + first];
        let far = if first < radius {
            full[center + first + 1]
        } else {
            0.
        };
        pairs += 1;
        let offset = first as f32 + far / (near + far);
        for (slot, value) in [first as f32, offset, near, far].into_iter().enumerate() {
            params[12 + pairs * 4 + slot] = value.to_bits();
        }
    }
    params[8] = pairs as u32;
}

#[test]
fn paired_blur_taps_match_the_direct_kernel_with_transparent_edges() {
    let Some((device, queue)) = device() else {
        return;
    };
    let pixels = gradient_pixels();
    let sigma = 1.5;
    let weights = incular_rendering::gaussian_kernel_weights(sigma);
    let radius = (weights.len() - 1) as i32 / 2;
    // Shifted two pixels left, so the right side reads past the edge.
    for (axis, shift) in [(0_usize, -2_f32), (1, 0.), (0, 3.)] {
        let mut params = [0_u32; PARAM_WORDS];
        let direction = if axis == 0 { [1_f32, 0.] } else { [0., 1.] };
        let mut origin = [0_f32; 2];
        origin[axis] = shift;
        for (index, value) in [
            (0, origin[0]),
            (1, origin[1]),
            (2, 8.),
            (3, 8.),
            (4, 8.),
            (5, 8.),
            (6, direction[0]),
            (7, direction[1]),
        ] {
            params[index] = value.to_bits();
        }
        paired_kernel(sigma, &mut params);
        let actual = identity_pass(
            &device,
            &queue,
            built_in_shaders::BLUR_SHADER,
            bytemuck::cast_slice(&params),
            &pixels,
        );
        for y in 0..8_i32 {
            for x in 0..8_i32 {
                let mut expected = [0_f32; 4];
                for tap in -radius..=radius {
                    let mut position = [x as f32 - origin[0], y as f32 - origin[1]];
                    position[axis] += tap as f32;
                    let (sx, sy) = (position[0] as i32, position[1] as i32);
                    if !(0..8).contains(&sx) || !(0..8).contains(&sy) {
                        continue;
                    }
                    let weight = weights[(tap + radius) as usize];
                    let texel = &pixels[((sy * 8 + sx) * 4) as usize..][..4];
                    for channel in 0..4 {
                        expected[channel] += weight * f32::from(texel[channel]);
                    }
                }
                let pixel = &actual[((y * 8 + x) * 4) as usize..][..4];
                for (&actual, expected) in pixel.iter().zip(expected) {
                    assert!(
                        (f32::from(actual) - expected).abs() <= 2.,
                        "axis {axis} shift {shift}, pixel ({x}, {y}): {pixel:?} != {expected:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn box_downsample_averages_each_block_and_nothing_outside() {
    let Some((device, queue)) = device() else {
        return;
    };
    let pixels = gradient_pixels();
    // Factor 4 into 2x2 blocks, the blocks starting one pixel before the
    // source, so the first column and row of blocks straddle its edge.
    let mut params = [0_u32; PARAM_WORDS];
    for (index, value) in [
        (0, 1_f32),
        (1, 1.),
        (2, 8.),
        (3, 8.),
        (4, 2.),
        (5, 2.),
        (6, 4.),
        (7, 4.),
    ] {
        params[index] = value.to_bits();
    }
    params[9] = 3;
    let actual = identity_pass(
        &device,
        &queue,
        built_in_shaders::RESAMPLE_SHADER,
        bytemuck::cast_slice(&params),
        &pixels,
    );
    for y in 0..8_i32 {
        for x in 0..8_i32 {
            let (block_x, block_y) = (x / 4 * 4 - 1, y / 4 * 4 - 1);
            let mut expected = [0_f32; 4];
            for sy in block_y..block_y + 4 {
                for sx in block_x..block_x + 4 {
                    if !(0..8).contains(&sx) || !(0..8).contains(&sy) {
                        continue;
                    }
                    let texel = &pixels[((sy * 8 + sx) * 4) as usize..][..4];
                    for channel in 0..4 {
                        expected[channel] += f32::from(texel[channel]) / 16.;
                    }
                }
            }
            let pixel = &actual[((y * 8 + x) * 4) as usize..][..4];
            for (&actual, expected) in pixel.iter().zip(expected) {
                assert!(
                    (f32::from(actual) - expected).abs() <= 1.5,
                    "pixel ({x}, {y}): {pixel:?} != {expected:?}"
                );
            }
        }
    }
}

#[test]
fn affine_resampling_mode_4_samples_the_nearest_texel() {
    // transitions-003: `FilterQuality.none` on a transform's matrix filter
    // magnifies without filtering. A 2x magnification [0.5 0 0; 0 0.5 0]
    // reads source position (x + 0.5) / 2: bilinear (mode 2) blends
    // neighbours at odd outputs, nearest (mode 4) repeats each texel.
    let Some((device, queue)) = device() else {
        return;
    };
    let pixels = gradient_pixels();
    for mode in [2_u32, 4] {
        let mut params = [0_u32; PARAM_WORDS];
        for (index, value) in [
            (2, 8_f32),
            (3, 8.),
            (4, 8.),
            (5, 8.),
            (6, 1.),
            (7, 1.),
            (12, 0.5),
            (15, 0.5),
        ] {
            params[index] = value.to_bits();
        }
        params[9] = mode;
        let actual = identity_pass(
            &device,
            &queue,
            built_in_shaders::RESAMPLE_SHADER,
            bytemuck::cast_slice(&params),
            &pixels,
        );
        for y in 0..8 {
            for x in 0..8 {
                let u = (x as f32 + 0.5) / 2.;
                let v = (y as f32 + 0.5) / 2.;
                let (column, row, coverage) = if mode == 4 {
                    (u.floor(), v.floor(), 1.)
                } else {
                    // The first physical row and column each blend with a
                    // transparent texel outside the image in decal mode.
                    let coverage = (u + 0.5).min(1.) * (v + 0.5).min(1.);
                    ((u - 0.5).max(0.), (v - 0.5).max(0.), coverage)
                };
                let expected = [column * 29., row * 31., (column + row) * 15., 255.]
                    .map(|channel| (channel * coverage).round() as u8);
                let at = (y * 8 + x) * 4;
                let pixel = &actual[at..at + 4];
                assert!(
                    pixel.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 1),
                    "mode {mode}, at ({x}, {y}): {pixel:?} != {expected:?}"
                );
            }
        }
    }
}

#[test]
fn blur_readback_distinguishes_decal_clamp_repeat_and_mirror_at_an_edge() {
    let Some((device, queue)) = device() else {
        return;
    };
    let row = [
        [255, 0, 0, 255], // red at x=0
        [0, 255, 0, 255], // green at x=1
        [0, 0, 0, 255],
        [0, 0, 0, 255],
        [0, 0, 0, 255],
        [0, 0, 0, 255],
        [255, 255, 0, 255], // yellow at x=6
        [0, 0, 255, 255],   // blue at x=7
    ];
    let pixels = row.as_flattened().repeat(8);
    let mut params = [0_u32; PARAM_WORDS];
    for (word, value) in [
        (2, 8_f32),
        (3, 8.),
        (4, 8.),
        (5, 8.),
        (6, 1.),
        (12, 0.25),
        (16, 1.),
        (17, 4. / 3.),
        (18, 0.25),
        (19, 0.125),
    ] {
        params[word] = value.to_bits();
    }
    params[8] = 1;
    // Centre = 1/4, distance one = 1/4 each side, distance two = 1/8.
    // The opposite edge's blue/yellow distinguish repetition from mirroring.
    for (mode, address, expected) in [
        (0, wgpu::AddressMode::ClampToEdge, [64_u8, 64, 0, 159]),
        (1, wgpu::AddressMode::ClampToEdge, [159, 64, 0, 255]),
        (2, wgpu::AddressMode::Repeat, [96, 96, 64, 255]),
        (3, wgpu::AddressMode::MirrorRepeat, [128, 96, 0, 255]),
    ] {
        params[10] = mode;
        let output = effect_pass_with_address(
            &device,
            &queue,
            built_in_shaders::BLUR_SHADER,
            bytemuck::cast_slice(&params),
            &pixels,
            address,
        );
        for (&channel, expected) in output[..4].iter().zip(expected) {
            assert!(
                channel.abs_diff(expected) <= 1,
                "sampling mode {mode}, first pixel {:?}",
                &output[..4],
            );
        }
    }
}

#[test]
fn blur_downsample_obeys_the_source_edge_policy() {
    let Some((device, queue)) = device() else {
        return;
    };
    let row = [
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 0, 255],
        [0, 0, 0, 255],
        [0, 0, 0, 255],
        [0, 0, 0, 255],
        [255, 255, 0, 255],
        [0, 0, 255, 255],
    ];
    let pixels = row.as_flattened().repeat(8);
    let mut params = [0_u32; PARAM_WORDS];
    // The first output pixel averages source columns -2 and -1, rows 0 and 1.
    for (word, value) in [
        (0, 2_f32),
        (2, 8.),
        (3, 8.),
        (4, 8.),
        (5, 8.),
        (6, 2.),
        (7, 2.),
    ] {
        params[word] = value.to_bits();
    }
    params[9] = 3;
    for (mode, address, expected) in [
        (0, wgpu::AddressMode::ClampToEdge, [0_u8, 0, 0, 0]),
        (1, wgpu::AddressMode::ClampToEdge, [255, 0, 0, 255]),
        (2, wgpu::AddressMode::Repeat, [128, 128, 128, 255]),
        (3, wgpu::AddressMode::MirrorRepeat, [128, 128, 0, 255]),
    ] {
        params[10] = mode;
        let output = effect_pass_with_address(
            &device,
            &queue,
            built_in_shaders::RESAMPLE_SHADER,
            bytemuck::cast_slice(&params),
            &pixels,
            address,
        );
        for (&channel, expected) in output[..4].iter().zip(expected) {
            assert!(
                channel.abs_diff(expected) <= 1,
                "sampling mode {mode}, first pixel {:?}",
                &output[..4],
            );
        }
    }
}

#[test]
fn bounded_blur_masks_in_local_coordinates_and_normalizes_only_after_filtering() {
    let Some((device, queue)) = device() else {
        return;
    };
    // The kept region is a diagonal strip. The concealed blue samples are
    // fully opaque; the red samples are half covered, with a transparent hole.
    let pixels: Vec<u8> = (0_i32..8)
        .flat_map(|y| (0_i32..8).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            if (x, y) == (4, 3) {
                [0, 0, 0, 0]
            } else if (x - y).abs() <= 1 {
                [64, 0, 0, 128]
            } else {
                [0, 0, 255, 255]
            }
        })
        .collect();
    let mut mask = [0_u32; PARAM_WORDS];
    // Inverse affine: local x = device x - device y, local y = x + y.
    // The bounds contain x=[-1, 1], y=[4, 12] in local coordinates.
    for (word, value) in [
        (2, 8_f32),
        (3, 8.),
        (4, 8.),
        (5, 8.),
        (12, 1.),
        (13, 1.),
        (14, -1.),
        (15, 1.),
        (20, -1.),
        (21, 4.),
        (22, 1.),
        (23, 12.),
    ] {
        mask[word] = value.to_bits();
    }
    mask[9] = 5;
    let masked = identity_pass(
        &device,
        &queue,
        built_in_shaders::RESAMPLE_SHADER,
        bytemuck::cast_slice(&mask),
        &pixels,
    );
    let pixel = |bytes: &[u8], x: usize, y: usize| -> [u8; 4] {
        let offset = (y * 8 + x) * 4;
        bytes[offset..offset + 4].try_into().unwrap()
    };
    assert_eq!(pixel(&masked, 1, 3), [0, 0, 0, 0]);
    assert_eq!(pixel(&masked, 2, 3), [64, 0, 0, 128]);
    assert_eq!(pixel(&masked, 4, 3), [0, 0, 0, 0]);
    assert_eq!(pixel(&masked, 5, 3), [0, 0, 0, 0]);
    assert_eq!(pixel(&masked, 1, 1), [0, 0, 0, 0]);

    let mut gaussian = [0_u32; PARAM_WORDS];
    for (word, value) in [
        (2, 8_f32),
        (3, 8.),
        (4, 8.),
        (5, 8.),
        (6, 1.),
        (12, 0.5),
        (16, 1.),
        (17, 1.),
        (18, 0.25),
    ] {
        gaussian[word] = value.to_bits();
    }
    gaussian[8] = 1;
    gaussian[9] = 1;
    let filtered = identity_pass(
        &device,
        &queue,
        built_in_shaders::BLUR_SHADER,
        bytemuck::cast_slice(&gaussian),
        &masked,
    );
    // The neighboring transparent sample does not darken the result, and
    // output is not clipped to the source bounds (x=1 appears again).
    for x in 1..=4 {
        let actual = pixel(&filtered, x, 3);
        assert!(actual[0].abs_diff(128) <= 1, "x={x}: {actual:?}");
        assert_eq!(actual[1..], [0, 0, 255], "x={x}: {actual:?}");
    }
    assert_eq!(pixel(&filtered, 7, 3), [0, 0, 0, 0]);
}

#[test]
fn translated_magnifier_matrix_samples_its_focal_backdrop_on_the_gpu() {
    use incular_core::{Offset, Transform};
    use incular_rendering::backdrop_matrix_sampling;

    let Some((device, queue)) = device() else {
        return;
    };
    // The 4-by-4 lens is at (2,2); its (1,1) focal offset and 2x
    // magnification make a backdrop point (5,5) land at the lens center
    // (4,4). This uses the production conversion to device sample space.
    let stage = Transform::translation(Offset::new(2., 2.));
    let lens = Transform::translation(Offset::new(-4., -4.)).then(Transform::scale(2.));
    let sampling = backdrop_matrix_sampling(stage, lens, 1.).unwrap();
    assert_eq!(
        sampling.transform_point(Offset::new(4., 4.)),
        Offset::new(5., 5.)
    );

    let mut params = [0_u32; PARAM_WORDS];
    for (index, value) in [(2, 8_f32), (3, 8.), (4, 8.), (5, 8.), (6, 1.), (7, 1.)] {
        params[index] = value.to_bits();
    }
    params[9] = 2; // The production matrix backdrop pass uses linear resampling.
    for (bits, coefficient) in params[12..18].iter_mut().zip(sampling.coefficients()) {
        *bits = (coefficient as f32).to_bits();
    }
    let blue = [0, 0, 255, 255];
    let black = [0, 0, 0, 255];
    let pixels: Vec<u8> = (0..8)
        .flat_map(|y| (0..8).flat_map(move |x| if x >= 4 && y >= 4 { black } else { blue }))
        .collect();
    let raster = identity_pass(
        &device,
        &queue,
        built_in_shaders::RESAMPLE_SHADER,
        bytemuck::cast_slice(&params),
        &pixels,
    );
    for (x, y) in [(3, 3), (3, 4)] {
        let index = (y * 8 + x) * 4;
        assert_eq!(&pixels[index..index + 4], &blue);
        assert_eq!(&raster[index..index + 4], &black);
    }
}

#[test]
fn matrix_minification_reads_mip_levels_and_blends_between_them() {
    let Some((device, queue)) = device() else {
        return;
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("matrix mip source"),
        size: wgpu::Extent3d {
            width: 8,
            height: 8,
            depth_or_array_layers: 1,
        },
        mip_level_count: 3,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let striped = (0..64)
        .flat_map(|x| {
            if x % 4 == 3 {
                [0, 0, 255, 255]
            } else {
                [255, 0, 0, 255]
            }
        })
        .collect::<Vec<u8>>();
    queue.write_texture(
        texture.as_image_copy(),
        &striped,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(32),
            rows_per_image: Some(8),
        },
        wgpu::Extent3d {
            width: 8,
            height: 8,
            depth_or_array_layers: 1,
        },
    );
    let step_view = |level| {
        texture.create_view(&wgpu::TextureViewDescriptor {
            base_mip_level: level,
            mip_level_count: Some(1),
            ..Default::default()
        })
    };
    let mut encoder = device.create_command_encoder(&Default::default());
    for level in 1..=2 {
        let output = (8u32 >> level) as f32;
        let input = 2. * output;
        let mut params = [0u32; PARAM_WORDS];
        params[2..8].copy_from_slice(&[input, input, output, output, 1., 1.].map(f32::to_bits));
        params[9] = 7;
        record_effect(
            &device,
            &mut encoder,
            built_in_shaders::RESAMPLE_SHADER,
            bytemuck::cast_slice(&params),
            &step_view(level - 1),
            &step_view(level),
            wgpu::AddressMode::ClampToEdge,
            false,
        );
    }
    queue.submit(Some(encoder.finish()));
    let view = texture.create_view(&Default::default());
    let shader = built_in_shaders::RESAMPLE_SHADER;
    let run = |mode, lod: f32| {
        let mut params = [0u32; PARAM_WORDS];
        params[2..8].copy_from_slice(&[8f32, 8., 8., 8., 1., 1.].map(f32::to_bits));
        params[9] = mode;
        params[12] = 4f32.to_bits();
        params[15] = 1f32.to_bits();
        params[16] = (-1f32).to_bits();
        params[18] = lod.to_bits();
        read_effect(
            &device,
            &queue,
            shader,
            bytemuck::cast_slice(&params),
            &view,
            wgpu::AddressMode::ClampToEdge,
            true,
        )
    };
    let low = run(2, 0.);
    assert_eq!(&low[4..8], &[255, 0, 0, 255]);
    let medium = run(6, 2.);
    for (&actual, expected) in medium[4..8].iter().zip([191u8, 0, 63, 255]) {
        assert!(
            actual.abs_diff(expected) <= 1,
            "medium = {:?}",
            &medium[4..8]
        );
    }
    assert_eq!(
        &medium[12..16],
        &[0; 4],
        "mips cannot clamp finite filter coverage to infinity"
    );
    let fractional = run(6, 1.5);
    for (&actual, expected) in fractional[4..8].iter().zip([223u8, 0, 32, 255]) {
        assert!(
            actual.abs_diff(expected) <= 1,
            "fractional = {:?}",
            &fractional[4..8]
        );
    }

    // Feed the same quarter-scale backdrop mapping (DPR 1, unchanged
    // coordinates) through the production sampling shader on this capture.
    use incular_core::Transform;
    let backdrop = incular_rendering::backdrop_matrix_sampling(
        Transform::IDENTITY,
        Transform::scale_non_uniform(0.25, 1.),
        1.,
    )
    .unwrap();
    let sample_backdrop = |mode| {
        let mut params = [0u32; PARAM_WORDS];
        params[2..8].copy_from_slice(&[8f32, 8., 8., 8., 1., 1.].map(f32::to_bits));
        params[9] = mode;
        for (word, coefficient) in params[12..18].iter_mut().zip(backdrop.coefficients()) {
            *word = (coefficient as f32).to_bits();
        }
        params[18] = 2f32.to_bits();
        read_effect(
            &device,
            &queue,
            shader,
            bytemuck::cast_slice(&params),
            &view,
            wgpu::AddressMode::ClampToEdge,
            true,
        )
    };
    assert_eq!(&sample_backdrop(2)[..4], &[255, 0, 0, 255]);
    let medium = sample_backdrop(6);
    for (&actual, expected) in medium[..4].iter().zip([191u8, 0, 63, 255]) {
        assert!(
            actual.abs_diff(expected) <= 1,
            "backdrop medium = {:?}",
            &medium[..4]
        );
    }
}

#[test]
fn matrix_mip_reduction_preserves_even_and_odd_source_area() {
    let Some((device, queue)) = device() else {
        return;
    };
    let shader = built_in_shaders::RESAMPLE_SHADER;
    let mut params = [0u32; PARAM_WORDS];
    params[9] = 7;
    let striped = (0..64)
        .flat_map(|x| {
            if x % 8 == 2 {
                [0, 0, 255, 255]
            } else {
                [255, 0, 0, 255]
            }
        })
        .collect::<Vec<u8>>();
    // Only the first three columns and rows comprise the downsample source.
    // Its last column must contribute a third, not disappear on an odd edge.
    params[2..8].copy_from_slice(&[3f32, 3., 1., 1., 1., 1.].map(f32::to_bits));
    let frame = identity_pass(
        &device,
        &queue,
        shader,
        bytemuck::cast_slice(&params),
        &striped,
    );
    assert_eq!(&frame[..4], &[170, 0, 85, 255]);
    // The parity mode uses a triangular [1, 2, 1] footprint on odd
    // source axes; it still includes the third column.
    params[9] = 9;
    let triangular = identity_pass(
        &device,
        &queue,
        shader,
        bytemuck::cast_slice(&params),
        &striped,
    );
    assert_eq!(&triangular[..4], &[191, 0, 64, 255]);
    params[9] = 7;
    // For an even source, each pair contributes equally.
    params[2..8].copy_from_slice(&[4f32, 4., 2., 2., 1., 1.].map(f32::to_bits));
    let frame = identity_pass(
        &device,
        &queue,
        shader,
        bytemuck::cast_slice(&params),
        &striped,
    );
    assert_eq!(&frame[..4], &[255, 0, 0, 255]);
    assert!((127..=128).contains(&frame[16]));
    assert!((127..=128).contains(&frame[18]));
}

#[test]
fn high_matrix_quality_matches_pinned_cubic_edge_pixels() {
    let Some((device, queue)) = device() else {
        return;
    };
    let size = wgpu::Extent3d {
        width: 4,
        height: 4,
        depth_or_array_layers: 1,
    };
    let source = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("cubic matrix filter source"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let pixels = (0..16)
        .flat_map(|i| {
            if i % 4 < 2 {
                [255u8, 0, 0, 255]
            } else {
                [0u8, 0, 255, 255]
            }
        })
        .collect::<Vec<_>>();
    queue.write_texture(
        source.as_image_copy(),
        &pixels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(16),
            rows_per_image: Some(4),
        },
        size,
    );
    let view = source.create_view(&Default::default());
    let run = |mode, x_offset: f32| {
        let mut params = [0u32; PARAM_WORDS];
        params[2..8].copy_from_slice(&[4f32, 4., 8., 8., 1., 1.].map(f32::to_bits));
        params[9] = mode;
        params[12] = 0.5f32.to_bits();
        params[15] = 1f32.to_bits();
        params[16] = x_offset.to_bits();
        read_effect(
            &device,
            &queue,
            built_in_shaders::RESAMPLE_SHADER,
            bytemuck::cast_slice(&params),
            &view,
            wgpu::AddressMode::ClampToEdge,
            false,
        )
    };
    let low = run(2, 0.);
    let high = run(8, 0.);
    assert_eq!(&low[12..20], &[191, 0, 64, 255, 64, 0, 191, 255]);
    for (&actual, expected) in high[8..24].iter().zip([
        255u8, 0, 0, 255, 193, 0, 62, 255, 62, 0, 193, 255, 0, 0, 255, 255,
    ]) {
        assert!(
            actual.abs_diff(expected) <= 1,
            "cubic edge samples = {:?}",
            &high[8..24]
        );
    }
    assert_eq!(
        &run(8, 0.5)[28..32],
        &[0; 4],
        "cubic resampling cannot leak past source bounds"
    );
}

#[test]
fn separable_morphology_reads_channel_extrema_in_device_texels() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut pixels = vec![0; 8 * 8 * 4];
    for y in 0..8 {
        for x in 0..8 {
            let base = (y * 8 + x) * 4;
            let color = match (x, y) {
                (0, 0) => [0, 0, 120, 120],
                (4, 3) => [50, 70, 0, 90],
                (1..=3, 1..=5) => [80 + x as u8, 40, 20 + y as u8, 200],
                _ => [0; 4],
            };
            pixels[base..base + 4].copy_from_slice(&color);
        }
    }
    for (mode, dilate) in [(10, true), (11, false)] {
        for axis in 0..=1 {
            for offset in [0, 1] {
                let radius = 2 - axis;
                let mut params = [0u32; PARAM_WORDS];
                params[axis] = (offset as f32).to_bits();
                params[2..6].fill(8.0f32.to_bits());
                params[6 + axis] = 1.0f32.to_bits();
                params[8] = radius as u32;
                params[9] = mode;
                let actual = identity_pass(
                    &device,
                    &queue,
                    built_in_shaders::RESAMPLE_SHADER,
                    bytemuck::cast_slice(&params),
                    &pixels,
                );
                let mut expected = vec![0; pixels.len()];
                for y in 0..8 {
                    for x in 0..8 {
                        let mut extremum = [if dilate { 0 } else { 255 }; 4];
                        for tap in -(radius as i32)..=radius as i32 {
                            let mut p = [x, y];
                            p[axis] += tap - offset;
                            let color = if p.iter().all(|&v| (0..8).contains(&v)) {
                                let index = ((p[1] * 8 + p[0]) * 4) as usize;
                                pixels[index..index + 4].try_into().unwrap()
                            } else {
                                [0; 4]
                            };
                            for (out, sample) in extremum.iter_mut().zip(color) {
                                *out = if dilate {
                                    (*out).max(sample)
                                } else {
                                    (*out).min(sample)
                                };
                            }
                        }
                        let index = ((y * 8 + x) * 4) as usize;
                        expected[index..index + 4].copy_from_slice(&extremum);
                    }
                }
                assert_eq!(actual, expected, "mode={mode} axis={axis} offset={offset}");
            }
        }
    }
}
