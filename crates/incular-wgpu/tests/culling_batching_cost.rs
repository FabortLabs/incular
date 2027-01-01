//! Production render work probes for conservative culling/batching, paired
//! with independent full-render/geometry readbacks, not name-only tests.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_platform::PhysicalSize;
use incular_rendering::{DisplayList, LayerImageScene, LayerTree, PaintCommand, RRect};
use incular_text::{TextAlign, TextEngine, TextStyle};
use incular_wgpu::{CapturedFrame, FrameOutcome, WgpuRenderer};
use std::{sync::Arc, time::Instant};

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(w, h))
}
fn renderer(w: u32, h: u32) -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(mut g) => {
            g.resize(PhysicalSize::new(w, h));
            Some(g)
        }
        Err(e) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No GPU: {e}");
            None
        }
        Err(e) => panic!("GPU required: {e}"),
    }
}
fn capture(g: &mut WgpuRenderer, list: &DisplayList, scale: f64) -> CapturedFrame {
    g.request_capture();
    assert!(matches!(
        g.render(list, scale).unwrap(),
        FrameOutcome::Presented(_)
    ));
    g.take_capture().unwrap().unwrap()
}
fn same(a: &CapturedFrame, b: &CapturedFrame) {
    assert_eq!((a.width, a.height), (b.width, b.height));
    assert!(
        a.rgba8 == b.rgba8,
        "readback mismatch: first byte {:?}",
        a.rgba8.iter().zip(&b.rgba8).position(|(a, b)| a != b)
    );
}
fn fill(list: &mut DisplayList, r: Rect, c: Color) {
    list.push(PaintCommand::Rect { rect: r, color: c });
}
fn colored(i: usize) -> Color {
    Color::rgba(
        (i * 13 % 252 + 3) as u8,
        (i * 19 % 241 + 7) as u8,
        (i * 11 % 239 + 11) as u8,
        if i % 3 == 0 { 145 } else { 255 },
    )
}

#[test]
fn adjacent_hard_scissor_cells() {
    let Some(mut gpu) = renderer(640, 400) else {
        return;
    };
    let mut fresh = renderer(640, 400).unwrap();
    for scale in [1., 1.5] {
        for n in [1, 100, 1000] {
            let mut list = DisplayList::new();
            let mut reference = DisplayList::new();
            for i in 0..n {
                let cell = rect((i % 40) as f32 * 10., (i / 40) as f32 * 10., 10., 10.);
                let ink = rect(cell.origin.x + 2., cell.origin.y + 2., 6., 6.);
                list.push(PaintCommand::PushClip { rect: cell });
                fill(&mut list, ink, colored(i));
                list.push(PaintCommand::PopClip);
                fill(&mut reference, ink, colored(i));
            }
            let b = gpu.counters();
            let t = Instant::now();
            let a = capture(&mut gpu, &list, scale);
            let elapsed = t.elapsed();
            let e = gpu.counters();
            same(&a, &capture(&mut fresh, &reference, scale));
            assert_eq!(e.draw_breakdown.rectangles - b.draw_breakdown.rectangles, 1);
            eprintln!(
                "scissors n={n} dpr={scale} draws={} rects={} upload={} wall_ms={:.3}",
                e.draw_breakdown.rectangles - b.draw_breakdown.rectangles,
                e.rectangle_instances - b.rectangle_instances,
                e.buffer_upload_bytes - b.buffer_upload_bytes,
                elapsed.as_secs_f64() * 1000.
            );
        }
    }
    // Overflowing and edge-touching rectangles must keep original clips;
    // the independent oracle is their mathematically clipped geometry.
    let mut list = DisplayList::new();
    let mut reference = DisplayList::new();
    for i in 0..100 {
        let x = (i % 20) as f32 * 16.;
        let y = (i / 20) as f32 * 16.;
        let clip = rect(x, y, 12., 12.);
        list.push(PaintCommand::PushClip { rect: clip });
        fill(&mut list, rect(x - 2., y + 2., 8., 8.), colored(i));
        list.push(PaintCommand::PopClip);
        fill(&mut reference, rect(x, y + 2., 6., 8.), colored(i));
    }
    let b = gpu.counters();
    same(
        &capture(&mut gpu, &list, 1.),
        &capture(&mut fresh, &reference, 1.),
    );
    let e = gpu.counters();
    assert_eq!(
        e.draw_breakdown.rectangles - b.draw_breakdown.rectangles,
        100
    );
    eprintln!(
        "clipped negative draws={}",
        e.draw_breakdown.rectangles - b.draw_breakdown.rectangles
    );
}

