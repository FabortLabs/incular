#![cfg(target_os = "linux")]

use std::{
    path::Path,
    time::{Duration, Instant},
};

use incular_config::{Axis, AxisDirection, Constraints, TextDirection};
use incular_core::{Color, Offset, PointerPhase, Size};
use incular_image::{ImageProvider, MemoryImage};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    CustomScrollView, Directionality, RepaintBoundary, ScrollBehavior, ScrollConfiguration,
    ScrollController, Sliver, SliverToBoxAdapter, StretchingOverscrollIndicator, Widget,
    internal::WidgetTree,
};

const WINDOW: Size = Size {
    width: 800.,
    height: 600.,
};
const COLORS: [Color; 3] = [
    Color::rgba(255, 0, 0, 208),
    Color::rgba(255, 255, 0, 255),
    Color::rgba(98, 0, 234, 255),
];

#[test]
fn overscroll_stretch_paints_the_pinned_flutter_bands_in_all_physical_directions() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No wgpu renderer for stretch raster: {error}");
            return;
        }
        Err(error) => panic!("required wgpu renderer unavailable: {error}"),
    };
    let standard = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../incular-desktop")).join(
        "../../audits/flutter-3.50.0-parity/reference-probes/fixtures/overscroll_stretch_raster",
    );
    let fixture =
        std::env::var_os("INCULAR_STRETCH_GOLDEN_DIR").map_or(standard, std::path::PathBuf::from);
    let mut differences = Vec::new();

    for (name, horizontal, reverse, rtl) in [
        ("v", false, false, false),
        ("vr", false, true, false),
        ("h", true, false, false),
        ("hr", true, true, false),
        ("hrrtl", true, true, true),
        ("hrtl", true, false, true),
    ] {
        let axis = if horizontal {
            Axis::Horizontal
        } else {
            Axis::Vertical
        };
        let far_start = reverse ^ (horizontal && rtl);
        let direction = match (horizontal, far_start) {
            (false, false) => AxisDirection::Down,
            (false, true) => AxisDirection::Up,
            (true, false) => AxisDirection::Right,
            (true, true) => AxisDirection::Left,
        };
        let controller = ScrollController::new();
        let slivers = COLORS.map(|color| {
            let size = if horizontal {
                Size::new(300., 600.)
            } else {
                Size::new(800., 250.)
            };
            Box::new(SliverToBoxAdapter::new(Widget::box_(size, color))) as Box<dyn Sliver>
        });
        let viewport = CustomScrollView::new(slivers)
            .scroll_direction(axis)
            .reverse(reverse)
            .controller(controller.clone());
        let child =
            ScrollConfiguration::new(StretchingOverscrollIndicator::new(direction, viewport))
                .behavior(ScrollBehavior::new().overscroll(false));
        let mut tree = WidgetTree::new();
        let boundary = tree
            .mount(
                RepaintBoundary::new(Directionality::new(
                    if rtl {
                        TextDirection::Rtl
                    } else {
                        TextDirection::Ltr
                    },
                    child,
                ))
                .into(),
            )
            .unwrap();
        let limits = Constraints::tight(WINDOW);
        tree.layout(limits).unwrap();
        let mut instant = Instant::now();

        let mut capture = |tree: &mut WidgetTree, phase: &str| {
            // The pinned RTL captures are byte-identical to their matching
            // physical LTR direction. Reuse those frames without duplicating PNGs.
            let baseline = match name {
                "hrrtl" => "h",
                "hrtl" => "hr",
                _ => name,
            };
            let path = fixture.join(format!("{baseline}_{phase}.png"));
            let far_edge = far_start ^ phase.starts_with("end");
            let edge = if !far_edge {
                0
            } else if horizontal {
                799
            } else {
                599
            };
            let expected = MemoryImage::new(
                std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())),
            )
            .load()
            .unwrap();
            let _ = tree.paint();
            let record = tree
                .record_repaint_boundary_for_image(boundary, 1.)
                .unwrap();
            let pixels = renderer.capture_layer_image(&record).unwrap();
            assert_eq!((pixels.width, pixels.height), (800, 600));
            let expected = expected.decoded();
            assert_eq!((expected.width(), expected.height()), (800, 600));

            let mut max_delta = 0;
            let mut nonmatching = 0;
            let mut lines = std::collections::BTreeSet::new();
            for (i, (a, e)) in pixels
                .rgba8
                .as_chunks::<4>()
                .0
                .iter()
                .zip(expected.pixels().as_chunks::<4>().0.iter())
                .enumerate()
            {
                if a[3] == 0 && e[3] == 0 {
                    continue;
                }
                let delta = a.iter().zip(e).map(|(&a, &e)| a.abs_diff(e)).max().unwrap();
                max_delta = max_delta.max(delta);
                let axis_index = if horizontal { i % 800 } else { i / 800 };
                // Skia and wgpu can round the sampling of the outermost
                // filtered pixel differently. Do not widen interior/edge-location tolerance.
                let limit = if phase.ends_with("_pull") && axis_index == edge {
                    3
                } else {
                    1
                };
                if delta > limit {
                    nonmatching += 1;
                    lines.insert(axis_index);
                }
            }
            if nonmatching > 0 {
                differences.push(format!("{name}_{phase}: {nonmatching} pixels, max {max_delta}, {} main-axis lines, first {:?}", lines.len(), lines.iter().take(12).collect::<Vec<_>>()));
            }
        };

        for end in [false, true] {
            let phase = if end { "end" } else { "start" };
            if end {
                assert!(controller.jump_to(if horizontal { 100. } else { 150. }));
                tree.update_compositor(instant).unwrap();
                tree.layout(limits).unwrap();
            }
            capture(&mut tree, &format!("{phase}_rest"));
            let amount = if far_start ^ end { -200. } else { 200. };
            let center = Offset::new(400., 300.);
            let pulled = center
                + if horizontal {
                    Offset::new(amount, 0.)
                } else {
                    Offset::new(0., amount)
                };
            let send = |tree: &mut WidgetTree, position, phase, instant| {
                tree.dispatch_gesture(incular_widgets::internal::PointerEvent {
                    pointer: if end { 2 } else { 1 },
                    position,
                    phase,
                    time: instant,
                });
            };
            send(&mut tree, center, PointerPhase::Down, instant);
            send(&mut tree, pulled, PointerPhase::Move, instant);
            instant += Duration::from_millis(16);
            tree.update_compositor(instant).unwrap();
            tree.layout(limits).unwrap();
            capture(&mut tree, &format!("{phase}_pull"));
            send(&mut tree, pulled, PointerPhase::Up, instant);
            for delta in [16, 1000, 1000] {
                instant += Duration::from_millis(delta);
                tree.update_compositor(instant).unwrap();
                tree.layout(limits).unwrap();
            }
        }
    }
    assert!(
        differences.is_empty(),
        "pixel differences from pinned Flutter:\n{}",
        differences.join("\n")
    );
}

