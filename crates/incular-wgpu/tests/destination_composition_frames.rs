//! Window frames that read their destination (backdrop filters, blend
//! groups) compose into a target sized from the clips and transforms in
//! draw order, and still draw everything outside it.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use std::sync::Arc;

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_platform::PhysicalSize;
use incular_rendering::{
    BackdropEffect, BlendMode, ClipCoverage, ColorFilter, DisplayList, GaussianBlur, ImageFilter,
    LayerId, LayerTree, PaintCommand, RRect,
};
use incular_wgpu::{CapturedFrame, FrameOutcome, WgpuRenderer};

const BLUE: [u8; 4] = [0, 0, 255, 255];
const WHITE: [u8; 4] = [255; 4];

fn renderer(width: u32, height: u32) -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(mut renderer) => {
            renderer.resize(PhysicalSize::new(width, height));
            Some(renderer)
        }
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No WGPU renderer for destination frames: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

fn frame(renderer: &mut WgpuRenderer, list: &DisplayList) -> CapturedFrame {
    renderer.request_capture();
    assert!(matches!(
        renderer.render(list, 1.).unwrap(),
        FrameOutcome::Presented(_)
    ));
    renderer.take_capture().expect("requested capture").unwrap()
}

fn pixel(frame: &CapturedFrame, x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * frame.width + x) * 4) as usize;
    frame.rgba8[offset..offset + 4].try_into().unwrap()
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

fn fill(rect: Rect, color: Color) -> PaintCommand {
    PaintCommand::Rect { rect, color }
}

/// A backdrop stage that replaces what it reads with `color`.
fn backdrop(enabled: bool, color: Color, bounds: Rect) -> PaintCommand {
    PaintCommand::PushBackdropFilter {
        layer: LayerId::canvas_group(0),
        effect: Arc::new(BackdropEffect {
            image_filter: Some(Arc::new(ImageFilter::color(
                ColorFilter::mode(color, BlendMode::Src).unwrap(),
            ))),
            ..GaussianBlur::uniform(0.).into()
        }),
        blend_mode: BlendMode::Src,
        enabled,
        stage: None,
        backdrop_key: None,
        generation: 0,
        bounds,
    }
}

fn list(commands: impl IntoIterator<Item = PaintCommand>) -> DisplayList {
    let mut list = DisplayList::new();
    for command in commands {
        list.push(command);
    }
    list
}

#[test]
fn replacing_a_picture_rechecks_destination_reads_before_slot_replay() {
    let Some(mut gpu) = renderer(40, 32) else {
        return;
    };
    let mut tree = LayerTree::new();
    let bounds = rect(0., 0., 4., 4.);
    let plain = || list([fill(bounds, Color::WHITE)]);
    let background = tree.create_picture(plain(), bounds);
    let marker = tree.create_picture(plain(), bounds);
    let pan = tree.create_transform(Transform::IDENTITY);
    tree.set_children(pan, vec![marker]);
    let root = tree.create_transform(Transform::IDENTITY);
    tree.set_children(root, vec![background, pan]);
    tree.set_root(root);
    let move_to = |tree: &mut LayerTree, x| {
        tree.update_transform(pan, Transform::translation(Offset::new(x, 0.)));
        tree.flatten()
    };
    let _ = move_to(&mut tree, 8.);
    let _ = frame(&mut gpu, &move_to(&mut tree, 10.));
    let _ = frame(&mut gpu, &move_to(&mut tree, 12.));
    let replays = gpu.counters().slot_table_frames;
    assert!(replays > 0);
    tree.update_picture(
        background,
        list([
            fill(bounds, Color::WHITE),
            PaintCommand::PushBlend {
                layer: LayerId::canvas_group(0),
                mode: BlendMode::Multiply,
                generation: 1,
                bounds,
            },
            fill(bounds, Color::rgba(0, 0, 255, 255)),
            PaintCommand::PopEffect,
        ]),
        bounds,
    );
    for x in [14, 16] {
        let pixels = frame(&mut gpu, &move_to(&mut tree, x as f32));
        assert_eq!(pixel(&pixels, 1, 1), BLUE);
        assert_eq!(pixel(&pixels, x + 1, 1), WHITE);
        assert_eq!(gpu.counters().slot_table_frames, replays);
    }
}

#[test]
fn an_active_backdrop_reads_the_whole_window_only_without_a_finite_clip() {
    let Some(mut renderer) = renderer(40, 32) else {
        return;
    };
    let marker = rect(8., 12., 4., 5.);
    let red = Color::rgba(255, 0, 0, 255);
    for (before, after, enabled, whole_window) in [
        (vec![], vec![], true, true),
        (vec![], vec![], false, false),
        (
            vec![PaintCommand::PushClip { rect: marker }],
            vec![PaintCommand::PopClip],
            true,
            false,
        ),
        // A difference clip still reaches the rest of the window.
        (
            vec![PaintCommand::PushClipRectDifference {
                rect: marker,
                is_anti_alias: false,
            }],
            vec![PaintCommand::PopClip],
            true,
            true,
        ),
        // A clip that ended before the backdrop does not bound it.
        (
            vec![
                PaintCommand::PushClip { rect: marker },
                PaintCommand::PopClip,
            ],
            vec![],
            true,
            true,
        ),
    ] {
        let mut commands = vec![
            fill(rect(0., 0., 40., 32.), Color::rgba(0, 0, 255, 255)),
            PaintCommand::PushOpacity {
                layer: LayerId::canvas_group(1),
                alpha: 0.5,
                generation: 0,
                bounds: marker,
            },
        ];
        commands.extend(before);
        commands.push(backdrop(enabled, red, marker));
        commands.push(PaintCommand::PopEffect);
        commands.extend(after);
        commands.push(PaintCommand::PopOpacity);
        let frame = frame(&mut renderer, &list(commands));
        assert_eq!(
            pixel(&frame, 39, 31) != BLUE,
            whole_window,
            "corner {:?}, enabled {enabled}",
            pixel(&frame, 39, 31)
        );
    }
}

#[test]
fn backdrop_receiving_bounds_intersect_transformed_clips_and_unwind() {
    let Some(mut renderer) = renderer(40, 32) else {
        return;
    };
    let mut commands = vec![
        fill(rect(0., 0., 40., 32.), Color::rgba(0, 0, 255, 255)),
        PaintCommand::PushClip {
            rect: rect(3., 3., 10., 10.),
        },
        PaintCommand::PushTransform {
            transform: Transform::translation(Offset::new(5., 6.)),
        },
        // The oval lands at (7, 4)-(17, 11).
        PaintCommand::PushClipOval {
            rect: rect(0., 0., 10., 7.),
            coverage: ClipCoverage::AntiAlias,
            isolation: None,
            clip_transform: Some(Transform::translation(Offset::new(2., -2.)).into()),
        },
        // The hole lands at (8, 7)-(10, 9).
        PaintCommand::PushClipRectDifference {
            rect: rect(3., 1., 2., 2.),
            is_anti_alias: false,
        },
        backdrop(true, Color::WHITE, rect(0., 0., 0., 0.)),
        PaintCommand::PopEffect,
        PaintCommand::PopClip,
        PaintCommand::PopClip,
        PaintCommand::PopTransform,
        PaintCommand::PopClip,
    ];
    let clipped = frame(&mut renderer, &list(commands.clone()));
    assert_eq!(pixel(&clipped, 11, 7), WHITE);
    assert_eq!(pixel(&clipped, 8, 7), BLUE, "inside the difference hole");
    assert_eq!(pixel(&clipped, 4, 4), BLUE, "outside the oval");
    assert_eq!(pixel(&clipped, 20, 20), BLUE);

    // Once every clip has unwound, a second stage reads the whole window.
    commands.push(backdrop(true, Color::WHITE, rect(0., 0., 0., 0.)));
    commands.push(PaintCommand::PopEffect);
    let unwound = frame(&mut renderer, &list(commands));
    assert_eq!(pixel(&unwound, 20, 20), WHITE);
    assert_eq!(pixel(&unwound, 39, 31), WHITE);
}