#[test]
#[ignore = "explicit GPU work measurement; run with --include-ignored"]
fn covering_fill_work() {
    let Some(mut gpu) = renderer(1920, 1080) else {
        return;
    };
    let mut fresh = renderer(1920, 1080).unwrap();
    for (w, h, scale) in [(1920, 1080, 1.), (3840, 2160, 1.5)] {
        gpu.resize(PhysicalSize::new(w, h));
        fresh.resize(PhysicalSize::new(w, h));
        let full = rect(0., 0., w as f32 / scale as f32, h as f32 / scale as f32);
        for color in [
            Color::rgba(17, 91, 207, 255),
            Color::rgba(127, 128, 129, 255),
            Color::rgba(17, 91, 207, 128),
        ] {
            let mut list = DisplayList::new();
            let mut reference = DisplayList::new();
            fill(&mut list, full, color);
            reference.push(PaintCommand::PushClip { rect: full });
            fill(&mut reference, full, color);
            reference.push(PaintCommand::PopClip);
            for l in [&mut list, &mut reference] {
                fill(l, rect(6., 8., 30., 22.), Color::rgba(239, 33, 100, 130));
                l.push(PaintCommand::RRect {
                    rrect: RRect::new(
                        rect(42., 12., 27., 25.),
                        incular_rendering::CornerRadii::uniform(4.),
                    ),
                    brush: incular_rendering::Brush::Solid(Color::rgba(23, 200, 40, 180)),
                });
            }
            let b = gpu.counters();
            let t = Instant::now();
            let a = capture(&mut gpu, &list, scale);
            let elapsed = t.elapsed();
            let e = gpu.counters();
            same(&a, &capture(&mut fresh, &reference, scale));
            assert_eq!(
                e.rectangle_instances - b.rectangle_instances,
                if color.alpha == 255 { 1 } else { 2 }
            );
            eprintln!(
                "fill {w}x{h} dpr={scale} alpha={} rects={} draws={} upload={} wall_ms={:.3}",
                color.alpha,
                e.rectangle_instances - b.rectangle_instances,
                e.draw_calls - b.draw_calls,
                e.buffer_upload_bytes - b.buffer_upload_bytes,
                elapsed.as_secs_f64() * 1000.
            );
        }
    }
}

fn recording(
    commands: impl IntoIterator<Item = PaintCommand>,
    bounds: Rect,
    dpr: f64,
) -> Arc<LayerImageScene> {
    let mut tree = LayerTree::new();
    let mut picture = DisplayList::new();
    for c in commands {
        picture.push(c);
    }
    let leaf = tree.create_picture(picture, bounds);
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![leaf]);
    tree.set_root(root);
    Arc::new(
        tree.record_offset_layer_for_image(root, bounds, dpr)
            .unwrap(),
    )
}

