#![cfg(target_os = "linux")]

use std::time::{Duration, Instant};

use incular_config::{Clip, Constraints, TargetPlatform};
use incular_core::{Color, Offset, PointerPhase, Size};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    internal::{ElementId, PointerEvent, WidgetTree},
    Center, RepaintBoundary, ScrollBehavior, ScrollConfiguration, SizedBox,
    TwoDimensionalChildDelegate, TwoDimensionalScrollView, Widget,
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
                .chunks_exact(4)
                .zip(lit.chunks_exact(4))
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
