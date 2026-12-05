#![cfg(target_os = "linux")]

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size, time::Instant};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Border, BorderSide, BoxDecoration, CustomScrollView, DecoratedSliver, Directionality,
    RepaintBoundary, ScrollController, ScrollPhysics, SizedBox, Sliver,
    SliverHeaderOverscrollBehavior, SliverHeaderScrollBehavior, SliverToBoxAdapter,
    internal::{SliverPersistentHeader, WidgetTree},
};

#[test]
fn stretched_outline_moves_in_wgpu_and_returns_to_the_same_frame() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for decorated header capture: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let size = Size::new(120., 160.);
    let scroll = ScrollController::new();
    let header = SliverPersistentHeader::with_delegate(0., 70., |_, _| SizedBox::new().height(70.))
        .scroll_behavior(SliverHeaderScrollBehavior::Pinned)
        .overscroll_behavior(SliverHeaderOverscrollBehavior::Stretch);
    let outline = BoxDecoration::new().border(Border::all(BorderSide {
        stroke_align: 0.,
        ..BorderSide::solid(Color::BLACK, 1.)
    }));
    let slivers: [Box<dyn Sliver>; 2] = [
        Box::new(DecoratedSliver::new_box(outline, header)),
        Box::new(SliverToBoxAdapter::new(SizedBox::new().height(400.))),
    ];
    let viewport = CustomScrollView::new(slivers)
        .physics(ScrollPhysics::BOUNCING)
        .controller(scroll.clone());
    let scene = RepaintBoundary::new(Directionality::new(TextDirection::Ltr, viewport));
    let mut tree = WidgetTree::new();
    let boundary = tree.mount(scene.into()).unwrap();
    tree.layout(Constraints::tight(size)).unwrap();

    let mut first = None;
    for (offset, bottom) in [(0., 70), (-15., 85), (0., 70)] {
        if scroll.offset() != offset {
            assert!(scroll.jump_to(offset));
        }
        assert_eq!(scroll.offset(), offset);
        tree.layout(Constraints::tight(size)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let record = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&record).unwrap();
        assert_eq!((frame.width, frame.height), (120, 160));
        let painted: Vec<_> = (1..160)
            .filter(|y| frame.rgba8[(y * 120 + 60) * 4 + 3] > 0)
            .collect();
        assert!(!painted.is_empty());
        assert!(
            painted.iter().all(|y| [bottom - 1, bottom].contains(y)),
            "offset {offset}: painted center-column rows {painted:?}"
        );
        if offset == 0. {
            if let Some(original) = &first {
                assert_eq!(&frame.rgba8, original);
            } else {
                first = Some(frame.rgba8);
            }
        }
    }
}