#[test]
fn destination_composition_follows_nested_affines_in_draw_order() {
    let Some(mut renderer) = renderer(40, 32) else {
        return;
    };
    let frame = frame(
        &mut renderer,
        &list([
            PaintCommand::PushTransform {
                transform: Transform::translation(Offset::new(30., 20.)),
            },
            PaintCommand::PushTransform {
                transform: Transform::from_coefficients([0., 2., -3., 0., 0., 0.]),
            },
            // (1..5, 2..7) maps to (9..24, 22..30).
            PaintCommand::HardEdgeRect {
                rect: rect(1., 2., 4., 5.),
                color: Color::WHITE,
            },
            PaintCommand::PopTransform,
            PaintCommand::PopTransform,
            PaintCommand::HardEdgeRect {
                rect: rect(35., 2., 2., 2.),
                color: Color::WHITE,
            },
            // A destination-reading group elsewhere in the window.
            PaintCommand::PushBlend {
                layer: LayerId::canvas_group(0),
                mode: BlendMode::Multiply,
                generation: 0,
                bounds: rect(0., 0., 4., 4.),
            },
            fill(rect(0., 0., 4., 4.), Color::WHITE),
            PaintCommand::PopEffect,
        ]),
    );
    assert_eq!(pixel(&frame, 9, 22), WHITE);
    assert_eq!(pixel(&frame, 23, 29), WHITE);
    assert_eq!(pixel(&frame, 35, 2), WHITE);
    assert_eq!(pixel(&frame, 36, 3), WHITE);
    assert_eq!(pixel(&frame, 8, 22), [0; 4]);
    assert_eq!(pixel(&frame, 30, 10), [0; 4]);
}

#[test]
fn a_destination_read_inside_nested_clips_stays_inside_them() {
    let Some(mut renderer) = renderer(40, 32) else {
        return;
    };
    let red = Color::rgba(255, 0, 0, 255);
    let frame = frame(
        &mut renderer,
        &list([
            fill(rect(0., 0., 40., 32.), red),
            // A sibling clip before the reading group.
            PaintCommand::PushClip {
                rect: rect(30., 20., 10., 10.),
            },
            fill(rect(0., 0., 40., 32.), Color::rgba(0, 255, 0, 255)),
            PaintCommand::PopClip,
            PaintCommand::PushClip {
                rect: rect(0., 0., 20., 20.),
            },
            PaintCommand::PushClip {
                rect: rect(5., 5., 10., 10.),
            },
            PaintCommand::PushBlend {
                layer: LayerId::canvas_group(0),
                mode: BlendMode::SrcIn,
                generation: 0,
                bounds: rect(0., 0., 40., 32.),
            },
            fill(rect(0., 0., 40., 32.), Color::rgba(0, 0, 255, 255)),
            PaintCommand::PopEffect,
            PaintCommand::PopClip,
            PaintCommand::PopClip,
            // A sibling clip after it.
            PaintCommand::PushClip {
                rect: rect(20., 0., 10., 10.),
            },
            fill(rect(0., 0., 40., 32.), Color::WHITE),
            PaintCommand::PopClip,
        ]),
    );
    assert_eq!(pixel(&frame, 7, 7), BLUE);
    assert_eq!(pixel(&frame, 2, 2), [255, 0, 0, 255]);
    assert_eq!(pixel(&frame, 17, 7), [255, 0, 0, 255]);
    assert_eq!(pixel(&frame, 25, 5), WHITE);
    assert_eq!(pixel(&frame, 35, 25), [0, 255, 0, 255]);
    assert_eq!(pixel(&frame, 35, 5), [255, 0, 0, 255]);
}

#[test]
fn disjoint_opacity_restores_exact_bytes_without_source_pass() {
    let Some(mut gpu) = renderer(53, 37) else {
        return;
    };
    let Some(mut baseline) = renderer(53, 37) else {
        return;
    };
    for (i, a) in [1, 7, 64, 127, 128, 254].into_iter().enumerate() {
        let scene = |force: bool| {
            let mut commands = vec![
                fill(
                    rect(0., 0., 53., 37.),
                    Color::rgba(17, 227, 57, if i % 2 == 0 { 255 } else { 137 }),
                ),
                PaintCommand::PushClip {
                    rect: rect(7., 4., 36., 31.),
                },
                PaintCommand::PushTransform {
                    transform: Transform::translation(Offset::new(5., 3.)),
                },
                PaintCommand::PushOpacity {
                    layer: LayerId::canvas_group(1),
                    generation: i as u64,
                    alpha: a as f32 / 255.,
                    bounds: rect(5., 3., 40., 30.),
                },
            ];
            // Duplicating an opaque child forces the old isolated path without
            // changing any source byte. Two others share a hard edge.
            let first = fill(rect(0., 0., 13., 10.), Color::rgba(185, 21, 255, 255));
            if force {
                commands.push(first.clone());
            }
            commands.extend([
                first,
                PaintCommand::CanvasRect {
                    rect: rect(13., 0., 9., 10.),
                    color: Color::rgba(254, 183, 11, 255),
                },
                PaintCommand::PushTransform {
                    transform: Transform::translation(Offset::new(2., 1.)),
                },
                fill(rect(29., 15., 9., 14.), Color::WHITE),
                PaintCommand::PopTransform,
                PaintCommand::PopOpacity,
                PaintCommand::PopTransform,
                PaintCommand::PopClip,
                fill(rect(20., 8., 3., 12.), Color::rgba(211, 18, 92, 163)),
            ]);
            list(commands)
        };
        let before = gpu.counters();
        let actual = frame(&mut gpu, &scene(false));
        let folded = gpu.counters();
        assert_eq!(
            folded.opacity_disjoint_rect_folds,
            before.opacity_disjoint_rect_folds + 1
        );
        assert_eq!(
            folded.offscreen_group_rerenders,
            before.offscreen_group_rerenders
        );
        let original = baseline.counters();
        let reference = frame(&mut baseline, &scene(true));
        let isolated = baseline.counters();
        if i == 0 {
            assert_eq!(
                isolated.offscreen_color_texture_creations,
                folded.offscreen_color_texture_creations + 1
            );
        }
        assert_eq!(folded.offscreen_cached_bytes, 0);
        assert!(isolated.offscreen_cached_bytes > 0);
        assert_eq!(
            isolated.offscreen_render_passes - original.offscreen_render_passes,
            folded.offscreen_render_passes - before.offscreen_render_passes + 1
        );
        assert_eq!(
            isolated.opacity_disjoint_rect_folds,
            original.opacity_disjoint_rect_folds
        );
        assert_eq!(
            isolated.opacity_restore_destination_texels
                - original.opacity_restore_destination_texels,
            folded.opacity_restore_destination_texels - before.opacity_restore_destination_texels
        );
        assert_eq!(actual.rgba8.len(), reference.rgba8.len());
        for (index, (pixel, expected)) in actual
            .rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .zip(reference.rgba8.as_chunks::<4>().0)
            .enumerate()
        {
            assert_eq!(pixel, expected, "alpha {a}, pixel {index}");
        }
    }
}

