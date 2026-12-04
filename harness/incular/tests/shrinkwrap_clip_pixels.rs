//! Paint the mounted shrink-wrapping viewport with wgpu in every scroll phase.
#![cfg(not(target_arch = "wasm32"))]

use std::{path::Path, time::Duration};

use incular_config::Constraints;
use incular_core::{
    Color, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_text::{TextStyle, register_application_font_as};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    ColoredBox, Column, Directionality, ListView, Opacity, RawPointerEvent, RepaintBoundary,
    ScrollController, ScrollPhysics, SizedBox, Text, TextDirection, Widget,
};

const FRAME: Size = Size {
    width: 800.,
    height: 600.,
};
const BOUNDARY: &str = "shrinkwrap-raster";
const CYAN: Color = Color::from_argb32(0xff00b0ff);
const RED: Color = Color::from_argb32(0xfff44336);
const YELLOW: Color = Color::from_argb32(0xffffcc00);
const PURPLE: Color = Color::from_argb32(0xff6600cc);

fn capture(renderer: &mut WgpuRenderer, runtime: &mut Runtime) -> Vec<u8> {
    let boundary = runtime.tree().element_with_key(&BOUNDARY.into()).unwrap();
    let command = runtime
        .tree_mut()
        .record_repaint_boundary_for_image(boundary, 1.)
        .unwrap();
    let capture = renderer.capture_layer_image(&command).unwrap();
    assert_eq!((capture.width, capture.height), (800, 600));
    capture.rgba8
}

fn compare(reference_dir: Option<&Path>, name: &str, stage: &str, pixels: &[u8]) -> Option<String> {
    let reference_dir = reference_dir?;
    let reference = std::fs::read(reference_dir.join(format!("{name}-{stage}.rgba"))).unwrap();
    assert_eq!(reference.len(), pixels.len());
    if reference == pixels {
        return None;
    }
    if std::env::var_os("INCULAR_VIEWPORT_KEEP_MISMATCH").is_some() {
        std::fs::write(
            reference_dir.join(format!("{name}-{stage}.incular.rgba")),
            pixels,
        )
        .unwrap();
    }
    let mut changed = reference
        .as_chunks::<4>()
        .0
        .iter()
        .zip(pixels.as_chunks::<4>().0)
        .enumerate()
        .filter(|(_, (want, have))| want != have);
    let (index, (want, have)) = changed.next().unwrap();
    let count = 1 + changed.count();
    Some(format!(
        "{name}/{stage}: {count} pixels differ; first ({}, {}): Flutter {want:?}, wgpu {have:?}",
        index % 800,
        index / 800
    ))
}

#[test]
fn clipped_overscrolled_content_does_not_paint_through_translucent_siblings() {
    verify(Contents::Solid);
}

#[test]
fn clipped_overscrolled_text_matches_the_pinned_flutter_frame() {
    let (Some(font), Some(_)) = (
        std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH"),
        std::env::var_os("INCULAR_VIEWPORT_CAPTURE_DIR"),
    ) else {
        eprintln!(
            "Set the pinned FlutterTest font and reference capture directory for this comparison"
        );
        return;
    };
    const FAMILY: &str = "Pinned FlutterTest ShrinkWrap";
    register_application_font_as(
        FAMILY,
        std::fs::read(font).expect("pinned embedded FlutterTest font"),
    );
    verify(Contents::Text(FAMILY));
}

