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
    eprintln!(
        "clipped negative draws={}",
        e.draw_breakdown.rectangles - b.draw_breakdown.rectangles
    );
}

#[test]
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
    eprintln!(
        "visible owned={} submits={} draws={}",
        gpu.owned_layer_image_count(),
        e.queue_submissions - b.queue_submissions,
        e.draw_calls - b.draw_calls
    );
}

#[test]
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
