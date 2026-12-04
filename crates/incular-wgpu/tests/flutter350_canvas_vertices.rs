#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_core::{Color, Offset, Rect, Size, Transform};
use incular_rendering::{Canvas, LayerTree, VertexMode, Vertices};
use incular_wgpu::WgpuRenderer;

const SIZE: Size = Size {
    width: 16.,
    height: 16.,
};

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("Unable to create headless renderer: {error}");
            None
        }
        Err(error) => panic!("Required headless renderer: {error}"),
    }
}

fn capture(renderer: &mut WgpuRenderer, vertices: &Vertices, color: Color) -> Vec<u8> {
    let region = Rect::from_origin_size(Offset::ZERO, SIZE);
    let mut canvas = Canvas::default();
    canvas.draw_solid_vertices(vertices, color);
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let child = tree.create_picture(canvas.finish(), region);
    tree.set_children(root, vec![child]);
    tree.set_root(root);
    renderer
        .capture_layer_image(
            &tree
                .record_offset_layer_for_image(root, region, 1.)
                .unwrap(),
        )
        .unwrap()
        .rgba8
}

#[test]
fn solid_vertex_topologies_match_flutter_without_a_shared_edge_seam() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let [a, b, c, d] = [
        Offset::new(2., 2.),
        Offset::new(13., 2.),
        Offset::new(13., 13.),
        Offset::new(2., 13.),
    ];
    let pinned = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/canvas-vertices/vertices.rgba"
    );
    const FRAME: usize = 16 * 16 * 4;
    let color = Color::rgba(128, 64, 32, 128);
    for (frame, vertices) in [
        (
            0,
            Vertices::new(
                VertexMode::Triangles,
                &[a, b, c, d],
                Some(&[0, 1, 2, 0, 2, 3]),
            )
            .unwrap(),
        ),
        (
            2,
            Vertices::new(VertexMode::TriangleStrip, &[a, b, d, c], None).unwrap(),
        ),
        (
            3,
            Vertices::new(VertexMode::TriangleFan, &[a, b, c, d], None).unwrap(),
        ),
    ] {
        let expected = &pinned[frame * FRAME..(frame + 1) * FRAME];
        let actual = capture(&mut renderer, &vertices, color);
        assert_eq!(actual.len(), expected.len());
        assert_eq!(
            actual
                .chunks_exact(4)
                .zip(expected.chunks_exact(4))
                .enumerate()
                .find(|(_, (actual, expected))| actual != expected),
            None,
            "mesh frame {frame}: first mismatched pixel"
        );
    }
}

#[test]
fn true_triangle_overlap_blends_twice_and_a_repeat_reuses_the_mesh() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let positions = [
        Offset::new(2., 2.),
        Offset::new(13., 2.),
        Offset::new(13., 13.),
    ];
    let vertices =
        Vertices::new(VertexMode::Triangles, &positions, Some(&[0, 1, 2, 0, 1, 2])).unwrap();
    let color = Color::rgba(255, 0, 0, 128);
    let pinned = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/canvas-vertices/vertices.rgba"
    );
    const FRAME: usize = 16 * 16 * 4;
    let first = capture(&mut renderer, &vertices, color);
    let empty_indices = Vertices::new(VertexMode::Triangles, &positions, Some(&[])).unwrap();
    for (i, actual) in [
        (7, first.clone()),
        (8, capture(&mut renderer, &empty_indices, color)),
    ] {
        let expected = &pinned[i * FRAME..(i + 1) * FRAME];
        assert_eq!(
            actual
                .chunks_exact(4)
                .zip(expected.chunks_exact(4))
                .enumerate()
                .find(|(_, (a, b))| a != b),
            None,
            "mesh frame {i}: first mismatched pixel"
        );
    }
    assert_eq!(&first[..4], [0, 0, 0, 0]);
    let uploads = renderer.counters().path_gpu_uploads;
    assert_eq!(first, capture(&mut renderer, &vertices.clone(), color));
    assert_eq!(renderer.counters().path_gpu_uploads, uploads);
}

#[test]
fn premultiplied_vertex_colors_match_flutter_before_layer_opacity() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let [a, b, c, d] = [
        Offset::new(2., 2.),
        Offset::new(13., 2.),
        Offset::new(13., 13.),
        Offset::new(2., 13.),
    ];
    let colors = [
        Color::rgba(255, 0, 0, 255),
        Color::rgba(0, 255, 0, 255),
        Color::rgba(0, 0, 255, 255),
        Color::rgba(255, 255, 255, 128),
    ];
    let grid = Vertices::new(
        VertexMode::Triangles,
        &[a, b, c, d],
        Some(&[0, 1, 2, 0, 2, 3]),
    )
    .unwrap()
    .with_colors(&colors)
    .unwrap();
    let tri = Vertices::new(VertexMode::Triangles, &[a, b, c], None)
        .unwrap()
        .with_colors(&colors[..3])
        .unwrap();
    let pinned = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/canvas-vertices/vertices.rgba"
    );
    const FRAME: usize = 16 * 16 * 4;
    let overlap = Vertices::new(VertexMode::Triangles, &[a, b, c, a, b, c], None)
        .unwrap()
        .with_colors(&[
            colors[0], colors[0], colors[0], colors[2], colors[2], colors[2],
        ])
        .unwrap();
    for (case, mesh) in [(1, grid), (9, tri), (10, overlap)] {
        let region = Rect::from_origin_size(Offset::ZERO, SIZE);
        let mut canvas = Canvas::default();
        canvas.draw_colored_vertices(&mesh, 0.5).unwrap();
        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        let child = tree.create_picture(canvas.finish(), region);
        tree.set_children(root, vec![child]);
        tree.set_root(root);
        let actual = renderer
            .capture_layer_image(
                &tree
                    .record_offset_layer_for_image(root, region, 1.)
                    .unwrap(),
            )
            .unwrap()
            .rgba8;
        if let Ok(output) = std::env::var("INCULAR_VERTEX_CAPTURE_DIR") {
            std::fs::write(
                std::path::Path::new(&output).join(format!("native-{case}.rgba")),
                &actual,
            )
            .unwrap();
        }
        let expected = &pinned[case * FRAME..(case + 1) * FRAME];
        assert_eq!(actual.len(), expected.len());
        let differences: Vec<_> = actual
            .chunks_exact(4)
            .zip(expected.chunks_exact(4))
            .enumerate()
            .filter(|(_, (actual, expected))| actual != expected)
            .collect();
        assert!(
            differences.is_empty(),
            "mesh frame {case}: {} differences, first {:?}",
            differences.len(),
            differences.first()
        );
    }
}
