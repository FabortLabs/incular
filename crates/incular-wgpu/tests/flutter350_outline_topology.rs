//! A fill fringe belongs to the outcome of the winding rule, not to every input edge.

use incular_core::Offset;
use incular_rendering::{FillRule, Path};
use incular_wgpu::tessellate_path;

fn overlapping_rectangles() -> Path {
    let mut path = Path::builder();
    for left in [0., 10.] {
        path.move_to(Offset::new(left, 0.))
            .line_to(Offset::new(left + 20., 0.))
            .line_to(Offset::new(left + 20., 20.))
            .line_to(Offset::new(left, 20.))
            .close();
    }
    path.build()
}

#[test]
fn nonzero_overlap_has_no_antialias_edges_through_its_interior() {
    let path = overlapping_rectangles();
    let mesh = tessellate_path(&path, FillRule::NonZero, None).unwrap();
    assert!(!mesh.indices.is_empty());
    let outer_edges = mesh
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter_map(|triangle| {
            let mut outer = triangle
                .iter()
                .copied()
                .filter(|&id| mesh.coverage[id as usize] == 0.);
            let from = mesh.vertices[outer.next()? as usize];
            let to = mesh.vertices[outer.next()? as usize];
            Some((from, to))
        })
        .collect::<Vec<_>>();
    assert!(outer_edges.len() >= 4);
    for ([x0, y0], [x1, y1]) in outer_edges {
        for (x, y) in [(x0, y0), ((x0 + x1) / 2., (y0 + y1) / 2.), (x1, y1)] {
            assert!((0. ..=30.).contains(&x) && (0. ..=20.).contains(&y));
            assert!(
                x == 0. || x == 30. || y == 0. || y == 20.,
                "internal antialias edge at ({x}, {y})"
            );
        }
    }
}

#[test]
fn even_odd_overlap_keeps_the_two_filled_bands_and_their_inner_edges() {
    let path = overlapping_rectangles();
    assert!(!path.contains(Offset::new(15., 10.), FillRule::EvenOdd));
    let mesh = tessellate_path(&path, FillRule::EvenOdd, None).unwrap();
    for x in [0., 10., 20., 30.] {
        for y in [0., 20.] {
            assert!(
                mesh.vertices
                    .iter()
                    .zip(&mesh.coverage)
                    .any(|(point, &coverage)| *point == [x, y] && coverage == 0.),
                "missing antialias edge at ({x}, {y})"
            );
        }
    }
}

#[test]
fn a_nested_same_winding_fill_has_no_fringe_but_even_odd_keeps_its_hole() {
    let mut path = Path::builder();
    for (lo, hi) in [(0., 30.), (10., 20.)] {
        path.move_to(Offset::new(lo, lo))
            .line_to(Offset::new(hi, lo))
            .line_to(Offset::new(hi, hi))
            .line_to(Offset::new(lo, hi))
            .close();
    }
    let path = path.build();
    for (rule, hole) in [(FillRule::NonZero, false), (FillRule::EvenOdd, true)] {
        assert_eq!(path.contains(Offset::new(15., 15.), rule), !hole);
        let mesh = tessellate_path(&path, rule, None).unwrap();
        let inner_fringe = mesh
            .vertices
            .iter()
            .zip(&mesh.coverage)
            .any(|(&[x, y], &coverage)| {
                coverage == 0. && (10. ..=20.).contains(&x) && (10. ..=20.).contains(&y)
            });
        assert_eq!(inner_fringe, hole, "{rule:?}");
    }
}
