#![cfg(target_os = "linux")]

use std::time::{Duration, Instant};

use incular_config::{Clip, Constraints, TargetPlatform};
use incular_core::{Color, Offset, PointerPhase, Size};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Center, RepaintBoundary, ScrollBehavior, ScrollConfiguration, SizedBox,
    TwoDimensionalChildDelegate, TwoDimensionalScrollView, Widget,
    internal::{ElementId, PointerEvent, WidgetTree},
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};

fn capture(renderer: &mut WgpuRenderer, tree: &mut WidgetTree, frame: ElementId) -> Vec<u8> {
    tree.try_paint().unwrap();
    let record = tree.record_repaint_boundary_for_image(frame, 1.).unwrap();
    let image = renderer.capture_layer_image(&record).unwrap();
    assert_eq!((image.width, image.height), (800, 600));
    image.rgba8
}

#[test]
fn each_glow_changes_only_pixels_along_its_own_grid_edge() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for grid edge glow: {error}");
            return;
        }
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };

    for clip in [Clip::HardEdge, Clip::None] {
        for (horizontal, delta) in [(true, Offset::new(40., 0.)), (false, Offset::new(0., 40.))] {
            let tile = Color::rgba(18, 40, 80, 255);
            let mut grid = TwoDimensionalScrollView::new(
                TwoDimensionalChildDelegate::new(8, 8, move |_| {
                    Some(Widget::box_(Size::new(100., 100.), tile))
                }),
                100.,
                100.,
            );
            grid.viewport_mut().set_clip_behavior(clip);
            let body = Center::new(SizedBox::new().width(320.).height(260.).child(grid));
            let scene = ScrollConfiguration::new(body)
                .behavior(ScrollBehavior::new().platform(TargetPlatform::Android));
            let mut tree = WidgetTree::new();
            let frame = tree.mount(RepaintBoundary::new(scene).into()).unwrap();
            let start = Instant::now();
            tree.layout(Constraints::tight(VIEW)).unwrap();
            let baseline = capture(&mut renderer, &mut tree, frame);
            assert_eq!(&baseline[(300 * 800 + 400) * 4..][..4], &[18, 40, 80, 255]);

            let advance = |tree: &mut WidgetTree, ms| {
                tree.update_compositor(start + Duration::from_millis(ms))
                    .unwrap();
                tree.layout(Constraints::tight(VIEW)).unwrap();
            };
            let origin = Offset::new(400., 300.);
            for (phase, position, ms) in [
                (PointerPhase::Down, origin, 0),
                (PointerPhase::Move, origin + delta, 0),
                (PointerPhase::Move, origin + delta + delta, 20),
            ] {
                tree.dispatch_gesture(PointerEvent {
                    pointer: 1,
                    position,
                    phase,
                    time: start + Duration::from_millis(ms),
                });
                advance(&mut tree, ms + 20);
            }
            advance(&mut tree, 90);
            let lit = capture(&mut renderer, &mut tree, frame);
            let mut changed = 0;
            for (index, (before, after)) in baseline
                .as_chunks::<4>()
                .0
                .iter()
                .zip(lit.as_chunks::<4>().0.iter())
                .enumerate()
            {
                if before == after {
                    continue;
                }
                let (x, y) = (index % 800, index / 800);
                let expected = if horizontal {
                    (240..310).contains(&x) && (170..430).contains(&y)
                } else {
                    (240..560).contains(&x) && (170..240).contains(&y)
                };
                assert!(
                    expected,
                    "wrong grid edge pixel ({x}, {y}) with clip {clip:?}"
                );
                assert!(after[0] >= before[0] && after[1] >= before[1] && after[2] >= before[2]);
                changed += 1;
            }
            assert!(
                changed > 50,
                "no visible glow for horizontal={horizontal}, {clip:?}"
            );

            tree.dispatch_gesture(PointerEvent {
                pointer: 1,
                position: origin + delta + delta,
                phase: PointerPhase::Up,
                time: start + Duration::from_millis(90),
            });
            for ms in (100..=1100).step_by(100) {
                advance(&mut tree, ms);
            }
            assert!(
                capture(&mut renderer, &mut tree, frame) == baseline,
                "released glow left stale pixels"
            );
            tree.verify_invariants().unwrap();
        }
    }
}

