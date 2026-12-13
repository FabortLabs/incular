#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Canvas, ClipOp, LayerTree};
use incular_wgpu::WgpuRenderer;

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

#[test]
fn difference_clips_keep_the_outside_draws_and_restore_the_parent() {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("Unable to create headless renderer: {error}");
            return;
        }
        Err(error) => panic!("Required headless renderer: {error}"),
    };
    let pinned = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/canvas-clip-difference/difference.rgba"
    );
    assert_eq!(pinned.len(), 12 * 16 * 16 * 4);
    let region = rect(0., 0., 16., 16.);
    let fill = |canvas: &mut Canvas, color| canvas.rect(rect(-100., -100., 200., 200.), color);
    let mut failures = Vec::new();
    for (case, expected) in pinned.as_chunks::<{ 16 * 16 * 4 }>().0.iter().enumerate() {
        let mut canvas = Canvas::default();
        if case == 4 || case == 5 {
            canvas.save_clip_rect(rect(1., 1., 14., 14.), ClipOp::Intersect, true);
        }
        if case == 3 || case == 7 {
            canvas.save_transform(
                Transform::translation(Offset::new(8., 8.)).then(Transform::rotation(0.37)),
            );
        }
        let hole = match case {
            0 => rect(4., 4., 8., 8.),
            3 | 7 => rect(-4., -3., 8., 6.),
            6 => rect(20., 20., 4., 5.),
            8 => rect(-1., -1., 18., 18.),
            9 => rect(4., 4., 0., 8.),
            10 => rect(-1.5, -1.25, 13., 12.75),
            11 => rect(4.09375, 4.09375, 7., 7.),
            _ => rect(4.25, 4.75, 7.5, 6.5),
        };
        canvas.save_clip_rect(hole, ClipOp::Difference, case != 1 && case != 7);
        if case == 5 {
            canvas.save_clip_rect(rect(7.125, 6.25, 7.375, 6.5), ClipOp::Difference, true);
        }
        if case == 2 {
            fill(&mut canvas, Color::rgba(255, 0, 0, 255));
        }
        fill(&mut canvas, Color::WHITE);
        if case == 5 {
            canvas.restore();
        }
        canvas.restore();
        if case == 3 || case == 7 {
            canvas.restore();
        }
        if case == 4 {
            canvas.rect(rect(6., 6., 2., 2.), Color::rgba(0, 0, 255, 255));
        }
        if case == 4 || case == 5 {
            canvas.restore();
        }
        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        let picture = tree.create_picture(canvas.finish(), region);
        tree.set_children(root, vec![picture]);
        tree.set_root(root);
        let frame = renderer
            .capture_layer_image(
                &tree
                    .record_offset_layer_for_image(root, region, 1.)
                    .unwrap(),
            )
            .unwrap();
        assert_eq!(frame.rgba8.len(), expected.len(), "frame {case}");
        let differences = frame
            .rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .zip(expected.as_chunks::<4>().0.iter())
            .enumerate()
            .filter(|(_, (actual, expected))| actual != expected)
            .collect::<Vec<_>>();
        if !differences.is_empty() {
            failures.push(format!(
                "case {case}: {} discrepancies: {:?}",
                differences.len(),
                &differences[..differences.len().min(10)]
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
