#![cfg(not(incular_d3d11))]
use incular_wgpu::RendererError;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[path = "../src/deferred_pipeline.rs"]
mod deferred_pipeline;
use deferred_pipeline::DeferredPipeline;

const SHADER: &str = r#"
@vertex fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i), 0.0, 0.0, 1.0);
}
@fragment fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(1.0);
}
"#;

fn pipeline(device: &wgpu::Device, shader: &str) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("deferred pipeline fixture"),
        source: wgpu::ShaderSource::Wgsl(shader.into()),
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("deferred fixture"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::TextureFormat::Rgba8Unorm.into())],
        }),
        multiview_mask: None,
        cache: None,
    })
}

#[test]
fn first_use_is_shared_and_validation_failures_are_cached_without_panicking() {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
        .expect("headless adapter");
    let (device, _) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        memory_hints: wgpu::MemoryHints::MemoryUsage,
        ..Default::default()
    }))
    .expect("headless device");
    let creations = Arc::new(AtomicUsize::new(0));
    let count = creations.clone();
    let pipeline_device = device.clone();
    let deferred = DeferredPipeline::new(&device, "valid fixture", false, move |_| {
        count.fetch_add(1, Ordering::SeqCst);
        pipeline(&pipeline_device, SHADER)
    });
    let second_window = deferred.clone();
    assert!(!deferred.is_created());
    assert_eq!(creations.load(Ordering::SeqCst), 0);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                second_window.get().expect("shared compilation");
            });
        }
    });
    assert!(deferred.is_created());
    assert_eq!(creations.load(Ordering::SeqCst), 1);
    assert!(std::ptr::eq(
        deferred.get().unwrap(),
        second_window.get().unwrap()
    ));
    // A fixed stencil contract has one form regardless of the pass.
    assert!(std::ptr::eq(
        deferred.get_for(false).unwrap(),
        deferred.get().unwrap()
    ));
    assert_eq!(creations.load(Ordering::SeqCst), 1);

    // Content pipelines compile each stencil form lazily and separately.
    let forms = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = forms.clone();
    let pipeline_device = device.clone();
    let optional = DeferredPipeline::new(&device, "optional fixture", true, move |stenciled| {
        seen.lock().unwrap().push(stenciled);
        pipeline(&pipeline_device, SHADER)
    });
    optional.get_for(false).expect("stencil-free form");
    assert!(optional.is_created());
    assert_eq!(*forms.lock().unwrap(), [false]);
    optional.get().expect("stenciled form");
    optional.get_for(false).expect("cached stencil-free form");
    assert_eq!(*forms.lock().unwrap(), [false, true]);

    let failures = Arc::new(AtomicUsize::new(0));
    let count = failures.clone();
    let pipeline_device = device.clone();
    let invalid = DeferredPipeline::new(&device, "invalid fixture", false, move |_| {
        count.fetch_add(1, Ordering::SeqCst);
        pipeline(&pipeline_device, "invalid WGSL")
    });
    for entry in [&invalid, &invalid.clone()] {
        match entry.get() {
            Err(RendererError::PipelineCreation { label, reason }) => {
                assert_eq!(label, "invalid fixture");
                assert!(!reason.is_empty());
            }
            other => panic!("expected labeled validation error: {other:?}"),
        }
    }
    assert!(!invalid.is_created());
    assert_eq!(failures.load(Ordering::SeqCst), 1);
}

#[test]
fn warming_builds_both_stencil_forms_off_thread_once() {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
        .expect("headless adapter");
    let (device, _) =
        pollster::block_on(adapter.request_device(&Default::default())).expect("headless device");
    let creations = Arc::new(AtomicUsize::new(0));
    let count = creations.clone();
    let pipeline_device = device.clone();
    let deferred = DeferredPipeline::new(&device, "warmed fixture", true, move |_| {
        count.fetch_add(1, Ordering::SeqCst);
        pipeline(&pipeline_device, SHADER)
    });
    deferred_pipeline::warm(&[&deferred]);
    // The warm-up runs on its own thread: wait for it without drawing.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while creations.load(Ordering::SeqCst) < 2 {
        assert!(std::time::Instant::now() < deadline, "warm-up never ran");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    deferred.get_for(false).expect("warmed stencil-free form");
    deferred.get_for(true).expect("warmed stenciled form");
    assert_eq!(
        creations.load(Ordering::SeqCst),
        2,
        "draws reuse warmed pipelines"
    );
}

#[test]
fn visible_work_joins_only_its_own_prediction_and_never_waits_for_the_worker_slot() {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, _) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    let gate = Arc::new(deferred_pipeline::Prediction::default());
    let (started, entered) = std::sync::mpsc::channel();
    let (release, resume) = std::sync::mpsc::channel();
    let resume = std::sync::Mutex::new(resume);
    let d = device.clone();
    let first = DeferredPipeline::new(&device, "predicted", true, move |stencil| {
        assert!(!stencil);
        started.send(()).unwrap();
        resume
            .lock()
            .unwrap()
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap();
        pipeline(&d, SHADER)
    });
    let d = device.clone();
    let second = DeferredPipeline::new(&device, "unrelated", true, move |_| pipeline(&d, SHADER));
    first.try_prepare(&gate, None);
    entered
        .recv_timeout(std::time::Duration::from_secs(10))
        .unwrap();
    assert!(!first.resolved_without_stencil());
    second.try_prepare(&gate, None);
    assert!(!second.is_created());
    second.get_for(false).unwrap();
    std::thread::scope(|scope| {
        let visible = scope.spawn(|| first.get_for(false).unwrap());
        release.send(()).unwrap();
        assert!(std::ptr::eq(
            visible.join().unwrap(),
            first.get_for(false).unwrap()
        ));
    });
    assert!(first.resolved_without_stencil());
    assert!(entered.try_recv().is_err());
}