#[test]
fn stretching_partial_viewport_with_a_sibling_clips_only_when_requested() {
    use incular_config::{Clip, RuntimeEnvironment};
    use incular_widgets::{Column, ListView, MediaQuery, Opacity, SizedBox};
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No wgpu renderer for stretch clip: {error}");
            return;
        }
        Err(error) => panic!("required wgpu renderer unavailable: {error}"),
    };
    for clip in [Clip::HardEdge, Clip::None] {
        let green = Color::rgba(0, 255, 0, 255);
        let rows = (0..20).map(|_| Widget::box_(Size::new(800., 34.), green));
        let list = SizedBox::new()
            .height(300.)
            .child(ListView::new(rows.collect::<Vec<_>>()));
        let stretch =
            StretchingOverscrollIndicator::new(AxisDirection::Down, list).clip_behavior(clip);
        let marker = Opacity::new(
            0.5,
            Widget::box_(Size::new(800., 100.), Color::rgba(255, 0, 0, 208)),
        );
        let columns = Column::new([Widget::from(stretch), Widget::from(marker)]);
        let media = MediaQuery::new(
            RuntimeEnvironment {
                viewport: WINDOW,
                ..Default::default()
            },
            columns,
        );
        let scene =
            ScrollConfiguration::new(media).behavior(ScrollBehavior::new().overscroll(false));
        let mut tree = WidgetTree::new();
        let boundary = tree
            .mount(RepaintBoundary::new(Directionality::new(TextDirection::Ltr, scene)).into())
            .unwrap();
        let limits = Constraints::tight(WINDOW);
        tree.layout(limits).unwrap();
        let time = Instant::now();
        for (phase, y) in [(PointerPhase::Down, 51.), (PointerPhase::Move, 251.)] {
            tree.dispatch_gesture(incular_widgets::internal::PointerEvent {
                pointer: 1,
                position: Offset::new(400., y),
                phase,
                time,
            });
        }
        tree.update_compositor(time + Duration::from_millis(16))
            .unwrap();
        tree.layout(limits).unwrap();
        assert!(
            tree.paint()
                .commands()
                .iter()
                .any(|op| matches!(op, incular_rendering::PaintCommand::PushMatrixFilter { .. }))
        );
        let record = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let image = renderer.capture_layer_image(&record).unwrap();
        let pixel = |x: usize, y: usize| &image.rgba8[4 * (800 * y + x)..4 * (800 * y + x) + 4];
        assert_eq!(pixel(400, 280), [0, 255, 0, 255]);
        if clip == Clip::HardEdge {
            for y in 302..398 {
                assert_eq!(pixel(400, y), [255, 0, 0, 104], "y={y}");
            }
        } else {
            assert!(
                pixel(400, 302)[1] > 0,
                "the intentional no-clip variant overlaps the marker"
            );
        }
        assert_eq!(pixel(400, 410), [0, 0, 0, 0]);
    }
}

