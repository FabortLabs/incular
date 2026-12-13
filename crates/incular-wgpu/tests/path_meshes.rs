//! Exact meshes: hard-edged rectangles and device-pixel hairlines.

use incular_core::{Offset, Rect, Size, Transform};
use incular_rendering::{Path, Stroke};
use incular_wgpu::{PathMesh, tessellate_hairline};

#[test]
fn rectangle_mesh_has_exact_corners_and_no_antialias_fringe() {
    let mesh = PathMesh::hard_edge_rect(Rect::from_origin_size(
        Offset::new(2.25, 3.5),
        Size::new(9.5, 4.25),
    ));
    assert_eq!(
        mesh.vertices,
        [[2.25, 3.5], [11.75, 3.5], [11.75, 7.75], [2.25, 7.75]]
    );
    assert_eq!(mesh.indices, [0, 1, 2, 0, 2, 3]);
    assert_eq!(mesh.extrusions, [[0.; 2]; 4]);
    assert_eq!(mesh.coverage, [1.; 4]);
}

#[test]
fn hairline_outline_is_one_device_pixel_under_anisotropic_scale_and_shear() {
    let mut builder = Path::builder();
    let start = Offset::new(3., 5.);
    let end = Offset::new(52., 19.);
    builder.move_to(start).line_to(end);
    let path = builder.build();
    let stroke = Stroke {
        width: 0.,
        ..Stroke::default()
    };
    for device in [
        Transform::IDENTITY,
        Transform::scale(2.),
        Transform::scale_non_uniform(3., 0.75),
        Transform::from_coefficients([1.2, 0.3, -0.4, 1.8, 0., 0.]),
    ] {
        let mesh = tessellate_hairline(&path, stroke, device).expect("visible hairline");
        let start = device.transform_point(start);
        let end = device.transform_point(end);
        let tangent = end - start;
        let length = tangent.x.hypot(tangent.y);
        let normal = Offset::new(-tangent.y / length, tangent.x / length);
        let (low, high) = mesh.vertices.iter().fold(
            (f32::INFINITY, f32::NEG_INFINITY),
            |(low, high), &[x, y]| {
                let point = device.transform_point(Offset::new(x, y)) - start;
                let distance = point.x * normal.x + point.y * normal.y;
                (low.min(distance), high.max(distance))
            },
        );
        assert!((low + 0.5).abs() < 1e-4, "{device:?}: {low}");
        assert!((high - 0.5).abs() < 1e-4, "{device:?}: {high}");
    }
}
