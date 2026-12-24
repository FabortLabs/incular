#![cfg(target_os = "linux")]

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Size};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    CustomScrollView, Directionality, PinnedHeaderSliver, RepaintBoundary, ScrollController,
    SizedBox, Sliver, SliverToBoxAdapter, TreeSliver, TreeSliverNode, Widget, internal::WidgetTree,
};

#[test]
fn tree_row_pixels_match_pinned_header_and_scrolled_reference() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for TreeSliver raster: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let size = Size::new(20., 20.);
    let red = Color::rgba(244, 67, 54, 255);
    for pinned in [true, false] {
        let scroll = ScrollController::new();
        let mut children: Vec<Box<dyn Sliver>> = Vec::new();
        if pinned {
            children.push(Box::new(PinnedHeaderSliver::new(
                SizedBox::new().height(10.),
            )));
        }
        children.push(Box::new(
            TreeSliver::new(vec![TreeSliverNode::new(())], move |_, _| {
                Widget::box_(size, red).with_key("row")
            })
            .row_extent_builder(|_| 10.),
        ));
        if !pinned {
            children.push(Box::new(SliverToBoxAdapter::new(
                SizedBox::new().height(20.),
            )));
        }
        let viewport = CustomScrollView::new(children).controller(scroll.clone());
        let scene = RepaintBoundary::new(Directionality::new(TextDirection::Ltr, viewport));
        let mut tree = WidgetTree::new();
        let boundary = tree.mount(scene.into()).unwrap();
        tree.layout(Constraints::tight(size)).unwrap();
        if !pinned {
            assert!(scroll.jump_to_position(5.));
            tree.layout(Constraints::tight(size)).unwrap();
        }
        tree.update_compositor(incular_core::time::Instant::now())
            .unwrap();
        let row = tree.element_with_key(&"row".into()).unwrap();
        assert_eq!(
            tree.element_bounds(row).unwrap().origin,
            Offset::new(0., if pinned { 10. } else { -5. }),
        );
        let _ = tree.paint();
        let record = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&record).unwrap();
        assert_eq!((frame.width, frame.height), (20, 20));
        for (index, pixel) in frame.rgba8.as_chunks::<4>().0.iter().enumerate() {
            let y = index / 20;
            let active = if pinned { y >= 10 } else { y < 5 };
            let expected = if active { [244, 67, 54, 255] } else { [0; 4] };
            assert_eq!(*pixel, expected, "pinned={pinned} ({}, {y})", index % 20);
        }
    }
}
