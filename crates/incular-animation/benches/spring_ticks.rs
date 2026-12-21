//! Advance a group of independent spring animations through their first frames.
use criterion::{Criterion, criterion_group, criterion_main};
use incular_animation::{MotionValue, Spring, Transition, ms};
use incular_core::time::Instant;
use std::hint::black_box;

fn spring_ticks(c: &mut Criterion) {
    let values: Vec<_> = (0..256).map(|_| MotionValue::new(0.)).collect();
    for (name, damping) in [("under", 10.), ("critical", 20.), ("over", 30.)] {
        let transition = Transition::spring(Spring::physical(1., 100., damping));
        let start = Instant::now();
        c.bench_function(&format!("spring_ticks/{name}"), |b| {
            b.iter(|| {
                for (i, value) in values.iter().enumerate() {
                    value.set(0.);
                    value.animate_to(100. + i as f32, &transition);
                }
                for frame in 0..16 {
                    let now = black_box(start + ms(16 * frame));
                    for value in &values {
                        black_box(value.tick(now));
                    }
                }
            });
        });
    }
}

criterion_group!(benches, spring_ticks);
criterion_main!(benches);