#[test]
fn cold_invisible_layer_images_and_reveal() {
    let Some(mut gpu) = renderer(256, 256) else {
        return;
    };
    let mut fresh = renderer(256, 256).unwrap();
    let sources: Vec<_> = (0..100)
        .map(|i| {
            recording(
                [PaintCommand::Rect {
                    rect: rect(0., 0., 16., 16.),
                    color: colored(i),
                }],
                rect(0., 0., 16., 16.),
                1.,
            )
        })
        .collect();
    let mut hidden = DisplayList::new();
    for (i, image) in sources.iter().enumerate() {
        let dst = match i % 3 {
            0 => rect(4., 4., 0., 16.),
            1 => rect(270., 4., 16., 16.),
            _ => rect(4., 4., 16., 16.),
        };
        if i % 3 == 2 {
            hidden.push(PaintCommand::PushClip {
                rect: rect(270., 4., 5., 5.),
            });
        }
        hidden.push(PaintCommand::LayerImage {
            image: image.clone(),
            destination: dst,
        });
        if i % 3 == 2 {
            hidden.push(PaintCommand::PopClip);
        }
    }
    let b = gpu.counters();
    let t = Instant::now();
    let a = capture(&mut gpu, &hidden, 1.);
    let elapsed = t.elapsed();
    let e = gpu.counters();
    same(&a, &capture(&mut fresh, &DisplayList::new(), 1.));
    assert_eq!(gpu.owned_layer_image_count(), 0);
    assert_eq!(e.queue_submissions - b.queue_submissions, 1);
    assert_eq!(e.draw_calls - b.draw_calls, 0);
    eprintln!(
        "hidden unique=100 owned={} submits={} draws={} wall_ms={:.3}",
        gpu.owned_layer_image_count(),
        e.queue_submissions - b.queue_submissions,
        e.draw_calls - b.draw_calls,
        elapsed.as_secs_f64() * 1000.
    );
    let mut reveal = hidden.clone();
    reveal.push(PaintCommand::LayerImage {
        image: sources[4].clone(),
        destination: rect(12., 8., 16., 16.),
    });
    let mut expected = DisplayList::new();
    fill(&mut expected, rect(12., 8., 16., 16.), colored(4));
    same(
        &capture(&mut gpu, &reveal, 1.),
        &capture(&mut fresh, &expected, 1.),
    );
    assert_eq!(gpu.owned_layer_image_count(), 1);
    eprintln!("one revealed owned={}", gpu.owned_layer_image_count());
    let mut visible = DisplayList::new();
    let mut oracle = DisplayList::new();
    for (i, image) in sources.iter().enumerate() {
        let dst = rect((i % 10) as f32 * 20., (i / 10) as f32 * 20., 16., 16.);
        visible.push(PaintCommand::LayerImage {
            image: image.clone(),
            destination: dst,
        });
        fill(&mut oracle, dst, colored(i));
    }
    let b = gpu.counters();
    let a = capture(&mut gpu, &visible, 1.);
    let e = gpu.counters();
    same(&a, &capture(&mut fresh, &oracle, 1.));
    assert_eq!(gpu.owned_layer_image_count(), 100);
    eprintln!(
        "visible owned={} submits={} draws={}",
        gpu.owned_layer_image_count(),
        e.queue_submissions - b.queue_submissions,
        e.draw_calls - b.draw_calls
    );
}

#[test]
#[ignore = "explicit GPU work measurement; run with --include-ignored"]
fn occluded_picture_baseline() {
    let Some(mut gpu) = renderer(512, 512) else {
        return;
    };
    let mut text = TextEngine::new();
    let run = text
        .layout("ink", &TextStyle::default(), None, TextAlign::Start)
        .lines[0]
        .runs[0]
        .clone();
    for n in [1000, 10000] {
        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        let mut leaves = Vec::new();
        for i in 0..n {
            let x = (i % 50) as f32 * 10.;
            let y = ((i / 50) % 50) as f32 * 10.;
            let mut p = DisplayList::new();
            fill(&mut p, rect(x, y, 8., 8.), colored(i));
            p.push(PaintCommand::PushTransform {
                transform: Transform::translation(Offset::new(x, y)),
            });
            p.push(PaintCommand::GlyphRun {
                run: run.clone(),
                color: Color::BLACK,
            });
            p.push(PaintCommand::PopTransform);
            leaves.push(tree.create_picture(p, rect(x, y, 10., 10.)));
        }
        let mut cover = DisplayList::new();
        fill(
            &mut cover,
            rect(0., 0., 512., 512.),
            Color::rgba(75, 111, 170, 255),
        );
        leaves.push(tree.create_picture(cover, rect(0., 0., 512., 512.)));
        tree.set_children(root, leaves);
        tree.set_root(root);
        let list = tree.flatten();
        let b = gpu.counters();
        let t = Instant::now();
        let a = capture(&mut gpu, &list, 1.);
        let elapsed = t.elapsed();
        let e = gpu.counters();
        assert!(
            a.rgba8
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| *p == [75, 111, 170, 255])
        );
        eprintln!(
            "occluded {n} pictures rects={} glyphs={} draws={} raster={} wall_ms={:.3}",
            e.rectangle_instances - b.rectangle_instances,
            e.glyph_instances - b.glyph_instances,
            e.draw_calls - b.draw_calls,
            e.glyphs_rasterized - b.glyphs_rasterized,
            elapsed.as_secs_f64() * 1000.
        );
    }
}

