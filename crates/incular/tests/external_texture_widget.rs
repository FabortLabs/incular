//! `Texture` widgets over GPU frames: what they show, and what a new frame
//! costs the widget tree.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use std::sync::{Arc, Mutex};

use incular::wgpu::{
    GpuDevice, GpuTexture, WgpuRenderer, external_texture,
    wgpu::{self as gpu_api, TextureDescriptor, TextureFormat, TextureUsages},
};
use incular_config::Constraints;
use incular_core::Size;
use incular_image::ImageHandle;
use incular_runtime::{FrameStats, Runtime};
use incular_widgets::{RepaintBoundary, Texture, TextureRegistry, Widget};

const SIZE: Size = Size {
    width: 4.,
    height: 2.,
};
const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const CLEAR: [u8; 4] = [0; 4];

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for texture widget readback: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

fn fill(texture: &GpuTexture, texel: [u8; 4]) {
    texture.gpu().queue().write_texture(
        texture.texture().as_image_copy(),
        &texel,
        gpu_api::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: None,
        },
        texture.texture().size(),
    );
}

fn solid(gpu: &GpuDevice, texel: [u8; 4]) -> GpuTexture {
    let texture = gpu
        .create_texture(&TextureDescriptor {
            label: None,
            size: Default::default(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu_api::TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::COPY_DST,
            view_formats: &[],
        })
        .unwrap();
    fill(&texture, texel);
    texture
}

fn scene(registry: &TextureRegistry, texture: Texture) -> Widget {
    RepaintBoundary::new(registry.scope(texture)).into()
}

struct View {
    runtime: Runtime,
    renderer: WgpuRenderer,
}

impl View {
    /// Runs a frame and expects `color` everywhere.
    #[track_caller]
    fn shows(&mut self, color: [u8; 4]) -> FrameStats {
        let (_, stats) = self.runtime.run_frame(Constraints::tight(SIZE)).unwrap();
        let root = self.runtime.tree().root().unwrap();
        let image = self
            .runtime
            .tree_mut()
            .record_repaint_boundary_for_image(root, 1.)
            .unwrap();
        let captured = self.renderer.capture_layer_image(&image).unwrap();
        assert_eq!(captured.rgba8.as_chunks::<4>().0, [color; 8]);
        stats
    }

    fn update(&mut self, widget: Widget) {
        let root = self.runtime.tree().root().unwrap();
        self.runtime.schedule_update(root, widget).unwrap();
    }
}

#[test]
fn gpu_frames_repaint_live_textures_and_leave_frozen_ones_alone() {
    let Some(renderer) = renderer() else {
        return;
    };
    let gpu = renderer.shared_context().gpu().clone();
    let registry = TextureRegistry::new();
    let producer = registry.register(1).unwrap();
    let mut view = View {
        runtime: Runtime::new(scene(&registry, Texture::new(1))).unwrap(),
        renderer,
    };
    view.shows(CLEAR);
    assert!(!producer.mark_frame_available(), "no external texture yet");

    let current = Arc::new(Mutex::new(solid(&gpu, RED)));
    let source = Arc::clone(&current);
    producer.set_external_texture(external_texture(move |_: &GpuDevice, _| {
        Some(source.lock().unwrap().clone())
    }));
    assert!(view.runtime.frame_requested());
    view.shows(RED);
    assert!(!view.runtime.frame_requested());

    // Written in place, then swapped.
    for swap in [false, true] {
        if swap {
            *current.lock().unwrap() = solid(&gpu, BLUE);
        } else {
            fill(&current.lock().unwrap(), GREEN);
        }
        assert!(producer.mark_frame_available());
        assert!(view.runtime.frame_requested());
        let stats = view.shows(if swap { BLUE } else { GREEN });
        assert_eq!(stats.rebuilt_elements, 0);
        assert_eq!(stats.laid_out_render_objects, 0);
    }

    view.update(scene(&registry, Texture::new(1).freeze(true)));
    view.shows(BLUE);
    // Even a write to the very texture on screen does not reach it.
    fill(&current.lock().unwrap(), RED);
    assert!(producer.mark_frame_available());
    assert!(!view.runtime.frame_requested());
    view.shows(BLUE);
    view.update(scene(&registry, Texture::new(1)));
    view.shows(RED);

    // CPU images and GPU frames replace each other.
    assert!(producer.publish(ImageHandle::from_rgba8(1, 1, GREEN.to_vec()).unwrap()));
    view.shows(GREEN);
    assert!(!producer.mark_frame_available());

    drop(producer);
    view.shows(CLEAR);
}

#[test]
fn unregistering_blanks_a_gpu_texture_even_when_frozen() {
    let Some(renderer) = renderer() else {
        return;
    };
    let gpu = renderer.shared_context().gpu().clone();
    for freeze in [false, true] {
        let registry = TextureRegistry::new();
        let producer = registry.register(1).unwrap();
        let texture = solid(&gpu, RED);
        producer.set_external_texture(external_texture(move |_: &GpuDevice, _| {
            Some(texture.clone())
        }));
        let notifier = producer.notifier();
        let mut view = View {
            runtime: Runtime::new(scene(&registry, Texture::new(1).freeze(freeze))).unwrap(),
            renderer: pollster::block_on(WgpuRenderer::new_headless_with_shared(
                renderer.shared_context(),
            ))
            .unwrap(),
        };
        view.shows(RED);
        drop(producer);
        view.shows(CLEAR);
        assert!(!notifier.mark_frame_available(), "the producer is gone");
    }
}

#[test]
fn a_frozen_texture_waits_for_the_first_frame() {
    let Some(renderer) = renderer() else {
        return;
    };
    let gpu = renderer.shared_context().gpu().clone();
    let registry = TextureRegistry::new();
    let producer = registry.register(1).unwrap();
    let ready = Arc::new(Mutex::new(None));
    let source = Arc::clone(&ready);
    producer.set_external_texture(external_texture(move |_: &GpuDevice, _| {
        source.lock().unwrap().clone()
    }));
    let mut view = View {
        runtime: Runtime::new(scene(&registry, Texture::new(1).freeze(true))).unwrap(),
        renderer,
    };
    view.shows(CLEAR);
    *ready.lock().unwrap() = Some(solid(&gpu, GREEN));
    assert!(producer.mark_frame_available());
    view.shows(GREEN);
    *ready.lock().unwrap() = Some(solid(&gpu, BLUE));
    producer.mark_frame_available();
    view.shows(GREEN);
}

#[test]
fn another_thread_announces_frames_through_the_dispatcher() {
    let Some(renderer) = renderer() else {
        return;
    };
    let gpu = renderer.shared_context().gpu().clone();
    let registry = TextureRegistry::new();
    let producer = registry.register(1).unwrap();
    let texture = solid(&gpu, RED);
    let decoded = texture.clone();
    producer.set_external_texture(external_texture(move |_: &GpuDevice, _| {
        Some(texture.clone())
    }));
    let mut view = View {
        runtime: Runtime::new(scene(&registry, Texture::new(1))).unwrap(),
        renderer,
    };
    view.shows(RED);
    let notifier = producer.notifier();
    assert_eq!(notifier, producer.notifier());
    let dispatcher = view.runtime.dispatcher();
    std::thread::spawn(move || {
        fill(&decoded, BLUE);
        assert!(
            !notifier.mark_frame_available(),
            "only the UI thread has the producer"
        );
        dispatcher.dispatch(move |_| {
            assert!(notifier.mark_frame_available());
        });
    })
    .join()
    .unwrap();
    view.shows(BLUE);
}
