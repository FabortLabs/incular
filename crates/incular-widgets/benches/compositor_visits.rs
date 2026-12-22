//! The per-frame pass over compositor-driven nodes (transforms, fades,
//! scroll views). Every mounted one is visited in render order on each
//! frame, whether or not it moved, so a screen full of settled transforms
//! pays this on every animation frame of one of them.
use criterion::{Criterion, criterion_group, criterion_main};
use incular_config::Constraints;
use incular_core::{Color, Offset, Size, time::Instant};
use incular_widgets::internal::{TranslationController, WidgetTree};
use incular_widgets::{Column, Widget};

fn rows(controllers: &[TranslationController]) -> Widget {
    Column::new(controllers.iter().map(|controller| {
        Widget::translate(
            controller.clone(),
            Widget::box_(Size::new(8., 1.), Color::WHITE),
        )
    }))
    .into()
}

fn bench(c: &mut Criterion) {
    let mut group = c.benchmark_group("compositor_visits");
    for count in [1_usize, 100, 10_000] {
        let controllers: Vec<_> = (0..count).map(|_| TranslationController::new()).collect();
        let constraints = Constraints::tight(Size::new(100., count as f32));
        let mut tree = WidgetTree::new();
        let root = tree.mount(rows(&controllers)).expect("mount rows");
        tree.layout(constraints).expect("layout");
        tree.update_compositor(Instant::now()).expect("compositor");
        let _ = tree.paint();
        for (name, moving) in [("settled", 0), ("one_moving", 1), ("all_moving", count)] {
            if count == 1 && moving == 1 && name == "all_moving" {
                continue;
            }
            let mut x = 0.;
            group.bench_function(format!("{name}/{count}"), |b| {
                b.iter(|| {
                    x = if x == 1. { 2. } else { 1. };
                    for controller in &controllers[..moving] {
                        controller.set_offset(Offset::new(x, 0.));
                    }
                    tree.update_compositor(Instant::now()).expect("compositor")
                });
            });
        }
        // Every frame first looks for controllers to tick, moving or not.
        group.bench_function(format!("tick_idle/{count}"), |b| {
            b.iter(|| tree.tick_animations(Instant::now()));
        });
        // High-churn control: a row leaves or returns before every pass.
        if count > 1 {
            let mut full = true;
            group.bench_function(format!("remounted/{count}"), |b| {
                b.iter(|| {
                    full = !full;
                    let kept = if full { count } else { count - 1 };
                    tree.update(root, rows(&controllers[..kept]))
                        .expect("update rows");
                    tree.layout(constraints).expect("layout");
                    tree.update_compositor(Instant::now()).expect("compositor")
                });
            });
        }
    }
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
