//! Work in a long editor that should not grow with its length: converting
//! caret positions to UTF-16, a cold layout, the first box of the `Max`
//! width after an edit, and a long paste.
use criterion::{BatchSize, BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use incular_text::{
    BoxHeightStyle, BoxWidthStyle, TextAffinity, TextAlign, TextEditingController, TextEngine,
    TextLayoutOptions, TextRange, TextSelection, TextStyle,
};
use std::hint::black_box;

fn utf16_carets(c: &mut Criterion) {
    let mut group = c.benchmark_group("utf16_carets");
    for (name, piece) in [
        ("ascii", "hello world "),
        ("tamil", "தமிழ் உரை "),
        ("emoji", "a👨‍👩‍👧 b "),
    ] {
        for len in [64, 65_536, 10 << 20] {
            let editor = TextEditingController::with_text(piece.repeat(len / piece.len() + 1));
            editor.set_selection(TextSelection::collapsed(0));
            editor.insert("x");
            let text = editor.text();
            let byte = text.floor_char_boundary(text.len() * 9 / 10);
            let units = text[..byte].encode_utf16().count();
            editor.set_selection(TextSelection::collapsed(byte));
            group.bench_function(BenchmarkId::new(format!("{name}/to_utf16"), len), |b| {
                b.iter(|| black_box(&editor).flutter_selection())
            });
            group.bench_function(BenchmarkId::new(format!("{name}/from_utf16"), len), |b| {
                b.iter(|| editor.set_flutter_caret_utf16(black_box(units), TextAffinity::Upstream))
            });
        }
    }
    group.finish();
}

fn layouts(c: &mut Criterion) {
    let style = TextStyle::default();
    let options = TextLayoutOptions::new(Some(300.), TextAlign::Start);
    let mut group = c.benchmark_group("long_documents");
    group.sample_size(20);
    for (lines, line) in [
        (1_000, "message".to_owned()),
        (100_000, "message".to_owned()),
        (500, "word ".repeat(1_600)),
    ] {
        let editor = TextEditingController::with_text(format!("{line}\n").repeat(lines));
        let _ = editor.snapshot();
        group.bench_function(format!("cold/{lines}x{}", line.len()), |b| {
            b.iter_batched(
                || {
                    let mut engine = TextEngine::new();
                    engine.layout_paragraphs(&line, &style, options);
                    engine
                },
                |mut engine| engine.layout_editor(&editor, &style, options),
                BatchSize::PerIteration,
            )
        });
    }
    // No line is like another, so every one is shaped.
    for lines in [100, 1_000, 10_000] {
        let text = (0..lines)
            .map(|index| format!("Line {index} of an office log that shapes each of its words\n"))
            .collect::<String>();
        group.throughput(Throughput::Bytes(text.len() as u64));
        group.bench_function(BenchmarkId::new("distinct", lines), |b| {
            b.iter_batched(
                || {
                    let mut engine = TextEngine::new();
                    engine.layout_paragraphs("warm", &style, options);
                    engine
                },
                |mut engine| {
                    let layout = engine.layout_paragraphs(&text, &style, options);
                    (engine, layout)
                },
                BatchSize::PerIteration,
            )
        });
    }
    // A log with a few new lines before the one it repeats.
    let log = (0..120)
        .map(|line| format!("line {line}: {}\n", "unique words ".repeat(8)))
        .chain(std::iter::repeat_n(
            "common repeated log line\n".to_owned(),
            100_000,
        ))
        .collect::<String>();
    group.throughput(Throughput::Bytes(log.len() as u64));
    group.bench_function("repeated_log", |b| {
        b.iter_batched(
            || {
                let mut engine = TextEngine::new();
                engine.layout_paragraphs("warm", &style, options);
                engine
            },
            |mut engine| {
                let layout = engine.layout_paragraphs(&log, &style, options);
                (engine, layout)
            },
            BatchSize::PerIteration,
        )
    });
    for lines in [20, 1_000, 100_000] {
        let line = "some words that wrap over two or more lines in here\n";
        let editor = TextEditingController::with_text(line.repeat(lines));
        editor.set_selection(TextSelection::collapsed(line.len() * (lines / 2)));
        let mut engine = TextEngine::new();
        let mut layout = || {
            editor.insert("x");
            let layout = engine.layout_editor(&editor, &style, options);
            editor.delete_backward();
            layout
        };
        let widest = |layout: &incular_text::TextDocumentLayout| {
            layout.boxes_for_selection(
                TextRange::new(0, 5),
                BoxHeightStyle::Tight,
                BoxWidthStyle::Max,
            )
        };
        widest(&layout());
        group.bench_function(BenchmarkId::new("max_width_after_edit", lines), |b| {
            b.iter_batched(
                &mut layout,
                |layout| (widest(&layout), layout),
                BatchSize::PerIteration,
            )
        });
    }
    group.finish();
}

fn pastes(c: &mut Criterion) {
    let document = "abcdefg\n".repeat(1 << 17);
    let middle = TextRange::new(document.len() / 2, document.len() / 2);
    let mut group = c.benchmark_group("paste");
    group.sample_size(20);
    for len in [1, 65_536, 1 << 20, 16 << 20] {
        let paste = "pasted text ".repeat(len / 12 + 1)[..len].to_owned();
        group.throughput(Throughput::Bytes(len as u64));
        group.bench_function(BenchmarkId::from_parameter(len), |b| {
            b.iter_batched(
                || {
                    let editor = TextEditingController::with_text(document.as_str());
                    let snapshot = editor.snapshot();
                    (editor, snapshot)
                },
                |(editor, snapshot)| {
                    editor.replace_range_as_user_edit(middle, &paste).unwrap();
                    (editor, snapshot)
                },
                BatchSize::PerIteration,
            )
        });
    }
    group.finish();
}

criterion_group!(benches, utf16_carets, layouts, pastes);
criterion_main!(benches);
