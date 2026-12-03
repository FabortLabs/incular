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

#[test]
fn fitted_box_with_empty_child_does_not_block_snapshot() {
    compare_collapsed_geometry(Collapse::FittedBox);
}

#[test]
fn singular_transform_does_not_block_snapshot() {
    compare_collapsed_geometry(Collapse::Transform);
}

#[test]
fn controller_driven_scale_does_not_block_snapshot() {
    compare_collapsed_geometry(Collapse::ScaleTransition);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Collapse {
    FittedBox,
    Transform,
    ScaleTransition,
}

fn compare_collapsed_geometry(mode: Collapse) {
    use incular_core::time::Instant;
    use incular_widgets::{
        Center, ColoredBox, Directionality, FittedBox, ScaleController, ScaleTransition, SizedBox,
        StackFit, TextDirection,
    };
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut gpu = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(gpu) => gpu,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for collapsed geometry readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let red = Color::rgba(255, 0, 0, 255);
    let green = Color::rgba(0, 255, 0, 255);
    let blue = Color::rgba(0, 0, 255, 255);
    let controller = ScaleController::new();
    controller.set_scale(0.);
    let build = |visible, color| {
        let width = if mode != Collapse::FittedBox || visible {
            20.
        } else {
            0.
        };
        let leaf = Widget::box_(Size::new(width, 20.), color);
        let hidden: Widget = match mode {
            Collapse::FittedBox => SizedBox::square(20.).child(FittedBox::new(leaf)).into(),
            Collapse::Transform => {
                incular_widgets::Transform::scale(if visible { 1. } else { 0. }, leaf).into()
            }
            Collapse::ScaleTransition => ScaleTransition::new(controller.clone(), leaf).into(),
        };
        RepaintBoundary::new(Directionality::new(
            TextDirection::Ltr,
            Stack::new([
                Widget::from(ColoredBox::new(red, SizedBox::expand())),
                Widget::from(Center::new(hidden)),
            ])
            .fit(StackFit::Expand),
        ))
        .into()
    };
    let mut tree = WidgetTree::new();
    let boundary = tree.mount(build(false, blue)).unwrap();
    let now = Instant::now();
    let mut old_color = blue;
    for (phase, (visible, color)) in [
        (false, blue),
        (false, green),
        (true, green),
        (false, green),
        (false, blue),
        (true, blue),
    ]
    .into_iter()
    .enumerate()
    {
        controller.set_scale(if visible { 1. } else { 0. });
        if phase > 0 && (mode != Collapse::ScaleTransition || color != old_color) {
            tree.update(boundary, build(visible, color)).unwrap();
        }
        old_color = color;
        tree.layout(Constraints::tight(Size::new(800., 600.)))
            .unwrap();
        tree.update_compositor(now).unwrap();
        let _ = tree.paint();
        let scene = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap_or_else(|| panic!("{mode:?}, capture after phase {phase}"));
        let image = gpu.capture_layer_image(&scene).unwrap();
        assert_eq!((image.width, image.height), (800, 600));
        let ink = if color == green {
            [0, 255, 0, 255]
        } else {
            [0, 0, 255, 255]
        };
        for (i, pixel) in image.rgba8.chunks_exact(4).enumerate() {
            let (x, y) = (i % 800, i / 800);
            let expected = if visible && (390..410).contains(&x) && (290..310).contains(&y) {
                ink
            } else {
                [255, 0, 0, 255]
            };
            assert_eq!(pixel, expected, "{mode:?}, phase {phase}, ({x}, {y})");
        }
        tree.verify_invariants().unwrap();
    }
}
