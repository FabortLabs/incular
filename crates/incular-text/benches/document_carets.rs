//! Caret stops in a paragraph document after an edit. Each edit composes a
//! new document layout, so the first caret placed afterwards pays for the
//! stop storage as well as the line it lands on.
use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use incular_text::{TextAlign, TextEngine, TextGeometry, TextLayoutOptions, TextStyle};

fn bench(c: &mut Criterion) {
    let mut group = c.benchmark_group("document_carets");
    group.sample_size(20);
    let style = TextStyle::default();
    let options = TextLayoutOptions::new(None, TextAlign::Start);
    for lines in [100_usize, 100_000] {
        let mut engine = TextEngine::new();
        let paragraphs: Vec<String> = (0..lines).map(|line| format!("line {line}")).collect();
        let middle = lines / 2;
        let mut edits = 0_u64;
        // A document with its middle paragraph just edited.
        let mut edited = || {
            edits += 1;
            let mut paragraphs = paragraphs.clone();
            paragraphs[middle] = format!("edit {edits}");
            engine.layout_paragraphs(&paragraphs.join("\n"), &style, options)
        };
        group.bench_function(format!("lines_{lines}/first_caret"), |b| {
            b.iter_batched(
                &mut edited,
                |layout| {
                    std::hint::black_box(layout.line_caret_positions(middle).len());
                    layout
                },
                BatchSize::PerIteration,
            );
        });
        group.bench_function(format!("lines_{lines}/nearby_20"), |b| {
            b.iter_batched(
                &mut edited,
                |layout| {
                    for line in middle.saturating_sub(10)..(middle + 10).min(lines) {
                        std::hint::black_box(layout.line_caret_positions(line).len());
                    }
                    layout
                },
                BatchSize::PerIteration,
            );
        });
        let warm = edited();
        for line in 0..lines {
            let _ = warm.line_caret_positions(line);
        }
        group.bench_function(format!("lines_{lines}/warm_all"), |b| {
            b.iter(|| {
                (0..lines)
                    .map(|line| warm.line_caret_positions(line).len())
                    .sum::<usize>()
            });
        });
    }
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
