//! WGPU captures for the shrink-wrap overscroll goldens in viewport_test.dart.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use incular_config::{Constraints, RuntimeEnvironment, TextDirection};
use incular_core::{
    Color, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_text::{TextStyle, register_application_font_as};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    ColoredBox, Column, Directionality, ListView, Opacity, RawPointerEvent, RepaintBoundary,
    ScrollController, ScrollPhysics, SizedBox, Text, Widget,
};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const BOUNDARY: &str = "shrink-wrap clip capture";
const FONT: &str = "Pinned FlutterTest shrink-wrap clipping";

fn renderer() -> WgpuRenderer {
    let executor = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    executor.block_on(WgpuRenderer::new_headless()).unwrap()
}

fn frame(runtime: &mut Runtime, time: Instant) -> bool {
    runtime
        .run_frame_at(Constraints::tight(VIEW), time)
        .unwrap()
        .1
        .requested_another_frame
}

fn capture(renderer: &mut WgpuRenderer, runtime: &mut Runtime, scale: u32) -> Vec<u8> {
    let tree = runtime.tree_mut();
    let boundary = tree.element_with_key(&BOUNDARY.into()).unwrap();
    let scene = tree
        .record_repaint_boundary_for_image(boundary, f64::from(scale))
        .unwrap();
    let image = renderer.capture_layer_image(&scene).unwrap();
    assert_eq!((image.width, image.height), (800 * scale, 600 * scale));
    image.rgba8
}

fn check_pixels(renderer: &mut WgpuRenderer, runtime: &mut Runtime, upper: usize, bouncing: bool) {
    for (index, rgba) in capture(renderer, runtime, 1).chunks_exact(4).enumerate() {
        let (x, y) = (index % 800, index / 800);
        let tile_is_visible = if bouncing { y >= 200 } else { y < 240 };
        let expected = if y < 100 || (upper..upper + 100).contains(&y) {
            [0, 88, 128, 255]
        } else if y >= upper + 100 {
            [0, 0, 0, 255]
        } else if tile_is_visible {
            [28, 230, 71, 255]
        } else {
            [244, 67, 54, 255]
        };
        assert_eq!(
            rgba, &expected,
            "bottom={upper} bouncing={bouncing} ({x},{y})"
        );
    }
}

fn mount(mut view: ListView, constrained: bool, scale: u32) -> (Runtime, ScrollController) {
    let controller = ScrollController::new();
    view = view
        .shrink_wrap(true)
        .controller(controller.clone())
        .physics(ScrollPhysics::BOUNCING.always_scrollable());
    let view = Widget::from(ColoredBox::new(Color::from_argb32(0xfff44336), view));
    let viewport = if constrained {
        SizedBox::new().height(150.).child(view).into()
    } else {
        view
    };
    let sibling = || {
        Widget::from(Opacity::new(
            0.5,
            Widget::box_(Size::new(800., 100.), Color::from_argb32(0xff00b0ff)),
        ))
    };
    let boundary = Widget::from(RepaintBoundary::new(ColoredBox::new(
        Color::BLACK,
        Column::new([sibling(), viewport, sibling()]),
    )))
    .with_key(BOUNDARY);
    let mut runtime =
        Runtime::new(Directionality::new(TextDirection::Ltr, boundary).into()).unwrap();
    runtime.set_environment(RuntimeEnvironment {
        viewport: VIEW,
        physical_width: 800 * scale,
        physical_height: 600 * scale,
        scale_factor: f64::from(scale),
        ..runtime.environment()
    });
    (runtime, controller)
}

fn touch(runtime: &mut Runtime, phase: PointerPhase, y: f32, time: Instant) {
    let _ = runtime.handle_raw_pointer_event(RawPointerEvent::new(
        1,
        0,
        PointerDeviceKind::Touch,
        if phase == PointerPhase::Up {
            0
        } else {
            PRIMARY_POINTER_BUTTON
        },
        Offset::new(400., y),
        phase,
        time,
    ));
}

fn release_and_settle(runtime: &mut Runtime, controller: &ScrollController, now: Instant) {
    let release = now + Duration::from_millis(110);
    touch(runtime, PointerPhase::Up, 207., release);
    for tick in 0..150 {
        if !frame(runtime, release + Duration::from_millis(tick * 16)) && controller.offset() == 0.
        {
            break;
        }
    }
    assert_eq!(controller.offset(), 0.);
}

