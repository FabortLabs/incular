#![cfg(target_os = "linux")]

use std::sync::Arc;

use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Canvas, ClipOp, FillRule, Paint, Path};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{CustomPaint, RepaintBoundary, internal::WidgetTree};

const PINNED: &[u8; 5 * 4096 + 16384] = include_bytes!(
    "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/flutter_canvas_hard_ovals.alpha8"
);
const INK: Color = Color::rgba(19, 157, 225, 255);

#[test]
fn hard_ovals_and_oval_paths_match_pinned_device_masks() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for Canvas hard oval readback: {error}");
            return;
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    };
    let mut remaining = PINNED.as_slice();
    let mut differences = Vec::new();
    for (name, scale, width, height, angle, shear) in [
        ("axis", 1., 26.5, 19., 0_f32, 0.),
        ("circle", 1., 25.5, 25.5, 0., 0.),
        ("rotation", 1., 26.5, 19., 17., 0.),
        ("shear", 1., 26.5, 19., 0., -0.375),
        ("rotation-2x", 2., 26.5, 19., -17., 0.),
        ("clipped", 1., 26.5, 19., 17., 0.),
    ] {
        let size = Size::new(64., 64.);
        let physical = (64. * scale) as usize;
        let (mask, rest) = remaining.split_at(physical * physical);
        remaining = rest;
        for as_path in [false, true] {
            let mut canvas = Canvas::default();
            if name == "clipped" {
                canvas.save_clip_rect(
                    Rect::from_origin_size(Offset::new(33., 23.), Size::new(8., 16.)),
                    ClipOp::Intersect,
                    false,
                );
            }
            canvas.save_transform(
                Transform::translation(Offset::new(32.25, 31.625))
                    .then(Transform::rotation(angle.to_radians()))
                    .then(Transform::from_coefficients([1., 0., shear, 1., 0., 0.])),
            );
            let rect = Rect::from_origin_size(
                Offset::new(-width * 0.5, -height * 0.5),
                Size::new(width, height),
            );
            let paint = Paint::new().color(INK).anti_alias(false);
            if as_path {
                let mut path = Path::builder();
                path.add_oval(rect);
                canvas.draw_path(Arc::new(path.build()), &paint, FillRule::NonZero);
            } else {
                canvas.draw_oval(rect, &paint);
            }
            canvas.restore();
            if name == "clipped" {
                canvas.restore();
            }
            let mut tree = WidgetTree::new();
            let node = tree
                .mount(RepaintBoundary::new(CustomPaint::new(size, canvas.finish())).into())
                .unwrap();
            tree.layout(Constraints::tight(size)).unwrap();
            let _ = tree.paint();
            let layer = tree.record_repaint_boundary_for_image(node, scale).unwrap();
            let tessellations = renderer.counters().path_fill_tessellations;
            let image = renderer.capture_layer_image(&layer).unwrap();
            assert_eq!(
                renderer.counters().path_fill_tessellations,
                tessellations,
                "hard oval {name} should reuse the scan"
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
                .filter_map(|(index, (actual, &expected))| {
                    let pixel = if expected == 0 {
                        [0; 4]
                    } else {
                        [19, 157, 225, 255]
                    };
                    (*actual != pixel).then_some((
                        index % physical,
                        index / physical,
                        actual[3],
                        expected,
                    ))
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
