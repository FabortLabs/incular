//! Readback of registered host texture frames through the retained wgpu scene.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use incular_config::Constraints;
use incular_core::Size;
use incular_image::ImageHandle;
use incular_rendering::FilterQuality;
use incular_runtime::Runtime;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{RepaintBoundary, Texture, TextureRegistry, Widget};

const SIZE: Size = Size {
    width: 4.,
    height: 2.,
};
const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const CLEAR: [u8; 4] = [0, 0, 0, 0];

fn renderer() -> WgpuRenderer {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(WgpuRenderer::new_headless())
        .expect("texture parity requires an actual Vulkan wgpu capture")
}

fn scene(registry: &TextureRegistry, texture: Texture) -> Widget {
    RepaintBoundary::new(registry.scope(texture)).into()
}

fn capture(runtime: &mut Runtime, renderer: &mut WgpuRenderer) -> Vec<[u8; 4]> {
    runtime.run_frame(Constraints::tight(SIZE)).unwrap();
    let root = runtime.tree().root().unwrap();
    let image = runtime
        .tree_mut()
        .record_repaint_boundary_for_image(root, 1.)
        .unwrap();
    let captured = renderer.capture_layer_image(&image).unwrap();
    assert_eq!((captured.width, captured.height), (4, 2));
    captured
        .rgba8
        .chunks_exact(4)
        .map(|pixel| pixel.try_into().unwrap())
        .collect()
}

#[test]
fn a_texture_samples_nearest_only_when_requested() {
    let mut renderer = renderer();
    let registry = TextureRegistry::new();
    let producer = registry.register(1).unwrap();
    let image = ImageHandle::from_rgba8(2, 1, [RED, BLUE].concat()).unwrap();
    assert!(producer.publish(image));
    let mut runtime = Runtime::new(scene(&registry, Texture::new(1))).unwrap();
    let linear = capture(&mut runtime, &mut renderer);
    assert_eq!(&linear[..4], &linear[4..]);
    assert_eq!(linear[0], RED);
    assert_eq!(linear[3], BLUE);
    assert!((linear[1][0] > linear[2][0]) && (linear[1][2] < linear[2][2]));
    for pixel in &linear[1..3] {
        assert!(pixel[0] > 0 && pixel[2] > 0 && pixel[3] == 255);
    }

    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(
            root,
            scene(
                &registry,
                Texture::new(1).filter_quality(FilterQuality::Low),
            ),
        )
        .unwrap();
    assert_eq!(capture(&mut runtime, &mut renderer), linear);
    runtime
        .schedule_update(
            root,
            scene(
                &registry,
                Texture::new(1).filter_quality(FilterQuality::None),
            ),
        )
        .unwrap();
    assert_eq!(
        capture(&mut runtime, &mut renderer),
        [RED, RED, BLUE, BLUE].repeat(2)
    );
}

#[test]
fn freeze_and_deregistration_change_real_texture_pixels() {
    let mut renderer = renderer();
    let registry = TextureRegistry::new();
    let producer = registry.register(1).unwrap();
    let mut runtime = Runtime::new(scene(&registry, Texture::new(1))).unwrap();
    assert_eq!(capture(&mut runtime, &mut renderer), [CLEAR; 8]);
    let red = ImageHandle::from_rgba8(1, 1, RED.to_vec()).unwrap();
    let red_pixels = red.downgrade();
    assert!(producer.publish(red));
    assert_eq!(capture(&mut runtime, &mut renderer), [RED; 8]);

    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, scene(&registry, Texture::new(1).freeze(true)))
        .unwrap();
    assert_eq!(capture(&mut runtime, &mut renderer), [RED; 8]);
    let blue = ImageHandle::from_rgba8(1, 1, BLUE.to_vec()).unwrap();
    let blue_pixels = blue.downgrade();
    assert!(producer.publish(blue));
    assert_eq!(capture(&mut runtime, &mut renderer), [RED; 8]);

    assert!(
        !red_pixels.is_dropped(),
        "the frozen picture still owns the old frame"
    );
    runtime
        .schedule_update(root, scene(&registry, Texture::new(1)))
        .unwrap();
    assert_eq!(capture(&mut runtime, &mut renderer), [BLUE; 8]);
    assert!(
        red_pixels.is_dropped(),
        "unfreezing releases the old CPU frame"
    );
    drop(producer);
    assert_eq!(capture(&mut runtime, &mut renderer), [CLEAR; 8]);
    assert!(
        blue_pixels.is_dropped(),
        "retirement releases the last frame"
    );
}