#[test]
fn disjoint_opacity_real_pictures_at_double_scale_survive_resize_and_alpha_changes() {
    let Some(mut gpu) = renderer(80, 40) else {
        return;
    };
    let mut tree = LayerTree::new();
    let root = tree.create_opacity(128. / 255.);
    let mut children = vec![];
    for i in 0..32 {
        let bounds = rect(i as f32 + 1., 2., 1., 6.);
        let picture = tree.create_picture(
            list([fill(bounds, Color::rgba(i * 7, 15, 95, 255))]),
            bounds,
        );
        children.push(picture);
    }
    tree.set_children(root, children);
    let window = tree.create_transform(Transform::IDENTITY);
    tree.set_children(window, vec![root]);
    tree.set_root(window);
    for (width, a) in [(80, 128), (87, 247), (85, 33)] {
        gpu.resize(PhysicalSize::new(width, 40));
        tree.update_opacity(root, a as f32 / 255.);
        let before = gpu.counters();
        gpu.request_capture();
        let flattened = tree.flatten();
        let promoted = flattened
            .commands()
            .iter()
            .any(|command| matches!(command, PaintCommand::PushSlot { .. }));
        gpu.render(&flattened, 2.).unwrap();
        let frame = gpu.take_capture().unwrap().unwrap();
        assert_eq!(
            gpu.counters().opacity_disjoint_rect_folds,
            before.opacity_disjoint_rect_folds + u64::from(!promoted)
        );
        // Repeated opacity changes promote the retained group to a slot,
        // where future values can be fractional and require isolation.
        if promoted {
            assert!(gpu.counters().offscreen_cached_bytes > 0);
        } else {
            assert_eq!(gpu.counters().offscreen_cached_bytes, 0);
        }
        if width == 80 {
            assert!(!promoted);
            let image = tree
                .record_offset_layer_for_image(window, rect(0., 0., 40., 20.), 2.)
                .unwrap();
            let capture = gpu.capture_layer_image(&image).unwrap();
            assert_eq!(capture.rgba8, frame.rgba8);
            assert_eq!(
                gpu.counters().opacity_disjoint_rect_folds,
                before.opacity_disjoint_rect_folds + 2
            );
        }
        for x in 0..width {
            let alpha = if (2..66).contains(&x) { a } else { 0 };
            assert_eq!(pixel(&frame, x, 6)[3], alpha);
        }
    }
}

#[test]
fn opacity_proof_preserves_clipping_and_rejects_unproven_coverage() {
    let Some(mut gpu) = renderer(48, 32) else {
        return;
    };
    let area = rect(0., 0., 48., 32.);
    let second = rect(15., 3., 10., 10.);
    let first = fill(rect(2., 3., 10., 10.), Color::WHITE);
    for case in 0..17 {
        let mut commands = vec![
            PaintCommand::PushOpacity {
                layer: LayerId::canvas_group(2),
                generation: case,
                alpha: if case == 0 { 0.5 } else { 128. / 255. },
                bounds: match case {
                    1 => rect(0., 0., 20., 20.),
                    2 => rect(0., 0., 0., 1.),
                    3 => rect(f32::NAN, 0., 10., 10.),
                    _ => area,
                },
            },
            first.clone(),
        ];
        match case {
            4 => commands.push(fill(rect(11., 3., 10., 10.), Color::BLACK)),
            5 => commands.push(fill(rect(15.25, 3., 10., 10.), Color::BLACK)),
            6 => commands.push(fill(second, Color::rgba(204, 111, 85, 254))),
            7 => commands.push(PaintCommand::RRect {
                rrect: RRect::uniform(second, 3.),
                brush: Color::BLACK.into(),
            }),
            8 => commands.extend([
                PaintCommand::PushTransform {
                    transform: Transform::scale(0.9),
                },
                fill(second, Color::BLACK),
                PaintCommand::PopTransform,
            ]),
            9 => commands.extend([
                PaintCommand::PushClipOval {
                    rect: second,
                    coverage: ClipCoverage::AntiAlias,
                    isolation: None,
                    clip_transform: None,
                },
                fill(second, Color::BLACK),
                PaintCommand::PopClip,
            ]),
            10 => commands.extend([
                PaintCommand::PushOpacity {
                    layer: LayerId::canvas_group(3),
                    generation: case,
                    alpha: 128. / 255.,
                    bounds: area,
                },
                first.clone(),
                fill(second, Color::BLACK),
                PaintCommand::PopOpacity,
            ]),
            11 => commands.extend((0..32).map(|i| fill(rect(i as f32, 20., 1., 2.), Color::BLACK))),
            14 => commands.push(fill(
                rect(15.25, 3., 10., 10.),
                Color::rgba(22, 73, 119, 127),
            )),
            15 => commands.extend([
                fill(rect(15., 3., 4.4, 10.), Color::WHITE),
                fill(rect(19.6, 3., 4., 10.), Color::BLACK),
            ]),
            16 => commands.push(fill(rect(15.5, 3., 0.25, 10.), Color::WHITE)),
            12 => commands.extend([
                backdrop(true, Color::WHITE, second),
                fill(second, Color::BLACK),
                PaintCommand::PopEffect,
            ]),
            _ => commands.push(fill(second, Color::BLACK)),
        }
        commands.push(PaintCommand::PopOpacity);
        if case == 13 {
            commands.insert(
                0,
                PaintCommand::PushClipOval {
                    rect: area,
                    coverage: ClipCoverage::AntiAlias,
                    isolation: None,
                    clip_transform: None,
                },
            );
            commands.push(PaintCommand::PopClip);
        }
        let before = gpu.counters();
        let capture = frame(&mut gpu, &list(commands.clone()));
        let after = gpu.counters();
        let eligible = matches!(case, 0 | 1 | 5 | 6 | 11 | 13);
        assert_eq!(
            after.opacity_disjoint_rect_folds,
            // In case 10 only the inner, disjoint group can fold.
            before.opacity_disjoint_rect_folds + u64::from(eligible || case == 10),
            "case {case}"
        );
        if matches!(case, 2 | 3) {
            assert!(capture.rgba8.iter().all(|&b| b == 0));
        } else if eligible {
            assert_eq!(
                after.offscreen_group_rerenders,
                before.offscreen_group_rerenders
            );
        } else {
            assert!(
                after.offscreen_group_rerenders > before.offscreen_group_rerenders,
                "case {case}"
            );
        }
        if case == 1 {
            assert_eq!(pixel(&capture, 21, 8)[3], 0);
        }
        // Force a fresh isolated source with an equivalent opaque overdraw.
        let index = usize::from(case == 13);
        let PaintCommand::PushOpacity { generation, .. } = &mut commands[index] else {
            unreachable!()
        };
        *generation += 100;
        commands.insert(index + 1, first.clone());
        let reference = frame(&mut gpu, &list(commands));
        assert_eq!(capture.rgba8, reference.rgba8, "case {case}");
    }
}

