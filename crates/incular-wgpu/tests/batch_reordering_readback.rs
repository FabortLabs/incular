//! Batches that move past text they do not touch, and repeated paths drawn
//! as one instanced draw, leave every pixel as the source order paints it.
//!
//! Each scene is compared with a reference that cannot be reordered or
//! merged but paints the same pixels: every row is wrapped in a clip that
//! covers exactly that row (batches only move past text under the same
//! clip), and every icon is its own path (instancing needs one mesh key).
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use std::sync::Arc;

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{
    Brush, DisplayList, FillRule, GlyphRun, LayerTree, PaintCommand, Path, RRect,
};
use incular_text::{TextAlign, TextEngine, TextStyle};
use incular_wgpu::{GpuCounters, WgpuRenderer};

const WIDTH: f32 = 160.;
const ROW: f32 = 20.;
const ROWS: usize = 50;

fn frame() -> Rect {
    Rect::from_origin_size(Offset::ZERO, Size::new(WIDTH, ROW * ROWS as f32))
}

fn row_rect(row: usize) -> Rect {
    Rect::from_origin_size(Offset::new(0., ROW * row as f32), Size::new(WIDTH, ROW))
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
    assert!(
        !run.glyphs.is_empty(),
        "the label must shape to real glyphs"
    );
    run
}

fn icon() -> Arc<Path> {
    let mut builder = Path::builder();
    builder
        .move_to(Offset::new(0., 0.))
        .line_to(Offset::new(12., 0.))
        .line_to(Offset::new(6., 12.))
        .close();
    Arc::new(builder.build())
}

fn translated(list: &mut DisplayList, offset: Offset, paint: impl FnOnce(&mut DisplayList)) {
    list.push(PaintCommand::PushTransform {
        transform: Transform::translation(offset),
    });
    paint(list);
    list.push(PaintCommand::PopTransform);
}

fn fill(list: &mut DisplayList, path: Arc<Path>, color: Color) {
    list.push(PaintCommand::FillPath {
        path,
        brush: Brush::Solid(color),
        fill_rule: FillRule::NonZero,
    });
}

fn text(list: &mut DisplayList, run: &Arc<GlyphRun>, offset: Offset) {
    translated(list, offset, |list| {
        list.push(PaintCommand::GlyphRun {
            run: run.clone(),
            color: Color::rgba(20, 20, 20, 255),
        });
    });
}

/// One list of rows. With `isolated`, each row sits in its own clip.
fn rows(isolated: bool, mut row: impl FnMut(&mut DisplayList, usize)) -> DisplayList {
    let mut list = DisplayList::new();
    for index in 0..ROWS {
        if isolated {
            list.push(PaintCommand::PushClip {
                rect: row_rect(index),
            });
        }
        row(&mut list, index);
        if isolated {
            list.push(PaintCommand::PopClip);
        }
    }
    list
}

struct Frame {
    rgba8: Vec<u8>,
    before: GpuCounters,
    after: GpuCounters,
}

impl Frame {
    fn draw_calls(&self) -> u64 {
        self.after.draw_calls - self.before.draw_calls
    }

    fn path_draw_calls(&self) -> u64 {
        self.after.path_draw_calls - self.before.path_draw_calls
    }

    fn path_instances_merged(&self) -> u64 {
        self.after.path_instances_merged - self.before.path_instances_merged
    }
}

fn capture(gpu: &mut WgpuRenderer, list: DisplayList) -> Frame {
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(list, frame());
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, frame(), 1.)
        .unwrap();
    let before = gpu.counters();
    let rgba8 = gpu.capture_layer_image(&scene).unwrap().rgba8;
    Frame {
        rgba8,
        before,
        after: gpu.counters(),
    }
}

fn assert_same_pixels(name: &str, actual: &Frame, reference: &Frame) {
    let differing = actual
        .rgba8
        .as_chunks::<4>()
        .0
        .iter()
        .zip(reference.rgba8.as_chunks::<4>().0)
        .position(|(a, b)| a != b);
    if let Some(index) = differing {
        let x = index % WIDTH as usize;
        let y = index / WIDTH as usize;
        panic!("{name}: pixel ({x}, {y}) differs from the source-order reference");
    }
}

fn shade(index: usize) -> Color {
    if index.is_multiple_of(2) {
        Color::rgba(230, 240, 255, 255)
    } else {
        Color::rgba(255, 245, 225, 255)
    }
}

