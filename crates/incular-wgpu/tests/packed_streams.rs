//! Real instance writes and readbacks through a mixed set of draw pipelines.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]
use incular_core::{Color, Offset, Rect, Size};
use incular_image::ImageHandle;
use incular_platform::PhysicalSize;
use incular_rendering::{
    Brush, CornerRadii, DisplayList, FillRule, GradientStops, ImageSampling, LinearGradient,
    PaintCommand, Path, RRect,
};
use incular_wgpu::{FrameOutcome, WgpuRenderer};
use std::sync::Arc;
use std::time::Duration;

fn scene(n: usize, selected: Option<usize>, shift: u8, image: &ImageHandle) -> DisplayList {
    let mut list = DisplayList::new();
    let mut path = Path::builder();
    path.move_to(Offset::new(0., 5.))
        .quadratic_to(Offset::new(6., -3.), Offset::new(12., 5.))
        .quadratic_to(Offset::new(6., 13.), Offset::new(0., 5.))
        .close();
    let path = Arc::new(path.build());
    for kind in 0..5 {
        if selected.is_some_and(|s| s != kind) {
            continue;
        }
        for i in 0..n {
            let p = Offset::new(
                (i % 16) as f32 * 16. + 1.25,
                (kind * 4 + i / 16) as f32 * 16. + 1.75,
            );
            let rect = Rect::from_origin_size(p, Size::new(12., 12.));
            let color = Color::rgba((i as u8).wrapping_add(shift), 129, 233, 177);
            let command = match kind {
                0 => PaintCommand::Rect {
                    rect: Rect::from_origin_size(Offset::new(p.x.floor(), p.y.floor()), rect.size),
                    color,
                },
                1 | 2 => PaintCommand::RRect {
                    rrect: RRect::new(rect, CornerRadii::uniform(3.25)),
                    brush: if kind == 1 {
                        Brush::Solid(color)
                    } else {
                        Brush::LinearGradient(LinearGradient::new(
                            Offset::ZERO,
                            Offset::new(256., 128.),
                            GradientStops::even(&[Color::WHITE, Color::rgba(90, 22, 45, 172)]),
                        ))
                    },
                },
                3 => PaintCommand::Image {
                    image: image.clone(),
                    source: Rect::from_origin_size(Offset::ZERO, Size::new(2., 2.)),
                    destination: rect,
                    sampling: ImageSampling::Linear,
                    is_anti_alias: i % 2 == 0,
                    opacity: 0.63,
                },
                _ => {
                    list.push(PaintCommand::PushTransform {
                        transform: incular_core::Transform::translation(p),
                    });
                    PaintCommand::FillPath {
                        path: path.clone(),
                        brush: Brush::Solid(color),
                        fill_rule: FillRule::NonZero,
                    }
                }
            };
            list.push(command);
            if kind == 4 {
                list.push(PaintCommand::PopTransform);
            }
        }
    }
    list
}

fn frame(gpu: &mut WgpuRenderer, list: &DisplayList) -> (u64, Vec<u8>) {
    let before = gpu.counters().buffer_upload_bytes;
    gpu.request_capture();
    assert!(matches!(
        gpu.render(list, 1.).unwrap(),
        FrameOutcome::Presented(_)
    ));
    (
        gpu.counters().buffer_upload_bytes - before,
        gpu.take_capture().unwrap().unwrap().rgba8,
    )
}

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(mut gpu) => {
            gpu.resize(PhysicalSize::new(257, 321));
            Some(gpu)
        }
        Err(e) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No GPU: {e}");
            None
        }
        Err(e) => panic!("GPU required: {e}"),
    }
}