fn blur_panels(out: &mut DisplayList, base: u32, right: f32) {
    for (id, left) in [(1, 0.), (2, right)] {
        let bounds = rect(left, 0., 24., 36.);
        out.push(PaintCommand::PushClip { rect: bounds });
        out.push(PaintCommand::PushBackdropFilter {
            layer: LayerId::canvas_group(base + id),
            effect: Arc::new(GaussianBlur::uniform(3.).into()),
            blend_mode: BlendMode::SrcOver,
            enabled: true,
            stage: None,
            backdrop_key: None,
            generation: 0,
            bounds,
        });
        out.push(PaintCommand::PopEffect);
        out.push(PaintCommand::PopClip);
    }
}

#[test]
fn blur_invalidates_only_inputs_touched_by_moving_icons_and_nested_masks() {
    use incular_rendering::{Brush, FillRule, Path};

    let Some(mut gpu) = renderer(148, 36) else {
        return;
    };
    let mut icon = Path::builder();
    icon.move_to(Offset::new(0., 0.))
        .line_to(Offset::new(12., 0.))
        .line_to(Offset::new(12., 16.))
        .line_to(Offset::new(6., 9.))
        .line_to(Offset::new(0., 16.))
        .close();
    let icon = Arc::new(icon.build());
    let scene = |positions: &[f32], masked, soft_radius: Option<f32>, base: u32| {
        let mut out = list([fill(rect(0., 0., 148., 36.), Color::BLACK)]);
        for &at in positions {
            out.push(PaintCommand::PushTransform {
                transform: Transform::translation(Offset::new(at, 10.)),
            });
            if let Some(radius) = soft_radius {
                out.push(PaintCommand::PushClipRRect {
                    rrect: RRect::uniform(rect(0., 0., 12., 16.), radius),
                    coverage: ClipCoverage::AntiAlias,
                    isolation: None,
                });
            }
            if masked {
                out.push(PaintCommand::PushClipRRect {
                    rrect: RRect::uniform(rect(0., 0., 12., 16.), 4.),
                    coverage: ClipCoverage::HardEdge,
                    isolation: None,
                });
                out.push(PaintCommand::PushClipPath {
                    path: icon.clone(),
                    coverage: ClipCoverage::HardEdge,
                    fill_rule: FillRule::NonZero,
                    isolation: None,
                });
                out.push(fill(rect(0., 0., 12., 16.), Color::WHITE));
                out.push(PaintCommand::PopClip);
                out.push(PaintCommand::PopClip);
            } else {
                out.push(PaintCommand::FillPath {
                    path: icon.clone(),
                    brush: Brush::Solid(Color::WHITE),
                    fill_rule: FillRule::NonZero,
                });
            }
            if soft_radius.is_some() {
                out.push(PaintCommand::PopClip);
            }
            out.push(PaintCommand::PopTransform);
        }
        blur_panels(&mut out, base, 124.);
        out
    };
    let mut reference = renderer(148, 36).unwrap();
    let mut base = 0;
    for masked in [false, true] {
        let original = frame(&mut gpu, &scene(&[5., 60.], masked, None, 0));
        assert!(pixel(&original, 5, 16)[0] > 0);
        // Each 24px panel reads a 9px halo. At x=33 the icon
        // just clears the left input but still falls within the 3px
        // conservative mesh pad. Append, remove and reorder siblings too.
        for (positions, misses) in [
            (&[5., 80.][..], 0),
            (&[5., 25.], 1),
            (&[5., 130.], 2),
            (&[5., 133.], 1),
            (&[5., 60.], 1),
            (&[5.], 0),
            (&[80., 5.], 0),
            (&[5., 80.], 0),
            (&[5., 37.], 0),
            (&[5., 36.], 1),
            (&[5., 33.], 1),
            (&[5., 32.], 1),
            (&[5.], 1),
        ] {
            let current = scene(positions, masked, None, 0);
            let before = gpu.counters();
            let actual = frame(&mut gpu, &current);
            let after = gpu.counters();
            let rendered = after.backdrop_results_rendered - before.backdrop_results_rendered;
            let reused = after.backdrop_results_reused - before.backdrop_results_reused;
            let captures = after.backdrop_capture_texels - before.backdrop_capture_texels;
            let h = after.blur_horizontal_passes - before.blur_horizontal_passes;
            let v = after.blur_vertical_passes - before.blur_vertical_passes;
            assert_eq!(
                (rendered, reused, h, v, captures),
                (misses, 2 - misses, misses, misses, misses * 33 * 36),
                "{positions:?} masked={masked}"
            );
            if masked {
                assert!(after.stencil_mask_draws - before.stencil_mask_draws >= 4);
            } else if positions.len() == 2 {
                assert!(after.path_instances_merged > before.path_instances_merged);
            }
            // Fresh layer IDs force both reference filters to run.
            base += 2;
            let cold = frame(&mut reference, &scene(positions, masked, None, base));
            assert!(actual.rgba8 == cold.rgba8, "{positions:?} masked={masked}");
            if positions == [5., 25.] {
                assert_ne!(pixel(&original, 23, 15), pixel(&actual, 23, 15));
            }
        }
    }
    // The same scissor and soft index need not mean the same curve.
    let shallow = frame(&mut gpu, &scene(&[5.], false, Some(1.), 0));
    let before = gpu.counters();
    let round = frame(&mut gpu, &scene(&[5.], false, Some(6.), 0));
    assert_eq!(
        gpu.counters().backdrop_results_rendered - before.backdrop_results_rendered,
        1
    );
    assert!(shallow.rgba8 != round.rgba8);
    assert!(round.rgba8 == frame(&mut reference, &scene(&[5.], false, Some(6.), base + 2)).rgba8);
}

#[test]
fn backdrop_dependencies_propagate_and_unbounded_meshes_stay_conservative() {
    use incular_rendering::{Brush, FillRule, Path};
    let Some(mut gpu) = renderer(148, 36) else {
        return;
    };
    let mut path = Path::builder();
    path.move_to(Offset::new(0., 0.))
        .line_to(Offset::new(12., 0.))
        .line_to(Offset::new(6., 8.))
        .line_to(Offset::new(12., 20.))
        .line_to(Offset::new(0., 20.))
        .close();
    let path = Arc::new(path.build());
    let scene = |x, skew, base| {
        let mut out = list([
            fill(rect(0., 0., 148., 36.), Color::BLACK),
            PaintCommand::PushTransform {
                transform: Transform::translation(Offset::new(x, 8.))
                    .then(Transform::skew(skew, 0.)),
            },
            PaintCommand::FillPath {
                path: path.clone(),
                brush: Brush::Solid(Color::WHITE),
                fill_rule: FillRule::NonZero,
            },
            PaintCommand::PopTransform,
        ]);
        blur_panels(&mut out, base, 30.);
        out
    };
    // The second input starts at 21. Even with padding the icon at
    // x=5 stops at 20. Only the first output can affect the second.
    for (start, end, skew) in [(0., 5., 0.), (85., 95., 0.2)] {
        frame(&mut gpu, &scene(start, skew, 0));
        let before = gpu.counters();
        let changed = frame(&mut gpu, &scene(end, skew, 0));
        // A skew stretches the mesh AA fringe, so even a distant
        // icon with that transform cannot be rejected by this proof.
        assert_eq!(
            gpu.counters().backdrop_results_rendered - before.backdrop_results_rendered,
            2
        );
        let cold = frame(&mut gpu, &scene(end, skew, 10));
        assert!(changed.rgba8 == cold.rgba8);
    }
}

