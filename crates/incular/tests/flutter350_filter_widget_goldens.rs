//! Pinned Flutter goldens for actual WGPU ColorFiltered and FlutterLogo.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size, time::Instant};
use incular_image::ImageHandle;
use incular_rendering::{BlendMode, ColorFilter};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Center, ColorFiltered, ColoredBox, Directionality, FlutterLogo, Placeholder, RepaintBoundary,
    SizedBox, Widget,
    internal::{Key, WidgetTree},
};
/// A pixel position and its color.
type PixelSample = ((u32, u32), [u8; 4]);

fn boundary_image(widget: Widget, scale: f64) -> (u32, u32, Vec<u8>) {
    let mut tree = WidgetTree::new();
    let boundary = tree.mount(RepaintBoundary::new(widget).into()).unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();
    let recording = tree
        .record_repaint_boundary_for_image(boundary, scale)
        .unwrap();
    let executor = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = executor.block_on(WgpuRenderer::new_headless()).unwrap();
    let image = renderer.capture_layer_image(&recording).unwrap();
    (image.width, image.height, image.rgba8)
}

fn capture(name: &str, widget: Widget, scale: f64, png: &[u8]) {
    let (w, h, actual) = boundary_image(widget, scale);
    let reference = ImageHandle::from_bytes(png).unwrap();
    let reference = reference.decoded();
    assert_eq!((w, h), (reference.width(), reference.height()));
    if let Some(dir) = std::env::var_os("INCULAR_FILTER_CAPTURE_DIR") {
        let file = std::path::Path::new(&dir).join(format!("{name}.rgba"));
        std::fs::write(file, &actual).unwrap();
    }
    let mut different = 0;
    let mut alpha_different = 0;
    let mut paint_support_different = 0;
    let mut max_diffs = [0; 4];
    for (actual, expected) in actual
        .as_chunks::<4>()
        .0
        .iter()
        .zip(reference.pixels().as_chunks::<4>().0.iter())
    {
        different += usize::from(actual != expected);
        alpha_different += usize::from(actual[3] != expected[3]);
        paint_support_different += usize::from((actual[3] != 0) != (expected[3] != 0));
        for channel in 0..4 {
            max_diffs[channel] =
                max_diffs[channel].max(actual[channel].abs_diff(expected[channel]));
        }
    }
    eprintln!(
        "{name}: {w}x{h}, {different} differences; alpha {alpha_different}; paint support {paint_support_different}; max {max_diffs:?}"
    );

    let (max_pixels, max_alpha, max_support, samples): (_, _, _, &[PixelSample]) = match name {
        "red" => {
            assert_eq!(max_diffs[0], 0);
            assert!(max_diffs[1] <= 2 && max_diffs[2] <= 2);
            (3_000, 0, 0, &[((400, 100), [255, 0, 0, 255])])
        }
        "saturation" => {
            assert!(
                actual
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| p[0] == p[1] && p[1] == p[2] && p[3] == 255)
            );
            assert!(max_diffs.iter().all(|&value| value <= 34));
            (
                4_200,
                0,
                0,
                &[
                    ((0, 0), [255, 255, 255, 255]),
                    ((460, 40), [177, 177, 177, 255]),
                    ((480, 480), [74, 74, 74, 255]),
                    ((380, 360), [157, 157, 157, 255]),
                ],
            )
        }
        "logo" => (
            27_000,
            9_000,
            1_500,
            &[
                ((0, 0), [0, 0, 0, 0]),
                ((1360, 100), [84, 197, 248, 255]),
                ((1540, 1400), [1, 87, 155, 255]),
                ((1160, 1040), [41, 182, 246, 255]),
            ],
        ),
        _ => unreachable!(),
    };
    assert!(
        different <= max_pixels,
        "{name}: {different} different pixels"
    );
    assert!(
        alpha_different <= max_alpha,
        "{name}: {alpha_different} different alpha samples"
    );
    assert!(
        paint_support_different <= max_support,
        "{name}: {paint_support_different} different mask pixels"
    );
    for &((x, y), sample) in samples {
        let start = (4 * (y * w + x)) as usize;
        assert_eq!(reference.pixels()[start..start + 4], sample);
        assert_eq!(actual[start..start + 4], sample, "{name}: {x},{y}");
    }
}

#[test]
fn red_color_filter_over_a_default_placeholder() {
    let filter = ColorFilter::blend(Color::from_argb32(0xffff0000), BlendMode::Color);
    capture(
        "red",
        ColorFiltered::new(filter, Placeholder::new()).into(),
        1.,
        include_bytes!(
            "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/color_filter_red.png"
        ),
    );
}

#[test]
fn grayscale_filter_over_the_default_flutter_logo() {
    capture(
        "saturation",
        ColorFiltered::new(
            ColorFilter::saturation(0.),
            ColoredBox::new(Color::WHITE, FlutterLogo::new()),
        )
        .into(),
        1.,
        include_bytes!(
            "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/color_filter_saturation.png"
        ),
    );
}

#[test]
fn default_flutter_logo_compares_to_the_original_mark_scene() {
    capture(
        "logo",
        FlutterLogo::new().into(),
        3.,
        include_bytes!(
            "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/flutter_logo.png"
        ),
    );
}

#[test]
fn flutter_logo_at_zero_area_completes_layout_and_paint() {
    let logo = Widget::from(FlutterLogo::new()).with_key("zero size logo");
    let mut tree = WidgetTree::new();
    tree.mount(
        Directionality::new(
            TextDirection::Ltr,
            Center::new(SizedBox::shrink().child(logo)),
        )
        .into(),
    )
    .unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let id = tree.element_with_key(&Key::from("zero size logo")).unwrap();
    assert_eq!(tree.element_layout_size(id), Some(Size::ZERO));
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();
}

#[test]
fn paint_inversion_pixels_compare_with_the_existing_color_filter_pipeline() {
    // Pinned display-list paint inversion, not the CSS 1-RGB convenience.
    let invert = ColorFilter::matrix([
        -1., 0., 0., 1., 0., 0., -1., 0., 1., 0., 0., 0., -1., 1., 0., 1., 1., 1., 1., 0.,
    ]);
    let plus = ColorFilter::blend(Color::rgba(0, 255, 0, 128), BlendMode::Plus);
    for (filter, original) in [
        (
            invert,
            include_bytes!("../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/invert_colors_test.0.png").as_slice(),
        ),
        (
            plus.then(invert),
            include_bytes!("../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/invert_colors_test.1.png").as_slice(),
        ),
    ] {
        let image = ImageHandle::from_bytes(original).unwrap();
        let reference = image.decoded();
        let (width, height, actual) = boundary_image(
            SizedBox::square(200.)
                .child(ColorFiltered::new(
                    filter,
                    ColoredBox::empty(Color::rgba(255, 0, 0, 255)),
                ))
                .into(),
            1.,
        );
        assert_eq!((width, height), (reference.width(), reference.height()));
        let pixels = reference.pixels();
        let expected = &pixels[..4];
        assert!(pixels.as_chunks::<4>().0.iter().all(|p| p == expected));
        let differences = actual.as_chunks::<4>().0.iter().filter(|p| *p != expected).count();
        eprintln!("pinned {expected:?}, native {:?}, differences {differences}", &actual[..4]);
        assert_eq!(actual.len(), pixels.len());
        assert_eq!(differences, 0);
    }
}