#[test]
fn row_backgrounds_move_past_the_text_above_them() {
    let Some(mut gpu) = renderer("rectangle reordering") else {
        return;
    };
    let mut engine = TextEngine::new();
    let run = label(&mut engine, "Row label");
    let scene = |isolated| {
        rows(isolated, |list, index| {
            list.push(PaintCommand::Rect {
                rect: row_rect(index),
                color: shade(index),
            });
            text(list, &run, row_rect(index).origin + Offset::new(24., 2.));
        })
    };
    let reference = capture(&mut gpu, scene(true));
    let reordered = capture(&mut gpu, scene(false));
    assert_same_pixels("row backgrounds", &reordered, &reference);
    assert!(
        reordered.draw_calls() * 4 < reference.draw_calls(),
        "backgrounds should share one rectangle draw: {} vs {} draws",
        reordered.draw_calls(),
        reference.draw_calls()
    );
}

#[test]
fn rounded_row_backgrounds_move_past_the_text_above_them() {
    let Some(mut gpu) = renderer("rounded rectangle reordering") else {
        return;
    };
    let mut engine = TextEngine::new();
    let run = label(&mut engine, "Chip");
    let scene = |isolated| {
        rows(isolated, |list, index| {
            let chip = Rect::from_origin_size(
                row_rect(index).origin + Offset::new(4., 1.),
                Size::new(80., ROW - 2.),
            );
            list.push(PaintCommand::RRect {
                rrect: RRect::uniform(chip, 6.),
                brush: Brush::Solid(shade(index)),
            });
            text(list, &run, chip.origin + Offset::new(8., 1.));
        })
    };
    let reference = capture(&mut gpu, scene(true));
    let reordered = capture(&mut gpu, scene(false));
    assert_same_pixels("rounded chips", &reordered, &reference);
    assert!(
        reordered.draw_calls() < reference.draw_calls(),
        "chips should batch past their labels: {} vs {} draws",
        reordered.draw_calls(),
        reference.draw_calls()
    );
}

#[test]
fn a_highlight_over_text_still_paints_after_it() {
    let Some(mut gpu) = renderer("overlapping highlight") else {
        return;
    };
    let mut engine = TextEngine::new();
    let run = label(&mut engine, "Highlighted words");
    let scene = |isolated| {
        rows(isolated, |list, index| {
            list.push(PaintCommand::Rect {
                rect: row_rect(index),
                color: Color::WHITE,
            });
            text(list, &run, row_rect(index).origin + Offset::new(4., 2.));
            // Drawn after the text and covering it: it must stay on top.
            list.push(PaintCommand::Rect {
                rect: Rect::from_origin_size(
                    row_rect(index).origin + Offset::new(2., 2.),
                    Size::new(60., 14.),
                ),
                color: Color::rgba(255, 220, 0, 160),
            });
        })
    };
    let reference = capture(&mut gpu, scene(true));
    let reordered = capture(&mut gpu, scene(false));
    assert_same_pixels("highlight over text", &reordered, &reference);
}

#[test]
fn repeated_icons_draw_as_one_instanced_path() {
    let Some(mut gpu) = renderer("path instancing") else {
        return;
    };
    let path = icon();
    let scene = |isolated: bool| {
        let mut list = DisplayList::new();
        for index in 0..ROWS {
            // Neighbours overlap, so source order decides the blended color.
            let offset = Offset::new(
                4. + 8. * (index % 10) as f32,
                4. + 18. * (index / 10) as f32,
            );
            let color = if index.is_multiple_of(2) {
                Color::rgba(200, 30, 60, 170)
            } else {
                Color::rgba(30, 90, 220, 170)
            };
            // A clip two pixels clear of the icon changes no pixel, but a
            // different clip per icon keeps the draws apart.
            if isolated {
                list.push(PaintCommand::PushClip {
                    rect: Rect::from_origin_size(offset - Offset::new(2., 2.), Size::new(16., 16.)),
                });
            }
            translated(&mut list, offset, |list| fill(list, path.clone(), color));
            if isolated {
                list.push(PaintCommand::PopClip);
            }
        }
        list
    };
    let reference = capture(&mut gpu, scene(true));
    let instanced = capture(&mut gpu, scene(false));
    assert_same_pixels("instanced icons", &instanced, &reference);
    assert_eq!(reference.path_instances_merged(), 0);
    assert_eq!(instanced.path_draw_calls(), 1);
    assert_eq!(instanced.path_instances_merged(), ROWS as u64 - 1);
}

