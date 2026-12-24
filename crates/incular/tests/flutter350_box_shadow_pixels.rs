#![cfg(all(feature = "vulkan", target_os = "linux"))]

use incular_config::{Clip, Constraints};
use incular_core::{Color, Offset, Size, time::Instant};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    BlurStyle, BoxDecoration, BoxShadow, DecoratedBox, Positioned, RepaintBoundary, SizedBox,
    Stack, Widget, internal::WidgetTree,
};

const SIDE: usize = 128;
const AMBER: Color = Color::from_argb32(0xffffc107);
const RED: Color = Color::from_argb32(0xfff44336);
const AMBER_RGBA: [u8; 4] = [255, 193, 7, 255];
const RED_RGBA: [u8; 4] = [244, 67, 54, 255];
const BLACK_RGBA: [u8; 4] = [0, 0, 0, 255];

fn scene(style: BlurStyle) -> Widget {
    scene_with_colors(style, AMBER, RED)
}

fn scene_with_colors(style: BlurStyle, background: Color, shadow_color: Color) -> Widget {
    let shadow = BoxShadow {
        blur_style: style,
        ..BoxShadow::new(shadow_color, Offset::new(4., 4.), 16., 2.)
    };
    let face = DecoratedBox::new(SizedBox::expand()).decoration(
        BoxDecoration::new()
            .color(Color::BLACK)
            .box_shadow([shadow]),
    );
    let position = Positioned::new(face)
        .left(32.)
        .top(32.)
        .width(64.)
        .height(64.);
    let backdrop = Widget::box_(Size::new(SIDE as f32, SIDE as f32), background);
    RepaintBoundary::new(Stack::new([backdrop, position.into()]).clip_behavior(Clip::None)).into()
}

#[test]
fn offset_shadow_styles_change_pixels_on_only_the_correct_side_of_the_mask() {
    let executor = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match executor.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for box shadow readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let mut tree = WidgetTree::new();
    let boundary = tree.mount(scene(BlurStyle::Normal)).unwrap();
    for style in [
        BlurStyle::Normal,
        BlurStyle::Solid,
        BlurStyle::Outer,
        BlurStyle::Inner,
    ] {
        tree.update(boundary, scene(style)).unwrap();
        tree.layout(Constraints::tight(Size::new(SIDE as f32, SIDE as f32)))
            .unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let image = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let pixels = renderer.capture_layer_image(&image).unwrap();
        assert_eq!((pixels.width, pixels.height), (SIDE as u32, SIDE as u32));
        let pixel = |x: usize, y: usize| {
            let start = (y * SIDE + x) * 4;
            <[u8; 4]>::try_from(&pixels.rgba8[start..start + 4]).unwrap()
        };
        assert_eq!(pixel(32, 64), BLACK_RGBA, "{style:?}: unchanged fill edge");
        assert_ne!(
            pixel(96, 64),
            BLACK_RGBA,
            "{style:?}: no border outside fill"
        );
        assert_eq!(pixel(0, 0), AMBER_RGBA);
        let inside = pixel(98, 64);
        let outside = pixel(104, 64);
        eprintln!("{style:?}: mask interior {inside:?}; mask exterior {outside:?}");
        let shadowed = |sample: [u8; 4]| sample[1] < AMBER_RGBA[1] && sample[3] == 255;
        match style {
            BlurStyle::Normal => assert!(shadowed(inside) && shadowed(outside)),
            BlurStyle::Solid => {
                assert_eq!(inside, RED_RGBA);
                assert!(shadowed(outside));
            }
            BlurStyle::Outer => {
                assert_eq!(inside, AMBER_RGBA);
                assert!(shadowed(outside));
            }
            BlurStyle::Inner => {
                assert!(shadowed(inside));
                assert_eq!(outside, AMBER_RGBA);
            }
        }
        let reference = match style {
            BlurStyle::Normal => [[248, 113, 37, 255], [251, 142, 26, 255]],
            BlurStyle::Solid => [RED_RGBA, [251, 142, 26, 255]],
            BlurStyle::Outer => [AMBER_RGBA, [251, 143, 26, 255]],
            BlurStyle::Inner => [[248, 112, 37, 255], AMBER_RGBA],
        };
        for (actual, expected) in [inside, outside].into_iter().zip(reference) {
            assert!(
                actual
                    .into_iter()
                    .zip(expected)
                    .all(|(a, b)| a.abs_diff(b) <= 2),
                "{style:?}: {actual:?} differs from pinned Flutter {expected:?}"
            );
        }
    }
}

