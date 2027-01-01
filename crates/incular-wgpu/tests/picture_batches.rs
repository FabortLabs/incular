//! A picture the scene still draws unchanged, where it drew it before, is
//! drawn from the batches an earlier frame lowered it to, and paints exactly
//! the pixels lowering it again would.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use std::sync::Arc;

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{
    Brush, CornerRadii, DisplayList, GlyphRun, LayerId, LayerTree, PaintCommand, RRect,
};
use incular_text::{TextAlign, TextEngine, TextStyle};
use incular_wgpu::WgpuRenderer;

const WIDTH: f32 = 160.;
const ROW: f32 = 20.;
const ROWS: usize = 12;

fn frame() -> Rect {
    Rect::from_origin_size(Offset::ZERO, Size::new(WIDTH, ROW * ROWS as f32))
}

fn renderer(name: &str) -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for {name}: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

fn label(text: &mut TextEngine, value: &str) -> Arc<GlyphRun> {
    let style = TextStyle {
        size: 10.,
        ..TextStyle::default()
    };
    let layout = text.layout(value, &style, None, TextAlign::Start);
    let run = layout.lines[0].runs[0].clone();
    assert!(!run.glyphs.is_empty(), "labels must shape to real glyphs");
    run
}

/// One row: a rounded background and a label, in row-local coordinates.
fn row(run: &Arc<GlyphRun>, background: Color, text: Color) -> DisplayList {
    let mut list = DisplayList::new();
    list.push(PaintCommand::RRect {
        rrect: RRect::new(
            Rect::from_origin_size(Offset::ZERO, Size::new(WIDTH, ROW)),
            CornerRadii::uniform(4.),
        ),
        brush: Brush::Solid(background),
    });
    list.push(PaintCommand::PushTransform {
        transform: Transform::translation(Offset::new(8., 3.)),
    });
    list.push(PaintCommand::GlyphRun {
        run: run.clone(),
        color: text,
    });
    list.push(PaintCommand::PopTransform);
    list
}

fn shade(index: usize) -> Color {
    Color::rgba(200 + (index % 3) as u8 * 20, 230, 250, 255)
}

struct Rows {
    tree: LayerTree,
    /// What a capture records; the image does not apply its own transform.
    image: LayerId,
    /// Places every row.
    root: LayerId,
    offsets: Vec<LayerId>,
    pictures: Vec<LayerId>,
}

impl Rows {
    fn new(runs: &[Arc<GlyphRun>]) -> Self {
        Self::with_rows(runs, |index, run| {
            row(run, shade(index), Color::rgba(20, 20, 40, 255))
        })
    }

    fn with_rows(
        runs: &[Arc<GlyphRun>],
        paint: impl Fn(usize, &Arc<GlyphRun>) -> DisplayList,
    ) -> Self {
        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        let mut offsets = Vec::new();
        let mut pictures = Vec::new();
        for (index, run) in runs.iter().enumerate() {
            let offset =
                tree.create_transform(Transform::translation(Offset::new(0., ROW * index as f32)));
            let picture = tree.create_picture(
                paint(index, run),
                Rect::from_origin_size(Offset::ZERO, Size::new(WIDTH, ROW)),
            );
            tree.set_children(offset, vec![picture]);
            offsets.push(offset);
            pictures.push(picture);
        }
        tree.set_children(root, offsets.clone());
        let image = tree.create_transform(Transform::IDENTITY);
        tree.set_children(image, vec![root]);
        tree.set_root(image);
        Self {
            tree,
            image,
            root,
            offsets,
            pictures,
        }
    }

    fn capture(&mut self, gpu: &mut WgpuRenderer) -> (Vec<u8>, u64) {
        let scene = self
            .tree
            .record_offset_layer_for_image(self.image, frame(), 1.)
            .unwrap();
        let before = gpu.counters().pictures_reused;
        let pixels = gpu.capture_layer_image(&scene).unwrap().rgba8;
        (pixels, gpu.counters().pictures_reused - before)
    }
}

