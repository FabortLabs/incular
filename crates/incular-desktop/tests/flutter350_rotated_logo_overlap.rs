#![cfg(target_os = "linux")]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Canvas, FillRule, LayerTree, PathBuilder};
use incular_wgpu::WgpuRenderer;

#[test]
fn rotated_logo_overlap_rectangle_and_polygon_readbacks() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(_) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => return,
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let size = Size::new(800., 600.);
    let bounds = Rect::from_origin_size(Offset::ZERO, size);
    let rect = Rect::from_origin_size(Offset::new(59.8, 123.1), Size::new(39.4, 39.4));
    let medium = Color::rgba(41, 182, 246, 255);
    #[expect(
        clippy::approx_constant,
        reason = "the artwork's upstream coefficients are literal"
    )]
    let overlap = Transform::from_coefficients([0.7071, -0.7071, 0.7071, 0.7071, -77.697, 98.057]);
    let transform = Transform::translation(Offset::new(100., 0.))
        .then(Transform::scale_non_uniform(600. / 202., 600. / 202.))
        .then(Transform::translation(Offset::new(18., 0.)))
        .then(overlap);
    for mode in ["rect", "path"] {
        let mut canvas = Canvas::default();
        canvas.save_transform(transform);
        if mode == "rect" {
            canvas.rect(rect, medium);
        } else {
            let (left, top) = (rect.origin.x, rect.origin.y);
            let (right, bottom) = (left + rect.size.width, top + rect.size.height);
            let mut polygon = PathBuilder::default();
            polygon
                .move_to(Offset::new(left, top))
                .line_to(Offset::new(right, top))
                .line_to(Offset::new(right, bottom))
                .line_to(Offset::new(left, bottom))
                .close();
            canvas.fill_path(
                std::sync::Arc::new(polygon.build()),
                medium,
                FillRule::NonZero,
            );
        }
        canvas.restore();
        let mut layers = LayerTree::new();
        let root = layers.create_transform(Transform::IDENTITY);
        let picture = layers.create_picture(canvas.finish(), bounds);
        layers.set_root(root);
        layers.set_children(root, vec![picture]);
        let scene = layers
            .record_offset_layer_for_image(root, bounds, 1.)
            .unwrap();
        let image = renderer.capture_layer_image(&scene).unwrap();
        assert_eq!((image.width, image.height), (800, 600));
        assert_eq!(&image.rgba8[..4], [0; 4]);
        if let Some(path) = std::env::var_os("INCULAR_LOGO_OVERLAP_OUTPUT_DIR") {
            std::fs::write(
                std::path::Path::new(&path)
                    .join(format!("rotated-logo-overlap-{mode}-native.rgba")),
                &image.rgba8,
            )
            .unwrap();
        }
        let alpha = |x: usize, y: usize| image.rgba8[(y * 800 + x) * 4 + 3];
        assert_eq!(alpha(389, 360), 255);
        assert_eq!(alpha(369, 360), 0);
        if mode == "path" {
            for (y, left, right) in [(345, 385, 393), (360, 370, 408), (399, 331, 447)] {
                assert_eq!(alpha(right, y), 143, "pinned right edge at row {y}");
                // The opposite edge still differs by four alpha levels.
                let left_alpha = alpha(left, y);
                assert!(
                    left_alpha.abs_diff(108) <= 4,
                    "pinned left edge at row {y} is 108; got {left_alpha}"
                );
            }
            if let Some(path) = std::env::var_os("INCULAR_ROTATED_OVERLAP_REFERENCE_RGBA") {
                let reference = std::fs::read(path).unwrap();
                assert_eq!(reference.len(), image.rgba8.len());
                let (mut mismatches, mut worst) = (0, 0);
                for (reference, actual) in reference
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(image.rgba8.as_chunks::<4>().0.iter())
                {
                    let delta = reference[3].abs_diff(actual[3]);
                    mismatches += usize::from(delta != 0);
                    worst = worst.max(delta);
                }
                assert!(
                    mismatches <= 86 && worst <= 4,
                    "rotated overlap alpha: {mismatches} differing pixels, maximum {worst}"
                );
            }
        } else {
            // Exact continuous intersections of the device pixel and
            // the unquantized parallelogram, independent of the path policy.
            assert!(alpha(385, 345).abs_diff(119) <= 1);
            assert!(alpha(393, 345).abs_diff(157) <= 1);
        }
    }
}