#[test]
fn wide_shifted_shadows_are_within_one_channel_of_flutter() {
    let directory =
        std::env::var_os("INCULAR_WIDE_SHADOW_CAPTURE_DIR").map(std::path::PathBuf::from);
    let executor = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match executor.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error)
            if directory.is_none() && std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() =>
        {
            eprintln!("No renderer for the wide shadow frames: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    const GREEN: Color = Color::from_argb32(0xff4caf50);
    const GREY: Color = Color::from_argb32(0xff9e9e9e);
    const PURPLE: Color = Color::from_argb32(0xff9c27b0);
    for (name, style, background, shadow) in [
        ("normal", BlurStyle::Normal, AMBER, GREEN),
        ("outer", BlurStyle::Outer, AMBER, RED),
        ("solid", BlurStyle::Solid, GREY, PURPLE),
        ("inner", BlurStyle::Inner, GREEN, AMBER),
    ] {
        let mut tree = WidgetTree::new();
        let boundary = tree
            .mount(scene_with_colors(style, background, shadow))
            .unwrap();
        tree.layout(Constraints::tight(Size::new(SIDE as f32, SIDE as f32)))
            .unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let image = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let pixels = renderer.capture_layer_image(&image).unwrap();
        assert_eq!((pixels.width, pixels.height), (SIDE as u32, SIDE as u32));
        if let Some(directory) = &directory {
            std::fs::write(
                directory.join(format!("incular_{name}.rgba")),
                &pixels.rgba8,
            )
            .unwrap();
        }
        let png: &[u8] = match style {
            BlurStyle::Normal => include_bytes!(
                "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/box-shadow-normal-128x128.png"
            ),
            BlurStyle::Outer => include_bytes!(
                "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/box-shadow-outer-128x128.png"
            ),
            BlurStyle::Solid => include_bytes!(
                "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/box-shadow-solid-128x128.png"
            ),
            BlurStyle::Inner => include_bytes!(
                "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/box-shadow-inner-128x128.png"
            ),
        };
        let reference = incular_image::ImageHandle::embedded(png).unwrap();
        let expected = reference.decoded().pixels();
        assert_eq!(pixels.rgba8.len(), expected.len());
        let mut exact = 0;
        let mut maximum_delta = 0;
        for (index, (actual, expected)) in pixels
            .rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .zip(expected.as_chunks::<4>().0.iter())
            .enumerate()
        {
            let delta = actual
                .iter()
                .zip(expected)
                .map(|(a, b)| a.abs_diff(*b))
                .max()
                .unwrap();
            assert!(
                delta <= 1,
                "{name} at ({}, {}): actual {actual:?}, pinned {expected:?}",
                index % SIDE,
                index / SIDE,
            );
            exact += usize::from(delta == 0);
            maximum_delta = maximum_delta.max(delta);
        }
        let pixel = |bytes: &[u8], x, y| {
            let start = (y * SIDE + x) * 4;
            <[u8; 4]>::try_from(&bytes[start..start + 4]).unwrap()
        };
        let background_rgba = [
            background.red,
            background.green,
            background.blue,
            background.alpha,
        ];
        // Channel quantization is allowed only in the full-frame color
        // comparison. The untouched corners and solid body anchors
        // must match exactly, with no added shadow or stray border.
        for (x, y, rgba) in [
            (0, 0, background_rgba),
            (SIDE - 1, 0, background_rgba),
            (0, SIDE - 1, background_rgba),
            (SIDE - 1, SIDE - 1, background_rgba),
            (64, 64, [0, 0, 0, 255]),
        ] {
            assert_eq!(pixel(expected, x, y), rgba, "pinned {name} ({x},{y})");
            assert_eq!(pixel(&pixels.rgba8, x, y), rgba, "wgpu {name} ({x},{y})");
        }
        eprintln!(
            "{name}: {exact}/{} exact, maximum channel delta {maximum_delta}",
            SIDE * SIDE
        );
    }
}

#[test]
fn all_small_shadow_styles_match_the_pinned_flutter_pixels() {
    let directory =
        std::env::var_os("INCULAR_NARROW_SHADOW_CAPTURE_DIR").map(std::path::PathBuf::from);
    const VIEW: Size = Size {
        width: 50.,
        height: 50.,
    };
    let executor = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match executor.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error)
            if directory.is_none() && std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() =>
        {
            eprintln!("No renderer for the pinned coverage mask frames: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    for (name, style, extent, blur) in [
        ("solid", BlurStyle::Solid, 10., 3.),
        ("outer", BlurStyle::Outer, 20., 8.),
        ("inner", BlurStyle::Inner, 20., 4.),
        ("normal", BlurStyle::Normal, 20., 4.),
    ] {
        let reference: &[u8] = match style {
            BlurStyle::Inner => include_bytes!(
                "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/box-shadow-inner-50x50.rgba"
            ),
            BlurStyle::Outer => include_bytes!(
                "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/box-shadow-outer-50x50.rgba"
            ),
            BlurStyle::Normal => include_bytes!(
                "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/box-shadow-normal-50x50.rgba"
            ),
            BlurStyle::Solid => include_bytes!(
                "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/box-shadow-solid-50x50.rgba"
            ),
        };
        let shadow = BoxShadow {
            blur_style: style,
            ..BoxShadow::new(Color::BLACK, Offset::ZERO, blur, 0.)
        };
        let face = DecoratedBox::new(SizedBox::expand())
            .decoration(BoxDecoration::new().box_shadow([shadow]));
        let origin = (VIEW.width - extent) / 2.;
        let position = Positioned::new(face)
            .left(origin)
            .top(origin)
            .width(extent)
            .height(extent);
        let backdrop = Widget::box_(VIEW, Color::WHITE);
        let scene =
            RepaintBoundary::new(Stack::new([backdrop, position.into()]).clip_behavior(Clip::None));
        let mut tree = WidgetTree::new();
        let boundary = tree.mount(scene.into()).unwrap();
        tree.layout(Constraints::tight(VIEW)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let image = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let pixels = renderer.capture_layer_image(&image).unwrap();
        assert_eq!((pixels.width, pixels.height), (50, 50));
        if let Some(directory) = &directory {
            std::fs::write(
                directory.join(format!("incular_{name}.rgba")),
                &pixels.rgba8,
            )
            .unwrap();
        }
        {
            assert_eq!(pixels.rgba8.len(), reference.len());
            let mismatch = pixels
                .rgba8
                .as_chunks::<4>()
                .0
                .iter()
                .zip(reference.as_chunks::<4>().0.iter())
                .enumerate()
                .find(|(_, (actual, expected))| actual != expected);
            if let Some((index, (actual, expected))) = mismatch {
                panic!(
                    "{name} at ({}, {}): actual {actual:?}, pinned {expected:?}",
                    index % 50,
                    index / 50,
                );
            }
        }
    }
}
