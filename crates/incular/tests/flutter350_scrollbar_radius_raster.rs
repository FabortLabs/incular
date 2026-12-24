//! Actual wgpu raster of the tiny track and oversized corner radii.
#![cfg(all(any(target_os = "linux", target_os = "windows"), feature = "vulkan"))]

use incular_animation::{AlwaysStoppedAnimation, DoubleAnimation};
use incular_config::{Axis, AxisDirection, Constraints, TextDirection};
use incular_core::{Color, Size};
use incular_image::{ImageProvider, MemoryImage};
use incular_rendering::DisplayList;
use incular_scroll::ScrollMetrics;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    CustomPaint, Radius, RepaintBoundary, ScrollbarPainter, ScrollbarPainterStyle,
    internal::WidgetTree,
};

#[test]
fn fitted_scrollbar_radii_have_no_extra_track_border() {
    let exact = std::env::var_os("INCULAR_SCROLLBAR_RADIUS_REQUIRE_EXACT").is_some();
    let required = exact || std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_some();
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if !required => {
            eprintln!("No wgpu renderer for fitted scrollbar radii: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    const REF: &str = concat!(
        concat!(env!("CARGO_MANIFEST_DIR"), "/../incular"),
        "/../../audits/flutter-3.50.0-parity/reference-probes/fixtures/scrollbar_radius_raster",
    );
    let size = Size::new(600., 10.);
    let mut failures = Vec::new();
    for track in [false, true] {
        let track_color = if track {
            Color::from_argb32(0xffaf365a)
        } else {
            Color::TRANSPARENT
        };
        let mut painter = ScrollbarPainter::new(
            Color::from_argb32(0xff123456),
            DoubleAnimation::new(AlwaysStoppedAnimation(1.)),
        )
        .with_style(ScrollbarPainterStyle {
            thickness: 2.5,
            radius: Some(Radius::circular(3.)),
            track_radius: Some(Radius::circular(2.)),
            min_length: 3.5,
            min_overscroll_length: Some(3.5),
            text_direction: Some(TextDirection::Ltr),
            track_color,
            ..Default::default()
        });
        painter.update(
            ScrollMetrics {
                viewport_dimension: 10.,
                max_scroll_extent: 100_000.,
                axis: Axis::Vertical,
                axis_direction: AxisDirection::Down,
                device_pixel_ratio: 3.,
                ..Default::default()
            },
            AxisDirection::Down,
        );
        let mut list = DisplayList::new();
        painter.paint(&mut list, size).unwrap();
        let root = RepaintBoundary::new(CustomPaint::new(size, list));
        let mut tree = WidgetTree::new();
        let boundary = tree.mount(root.into()).unwrap();
        tree.layout(Constraints::tight(size)).unwrap();
        let _ = tree.paint();
        for ratio in [1u32, 3] {
            let scene = tree
                .record_repaint_boundary_for_image(boundary, f64::from(ratio))
                .unwrap();
            let native = renderer.capture_layer_image(&scene).unwrap();
            assert_eq!((native.width, native.height), (600 * ratio, 10 * ratio));
            let name = format!("track-{track}-{ratio}");
            let expected = MemoryImage::new(std::fs::read(format!("{REF}/{name}.png")).unwrap())
                .load()
                .unwrap();
            let expected = expected.decoded();
            assert_eq!(
                (expected.width(), expected.height()),
                (native.width, native.height)
            );
            assert_eq!(native.rgba8.len(), expected.pixels().len());
            let width = native.width as usize;
            let height = native.height as usize;
            let scale = ratio as usize;
            let pixel = |x, y| {
                let i = (y * scale * width + x * scale) * 4;
                &native.rgba8[i..i + 4]
            };
            assert_eq!(pixel(400, 1), &[0; 4]);
            assert_eq!(pixel(598, 1), &[18, 52, 86, 255]);
            assert_eq!(
                pixel(598, 6),
                if track { &[175, 54, 90, 255] } else { &[0; 4] }
            );

            let (max_count, max_alpha, max_color) = match (track, ratio) {
                (false, 1) => (10, 37, 13),
                (false, 3) => (28, 46, 16),
                (true, 1) => (13, 23, 15),
                (true, 3) => (41, 48, 30),
                _ => unreachable!(),
            };
            let mut mismatches = 0;
            let mut first = None;
            for (i, (a, e)) in native
                .rgba8
                .as_chunks::<4>()
                .0
                .iter()
                .zip(expected.pixels().as_chunks::<4>().0.iter())
                .enumerate()
            {
                if a == e || (a[3] == 0 && e[3] == 0) {
                    continue;
                }
                let (x, y) = (i % width, i / width);
                // No additional pixel may acquire ink. Only coverage in
                // the short thumb and rounded end of the track can differ.
                let at_curve = y < (7 * scale).div_ceil(2) || track && y >= height - 2 * scale;
                let premultiplied =
                    |color, alpha| (u16::from(color) * u16::from(alpha) + 127) / 255;
                let delta = a[..3]
                    .iter()
                    .zip(&e[..3])
                    .map(|(&a_color, &e_color)| {
                        premultiplied(a_color, a[3]).abs_diff(premultiplied(e_color, e[3]))
                    })
                    .max()
                    .unwrap();
                // A graphics card may round an exact half the other way.
                if !exact && a[3].abs_diff(e[3]) <= 1 && delta <= 1 {
                    continue;
                }
                if exact
                    || !at_curve
                    || e[3] == 0
                    || a[3].abs_diff(e[3]) > max_alpha
                    || delta > max_color
                {
                    first.get_or_insert((x, y, a, e));
                }
                mismatches += 1;
            }
            if first.is_some() || mismatches > max_count {
                failures.push(format!(
                    "{name}: {mismatches} differences, first outside bounds {first:?}"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
