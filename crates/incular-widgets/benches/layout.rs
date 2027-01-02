//! LAYOUT-phase cost across tree shapes and cache states.
use criterion::{BatchSize, BenchmarkId, Criterion, criterion_group, criterion_main};
use incular_config::{Alignment, Constraints};
use incular_core::Size;
use incular_widgets::internal::{ElementId, Key, WidgetTree};
use incular_widgets::{
    Directionality, Padding, SizedBox, SliverChildDelegate, SliverChildListDelegate, Table,
    TableColumnWidth, Text, TextDirection, Widget,
};
use std::time::Instant;

fn frame(size: f32) -> Constraints {
    Constraints::tight(Size::new(size, size))
}

fn deep_tree(depth: usize) -> Widget {
    let mut child = incular_widgets::Widget::from(Text::new("leaf"));
    for _ in 0..depth {
        child = incular_widgets::Widget::from(Padding::all(2., child));
    }
    child
}

fn wide_tree(width: usize) -> Widget {
    let children = (0..width)
        .map(|index| {
            Widget::from(Padding::all(
                1.,
                Widget::from(Text::new(format!("w{index}"))),
            ))
        })
        .collect::<Vec<_>>();
    incular_widgets::Column::new(children).into()
}

fn flex_tree(width: usize) -> Widget {
    let children = (0..width)
        .map(|index| incular_widgets::Widget::from(Text::new(format!("f{index}"))))
        .collect::<Vec<_>>();
    incular_widgets::Row::new(children).into()
}

fn stack_tree(depth: usize) -> Widget {
    let children: Vec<Widget> = (0..depth)
        .map(|index| {
            Widget::from(incular_widgets::Align::new(
                Alignment::new(0.25 * (index % 4) as f32, 0.75),
                Widget::from(Text::new(format!("s{index}"))),
            ))
        })
        .collect::<Vec<_>>();
    incular_widgets::Stack::aligned(Alignment::CENTER, children).into()
}

/// Ten columns as wide as their content. The middle cell is never the widest.
fn table_tree(cells: usize, middle: &str) -> Widget {
    let texts = (0..cells).map(|index| {
        if index == cells / 2 {
            Text::new(middle)
        } else {
            Text::new(format!("cell {}", index % 7))
        }
    });
    Table::new(10, texts)
        .default_column_width(TableColumnWidth::Intrinsic)
        .into()
}

/// Text resolves its paragraph direction from an ambient `Directionality`.
fn ltr(root: Widget) -> Widget {
    Directionality::new(TextDirection::Ltr, root).into()
}

fn prepared(root: Widget) -> (WidgetTree, ElementId) {
    let mut tree = WidgetTree::default();
    let id = tree.mount(ltr(root)).expect("mount");
    tree.layout(frame(600.)).expect("layout");
    (tree, id)
}

fn bench(c: &mut Criterion) {
    let mut group = c.benchmark_group("layout");

    group.bench_function("deep_100_fully_cached", |b| {
        let (mut tree, root) = prepared(deep_tree(100));
        b.iter(|| {
            tree.layout(frame(std::hint::black_box(600.)))
                .expect("layout");
        });
        let _ = root;
    });

    group.bench_function("wide_1000_fully_cached", |b| {
        let (mut tree, _) = prepared(wide_tree(1_000));
        b.iter(|| {
            tree.layout(frame(std::hint::black_box(600.)))
                .expect("layout");
        });
    });

    group.bench_function("flex_500_fully_cached", |b| {
        let (mut tree, _) = prepared(flex_tree(500));
        b.iter(|| {
            tree.layout(frame(std::hint::black_box(600.)))
                .expect("layout");
        });
    });

    group.bench_function("stack_200_fully_cached", |b| {
        let (mut tree, _) = prepared(stack_tree(200));
        b.iter(|| {
            tree.layout(frame(std::hint::black_box(600.)))
                .expect("layout");
        });
    });

    // Root constraints changed: every node re-resolves (worst case).
    group.bench_function("wide_1000_root_constraints_changed", |b| {
        let (mut tree, _) = prepared(wide_tree(1_000));
        let mut width = 601.;
        b.iter(|| {
            width += 1.;
            tree.layout(frame(std::hint::black_box(width)))
                .expect("layout");
        });
    });

    for cells in [20, 1_000, 10_000] {
        group.bench_function(BenchmarkId::new("table_one_cell_changed", cells), |b| {
            let (mut tree, id) = prepared(table_tree(cells, "i"));
            let pages = ["ii", "i"].map(|middle| ltr(table_tree(cells, middle)));
            let mut next = 0;
            b.iter_custom(|count| {
                (0..count)
                    .map(|_| {
                        tree.update(id, pages[next].clone()).expect("update");
                        next = 1 - next;
                        let start = Instant::now();
                        tree.layout(frame(600.)).expect("layout");
                        start.elapsed()
                    })
                    .sum()
            });
        });
    }

    for size in [10usize, 100, 1_000] {
        group.bench_with_input(
            BenchmarkId::new("cold_mount_and_layout", size),
            &size,
            |b, &size| {
                b.iter(|| {
                    let mut tree = WidgetTree::default();
                    tree.mount(ltr(wide_tree(size))).expect("mount");
                    tree.layout(frame(600.)).expect("layout");
                });
            },
        );
    }
    group.finish();
}

/// The first lookup of a key in a new explicit list of children.
fn child_keys(c: &mut Criterion) {
    let mut group = c.benchmark_group("explicit_child_key");
    for count in [20_u64, 1_000, 100_000] {
        let children: Vec<Widget> = (0..count)
            .map(|index| Widget::from(SizedBox::new()).with_key(index))
            .collect();
        for (name, key) in [("early", 8), ("last", count - 1)] {
            let key = Key::from(key);
            group.bench_function(BenchmarkId::new(name, count), |b| {
                b.iter_batched(
                    || SliverChildListDelegate::new(children.iter().cloned()),
                    |list| (list.find_index_by_key(&key), list),
                    BatchSize::PerIteration,
                )
            });
        }
    }
    group.finish();
}

criterion_group!(benches, bench, child_keys);
criterion_main!(benches);