fn glass(id: u32, key: Option<incular_rendering::BackdropKey>, sigma: f32) -> PaintCommand {
    PaintCommand::PushBackdropFilter {
        layer: LayerId::canvas_group(id),
        effect: Arc::new(GaussianBlur::uniform(sigma).into()),
        blend_mode: BlendMode::SrcOver,
        enabled: true,
        stage: None,
        backdrop_key: key,
        generation: 0,
        bounds: rect(0., 0., 64., 32.),
    }
}

#[test]
fn independent_backdrops_share_scratch_not_results() {
    let Some(mut gpu) = renderer(64, 32) else {
        return;
    };
    let scene = |start| {
        list((start..32).flat_map(|id| {
            [
                fill(rect(0., 0., 64., 32.), Color::BLACK),
                fill(rect(id as f32, 0., 16., 32.), Color::WHITE),
                glass(id, None, 2.),
                PaintCommand::PopEffect,
            ]
        }))
    };
    let before = gpu.counters();
    let result = frame(&mut gpu, &scene(0));
    let after = gpu.counters();
    let created = after.effect_texture_creations - before.effect_texture_creations;
    // 32 retained outputs plus a single capture and a horizontal
    // scratch surface. Holding every capture to frame end required 65.
    assert!(created <= 34, "created {created} effect textures");
    assert_eq!(
        after.backdrop_results_rendered - before.backdrop_results_rendered,
        32
    );
    assert_eq!(
        after.backdrop_capture_texels - before.backdrop_capture_texels,
        32 * 64 * 32
    );
    let replay = frame(&mut gpu, &scene(0));
    assert_eq!(result.rgba8, replay.rgba8);
    assert_eq!(
        gpu.counters().backdrop_capture_texels,
        after.backdrop_capture_texels
    );
    assert_eq!(result.rgba8, frame(&mut gpu, &scene(31)).rgba8);
}

#[test]
fn shared_backdrops_keep_the_original_across_nested_and_cached_readers() {
    use incular_rendering::BackdropKey;
    let Some(mut gpu) = renderer(64, 32) else {
        return;
    };
    let a = BackdropKey::new();
    let b = BackdropKey::new();
    let bounds = rect(0., 0., 64., 32.);
    let scene = |producer, sigma| {
        let mut isolated = glass(2, Some(b), 1.);
        if let PaintCommand::PushBackdropFilter { blend_mode, .. } = &mut isolated {
            *blend_mode = BlendMode::Src;
        }
        list([
            fill(bounds, Color::WHITE),
            glass(1, Some(a), producer),
            PaintCommand::PopEffect,
            fill(bounds, Color::BLACK),
            isolated,
            fill(bounds, Color::rgba(0, 0, 255, 255)),
            glass(3, Some(a), 1.),
            PaintCommand::PopEffect,
            PaintCommand::PopEffect,
            PaintCommand::PushClip {
                rect: rect(16., 0., 16., 32.),
            },
            glass(4, Some(a), sigma),
            PaintCommand::PopEffect,
            PaintCommand::PopClip,
            PaintCommand::PushClip {
                rect: rect(32., 0., 16., 32.),
            },
            glass(5, Some(b), sigma),
            PaintCommand::PopEffect,
            PaintCommand::PopClip,
        ])
    };
    // A and B overlap in lifetime. The nested A must see its blue
    // group, not the outer white capture. Vary which readers are cached.
    for (width, producer, sigma, copies, reused) in [
        (64, 1., 1., 3, 0),
        (64, 1., 2., 2, 3), // cached producers, fresh readers
        (64, 1., 2., 0, 5),
        (64, 2., 2., 3, 1), // cached trailing A, fresh producer
        (56, 1., 3., 3, 0),
    ] {
        if width != 64 {
            gpu.resize(PhysicalSize::new(width, 32));
        }
        let before = gpu.counters();
        let result = frame(&mut gpu, &scene(producer, sigma));
        let after = gpu.counters();
        assert_eq!(
            after.backdrop_capture_texels - before.backdrop_capture_texels,
            copies * u64::from(width) * 32
        );
        assert_eq!(
            after.backdrop_results_reused - before.backdrop_results_reused,
            reused
        );
        assert!(
            !gpu.memory_usage()
                .iter()
                .any(|entry| entry.name == "Backdrop captures")
        );
        assert_eq!(pixel(&result, 8, 16), BLUE);
        assert_eq!(pixel(&result, 24, 16), WHITE);
        assert_eq!(pixel(&result, 40, 16), [0, 0, 0, 255]);
    }
}

#[test]
fn opacity_spans_match_isolation_across_all_source_alphas_and_nested_clips() {
    let Some(mut gpu) = renderer(520, 48) else {
        return;
    };
    let Some(mut baseline) = renderer(520, 48) else {
        return;
    };
    let area = rect(0., 0., 520., 48.);
    for (generation, alpha) in [1., 51., 127., 128., 254., 127.5, 73.75]
        .into_iter()
        .enumerate()
    {
        for half in 0..2 {
            let scene = |force| {
                let mut commands = vec![
                    fill(
                        area,
                        Color::rgba(73, 219, 128, if half == 0 { 118 } else { 255 }),
                    ),
                    PaintCommand::PushOpacity {
                        layer: LayerId::canvas_group(1),
                        bounds: area,
                        generation: (generation * 2 + half) as u64,
                        alpha: alpha / 255.,
                    },
                ];
                let first = fill(
                    rect(1.25, 1.75, 31.25, 8.625),
                    Color::rgba(51, 193, 247, 255),
                );
                // A fully covered duplicate *hard* pixel block forces isolation.
                let marker = fill(rect(500., 1., 1., 1.), Color::WHITE);
                if force {
                    commands.push(marker.clone());
                }
                commands.extend([
                    marker,
                    first,
                    PaintCommand::PushClip {
                        rect: rect(0., 15., 516., 31.),
                    },
                    PaintCommand::PushOpacity {
                        layer: LayerId::canvas_group(2),
                        bounds: area,
                        generation: (generation * 2 + half) as u64,
                        alpha: 173. / 255.,
                    },
                    PaintCommand::PushTransform {
                        transform: Transform::scale(2.),
                    },
                ]);
                if force {
                    // Dst is a no-op, but deliberately outside the proof.
                    // Force the native *inner* texture as well as the outer.
                    commands.push(PaintCommand::CanvasColor {
                        color: Color::TRANSPARENT,
                        blend_mode: BlendMode::Dst,
                    });
                }
                for i in 0..128 {
                    let a = (i + half * 128) as u8;
                    commands.push(PaintCommand::HardEdgeRect {
                        rect: rect(i as f32 * 2., 6., 2., 18.),
                        color: Color::rgba(77, a.wrapping_mul(59), 255 - a, a),
                    });
                }
                commands.extend([
                    PaintCommand::PopTransform,
                    PaintCommand::PopOpacity,
                    PaintCommand::PopClip,
                    PaintCommand::PopOpacity,
                ]);
                list(commands)
            };
            let before = gpu.counters();
            let actual = frame(&mut gpu, &scene(false));
            let after = gpu.counters();
            let old = baseline.counters();
            let expected = frame(&mut baseline, &scene(true));
            let isolated = baseline.counters();
            assert_eq!(isolated.opacity_disjoint_rect_folds, 0);
            assert_eq!(
                after.opacity_disjoint_rect_folds,
                before.opacity_disjoint_rect_folds + 1
            );
            // 0.5 at (2,1) tests a half-byte source conversion boundary.
            assert_eq!(after.offscreen_cached_bytes, 0);
            assert!(isolated.offscreen_cached_bytes >= 520 * 48 * 4);
            let passes = after.offscreen_render_passes - before.offscreen_render_passes;
            let old_passes = isolated.offscreen_render_passes - old.offscreen_render_passes;
            assert!(passes < old_passes);
            if (generation == 0 || alpha == 127.5) && half == 0 {
                eprintln!(
                    "opacity spans {alpha}/255: passes {old_passes} -> {passes}, cached bytes {} -> 0",
                    isolated.offscreen_cached_bytes
                );
            }
            for (i, (a, b)) in actual
                .rgba8
                .as_chunks::<4>()
                .0
                .iter()
                .zip(expected.rgba8.as_chunks::<4>().0)
                .enumerate()
            {
                assert_eq!(
                    a,
                    b,
                    "alpha {alpha}, half {half}, pixel {},{}",
                    i % 520,
                    i / 520
                );
            }
        }
    }
}

