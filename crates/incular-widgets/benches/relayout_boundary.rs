//! A deep leaf changes inside a long column. Under a tight ancestor the
//! relayout stops at that ancestor, also when a row lays the leaf out
//! beside an icon; without one it reaches the root and the column places
//! all of its rows again.
use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use incular_config::Constraints;
use incular_core::Size;
use incular_widgets::internal::{ElementId, WidgetTree};
use incular_widgets::{
    Column, Directionality, Padding, Row, SizedBox, Text, TextDirection, Widget,
};

const ROWS: usize = 1_000;

#[derive(Clone, Copy)]
enum Shape {
    /// The text alone in a fixed-size box.
    Tight,
    /// A fixed-size box holding an icon-sized box and the text in a row.
    TightRow,
    /// The text only in padding.
    Loose,
}

fn label(generation: u64) -> Widget {
    // Alternating lengths change the text's own size every update.
    Text::new(if generation.is_multiple_of(2) {
        "short"
    } else {
        "a much longer label"
    })
    .into()
}

fn row(shape: Shape) -> Widget {
    match shape {
        Shape::Tight => SizedBox::from_dimensions(Some(200.), Some(20.), Some(label(0))).into(),
        Shape::TightRow => SizedBox::from_dimensions(
            Some(200.),
            Some(20.),
            Some(Row::new(vec![
                SizedBox::from_dimensions(Some(16.), Some(16.), None::<Widget>).into(),
                label(0),
            ])),
        )
        .into(),
        Shape::Loose => Padding::all(1., label(0)).into(),
    }
}

fn prepared(shape: Shape) -> (WidgetTree, ElementId) {
    let rows: Vec<Widget> = (0..ROWS).map(|_| row(shape)).collect();
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(Directionality::new(TextDirection::Ltr, Column::new(rows)).into())
        .expect("mount");
    tree.layout(constraints()).expect("initial layout");
    let column = tree.children(root).expect("column")[0];
    let wrapper = tree.children(column).expect("rows")[ROWS / 2];
    let text = match shape {
        Shape::TightRow => {
            let row = tree.children(wrapper).expect("row")[0];
            tree.children(row).expect("icon and text")[1]
        }
        Shape::Tight | Shape::Loose => tree.children(wrapper).expect("text")[0],
    };
    (tree, text)
}

fn constraints() -> Constraints {
    Constraints::tight(Size::new(400., ROWS as f32 * 24.))
}

fn bench(c: &mut Criterion) {
    let mut group = c.benchmark_group("relayout_boundary");
    for (name, shape) in [
        ("tight_row", Shape::Tight),
        ("tight_flex_row", Shape::TightRow),
        ("loose_row", Shape::Loose),
    ] {
        let (mut tree, text) = prepared(shape);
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
