#![cfg(all(feature = "vulkan", target_os = "linux"))]

use incular_config::{Alignment, Constraints};
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_rendering::{FillRule, Path};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    BorderRadius, BorderSide, Center, ClipRect, DecoratedShapeBox, OverflowBox, Padding, Radius,
    RepaintBoundary, RoundedSuperellipseBorder, ShapeBorder, ShapeDecoration, SizedBox, Widget,
    internal::WidgetTree,
};

fn shape(width: f32, height: f32, line: f32, corners: BorderRadius) -> DecoratedShapeBox {
    DecoratedShapeBox::new(
        ShapeDecoration::new(RoundedSuperellipseBorder::new(
            BorderSide::solid(Color::from_argb32(0xffff0000), line),
            corners,
        ))
        .color(Color::from_argb32(0xff787878)),
        SizedBox::new().width(width).height(height),
    )
}

fn compact_corners(index: usize) -> Option<BorderRadius> {
    let zero = BorderRadius::ZERO;
    let circular = Radius::circular;
    let elliptical = Radius::elliptical;
    let compact = [
        zero,
        BorderRadius::all(circular(36.)),
        BorderRadius::all(elliptical(20., 50.)),
        BorderRadius::all(circular(600.)),
        BorderRadius {
            top_left: elliptical(1000., 1000.),
            top_right: elliptical(0., 1000.),
            bottom_right: elliptical(800., 1000.),
            bottom_left: elliptical(100., 500.),
        },
        BorderRadius {
            top_left: circular(16.),
            top_right: circular(16.),
            ..zero
        },
    ];
    compact.get(index).copied()
}

fn fixture(index: usize, capture_full_view: bool) -> Widget {
    if let Some(corners) = compact_corners(index) {
        let shape = shape(120., 300., 4., corners);
        return if capture_full_view {
            RepaintBoundary::new(Center::new(shape)).into()
        } else {
            RepaintBoundary::new(shape).into()
        };
    }
    let wide = shape(
        1e5,
        500.,
        1.,
        BorderRadius {
            top_right: Radius::circular(100.),
            bottom_right: Radius::circular(30.),
            ..BorderRadius::ZERO
        },
    );
    let child = Center::new(Padding::all(50., wide));
    let overflow = OverflowBox::new(child)
        .max_width(f32::INFINITY)
        .max_height(f32::INFINITY)
        .alignment(Alignment::TOP_RIGHT);
    RepaintBoundary::new(ClipRect::new(overflow)).into()
}

fn sampled_alpha(path: &Path, x: usize, y: usize) -> u8 {
    const GRID: usize = 16;
    let mut occupied = 0;
    for dy in 0..GRID {
        for dx in 0..GRID {
            occupied += usize::from(path.contains(
                Offset::new(
                    x as f32 + (dx as f32 + 0.5) / GRID as f32,
                    y as f32 + (dy as f32 + 0.5) / GRID as f32,
                ),
                FillRule::NonZero,
            ));
        }
    }
    ((255 * occupied + GRID * GRID / 2) / (GRID * GRID)) as u8
}

#[test]
fn rounded_superellipse_border_raster_preserves_fills_and_stroke_placement() {
    compare_raster(
        include_bytes!(
            "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/superellipse-border-rgba.zlib"
        ),
        1.,
        0..7,
    );
}

#[test]
fn original_compact_superellipse_goldens_match_the_full_3x_view() {
    compare_raster(
        include_bytes!(
            "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/superellipse-border-original-dpr3-rgba.zlib"
        ),
        3.,
        0..6,
    );
}

#[test]
fn wide_clipped_outline_and_fill_keep_the_true_superellipse_path_at_3x() {
    compare_raster(
        include_bytes!(
            "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/superellipse-wide-path-dpr3-rgba.zlib"
        ),
        3.,
        6..7,
    );
}

fn archived_frame_at(mut archive: &[u8], index: usize) -> (u32, u32, Vec<u8>) {
    for _ in 0..index {
        let length = u32::from_le_bytes(archive[8..12].try_into().unwrap()) as usize;
        archive = &archive[12 + length..];
    }
    let uint = |offset| u32::from_le_bytes(archive[offset..offset + 4].try_into().unwrap());
    let (width, height, length) = (uint(0), uint(4), uint(8) as usize);
    let pixels = miniz_oxide::inflate::decompress_to_vec_zlib(&archive[12..12 + length]).unwrap();
    (width, height, pixels)
}

fn check_wide_original_difference(width: u32, height: u32, actual: &[u8], true_path: &[u8]) {
    let (original_width, original_height, original) = archived_frame_at(
        include_bytes!(
            "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/superellipse-border-original-dpr3-rgba.zlib"
        ),
        6,
    );
    assert_eq!((width, height), (original_width, original_height));
    assert_eq!(actual.len(), original.len());
    let pixel = |bytes: &[u8], x, y| {
        let start = (y * width as usize + x) * 4;
        <[u8; 4]>::try_from(&bytes[start..start + 4]).unwrap()
    };
    // Positive controls: the clear exterior, solid stroke, and body fill
    // occur at the same physical coordinates in the original and both
    // true-path captures.
    for (x, y, rgba) in [
        (1000, 149, [0, 0, 0, 0]),
        (1000, 151, [255, 0, 0, 255]),
        (1000, 300, [120, 120, 120, 255]),
    ] {
        assert_eq!(pixel(&original, x, y), rgba);
        assert_eq!(pixel(true_path, x, y), rgba);
        assert_eq!(pixel(actual, x, y), rgba);
    }
    // The direct shape in the pinned original falls back to rounded-rect
    // fill at this aspect ratio. Its extra gray fringe is outside the
    // superellipse path even when the pinned engine draws that path itself.
    assert_eq!(pixel(&original, 1964, 153), [120, 120, 120, 255]);
    assert_eq!(pixel(true_path, 1964, 153), [0, 0, 0, 0]);
    assert_eq!(pixel(actual, 1964, 153), [0, 0, 0, 0]);
}

