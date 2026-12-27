//! Sorting focusable rectangles into reading order: a dialog with one target
//! and larger screens of controls.
use std::hint::black_box;

use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use incular_core::{Offset, Rect, Size};
use incular_gestures::reading_order_by;

fn bench(c: &mut Criterion) {
    let mut group = c.benchmark_group("focus_reading_order");
    group.bench_function("single_focus_dialog", |b| {
        let button = Rect::from_origin_size(Offset::ZERO, Size::new(80., 32.));
        b.iter_batched(
            || vec![button],
            |fields| black_box(reading_order_by(fields, |rect| *rect)),
            BatchSize::SmallInput,
        )
    });
    // A tab traversal group with four fields per row in reverse registration
    // order. The staggered case overlaps rows of different heights.
    for (name, rows, staggered) in [
        ("form_256_rows", 256, false),
        ("overlapping_32_rows", 32, true),
        ("overlapping_256_rows", 256, true),
    ] {
        let fields: Vec<_> = (0..rows)
            .flat_map(|row| {
                (0..4).rev().map(move |col| {
                    let offset = if staggered { col * 5 } else { 0 };
                    Rect::from_origin_size(
                        Offset::new((col * 112) as f32, (row * 32 + offset) as f32),
                        Size::new(100., if staggered { 36. } else { 24. }),
                    )
                })
            })
            .collect();
        group.bench_function(name, |b| {
            b.iter_batched(
                || fields.clone(),
                |fields| black_box(reading_order_by(fields, |rect| *rect)),
                BatchSize::SmallInput,
            )
        });
    }
    // The controls vary in height around a common center, or a single
    // focusable pane spans all or part of a form.
    for count in [1_024, 10_000] {
        for (name, pane) in [
            ("mixed_heights", None),
            ("side_pane", Some((count * 40) as f32)),
            ("short_overlap", Some(1_550.)),
        ] {
            let fields: Vec<_> = (0..count)
                .map(|index| match pane {
                    Some(height) if index == 0 => {
                        Rect::from_origin_size(Offset::new(500., 0.), Size::new(150., height))
                    }
                    Some(_) => Rect::from_origin_size(
                        Offset::new(((index * 3 % 4) * 112) as f32, (index / 4 * 40 + 4) as f32),
                        Size::new(100., 32.),
                    ),
                    None => {
                        let top = (index * 5 % 9) as f32;
                        Rect::from_origin_size(
                            Offset::new((index * 52) as f32, top),
                            Size::new(48., 48. - 2. * top),
                        )
                    }
                })
                .collect();
            group.bench_function(criterion::BenchmarkId::new(name, count), |b| {
                b.iter_batched(
                    || fields.clone(),
                    |fields| black_box(reading_order_by(fields, |rect| *rect)),
                    BatchSize::SmallInput,
                )
            });
        }
    }
}

criterion_group!(benches, bench);
criterion_main!(benches);