fn assert_same_pixels(name: &str, actual: &[u8], expected: &[u8]) {
    let differing = actual
        .as_chunks::<4>()
        .0
        .iter()
        .zip(expected.as_chunks::<4>().0)
        .position(|(a, b)| a != b);
    if let Some(index) = differing {
        let x = index % WIDTH as usize;
        let y = index / WIDTH as usize;
        panic!("{name}: pixel ({x}, {y}) differs from a fresh lowering");
    }
}

fn runs() -> Vec<Arc<GlyphRun>> {
    let mut engine = TextEngine::new();
    (0..ROWS)
        .map(|index| label(&mut engine, &format!("Row {index} label")))
        .collect()
}

#[test]
fn unchanged_rows_are_drawn_from_kept_batches() {
    let Some(mut gpu) = renderer("picture reuse") else {
        return;
    };
    let runs = runs();
    let mut rows = Rows::new(&runs);
    let (_, first) = rows.capture(&mut gpu);
    assert_eq!(first, 0, "nothing is kept before the first lowering");

    // One row changes its text color, another moves down a pixel.
    rows.tree.update_picture(
        rows.pictures[3],
        row(&runs[3], shade(3), Color::rgba(180, 20, 20, 255)),
        Rect::from_origin_size(Offset::ZERO, Size::new(WIDTH, ROW)),
    );
    rows.tree.update_transform(
        rows.offsets[7],
        Transform::translation(Offset::new(0., ROW * 7. + 1.)),
    );
    let (pixels, reused) = rows.capture(&mut gpu);
    assert_eq!(
        reused,
        (ROWS - 2) as u64,
        "every row but the changed and the moved one is reused"
    );

    let Some(mut fresh) = renderer("fresh lowering") else {
        return;
    };
    let (expected, _) = rows.capture(&mut fresh);
    assert_same_pixels("changed scene", &pixels, &expected);
}

#[test]
fn a_kept_picture_is_not_reused_under_a_different_transform() {
    let Some(mut gpu) = renderer("picture keys") else {
        return;
    };
    let runs = runs();
    let mut rows = Rows::new(&runs);
    rows.capture(&mut gpu);
    rows.tree
        .update_transform(rows.root, Transform::translation(Offset::new(3., 0.)));
    let (pixels, reused) = rows.capture(&mut gpu);
    assert_eq!(reused, 0, "every row moved, so none can be reused");

    let Some(mut fresh) = renderer("fresh lowering") else {
        return;
    };
    let (expected, _) = rows.capture(&mut fresh);
    assert_same_pixels("moved scene", &pixels, &expected);
}

#[test]
fn repainting_one_row_in_place_matches_fresh_lowering() {
    use incular_platform::PhysicalSize;
    let (Some(mut gpu), Some(mut reference)) = (renderer("sparse repaint"), renderer("fresh"))
    else {
        return;
    };
    let size = PhysicalSize::new(WIDTH as u32, (ROW * ROWS as f32) as u32);
    gpu.resize(size);
    reference.resize(size);
    let capture = |gpu: &mut WgpuRenderer, list: &DisplayList| {
        gpu.request_capture();
        gpu.render(list, 1.).unwrap();
        gpu.take_capture().unwrap().unwrap().rgba8
    };
    let runs = runs();
    let mut rows = Rows::new(&runs);
    let initial = rows.tree.flatten();
    let mut previous = capture(&mut gpu, &initial);
    let buffer = initial.commands().as_ptr();
    drop(initial);
    for i in [0, 11, 6, 3] {
        rows.tree.update_picture(
            rows.pictures[i],
            row(&runs[i], Color::BLACK, Color::WHITE),
            Rect::from_origin_size(Offset::ZERO, Size::new(WIDTH, ROW)),
        );
        let scene = rows.tree.flatten();
        assert_eq!(buffer, scene.commands().as_ptr());
        let actual = capture(&mut gpu, &scene);
        assert!(actual != previous);
        let (expected, _) = rows.capture(&mut reference);
        assert_same_pixels("sparse row update", &actual, &expected);
        previous = actual;
    }
}

