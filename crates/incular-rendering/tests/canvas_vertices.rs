use incular_core::{Color, Offset};
use incular_rendering::{Canvas, VertexMode, Vertices, VerticesError};

#[test]
fn invalid_inputs_and_incomplete_meshes_cannot_record_draws() {
    let p = [Offset::ZERO, Offset::new(8., 0.), Offset::new(0., 8.)];
    assert_eq!(
        Vertices::new(VertexMode::Triangles, &p, Some(&[0, 1, 3])).unwrap_err(),
        VerticesError::IndexOutOfRange
    );
    assert_eq!(
        Vertices::new(
            VertexMode::TriangleStrip,
            &[Offset::new(f32::NAN, 0.)],
            None
        )
        .unwrap_err(),
        VerticesError::NonFinitePosition
    );
    for mode in [
        VertexMode::Triangles,
        VertexMode::TriangleStrip,
        VertexMode::TriangleFan,
    ] {
        let geometry = Vertices::new(mode, &p[..2], None).unwrap();
        let mut canvas = Canvas::default();
        canvas.draw_solid_vertices(&geometry, Color::WHITE);
        assert!(canvas.finish().is_empty());
    }
}

#[test]
fn indexed_strips_keep_input_order_and_flip_the_alternating_winding() {
    let p = [
        Offset::ZERO,
        Offset::new(8., 0.),
        Offset::new(0., 8.),
        Offset::new(8., 8.),
    ];
    let mesh = Vertices::new(VertexMode::TriangleStrip, &p, Some(&[3, 2, 1, 0])).unwrap();
    assert_eq!(mesh.triangle_indices(), [3, 2, 1, 1, 2, 0]);
    assert_eq!(mesh.clone(), mesh);
    let incomplete = Vertices::new(VertexMode::Triangles, &p, None).unwrap();
    assert_eq!(incomplete.triangle_indices(), [0, 1, 2]);
    let explicit_empty = Vertices::new(VertexMode::Triangles, &p, Some(&[])).unwrap();
    assert_eq!(
        explicit_empty.triangle_indices(),
        incomplete.triangle_indices()
    );
}
