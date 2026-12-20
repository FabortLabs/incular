//! The vertex shaders' slot motion (`slot_table.wgsl`) evaluates a slot
//! animation exactly as `incular_rendering` does on the CPU: the table's
//! layout, the clock, both curves, and the ends of the animation.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use std::time::Duration;

use incular_core::time::Instant;
use incular_rendering::{SlotCurve, SlotTiming};
use wgpu::util::DeviceExt;

const EASE: SlotCurve = SlotCurve::Cubic {
    x1: 0.25,
    y1: 0.1,
    x2: 0.25,
    y2: 1.,
};

/// Evaluates `slot_motion` for slots 1..=`count` of `table` on the GPU.
fn evaluate(table: &[[f32; 4]], count: u32) -> Option<Vec<[f32; 4]>> {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let Ok(adapter) =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
    else {
        assert_ne!(
            std::env::var("INCULAR_WGPU_REQUIRE_GPU").as_deref(),
            Ok("1"),
            "GPU required for slot motion"
        );
        return None;
    };
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
    let source = format!(
        "@group(0) @binding(0) var<uniform> slot_table: array<vec4<f32>, 1024>;\nfn slot_read(i:u32) -> vec4<f32> {{return slot_table[i];}}\n{}\n{}",
        include_str!("../src/slot_table.wgsl"),
        r"
@group(0) @binding(1) var<storage, read_write> motions: array<vec4<f32>>;
@compute @workgroup_size(1) fn main(@builtin(global_invocation_id) id: vec3<u32>) {
  let motion = slot_motion(id.x + 1u);
  motions[id.x] = vec4<f32>(motion.offset, motion.opacity, 0.);
}
"
    );
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("slot motion"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("slot motion"),
        layout: None,
        module: &module,
        entry_point: Some("main"),
        compilation_options: Default::default(),
        cache: None,
    });
    let mut entries = vec![[0_f32; 4]; 1024];
    entries[..table.len()].copy_from_slice(table);
    let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("slot table"),
        contents: bytemuck::cast_slice(&entries),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let size = u64::from(count) * 16;
    let output = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("motions"),
        size,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("motions readback"),
        size,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: output.as_entire_binding(),
            },
        ],
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bindings, &[]);
        pass.dispatch_workgroups(count, 1, 1);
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
    let motions = bytemuck::cast_slice(&mapped).to_vec();
    Some(motions)
}

/// One animated slot as the renderer writes it: moving by `from` to `to`
/// (device offset and opacity factor minus one) over `start..start+duration`
/// seconds.
fn animated(
    from: [f32; 3],
    to: [f32; 3],
    start: f32,
    duration: f32,
    curve: SlotCurve,
) -> [[f32; 4]; 4] {
    let (kind, control) = match curve {
        SlotCurve::Linear => (0., [0.; 4]),
        SlotCurve::Cubic { x1, y1, x2, y2 } => (1., [x1, y1, x2, y2]),
    };
    [
        [from[0], from[1], from[2], 1.],
        [to[0], to[1], to[2], kind],
        [start, duration, 0., 0.],
        control,
    ]
}

fn close(actual: [f32; 4], expected: [f32; 3], what: &str) {
    for (actual, expected) in actual.iter().zip(expected) {
        assert!(
            (actual - expected).abs() < 1e-4,
            "{what}: {actual:?} != {expected:?}"
        );
    }
}

#[test]
fn slot_motion_matches_the_cpu_evaluation() {
    // The frame time, in seconds since the epoch, sits in slot zero.
    let time = 1.5;
    let mut table = vec![[0_f32; 4]; 4];
    table[1][0] = time;
    let slots = [
        // Halfway through a linear move.
        animated([10., 0., 0.], [30., 20., 0.], 0.5, 2., SlotCurve::Linear),
        // Halfway through an eased fade.
        animated([0., 0., -0.5], [0., 0., 0.5], 1., 1., EASE),
        // Before its start, and after its end.
        animated([1., 2., 0.], [9., 9., 0.], 2., 1., SlotCurve::Linear),
        animated([1., 2., 0.], [9., 9., 0.], 0., 1., EASE),
        // A zero duration has ended once it started.
        animated([1., 2., 0.], [9., 9., 0.], 1.5, 0., SlotCurve::Linear),
    ];
    for slot in slots {
        table.extend(slot);
    }
    // A slot that holds still.
    table.extend([[5., -5., -0.25, 0.], [0.; 4], [0.; 4], [0.; 4]]);
    for mode in [3., 4.] {
        table.extend([
            [10., 0., 3., mode],
            [0., 1., -1., 0.],
            [0.5, 2., 30., 20.],
            [0.25, 0.1, 0.25, 1.],
        ]);
    }
    table.extend(animated(
        [1., 2., 0.],
        [9., 9., 0.],
        2.,
        0.,
        SlotCurve::Linear,
    ));
    let Some(motions) = evaluate(&table, 9) else {
        return;
    };

    let epoch = Instant::now();
    let at = |seconds: f32| epoch + Duration::from_secs_f32(seconds);
    let progress = |start: f32, duration: f32, curve| {
        SlotTiming {
            start: at(start),
            duration: Duration::from_secs_f32(duration),
            curve,
        }
        .progress(at(time))
    };
    let linear = progress(0.5, 2., SlotCurve::Linear);
    assert!((linear - 0.5).abs() < 1e-6);
    close(
        motions[0],
        [10. + 20. * linear, 20. * linear, 1.],
        "linear move",
    );
    let eased = progress(1., 1., EASE);
    close(motions[1], [0., 0., 0.5 + eased], "eased fade");
    close(motions[2], [1., 2., 1.], "before the start");
    close(motions[3], [9., 9., 1.], "after the end");
    close(motions[4], [9., 9., 1.], "zero duration");
    close(motions[8], [1., 2., 1.], "before a delayed jump");
    close(motions[5], [5., -5., 0.75], "still");
    close(motions[6], [20., 10., 1.], "linear affine origin");
    close(
        motions[7],
        [10. + 20. * eased, 20. * eased, 1.],
        "eased affine origin",
    );
}