#[test]
fn icons_beside_labels_merge_past_the_labels() {
    let Some(mut gpu) = renderer("icon and label rows") else {
        return;
    };
    let mut engine = TextEngine::new();
    let run = label(&mut engine, "Inbox");
    let path = icon();
    let scene = |isolated| {
        rows(isolated, |list, index| {
            let origin = row_rect(index).origin;
            translated(list, origin + Offset::new(4., 4.), |list| {
                fill(list, path.clone(), Color::rgba(40, 120, 60, 255));
            });
            text(list, &run, origin + Offset::new(28., 2.));
        })
    };
    let reference = capture(&mut gpu, scene(true));
    let merged = capture(&mut gpu, scene(false));
    assert_same_pixels("icon rows", &merged, &reference);
    assert_eq!(reference.path_draw_calls(), ROWS as u64);
    assert_eq!(merged.path_draw_calls(), 1);
    assert_eq!(merged.path_instances_merged(), ROWS as u64 - 1);
}

#[test]
fn an_icon_over_a_label_keeps_its_place_after_the_label() {
    let Some(mut gpu) = renderer("icon over text") else {
        return;
    };
    let mut engine = TextEngine::new();
    let run = label(&mut engine, "Covered");
    let path = icon();
    let scene = |isolated| {
        rows(isolated, |list, index| {
            let origin = row_rect(index).origin;
            text(list, &run, origin + Offset::new(4., 2.));
            translated(list, origin + Offset::new(8., 3.), |list| {
                fill(list, path.clone(), Color::rgba(0, 160, 200, 200));
            });
        })
    };
    let reference = capture(&mut gpu, scene(true));
    let unmoved = capture(&mut gpu, scene(false));
    // Each icon stays after its own label. Labels may still move back past
    // earlier rows' icons, which lets those icons draw together; the
    // pixels are what must not change.
    assert_same_pixels("icon over text", &unmoved, &reference);
}

#[test]
fn backgrounds_move_past_text_whose_lines_they_miss() {
    let Some(mut gpu) = renderer("line-aware reordering") else {
        return;
    };
    let mut engine = TextEngine::new();
    let heading = label(&mut engine, "Header");
    let run = label(&mut engine, "Chip");
    // A toolbar chip, then a header at the top right and a footer at the
    // bottom left. The union of the two labels' glyphs spans every row, but
    // each label is one line and no chip touches either, so every chip can
    // join the toolbar's batch ahead of the text.
    let scene = |isolated| {
        let mut list = DisplayList::new();
        list.push(PaintCommand::RRect {
            rrect: RRect::uniform(
                Rect::from_origin_size(Offset::new(4., 1.), Size::new(80., ROW - 2.)),
                6.,
            ),
            brush: Brush::Solid(shade(1)),
        });
        text(&mut list, &heading, Offset::new(100., 2.));
        text(
            &mut list,
            &heading,
            row_rect(ROWS - 1).origin + Offset::new(4., 2.),
        );
        let body = rows(isolated, |list, index| {
            if index == 0 || index == ROWS - 1 {
                return;
            }
            let chip = Rect::from_origin_size(
                row_rect(index).origin + Offset::new(4., 1.),
                Size::new(80., ROW - 2.),
            );
            list.push(PaintCommand::RRect {
                rrect: RRect::uniform(chip, 6.),
                brush: Brush::Solid(shade(index)),
            });
            text(list, &run, chip.origin + Offset::new(8., 1.));
        });
        for command in body.commands() {
            list.push(command.clone());
        }
        list
    };
    let reference = capture(&mut gpu, scene(true));
    let reordered = capture(&mut gpu, scene(false));
    assert_same_pixels("chips under spread-out text", &reordered, &reference);
    assert_eq!(
        reordered.draw_calls(),
        2,
        "one chip draw and one text draw, against {} unmerged",
        reference.draw_calls()
    );
}

/// A row of three kinds: a rounded background, then `accent_first`'s order
/// of a hard accent bar and a label.
fn three_kind_rows(isolated: bool, run: &Arc<GlyphRun>, accent_first: bool) -> DisplayList {
    rows(isolated, |list, index| {
        let origin = row_rect(index).origin;
        list.push(PaintCommand::RRect {
            rrect: RRect::uniform(
                Rect::from_origin_size(
                    origin + Offset::new(2., 1.),
                    Size::new(WIDTH - 4., ROW - 2.),
                ),
                5.,
            ),
            brush: Brush::Solid(shade(index)),
        });
        let accent = |list: &mut DisplayList| {
            list.push(PaintCommand::Rect {
                rect: Rect::from_origin_size(origin + Offset::new(6., 5.), Size::new(4., 10.)),
                color: Color::rgba(200, 40, 40, 255),
            });
        };
        if accent_first {
            accent(list);
        }
        text(list, run, origin + Offset::new(24., 2.));
        if !accent_first {
            accent(list);
        }
    })
}