#[test]
fn a_resize_does_not_pile_up_the_batches_of_every_size() {
    use incular_platform::PhysicalSize;
    let Some(mut gpu) = renderer("resized pictures") else {
        return;
    };
    let runs = runs();
    // A picture that clips itself is kept for one size only.
    let mut rows = Rows::with_rows(&runs, |index, run| {
        let mut list = DisplayList::new();
        list.push(PaintCommand::PushClip {
            rect: Rect::from_origin_size(Offset::ZERO, Size::new(WIDTH - 4., ROW)),
        });
        list.extend_from(&row(run, shade(index), Color::BLACK));
        list.push(PaintCommand::PopClip);
        list
    });
    let scene = rows.tree.flatten();
    let render = |gpu: &mut WgpuRenderer, width: u32| {
        gpu.resize(PhysicalSize::new(width, (ROW * ROWS as f32) as u32));
        // A capture draws even a scene the surface already shows.
        gpu.request_capture();
        let before = gpu.counters().pictures_reused;
        gpu.render(&scene, 1.).unwrap();
        gpu.take_capture().unwrap().unwrap();
        gpu.counters().pictures_reused - before
    };
    let kept = |gpu: &WgpuRenderer| {
        gpu.memory_usage()
            .iter()
            .find(|entry| entry.name == "Kept picture batches (CPU)")
            .map_or(0, |entry| entry.count)
    };
    // Every width lowers every row under a key no later frame uses.
    for width in 0..40 {
        assert_eq!(render(&mut gpu, WIDTH as u32 + width), 0);
        assert!(
            kept(&gpu) <= 12 * ROWS as u64,
            "{} pictures kept at width step {width}",
            kept(&gpu)
        );
    }
    // The size it settles at is reused as before.
    assert_eq!(render(&mut gpu, WIDTH as u32 + 39), ROWS as u64);
}

/// Every row under a clip layer that covers the window, as an application's
/// viewport clips its content.
fn window_scene(rows: &mut Rows, clip: LayerId, size: Size) -> DisplayList {
    rows.tree
        .update_clip(clip, Rect::from_origin_size(Offset::ZERO, size));
    rows.tree.flatten()
}

#[test]
fn a_resize_draws_the_rows_it_does_not_touch_from_kept_batches() {
    use incular_platform::PhysicalSize;
    let (Some(mut gpu), Some(mut reference)) = (renderer("resized rows"), renderer("fresh rows"))
    else {
        return;
    };
    let runs = runs();
    let clipped = || {
        let mut rows = Rows::new(&runs);
        let clip = rows.tree.create_clip_rect(frame());
        rows.tree.set_children(clip, vec![rows.image]);
        rows.tree.set_root(clip);
        (rows, clip)
    };
    for scale in [1., 1.5] {
        let (mut rows, clip) = clipped();
        let full = ROW * ROWS as f32;
        // Wider, taller, shorter until rows are cut and lost, and back.
        let sizes = [
            (WIDTH, full),
            (WIDTH + 1., full),
            (WIDTH + 2., full + 3.),
            (WIDTH - 1., full),
            (WIDTH - 60., full - 30.),
            (WIDTH - 110., full - 31.),
            (WIDTH - 140., full - 31.),
            (WIDTH - 60., full - 30.),
            (WIDTH, full),
            (WIDTH + 1., full),
        ];
        let mut reused = Vec::new();
        for (width, height) in sizes {
            let physical = PhysicalSize::new((width * scale) as u32, (height * scale) as u32);
            let logical = Size::new(width, height);
            let capture = |gpu: &mut WgpuRenderer, scene: &DisplayList| {
                gpu.resize(physical);
                gpu.request_capture();
                let before = gpu.counters();
                gpu.render(scene, f64::from(scale)).unwrap();
                let after = gpu.counters();
                let pixels = gpu.take_capture().unwrap().unwrap().rgba8;
                (
                    pixels,
                    after.pictures_reused - before.pictures_reused,
                    after.glyph_instances - before.glyph_instances,
                )
            };
            let (actual, hits, glyphs) = capture(&mut gpu, &window_scene(&mut rows, clip, logical));
            // New recordings: nothing of an earlier frame can match them.
            let (mut fresh, fresh_clip) = clipped();
            let (expected, misses, fresh_glyphs) = capture(
                &mut reference,
                &window_scene(&mut fresh, fresh_clip, logical),
            );
            assert_eq!(misses, 0);
            assert!(actual == expected, "{width}x{height} at {scale} differs");
            assert_eq!(glyphs, fresh_glyphs, "{width}x{height} at {scale}");
            reused.push(hits);
        }
        let rows = ROWS as u64;
        // The first frame lowers every row. Later ones reuse all rows whose
        // text the window still shows whole.
        assert_eq!(reused[..4], [0, rows, rows, rows], "at {scale}");
        assert_eq!(reused[8..], [rows, rows], "at {scale}");
        assert!(reused[4] >= rows - 2 && reused[4] < rows, "{reused:?}");
        assert!(
            reused[6] < rows / 2,
            "cut text is lowered again: {reused:?}"
        );
    }
}

