//! Whole-frame overhead when little or nothing is dirty: the cost of entering
//! the build, layout, compositing and semantics phases on a retained tree.
use criterion::{Criterion, criterion_group, criterion_main};
use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::Runtime;
use incular_widgets::{Column, Directionality, Text, TextDirection, Widget};

fn frame() -> Constraints {
    Constraints::tight(Size::new(600., 20_000.))
}

fn runtime(rows: usize) -> Runtime {
    let rows: Vec<Widget> = (0..rows)
        .map(|i| Text::new(format!("row label number {i}")).into())
        .collect();
    let mut app = Runtime::new(Directionality::new(TextDirection::Ltr, Column::new(rows)).into())
        .expect("runtime");
    app.run_frame(frame()).expect("warm frame");
    app.run_frame(frame()).expect("settled frame");
    app
}

fn bench(c: &mut Criterion) {
    let mut group = c.benchmark_group("frame_phases");
    let mut app = runtime(1_000);
    group.bench_function("idle_1k", |b| {
        b.iter(|| std::hint::black_box(app.run_frame(frame()).expect("frame")))
    });
    let root = app.tree().root().expect("root");
    let column = app.tree().children(root).expect("children")[0];
    let leaf = app.tree().children(column).expect("children")[500];
    group.bench_function("one_leaf_repaint_1k", |b| {
        b.iter(|| {
            app.tree_mut().mark_paint(leaf).expect("mark");
            std::hint::black_box(app.run_frame(frame()).expect("frame"))
        })
    });
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
