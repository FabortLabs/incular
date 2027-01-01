//! Measure the actual longest-edge orientation probes before Lyon tessellation.
use super::*;
use std::cell::Cell;
use std::hint::black_box;
use std::time::Instant;

thread_local! {
    pub(super) static EDGE_TESTS: Cell<usize> = const { Cell::new(0) };
    pub(super) static SCRATCH_BYTES: Cell<usize> = const { Cell::new(0) };
    pub(super) static FORCE_LINEAR: Cell<bool> = const { Cell::new(false) };
}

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
                EDGE_TESTS.set(0);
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
                "{distribution} {count} contours, {} edge tests, {} scratch bytes, p50/max {} / {} us",
                EDGE_TESTS.get(),
                SCRATCH_BYTES.get(),
                times[2],
                times[4]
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
                FORCE_LINEAR.set(true);
                let a = tessellate_outline(&path, rule, aa, true, FLATTEN_TOLERANCE);
                FORCE_LINEAR.set(false);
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
        let run = |force| {
            FORCE_LINEAR.set(force);
            EDGE_TESTS.set(0);
            let mesh = tessellate_outline(
                &path,
                FillRule::NonZero,
                AABoundary::OutsetFill,
                false,
                FLATTEN_TOLERANCE,
            );
            (mesh, EDGE_TESTS.get(), SCRATCH_BYTES.get())
        };
        let (reference, before, _) = run(true);
        let (actual, after, scratch) = run(false);
        assert_mesh_equal(reference, actual);
        assert!(after * 8 < before, "{distribution}: {before} -> {after}");
        assert!(scratch > 0 && scratch < 64 * 1024);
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