#[test]
#[ignore = "explicit GPU work measurement; run with --include-ignored"]
fn crossed_batches_baseline() {
    let Some(mut gpu) = renderer(512, 512) else {
        return;
    };
    for overlapping in [false, true] {
        let mut list = DisplayList::new();
        for i in 0..100 {
            let (x, y) = if overlapping {
                (0., 0.)
            } else {
                ((i % 10) as f32 * 45., (i / 10) as f32 * 45.)
            };
            fill(
                &mut list,
                rect(x, y, 18., 18.),
                Color::rgba(230, 50, 90, 255),
            );
            list.push(PaintCommand::RRect {
                rrect: RRect::new(
                    rect(x + 8., y + 8., 20., 20.),
                    incular_rendering::CornerRadii::uniform(4.),
                ),
                brush: incular_rendering::Brush::Solid(Color::rgba(20, 140, 250, 255)),
            });
        }
        let b = gpu.counters();
        let a = capture(&mut gpu, &list, 1.);
        assert!(a.rgba8.iter().any(|v| *v != 0));
        let e = gpu.counters();
        eprintln!(
            "crossed overlap={overlapping} draws={} rectangles={} rounded={}",
            e.draw_calls - b.draw_calls,
            e.draw_breakdown.rectangles - b.draw_breakdown.rectangles,
            e.draw_breakdown.rounded_rects - b.draw_breakdown.rounded_rects
        );
    }
}

#[test]
fn clear_fold_singleton_draw_and_fallbacks() {
    let Some(mut gpu) = renderer(256, 192) else {
        return;
    };
    let mut fresh = renderer(256, 192).unwrap();
    let full = rect(0., 0., 256., 192.);
    let background = Color::rgba(47, 91, 183, 255);
    for (area, clip, backdrop, expect_fold) in [
        (full, false, false, true),
        (rect(0., 0., 255., 192.), false, false, false),
        (rect(0.25, 0., 256., 192.), false, false, false),
        (full, true, false, false),
        (full, false, true, false),
    ] {
        let mut list = DisplayList::new();
        let mut oracle = DisplayList::new();
        if clip {
            list.push(PaintCommand::PushClip { rect: full });
        }
        fill(&mut list, area, background);
        if clip {
            list.push(PaintCommand::PopClip);
        }
        oracle.push(PaintCommand::PushClip { rect: full });
        fill(&mut oracle, area, background);
        oracle.push(PaintCommand::PopClip);
        for l in [&mut list, &mut oracle] {
            if backdrop {
                let panel = rect(20., 20., 55., 55.);
                l.push(PaintCommand::PushClip { rect: panel });
                l.push(PaintCommand::PushBackdropFilter {
                    layer: incular_rendering::LayerId::canvas_group(971),
                    effect: Arc::new(incular_rendering::GaussianBlur::uniform(3.).into()),
                    blend_mode: incular_rendering::BlendMode::SrcOver,
                    enabled: true,
                    stage: None,
                    backdrop_key: None,
                    generation: 0,
                    bounds: panel,
                });
                l.push(PaintCommand::PopEffect);
                l.push(PaintCommand::PopClip);
            }
            l.push(PaintCommand::RRect {
                rrect: RRect::new(
                    rect(20., 20., 22., 22.),
                    incular_rendering::CornerRadii::uniform(4.),
                ),
                brush: incular_rendering::Brush::Solid(Color::rgba(12, 190, 40, 145)),
            });
        }
        let b = gpu.counters();
        let a = capture(&mut gpu, &list, 1.);
        let e = gpu.counters();
        same(&a, &capture(&mut fresh, &oracle, 1.));
        if expect_fold {
            assert_eq!(e.draw_breakdown.rectangles - b.draw_breakdown.rectangles, 0);
            assert_eq!(e.rectangle_instances - b.rectangle_instances, 0);
        } else if area == full {
            assert!(
                e.draw_breakdown.rectangles > b.draw_breakdown.rectangles,
                "destination/clip fallback should retain fill"
            );
        }
    }
    // No draw at all is needed for a fill-only direct frame, but its
    // attachment must still present the requested opaque bytes.
    let mut solid = DisplayList::new();
    fill(&mut solid, full, background);
    let before = gpu.counters();
    let pixels = capture(&mut gpu, &solid, 1.);
    let after = gpu.counters();
    assert_eq!(after.draw_calls - before.draw_calls, 0);
    assert!(
        pixels
            .rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| *p == [47, 91, 183, 255])
    );
    // Resize changes the grid; an old covering fill no longer fills it.
    gpu.resize(PhysicalSize::new(257, 192));
    fresh.resize(PhysicalSize::new(257, 192));
    let mut list = DisplayList::new();
    fill(&mut list, full, background);
    let b = gpu.counters();
    let a = capture(&mut gpu, &list, 1.);
    let e = gpu.counters();
    assert_eq!(e.rectangle_instances - b.rectangle_instances, 1);
    same(&a, &capture(&mut fresh, &list, 1.));
}

