//! PageView precision regression at the pinned fractional viewport width.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use std::{path::PathBuf, time::Duration};

use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_core::{Color, Size, time::Instant};
use incular_runtime::Runtime;
use incular_text::{
    FontWeight, TextDecoration, TextDecorationStyle, TextStyle, register_application_font_as,
};
use incular_wgpu::{CapturedFrame, WgpuRenderer};
use incular_widgets::{
    Center, Curve, Directionality, GlobalKey, PageController, PageView, RepaintBoundary,
    ScrollBehavior, ScrollConfiguration, ScrollPhysics, SizedBox, Text, Widget,
};

const FAMILY: &str = "Pinned page precision FlutterTest";
const BOUNDARY: &str = "page-precision-boundary";
const WIDTH: f32 = 411.42857142857144_f64 as f32;
const WINDOW: Size = Size {
    width: 800.,
    height: 600.,
};

fn page(label: &str, family: &str) -> Center {
    Center::new(
        Text::new(label)
            .style(
                TextStyle::new()
                    .font_family(family)
                    .font_size(48.)
                    .font_weight(FontWeight::W900)
                    .color(Color::from_argb32(0xd0ff0000))
                    .decoration(TextDecoration::UNDERLINE)
                    .decoration_color(Color::from_argb32(0xffffff00))
                    .decoration_style(TextDecorationStyle::Double),
            )
            .text_direction(TextDirection::Ltr),
    )
}

fn desktop_behavior() -> ScrollBehavior {
    ScrollBehavior::new()
        .platform(TargetPlatform::Linux)
        .overscroll(false)
        .scrollbars(true)
        .horizontal_scrollbars(true)
}

fn scene(child: impl Into<Widget>) -> Widget {
    Widget::from(RepaintBoundary::new(Directionality::new(
        TextDirection::Ltr,
        Center::new(
            SizedBox::new()
                .width(WIDTH)
                .child(ScrollConfiguration::new(child).behavior(desktop_behavior())),
        ),
    )))
    .with_key(BOUNDARY)
}

fn frame(runtime: &mut Runtime, now: Instant) {
    runtime
        .run_frame_at(Constraints::tight(WINDOW), now)
        .unwrap();
}

fn capture(runtime: &mut Runtime, renderer: &mut WgpuRenderer) -> CapturedFrame {
    let root = runtime.tree().element_with_key(&BOUNDARY.into()).unwrap();
    let image = runtime
        .tree_mut()
        .record_repaint_boundary_for_image(root, 1.)
        .unwrap();
    let pixels = renderer.capture_layer_image(&image).unwrap();
    assert_eq!((pixels.width, pixels.height), (800, 600));
    pixels
}

/// widgets/page_view_test.dart:1253: same flutter_tester scene and actual animated page
/// at the Pixel 6 viewport width. The settled frame is compared to a static
/// page to isolate scale or placement changes from backend glyph coverage.
#[test]
fn fractional_page_animation_does_not_rescale_the_rendered_text_or_its_underline() {
    let pinned_font = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH").map(PathBuf::from);
    let family = if let Some(font) = pinned_font {
        register_application_font_as(
            FAMILY,
            std::fs::read(font).expect("pinned FlutterTest font"),
        );
        FAMILY
    } else {
        "monospace"
    };
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for PageView precision readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let now = Instant::now();
    let mut control = Runtime::new(scene(page("Third Page", family))).unwrap();
    frame(&mut control, now);
    let static_page = capture(&mut control, &mut renderer);

    let controller = PageController::new();
    let third = GlobalKey::new();
    let pages = [
        Widget::from(page("First Page", family)),
        Widget::from(page("Second Page", family)),
        Widget::from(page("Third Page", family)).with_key(third),
    ];
    let view = PageView::new(pages)
        .controller(controller.clone())
        .physics(ScrollPhysics::CLAMPING);
    let mut runtime = Runtime::new(scene(view)).unwrap();
    frame(&mut runtime, now);
    assert_eq!(controller.page(), Some(0.));
    assert!(runtime.tree().element_with_key(&third.into()).is_none());
    assert!(controller.animate_to_page(2, Duration::from_millis(300), Curve::Ease));
    for elapsed in [16, 64, 130, 200, 280, 320, 640] {
        frame(&mut runtime, now + Duration::from_millis(elapsed));
    }
    assert!((controller.page().unwrap() - 2.).abs() < 1e-5);
    assert!(runtime.tree().element_with_key(&third.into()).is_some());
    let settled = capture(&mut runtime, &mut renderer);

    if let Some(dir) = std::env::var_os("INCULAR_PAGE_PRECISION_CAPTURE_DIR") {
        let dir = PathBuf::from(dir);
        std::fs::write(dir.join("incular-page-precision.rgba"), &settled.rgba8).unwrap();
        std::fs::write(dir.join("incular-page-control.rgba"), &static_page.rgba8).unwrap();
    }
    let differences = settled
        .rgba8
        .chunks_exact(4)
        .zip(static_page.rgba8.chunks_exact(4))
        .enumerate()
        .filter(|(_, (animated, still))| animated != still)
        .collect::<Vec<_>>();
    assert!(
        differences.is_empty(),
        "{} differing pixels, first {:?}",
        differences.len(),
        differences.iter().take(10).collect::<Vec<_>>()
    );

    // An explicit local behavior can still opt into the thumb. The
    // inherited default must not leak this ink onto an ordinary PageView.
    let explicitly_scrollable = PageController::new();
    let view =
        PageView::new(["First Page", "Second Page", "Third Page"].map(|label| page(label, family)))
            .controller(explicitly_scrollable.clone())
            .physics(ScrollPhysics::CLAMPING)
            .scroll_behavior(desktop_behavior());
    let now = Instant::now();
    let mut runtime = Runtime::new(scene(view)).unwrap();
    frame(&mut runtime, now);
    assert!(explicitly_scrollable.animate_to_page(2, Duration::from_millis(300), Curve::Ease));
    for elapsed in [16, 64, 130, 200, 280, 320, 640] {
        frame(&mut runtime, now + Duration::from_millis(elapsed));
    }
    let opted_in = capture(&mut runtime, &mut renderer);
    let lower_edge = 590 * 800 * 4;
    assert_eq!(
        opted_in.rgba8[..lower_edge],
        static_page.rgba8[..lower_edge]
    );
    assert!(
        opted_in.rgba8[lower_edge..]
            .chunks_exact(4)
            .any(|pixel| pixel[3] != 0)
    );
}
