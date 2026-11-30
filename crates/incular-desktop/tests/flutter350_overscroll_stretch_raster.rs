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