#[test]
fn mixed_stream_strides_and_reuse() {
    let image = ImageHandle::from_rgba8(2, 2, vec![122; 16]).unwrap();
    // Position + color, rounded solid, gradient, image, path, then a mixed draw.
    // The dense patch begins/ends at the first/last different aligned word.
    let recolor = |stride: u64| 63 * stride + 4;
    for (kind, stride, patch) in [
        (Some(0), 20, recolor(20)),
        (Some(1), 80, recolor(80)),
        (Some(2), 116, 0),
        (Some(3), 76, 0),
        (Some(4), 104, recolor(104)),
        (
            None,
            20 + 80 + 116 + 76 + 104,
            recolor(20) + recolor(80) + recolor(104),
        ),
    ] {
        let Some(mut gpu) = renderer() else { return };
        let (small, _) = frame(&mut gpu, &scene(32, kind, 0, &image));
        let Some(mut gpu) = renderer() else { return };
        let list = scene(64, kind, 0, &image);
        let (cold, first) = frame(&mut gpu, &list);
        let (warm, second) = frame(&mut gpu, &list);
        assert!(first == second);
        let (dense, changed) = frame(&mut gpu, &scene(64, kind, 109, &image));
        assert_eq!(cold - small, 32 * stride, "{kind:?}");
        assert_eq!(warm, 0, "{kind:?}");
        assert_eq!(dense, patch, "{kind:?}");
        assert_eq!(first != changed, patch != 0, "{kind:?}");
        let (restore, original) = frame(&mut gpu, &list);
        assert_eq!(restore, dense);
        assert!(original == first);
    }
}

#[test]
fn composite_upload() {
    let Some(mut gpu) = renderer() else { return };
    let mut list = DisplayList::new();
    let rect = Rect::from_origin_size(Offset::new(20., 12.), Size::new(12., 12.));
    list.push(PaintCommand::PushOpacity {
        layer: incular_rendering::LayerId::canvas_group(1),
        alpha: 0.5,
        generation: 0,
        bounds: rect,
    });
    for color in [Color::WHITE, Color::rgba(122, 60, 222, 177)] {
        list.push(PaintCommand::Rect { rect, color });
    }
    list.push(PaintCommand::PopOpacity);
    let before = gpu.counters();
    let (cold, pixels) = frame(&mut gpu, &list);
    let (warm, other) = frame(&mut gpu, &list);
    assert!(pixels == other);
    assert_eq!(cold, 2 * 20 + 104);
    assert_eq!(warm, 0);
    assert_eq!(
        gpu.counters().offscreen_composite_draws - before.offscreen_composite_draws,
        2
    );
}

// Hardware UNORM expansion may differ by an ULP. Check the actual shader
// against the previous CPU normalization across every byte/alpha pair.
#[test]
fn premultiplied_path_colors_are_bit_exact() {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let Ok(adapter) =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
    else {
        assert_ne!(
            std::env::var("INCULAR_WGPU_REQUIRE_GPU").as_deref(),
            Ok("1"),
            "GPU required for path color"
        );
        return;
    };
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
    let source = concat!(
        include_str!("../src/path_color.wgsl"),
        r"
@group(0) @binding(0) var<storage,read_write> results: array<vec4<f32>>;
@compute @workgroup_size(64) fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let c = path_color(vec4<u32>(id.x, 255u-id.x, 128u, id.y));
    results[id.y*256u+id.x] = vec4<f32>(c.rgb*c.a,c.a);
}
"
    );
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("path color"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("path color"),
        layout: None,
        module: &module,
        entry_point: Some("main"),
        compilation_options: Default::default(),
        cache: None,
    });
    let size = 256 * 256 * 16;
    let output = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("path colors"),
        size,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("path colors readback"),
        size,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: output.as_entire_binding(),
        }],
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bindings, &[]);
        pass.dispatch_workgroups(4, 256, 1);
    }
    encoder.copy_buffer_to_buffer(&output, 0, &readback, 0, size);
    let submission = queue.submit(Some(encoder.finish()));
    readback
        .slice(..)
        .map_async(wgpu::MapMode::Read, |result| result.unwrap());
    device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(Duration::from_secs(10)),
        })
        .unwrap();
    let mapped = readback.slice(..).get_mapped_range().unwrap();
    for (i, actual) in bytemuck::cast_slice::<_, [f32; 4]>(&mapped)
        .iter()
        .enumerate()
    {
        let r = i as u8;
        let color = Color::rgba(r, 255 - r, 128, (i / 256) as u8);
        let expected = incular_rendering::premultiplied_working_rgba(color);
        assert_eq!(
            actual.map(f32::to_bits),
            expected.map(f32::to_bits),
            "{color:?}"
        );
    }
}