#[test]
fn standalone_stretch_rasterizes_the_original_short_strip_full_viewport_scene() {
    use incular_config::Alignment;
    use incular_widgets::{SizedBox, Stack, StretchEffect};

    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No wgpu renderer for standalone stretch raster: {error}");
            return;
        }
        Err(error) => panic!("required wgpu renderer unavailable: {error}"),
    };
    let scene = |strength, shader| {
        let stack = Stack::new([
            Widget::from(SizedBox::new().height(100.)),
            Widget::box_(Size::new(800., 50.), Color::rgba(255, 0, 0, 255)),
        ])
        .alignment(Alignment::TOP_CENTER);
        RepaintBoundary::new(Directionality::new(
            TextDirection::Ltr,
            StretchEffect::new(strength, Axis::Vertical, stack).shader_filter(shader),
        ))
        .into()
    };
    let mut tree = WidgetTree::new();
    let boundary = tree.mount(scene(0., false)).unwrap();
    for (strength, last_red, first_clear) in [(0., 49, 50), (1., 98, 100)] {
        tree.update(boundary, scene(strength, false)).unwrap();
        tree.layout(Constraints::tight(WINDOW)).unwrap();
        let _ = tree.paint();
        let image = renderer
            .capture_layer_image(
                &tree
                    .record_repaint_boundary_for_image(boundary, 1.)
                    .unwrap(),
            )
            .unwrap();
        assert_eq!((image.width, image.height), (800, 600));
        let pixel = |x: usize, y: usize| &image.rgba8[(y * 800 + x) * 4..(y * 800 + x + 1) * 4];
        assert_eq!(
            pixel(400, 0),
            &[255, 0, 0, if strength == 0. { 255 } else { 191 }]
        );
        assert_eq!(pixel(400, 1), &[255, 0, 0, 255]);
        assert_eq!(pixel(400, last_red), &[255, 0, 0, 255]);
        assert_eq!(pixel(400, first_clear), &[0, 0, 0, 0]);
        assert_eq!(pixel(400, 600 - 1), &[0, 0, 0, 0]);
        if strength != 0. {
            assert_eq!(pixel(400, 99), &[255, 0, 0, 191]);
        }
    }

    // The unchanged original first pumps strength 1 with no warm-up.
    // Flutter initially captures 50 rows while its shader loads. Wgpu
    // builds the stage on demand and paints the warm reference on frame one.
    let mut cold = WidgetTree::new();
    let boundary = cold.mount(scene(1., true)).unwrap();
    cold.layout(Constraints::tight(WINDOW)).unwrap();
    let _ = cold.paint();
    let first = renderer
        .capture_layer_image(
            &cold
                .record_repaint_boundary_for_image(boundary, 1.)
                .unwrap(),
        )
        .unwrap();
    assert_eq!((first.width, first.height), (800, 600));
    for (index, pixel) in first.rgba8.as_chunks::<4>().0.iter().enumerate() {
        let expected = if index / 800 < 141 {
            [255, 0, 0, 255]
        } else {
            [0; 4]
        };
        assert_eq!(pixel, &expected, "cold capture at index {index}");
    }

    // The filter domain follows layout even when the effect is retained.
    cold.layout(Constraints::tight(Size::new(800., 320.)))
        .unwrap();
    let _ = cold.paint();
    let resized = renderer
        .capture_layer_image(
            &cold
                .record_repaint_boundary_for_image(boundary, 1.)
                .unwrap(),
        )
        .unwrap();
    assert_eq!((resized.width, resized.height), (800, 320));
    for (index, pixel) in resized.rgba8.as_chunks::<4>().0.iter().enumerate() {
        let expected = if index / 800 < 132 {
            [255, 0, 0, 255]
        } else {
            [0; 4]
        };
        assert_eq!(pixel, &expected, "resized capture at index {index}");
    }
}

