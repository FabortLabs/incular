//! Mounted Flutter 3.50.0 ColorFiltered sepia scene through wgpu.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use std::path::PathBuf;

use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{Color, Size};
use incular_image::{ImageProvider, MemoryImage};
use incular_rendering::ColorFilter;
use incular_text::{FontWeight, TextStyle, register_application_font_as};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Align, Banner, BannerLocation, BoxDecoration, BoxShape, Center, ColorFiltered, ColoredBox,
    Column, DecoratedBox, Directionality, Expanded, Padding, RepaintBoundary, SizedBox, Text,
    Widget, internal::WidgetTree,
};

fn page(family: &str) -> Widget {
    const BLUE: Color = Color::from_argb32(0xff2196f3);
    let style = TextStyle::new()
        .font_family(family)
        .font_size(14.)
        .line_height_multiplier(1.)
        .color(Color::WHITE);
    let text = |message: &str| Text::new(message).style(style.clone());
    let column = Column::new([
        Widget::from(ColoredBox::new(
            BLUE,
            SizedBox::from_dimensions(
                Some(800.),
                Some(56.),
                Some(Center::new(text("Sepia ColorFilter Test"))),
            ),
        )),
        Widget::from(Expanded::new(Center::new(text("Hooray!")))),
        Widget::from(Align::new(
            Alignment::BOTTOM_RIGHT,
            Padding::all(
                16.,
                SizedBox::from_dimensions(
                    Some(56.),
                    Some(56.),
                    Some(
                        DecoratedBox::new(Center::new(text("+")))
                            .decoration(BoxDecoration::new().color(BLUE).shape(BoxShape::Circle)),
                    ),
                ),
            ),
        )),
    ]);
    // TestWidgetsApp contributes a checked-mode ribbon in this golden.
    let banner_style = style.font_size(10.2).font_weight(FontWeight::W900);
    let page = Banner::new("DEBUG", BannerLocation::TopEnd)
        .text_style(banner_style)
        .child(ColoredBox::new(Color::WHITE, column));
    Directionality::new(TextDirection::Ltr, page).into()
}

#[test]
fn sepia_preserves_the_original_background_title_and_action_geometry() {
    let strict = std::env::var_os("INCULAR_SEPIA_REQUIRE_EXACT").is_some();
    let required = std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_some() || strict;
    let font = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../incular"))
                .join("../../.tmp/FlutterTest.ttf")
        });
    let Ok(font) = std::fs::read(&font) else {
        assert!(
            !required,
            "missing pinned FlutterTest face: {}",
            font.display()
        );
        return;
    };
    let family = "Pinned Flutter sepia control";
    register_application_font_as(family, font);
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(err) if !required => {
            eprintln!("No wgpu renderer for sepia: {err}");
            return;
        }
        Err(err) => panic!("Required wgpu device unavailable: {err}"),
    };
    let sepia = [
        0.39, 0.769, 0.189, 0., 0., 0.349, 0.686, 0.168, 0., 0., 0.272, 0.534, 0.131, 0., 0., 0.,
        0., 0., 1., 0.,
    ];
    let original_page = page(family);
    let root =
        |filter| RepaintBoundary::new(ColorFiltered::new(filter, original_page.clone())).into();
    let mut tree = WidgetTree::new();
    let boundary = tree
        .mount(root(ColorFilter::flutter_matrix(sepia)))
        .unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let _ = tree.paint();
    let scene = tree
        .record_repaint_boundary_for_image(boundary, 1.)
        .unwrap();
    let native = renderer.capture_layer_image(&scene).unwrap();
    assert_eq!((native.width, native.height), (800, 600));
    let reference = MemoryImage::new(include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/color_filter_sepia/original.png"
    ).to_vec()).load().unwrap();
    let reference = reference.decoded();
    assert_eq!((reference.width(), reference.height()), (800, 600));
    let expected = reference.pixels();
    assert_eq!(native.rgba8.len(), expected.len());
    let mut differences = [0; 4];
    let mut first_unexpected = None;
    for (i, (a, e)) in native
        .rgba8
        .chunks_exact(4)
        .zip(expected.chunks_exact(4))
        .enumerate()
    {
        assert_eq!(a[3], 255, "filter unexpectedly changed alpha at {i}");
        if a == e {
            continue;
        }
        let (x, y) = (i % 800, i / 800);
        let circle_radius = (x as f32 + 0.5 - 756.).hypot(y as f32 + 0.5 - 556.);
        let at_known_ribbon = x >= 735 && y <= 64 && (25..=71).contains(&(800 - x + y));
        let at_title_glyph_edges = (246..=553).contains(&x) && matches!(y, 21 | 31 | 35);
        let at_action_edges = (728..784).contains(&x)
            && (528..584).contains(&y)
            && ((circle_radius - 28.).abs() < 1.2
                || ((749..763).contains(&x) && matches!(y, 549 | 563)));
        let region = if at_known_ribbon {
            0
        } else if at_title_glyph_edges {
            1
        } else if at_action_edges {
            2
        } else {
            first_unexpected.get_or_insert((x, y, a, e));
            3
        };
        differences[region] += 1;
    }
    assert!(
        first_unexpected.is_none(),
        "unexpected pixel: {first_unexpected:?}"
    );
    for (actual, maximum) in differences.into_iter().zip([1835, 560, 230, 0]) {
        assert!(
            actual <= if strict { 0 } else { maximum },
            "changed raster footprint: {differences:?}"
        );
    }

    // Reuse the mounted source and capture without the matrix. Comparing
    // each measured input pixel back through the original scalar matrix
    // detects a color-filter error even within the known shape fringes.
    tree.update(boundary, root(ColorFilter::identity()))
        .unwrap();
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    let _ = tree.paint();
    let scene = tree
        .record_repaint_boundary_for_image(boundary, 1.)
        .unwrap();
    let unfiltered = renderer.capture_layer_image(&scene).unwrap();
    assert_eq!((unfiltered.width, unfiltered.height), (800, 600));
    // The identity readback must actually restore the source colors.
    assert_eq!(&unfiltered.rgba8[..4], &[33, 150, 243, 255]);
    assert_eq!(&unfiltered.rgba8[56 * 800 * 4..56 * 800 * 4 + 4], &[255; 4]);
    let mut largest_delta = 0;
    let mut first_color_difference = None;
    for (i, (source, filtered)) in unfiltered
        .rgba8
        .chunks_exact(4)
        .zip(native.rgba8.chunks_exact(4))
        .enumerate()
    {
        assert_eq!(source[3], filtered[3]);
        for (row, &actual) in sepia.chunks_exact(5).zip(&filtered[..3]) {
            let wanted = row[..3]
                .iter()
                .zip(&source[..3])
                .map(|(&coefficient, &component)| coefficient * f32::from(component))
                .sum::<f32>()
                .round()
                .clamp(0., 255.) as u8;
            let delta = actual.abs_diff(wanted);
            largest_delta = largest_delta.max(delta);
            if delta > 1 {
                first_color_difference.get_or_insert((i % 800, i / 800, source, filtered, wanted));
            }
        }
    }
    assert!(
        largest_delta <= 1,
        "matrix differs by {largest_delta} levels, first {first_color_difference:?}"
    );
}
