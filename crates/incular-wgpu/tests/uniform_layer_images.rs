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

#[test]
fn shared_texel_is_charged_once_and_released_after_recordings_drop() {
    let Some(mut gpu) = renderer() else { return };
    let color = Color::rgba(20, 144, 237, 255);
    let (outer, sources) = grid(50, 256., color);
    let cold = gpu.counters();
    let expected = gpu.capture_layer_image(&outer).unwrap();
    let c = gpu.counters();
    assert_eq!(layer_usage(&gpu), (1, 4));
    assert_eq!(gpu.owned_layer_image_count(), 1);
    assert_eq!(
        c.offscreen_color_texture_creations - cold.offscreen_color_texture_creations,
        2
    );
    assert_eq!(c.queue_submissions - cold.queue_submissions, 1);
    assert_pixels(&expected, &gpu.capture_layer_image(&outer).unwrap());
    assert_eq!(layer_usage(&gpu), (1, 4));
    drop(outer);
    drop(sources);
    gpu.trim_idle();
    assert_eq!(layer_usage(&gpu), (0, 0));
    assert_eq!(gpu.owned_layer_image_count(), 0);
    // An explicit caller-owned full capture is not reduced or evicted.
    let src = solid(32., 24., 1., color, false);
    let image = gpu.submit_layer_image(&src).unwrap();
    assert_eq!(image.physical_size(), (32, 24));
    let context = gpu.shared_context();
    context.trim_memory_pressure([&mut gpu]);
    assert!(
        image
            .read_rgba8()
            .unwrap()
            .rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .all(|&p| p == [20, 144, 237, 255])
    );
}

#[test]
fn unique_colors_and_shared_cache_limit_keep_bytes_and_pixels_exact() {
    let Some(mut gpu) = renderer() else { return };
    let mut list = DisplayList::new();
    let mut sources = Vec::new();
    for i in 0..70 {
        let color = Color::rgba(i as u8, 200, 100, 255);
        let image = solid(64., 64., 1., color, false);
        list.push(PaintCommand::LayerImage {
            image: image.clone(),
            destination: rect(i as f32, 0., 1., 1.),
        });
        sources.push(image);
    }
    // The first color reuses the same texel; an uncommon color beyond
    // the sharing cap gets a tiny unshared resource, never a big texture.
    for i in [0, 69] {
        let image = solid(64., 64., 1., Color::rgba(i as u8, 200, 100, 255), false);
        list.push(PaintCommand::LayerImage {
            image: image.clone(),
            destination: rect((if i == 0 { 70 } else { 71 }) as f32, 0., 1., 1.),
        });
        sources.push(image);
    }
    let outer = scene(list, rect(0., 0., 72., 1.), 1.);
    let a = gpu.capture_layer_image(&outer).unwrap();
    for (i, pixel) in a.rgba8.as_chunks::<4>().0.iter().enumerate() {
        assert_eq!(
            *pixel,
            [
                if i == 70 {
                    0
                } else if i == 71 {
                    69
                } else {
                    i as u8
                },
                200,
                100,
                255
            ]
        );
    }
    assert_eq!(layer_usage(&gpu), (71, 71 * 4));
    let context = gpu.shared_context();
    context.trim_memory_pressure([&mut gpu]);
    assert_eq!(layer_usage(&gpu), (0, 0));
    assert_pixels(&a, &gpu.capture_layer_image(&outer).unwrap());
    assert_eq!(layer_usage(&gpu), (71, 71 * 4));
}

fn opacity_image(image: Arc<LayerImageScene>, alpha: f32) -> LayerImageScene {
    let bounds = rect(0., 0., 80., 60.);
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let mut back = DisplayList::new();
    back.push(PaintCommand::Rect {
        rect: bounds,
        color: Color::rgba(91, 12, 70, 151),
    });
    let back = tree.create_picture(back, bounds);
    let opacity = tree.create_opacity(alpha);
    let area = rect(8.25, 9.75, 43.5, 31.5);
    let mut list = DisplayList::new();
    list.push(PaintCommand::PushClip {
        rect: rect(10., 8., 41., 32.),
    });
    list.push(PaintCommand::LayerImage {
        image,
        destination: area,
    });
    list.push(PaintCommand::PopClip);
    let picture = tree.create_picture(list, area);
    tree.set_children(opacity, vec![picture]);
    tree.set_children(root, vec![back, opacity]);
    tree.set_root(root);
    tree.record_offset_layer_for_image(root, bounds, 1.5)
        .unwrap()
}

#[test]
fn opacity_rounding_and_clipped_fractional_destination_are_exact() {
    let Some(mut gpu) = renderer() else { return };
    for color in [
        Color::rgba(1, 127, 255, 255),
        Color::rgba(13, 70, 96, 255),
        Color::rgba(251, 199, 5, 255),
        Color::WHITE,
    ] {
        let single = solid(40., 32., 1.5, color, false);
        let full = solid(40., 32., 1.5, color, true);
        for alpha in [1. / 255., 0.3, 127. / 255., 128. / 255., 0.95] {
            assert_pixels(
                &gpu.capture_layer_image(&opacity_image(single.clone(), alpha))
                    .unwrap(),
                &gpu.capture_layer_image(&opacity_image(full.clone(), alpha))
                    .unwrap(),
            );
        }
    }
}

#[test]
fn translucent_partial_cropped_or_fractional_sources_keep_full_rasters() {
    let Some(mut gpu) = renderer() else { return };
    let bounds = rect(0., 0., 32., 16.);
    let opaque = Color::rgba(25, 120, 194, 255);
    let mut partial = DisplayList::new();
    partial.push(PaintCommand::Rect {
        rect: rect(0., 0., 30., 15.),
        color: opaque,
    });
    let mut clip = DisplayList::new();
    clip.push(PaintCommand::PushClip {
        rect: rect(2., 1., 28., 14.),
    });
    clip.push(PaintCommand::Rect {
        rect: bounds,
        color: opaque,
    });
    clip.push(PaintCommand::PopClip);
    let mut crop = DisplayList::new();
    crop.push(PaintCommand::Rect {
        rect: bounds,
        color: opaque,
    });
    for src in [
        solid(32., 16., 1., Color::rgba(25, 120, 194, 128), false),
        solid(15.25, 11.25, 1.5, opaque, false),
        Arc::new(scene(partial, bounds, 1.)),
        Arc::new(scene(clip, bounds, 1.)),
        Arc::new(scene(crop, rect(1., 1., 32., 16.), 1.)),
    ] {
        let (w, h) = src.physical_size();
        let outer = placed(src.clone(), Transform::IDENTITY, 1.);
        let a = gpu.capture_layer_image(&outer).unwrap();
        assert_eq!(layer_usage(&gpu), (1, u64::from(w) * u64::from(h) * 4));
        assert_pixels(&a, &gpu.capture_layer_image(&outer).unwrap());
        drop(outer);
        drop(src);
        gpu.trim_idle();
        assert_eq!(layer_usage(&gpu), (0, 0));
    }
}