#[test]
fn rows_of_three_kinds_draw_once_per_kind() {
    let Some(mut gpu) = renderer("three-kind rows") else {
        return;
    };
    let mut engine = TextEngine::new();
    let run = label(&mut engine, "Row label");
    for accent_first in [true, false] {
        let reference = capture(&mut gpu, three_kind_rows(true, &run, accent_first));
        let merged = capture(&mut gpu, three_kind_rows(false, &run, accent_first));
        assert_same_pixels("three-kind rows", &merged, &reference);
        // Each row's background, accent and label join the first row's
        // batches, looking back past the other two kinds.
        assert_eq!(
            merged.draw_calls(),
            3,
            "accent first: {accent_first}; reference drew {}",
            reference.draw_calls()
        );
    }
}

#[test]
fn rows_with_path_icons_draw_once_per_kind() {
    let Some(mut gpu) = renderer("icon rows with backgrounds") else {
        return;
    };
    let mut engine = TextEngine::new();
    let run = label(&mut engine, "Inbox");
    let path = icon();
    let scene = |isolated| {
        rows(isolated, |list, index| {
            let origin = row_rect(index).origin;
            list.push(PaintCommand::RRect {
                rrect: RRect::uniform(
                    Rect::from_origin_size(
                        origin + Offset::new(1., 1.),
                        Size::new(WIDTH - 2., ROW - 2.),
                    ),
                    4.,
                ),
                brush: Brush::Solid(shade(index)),
            });
            // Inset so the next row's background stays clear of the
            // icon's antialiased edge.
            translated(list, origin + Offset::new(5., 3.), |list| {
                fill(list, path.clone(), Color::rgba(40, 120, 60, 255));
            });
            text(list, &run, origin + Offset::new(28., 2.));
        })
    };
    let reference = capture(&mut gpu, scene(true));
    let merged = capture(&mut gpu, scene(false));
    assert_same_pixels("icon rows with backgrounds", &merged, &reference);
    // Backgrounds move back past the icons and labels, icons past the
    // labels: one rounded draw, one instanced path draw, one text draw.
    assert_eq!(merged.path_draw_calls(), 1);
    assert_eq!(
        merged.draw_calls(),
        3,
        "reference drew {}",
        reference.draw_calls()
    );
}

