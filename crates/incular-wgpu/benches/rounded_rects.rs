//! Frames of many small solid rounded rectangles (cards, chips, buttons)
//! whose colours change every frame, so each frame packs and uploads every
//! instance. Solid rounded rectangles upload a compact instance without the
//! gradient lanes; this measures what that saves end to end, including the
//! GPU work, since each capture waits for the frame.
use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{
    Brush, CornerRadii, DisplayList, LayerImageScene, LayerTree, PaintCommand, RRect,
};
use incular_wgpu::WgpuRenderer;

const SIDE: f32 = 512.;
const CELL: f32 = 8.;
const PER_ROW: usize = (SIDE / CELL) as usize;
const COUNT: usize = PER_ROW * PER_ROW;

/// `COUNT` rounded rectangles, one per `CELL` square, tinted by `hue`.
fn scene(hue: u8) -> LayerImageScene {
    let frame = Rect::from_origin_size(Offset::ZERO, Size::new(SIDE, SIDE));
    let mut list = DisplayList::new();
    for index in 0..COUNT {
        let (column, row) = ((index % PER_ROW) as f32, (index / PER_ROW) as f32);
        list.push(PaintCommand::RRect {
            rrect: RRect::new(
                Rect::from_origin_size(
                    Offset::new(column * CELL + 0.5, row * CELL + 0.5),
                    Size::new(CELL - 1., CELL - 1.),
                ),
                CornerRadii::uniform(2.5),
            ),
            brush: Brush::Solid(Color::rgba(hue, (index % 251) as u8, 120, 255)),
        });
    }
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(list, frame);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    tree.record_offset_layer_for_image(root, frame, 1.)
        .expect("rounded rect scene")
}

fn rounded_rects(c: &mut Criterion) {
    let Ok(mut gpu) = pollster::block_on(WgpuRenderer::new_headless()) else {
        eprintln!("No GPU renderer; skipping rounded rect benches");
        return;
    };
    let scenes = [scene(40), scene(200)];
    let before = gpu.counters().buffer_upload_bytes;
    for scene in &scenes {
        gpu.capture_layer_image(scene).expect("capture");
    }
    eprintln!(
        "rounded_rects: {COUNT} instances, {} upload bytes per frame",
        (gpu.counters().buffer_upload_bytes - before) / 2
    );
    let mut group = c.benchmark_group("rounded_rects");
    group.throughput(Throughput::Elements(COUNT as u64));
    let mut frame = 0;
    group.bench_function("solid_recolored", |b| {
        b.iter(|| {
            frame += 1;
            gpu.capture_layer_image(&scenes[frame % 2])
                .expect("capture")
        });
    });
    group.finish();
}

criterion_group!(benches, rounded_rects);
criterion_main!(benches);
