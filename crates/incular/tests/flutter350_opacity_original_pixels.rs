//! The unmodified pinned Flutter padded and empty Opacity scenes on wgpu.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use std::path::PathBuf;

use incular_config::{Constraints, CrossAxisAlignment, TextDirection};
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::LayerTree;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    ColoredBox, Column, Directionality, Opacity, Padding, Positioned, RepaintBoundary,
    SingleChildScrollView, SizedBox, Stack, StackFit, Widget, internal::WidgetTree,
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
    for (i, color) in image.rgba8.as_chunks::<4>().0.iter().enumerate() {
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

// Supplemental pinned control; this is not an original registration.
#[test]
fn overlapping_opacity_group_matches_flutter_premultiplied_bytes() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let colored = |argb| ColoredBox::empty(Color::from_argb32(argb));
    let background = [0xff1f81ff, 0x80ff41c0, 0x00000000];
    let foreground = [0xffe5aa00, 0x80e5aa00, 0x11ff801f];
    let alphas = [0.1, 0.25, 0.5, 0.75, 0.9];
    let mut cells = Vec::new();
    for (i, dst) in background.into_iter().enumerate() {
        for (j, src) in foreground.into_iter().enumerate() {
            for (col, alpha) in alphas.into_iter().enumerate() {
                let row = i * foreground.len() + j;
                let group = Stack::new([
                    Widget::from(
                        Positioned::new(colored(0xff00ff00))
                            .left(2.)
                            .top(2.)
                            .width(6.)
                            .height(8.),
                    ),
                    Positioned::new(colored(src))
                        .left(7.)
                        .top(3.)
                        .width(6.)
                        .height(8.)
                        .into(),
                ])
                .fit(StackFit::Expand);
                let cell = Stack::new([
                    Widget::from(colored(dst)),
                    Opacity::new(alpha, group).into(),
                ])
                .fit(StackFit::Expand);
                cells.push(Widget::from(
                    Positioned::new(cell)
                        .left((col * 16) as f32)
                        .top((row * 16) as f32)
                        .width(16.)
                        .height(16.),
                ));
            }
        }
    }
    let extent = Size::new(80., 144.);
    let mut tree = WidgetTree::new();
    let root = Stack::new(cells).fit(StackFit::Expand);
    let boundary = tree
        .mount(RepaintBoundary::new(Directionality::new(TextDirection::Ltr, root)).into())
        .unwrap();
    tree.layout(Constraints::tight(extent)).unwrap();
    let _ = tree.paint();
    let scene = tree
        .record_repaint_boundary_for_image(boundary, 1.)
        .unwrap();
    let image = renderer.capture_layer_image(&scene).unwrap();
    assert_eq!((image.width, image.height), (80, 144));
    assert_eq!(renderer.counters().offscreen_group_rerenders, 45);
    assert_eq!(
        renderer.counters().opacity_restore_destination_texels,
        45 * 11 * 9
    );
    assert_eq!(renderer.counters().blend_intermediate_target_creations, 0);

    let expected = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/backdrop-source-layer/opacity_restore_rounding.rgba"
    );
    let mut differences = Vec::new();
    for (case, expected) in expected.as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = ((case % 5) * 16 + 9, (case / 5) * 16 + 6);
        let pos = (y * image.width as usize + x) * 4;
        let actual = &image.rgba8[pos..pos + 4];
        let a = u16::from(actual[3]);
        let associated = |c| ((u16::from(c) * a + 127) / 255) as u8;
        let premul = [
            associated(actual[0]),
            associated(actual[1]),
            associated(actual[2]),
            actual[3],
        ];
        if premul != *expected {
            differences.push((case, premul, expected));
        }
    }
    assert!(
        differences.is_empty(),
        "isolated opacity mismatches: {differences:?}"
    );
}