#[test]
fn nested_opacity_keeps_native_overlapping_aa_content_and_each_byte_boundary() {
    let Some(mut gpu) = renderer(63, 39) else {
        return;
    };
    let Some(mut baseline) = renderer(63, 39) else {
        return;
    };
    let area = rect(0., 0., 63., 39.);
    for depth in 2..=4 {
        let scene = |force| {
            let mut commands = vec![fill(area, Color::rgba(45, 253, 89, 184))];
            for i in 0..depth {
                commands.push(PaintCommand::PushOpacity {
                    layer: LayerId::canvas_group(depth - i),
                    generation: depth.into(),
                    bounds: area,
                    alpha: [127., 215., 87., 238.][i as usize] / 255.,
                });
                if force {
                    // Identity wrapper blocks the congruent-source proof.
                    commands.push(PaintCommand::PushTransform {
                        transform: Transform::IDENTITY,
                    });
                }
            }
            commands.extend([
                fill(rect(1., 3., 31., 26.), Color::rgba(177, 201, 31, 214)),
                PaintCommand::RRect {
                    rrect: RRect::uniform(rect(11.25, 5.125, 46., 32.), 11.),
                    brush: Color::rgba(11, 93, 253, 161).into(),
                },
            ]);
            for _ in 0..depth {
                if force {
                    commands.push(PaintCommand::PopTransform);
                }
                commands.push(PaintCommand::PopOpacity);
            }
            list(commands)
        };
        let before = gpu.counters();
        let actual = frame(&mut gpu, &scene(false));
        let after = gpu.counters();
        let old = baseline.counters();
        let expected = frame(&mut baseline, &scene(true));
        let isolated = baseline.counters();
        assert_eq!(
            after.opacity_nested_folds - before.opacity_nested_folds,
            u64::from(depth - 1)
        );
        assert_eq!(isolated.opacity_nested_folds, 0);
        assert_eq!(
            after.offscreen_group_rerenders - before.offscreen_group_rerenders,
            1
        );
        assert_eq!(
            isolated.offscreen_group_rerenders - old.offscreen_group_rerenders,
            u64::from(depth)
        );
        eprintln!(
            "depth {depth}: passes {} -> {}, cached bytes {} -> {}",
            isolated.offscreen_render_passes - old.offscreen_render_passes,
            after.offscreen_render_passes - before.offscreen_render_passes,
            isolated.offscreen_cached_bytes,
            after.offscreen_cached_bytes
        );
        for (i, (a, b)) in actual
            .rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .zip(expected.rgba8.as_chunks::<4>().0)
            .enumerate()
        {
            assert_eq!(a, b, "depth {depth}, pixel {},{}", i % 63, i / 63);
        }
    }
}

#[test]
fn opacity_single_source_and_rounded_parent_match_at_fractional_display_scale() {
    let Some(mut gpu) = renderer(80, 40) else {
        return;
    };
    for (i, alpha) in [0.5, 0.25, 0.125, 0.9, 128. / 255.].into_iter().enumerate() {
        let area = rect(4., 4., 48., 24.);
        let scene = |force: bool| {
            let mut commands = vec![
                fill(rect(0., 0., 64., 32.), Color::rgba(71, 3, 123, 210)),
                PaintCommand::PushClipOval {
                    rect: area,
                    coverage: ClipCoverage::AntiAlias,
                    isolation: None,
                    clip_transform: None,
                },
                PaintCommand::PushOpacity {
                    layer: LayerId::canvas_group(4),
                    bounds: area,
                    generation: i as u64,
                    alpha,
                },
            ];
            if force {
                commands.push(PaintCommand::CanvasColor {
                    color: Color::WHITE,
                    blend_mode: BlendMode::Dst,
                });
            }
            commands.extend([
                fill(area, Color::rgba(13, 53, 51, 175)),
                PaintCommand::PopOpacity,
                PaintCommand::PopClip,
            ]);
            list(commands)
        };
        let mut render = |force| {
            gpu.request_capture();
            gpu.render(&scene(force), 1.25).unwrap();
            (gpu.take_capture().unwrap().unwrap(), gpu.counters())
        };
        let (actual, a) = render(false);
        let (expected, b) = render(true);
        assert_eq!(a.opacity_disjoint_rect_folds, i as u64 + 1);
        assert_eq!(b.offscreen_group_rerenders, a.offscreen_group_rerenders + 1);
        for (index, (a, b)) in actual
            .rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .zip(expected.rgba8.as_chunks::<4>().0)
            .enumerate()
        {
            // The layer is rounded once more, when it is stored.
            assert!(
                a.iter().zip(b).all(|(a, &b)| a.abs_diff(b) <= 1),
                "alpha {alpha}, pixel {},{}: {a:?} vs {b:?}",
                index % 80,
                index / 80
            );
        }
    }
}

#[test]
fn nested_opacity_snaps_the_parent_scissor_before_clipping_the_child() {
    let Some(mut gpu) = renderer(12, 12) else {
        return;
    };
    let area = rect(0., 0., 12., 12.);
    let scene = |force| {
        let mut cmds = vec![
            PaintCommand::PushOpacity {
                layer: LayerId::canvas_group(1),
                bounds: area,
                generation: 1,
                alpha: 128. / 255.,
            },
            PaintCommand::PushClip {
                rect: rect(2.1, 1., 0.2, 8.),
            },
            PaintCommand::PushOpacity {
                layer: LayerId::canvas_group(2),
                bounds: area,
                generation: 1,
                alpha: 213. / 255.,
            },
            PaintCommand::PushClip {
                rect: rect(2.7, 1., 0.2, 8.),
            },
        ];
        if force {
            cmds.push(PaintCommand::CanvasColor {
                color: Color::BLACK,
                blend_mode: BlendMode::Dst,
            });
        }
        cmds.extend([
            PaintCommand::CanvasColor {
                color: Color::WHITE,
                blend_mode: BlendMode::SrcOver,
            },
            PaintCommand::PopClip,
            PaintCommand::PopOpacity,
            PaintCommand::PopClip,
            PaintCommand::PopOpacity,
        ]);
        list(cmds)
    };
    let actual = frame(&mut gpu, &scene(false));
    assert_eq!(gpu.counters().offscreen_group_rerenders, 0);
    let expected = frame(&mut gpu, &scene(true));
    assert_eq!(gpu.counters().offscreen_group_rerenders, 2);
    assert_ne!(pixel(&expected, 2, 2)[3], 0);
    assert_eq!(actual.rgba8, expected.rgba8);
}

