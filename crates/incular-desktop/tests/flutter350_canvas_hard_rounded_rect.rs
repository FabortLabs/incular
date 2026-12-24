#![cfg(target_os = "linux")]

use std::sync::Arc;

use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Canvas, CornerRadii, FillRule, Paint, Path, RRect};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{CustomPaint, RepaintBoundary, internal::WidgetTree};

const PINNED: &[u8; 6 * 4096 + 2 * 16384] = include_bytes!(
    "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/flutter_canvas_hard_rounded_rects.alpha8"
);

#[test]
fn hard_rounded_rects_and_conic_paths_match_pinned_corners() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for hard rounded-rectangle readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let mut remaining = PINNED.as_slice();
    let mut differences = Vec::new();
    for (name, dpr, scale_x, scale_y, radii) in [
        ("uniform", 1., 1., 1., [6.75; 4]),
        ("asymmetric", 1., 1., 1., [0., 10., 5.25, 2.5]),
        ("nonuniform-scale", 1., 1.125, 0.875, [0., 10., 5.25, 2.5]),
        ("asymmetric-2x", 2., 1., 1., [0., 10., 5.25, 2.5]),
        ("rotation", 1., 1., 1., [0., 10., 5.25, 2.5]),
        ("shear", 1., 1., 1., [0., 10., 5.25, 2.5]),
        ("reflection", 1., -1., 1., [0., 10., 5.25, 2.5]),
        ("rotation-2x", 2., 1., 1., [0., 10., 5.25, 2.5]),
    ] {
        let size = Size::new(64., 64.);
        let rect = Rect::from_origin_size(Offset::ZERO, Size::new(35.25, 31.5));
        let [top_left, top_right, bottom_right, bottom_left] = radii;
        let rrect = RRect::new(
            rect,
            CornerRadii {
                top_left,
                top_right,
                bottom_right,
                bottom_left,
            },
        );
        let physical = (64. * dpr) as usize;
        let (mask, rest) = remaining.split_at(physical * physical);
        remaining = rest;
        for as_path in [false, true] {
            let mut canvas = Canvas::default();
            let (x, y, angle, shear) = match name {
                "rotation" => (24.25, 17.625, 17_f32, 0.),
                "shear" => (24.25, 17.625, 0., -0.375),
                "reflection" => (51.25, 12.625, 0., 0.),
                "rotation-2x" => (18.25, 17.625, -17., 0.),
                _ => (7.25, 8.625, 0., 0.),
            };
            canvas.save_transform(
                Transform::translation(Offset::new(x, y))
                    .then(Transform::rotation(angle.to_radians()))
                    .then(Transform::from_coefficients([1., 0., shear, 1., 0., 0.]))
                    .then(Transform::scale_non_uniform(scale_x, scale_y)),
            );
            let paint = Paint::new()
                .color(Color::rgba(19, 157, 225, 255))
                .anti_alias(false);
            if as_path {
                let path = Path::elliptical_rounded_rect(rect, radii.map(|r| [r, r]));
                canvas.draw_path(Arc::new(path), &paint, FillRule::NonZero);
            } else {
                canvas.draw_rrect(rrect, &paint);
            }
            canvas.restore();
            let mut tree = WidgetTree::new();
            let node = tree
                .mount(RepaintBoundary::new(CustomPaint::new(size, canvas.finish())).into())
                .unwrap();
            tree.layout(Constraints::tight(size)).unwrap();
            let _ = tree.paint();
            let layer = tree.record_repaint_boundary_for_image(node, dpr).unwrap();
            let tessellations = renderer.counters().path_fill_tessellations;
            let image = renderer.capture_layer_image(&layer).unwrap();
            assert_eq!(
                renderer.counters().path_fill_tessellations,
                tessellations,
                "hard rounded rect {name} should reuse the scan"
            );
            assert_eq!(
                (image.width, image.height),
                (physical as u32, physical as u32)
            );
            let mismatches = image
                .rgba8
                .as_chunks::<4>()
                .0
                .iter()
                .zip(mask)
                .enumerate()
                .filter_map(|(i, (actual, &alpha))| {
                    let expected = if alpha == 0 {
                        [0; 4]
                    } else {
                        [19, 157, 225, 255]
                    };
                    (*actual != expected).then_some((i % physical, i / physical, actual[3], alpha))
                })
                .collect::<Vec<_>>();
            if !mismatches.is_empty() {
                differences.push((name, as_path, mismatches.len(), mismatches[0]));
            }
        }
    }
    assert!(remaining.is_empty());
    assert!(differences.is_empty(), "{differences:?}");
}