#[test]
fn nested_hidden_recordings_keep_explicit_validation_and_uncertain_fallbacks() {
    let Some(mut gpu) = renderer(128, 128) else {
        return;
    };
    let source = recording(
        [PaintCommand::Rect {
            rect: rect(0., 0., 16., 16.),
            color: Color::rgba(20, 100, 200, 255),
        }],
        rect(0., 0., 16., 16.),
        1.,
    );
    let capture_bounds = rect(0., 0., 64., 64.);
    let hidden = recording(
        [
            PaintCommand::LayerImage {
                image: source.clone(),
                destination: rect(100., 0., 16., 16.),
            },
            PaintCommand::LayerImage {
                image: source.clone(),
                destination: rect(0., 0., 0., 16.),
            },
        ],
        capture_bounds,
        1.,
    );
    let captured = gpu.capture_layer_image(&hidden).unwrap();
    assert!(captured.rgba8.iter().all(|v| *v == 0));
    assert_eq!(gpu.owned_layer_image_count(), 0);
    let mixed = recording(
        [
            PaintCommand::LayerImage {
                image: source.clone(),
                destination: rect(100., 0., 16., 16.),
            },
            PaintCommand::LayerImage {
                image: source.clone(),
                destination: rect(2., 4., 16., 16.),
            },
        ],
        capture_bounds,
        1.,
    );
    let expected = recording(
        [PaintCommand::Rect {
            rect: rect(2., 4., 16., 16.),
            color: Color::rgba(20, 100, 200, 255),
        }],
        capture_bounds,
        1.,
    );
    same(
        &gpu.capture_layer_image(&mixed).unwrap(),
        &gpu.capture_layer_image(&expected).unwrap(),
    );
    assert_eq!(gpu.owned_layer_image_count(), 1);
    let invalid = recording(
        [PaintCommand::Rect {
            rect: rect(0., 0., 1., 1.),
            color: Color::WHITE,
        }],
        rect(0., 0., 100_000., 1.),
        1.,
    );
    let mut bad = DisplayList::new();
    bad.push(PaintCommand::LayerImage {
        image: invalid.clone(),
        destination: rect(0., 0., 0., 16.),
    });
    let hidden_error = gpu.render(&bad, 1.).unwrap_err().to_string();
    let mut bad_visible = DisplayList::new();
    bad_visible.push(PaintCommand::LayerImage {
        image: invalid,
        destination: rect(0., 0., 16., 16.),
    });
    let visible_error = gpu.render(&bad_visible, 1.).unwrap_err().to_string();
    assert_eq!(hidden_error, visible_error);
    assert!(hidden_error.contains("100000") || hidden_error.contains("100,000"));
    // Rotation is deliberately conservative: a later/unknown mapping or
    // filter cannot be proved invisible by the simple root-grid prepass.
    let uncertain = recording(
        [PaintCommand::Rect {
            rect: rect(0., 0., 16., 16.),
            color: Color::rgba(255, 0, 0, 255),
        }],
        rect(0., 0., 16., 16.),
        1.,
    );
    let count = gpu.owned_layer_image_count();
    let mut list = DisplayList::new();
    list.push(PaintCommand::PushTransform {
        transform: Transform::rotation(0.25),
    });
    list.push(PaintCommand::LayerImage {
        image: uncertain,
        destination: rect(1000., 1000., 16., 16.),
    });
    list.push(PaintCommand::PopTransform);
    let _: CapturedFrame = capture(&mut gpu, &list, 1.);
    assert_eq!(gpu.owned_layer_image_count(), count + 1);
}

