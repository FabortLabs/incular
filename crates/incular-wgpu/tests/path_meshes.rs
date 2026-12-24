//! Exact meshes: hard-edged rectangles and device-pixel hairlines.

use incular_core::{Offset, Rect, Size, Transform};
use incular_rendering::{FillRule, Path, Stroke};
use incular_wgpu::{PathMesh, tessellate_hairline, tessellate_path};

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

/// A wavy underline's crests all touch its middle line. The triangles there
/// must not turn into a bar once the antialiasing moves their corners.
#[test]
fn a_wave_stroke_covers_its_own_area_wherever_it_lies() {
    let width = 1.855_468_8;
    for y in [0., 12., 12.03, 22.37] {
        let mut builder = Path::builder();
        builder.move_to(Offset::new(25., y));
        let (mut x, mut sign) = (0., -1.);
        while x < 270. {
            builder.quadratic_to(
                Offset::new(25. + x + width, y + sign * width),
                Offset::new(25. + x + width * 2., y),
            );
            x += width * 2.;
            sign = -sign;
        }
        let stroke = Stroke {
            width,
            ..Stroke::default()
        };
        let mesh = tessellate_path(&builder.build(), FillRule::NonZero, Some(stroke)).unwrap();
        // Corners where the vertex stage puts them at one pixel per unit.
        let at = |index: u32| {
            let (vertex, by) = (
                mesh.vertices[index as usize],
                mesh.extrusions[index as usize],
            );
            Offset::new(vertex[0] + by[0] * 0.5, vertex[1] + by[1] * 0.5)
        };
        let area: f32 = mesh
            .indices
            .chunks(3)
            .map(|corners| {
                let (a, b, c) = (at(corners[0]), at(corners[1]), at(corners[2]));
                ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs() * 0.5
            })
            .sum();
        // The length of the wave times its width and one pixel of fringe.
        let expected = x * 1.147_8 * (width + 1.);
        assert!(
            (area / expected - 1.).abs() < 0.02,
            "{y}: {area} of {expected}"
        );
    }
}
