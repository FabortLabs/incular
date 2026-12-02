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
    let standard = Path::new(env!("CARGO_MANIFEST_DIR")).join(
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
                .chunks_exact(4)
                .zip(expected.pixels().chunks_exact(4))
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
fn standalone_stretch_fallback_scales_the_short_red_strip_at_its_layout_origin() {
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
    let scene = |strength| {
        let stack = Stack::new([
            Widget::from(SizedBox::new().height(100.)),
            Widget::box_(Size::new(800., 50.), Color::rgba(255, 0, 0, 255)),
        ])
        .alignment(Alignment::TOP_CENTER);
        RepaintBoundary::new(Directionality::new(
            TextDirection::Ltr,
            StretchEffect::new(strength, Axis::Vertical, stack),
        ))
        .into()
    };
    let mut tree = WidgetTree::new();
    let boundary = tree.mount(scene(0.)).unwrap();
    for (strength, last_red, first_clear) in [(0., 49, 50), (1., 98, 100)] {
        tree.update(boundary, scene(strength)).unwrap();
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
}
