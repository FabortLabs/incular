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

#[test]
fn vertex_colors_require_one_value_per_position_and_an_explicit_draw() {
    let p = [Offset::ZERO, Offset::new(8., 0.), Offset::new(0., 8.)];
    let geometry = Vertices::new(VertexMode::Triangles, &p, None).unwrap();
    assert_eq!(
        geometry.with_colors(&[Color::WHITE]).unwrap_err(),
        VerticesError::ColorCountMismatch,
    );
    let mut canvas = Canvas::default();
    assert_eq!(
        canvas.draw_colored_vertices(&geometry, 0.5),
        Err(VerticesError::MissingColors),
    );
    assert!(canvas.finish().is_empty());
    let colors = [Color::WHITE, Color::TRANSPARENT, Color::BLACK];
    let colored = geometry.with_colors(&colors).unwrap();
    assert_eq!(colored.positions(), geometry.positions());
    assert_eq!(colored.triangle_indices(), geometry.triangle_indices());
    assert_eq!(colored.colors(), Some(colors.as_slice()));
}

#[test]
fn texture_coordinates_are_validated_and_do_not_move_the_mesh() {
    let positions = [Offset::ZERO, Offset::new(8., 0.), Offset::new(0., 8.)];
    let mesh = Vertices::new(VertexMode::Triangles, &positions, None)
        .unwrap()
        .with_colors(&[Color::WHITE, Color::BLACK, Color::TRANSPARENT])
        .unwrap();
    assert_eq!(mesh.texture_coordinates(), None);
    assert_eq!(
        mesh.with_texture_coordinates(&positions[..2]).unwrap_err(),
        VerticesError::TextureCoordinateCountMismatch
    );
    let bad = [Offset::ZERO, Offset::new(f32::INFINITY, 0.), Offset::ZERO];
    assert_eq!(
        mesh.with_texture_coordinates(&bad).unwrap_err(),
        VerticesError::NonFiniteTextureCoordinate
    );
    let texture = [positions[2], positions[0], positions[1]];
    let textured = mesh.with_texture_coordinates(&texture).unwrap();
    assert_eq!(textured.texture_coordinates(), Some(texture.as_slice()));
    assert_eq!(textured.bounds(), mesh.bounds());
    assert_eq!(textured.positions(), mesh.positions());
    assert_eq!(textured.colors(), mesh.colors());
}

#[test]
fn gradient_canvas_call_rejects_a_solid_brush_without_recording() {
    use incular_rendering::{BlendMode, Brush};

    let positions = [Offset::ZERO, Offset::new(8., 0.), Offset::new(0., 8.)];
    let mesh = Vertices::new(VertexMode::Triangles, &positions, None).unwrap();
    let mut canvas = Canvas::default();
    assert_eq!(
        canvas.draw_gradient_vertices(&mesh, Brush::Solid(Color::WHITE), BlendMode::Src, 1.),
        Err(VerticesError::GradientRequired)
    );
    assert!(canvas.finish().is_empty());
}
