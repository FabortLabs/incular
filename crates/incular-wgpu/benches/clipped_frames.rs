//! Frames whose draws read the analytic clip table from several passes:
//! clipped cards inside opacity groups, each group rendered offscreen. The
//! clip table persists across passes and frames, so a steady frame should
//! not allocate GPU resources for it.
use criterion::{Criterion, criterion_group, criterion_main};
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{DisplayList, LayerImageScene, LayerTree, PaintCommand, RRect};
use incular_wgpu::WgpuRenderer;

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
}

criterion_group!(benches, clipped_frames);
criterion_main!(benches);
