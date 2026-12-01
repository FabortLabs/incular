#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Offset, Rect, Size, Transform};
use incular_image::ImageHandle;
use incular_rendering::{Canvas, ImageSampling, LayerTree};
use incular_wgpu::{CapturedFrame, WgpuRenderer};

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

fn capture(
    renderer: &mut WgpuRenderer,
    image: &ImageHandle,
    destination: Rect,
    transform: Transform,
    antialias: bool,
    dpr: f64,
) -> CapturedFrame {
    let mut canvas = Canvas::default();
    canvas.image_with_edge_antialiasing(
        image.clone(),
        rect(0., 0., 1., 1.),
        destination,
        ImageSampling::Linear,
        antialias,
    );
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let transformed = tree.create_transform(transform);
    let picture = tree.create_picture(canvas.finish(), destination);
    tree.set_children(root, vec![transformed]);
    tree.set_children(transformed, vec![picture]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, rect(0., 0., 8., 8.), dpr)
        .unwrap();
    renderer.capture_layer_image(&scene).unwrap()
}

#[test]
fn coverage_follows_fractional_physical_pixels_without_an_extra_border() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for image-edge readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let image = ImageHandle::from_rgba8(1, 1, [0, 0, 255, 128]).unwrap();
    let destination = rect(2.25, 2.25, 2.5, 2.5);
    for dpr in [1., 2.] {
        let draw = |renderer: &mut WgpuRenderer, destination, transform, antialias| {
            capture(renderer, &image, destination, transform, antialias, dpr)
        };
        let frame = draw(&mut renderer, destination, Transform::IDENTITY, true);
        let mirrored = draw(
            &mut renderer,
            rect(-4.75, 2.25, 2.5, 2.5),
            Transform::scale_non_uniform(-1., 1.),
            true,
        );
        assert_eq!(frame.rgba8, mirrored.rgba8);
        let hard = draw(&mut renderer, destination, Transform::IDENTITY, false);
        let min = destination.origin.x * dpr as f32;
        let max = (destination.origin.x + destination.size.width) * dpr as f32;
        let alpha = |x: u32, y: u32| {
            let area = |axis: u32| {
                let start = axis as f32;
                ((start + 1.).min(max) - start.max(min)).max(0.)
            };
            (128. * area(x) * area(y)).round() as u8
        };
        for y in 0..frame.height {
            for x in 0..frame.width {
                let offset = ((y * frame.width + x) * 4) as usize;
                let sample = &frame.rgba8[offset..offset + 4];
                let expected = alpha(x, y);
                if expected == 0 {
                    assert_eq!(sample, &[0, 0, 0, 0], "outside at {dpr} ({x},{y})");
                } else {
                    assert_eq!(&sample[..3], &[0, 0, 255], "straight color");
                    assert_eq!(sample[3], expected, "{dpr} ({x},{y})");
                }
                assert!(matches!(hard.rgba8[offset + 3], 0 | 128));
            }
        }
        assert_ne!(frame.rgba8, hard.rgba8);
    }
}
