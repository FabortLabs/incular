//! Structural edits of a dense measured extent index whose chunks are no
//! longer uniform, as after any insertion in the middle (a chat list adding
//! a message at the top, then dropping or moving rows).
use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use incular_scroll::MeasuredExtentIndex;

/// `rows` rows, every other one measured, made non-uniform by one insertion.
fn index(rows: usize) -> MeasuredExtentIndex {
    let index = MeasuredExtentIndex::new(rows - 1, 24.);
    for row in (0..rows - 1).step_by(2) {
        index.set_measured_extent(row, 20. + (row % 13) as f32);
    }
    index.insert(0, 1);
    index
}

fn bench(c: &mut Criterion) {
    let mut group = c.benchmark_group("extent_edits");
    for rows in [1_000_usize, 100_000] {
        for (name, at) in [("front", 10), ("middle", rows / 2), ("tail", rows - 10)] {
            let index = index(rows);
            // Remove a row and put an unmeasured one back, keeping the size.
            group.bench_function(BenchmarkId::new(format!("remove_{name}"), rows), |b| {
                b.iter(|| {
                    index.remove(at..at + 1);
                    index.insert(at, 1);
                })
            });
            let index = self::index(rows);
            group.bench_function(BenchmarkId::new(format!("move_{name}"), rows), |b| {
                b.iter(|| {
                    index.move_item(at, at + 5);
                    index.move_item(at + 5, at);
                })
            });
        }
    }
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