#[test]
fn a_capture_of_another_size_does_not_disturb_the_kept_rows() {
    use incular_platform::PhysicalSize;
    let Some(mut gpu) = renderer("window and capture") else {
        return;
    };
    gpu.resize(PhysicalSize::new(WIDTH as u32 + 31, 300));
    let runs = runs();
    let mut rows = Rows::new(&runs);
    let window = |rows: &mut Rows, gpu: &mut WgpuRenderer| {
        let scene = rows.tree.flatten();
        gpu.request_capture();
        gpu.render(&scene, 1.).unwrap();
        gpu.take_capture().unwrap().unwrap().rgba8
    };
    let first = window(&mut rows, &mut gpu);
    let (image, reused) = rows.capture(&mut gpu);
    assert_eq!(reused, ROWS as u64);
    let (again, reused) = rows.capture(&mut gpu);
    assert_eq!(reused, ROWS as u64);
    assert_same_pixels("captured twice", &again, &image);
    assert!(window(&mut rows, &mut gpu) == first, "the window changed");

    let Some(mut fresh) = renderer("fresh lowering") else {
        return;
    };
    let (expected, _) = rows.capture(&mut fresh);
    assert_same_pixels("capture", &image, &expected);
}

#[test]
fn scrolled_rows_are_reused_while_their_window_is_resized() {
    use incular_platform::PhysicalSize;
    let (Some(mut gpu), Some(mut reference)) =
        (renderer("scrolled rows"), renderer("fresh scrolled rows"))
    else {
        return;
    };
    let runs = runs();
    let clipped = |scroll: f32| {
        let mut rows = Rows::new(&runs);
        let clip = rows.tree.create_clip_rect(frame());
        rows.tree.set_children(clip, vec![rows.image]);
        rows.tree.set_root(clip);
        rows.tree
            .update_transform(rows.root, Transform::translation(Offset::new(0., -scroll)));
        (rows, clip)
    };
    let (mut rows, clip) = clipped(0.);
    let full = ROW * ROWS as f32;
    let mut reused = Vec::new();
    // Scrolling gives the rows a slot, so they may move without being
    // lowered again; then the window changes size at rest and in motion.
    for (scroll, width, height) in [
        (0., WIDTH, full),
        (3., WIDTH, full),
        (7.5, WIDTH, full),
        (7.5, WIDTH + 1., full + 1.),
        (7.5, WIDTH - 1., full - 5.),
        (11.25, WIDTH + 2., full - 5.),
        (0., WIDTH - 120., full - 40.),
        (0., WIDTH, full),
    ] {
        let physical = PhysicalSize::new(width as u32, height as u32);
        let logical = Size::new(width, height);
        let capture = |gpu: &mut WgpuRenderer, scene: &DisplayList| {
            gpu.resize(physical);
            gpu.request_capture();
            let before = gpu.counters().pictures_reused;
            gpu.render(scene, 1.).unwrap();
            let hits = gpu.counters().pictures_reused - before;
            (gpu.take_capture().unwrap().unwrap().rgba8, hits)
        };
        rows.tree
            .update_transform(rows.root, Transform::translation(Offset::new(0., -scroll)));
        let (actual, hits) = capture(&mut gpu, &window_scene(&mut rows, clip, logical));
        let (mut fresh, fresh_clip) = clipped(scroll);
        let (expected, _) = capture(
            &mut reference,
            &window_scene(&mut fresh, fresh_clip, logical),
        );
        assert!(actual == expected, "{width}x{height} at {scroll} differs");
        reused.push(hits);
    }
    // The two sizes that follow a frame at the same scroll position.
    assert_eq!([reused[3], reused[7]], [ROWS as u64; 2], "{reused:?}");
}