#[test]
fn automatic_grid_shader_stretch_matches_explicit_wgpu_pixels_and_clears_after_release() {
    compare_automatic_and_explicit_wgpu_stretch(true, false);
}

#[test]
fn automatic_grid_matrix_stretch_matches_explicit_wgpu_pixels_and_clears_after_release() {
    compare_automatic_and_explicit_wgpu_stretch(false, false);
}

#[test]
fn mixed_glow_and_stretch_match_explicit_wgpu_raster_order() {
    compare_automatic_and_explicit_wgpu_stretch(true, true);
}

fn compare_automatic_and_explicit_wgpu_stretch(shader: bool, mixed: bool) {
    use incular_config::{Axis, AxisDirection, RuntimeEnvironment};
    use incular_widgets::{
        AndroidOverscrollIndicator::{Glow, Stretch},
        DiagonalDragBehavior, GlowingOverscrollIndicator, MediaQuery, ScrollController, Scrollable,
        StretchingOverscrollIndicator,
    };

    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for grid edge stretch: {error}");
            return;
        }
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    for axis in [Axis::Horizontal, Axis::Vertical] {
        let mut frames = Vec::new();
        for automatic in [false, true] {
            let h = ScrollController::new();
            let v = ScrollController::new();
            let make_grid = {
                let vertical = v.clone();
                move |horizontal: &ScrollController| {
                    let mut grid = TwoDimensionalScrollView::with_controllers(
                        TwoDimensionalChildDelegate::new(8, 8, |cell| {
                            let color = match (cell.x_index % 2, cell.y_index % 2) {
                                (0, 0) => Color::rgba(230, 30, 80, 255),
                                (0, _) => Color::rgba(20, 200, 100, 255),
                                (_, 0) => Color::rgba(30, 70, 220, 255),
                                (_, _) => Color::rgba(200, 180, 90, 255),
                            };
                            Some(Widget::box_(Size::new(100., 100.), color))
                        }),
                        horizontal.clone(),
                        vertical.clone(),
                        100.,
                        100.,
                    )
                    .decoration_clip_behavior(Axis::Horizontal, Clip::AntiAlias)
                    .decoration_clip_behavior(Axis::Vertical, Clip::AntiAliasWithSaveLayer);
                    grid.viewport_mut().set_clip_behavior(Clip::None);
                    if mixed {
                        grid.scrollable_mut()
                            .set_diagonal_drag_behavior(DiagonalDragBehavior::Free);
                    }
                    grid
                }
            };
            let horizontal_glows = mixed && axis == Axis::Vertical;
            let vertical_glows = mixed && axis == Axis::Horizontal;
            let mut behavior = ScrollBehavior::new().platform(TargetPlatform::Android);
            let grid: Widget = if automatic {
                behavior = behavior
                    .overscroll_indicator_style(if vertical_glows { Glow } else { Stretch })
                    .stretch_shader_filter(shader);
                if mixed {
                    Scrollable::new(make_grid)
                        .controller(h.clone())
                        .scroll_behavior(
                            ScrollBehavior::new()
                                .platform(TargetPlatform::Android)
                                .overscroll_indicator_style(if horizontal_glows {
                                    Glow
                                } else {
                                    Stretch
                                })
                                .stretch_shader_filter(shader),
                        )
                        .into()
                } else {
                    make_grid(&h).into()
                }
            } else {
                behavior = behavior.overscroll(false);
                let grid = make_grid(&h);
                let horizontal: Widget = if horizontal_glows {
                    GlowingOverscrollIndicator::new(AxisDirection::Right, Color::WHITE, grid).into()
                } else {
                    StretchingOverscrollIndicator::new(AxisDirection::Right, grid)
                        .clip_behavior(Clip::AntiAlias)
                        .shader_filter(shader)
                        .into()
                };
                if vertical_glows {
                    GlowingOverscrollIndicator::new(AxisDirection::Down, Color::WHITE, horizontal)
                        .into()
                } else {
                    StretchingOverscrollIndicator::new(AxisDirection::Down, horizontal)
                        .clip_behavior(Clip::AntiAliasWithSaveLayer)
                        .shader_filter(shader)
                        .into()
                }
            };
            let frame = MediaQuery::new(
                RuntimeEnvironment {
                    viewport: VIEW,
                    ..Default::default()
                },
                ScrollConfiguration::new(Center::new(
                    SizedBox::new().width(320.).height(260.).child(grid),
                ))
                .behavior(behavior),
            );
            let mut tree = WidgetTree::new();
            let frame = tree.mount(RepaintBoundary::new(frame).into()).unwrap();
            let now = Instant::now();
            let advance = |tree: &mut WidgetTree, ms| {
                let time = now + Duration::from_millis(ms);
                tree.pump_scroll_flings(time, false);
                tree.update_compositor(time).unwrap();
                tree.layout(Constraints::tight(VIEW)).unwrap();
            };
            advance(&mut tree, 0);
            let baseline = capture(&mut renderer, &mut tree, frame);
            let origin = Offset::new(400., 300.);
            let delta = match (mixed, axis) {
                (true, _) => Offset::new(40., 40.),
                (false, Axis::Horizontal) => Offset::new(40., 0.),
                (false, Axis::Vertical) => Offset::new(0., 40.),
            };
            let send = |tree: &mut WidgetTree, phase, position, ms| {
                tree.dispatch_gesture(PointerEvent {
                    pointer: 1,
                    position,
                    phase,
                    time: now + Duration::from_millis(ms),
                });
            };
            send(&mut tree, PointerPhase::Down, origin, 1);
            send(&mut tree, PointerPhase::Move, origin + delta, 2);
            advance(&mut tree, 20);
            send(&mut tree, PointerPhase::Move, origin + delta + delta, 21);
            advance(&mut tree, 40);
            if mixed {
                advance(&mut tree, 90);
            }
            let pulled = capture(&mut renderer, &mut tree, frame);
            assert!(
                pulled != baseline,
                "no visible stretch for {axis:?}, automatic={automatic}"
            );
            // A held contact has no release velocity. This measures the stretch
            // settling without moving the underlying scroll positions.
            advance(&mut tree, 340);
            send(&mut tree, PointerPhase::Move, origin + delta + delta, 341);
            send(&mut tree, PointerPhase::Up, origin + delta + delta, 401);
            for ms in (500..=2500).step_by(100) {
                advance(&mut tree, ms);
            }
            assert_eq!(
                (h.offset(), v.offset()),
                (0., 0.),
                "{axis:?}, automatic={automatic}"
            );
            let released = capture(&mut renderer, &mut tree, frame);
            if released != baseline {
                let difference = baseline
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(released.as_chunks::<4>().0.iter())
                    .enumerate()
                    .filter(|(_, (a, b))| a != b)
                    .collect::<Vec<_>>();
                let display = tree.paint();
                let lingering: Vec<_> = display
                    .commands()
                    .iter()
                    .filter(|command| {
                        matches!(
                            command,
                            incular_rendering::PaintCommand::PushViewportStretch { .. }
                                | incular_rendering::PaintCommand::PushClip { .. }
                                | incular_rendering::PaintCommand::PushClipRRect { .. }
                        )
                    })
                    .collect();
                panic!(
                    "released {axis:?}, automatic={automatic}: {} changed pixels; first {:?}; lingering {lingering:?}",
                    difference.len(),
                    difference.first()
                );
            }
            tree.verify_invariants().unwrap();
            frames.push(pulled);
        }
        let differences = frames[0]
            .as_chunks::<4>()
            .0
            .iter()
            .zip(frames[1].as_chunks::<4>().0.iter())
            .filter(|(explicit, automatic)| explicit != automatic)
            .count();
        assert_eq!(differences, 0, "automatic clip/stretch pixels on {axis:?}");
    }
}
