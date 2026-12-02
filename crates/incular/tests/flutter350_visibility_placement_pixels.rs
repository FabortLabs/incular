//! Actual wgpu output when a retained paint placement is hidden or translated.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::LayerTree;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Positioned, RepaintBoundary, Stack, Visibility, Widget,
    internal::{Key, WidgetTree},
};

#[test]
fn maintained_visibility_never_leaves_pixels_at_the_old_placement() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut gpu = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(gpu) => gpu,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for visibility readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let key = Key::from("placed red box");
    let marker_size = Size::new(4., 3.);
    let frame_size = Size::new(16., 12.);
    let build = |visible, left| {
        let child = Widget::box_(marker_size, Color::from_argb32(0xffff0000)).with_key(key.clone());
        let kept = Visibility::new(child)
            .visible(visible)
            .maintain_state(true)
            .maintain_animation(true)
            .maintain_size(true);
        let marker = Positioned::new(kept).left(left as f32).top(3.);
        let backdrop = Widget::box_(frame_size, Color::BLACK);
        RepaintBoundary::new(Stack::new([backdrop, Widget::from(marker)])).into()
    };
    let mut tree = WidgetTree::new();
    let boundary = tree.mount(build(true, 5)).unwrap();
    let mut identity = None;
    for (i, (visible, left)) in [(true, 5), (false, 5), (true, 9), (true, 0)]
        .into_iter()
        .enumerate()
    {
        if i > 0 {
            tree.update(boundary, build(visible, left)).unwrap();
        }
        tree.layout(Constraints::tight(frame_size)).unwrap();
        let display = tree.paint();
        let marker = tree.element_with_key(&key).unwrap();
        assert_eq!(*identity.get_or_insert(marker), marker);
        assert_eq!(
            tree.element_bounds(marker),
            Some(Rect::from_origin_size(
                Offset::new(left as f32, 3.),
                marker_size
            ))
        );
        let bounds = Rect::from_origin_size(Offset::ZERO, frame_size);
        let mut framebuffer = LayerTree::new();
        let root = framebuffer.create_transform(Transform::IDENTITY);
        let picture = framebuffer.create_picture(display, bounds);
        framebuffer.set_root(root);
        framebuffer.set_children(root, vec![picture]);
        let scene = framebuffer
            .record_offset_layer_for_image(root, bounds, 1.)
            .unwrap();
        let presented = gpu.capture_layer_image(&scene).unwrap();
        let boundary = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap_or_else(|| panic!("painted boundary is not capturable on frame {i}"));
        let frame = gpu.capture_layer_image(&boundary).unwrap();
        assert_eq!(frame.rgba8, presented.rgba8);
        assert_eq!((frame.width, frame.height), (16, 12));
        for (pixel, rgba) in frame.rgba8.chunks_exact(4).enumerate() {
            let (x, y) = (pixel % 16, pixel / 16);
            let red = visible && (left..left + 4).contains(&x) && (3..6).contains(&y);
            assert_eq!(
                rgba,
                if red {
                    &[255, 0, 0, 255]
                } else {
                    &[0, 0, 0, 255]
                },
                "frame {i}, pixel ({x}, {y})"
            );
        }
    }
}
