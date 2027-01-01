//! Exercise the real contour index, winding numbers and exact mesh output.
use super::*;
use std::hint::black_box;
use std::time::Instant;

fn outline(count: usize, distribution: &str) -> BezPath {
    let mut path = BezPath::new();
    for index in 0..count {
        let (x, y, w) = match distribution {
            "row" => (index as f64 * 24., 0., 4.),
            "grid" => ((index % 32) as f64 * 24., (index / 32) as f64 * 24., 4.),
            "nested" => (
                index as f64 * 0.5,
                index as f64 * 0.5,
                count as f64 + 4. - index as f64,
            ),
            "overlap" => (index as f64 * 0.001, 0., 10.),
            _ => unreachable!(),
        };
        path.move_to((x, y));
        path.line_to((x + w, y));
        path.line_to((x + w, y + w));
        path.line_to((x, y + w));
        path.close_path();
    }
    path
}

#[test]
#[ignore = "explicit cold contour probe measurement"]
fn count_cold_winding_probes() {
    for distribution in ["row", "grid", "nested", "overlap"] {
        for count in [1, 16, 256, 1000] {
            let path = outline(count, distribution);
            let mut times = Vec::new();
            for _ in 0..5 {
                let start = Instant::now();
                let mesh = black_box(tessellate_outline(
                    &path,
                    FillRule::NonZero,
                    AABoundary::OutsetFill,
                    false,
                    FLATTEN_TOLERANCE,
                ))
                .unwrap();
                times.push(start.elapsed().as_micros());
                assert!(!mesh.indices.is_empty());
            }
            times.sort_unstable();
            eprintln!(
                "{distribution} {count} contours, p50/max {} / {} us",
                times[2], times[4]
            );
        }
    }
}

fn assert_mesh_equal(a: Option<PathMesh>, b: Option<PathMesh>) {
    match (a, b) {
        (Some(a), Some(b)) => {
            assert_eq!(a.vertices, b.vertices);
            assert_eq!(a.extrusions, b.extrusions);
            assert_eq!(a.coverage, b.coverage);
            assert_eq!(a.indices, b.indices);
        }
        (None, None) => {}
        _ => panic!("indexed and scalar tessellation disagreed"),
    }
}

#[test]
fn exact_indexed_winding_and_meshes_match_linear() {
    let mut paths = vec![
        outline(80, "row"),
        outline(80, "grid"),
        outline(30, "nested"),
        outline(30, "overlap"),
    ];
    // Compound, reversed, overlapping, coincident and self-crossing
    // contours beside a sparse field. Include actual flattened curves.
    let mut mixed = outline(40, "grid");
    mixed.move_to((0., -3.));
    mixed.line_to((7., 7.));
    mixed.line_to((-3., 7.));
    mixed.line_to((8., -3.));
    mixed.close_path();
    for _ in 0..2 {
        mixed.move_to((24., 0.));
        mixed.line_to((24., 4.));
        mixed.line_to((28., 4.));
        mixed.line_to((28., 0.));
        mixed.close_path();
    }
    mixed.move_to((52., -10.));
    mixed.curve_to((70., -4.), (35., 19.), (57., 11.));
    mixed.quad_to((44., -3.), (52., -10.));
    mixed.close_path();
    paths.push(mixed);
    for path in paths {
        let contours = flatten_contours(&path, FLATTEN_TOLERANCE);
        let index = ContourIndex::new(&contours);
        if index.is_some() {
            for y in -12..36 {
                for x in -4..80 {
                    for by in [0., 0.000_001, 0.5] {
                        let p = Point::new(x as f64 + by, y as f64 + by);
                        assert_eq!(
                            winding_number(p, &contours, index.as_ref()),
                            winding_number(p, &contours, None),
                            "at {p:?}"
                        );
                    }
                }
            }
        }
        for rule in [FillRule::EvenOdd, FillRule::NonZero] {
            for aa in [
                AABoundary::OutsetFill,
                AABoundary::CenteredStroke,
                AABoundary::DirectHairline,
            ] {
                let a = tessellate_contours(contours.clone(), rule, aa, true, None);
                let b = tessellate_outline(&path, rule, aa, true, FLATTEN_TOLERANCE);
                assert_mesh_equal(a, b);
            }
        }
    }
}