#[test]
fn the_shrink_wrap_clip_protects_both_translucent_siblings_at_every_pixel() {
    let mut renderer = renderer();
    for constrained in [false, true] {
        let view = ListView::new((0u64..10).map(|index| {
            Widget::box_(Size::new(800., 14.), Color::from_argb32(0xff1ce647)).with_key(index)
        }))
        .item_extent(14.);
        let (mut runtime, controller) = mount(view, constrained, 1);
        let now = Instant::now();
        let event = |runtime: &mut Runtime, phase, y, ms| {
            touch(runtime, phase, y, now + Duration::from_millis(ms));
        };
        let upper = if constrained { 250 } else { 240 };
        frame(&mut runtime, now);
        assert_eq!(controller.offset(), 0.);
        check_pixels(&mut renderer, &mut runtime, upper, false);
        event(&mut runtime, PointerPhase::Down, 107., 10);
        event(&mut runtime, PointerPhase::Move, 207., 26);
        frame(&mut runtime, now + Duration::from_millis(26));
        assert_eq!(controller.offset(), -100.);
        check_pixels(&mut renderer, &mut runtime, upper, true);
        release_and_settle(&mut runtime, &controller, now);
        check_pixels(&mut renderer, &mut runtime, upper, false);
    }
}

#[test]
fn original_shrink_wrap_goldens_preserve_the_text_ink_at_the_clip_edge() {
    let path = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../incular"))
                .join("../../.tmp/FlutterTest-embedded.ttf")
        });
    let font = match std::fs::read(path) {
        Ok(font) => font,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("Pinned embedded FlutterTest font is unavailable: {error}");
            return;
        }
        Err(error) => panic!("Pinned embedded FlutterTest font is required: {error}"),
    };
    register_application_font_as(FONT, font);
    let mut renderer = renderer();
    let require_exact_ink =
        std::env::var("INCULAR_TEST_REQUIRE_FLUTTER_FONT_HINTS").as_deref() == Ok("1");
    let mut differ = 0;
    for constrained in [false, true] {
        let view = ListView::builder(10, |index| {
            Widget::from(
                Text::new(format!("Item {index}"))
                    .style(TextStyle::new().font_family(FONT).font_size(14.)),
            )
            .with_key(index as u64)
        });
        let (mut runtime, controller) = mount(view, constrained, 3);
        let now = Instant::now();
        frame(&mut runtime, now);
        let top = |runtime: &Runtime, index: u64| {
            let tree = runtime.tree();
            let element = tree.element_with_key(&index.into()).unwrap();
            tree.element_bounds(element).unwrap().origin.y
        };
        assert_eq!((top(&runtime, 0u64), top(&runtime, 9u64)), (100., 226.));
        touch(
            &mut runtime,
            PointerPhase::Down,
            107.,
            now + Duration::from_millis(10),
        );
        touch(
            &mut runtime,
            PointerPhase::Move,
            207.,
            now + Duration::from_millis(26),
        );
        frame(&mut runtime, now + Duration::from_millis(26));
        assert_eq!(controller.offset(), -100.);
        assert_eq!(top(&runtime, 0u64), 200.);
        let clip_bottom = if constrained { 750 } else { 720 };
        let pixels = capture(&mut renderer, &mut runtime, 3);
        if let Some(dir) = std::env::var_os("INCULAR_SHRINK_WRAP_CAPTURE_DIR") {
            std::fs::write(
                PathBuf::from(dir).join(format!("native-{clip_bottom}.rgba")),
                &pixels,
            )
            .unwrap();
        }
        let mut diff = 0;
        for (index, rgba) in pixels.chunks_exact(4).enumerate() {
            let (x, y) = (index % 2400, index / 2400);
            // Exact runs from the PNGs emitted by the two unchanged Flutter tests.
            let expected = if y < 300 || (clip_bottom..clip_bottom + 300).contains(&y) {
                [0, 88, 128, 255]
            } else if y >= clip_bottom + 300 {
                [0, 0, 0, 255]
            } else if y >= 601 && (x < 168 || (210..252).contains(&x)) {
                [255; 4]
            } else {
                [244, 67, 54, 255]
            };
            if rgba != expected {
                diff += 1;
                // The existing FlutterTest hinting gap changes the top row of
                // each white glyph, not the painted extent or viewport clip.
                let known_edge = match y {
                    601 => Some([252, 206, 202, 255]),
                    643 | 685 | 727 => Some([254, 242, 241, 255]),
                    _ => None,
                };
                assert!(
                    expected == [255; 4] && known_edge.is_some_and(|edge| rgba == edge),
                    "unexpected difference at ({x}, {y}) bottom={clip_bottom}: {rgba:?} != {expected:?}"
                );
            }
        }
        eprintln!("original golden bottom={clip_bottom}: {diff} differing glyph-edge pixels");
        differ += diff;
        release_and_settle(&mut runtime, &controller, now);
        assert_eq!((top(&runtime, 0u64), top(&runtime, 9u64)), (100., 226.));
    }
    if require_exact_ink {
        assert_eq!(differ, 0, "original Flutter text goldens");
    }
}
