//! `Chart`: mounting it over a thousand and a million points, moving the
//! pointer, a frame of the first animation, resizing, and collecting the data.
use criterion::{Criterion, criterion_group, criterion_main};
use incular_config::Constraints;
use incular_controls::chart::{Chart, ChartController, ChartData, Series, SeriesKind};
use incular_core::Size;
use incular_widgets::{Directionality, TextDirection, Widget, internal::WidgetTree};
use std::time::{Duration, Instant};

const VIEW: Size = Size {
    width: 1000.0,
    height: 500.0,
};

fn points(count: usize) -> ChartData {
    (0..count)
        .map(|index| {
            let x = index as f64;
            (x, (x * 0.001).sin() * 50.0 + (x * 7.31).sin() * 5.0)
        })
        .collect()
}

fn mounted(kind: SeriesKind, data: &ChartData) -> (WidgetTree, ChartController) {
    let controller = ChartController::new();
    let chart = Chart::new([Series::new(kind, "Load", data)])
        .animation(Duration::ZERO)
        .controller(controller.clone());
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, Widget::from(chart)).into())
        .unwrap();
    frame(&mut tree, VIEW);
    (tree, controller)
}

fn frame(tree: &mut WidgetTree, view: Size) {
    tree.layout(Constraints::tight(view)).unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    std::hint::black_box(tree.paint());
}

fn bench(c: &mut Criterion) {
    let mut group = c.benchmark_group("chart");
    for count in [1_000, 1_000_000] {
        let data = points(count);
        group.bench_function(format!("collect_{count}"), |b| b.iter(|| points(count)));
        for (name, kind) in [
            ("line", SeriesKind::Line),
            ("area", SeriesKind::Area),
            ("bar", SeriesKind::Bar),
            ("scatter", SeriesKind::Scatter),
        ] {
            group.bench_function(format!("mount_{name}_{count}"), |b| {
                b.iter(|| mounted(kind, &data));
            });
        }

        let (mut tree, controller) = mounted(SeriesKind::Line, &data);
        let mut x = 0;
        group.bench_function(format!("move_pointer_{count}"), |b| {
            b.iter(|| {
                x = (x + count / 97) % count;
                controller.highlight(Some(x as f64));
                frame(&mut tree, VIEW);
            });
        });
        let mut wide = false;
        group.bench_function(format!("resize_{count}"), |b| {
            b.iter(|| {
                wide = !wide;
                let width = if wide { 990.0 } else { 1000.0 };
                frame(&mut tree, Size::new(width, 500.0));
            });
        });
    }
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