/// A concave star (no convex scan), as a vector icon set draws it.
fn star() -> Arc<Path> {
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

/// Paints the star turned by `radians` and scaled by 0.8 about `centre`,
/// as a rotated icon button or a spinner frame draws it.
fn rotated_star(
    list: &mut DisplayList,
    path: &Arc<Path>,
    centre: Offset,
    radians: f32,
    color: Color,
) {
    list.push(PaintCommand::PushTransform {
        transform: Transform::translation(centre)
            .then(Transform::rotation(radians))
            .then(Transform::scale(0.8))
            .then(Transform::translation(Offset::new(-7., -7.))),
    });
    fill(list, path.clone(), color);
    list.push(PaintCommand::PopTransform);
}

#[test]
fn rotated_icons_beside_labels_merge_past_the_labels() {
    let Some(mut gpu) = renderer("rotated icon rows") else {
        return;
    };
    let mut engine = TextEngine::new();
    let run = label(&mut engine, "Sync");
    let path = star();
    let scene = |isolated| {
        rows(isolated, |list, index| {
            let origin = row_rect(index).origin;
            // Each row turns its icon a little further, about its centre.
            let angle = 0.1 + 0.05 * index as f32;
            rotated_star(
                list,
                &path,
                origin + Offset::new(10., 10.),
                angle,
                Color::rgba(40, 120, 60, 255),
            );
            text(list, &run, origin + Offset::new(28., 2.));
        })
    };
    let reference = capture(&mut gpu, scene(true));
    let merged = capture(&mut gpu, scene(false));
    assert_same_pixels("rotated icon rows", &merged, &reference);
    assert_eq!(reference.path_draw_calls(), ROWS as u64);
    assert_eq!(merged.path_draw_calls(), 1);
    assert_eq!(merged.path_instances_merged(), ROWS as u64 - 1);
}

#[test]
fn a_rotated_icon_over_a_label_keeps_its_place_after_the_label() {
    let Some(mut gpu) = renderer("rotated icon over text") else {
        return;
    };
    let mut engine = TextEngine::new();
    let run = label(&mut engine, "Covered");
    let path = star();
    let scene = |isolated| {
        rows(isolated, |list, index| {
            let origin = row_rect(index).origin;
            text(list, &run, origin + Offset::new(4., 2.));
            rotated_star(
                list,
                &path,
                origin + Offset::new(14., 10.),
                0.6,
                Color::rgba(0, 160, 200, 200),
            );
        })
    };
    let reference = capture(&mut gpu, scene(true));
    let unmoved = capture(&mut gpu, scene(false));
    assert_same_pixels("rotated icon over text", &unmoved, &reference);
}

#[test]
fn a_skewed_icon_keeps_source_order() {
    let Some(mut gpu) = renderer("skewed icon rows") else {
        return;
    };
    let mut engine = TextEngine::new();
    let run = label(&mut engine, "Skew");
    let path = star();
    let scene = |isolated| {
        rows(isolated, |list, index| {
            let origin = row_rect(index).origin;
            list.push(PaintCommand::PushTransform {
                transform: Transform::translation(origin + Offset::new(4., 4.))
                    .then(Transform::skew(0.4, 0.)),
            });
            fill(list, path.clone(), Color::rgba(40, 120, 60, 255));
            list.push(PaintCommand::PopTransform);
            text(list, &run, origin + Offset::new(28., 2.));
        })
    };
    let reference = capture(&mut gpu, scene(true));
    let unmerged = capture(&mut gpu, scene(false));
    assert_same_pixels("skewed icon rows", &unmerged, &reference);
    // A skew stretches the fringe unevenly: such paths get no bounds.
    assert_eq!(unmerged.path_draw_calls(), ROWS as u64);
}

/// A grid fills one cell at a time. On the second row the union of the
/// first row's icons and the new row's first icon covers the blank cells.
fn icon_grid(isolated: bool, reverse: bool) -> DisplayList {
    let path = star();
    let mut scene = DisplayList::new();
    for y in 0..32 {
        for x in 0..5 {
            let left = if reverse { 4 - x } else { x };
            let top = if reverse { 31 - y } else { y };
            let origin = Offset::new(left as f32 * 32., top as f32 * 28.);
            let cell = Rect::from_origin_size(origin, Size::new(32., 28.));
            if isolated {
                scene.push(PaintCommand::PushClip { rect: cell });
            }
            scene.push(PaintCommand::Rect {
                rect: cell,
                color: shade(x + y),
            });
            rotated_star(
                &mut scene,
                &path,
                origin + Offset::new(16.25, 14.5),
                0.06 * (x + y) as f32,
                Color::rgba(35, 130, 50, 180),
            );
            if isolated {
                scene.push(PaintCommand::PopClip);
            }
        }
    }
    scene
}

#[test]
fn icon_grid_backgrounds_can_cross_empty_cells_in_the_current_row() {
    let Some(mut gpu) = renderer("grid batches") else {
        return;
    };
    for reverse in [false, true] {
        let reference = capture(&mut gpu, icon_grid(true, reverse));
        let actual = capture(&mut gpu, icon_grid(false, reverse));
        assert_same_pixels("rotated star grid", &actual, &reference);
        eprintln!(
            "grid draws {}, path draws {}",
            actual.draw_calls(),
            actual.path_draw_calls()
        );
        assert_eq!(actual.draw_calls(), 2);
        assert_eq!(actual.path_draw_calls(), 1);
    }
}

#[test]
fn a_grid_overlay_keeps_its_order_over_both_bands_and_their_fringes() {
    let Some(mut gpu) = renderer("grid overlap") else {
        return;
    };
    for y in [12., 48.] {
        for x in [11., 24.] {
            let scene = |isolate| {
                let mut list = DisplayList::new();
                list.push(PaintCommand::Rect {
                    rect: frame(),
                    color: Color::WHITE,
                });
                for top in [10.5, 46.5] {
                    let card = Rect::from_origin_size(Offset::new(10.25, top), Size::new(12., 12.));
                    list.push(PaintCommand::RRect {
                        rrect: RRect::uniform(card, 2.),
                        brush: Brush::Solid(Color::rgba(180, 20, 70, 200)),
                    });
                }
                if isolate {
                    list.push(PaintCommand::PushClip {
                        rect: Rect::from_origin_size(Offset::ZERO, Size::new(80., 80.)),
                    });
                }
                list.push(PaintCommand::Rect {
                    rect: Rect::from_origin_size(Offset::new(x, y), Size::new(10., 8.)),
                    color: Color::rgba(10, 100, 200, 160),
                });
                if isolate {
                    list.push(PaintCommand::PopClip);
                }
                list
            };
            let reference = capture(&mut gpu, scene(true));
            let actual = capture(&mut gpu, scene(false));
            assert_same_pixels("grid overlay", &actual, &reference);
            assert_eq!(actual.draw_calls(), 3, "overlay at ({x}, {y})");
        }
    }
}
