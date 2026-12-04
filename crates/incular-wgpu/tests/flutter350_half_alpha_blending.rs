//! Isolate attachment blend precision from widget and border geometry.
#![cfg(not(target_arch = "wasm32"))]

use std::{borrow::Cow, sync::mpsc, time::Duration};

const SOURCE: &str = r#"
@vertex
fn vertex(@builtin(vertex_index) id: u32) -> @builtin(position) vec4<f32> {
    let points = array(vec2(-1., -1.), vec2(3., -1.), vec2(-1., 3.));
    return vec4(points[id], 0., 1.);
}
@fragment fn straight_half() -> @location(0) vec4<f32> {
    return vec4(0., 0., 1., .5);
}
@fragment fn straight_packed() -> @location(0) vec4<f32> {
    return vec4(0., 0., 1., 128. / 255.);
}
@fragment fn premultiplied_half() -> @location(0) vec4<f32> {
    return vec4(0., 0., .5, .5);
}
@fragment fn single_rounding() -> @location(0) vec4<f32> {
    return vec4(.5, .5, 1., 1.);
}
"#;

fn render(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    bytes_per_pixel: usize,
) -> Vec<u8> {
    let size = wgpu::Extent3d {
        width: 4,
        height: 1,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("half alpha precision control"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let colors = [
        ("straight_half", Some(wgpu::BlendState::ALPHA_BLENDING)),
        ("straight_packed", Some(wgpu::BlendState::ALPHA_BLENDING)),
        (
            "premultiplied_half",
            Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        ),
        ("single_rounding", None),
    ];
    let pipelines = colors.map(|(entry, blend)| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(entry),
            layout: None,
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
    });
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("half alpha readback"),
        size: 256,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        for (x, pipeline) in (0..size.width).zip(&pipelines) {
            pass.set_scissor_rect(x, 0, 1, 1);
            pass.set_pipeline(pipeline);
            pass.draw(0..3, 0..1);
        }
    }
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(256),
                rows_per_image: Some(1),
            },
        },
        size,
    );
    let index = queue.submit([encoder.finish()]);
    let (send, recv) = mpsc::sync_channel(1);
    readback.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = send.send(r);
    });
    device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(index),
            timeout: Some(Duration::from_secs(10)),
        })
        .unwrap();
    recv.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
    let bytes = readback.slice(..).get_mapped_range().unwrap();
    bytes[..size.width as usize * bytes_per_pixel].to_vec()
}

#[test]
fn compare_float_and_unorm_attachment_source_over() {
    use wgpu::TextureFormat::{Rgba8Unorm, Rgba16Float};
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let Ok(adapter) =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
    else {
        assert!(
            std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none(),
            "GPU required"
        );
        return;
    };
    assert!(
        adapter
            .get_texture_format_features(Rgba16Float)
            .flags
            .contains(wgpu::TextureFormatFeatureFlags::BLENDABLE),
        "RGBA16Float must support source-over"
    );
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("exact and packed alpha controls"),
        source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(SOURCE)),
    });
    let unorm = render(&device, &queue, &shader, Rgba8Unorm, 4);
    let float = render(&device, &queue, &shader, Rgba16Float, 8);
    let f16: Vec<u16> = float
        .as_chunks::<2>()
        .0
        .iter()
        .map(|bytes| u16::from_le_bytes(*bytes))
        .collect();
    eprintln!(
        "{:?}: RGBA8 {unorm:?}; RGBA16F {f16:x?}",
        adapter.get_info()
    );
    const HALF: u16 = 0x3800;
    const ONE: u16 = 0x3c00;
    let half = &[HALF, HALF, ONE, ONE];
    assert_eq!(&f16[..4], half);
    assert_eq!(&f16[8..12], half);
    assert_eq!(&f16[12..], half);
    // 127/255 is inexact in f16. Either adjacent representable result
    // still rounds to 127, unlike the exact 0.5 above.
    assert_eq!(f16[4], f16[5]);
    assert!(matches!(f16[4], 0x37f7 | 0x37f8));
    assert_eq!(&f16[6..8], &[ONE, ONE]);
    // UNORM8 blend precision can be backend dependent. A replacement draw
    // quantizes once and does not rely on fixed-function blending.
    assert_eq!(&unorm[12..], &[128, 128, 255, 255]);
    for pixel in unorm[..12].as_chunks::<4>().0 {
        assert_eq!(pixel[0], pixel[1]);
        assert!((127..=128).contains(&pixel[0]));
        assert_eq!(&pixel[2..], &[255, 255]);
    }
}
