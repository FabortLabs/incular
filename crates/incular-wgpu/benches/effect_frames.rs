//! Frames of blurred groups whose content changes every frame, so no
//! effect texture can be reused: each group renders offscreen, blurs and
//! composites. Measures recording and submitting those passes; the
//! renderer submits a frame's command buffers together, not one per pass.
use criterion::{Criterion, criterion_group, criterion_main};
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_platform::PhysicalSize;
use incular_rendering::{DisplayList, GaussianBlur, LayerId, LayerTree, PaintCommand};
use incular_wgpu::WgpuRenderer;

const CARD: f32 = 64.;
const COLUMNS: usize = 5;
const CARDS: usize = 20;

fn card_rect(card: usize) -> Rect {
    let origin = Offset::new(
        (card % COLUMNS) as f32 * (CARD + 16.) + 16.,
        (card / COLUMNS) as f32 * (CARD + 16.) + 16.,
    );
    Rect::from_origin_size(origin, Size::new(CARD, CARD))
}

/// A card and an inset square: two shapes keep the blur from collapsing
/// into one analytic blurred rectangle.
fn card(card: usize, hue: u8) -> DisplayList {
    let rect = card_rect(card);
    let mut content = DisplayList::new();
    content.push(PaintCommand::Rect {
        rect,
        color: Color::rgba(hue, (card * 12) as u8, 160, 255),
    });
    content.push(PaintCommand::Rect {
        rect: Rect::from_origin_size(rect.origin + Offset::new(16., 16.), Size::new(24., 24.)),
        color: Color::rgba(240, hue, 40, 255),
    });
    content
}

fn blurred_cards() -> (LayerTree, Vec<LayerId>) {
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let mut blurs = Vec::with_capacity(CARDS);
    let mut pictures = Vec::with_capacity(CARDS);
    for index in 0..CARDS {
        let blur = tree.create_blur(GaussianBlur::new(4., 4.));
        let picture = tree.create_picture(card(index, 0), card_rect(index));
        tree.set_children(blur, vec![picture]);
        blurs.push(blur);
        pictures.push(picture);
    }
    tree.set_children(root, blurs);
    tree.set_root(root);
    (tree, pictures)
}

/// Recolors every card, so every blur renders again. A new tree each
/// frame would reuse layer ids and generations, and hit the effect cache.
fn next_frame(tree: &mut LayerTree, pictures: &[LayerId], frame: usize) -> DisplayList {
    let hue = (frame as u8).wrapping_mul(31);
    for (index, picture) in pictures.iter().enumerate() {
        tree.update_picture(*picture, card(index, hue), card_rect(index));
    }
    tree.flatten()
}

fn effect_frames(c: &mut Criterion) {
    let Ok(mut gpu) = pollster::block_on(WgpuRenderer::new_headless()) else {
        eprintln!("No GPU renderer; skipping effect frame benches");
        return;
    };
    gpu.resize(PhysicalSize::new(420, 340));
    let (mut tree, pictures) = blurred_cards();
    let mut frame = 0;
    for _ in 0..8 {
        frame += 1;
        let list = next_frame(&mut tree, &pictures, frame);
        gpu.render(&list, 1.).expect("warm-up frame");
    }
    let before = gpu.counters();
    frame += 1;
    let list = next_frame(&mut tree, &pictures, frame);
    gpu.render(&list, 1.).expect("frame");
    let after = gpu.counters();
    println!(
        "effect_frames/blurred_cards: {CARDS} blurs, {} queue submissions and {} buffer writes per frame",
        after.queue_submissions - before.queue_submissions,
        after.queue_buffer_writes - before.queue_buffer_writes,
    );
    c.bench_function("effect_frames/blurred_cards", |b| {
        b.iter(|| {
            frame += 1;
            let list = next_frame(&mut tree, &pictures, frame);
            gpu.render(&list, 1.).expect("frame")
        });
    });
}

criterion_group!(benches, effect_frames);
criterion_main!(benches);