fn assert_identical(a: CapturedFrame, b: CapturedFrame) {
    assert_eq!((a.width, a.height), (b.width, b.height));
    if let Some(index) = a.rgba8.iter().zip(&b.rgba8).position(|(a, b)| a != b) {
        let x = (index / 4) as u32 % a.width;
        let y = (index / 4) as u32 / a.width;
        panic!(
            "First mismatch at ({x},{y}): {:?} vs {:?}",
            pixel(&a, x, y),
            pixel(&b, x, y)
        );
    }
}

#[test]
fn retained_blur_patches_both_passes_in_device_coordinates() {
    let Some(mut gpu) = renderer(385, 257) else {
        return;
    };
    let mut fresh = renderer(385, 257).unwrap();
    let scene = |id, sigma, marks: &[(f32, f32)]| {
        let mut out = list([fill(rect(0., 0., 385., 257.), Color::BLACK)]);
        for &(x, y) in marks {
            out.push(PaintCommand::PushTransform {
                transform: Transform::translation(Offset::new(x, y)),
            });
            out.push(PaintCommand::PushClip {
                rect: rect(1., 2., 9., 11.),
            });
            out.push(fill(rect(-20., -20., 50., 50.), Color::WHITE));
            out.push(PaintCommand::PopClip);
            out.push(PaintCommand::PopTransform);
        }
        out.push(PaintCommand::PushClip {
            rect: rect(17., 13., 368., 244.),
        });
        out.push(glass(id, None, sigma));
        out.push(PaintCommand::PopEffect);
        out.push(PaintCommand::PopClip);
        out
    };
    let mut id = 4;
    for sigma in [3., 14.] {
        frame(&mut gpu, &scene(1, sigma, &[(45., 38.), (112., 66.)]));
        for marks in [
            &[(37., 19.), (150., 99.)][..],
            &[(37., 19.)],
            &[],
            &[(377., 248.)],
            &[(362., 243.)],
        ] {
            let before = gpu.counters();
            let actual = frame(&mut gpu, &scene(1, sigma, marks));
            let after = gpu.counters();
            id += 1;
            let old = fresh.counters();
            let expected = frame(&mut fresh, &scene(id, sigma, marks));
            let new = fresh.counters();
            assert_identical(actual, expected);
            assert_eq!(
                after.partial_effect_updates - before.partial_effect_updates,
                1,
                "sigma={sigma}, marks={marks:?}"
            );
            let h = after.blur_horizontal_texels - before.blur_horizontal_texels;
            let v = after.blur_vertical_texels - before.blur_vertical_texels;
            let full_h = new.blur_horizontal_texels - old.blur_horizontal_texels;
            let full_v = new.blur_vertical_texels - old.blur_vertical_texels;
            eprintln!("sigma={sigma}, marks={marks:?}: H {h}/{full_h}, V {v}/{full_v}");
            assert!(h > 0 && h < full_h && v > 0 && v < full_v);
            assert!(
                after.blur_output_texels - before.blur_output_texels
                    < new.blur_output_texels - old.blur_output_texels
            );
        }
    }
    // A changed kernel, resized surface and evicted cache each start cold.
    for case in 0..3 {
        if case == 1 {
            gpu.resize(PhysicalSize::new(323, 215));
            fresh.resize(PhysicalSize::new(323, 215));
        }
        if case == 2 {
            let shared = gpu.shared_context();
            assert!(shared.trim_memory_pressure([&mut gpu]));
        }
        let marks = [(50. + case as f32, 40.)];
        let before = gpu.counters();
        id += 1;
        assert_identical(
            frame(&mut gpu, &scene(1, 2., &marks)),
            frame(&mut fresh, &scene(id, 2., &marks)),
        );
        assert_eq!(
            gpu.counters().partial_effect_updates,
            before.partial_effect_updates
        );
    }
}

#[test]
fn foreground_filters_patch_only_compatible_sources() {
    use incular_rendering::{BlurProfile, TileMode};
    let Some(mut gpu) = renderer(256, 160) else {
        return;
    };
    let mut fresh = renderer(256, 160).unwrap();
    let scene = |id, generation, x, mode: Option<TileMode>, tint| {
        let layer = LayerId::canvas_group(id);
        let bounds = rect(12., 14., 222., 130.);
        let effect = if let Some(tile_mode) = mode {
            PaintCommand::PushBlur {
                layer,
                blur: GaussianBlur::new(2., 5.),
                profile: BlurProfile::Gaussian,
                tile_mode,
                sample_bounds: None,
                placement: None,
                generation,
                bounds,
            }
        } else {
            PaintCommand::PushColorFilter {
                layer,
                filter: ColorFilter::mode(tint, BlendMode::SrcIn).unwrap().into(),
                generation,
                bounds,
            }
        };
        list([
            effect,
            fill(rect(36., 42., 10., 18.), Color::WHITE),
            fill(rect(x, 68., 17., 8.), Color::rgba(255, 0, 0, 212)),
            PaintCommand::PopEffect,
        ])
    };
    for (i, (mode, tint, partial)) in [
        (Some(TileMode::Decal), Color::BLACK, false),
        (Some(TileMode::Decal), Color::BLACK, true),
        (Some(TileMode::Repeated), Color::BLACK, false),
        (Some(TileMode::Repeated), Color::BLACK, false),
        (None, Color::WHITE, false),
        (None, Color::WHITE, true),
        (None, Color::BLACK, false),
    ]
    .into_iter()
    .enumerate()
    {
        let generation = i as u64 + 1;
        let x = 70. + i as f32 * 8.;
        let before = gpu.counters();
        assert_identical(
            frame(&mut gpu, &scene(1, generation, x, mode, tint)),
            frame(&mut fresh, &scene(i as u32 + 10, generation, x, mode, tint)),
        );
        let after = gpu.counters();
        assert_eq!(
            after.partial_effect_updates - before.partial_effect_updates,
            u64::from(partial),
            "case {i}"
        );
        if partial && mode.is_none() {
            let cost = after.color_filter_texels - before.color_filter_texels;
            assert!(cost > 0 && cost < 222 * 130);
        }
    }
}

#[test]
fn partial_shared_reader_uses_producer_pixels_and_rejects_reordering() {
    use incular_rendering::BackdropKey;
    let Some(mut gpu) = renderer(240, 128) else {
        return;
    };
    let mut fresh = renderer(240, 128).unwrap();
    let key = BackdropKey::new();
    let scene = |id, x, reversed| {
        let a = fill(rect(x, 50., 30., 24.), Color::rgba(250, 30, 70, 255));
        let b = fill(rect(140., 57., 26., 21.), Color::rgba(20, 90, 250, 255));
        let (a, b) = if reversed { (b, a) } else { (a, b) };
        list([
            fill(rect(0., 0., 240., 128.), Color::BLACK),
            a,
            b,
            PaintCommand::PushClip {
                rect: rect(0., 0., 55., 128.),
            },
            glass(id, Some(key), 2.),
            PaintCommand::PopEffect,
            PaintCommand::PopClip,
            // An intervening paint must never leak into the shared capture.
            fill(rect(70., 0., 170., 128.), Color::rgba(20, 220, 20, 255)),
            PaintCommand::PushClip {
                rect: rect(80., 0., 160., 128.),
            },
            glass(id + 1, Some(key), 2.),
            PaintCommand::PopEffect,
            PaintCommand::PopClip,
        ])
    };
    frame(&mut gpu, &scene(1, 122., false));
    for (id, x, reverse, updates) in [
        (11, 130., false, 1),
        (21, 130., true, 0),
        (31, 137., true, 1),
    ] {
        let before = gpu.counters();
        let actual = frame(&mut gpu, &scene(1, x, reverse));
        let after = gpu.counters();
        assert_identical(actual, frame(&mut fresh, &scene(id, x, reverse)));
        assert_eq!(
            after.backdrop_results_reused - before.backdrop_results_reused,
            1
        );
        assert_eq!(
            after.partial_effect_updates - before.partial_effect_updates,
            updates
        );
    }
}

