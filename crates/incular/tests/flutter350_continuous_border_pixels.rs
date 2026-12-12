#![cfg(all(feature = "vulkan", target_os = "linux"))]

use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_rendering::{FillRule, Path};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    BorderRadius, BorderSide, ContinuousRectangleBorder, DecoratedShapeBox, Radius,
    RepaintBoundary, ShapeBorder, ShapeDecoration, SizedBox, Widget, internal::WidgetTree,
};

const WIDTH: usize = 800;
const HEIGHT: usize = 600;

fn fixtures() -> [(&'static str, u32, BorderRadius); 7] {
    let zero = BorderRadius::ZERO;
    let top_left = Radius::elliptical(100., 200.);
    let top_right = Radius::circular(350.);
    let bottom_left = Radius::elliptical(2000., 100.);
    let bottom_right = Radius::circular(700.);
    [
        ("even", 0xff2979ff, BorderRadius::all(Radius::circular(28.))),
        (
            "mixed",
            0xffc8e6c9,
            BorderRadius {
                top_left,
                top_right,
                bottom_left,
                bottom_right,
            },
        ),
        ("top-left", 0xffa5d6a7, BorderRadius { top_left, ..zero }),
        ("top-right", 0xff81c784, BorderRadius { top_right, ..zero }),
        (
            "bottom-left",
            0xff66bb6a,
            BorderRadius {
                bottom_left,
                ..zero
            },
        ),
        (
            "bottom-right",
            0xff4caf50,
            BorderRadius {
                bottom_right,
                ..zero
            },
        ),
        (
            "large",
            0xffff1744,
            BorderRadius::all(Radius::circular(50.)),
        ),
    ]
}

fn scene(argb: u32, radii: BorderRadius) -> Widget {
    let shape = ContinuousRectangleBorder::new(BorderSide::NONE, radii);
    let decoration = ShapeDecoration::new(shape).color(Color::from_argb32(argb));
    RepaintBoundary::new(DecoratedShapeBox::new(decoration, SizedBox::expand())).into()
}

fn stable_coverage(alpha: &[u8], x: usize, y: usize) -> Option<u8> {
    let expected = alpha[y * WIDTH + x];
    if expected != 0 && expected != 255 {
        return None;
    }
    let uniform = (y.saturating_sub(2)..=(y + 2).min(HEIGHT - 1)).all(|yy| {
        (x.saturating_sub(2)..=(x + 2).min(WIDTH - 1)).all(|xx| alpha[yy * WIDTH + xx] == expected)
    });
    uniform.then_some(expected)
}

fn pixel_area_coverage(path: &Path, x: usize, y: usize) -> u8 {
    const SUBDIVISIONS: usize = 16;
    let mut occupied = 0;
    for sy in 0..SUBDIVISIONS {
        for sx in 0..SUBDIVISIONS {
            let point = Offset::new(
                x as f32 + (sx as f32 + 0.5) / SUBDIVISIONS as f32,
                y as f32 + (sy as f32 + 0.5) / SUBDIVISIONS as f32,
            );
            occupied += usize::from(path.contains(point, FillRule::NonZero));
        }
    }
    ((occupied * 255 + SUBDIVISIONS * SUBDIVISIONS / 2) / (SUBDIVISIONS * SUBDIVISIONS)) as u8
}

#[test]
fn seven_continuous_border_fills_match_the_pinned_flutter_raster() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for continuous border readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let mut archive = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/continuous-border-alpha.zlib"
    ).as_slice();
    let mut tree = WidgetTree::new();
    let boundary = tree.mount(scene(0xff2979ff, BorderRadius::ZERO)).unwrap();
    let bounds = Constraints::tight(Size::new(WIDTH as f32, HEIGHT as f32));
    let mut failures = Vec::new();
    for (name, argb, radii) in fixtures() {
        let len = u32::from_le_bytes(archive[..4].try_into().unwrap()) as usize;
        let (compressed, rest) = archive[4..].split_at(len);
        archive = rest;
        let expected = miniz_oxide::inflate::decompress_to_vec_zlib(compressed).unwrap();
        assert_eq!(expected.len(), WIDTH * HEIGHT, "{name}");
        tree.update(boundary, scene(argb, radii)).unwrap();
        tree.layout(bounds).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let retained = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let readback = renderer.capture_layer_image(&retained).unwrap();
        assert_eq!(
            (readback.width, readback.height),
            (WIDTH as u32, HEIGHT as u32)
        );
        let [_, red, green, blue] = argb.to_be_bytes();
        let expected_color = [red, green, blue, 255];
        let analytic = ContinuousRectangleBorder::new(BorderSide::NONE, radii).outer_path(
            Rect::from_origin_size(Offset::ZERO, Size::new(WIDTH as f32, HEIGHT as f32)),
        );
        let mut stable = 0usize;
        let mut wrong = 0usize;
        let mut worst = None;
        let mut first = None;
        let mut alpha_error = 0usize;
        for (i, got) in readback.rgba8.chunks_exact(4).enumerate() {
            let x = i % WIDTH;
            let y = i / WIDTH;
            alpha_error += usize::from(expected[i].abs_diff(got[3]));
            if let Some(alpha) = stable_coverage(&expected, x, y) {
                stable += 1;
                let wanted = if alpha == 0 { [0; 4] } else { expected_color };
                let surface_edge = x == 0 || y == 0 || x + 1 == WIDTH || y + 1 == HEIGHT;
                if got != wanted {
                    // The two antialias kernels can disagree on the outer
                    // row or column. On that row only, corroborate the
                    // accepted native alpha with analytic pixel-area samples.
                    // A solid-colored pixel that is outside the fill fails.
                    let area_alpha = surface_edge.then(|| pixel_area_coverage(&analytic, x, y));
                    let geometry_gap = area_alpha.map(|area| area.abs_diff(got[3]));
                    let color_matches = got[3] < 64
                        || got[..3]
                            .iter()
                            .zip(expected_color)
                            .all(|(&component, reference)| component.abs_diff(reference) <= 2);
                    let acceptable_edge =
                        geometry_gap.is_some_and(|gap| gap <= 30) && color_matches;
                    if !acceptable_edge {
                        wrong += 1;
                        let gap = geometry_gap.unwrap_or_else(|| alpha.abs_diff(got[3]));
                        if worst.is_none_or(|(old, _, _, _, _)| gap > old) {
                            worst = Some((gap, x, y, area_alpha, got[3]));
                        }
                        first.get_or_insert((x, y, wanted, <[u8; 4]>::try_from(got).unwrap()));
                    }
                }
            }
        }
        assert!(stable > WIDTH * HEIGHT * 9 / 10, "{name}: {stable}");
        assert_eq!(readback.rgba8.len(), expected.len() * 4, "{name}");
        if name == "mixed" {
            // A reversed straight segment used to leave an opaque
            // four-pixel fringe in these unfilled points.
            for x in 454..=463 {
                let index = (HEIGHT - 1) * WIDTH + x;
                assert_eq!(expected[index], 0);
                let area = pixel_area_coverage(&analytic, x, HEIGHT - 1);
                let coverage = readback.rgba8[4 * index + 3];
                assert!(
                    area <= 24 && coverage <= 32 && coverage.abs_diff(area) <= 20,
                    "opaque seam at ({x}, {}): actual {coverage}, analytic {area}",
                    HEIGHT - 1,
                );
            }
        }
        // The overlapped contour uses the exterior-only fallback. Its
        // aggregate alpha budget is below 0.14% of one fully covered frame;
        // the ordinary outlines stay below 0.02%. The independent strict
        // interior and seam checks above cannot be traded for this budget.
        let alpha_budget = WIDTH * HEIGHT / if name == "mixed" { 3 } else { 20 };
        if wrong != 0 || alpha_error > alpha_budget {
            failures.push((name, wrong, worst, first, alpha_error));
        }
    }
    assert!(archive.is_empty(), "unexpected reference frame");
    assert!(failures.is_empty(), "{failures:#?}");
}