fn compare_raster(mut archive: &[u8], pixel_ratio: f32, cases: std::ops::Range<usize>) {
    let capture_full_view = pixel_ratio == 3.;
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for rounded superellipse readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let mut tree = WidgetTree::new();
    let boundary = tree.mount(fixture(0, capture_full_view)).unwrap();
    let mut failures = Vec::new();
    let names = [
        "zero",
        "circular",
        "elliptical",
        "uniform clamp",
        "asymmetric clamp",
        "sharp pair",
        "wide clip",
    ];
    let original_compact_goldens = cases.end == 6;
    for index in cases {
        let name = names[index];
        let uint = |i| u32::from_le_bytes(archive[i..i + 4].try_into().unwrap());
        let (width, height, length) = (uint(0), uint(4), uint(8) as usize);
        let (frames, rest) = archive[12..].split_at(length);
        archive = rest;
        let expected = miniz_oxide::inflate::decompress_to_vec_zlib(frames).unwrap();
        let size = Size::new(width as f32 / pixel_ratio, height as f32 / pixel_ratio);
        if capture_full_view {
            assert_eq!(size, Size::new(800., 600.), "{name}");
        }
        tree.update(boundary, fixture(index, capture_full_view))
            .unwrap();
        tree.layout(Constraints::tight(size)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let scene = tree
            .record_repaint_boundary_for_image(boundary, f64::from(pixel_ratio))
            .unwrap();
        let actual = renderer.capture_layer_image(&scene).unwrap();
        assert_eq!((actual.width, actual.height), (width, height));
        assert_eq!(actual.rgba8.len(), expected.len());
        if capture_full_view && index == 6 {
            check_wide_original_difference(width, height, &actual.rgba8, &expected);
        }
        let analytic = compact_corners(index).map(|radii| {
            RoundedSuperellipseBorder::new(BorderSide::solid(Color::WHITE, 4.), radii).outer_path(
                Rect::from_origin_size(Offset::ZERO, Size::new(width as f32, height as f32)),
            )
        });
        let width = width as usize;
        let height = height as usize;
        let pixel = |x: usize, y: usize| &expected[(y * width + x) * 4..(y * width + x) * 4 + 4];
        let mut stable = 0;
        let mut covered = 0;
        let mut wrong = 0;
        let mut alpha_delta = 0usize;
        let mut first = None;
        for (i, got) in actual.rgba8.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i % width, i / width);
            let wanted = pixel(x, y);
            alpha_delta += usize::from(wanted[3].abs_diff(got[3]));
            covered += usize::from(wanted[3] >= 128);
            if got == wanted {
                stable += 1;
                continue;
            }
            if matches!(
                wanted,
                [0, 0, 0, 0] | [120, 120, 120, 255] | [255, 0, 0, 255]
            ) && (y.saturating_sub(1)..=(y + 1).min(height - 1)).all(|yy| {
                (x.saturating_sub(1)..=(x + 1).min(width - 1)).all(|xx| pixel(xx, yy) == wanted)
            }) {
                stable += 1;
                if !got.iter().zip(wanted).all(|(&a, &b)| a.abs_diff(b) <= 1) {
                    let surface = x == 0 || y == 0 || x + 1 == width || y + 1 == height;
                    // At the physical clip edge, the two AA filters can
                    // choose different alphas for the same red shape. Only
                    // accept the difference if it still covers the sampled
                    // outer path area and preserves the stroke color.
                    let area = (!capture_full_view && surface && wanted == [255, 0, 0, 255])
                        .then(|| analytic.as_ref().map(|path| sampled_alpha(path, x, y)))
                        .flatten();
                    let alpha_agrees = area.is_some_and(|alpha| alpha.abs_diff(got[3]) <= 30);
                    let red = got[..3]
                        .iter()
                        .zip([255, 0, 0])
                        .all(|(&a, b)| a.abs_diff(b) <= 1);
                    if !alpha_agrees || !red {
                        wrong += 1;
                        first.get_or_insert((x, y, wanted.to_vec(), got.to_vec(), area));
                    }
                }
            }
        }
        assert!(
            stable > width * height / 2,
            "{name}: only {stable} exact or stable pixels"
        );
        // Whole-view captures include large empty margins. Normalize
        // their aggregate error to actual ink, not the larger surface.
        let alpha_budget = if capture_full_view {
            covered / 2
        } else {
            width * height / 2
        };
        assert!(covered > 0, "{name}: the reference must paint ink");
        if wrong != 0 || alpha_delta > alpha_budget {
            failures.push((name, wrong, first, alpha_delta, alpha_budget));
        }
    }
    if original_compact_goldens {
        // The final original uses Skia's rounded-rectangle fill fallback,
        // not a true superellipse. Keep its PNG data for comparison but
        // compare the wide wgpu scene against the authored Dart Path case.
        assert_eq!(u32::from_le_bytes(archive[..4].try_into().unwrap()), 2400);
        assert_eq!(u32::from_le_bytes(archive[4..8].try_into().unwrap()), 1800);
        let len = u32::from_le_bytes(archive[8..12].try_into().unwrap()) as usize;
        assert_eq!(archive.len(), 12 + len);
    } else {
        assert!(archive.is_empty());
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