#[test]
fn index_reduces_sparse_work_and_has_dense_fallback() {
    for distribution in ["row", "grid"] {
        let path = outline(256, distribution);
        let contours = flatten_contours(&path, FLATTEN_TOLERANCE);
        let index = ContourIndex::new(&contours).expect("sparse contours index");
        let before = 2 * contours.len() * contours.iter().map(Vec::len).sum::<usize>();
        let mut after = 0;
        // Use the same two normal-offset samples per contour as the
        // orientation calculation. Count actual candidates returned by
        // the index, not a counter or thread-local in renderer code.
        for contour in &contours {
            let (start, end) = (0..contour.len())
                .map(|i| (contour[i], contour[(i + 1) % contour.len()]))
                .max_by(|(a0, a1), (b0, b1)| a0.distance(*a1).total_cmp(&b0.distance(*b1)))
                .unwrap();
            let delta = end - start;
            let length = delta.hypot();
            let left = kurbo::Vec2::new(-delta.y, delta.x) / length;
            let displacement = left * (length * 1e-3).clamp(1e-5, 1e-2);
            for point in [
                start.midpoint(end) + displacement,
                start.midpoint(end) - displacement,
            ] {
                index.visit(point, |i| after += contours[i].len());
                assert_eq!(
                    winding_number(point, &contours, Some(&index)),
                    winding_number(point, &contours, None)
                );
            }
        }
        let scratch = index.scratch_bytes();
        let reference = tessellate_contours(
            contours,
            FillRule::NonZero,
            AABoundary::OutsetFill,
            false,
            None,
        );
        let actual = tessellate_outline(
            &path,
            FillRule::NonZero,
            AABoundary::OutsetFill,
            false,
            FLATTEN_TOLERANCE,
        );
        assert_mesh_equal(reference, actual);
        assert!(after * 8 < before, "{distribution}: {before} -> {after}");
        assert!(scratch > 0 && scratch < 64 * 1024);
        eprintln!("{distribution}: candidate edges {before} -> {after}, {scratch} scratch bytes");
    }
    for distribution in ["nested", "overlap"] {
        assert!(
            ContourIndex::new(&flatten_contours(
                &outline(256, distribution),
                FLATTEN_TOLERANCE
            ))
            .is_none()
        );
    }
}

#[test]
fn difficult_numeric_contours_and_distant_outliers_keep_scalar_fallback() {
    let mut contours = flatten_contours(&outline(80, "grid"), FLATTEN_TOLERANCE);
    contours[0] = vec![
        Point::new(0., 0.),
        Point::new(4., 1e-200),
        Point::new(4., 4.),
        Point::new(0., 4.),
    ];
    assert!(ContourIndex::new(&contours).is_none());
    contours[0] = vec![
        Point::new(0., 0.),
        Point::new(1e101, 0.),
        Point::new(1e101, 4.),
        Point::new(0., 4.),
    ];
    assert!(ContourIndex::new(&contours).is_none());
    let mut dense = flatten_contours(&outline(255, "overlap"), FLATTEN_TOLERANCE);
    dense.push(vec![
        Point::new(10000., 10000.),
        Point::new(10004., 10000.),
        Point::new(10004., 10004.),
        Point::new(10000., 10004.),
    ]);
    assert!(ContourIndex::new(&dense).is_none());
    let contours = flatten_contours(&outline(80, "grid"), FLATTEN_TOLERANCE);
    let index = ContourIndex::new(&contours).unwrap();
    for p in [
        Point::new(1e101, 2.),
        Point::new(-1e101, 2.),
        Point::new(f64::NAN, 2.),
        Point::new(1., f64::INFINITY),
    ] {
        assert_eq!(
            winding_number(p, &contours, Some(&index)),
            winding_number(p, &contours, None)
        );
    }
}