#[test]
fn mounted_stretch_shader_matches_pinned_pixels_without_moving_the_hit_target() {
    use std::{cell::Cell, rc::Rc};

    use incular_config::Alignment;
    use incular_widgets::internal::PointerEvent;
    use incular_widgets::{Align, GestureDetector, GlobalKey, HitTestBehavior, StretchEffect};

    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No wgpu renderer for mounted nonlinear stretch: {error}");
            return;
        }
        Err(error) => panic!("required wgpu renderer unavailable: {error}"),
    };
    for (axis, end, expected_lengths) in [
        (Axis::Vertical, false, [71, 94, 141]),
        (Axis::Vertical, true, [71, 94, 141]),
        (Axis::Horizontal, false, [72, 95, 144]),
        (Axis::Horizontal, true, [72, 95, 144]),
    ] {
        let vertical = axis == Axis::Vertical;
        let alignment = match (axis, end) {
            (Axis::Vertical, false) => Alignment::TOP_CENTER,
            (Axis::Vertical, true) => Alignment::BOTTOM_CENTER,
            (Axis::Horizontal, false) => Alignment::CENTER_LEFT,
            (Axis::Horizontal, true) => Alignment::CENTER_RIGHT,
        };
        let red = Color::rgba(255, 0, 0, 255);
        let band_size = if vertical {
            Size::new(800., 50.)
        } else {
            Size::new(50., 600.)
        };
        let key = GlobalKey::new();
        let taps = Rc::new(Cell::new(0));
        let tap_count = taps.clone();
        let button = Widget::from(
            GestureDetector::new(Widget::box_(band_size, red))
                .behavior(HitTestBehavior::Opaque)
                .on_tap(move || tap_count.set(tap_count.get() + 1)),
        )
        .with_key(key);
        let content = Widget::from(Align::new(alignment, button));
        let scene = |strength| {
            Widget::from(RepaintBoundary::new(
                StretchEffect::new(strength, axis, content.clone()).shader_filter(true),
            ))
        };
        let mut tree = WidgetTree::new();
        let boundary = tree.mount(scene(0.)).unwrap();
        let limits = Constraints::tight(WINDOW);
        tree.layout(limits).unwrap();
        let _ = tree.paint();
        let child = tree.element_with_key(&key.into()).unwrap();
        let hit_area = tree.element_bounds(child).unwrap();
        let mut now = Instant::now();

        for (strength, last) in [0.25, 0.5, 1.].into_iter().zip(expected_lengths) {
            let before = tree.diagnostics();
            tree.update(boundary, scene(if end { -strength } else { strength }))
                .unwrap();
            tree.layout(limits).unwrap();
            let _ = tree.paint();
            let after = tree.diagnostics();
            assert_eq!(
                after.layouts, before.layouts,
                "strength changes are paint-only"
            );
            assert_eq!(after.paints, before.paints, "the source paint is retained");
            assert_eq!(tree.element_with_key(&key.into()), Some(child));
            assert_eq!(tree.element_bounds(child), Some(hit_area));

            let image = renderer
                .capture_layer_image(
                    &tree
                        .record_repaint_boundary_for_image(boundary, 1.)
                        .unwrap(),
                )
                .unwrap();
            assert_eq!((image.width, image.height), (800, 600));
            let length = if vertical { image.height } else { image.width };
            for distance in 0..length {
                let position = if end { length - 1 - distance } else { distance };
                let i = if vertical {
                    position * image.width + 400
                } else {
                    300 * image.width + position
                } as usize
                    * 4;
                let expected = if distance < last {
                    [255, 0, 0, 255]
                } else {
                    [0; 4]
                };
                assert_eq!(
                    &image.rgba8[i..i + 4],
                    &expected,
                    "{axis:?}, end={end}, strength={strength}, distance={distance}"
                );
            }

            let mut tap = |tree: &mut WidgetTree, distance| {
                let along = if end {
                    length as f32 - distance
                } else {
                    distance
                };
                let position = if vertical {
                    Offset::new(400., along)
                } else {
                    Offset::new(along, 300.)
                };
                for phase in [PointerPhase::Down, PointerPhase::Up] {
                    now += Duration::from_millis(10);
                    tree.dispatch_gesture(PointerEvent {
                        pointer: 7,
                        position,
                        phase,
                        time: now,
                    });
                }
            };
            let before = taps.get();
            tap(&mut tree, 60.);
            assert_eq!(
                taps.get(),
                before,
                "the visibly stretched pixel does not accept taps"
            );
            tap(&mut tree, 30.);
            assert_eq!(taps.get(), before + 1);
        }

        let before = tree.diagnostics();
        tree.update(boundary, scene(0.)).unwrap();
        tree.layout(limits).unwrap();
        let display_list = tree.paint();
        assert_eq!(tree.diagnostics().layouts, before.layouts);
        assert_eq!(tree.element_with_key(&key.into()), Some(child));
        assert!(!display_list.commands().iter().any(|command| {
            matches!(
                command,
                incular_rendering::PaintCommand::PushViewportStretch { .. }
            )
        }));
    }
}

