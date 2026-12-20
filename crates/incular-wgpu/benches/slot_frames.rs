//! Redraw a retained chart while only its placement changes.
use criterion::{Criterion, criterion_group, criterion_main};
use incular_core::{
    Color, Offset, Rect, Size, Transform,
    time::{Duration, Instant},
};
use incular_platform::PhysicalSize;
use incular_rendering::{Brush, Canvas, DisplayList, LayerTree, RRect, SlotTiming};
use incular_wgpu::{FrameOutcome, WgpuRenderer};

fn chart(side: u32) -> [DisplayList; 2] {
    let mut tree = LayerTree::new();
    let mut canvas = Canvas::default();
    for y in 0..side {
        for x in 0..side {
            canvas.rect(
                Rect::from_origin_size(Offset::new(x as f32, y as f32), Size::new(1., 1.)),
                Color::rgba(x as u8, y as u8, 160, 255),
            );
        }
    }
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(side as f32, side as f32));
    let picture = tree.create_picture(canvas.finish(), bounds);
    let pan = tree.create_transform(Transform::IDENTITY);
    tree.set_children(pan, vec![picture]);
    tree.set_root(pan);
    let mut place = |x| {
        tree.update_transform(pan, Transform::translation(Offset::new(x, 0.)));
        tree.flatten()
    };
    let _ = place(1.);
    let scenes = [place(2.), place(3.)];
    assert_eq!(scenes[0].revision(), scenes[1].revision());
    scenes
}

fn animated_chart(rows: usize) -> DisplayList {
    let mut tree = LayerTree::new();
    let mut canvas = Canvas::default();
    for y in 0..rows {
        for x in 0..128 {
            let cell = Rect::from_origin_size(
                Offset::new(x as f32 * 2., y as f32 * 2.),
                Size::new(2., 2.),
            );
            canvas.rrect(RRect::uniform(cell, 0.5), Brush::Solid(Color::WHITE));
        }
    }
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(256., rows as f32 * 2.));
    let picture = tree.create_picture(canvas.finish(), bounds);
    let pan = tree.create_transform(Transform::IDENTITY);
    tree.set_children(pan, vec![picture]);
    tree.set_root(pan);
    assert!(tree.animate_transform(
        pan,
        Transform::translation(Offset::new(0., -32.)),
        SlotTiming::linear(Instant::now(), Duration::from_secs(300)),
    ));
    tree.flatten()
}

fn slot_frames(c: &mut Criterion) {
    let Ok(mut gpu) = pollster::block_on(WgpuRenderer::new_headless()) else {
        eprintln!("No GPU renderer available for slot frames");
        return;
    };
    gpu.resize(PhysicalSize::new(256, 128));
    for rows in [64, 256] {
        let scene = animated_chart(rows);
        gpu.render(&scene, 1.).unwrap();
        let before = gpu.counters();
        c.bench_function(&format!("slot_frames/animated_{rows}"), |b| {
            b.iter(|| {
                assert!(matches!(
                    gpu.render(&scene, 1.).unwrap(),
                    FrameOutcome::Presented(_)
                ));
            });
        });
        let after = gpu.counters();
        let frames = after.slot_table_frames - before.slot_table_frames;
        let skipped = after.slot_instances_skipped - before.slot_instances_skipped;
        if let Some(per_frame) = skipped.checked_div(frames) {
            eprintln!("{rows} rows, skipped {per_frame} instances per frame");
        }
    }
    for side in [16, 128, 256] {
        let scenes = chart(side);
        gpu.resize(PhysicalSize::new(side + 4, side));
        gpu.render(&scenes[0], 1.).unwrap();
        let before = gpu.counters().slot_table_frames;
        gpu.render(&scenes[1], 1.).unwrap();
        assert_eq!(gpu.counters().slot_table_frames, before + 1);
        let mut i = 1;
        let mut prepare_us = 0_u64;
        let mut frames = 0_u64;
        c.bench_function(&format!("slot_frames/chart_{}", side * side), |b| {
            b.iter(|| {
                i ^= 1;
                let FrameOutcome::Presented(stats) = gpu.render(&scenes[i], 1.).unwrap() else {
                    panic!("a changed placement must present")
                };
                prepare_us += u64::from(stats.prepare_us);
                frames += 1;
            });
        });
        if frames > 0 {
            eprintln!(
                "{} cells, mean CPU preparation {:.2} us",
                side * side,
                prepare_us as f64 / frames as f64
            );
        }
    }
}
criterion_group!(benches, slot_frames);
criterion_main!(benches);
