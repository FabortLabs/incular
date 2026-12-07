//! A deep leaf changes inside a long column. Under a tight ancestor the
//! relayout stops at that ancestor; without one it reaches the root and the
//! column places all of its rows again.
use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use incular_config::Constraints;
use incular_core::Size;
use incular_widgets::internal::{ElementId, WidgetTree};
use incular_widgets::{Column, Directionality, Padding, SizedBox, Text, TextDirection, Widget};

const ROWS: usize = 1_000;

fn label(generation: u64) -> Widget {
    // Alternating lengths change the text's own size every update.
    Text::new(if generation.is_multiple_of(2) {
        "short"
    } else {
        "a much longer label"
    })
    .into()
}

/// Every row holds its text in a fixed-size box, or only in padding.
fn row(tight: bool) -> Widget {
    if tight {
        SizedBox::from_dimensions(Some(200.), Some(20.), Some(label(0))).into()
    } else {
        Padding::all(1., label(0)).into()
    }
}

fn prepared(tight: bool) -> (WidgetTree, ElementId) {
    let rows: Vec<Widget> = (0..ROWS).map(|_| row(tight)).collect();
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(Directionality::new(TextDirection::Ltr, Column::new(rows)).into())
        .expect("mount");
    tree.layout(constraints()).expect("initial layout");
    let column = tree.children(root).expect("column")[0];
    let wrapper = tree.children(column).expect("rows")[ROWS / 2];
    let text = tree.children(wrapper).expect("text")[0];
    (tree, text)
}

fn constraints() -> Constraints {
    Constraints::tight(Size::new(400., ROWS as f32 * 24.))
}

fn bench(c: &mut Criterion) {
    let mut group = c.benchmark_group("relayout_boundary");
    for tight in [true, false] {
        let name = if tight { "tight_row" } else { "loose_row" };
        let (mut tree, text) = prepared(tight);
        let mut generation = 0_u64;
        let mut step = |tree: &mut WidgetTree| {
            generation += 1;
            tree.update(text, label(generation)).expect("update");
            tree.layout(constraints()).expect("layout");
        };
        let before = tree.diagnostics().layouts;
        step(&mut tree);
        eprintln!(
            "{name}: {} render objects laid out per change",
            tree.diagnostics().layouts - before
        );
        group.bench_function(BenchmarkId::new("leaf_text_change", name), |b| {
            b.iter(|| step(&mut tree))
        });
    }
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
