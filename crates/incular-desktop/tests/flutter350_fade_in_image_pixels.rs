#![cfg(target_os = "linux")]

use std::time::Duration;

use incular_config::Constraints;
use incular_core::{Offset, Rect, Size, Transform, time::Instant};
use incular_image::ImageHandle;
use incular_rendering::{DisplayList, LayerTree};
use incular_runtime::Runtime;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{Curve, FadeInImage, FadeInImageTransition, Widget};

fn image(pixel: [u8; 4]) -> ImageHandle {
    ImageHandle::from_rgba8(2, 2, pixel.repeat(4)).unwrap()
}

fn capture(renderer: &mut WgpuRenderer, display: DisplayList, bounds: Rect) -> [u8; 4] {
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(display, bounds);
    tree.set_root(root);
    tree.set_children(root, vec![picture]);
    let scene = tree
        .record_offset_layer_for_image(root, bounds, 1.)
        .unwrap();
    let frame = renderer.capture_layer_image(&scene).unwrap();
    let at = ((frame.height / 2 * frame.width + frame.width / 2) * 4) as usize;
    frame.rgba8[at..at + 4].try_into().unwrap()
}

#[test]
fn fading_an_image_over_its_placeholder_keeps_opaque_pixels_on_real_wgpu() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(_) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => return,
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let blue = [0, 0, 255, 255];
    let red = [255, 0, 0, 255];
    let placeholder = image(blue);
    let target = image(red);
    let size = Size::new(32., 32.);
    let bounds = Rect::from_origin_size(Offset::ZERO, size);
    let constraints = Constraints::tight(size);
    let build = |target| -> Widget {
        FadeInImage::new(placeholder.clone(), target)
            .width(32.)
            .height(32.)
            .transition(FadeInImageTransition::FadeInOver)
            .fade_in_curve(Curve::Linear)
            .fade_in_duration(Duration::from_millis(50))
            .into()
    };
    let mut runtime = Runtime::new(build(None)).unwrap();
    let base = Instant::now();
    let sample = |runtime: &mut Runtime, renderer: &mut WgpuRenderer, ms| {
        let (list, _) = runtime
            .run_frame_at(constraints, base + Duration::from_millis(ms))
            .unwrap();
        capture(renderer, list, bounds)
    };
    assert_eq!(sample(&mut runtime, &mut renderer, 0), blue);
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, build(Some(target))).unwrap();
    assert_eq!(sample(&mut runtime, &mut renderer, 10), blue);
    assert_eq!(sample(&mut runtime, &mut renderer, 10), blue);
    let halfway = sample(&mut runtime, &mut renderer, 35);
    assert_eq!(halfway[3], 255);
    assert_eq!(halfway[1], 0);
    assert!(halfway[0].abs_diff(128) <= 1, "{halfway:?}");
    assert!(halfway[2].abs_diff(128) <= 1, "{halfway:?}");
    assert_eq!(sample(&mut runtime, &mut renderer, 60), red);
}