#[test]
fn filter_damage_tracks_image_identity_and_local_raster_origin() {
    use incular_image::ImageHandle;
    use incular_rendering::{BlurProfile, ImageSampling, TileMode};
    let Some(mut gpu) = renderer(322, 196) else {
        return;
    };
    let mut fresh = renderer(322, 196).unwrap();
    let scene = |id, generation, left, channel| {
        let image = ImageHandle::from_rgba8(8, 8, [channel, 130, 10, 255].repeat(64)).unwrap();
        list([
            PaintCommand::PushBlur {
                layer: LayerId::canvas_group(id),
                blur: GaussianBlur::new(12., 1.),
                profile: BlurProfile::Gaussian,
                tile_mode: TileMode::Decal,
                sample_bounds: None,
                placement: None,
                generation,
                bounds: rect(left, 10., 257., 151.),
            },
            fill(rect(50., 30., 35., 90.), Color::WHITE),
            PaintCommand::Image {
                image,
                source: rect(0., 0., 8., 8.),
                destination: rect(116., 67., 40., 30.),
                sampling: ImageSampling::LinearMipmap,
                is_anti_alias: false,
                opacity: 1.,
            },
            PaintCommand::PopEffect,
        ])
    };
    let a = frame(&mut gpu, &scene(1, 1, 12., 5));
    let before = gpu.counters();
    let b = frame(&mut gpu, &scene(1, 2, 12., 221));
    assert_ne!(pixel(&a, 136, 80), pixel(&b, 136, 80));
    assert_identical(b, frame(&mut fresh, &scene(10, 2, 12., 221)));
    assert_eq!(
        gpu.counters().partial_effect_updates - before.partial_effect_updates,
        1
    );
    // Equal texture size and logical generation but different raster origin.
    let before = gpu.counters();
    assert_identical(
        frame(&mut gpu, &scene(1, 2, 21., 52)),
        frame(&mut fresh, &scene(11, 2, 21., 52)),
    );
    assert_eq!(
        gpu.counters().partial_effect_updates,
        before.partial_effect_updates
    );
    // A replacement device owns no texture or history from the old renderer.
    drop(gpu);
    let mut replacement = renderer(322, 196).unwrap();
    assert_identical(
        frame(&mut replacement, &scene(1, 3, 21., 122)),
        frame(&mut fresh, &scene(12, 3, 21., 122)),
    );
    assert_eq!(replacement.counters().partial_effect_updates, 0);
}

#[test]
fn nested_blurs_destination_reads_and_surface_capture_share_the_frame() {
    let Some(mut gpu) = renderer(192, 128) else {
        return;
    };
    let area = rect(0., 0., 192., 128.);
    let mut commands = vec![fill(area, Color::rgba(70, 100, 170, 255))];
    for i in 0..6 {
        let id = 10 * i;
        let tile = rect(i as f32 * 26. + 6., 14., 40., 86.);
        commands.extend([
            PaintCommand::PushBlend {
                layer: LayerId::canvas_group(id),
                mode: BlendMode::Multiply,
                generation: 0,
                bounds: area,
            },
            PaintCommand::PushBlur {
                layer: LayerId::canvas_group(id + 1),
                blur: GaussianBlur::uniform(12.),
                profile: incular_rendering::BlurProfile::Gaussian,
                tile_mode: incular_rendering::TileMode::Decal,
                sample_bounds: None,
                placement: None,
                generation: 0,
                bounds: area,
            },
            fill(tile, Color::rgba(235, 10 + i as u8 * 20, 178, 255)),
            fill(rect(tile.origin.x, 40., 34., 45.), Color::BLACK),
            glass(id + 2, None, 2.),
            PaintCommand::PopEffect,
            PaintCommand::PopEffect,
            PaintCommand::PopEffect,
        ]);
    }
    let scene = list(commands);
    let before = gpu.counters();
    let result = frame(&mut gpu, &scene);
    let after = gpu.counters();
    eprintln!(
        "mixed: queue={} effects={} passes={} downs={} offscreen={} captures={}",
        after.queue_submissions - before.queue_submissions,
        after.effect_texture_creations - before.effect_texture_creations,
        after.offscreen_render_passes - before.offscreen_render_passes,
        after.blur_downsample_passes - before.blur_downsample_passes,
        after.offscreen_color_texture_creations - before.offscreen_color_texture_creations,
        after.backdrop_capture_texels - before.backdrop_capture_texels
    );
    // A rendering pass per blend, not an empty load after each one.
    // The scheduler may cut independent work early on a slow machine.
    assert!(after.queue_submissions - before.queue_submissions <= 10);
    assert!(after.offscreen_render_passes - before.offscreen_render_passes <= 67);
    assert_eq!(
        after.blur_downsample_passes - before.blur_downsample_passes,
        6
    );
    assert_eq!(
        after.backdrop_capture_texels - before.backdrop_capture_texels,
        6 * 192 * 128
    );
    assert!(
        after.offscreen_color_texture_creations - before.offscreen_color_texture_creations <= 28
    );
    assert_ne!(pixel(&result, 0, 0), pixel(&result, 24, 60));
    assert_eq!(result.rgba8, frame(&mut gpu, &scene).rgba8);
    let shared = gpu.shared_context();
    assert!(shared.trim_memory_pressure([&mut gpu]));
    assert_eq!(result.rgba8, frame(&mut gpu, &scene).rgba8);
}

#[test]
fn an_empty_first_segment_clears_but_a_final_destination_read_needs_no_reload() {
    let Some(mut gpu) = renderer(37, 23) else {
        return;
    };
    let area = rect(0., 0., 37., 23.);
    let blend = |generation| PaintCommand::PushBlend {
        layer: LayerId::canvas_group(14),
        mode: BlendMode::Multiply,
        generation,
        bounds: area,
    };
    let tile = fill(rect(5., 3., 8., 7.), Color::rgba(170, 40, 123, 255));
    let bare = list([blend(0), tile.clone(), PaintCommand::PopEffect]);
    let first = frame(&mut gpu, &bare);
    // Repaint both physical targets. The next frame must not load these
    // red pixels before the first destination sample.
    let painted = list([
        fill(area, Color::rgba(255, 0, 0, 255)),
        blend(1),
        tile,
        PaintCommand::PopEffect,
    ]);
    assert_ne!(
        pixel(&first, 32, 14),
        pixel(&frame(&mut gpu, &painted), 32, 14)
    );
    let before = gpu.counters();
    assert_eq!(first.rgba8, frame(&mut gpu, &bare).rgba8);
    let after = gpu.counters();
    assert_eq!(after.queue_submissions - before.queue_submissions, 1);
}
