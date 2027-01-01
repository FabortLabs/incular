//! Actual retained-image resource accounting and byte-exact readback.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{DisplayList, LayerImageScene, LayerTree, PaintCommand};
use incular_wgpu::{CapturedFrame, WgpuRenderer};
use std::{sync::Arc, time::Instant};

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(w, h))
}

fn scene(list: DisplayList, bounds: Rect, ratio: f64) -> LayerImageScene {
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(list, bounds);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    tree.record_offset_layer_for_image(root, bounds, ratio)
        .unwrap()
}

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(gpu) => Some(gpu),
        Err(e) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer: {e}");
            None
        }
        Err(e) => panic!("Required renderer: {e}"),
    }
}

fn solid(w: f32, h: f32, ratio: f64, color: Color, force_full: bool) -> Arc<LayerImageScene> {
    let bounds = rect(0., 0., w, h);
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: bounds,
        color,
    });
    if force_full {
        // An additional transparent source-over draw is a mathematical
        // no-op, including on fractional antialiased source borders.
        list.push(PaintCommand::Rect {
            rect: bounds,
            color: Color::TRANSPARENT,
        });
    }
    Arc::new(scene(list, bounds, ratio))
}

fn layer_usage(gpu: &WgpuRenderer) -> (u64, u64) {
    gpu.memory_usage()
        .iter()
        .find(|e| e.name == "Retained layer images")
        .map_or((0, 0), |e| (e.count, e.bytes))
}

fn grid(count: usize, side: f32, color: Color) -> (LayerImageScene, Vec<Arc<LayerImageScene>>) {
    let mut list = DisplayList::new();
    let sources = (0..count)
        .map(|_| solid(side, side, 1., color, false))
        .collect::<Vec<_>>();
    for (i, image) in sources.iter().enumerate() {
        list.push(PaintCommand::LayerImage {
            image: image.clone(),
            destination: rect((i % 25) as f32 * 3., (i / 25) as f32 * 3., 3., 3.),
        });
    }
    (
        scene(list, rect(0., 0., 75., count.div_ceil(25) as f32 * 3.), 1.),
        sources,
    )
}

#[test]
#[ignore = "explicit retained layer texture measurement"]
fn uniform_recording_cost() {
    let color = Color::rgba(37, 108, 197, 255);
    for side in [256., 512.] {
        for count in [1, 50, 500] {
            let Some(mut gpu) = renderer() else { return };
            let (outer, sources) = grid(count, side, color);
            if count == 1 {
                eprintln!("recording: {:?}", sources[0].display_list().commands());
            }
            let start = Instant::now();
            let captured = gpu.capture_layer_image(&outer).unwrap();
            for pixel in captured
                .rgba8
                .as_chunks::<4>()
                .0
                .iter()
                .take(count.min(25) * 3)
            {
                assert_eq!(*pixel, [color.red, color.green, color.blue, 255]);
            }
            let c = gpu.counters();
            let (n, bytes) = layer_usage(&gpu);
            eprintln!(
                "uniform {count}x{side}²: {n} retained textures {bytes} B, {} owned rasters, {} texture creations, {} queue submits, {} draws, {} us",
                gpu.owned_layer_image_count(),
                c.offscreen_color_texture_creations,
                c.queue_submissions,
                c.draw_calls,
                start.elapsed().as_micros()
            );
            let warm = gpu.capture_layer_image(&outer).unwrap();
            assert_eq!(warm.rgba8, captured.rgba8);
            let a = gpu.counters();
            eprintln!(
                "warm: {} new textures {} submits {} draws",
                a.offscreen_color_texture_creations - c.offscreen_color_texture_creations,
                a.queue_submissions - c.queue_submissions,
                a.draw_calls - c.draw_calls
            );
            drop(outer);
            drop(sources);
            // Release the renderer, which owns its independent image cache.
            drop(gpu);
        }
    }
}

fn placed(image: Arc<LayerImageScene>, transform: Transform, ratio: f64) -> LayerImageScene {
    let mut list = DisplayList::new();
    list.push(PaintCommand::Rect {
        rect: rect(0., 0., 90., 70.),
        color: Color::rgba(150, 20, 70, 173),
    });
    list.push(PaintCommand::PushTransform { transform });
    list.push(PaintCommand::LayerImage {
        image,
        destination: rect(12.25, 7.5, 48.5, 39.25),
    });
    list.push(PaintCommand::PopTransform);
    list.push(PaintCommand::Rect {
        rect: rect(32., 18., 12., 19.),
        color: Color::rgba(9, 210, 50, 73),
    });
    scene(list, rect(0., 0., 90., 70.), ratio)
}

fn assert_pixels(a: &CapturedFrame, b: &CapturedFrame) {
    assert_eq!((a.width, a.height), (b.width, b.height));
    assert!(
        a.rgba8 == b.rgba8,
        "pixel mismatch at byte {:?}",
        a.rgba8.iter().zip(&b.rgba8).position(|(a, b)| a != b)
    );
}

#[test]
fn one_fill_and_full_texture_reference_match_pixels() {
    let Some(mut gpu) = renderer() else { return };
    for (width, height, ratio) in [(64., 32., 1.), (32., 20., 1.5), (15.25, 11.25, 1.5)] {
        let color = Color::rgba(45, 129, 213, 255);
        let single = solid(width, height, ratio, color, false);
        let full = solid(width, height, ratio, color, true);
        for (transform, scale) in [
            (Transform::IDENTITY, 1.),
            (
                Transform::from_coefficients([-1., 0., 0., 1., 80., 2.]),
                1.5,
            ),
            (
                Transform::from_coefficients([0., 1., -1., 0., 68., -3.]),
                2.,
            ),
            (
                Transform::translation(Offset::new(15., 0.)).then(Transform::rotation(0.2)),
                1.,
            ),
        ] {
            assert_pixels(
                &gpu.capture_layer_image(&placed(single.clone(), transform, scale))
                    .unwrap(),
                &gpu.capture_layer_image(&placed(full.clone(), transform, scale))
                    .unwrap(),
            );
        }
        // Explicit capture still produces every source pixel (including
        // the partial outer texel of a nonintegral source).
        let a = gpu.submit_layer_image(&single).unwrap();
        assert_eq!(a.physical_size(), single.physical_size());
        assert_pixels(
            &a.read_rgba8().unwrap(),
            &gpu.capture_layer_image(&full).unwrap(),
        );
    }
}