#[test]
fn overscroll_indicator_drives_the_shader_and_drops_its_stage_after_release() {
    use incular_config::{Clip, TargetPlatform};
    use incular_widgets::{
        AndroidOverscrollIndicator, Column, SingleChildScrollView, SizedBox, internal::PointerEvent,
    };

    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No wgpu renderer for overscroll shader: {error}");
            return;
        }
        Err(error) => panic!("required wgpu renderer unavailable: {error}"),
    };
    let mut run = |single_child, automatic, clip| {
        let red = || Widget::box_(Size::new(800., 50.), Color::rgba(255, 0, 0, 255));
        let remainder = || SizedBox::new().height(900.);
        let controller = ScrollController::new();
        let view: Widget = if single_child {
            SingleChildScrollView::new(Column::new([red(), remainder().into()]))
                .controller(controller.clone())
                .clip_behavior(clip)
                .into()
        } else {
            let rows = [
                Box::new(SliverToBoxAdapter::new(red())) as Box<dyn Sliver>,
                Box::new(SliverToBoxAdapter::new(remainder())),
            ];
            CustomScrollView::new(rows)
                .controller(controller.clone())
                .clip_behavior(clip)
                .into()
        };
        let behavior = ScrollBehavior::new().platform(TargetPlatform::Android);
        let (view, behavior) = if automatic {
            (
                view,
                behavior
                    .overscroll_indicator_style(AndroidOverscrollIndicator::Stretch)
                    .stretch_shader_filter(true),
            )
        } else {
            (
                StretchingOverscrollIndicator::new(AxisDirection::Down, view)
                    .shader_filter(true)
                    .into(),
                behavior.overscroll(false),
            )
        };
        let root = RepaintBoundary::new(Directionality::new(
            TextDirection::Ltr,
            ScrollConfiguration::new(view).behavior(behavior),
        ));
        let mut tree = WidgetTree::new();
        let boundary = tree.mount(root.into()).unwrap();
        let limits = Constraints::tight(WINDOW);
        tree.layout(limits).unwrap();

        let mut capture = |tree: &mut WidgetTree| {
            let _ = tree.paint();
            let scene = tree
                .record_repaint_boundary_for_image(boundary, 1.)
                .unwrap();
            renderer.capture_layer_image(&scene).unwrap()
        };
        let count_red = |image: &incular_wgpu::CapturedFrame| {
            image
                .rgba8
                .as_chunks::<{ 800 * 4 }>()
                .0
                .iter()
                .filter(|row| row[4 * 400..4 * 401] == [255, 0, 0, 255])
                .count()
        };
        let rest = capture(&mut tree);
        assert_eq!(count_red(&rest), 50);

        let mut instant = Instant::now();
        for (phase, y) in [(PointerPhase::Down, 75.), (PointerPhase::Move, 275.)] {
            instant += Duration::from_millis(16);
            tree.dispatch_gesture(PointerEvent {
                pointer: 42,
                position: Offset::new(400., y),
                phase,
                time: instant,
            });
        }
        tree.update_compositor(instant).unwrap();
        tree.layout(limits).unwrap();
        let pulled = capture(&mut tree);
        assert_eq!(controller.offset(), 0.);
        assert!(
            count_red(&pulled) > 50,
            "overscroll should stretch actual raster pixels while the scroll position stays clamped"
        );

        instant += Duration::from_millis(16);
        tree.dispatch_gesture(PointerEvent {
            pointer: 42,
            position: Offset::new(400., 275.),
            phase: PointerPhase::Up,
            time: instant,
        });
        for duration in [16, 1_000, 1_000] {
            instant += Duration::from_millis(duration);
            tree.update_compositor(instant).unwrap();
            tree.layout(limits).unwrap();
        }
        let settled = capture(&mut tree);
        assert_eq!(settled.rgba8, rest.rgba8);
        assert!(!tree.paint().expanded().commands().iter().any(|command| {
            matches!(
                command,
                incular_rendering::PaintCommand::PushViewportStretch { .. }
            )
        }));
        pulled.rgba8
    };
    let explicit = run(false, false, Clip::HardEdge);
    for (single_child, automatic, clip) in [
        (false, true, Clip::HardEdge),
        (true, true, Clip::HardEdge),
        (true, false, Clip::HardEdge),
        (false, true, Clip::None),
        (true, true, Clip::None),
    ] {
        let pulled = run(single_child, automatic, clip);
        assert_eq!(explicit.len(), pulled.len());
        let differences = explicit
            .as_chunks::<4>()
            .0
            .iter()
            .zip(pulled.as_chunks::<4>().0.iter())
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(
            differences, 0,
            "stretch pixels differ: single child={single_child}, automatic={automatic}, {clip:?}"
        );
    }
}

