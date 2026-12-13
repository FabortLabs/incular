//! A deep node changes inside a long column. Under a tight ancestor the
//! relayout stops at that ancestor, also when a row or a stack lays the
//! leaf out, and when the change is a layout's own padding; without one it
//! reaches the root and the column places all of its rows again. A row
//! gaining a child stops at the fixed-size box too. An independent loose
//! child can stop even before its fixed-output wrapper.
use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use incular_config::{Alignment, Constraints, EdgeInsets};
use incular_core::Size;
use incular_widgets::internal::{ElementId, WidgetTree};
use incular_widgets::{
    Column, Directionality, Padding, Positioned, Row, SizedBox, SizedOverflowBox, Stack, Text,
    TextDirection, Widget,
};

const ROWS: usize = 1_000;

#[derive(Clone, Copy)]
enum Shape {
    /// The text alone in a fixed-size box.
    Tight,
    /// A fixed-size box holding an icon-sized box and the text in a row.
    TightRow,
    /// A fixed-size box holding the text positioned in a stack.
    TightStack,
    /// A fixed-size box holding padding whose horizontal insets change.
    TightPadding,
    /// A fixed-size box holding a row that gains and loses a badge.
    TightChildren,
    /// Loose text at a fixed origin in a fixed-output box.
    Independent,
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

fn padding(generation: u64) -> Widget {
    let inset = if generation.is_multiple_of(2) {
        2.
    } else {
        12.
    };
    Padding::new(EdgeInsets::horizontal_insets(inset), Text::new("label")).into()
}

fn badged(generation: u64) -> Widget {
    let mut children = vec![Widget::from(Text::new("label"))];
    if !generation.is_multiple_of(2) {
        children.push(SizedBox::from_dimensions(Some(12.), Some(12.), None::<Widget>).into());
    }
    Row::new(children).into()
}

fn fixed(child: impl Into<Widget>) -> Widget {
    SizedBox::from_dimensions(Some(200.), Some(20.), Some(child.into())).into()
}

fn row(shape: Shape) -> Widget {
    match shape {
        Shape::Tight => fixed(label(0)),
        Shape::TightRow => fixed(Row::new(vec![
            SizedBox::from_dimensions(Some(16.), Some(16.), None::<Widget>).into(),
            label(0),
        ])),
        Shape::TightStack => fixed(Stack::new([Widget::from(
            Positioned::new(label(0)).left(20.).top(2.),
        )])),
        Shape::TightPadding => fixed(padding(0)),
        Shape::TightChildren => fixed(badged(0)),
        Shape::Independent => SizedOverflowBox::new(Size::new(200., 20.), label(0))
            .alignment(Alignment::TOP_LEFT)
            .into(),
        Shape::Loose => Padding::all(1., label(0)).into(),
    }
}

/// The element that changes, and its next widget.
fn prepared(shape: Shape) -> (WidgetTree, ElementId, fn(u64) -> Widget) {
    let rows: Vec<Widget> = (0..ROWS).map(|_| row(shape)).collect();
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(Directionality::new(TextDirection::Ltr, Column::new(rows)).into())
        .expect("mount");
    tree.layout(constraints()).expect("initial layout");
    let column = tree.children(root).expect("column")[0];
    let wrapper = tree.children(column).expect("rows")[ROWS / 2];
    let only_child = |tree: &WidgetTree, id| tree.children(id).expect("child")[0];
    let target = match shape {
        Shape::TightRow => {
            let row = only_child(&tree, wrapper);
            tree.children(row).expect("icon and text")[1]
        }
        Shape::TightStack => {
            let positioned = only_child(&tree, only_child(&tree, wrapper));
            only_child(&tree, positioned)
        }
        Shape::Tight
        | Shape::TightPadding
        | Shape::TightChildren
        | Shape::Loose
        | Shape::Independent => only_child(&tree, wrapper),
    };
    let next = match shape {
        Shape::TightPadding => padding,
        Shape::TightChildren => badged,
        _ => label,
    };
    (tree, target, next)
}

fn constraints() -> Constraints {
    Constraints::tight(Size::new(400., ROWS as f32 * 24.))
}

fn bench(c: &mut Criterion) {
    let mut group = c.benchmark_group("relayout_boundary");
    for (name, shape) in [
        ("tight_row", Shape::Tight),
        ("tight_flex_row", Shape::TightRow),
        ("tight_stack_row", Shape::TightStack),
        ("tight_padding_row", Shape::TightPadding),
        ("tight_badge_row", Shape::TightChildren),
        ("independent_loose_row", Shape::Independent),
        ("loose_row", Shape::Loose),
    ] {
        let (mut tree, target, next) = prepared(shape);
        let mut generation = 0_u64;
        let mut step = |tree: &mut WidgetTree| {
            generation += 1;
            tree.update(target, next(generation)).expect("update");
            tree.layout(constraints()).expect("layout");
        };
        let before = tree.diagnostics().layouts;
        step(&mut tree);
        eprintln!(
            "{name}: {} render objects laid out per change",
            tree.diagnostics().layouts - before
        );
        let change = match shape {
            Shape::TightPadding => "padding_change",
            Shape::TightChildren => "child_list_change",
            _ => "leaf_text_change",
        };
        group.bench_function(BenchmarkId::new(change, name), |b| {
            b.iter(|| step(&mut tree))
        });
    }
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
