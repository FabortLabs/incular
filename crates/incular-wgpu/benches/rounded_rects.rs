//! Recolor all 4,096 rounded rectangles or just the middle one. Each
//! capture packs the same solid instances and waits for the GPU. Count
//! steady-state writes separately from the initial buffer population.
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

fn scene(hue: u8, sparse: bool) -> LayerImageScene {
    let frame = Rect::from_origin_size(Offset::ZERO, Size::new(SIDE, SIDE));
    let mut list = DisplayList::new();
    for index in 0..COUNT {
        let (column, row) = ((index % PER_ROW) as f32, (index / PER_ROW) as f32);
        let hue = if sparse && index != COUNT / 2 {
            40
        } else {
            hue
        };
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
    let mut group = c.benchmark_group("rounded_rects");
    group.throughput(Throughput::Elements(COUNT as u64));
    for (name, sparse) in [("solid_recolored", false), ("solid_one_recolored", true)] {
        let scenes = [scene(40, sparse), scene(200, sparse)];
        gpu.capture_layer_image(&scenes[0]).expect("warm up");
        let before = gpu.counters().buffer_upload_bytes;
        gpu.capture_layer_image(&scenes[1]).expect("capture");
        eprintln!(
            "rounded_rects/{name}: {COUNT} instances, {} upload bytes per frame",
            gpu.counters().buffer_upload_bytes - before
        );
        let mut frame = 0;
        group.bench_function(name, |b| {
            b.iter(|| {
                let pixels = gpu.capture_layer_image(&scenes[frame]).expect("capture");
                frame ^= 1;
                pixels
            });
        });
    }
    group.finish();
}

criterion_group!(benches, rounded_rects);
criterion_main!(benches);