#[test]
fn replacing_an_inherited_stretch_discards_the_held_pull() {
    use incular_config::TargetPlatform;
    use incular_widgets::{AndroidOverscrollIndicator, SizedBox, internal::PointerEvent};

    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No wgpu renderer for changed scroll decoration: {error}");
            return;
        }
        Err(error) => panic!("required wgpu renderer unavailable: {error}"),
    };
    let controller = ScrollController::new();
    let marker = "retained-scroll-effect-color";
    let rows = [
        Box::new(SliverToBoxAdapter::new(
            Widget::box_(Size::new(800., 50.), Color::rgba(255, 0, 0, 255)).with_key(marker),
        )) as Box<dyn Sliver>,
        Box::new(SliverToBoxAdapter::new(SizedBox::new().height(900.))),
    ];
    let view = Widget::from(CustomScrollView::new(rows).controller(controller.clone()));
    let scene = |style, shader| {
        RepaintBoundary::new(Directionality::new(
            TextDirection::Ltr,
            ScrollConfiguration::new(view.clone()).behavior(
                ScrollBehavior::new()
                    .platform(TargetPlatform::Android)
                    .overscroll_indicator_style(style)
                    .stretch_shader_filter(shader),
            ),
        ))
        .into()
    };

    let stretch = AndroidOverscrollIndicator::Stretch;
    let glow = AndroidOverscrollIndicator::Glow;
    let mut tree = WidgetTree::new();
    let boundary = tree.mount(scene(stretch, true)).unwrap();
    let limits = Constraints::tight(WINDOW);
    let zero = Instant::now();
    let frame = |tree: &mut WidgetTree, ms| {
        // Resolve any inherited policy change before sampling compositor state.
        tree.layout(limits).unwrap();
        tree.update_compositor(zero + Duration::from_millis(ms))
            .unwrap();
        tree.layout(limits).unwrap();
    };
    let mut capture = |tree: &mut WidgetTree| {
        let _ = tree.paint();
        let scene = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        renderer.capture_layer_image(&scene).unwrap().rgba8
    };
    let pixel = |bytes: &[u8], y: usize| {
        let i = (y * 800 + 400) * 4;
        <[u8; 4]>::try_from(&bytes[i..i + 4]).unwrap()
    };
    let red_rows = |bytes: &[u8]| {
        (0..600)
            .filter(|&y| pixel(bytes, y) == [255, 0, 0, 255])
            .count()
    };
    let send = |tree: &mut WidgetTree, phase, y, ms| {
        tree.dispatch_gesture(PointerEvent {
            pointer: 1,
            position: Offset::new(400., y),
            phase,
            time: zero + Duration::from_millis(ms),
        });
    };

    frame(&mut tree, 0);
    let initial_element = tree.element_with_key(&marker.into()).unwrap();
    let rest = capture(&mut tree);
    assert_eq!(pixel(&rest, 49), [255, 0, 0, 255]);
    assert_eq!(pixel(&rest, 55), [0; 4]);
    send(&mut tree, PointerPhase::Down, 75., 16);
    send(&mut tree, PointerPhase::Move, 275., 32);
    frame(&mut tree, 48);
    let pulled = capture(&mut tree);
    assert!(
        red_rows(&pulled) > 50,
        "initial pull must stretch real pixels"
    );

    // Changing shader selection is not replacing the indicator. The
    // held pull still exists if we go from shader to matrix and back.
    tree.update(boundary, scene(stretch, false)).unwrap();
    frame(&mut tree, 64);
    let fallback = capture(&mut tree);
    assert!(
        fallback != rest,
        "same-kind matrix fallback must still stretch"
    );
    assert!(
        !tree.paint().expanded().commands().iter().any(|command| {
            matches!(
                command,
                incular_rendering::PaintCommand::PushViewportStretch { .. }
            )
        }),
        "same-kind matrix fallback must actually turn off the shader"
    );
    tree.update(boundary, scene(stretch, true)).unwrap();
    frame(&mut tree, 80);
    assert!(
        capture(&mut tree) == pulled,
        "same-kind shader restore must keep the pull"
    );

    // Changing indicator kind retires the old state. Releasing while
    // Glow is installed cannot complete a now-detached Stretch.
    tree.update(boundary, scene(glow, true)).unwrap();
    frame(&mut tree, 96);
    let new_glow = capture(&mut tree);
    assert_eq!(red_rows(&new_glow), 50, "new glow is idle");
    assert!(new_glow == rest, "new glow must not change the rest frame");
    send(&mut tree, PointerPhase::Up, 275., 112);
    frame(&mut tree, 128);
    tree.update(boundary, scene(stretch, true)).unwrap();
    frame(&mut tree, 144);
    let restored = capture(&mut tree);
    assert_eq!(
        red_rows(&restored),
        50,
        "replacing the decoration must not resurrect a stale held pull"
    );
    assert!(restored == rest, "the full rest frame is unchanged");

    // The reverse switch must also clear the old overlay picture and
    // cannot revive its animation when Glow is installed again.
    tree.update(boundary, scene(glow, true)).unwrap();
    frame(&mut tree, 160);
    send(&mut tree, PointerPhase::Down, 75., 176);
    send(&mut tree, PointerPhase::Move, 275., 192);
    frame(&mut tree, 208);
    frame(&mut tree, 240);
    assert!(capture(&mut tree) != rest, "the real pull painted glow");
    tree.update(boundary, scene(stretch, true)).unwrap();
    frame(&mut tree, 256);
    assert!(
        capture(&mut tree) == rest,
        "retired glow must not remain painted"
    );
    send(&mut tree, PointerPhase::Up, 275., 272);
    frame(&mut tree, 288);
    tree.update(boundary, scene(glow, true)).unwrap();
    frame(&mut tree, 304);
    assert!(
        capture(&mut tree) == rest,
        "new glow cannot revive the old animation"
    );

    assert_eq!(tree.element_with_key(&marker.into()), Some(initial_element));
    assert_eq!(controller.offset(), 0.);
}
