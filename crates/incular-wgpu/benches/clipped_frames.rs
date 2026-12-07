//! Frames whose draws read the analytic clip table from several passes:
//! clipped cards inside opacity groups, each group rendered offscreen. The
//! clip table persists across passes and frames, so a steady frame should
//! not allocate GPU resources for it.
use criterion::{Criterion, criterion_group, criterion_main};
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{
    ClipCoverage, DisplayList, FillRule, LayerImageScene, LayerTree, PaintCommand, Path, RRect,
};
use incular_wgpu::WgpuRenderer;
use std::sync::Arc;

const CELL: f32 = 12.;
const COLUMNS: usize = 24;
const ROWS: usize = 16;
const GROUPS: usize = 8;

/// `GROUPS` half-opacity groups, each over a backing rectangle so the
/// opacity cannot fold into its content and the group renders offscreen.
fn scene(shift: f32) -> LayerImageScene {
    let frame = Rect::from_origin_size(
        Offset::ZERO,
        Size::new(COLUMNS as f32 * CELL, ROWS as f32 * CELL),
    );
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let mut groups = Vec::with_capacity(GROUPS);
    let rows_per_group = ROWS / GROUPS;
    for group in 0..GROUPS {
        let opacity = tree.create_opacity(0.5);
        let band = Rect::from_origin_size(
            Offset::new(0., (group * rows_per_group) as f32 * CELL),
            Size::new(frame.size.width, rows_per_group as f32 * CELL),
        );
        let mut backing = DisplayList::new();
        backing.push(PaintCommand::Rect {
            rect: band,
            color: Color::rgba(20, 20, 20, 255),
        });
        let mut children = vec![tree.create_picture(backing, band)];
        for row in 0..rows_per_group {
            for column in 0..COLUMNS {
                let origin = Offset::new(
                    column as f32 * CELL,
                    (group * rows_per_group + row) as f32 * CELL,
                );
                let cell = Rect::from_origin_size(origin, Size::new(CELL, CELL));
                let clip = tree.create_clip_rrect(RRect::uniform(
                    Rect::from_origin_size(
                        origin + Offset::new(1. + shift, 1.),
                        Size::new(CELL - 2., CELL - 2.),
                    ),
                    3.,
                ));
                let mut content = DisplayList::new();
                content.push(PaintCommand::Rect {
                    rect: cell,
                    color: Color::rgba((column * 9) as u8, (row * 40) as u8, 180, 255),
                });
                let picture = tree.create_picture(content, cell);
                tree.set_children(clip, vec![picture]);
                children.push(clip);
            }
        }
        tree.set_children(opacity, children);
        groups.push(opacity);
    }
    tree.set_children(root, groups);
    tree.set_root(root);
    tree.record_offset_layer_for_image(root, frame, 1.)
        .expect("clipped scene")
}

/// A five-pointed star in a `CELL` square: no analytic clip covers it, so
/// every backend clips through the stencil.
fn star() -> Arc<Path> {
    let mut builder = Path::builder();
    let center = CELL / 2.;
    for point in 0..10 {
        let radius = if point % 2 == 0 { CELL / 2. } else { CELL / 5. };
        let angle = std::f32::consts::PI * point as f32 / 5. - std::f32::consts::FRAC_PI_2;
        let at = Offset::new(center + radius * angle.cos(), center + radius * angle.sin());
        if point == 0 {
            builder.move_to(at);
        } else {
            builder.line_to(at);
        }
    }
    builder.close();
    Arc::new(builder.build())
}

/// Every cell under its own hard-edged star clip, placed by a transform.
fn star_scene(hue: u8) -> LayerImageScene {
    let frame = Rect::from_origin_size(
        Offset::ZERO,
        Size::new(COLUMNS as f32 * CELL, ROWS as f32 * CELL),
    );
    let star = star();
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let mut children = Vec::with_capacity(ROWS * COLUMNS);
    for row in 0..ROWS {
        for column in 0..COLUMNS {
            let placed = tree.create_transform(Transform::translation(Offset::new(
                column as f32 * CELL,
                row as f32 * CELL,
            )));
            let clip = tree.create_clip_path_with_coverage(
                star.clone(),
                FillRule::NonZero,
                ClipCoverage::HardEdge,
            );
            let cell = Rect::from_origin_size(Offset::ZERO, Size::new(CELL, CELL));
            let mut content = DisplayList::new();
            content.push(PaintCommand::Rect {
                rect: cell,
                color: Color::rgba((column * 9) as u8, (row * 15) as u8, hue, 255),
            });
            let picture = tree.create_picture(content, cell);
            tree.set_children(clip, vec![picture]);
            tree.set_children(placed, vec![clip]);
            children.push(placed);
        }
    }
    tree.set_children(root, children);
    tree.set_root(root);
    tree.record_offset_layer_for_image(root, frame, 1.)
        .expect("star scene")
}

fn clipped_frames(c: &mut Criterion) {
    let Ok(mut gpu) = pollster::block_on(WgpuRenderer::new_headless()) else {
        eprintln!("No GPU renderer; skipping clipped frame benches");
        return;
    };
    let steady = scene(0.);
    c.bench_function("clipped_frames/steady", |b| {
        b.iter(|| gpu.capture_layer_image(&steady).expect("capture"));
    });
    // Clip positions change every frame, so every node is rewritten.
    let moving = [scene(0.), scene(0.5)];
    let mut frame = 0;
    c.bench_function("clipped_frames/moving_clips", |b| {
        b.iter(|| {
            frame += 1;
            gpu.capture_layer_image(&moving[frame % 2])
                .expect("capture")
        });
    });
    // The clips stand while the content under them changes every frame.
    let stars = [star_scene(60), star_scene(200)];
    c.bench_function("clipped_frames/star_path_clips", |b| {
        b.iter(|| {
            frame += 1;
            gpu.capture_layer_image(&stars[frame % 2]).expect("capture")
        });
    });
}

criterion_group!(benches, clipped_frames);
criterion_main!(benches);
