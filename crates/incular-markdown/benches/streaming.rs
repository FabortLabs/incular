//! What one more piece of text costs, by the length of the text before it.

use std::hint::black_box;

use criterion::{BatchSize, BenchmarkId, Criterion, criterion_group, criterion_main};
use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_markdown::{Markdown, MarkdownDocument};
use incular_widgets::{Directionality, SingleChildScrollView, internal::WidgetTree};

const SECTION: &str = "## A section\n\nSome *text* with a [link](https://example.com) and \
`code` in a paragraph that goes over two lines.\n\n- one\n- two\n\n```rust\nlet x = 1;\n```\n\n";

fn document(sections: usize) -> MarkdownDocument {
    let document = MarkdownDocument::new();
    document.push(&SECTION.repeat(sections));
    document.push("The last paragraph");
    document
}

fn push(c: &mut Criterion) {
    let mut group = c.benchmark_group("markdown_push");
    for sections in [10, 1_000] {
        group.bench_function(BenchmarkId::from_parameter(sections), |b| {
            b.iter_batched(
                || document(sections),
                |document| {
                    document.push(black_box(" grows"));
                    document
                },
                BatchSize::LargeInput,
            );
        });
    }
    group.finish();
}

/// A piece with the build and layout that follow it.
fn push_and_layout(c: &mut Criterion) {
    let mut group = c.benchmark_group("markdown_push_and_layout");
    group.sample_size(20);
    let view = Constraints::tight(Size::new(600., 800.));
    for sections in [10, 300] {
        group.bench_function(BenchmarkId::from_parameter(sections), |b| {
            b.iter_batched_ref(
                || {
                    let document = document(sections);
                    let mut tree = WidgetTree::new();
                    let page = SingleChildScrollView::new(Markdown::document(&document));
                    tree.mount(Directionality::new(TextDirection::Ltr, page).into())
                        .expect("mount");
                    tree.layout(view).expect("layout");
                    (document, tree)
                },
                |(document, tree)| {
                    document.push(" grows");
                    tree.layout(view).expect("layout");
                },
                BatchSize::PerIteration,
            );
        });
    }
    group.finish();
}

criterion_group!(benches, push, push_and_layout);
criterion_main!(benches);
