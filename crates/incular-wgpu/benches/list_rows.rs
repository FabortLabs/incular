//! Frames of a list whose rows each paint three kinds of draw: a rounded
//! background, an accent bar (`three_kinds`) or a vector icon
//! (`icon_rows`; `rotated_icon_rows` turns it a little more on each row),
//! and a label. The rows' colours change every frame, so each frame
//! lowers, packs and uploads every row. Rows that do not overlap join the
//! first row's batches, so the list draws once per kind rather than once
//! per kind per row; this measures that end to end, including the GPU
//! work, since each capture waits for the frame.
use std::sync::Arc;

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{
    Brush, DisplayList, FillRule, GlyphRun, LayerImageScene, LayerTree, PaintCommand, Path, RRect,
};
use incular_text::{TextAlign, TextEngine, TextStyle};
use incular_wgpu::WgpuRenderer;

const WIDTH: f32 = 360.;
const ROW: f32 = 24.;
const ROWS: usize = 100;

fn label(text: &mut TextEngine) -> Arc<GlyphRun> {
    let style = TextStyle {
        size: 13.,
        ..TextStyle::default()
    };
    let layout = text.layout("Inbox: 12 unread messages", &style, None, TextAlign::Start);
    Arc::clone(&layout.lines[0].runs[0])
}

/// A star-like icon, as a vector icon set draws it.
fn icon() -> Arc<Path> {
    let mut builder = Path::builder();
    builder
        .move_to(Offset::new(7., 0.))
        .line_to(Offset::new(9., 5.))
        .line_to(Offset::new(14., 5.))
        .line_to(Offset::new(10., 8.))
        .line_to(Offset::new(12., 14.))
        .line_to(Offset::new(7., 10.))
        .line_to(Offset::new(2., 14.))
        .line_to(Offset::new(4., 8.))
        .line_to(Offset::new(0., 5.))
        .line_to(Offset::new(5., 5.))
        .close();
    Arc::new(builder.build())
}

/// `ROWS` rows tinted by `hue`, each marked by an accent bar or, given
/// one, `icon`. A non-zero `turn` turns each row's icon `turn` radians
/// more than the last and scales it to 0.8, as a rotated icon button keeps
/// its corners inside the row.
fn scene(run: &Arc<GlyphRun>, icon: Option<&Arc<Path>>, turn: f32, hue: u8) -> LayerImageScene {
    let frame = Rect::from_origin_size(Offset::ZERO, Size::new(WIDTH, ROW * ROWS as f32));
    let mut list = DisplayList::new();
    for index in 0..ROWS {
        let origin = Offset::new(0., ROW * index as f32);
        list.push(PaintCommand::RRect {
            rrect: RRect::uniform(
                Rect::from_origin_size(
                    origin + Offset::new(4., 1.),
                    Size::new(WIDTH - 8., ROW - 2.),
                ),
                6.,
            ),
            brush: Brush::Solid(Color::rgba(hue, (index * 7 % 251) as u8, 230, 255)),
        });
        if let Some(icon) = icon {
            // About the icon's centre: unturned, a plain translation.
            list.push(PaintCommand::PushTransform {
                transform: Transform::translation(origin + Offset::new(13., 12.))
                    .then(Transform::rotation(turn * index as f32))
                    .then(Transform::scale(if turn == 0. { 1. } else { 0.8 }))
                    .then(Transform::translation(Offset::new(-7., -7.))),
            });
            list.push(PaintCommand::FillPath {
                path: Arc::clone(icon),
                brush: Brush::Solid(Color::rgba(200, hue, 40, 255)),
                fill_rule: FillRule::NonZero,
            });
            list.push(PaintCommand::PopTransform);
        } else {
            list.push(PaintCommand::Rect {
                rect: Rect::from_origin_size(origin + Offset::new(10., 6.), Size::new(4., 12.)),
                color: Color::rgba(200, hue, 40, 255),
            });
        }
        list.push(PaintCommand::PushTransform {
            transform: Transform::translation(origin + Offset::new(24., 4.)),
        });
        list.push(PaintCommand::GlyphRun {
            run: Arc::clone(run),
            color: Color::rgba(20, 20, hue, 255),
        });
        list.push(PaintCommand::PopTransform);
    }
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(list, frame);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    tree.record_offset_layer_for_image(root, frame, 1.)
        .expect("list scene")
}

fn list_rows(c: &mut Criterion) {
    let Ok(mut gpu) = pollster::block_on(WgpuRenderer::new_headless()) else {
        eprintln!("No GPU renderer; skipping list row benches");
        return;
    };
    let run = label(&mut TextEngine::new());
    let icon = icon();
    let mut group = c.benchmark_group("list_rows");
    group.throughput(Throughput::Elements(ROWS as u64));
    for (name, icon, turn) in [
        ("three_kinds_recolored", None, 0.),
        ("icon_rows_recolored", Some(&icon), 0.),
        ("rotated_icon_rows_recolored", Some(&icon), 0.1),
    ] {
        let scenes = [scene(&run, icon, turn, 40), scene(&run, icon, turn, 200)];
        let before = gpu.counters().draw_calls;
        for scene in &scenes {
            gpu.capture_layer_image(scene).expect("capture");
        }
        eprintln!(
            "list_rows/{name}: {ROWS} rows, {} draw calls per frame",
            (gpu.counters().draw_calls - before) / 2
        );
        let mut frame = 0;
        group.bench_function(name, |b| {
            b.iter(|| {
                frame += 1;
                gpu.capture_layer_image(&scenes[frame % 2])
                    .expect("capture")
            });
        });
    }
    group.finish();
}

criterion_group!(benches, list_rows);
criterion_main!(benches);