#[derive(Clone, Copy)]
enum Contents {
    Solid,
    Text(&'static str),
}

fn verify(contents: Contents) {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No wgpu adapter for shrink-wrap clip: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu adapter unavailable: {error}"),
    };
    let reference_dir =
        std::env::var_os("INCULAR_VIEWPORT_CAPTURE_DIR").map(std::path::PathBuf::from);
    let mut mismatches = Vec::new();
    for constrained in [false, true] {
        let layout = if constrained {
            "constrained"
        } else {
            "unbounded"
        };
        let name = match contents {
            Contents::Solid => layout.to_owned(),
            Contents::Text(_) => format!("text-{layout}"),
        };
        let controller = ScrollController::new();
        let viewport = ListView::builder(10, move |index| {
            let widget = match contents {
                Contents::Solid => Widget::box_(
                    Size::new(800., 14.),
                    if index % 2 == 0 { YELLOW } else { PURPLE },
                ),
                Contents::Text(font) => Text::new(format!("Item {index}"))
                    .style(TextStyle::default().font_family(font).font_size(14.))
                    .color(Color::WHITE)
                    .into(),
            };
            widget.with_key(index as u64)
        })
        .shrink_wrap(true)
        .physics(ScrollPhysics::BOUNCING.always_scrollable())
        .controller(controller.clone());
        let viewport = match contents {
            Contents::Solid => viewport.item_extent(14.),
            Contents::Text(_) => viewport,
        };
        let background = ColoredBox::new(RED, viewport);
        let view = if constrained {
            SizedBox::new().height(150.).child(background).into()
        } else {
            Widget::from(background)
        };
        let sibling = || Widget::from(Opacity::new(0.5, Widget::box_(Size::new(800., 100.), CYAN)));
        let root = Widget::from(RepaintBoundary::new(ColoredBox::new(
            Color::BLACK,
            Directionality::new(
                TextDirection::Ltr,
                Column::new([sibling(), view, sibling()]),
            ),
        )))
        .with_key(BOUNDARY);
        let mut runtime = Runtime::new(root).unwrap();
        let extent = Constraints::tight(FRAME);
        let now = Instant::now();
        runtime.run_frame_at(extent, now).unwrap();
        assert_eq!(controller.offset(), 0.);
        let row_top = |runtime: &Runtime, index: u64| {
            let tree = runtime.tree();
            let row = tree.element_with_key(&index.into()).unwrap();
            tree.element_bounds(row).unwrap().origin.y
        };
        assert_eq!((row_top(&runtime, 0), row_top(&runtime, 9)), (100., 226.));
        let initial = capture(&mut renderer, &mut runtime);
        mismatches.extend(compare(
            reference_dir.as_deref(),
            &name,
            "initial",
            &initial,
        ));

        let send = |runtime: &mut Runtime, phase, y, ms| {
            let buttons = if phase == PointerPhase::Up {
                0
            } else {
                PRIMARY_POINTER_BUTTON
            };
            let _ = runtime.handle_raw_pointer_event(RawPointerEvent::new(
                1,
                0,
                PointerDeviceKind::Touch,
                buttons,
                Offset::new(400., y),
                phase,
                now + Duration::from_millis(ms),
            ));
        };
        send(&mut runtime, PointerPhase::Down, 107., 10);
        send(&mut runtime, PointerPhase::Move, 207., 26);
        runtime
            .run_frame_at(extent, now + Duration::from_millis(26))
            .unwrap();
        assert_eq!(controller.offset(), -100.);
        let held = capture(&mut renderer, &mut runtime);
        mismatches.extend(compare(reference_dir.as_deref(), &name, "held", &held));
        let pixel = |y: usize| {
            let i = (y * 800 + 500) * 4;
            <[u8; 4]>::try_from(&held[i..i + 4]).unwrap()
        };
        let edge = if constrained { 250 } else { 240 };
        assert_eq!(pixel(199), [244, 67, 54, 255]);
        assert_eq!(row_top(&runtime, 0), 200.);
        match contents {
            Contents::Solid => assert_eq!(pixel(200), [255, 204, 0, 255]),
            Contents::Text(_) => assert_eq!(pixel(200), [244, 67, 54, 255]),
        }
        for y in [99, edge, edge + 99] {
            assert_eq!(pixel(y), [0, 88, 128, 255], "{name}/{y}");
        }
        assert_eq!(pixel(edge + 100), [0, 0, 0, 255]);

        send(&mut runtime, PointerPhase::Up, 207., 110);
        for step in 0..150 {
            let _ = runtime
                .run_frame_at(extent, now + Duration::from_millis(110 + step * 16))
                .unwrap();
        }
        assert_eq!(controller.offset(), 0.);
        let settled = capture(&mut renderer, &mut runtime);
        assert_eq!(
            initial, settled,
            "{name} settles back to its original pixels"
        );
        mismatches.extend(compare(
            reference_dir.as_deref(),
            &name,
            "settled",
            &settled,
        ));
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}
