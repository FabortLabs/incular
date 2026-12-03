#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Offset, Rect, Size, Transform};
use incular_image::ImageHandle;
use incular_rendering::{Canvas, DisplayList, ImageSampling, LayerTree, RRect};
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
    capture_picture(renderer, canvas.finish(), destination, transform, dpr)
}

fn capture_picture(
    renderer: &mut WgpuRenderer,
    list: DisplayList,
    destination: Rect,
    transform: Transform,
    dpr: f64,
) -> CapturedFrame {
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let transformed = tree.create_transform(transform);
    let picture = tree.create_picture(list, destination);
    tree.set_children(root, vec![transformed]);
    tree.set_children(transformed, vec![picture]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, rect(0., 0., 8., 8.), dpr)
        .unwrap();
    renderer.capture_layer_image(&scene).unwrap()
}

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for image-edge readback: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

#[test]
fn coverage_follows_fractional_physical_pixels_without_an_extra_border() {
    let Some(mut renderer) = renderer() else {
        return;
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

#[test]
fn axis_aligned_hard_edges_snap_the_coverage_but_not_the_image_samples() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let clear = [0, 0, 0, 0];
    let red = [255, 0, 0, 255];
    let blue = [0, 0, 255, 255];
    let expected = [
        [clear, red, blue, clear, clear],
        [clear, red, [64, 0, 191, 255], clear, clear],
        [clear, clear, red, blue, clear],
        [clear, clear, [128, 0, 128, 255], blue, clear],
        [clear, clear, red, blue, clear],
        [clear, clear, [191, 0, 64, 255], blue, clear],
    ];
    for vertical in [false, true] {
        let (w, h) = if vertical { (1, 2) } else { (2, 1) };
        let source =
            ImageHandle::from_rgba8(w, h, [255, 0, 0, 255, 0, 0, 255, 255].to_vec()).unwrap();
        for dpr in [1., 2.] {
            let unit = (1. / dpr) as f32;
            let mut rows = Vec::new();
            for shift in [0.25, 0.5, 0.75] {
                for sampling in [ImageSampling::Nearest, ImageSampling::Linear] {
                    let mut canvas = Canvas::default();
                    let (x, y) = if vertical {
                        (unit, 2. * unit)
                    } else {
                        (2. * unit, unit)
                    };
                    let destination = rect(x, y, w as f32 * unit, h as f32 * unit);
                    canvas.image_with_edge_antialiasing(
                        source.clone(),
                        rect(0., 0., w as f32, h as f32),
                        destination,
                        sampling,
                        false,
                    );
                    let shift = shift * unit;
                    let offset = if vertical {
                        Offset::new(0., shift)
                    } else {
                        Offset::new(shift, 0.)
                    };
                    let got = capture_picture(
                        &mut renderer,
                        canvas.finish(),
                        destination,
                        Transform::translation(offset),
                        dpr,
                    );
                    rows.push([1, 2, 3, 4, 5].map(|pixel| {
                        let (x, y) = if vertical { (1, pixel) } else { (pixel, 1) };
                        let start = ((y * got.width + x) * 4) as usize;
                        <[u8; 4]>::try_from(&got.rgba8[start..start + 4]).unwrap()
                    }));
                }
            }
            assert_eq!(rows, expected, "vertical={vertical}, dpr={dpr}");
        }
    }
}

#[test]
fn only_exact_device_aligned_image_clips_elide_fractional_coverage() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let source = ImageHandle::from_rgba8(1, 1, vec![0, 0, 255, 128]).unwrap();
    let draw = |renderer: &mut WgpuRenderer, left, dpr, nested| {
        let mut canvas = Canvas::default();
        canvas.save_clip_rrect(RRect::uniform(rect(left, 2., 3., 3.), 0.));
        if nested {
            canvas.save_clip_rrect(RRect::uniform(rect(3., 2., 3., 3.), 0.));
        }
        let dest = rect(0., 0., 8., 8.);
        canvas.image_with_edge_antialiasing(
            source.clone(),
            rect(0., 0., 1., 1.),
            dest,
            ImageSampling::Linear,
            false,
        );
        if nested {
            canvas.restore();
        }
        canvas.restore();
        capture_picture(renderer, canvas.finish(), dest, Transform::IDENTITY, dpr)
    };
    let pixel = |frame: &CapturedFrame, x, y| {
        let at = ((y * frame.width + x) * 4) as usize;
        <[u8; 4]>::try_from(&frame.rgba8[at..at + 4]).unwrap()
    };
    let clear = [0, 0, 0, 0];
    let fill = [0, 0, 255, 128];
    let half = [0, 0, 255, 64];
    let before = renderer.counters().pixel_aligned_clip_elisions;

    let aligned = draw(&mut renderer, 2., 1., false);
    assert_eq!(renderer.counters().pixel_aligned_clip_elisions, before + 1);
    assert_eq!(
        [1, 2, 4, 5].map(|x| pixel(&aligned, x, 3)),
        [clear, fill, fill, clear]
    );

    let fractional = draw(&mut renderer, 2.5, 1., false);
    assert_eq!(renderer.counters().pixel_aligned_clip_elisions, before + 1);
    assert_eq!(
        [1, 2, 3, 4, 5, 6].map(|x| pixel(&fractional, x, 3)),
        [clear, half, fill, fill, half, clear]
    );

    // Logical fractional coordinates are not necessarily fractional device pixels.
    let aligned_2x = draw(&mut renderer, 2.5, 2., false);
    assert_eq!(renderer.counters().pixel_aligned_clip_elisions, before + 2);
    assert_eq!(
        [4, 5, 10, 11].map(|x| pixel(&aligned_2x, x, 6)),
        [clear, fill, fill, clear]
    );
    let fractional_2x = draw(&mut renderer, 2.25, 2., false);
    assert_eq!(renderer.counters().pixel_aligned_clip_elisions, before + 2);
    assert_eq!(
        [3, 4, 5, 9, 10, 11].map(|x| pixel(&fractional_2x, x, 6)),
        [clear, half, fill, fill, half, clear]
    );
    // An aligned inner clip may elide its own AA, but not its parent's.
    let nested = draw(&mut renderer, 2.5, 1., true);
    assert_eq!(renderer.counters().pixel_aligned_clip_elisions, before + 3);
    assert_eq!(
        [2, 3, 4, 5, 6].map(|x| pixel(&nested, x, 3)),
        [clear, fill, fill, half, clear],
    );
}
