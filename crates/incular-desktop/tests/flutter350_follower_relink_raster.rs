//! Actual Vulkan wgpu pixels across live follower links.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::LayerLink;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    CompositedTransformFollower, CompositedTransformTarget, Positioned, RepaintBoundary, SizedBox,
    Stack, Widget, internal::WidgetTree,
};

#[test]
fn a_relinked_follower_never_leaves_pixels_at_a_retired_anchor() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for follower readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let link = LayerLink::new();
    let size = Size::new(8., 5.);
    let delta = Offset::new(3., 2.);
    let scene = |target: Option<Offset>| -> Widget {
        let mut children = Vec::new();
        if let Some(target) = target {
            children.push(
                Widget::from(
                    Positioned::new(CompositedTransformTarget::new(
                        link.clone(),
                        SizedBox::square(4.),
                    ))
                    .left(target.x)
                    .top(target.y),
                )
                .with_key("leader slot"),
            );
        }
        let follower = CompositedTransformFollower::new(
            link.clone(),
            Widget::box_(size, Color::rgba(255, 0, 0, 255)),
        )
        .offset(delta)
        .show_when_unlinked(false);
        children.push(
            Widget::from(Positioned::new(follower).left(0.).top(0.)).with_key("follower slot"),
        );
        RepaintBoundary::new(Stack::new(children)).into()
    };
    let frames = [
        Some(Offset::new(8., 4.)),
        None,
        Some(Offset::new(20., 7.)),
        None,
    ];
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(frames[0])).unwrap();
    for target in frames {
        tree.update(root, scene(target)).unwrap();
        tree.layout(Constraints::tight(Size::new(40., 20.)))
            .unwrap();
        let _ = tree.paint();
        let recorded = tree.record_repaint_boundary_for_image(root, 1.).unwrap();
        let capture = renderer.capture_layer_image(&recorded).unwrap();
        assert_eq!((capture.width, capture.height), (40, 20));
        let expected_box = target.map(|origin| Rect::from_origin_size(origin + delta, size));
        for (index, pixel) in capture.rgba8.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (index % 40, index / 40);
            let center = Offset::new(x as f32 + 0.5, y as f32 + 0.5);
            let expected = if expected_box.is_some_and(|rect| rect.contains(center)) {
                [255, 0, 0, 255]
            } else {
                [0; 4]
            };
            assert_eq!(*pixel, expected, "target={target:?}, ({x}, {y})");
        }
    }
}
