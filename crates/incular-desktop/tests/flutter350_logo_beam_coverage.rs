//! Isolated marks from Flutter's 800 × 600 logo golden, rendered through Vulkan.
#![cfg(target_os = "linux")]

use std::{path::PathBuf, sync::Arc};

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Canvas, FillRule, LayerTree, PathBuilder};
use incular_wgpu::WgpuRenderer;

const BEAMS: [(&str, [(f32, f32); 4]); 3] = [
    (
        "upper",
        [(37.7, 128.9), (9.8, 101.), (100.4, 10.4), (156.2, 10.4)],
    ),
    (
        "middle",
        [(156.2, 94.), (100.4, 94.), (78.5, 115.9), (106.4, 143.8)],
    ),
    (
        "lower",
        [
            (79.5, 170.7),
            (100.4, 191.6),
            (156.2, 191.6),
            (107.4, 142.8),
        ],
    ),
];

#[test]
fn isolated_beams_resolve_their_outer_edge_coverage() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(_) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => return,
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    };
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(800., 600.));
    let reference = std::env::var_os("INCULAR_LOGO_BEAM_REFERENCE").map(PathBuf::from);
    let output = std::env::var_os("INCULAR_LOGO_BEAM_OUTPUT").map(PathBuf::from);
    let strict_full = std::env::var_os("INCULAR_LOGO_BEAM_STRICT_FULL").is_some();
    let mut regular_row_errors = 0;
    let mut mismatch_total = 0;
    for (phase, phase_x, phase_y) in [("origin", 0., 0.), ("shifted", 0.375, 0.125)] {
        let transform = Transform::translation(Offset::new(100. + phase_x, phase_y))
            .then(Transform::scale_non_uniform(600. / 202., 600. / 202.))
            .then(Transform::translation(Offset::new(18., 0.)));
        for (name, [(x, y), points @ ..]) in BEAMS {
            let mut path = PathBuilder::default();
            path.move_to(Offset::new(x, y));
            for (x, y) in points {
                path.line_to(Offset::new(x, y));
            }
            path.close();
            let mut canvas = Canvas::default();
            canvas.save_transform(transform);
            canvas.fill_path(Arc::new(path.build()), Color::WHITE, FillRule::NonZero);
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
            let alpha: Vec<u8> = image
                .rgba8
                .as_chunks::<4>()
                .0
                .iter()
                .map(|pixel| pixel[3])
                .collect();
            assert_eq!(alpha[0], 0);
            assert!(alpha.contains(&255));
            assert!(alpha.iter().any(|a| *a > 0 && *a < 255));
            let (sx, sy, pinned) = match (phase, name) {
                ("origin", "upper") => (285, 197, 207),
                ("origin", "middle") => (404, 326, 161),
                ("origin", "lower") => (396, 500, 207),
                ("shifted", "upper") => (222, 339, 186),
                ("shifted", "middle") => (448, 405, 216),
                ("shifted", "lower") => (408, 525, 186),
                _ => unreachable!(),
            };
            assert_eq!(alpha[sy * 800 + sx], pinned, "{phase} {name} edge coverage");

            let file = format!("logo-beam-{phase}-{name}.alpha8");
            if let Some(output) = &output {
                std::fs::write(output.join(&file), &alpha).unwrap();
            }
            if let Some(reference) = &reference {
                let expected = std::fs::read(reference.join(&file)).unwrap();
                assert_eq!(expected.len(), alpha.len());
                let (mut different, mut max_delta, mut support) = (0, 0, 0);
                let vertices_y = [y, points[0].1, points[1].1, points[2].1].map(|coord| {
                    let physical = f64::from(coord) * (600. / 202.) + f64::from(phase_y);
                    (physical * 4. + 0.5).floor() * 0.25
                });
                for (index, (&a, &b)) in alpha.iter().zip(&expected).enumerate() {
                    let delta = a.abs_diff(b);
                    different += usize::from(delta != 0);
                    let row = (index / 800) as f64;
                    if delta != 0 && !vertices_y.iter().any(|y| (row..=row + 1.).contains(y)) {
                        regular_row_errors += 1;
                    }
                    support += usize::from((a == 0) != (b == 0));
                    max_delta = max_delta.max(delta);
                }
                println!(
                    "{phase} {name}: different={different}, support={support}, max={max_delta}"
                );
                mismatch_total += different;
            }
        }
    }
    assert_eq!(
        regular_row_errors, 0,
        "exact Flutter beam coverage away from rows touching a vertex"
    );
    if strict_full {
        assert!(
            reference.is_some(),
            "set INCULAR_LOGO_BEAM_REFERENCE for the full masks"
        );
        assert_eq!(
            mismatch_total, 0,
            "exact Flutter beam masks including vertex rows"
        );
    }
}