#[test]
fn layer_image_effect_halo_and_moving_slots_are_not_culled_by_root_grid() {
    let Some(mut gpu) = renderer(128, 128) else {
        return;
    };
    let mut fresh = renderer(128, 128).unwrap();
    let color = Color::rgba(170, 47, 99, 255);
    let source = recording(
        [PaintCommand::Rect {
            rect: rect(0., 0., 16., 16.),
            color,
        }],
        rect(0., 0., 16., 16.),
        1.,
    );
    let dst = rect(129., 40., 16., 16.);
    let bounds = rect(120., 28., 50., 50.);
    let mut actual = DisplayList::new();
    let mut oracle = DisplayList::new();
    for l in [&mut actual, &mut oracle] {
        l.push(PaintCommand::PushBlur {
            layer: incular_rendering::LayerId::canvas_group(777),
            blur: incular_rendering::GaussianBlur::uniform(5.),
            profile: incular_rendering::BlurProfile::Gaussian,
            tile_mode: incular_rendering::TileMode::Decal,
            sample_bounds: None,
            placement: None,
            generation: 1,
            bounds,
        });
    }
    actual.push(PaintCommand::LayerImage {
        image: source.clone(),
        destination: dst,
    });
    fill(&mut oracle, dst, color);
    actual.push(PaintCommand::PopEffect);
    oracle.push(PaintCommand::PopEffect);
    let a = capture(&mut gpu, &actual, 1.);
    same(&a, &capture(&mut fresh, &oracle, 1.));
    assert_eq!(gpu.owned_layer_image_count(), 1);
    assert!(
        a.rgba8.as_chunks::<4>().0.iter().any(|p| p[3] > 0),
        "blur halo must reach target"
    );
    let mut tree = LayerTree::new();
    let mut picture = DisplayList::new();
    picture.push(PaintCommand::LayerImage {
        image: source.clone(),
        destination: rect(0., 0., 16., 16.),
    });
    let leaf = tree.create_picture(picture, rect(0., 0., 16., 16.));
    let pan = tree.create_transform(Transform::IDENTITY);
    tree.set_children(pan, vec![leaf]);
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![pan]);
    tree.set_root(root);
    let mut saw_slots = false;
    for x in [200., 220., 12.] {
        tree.update_transform(pan, Transform::translation(Offset::new(x, 8.)));
        let scene = tree.flatten();
        saw_slots |= scene.slot_table().is_some();
        let mut reference = DisplayList::new();
        fill(&mut reference, rect(x, 8., 16., 16.), color);
        same(
            &capture(&mut gpu, &scene, 1.),
            &capture(&mut fresh, &reference, 1.),
        );
    }
    assert!(saw_slots, "exercise an actual published slot table");
}

#[test]
fn layer_image_fractional_target_edge_keeps_the_last_visible_pixel() {
    let Some(mut gpu) = renderer(64, 64) else {
        return;
    };
    let color = Color::rgba(81, 147, 211, 255);
    let source = recording(
        [PaintCommand::Rect {
            rect: rect(0., 0., 16., 16.),
            color,
        }],
        rect(0., 0., 16., 16.),
        1.,
    );
    let scene = |x| {
        let mut l = DisplayList::new();
        l.push(PaintCommand::LayerImage {
            image: source.clone(),
            destination: rect(x, 5., 1., 10.),
        });
        l
    };
    // At DPR 1.5, the last pixel center is 63.5. A start at
    // 63.6 is invisible; 63.3 must admit the same recording now.
    let hidden = capture(&mut gpu, &scene(42.4), 1.5);
    assert!(hidden.rgba8.iter().all(|v| *v == 0));
    assert_eq!(gpu.owned_layer_image_count(), 0);
    let visible = capture(&mut gpu, &scene(42.2), 1.5);
    assert_eq!(gpu.owned_layer_image_count(), 1);
    let i = (10 * 64 + 63) * 4;
    assert_eq!(&visible.rgba8[i..i + 4], &[81, 147, 211, 255]);
}
