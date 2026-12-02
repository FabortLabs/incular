//! The unmodified pinned Flutter padded and empty Opacity scenes on wgpu.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use std::path::PathBuf;

use incular_config::{Constraints, CrossAxisAlignment, TextDirection};
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::LayerTree;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    ColoredBox, Column, Directionality, Opacity, Padding, RepaintBoundary, SingleChildScrollView,
    SizedBox, Widget, internal::WidgetTree,
};

fn renderer() -> Option<WgpuRenderer> {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for native Opacity readback: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

/// widgets/opacity_test.dart:152.
#[test]
fn original_padded_opacity_keeps_all_ten_stripes_at_exact_pixels() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let stripes = (0..10).map(|_| {
        Opacity::new(
            0.5,
            Padding::all(
                5.,
                ColoredBox::new(Color::from_argb32(0xff0000ff), SizedBox::new().height(50.)),
            ),
        )
    });
    let boundary_key = "opacity original stripes";
    let boundary = Widget::from(RepaintBoundary::new(
        Column::new(stripes).cross_axis_alignment(CrossAxisAlignment::Stretch),
    ))
    .with_key(boundary_key);
    let mut tree = WidgetTree::new();
    tree.mount(
        Directionality::new(TextDirection::Ltr, SingleChildScrollView::new(boundary)).into(),
    )
    .unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let _ = tree.paint();
    let boundary = tree.element_with_key(&boundary_key.into()).unwrap();
    let scene = tree
        .record_repaint_boundary_for_image(boundary, 1.)
        .unwrap();
    let image = renderer.capture_layer_image(&scene).unwrap();
    assert_eq!((image.width, image.height), (800, 600));
    for (i, color) in image.rgba8.chunks_exact(4).enumerate() {
        let (x, y) = (i % 800, i / 800);
        let expected = if (5..795).contains(&x) && (5..55).contains(&(y % 60)) {
            [0, 0, 255, 128]
        } else {
            [0; 4]
        };
        assert_eq!(color, &expected, "pixel ({x}, {y})");
    }
    if let Some(dir) = std::env::var_os("INCULAR_OPACITY_ORIGINAL_DIR") {
        std::fs::write(
            PathBuf::from(dir).join("opacity-original.rgba"),
            image.rgba8,
        )
        .unwrap();
    }
}

/// widgets/opacity_test.dart:179.
#[test]
fn empty_mounted_fractional_opacity_captures_a_transparent_one_pixel_region() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let mut tree = WidgetTree::new();
    tree.mount(RepaintBoundary::new(Opacity::new(0.5, SizedBox::expand())).into())
        .unwrap();
    let extent = Size::new(800., 600.);
    tree.layout(Constraints::tight(extent)).unwrap();
    let display = tree.paint();

    // Capture the native display list of the mounted boundary in the
    // same 1×1 offset-layer region requested by the Flutter test.
    let mut layers = LayerTree::new();
    let root = layers.create_transform(Transform::IDENTITY);
    let picture = layers.create_picture(display, Rect::from_origin_size(Offset::ZERO, extent));
    layers.set_children(root, vec![picture]);
    layers.set_root(root);
    let crop = Rect::from_origin_size(Offset::ZERO, Size::new(1., 1.));
    let image = renderer
        .capture_layer_image(
            &layers
                .record_offset_layer_for_image(root, crop, 1.)
                .unwrap(),
        )
        .unwrap();
    assert_eq!((image.width, image.height), (1, 1));
    assert_eq!(image.rgba8, [0; 4]);
}
