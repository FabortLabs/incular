//! Measure the actual longest-edge orientation probes before Lyon tessellation.
use super::*;
use std::cell::Cell;
use std::hint::black_box;
use std::time::Instant;

thread_local! {
    pub(super) static EDGE_TESTS: Cell<usize> = const { Cell::new(0) };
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
                "{distribution} {count} contours, {} edge tests, p50/p95 {} / {} us",
                EDGE_TESTS.get(),
                times[2],
                times[4]
            );
        }
    }
}
