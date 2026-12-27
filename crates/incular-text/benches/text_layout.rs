//! Parley-backed text layout cost: cold shaping versus warm cache hits.
use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use incular_text::{TextAlign, TextEngine, TextLayoutOptions, TextOverflow, TextStyle};

fn paragraph() -> String {
    "The quick brown fox jumps over the lazy dog. ".repeat(40)
}

fn large_document() -> String {
    (0..200)
        .map(|index| format!("Paragraph {index}: lorem ipsum dolor sit amet. "))
        .collect()
}

fn bidi_sample() -> String {
    "Hello שלום مرحبا world 123 עברית text".repeat(8)
}

fn bench(c: &mut Criterion) {
    let mut group = c.benchmark_group("text_layout");
    let style = TextStyle::default();

    let options = TextLayoutOptions::new(Some(160.), TextAlign::Start)
        .soft_wrap(false)
        .max_lines(Some(1))
        .overflow(TextOverflow::Ellipsis);
    for len in [128, 1024] {
        let sample = "W".repeat(len);
        group.bench_function(BenchmarkId::new("single_line_ellipsis", len), |b| {
            let mut engine = TextEngine::new();
            engine.set_cache_byte_budget(0);
            b.iter(|| engine.layout_with_options(&sample, &style, options));
        });
    }

    // Adjacent highlighted tokens on a single line. Alternating colors
    // prevent the single-style shortcut, even for the same typeface.
    for (case, token, count) in [
        ("highlight_ltr", "abc ", 4),
        ("highlight_ltr", "abc ", 2048),
        ("highlight_ltr", "abc ", 8192),
        ("highlight_rtl", "אבג ", 2048),
        ("highlight_bidi", "aאב ", 1024),
    ] {
        use incular_core::Color;
        use incular_text::StyledTextRun;

        let text = token.repeat(count);
        let colors = [
            Color::rgba(240, 150, 40, 255),
            Color::rgba(105, 180, 210, 255),
        ];
        let runs: Vec<_> = (0..count)
            .map(|i| StyledTextRun {
                text: token.to_owned(),
                style: TextStyle::default().background_color(colors[i % 2]),
                range: i * token.len()..(i + 1) * token.len(),
            })
            .collect();
        let options = TextLayoutOptions::new(None, TextAlign::Start);
        let mut engine = TextEngine::new();
        group.bench_function(BenchmarkId::new(case, count), |b| {
            b.iter(|| engine.layout_runs_with_options(&text, &runs, options))
        });
    }

    // Alternating directions create many short visual runs on one line.
    for pairs in [128, 2048] {
        let sample = "aא".repeat(pairs);
        group.bench_function(BenchmarkId::new("alternating_bidi", pairs), |b| {
            let mut engine = TextEngine::new();
            engine.set_cache_byte_budget(0);
            b.iter(|| engine.layout(&sample, &style, None, TextAlign::Start));
        });
    }

    for (name, sample) in [
        ("short_label", "OK".to_string()),
        ("paragraph", paragraph()),
        ("large_document", large_document()),
        ("mixed_scripts_bidi", bidi_sample()),
    ] {
        group.bench_with_input(
            BenchmarkId::new("cold_layout", name),
            &sample,
            |b, sample| {
                b.iter_batched(
                    TextEngine::new,
                    |engine| {
                        let mut engine = engine;
                        engine.layout(sample, &style, Some(400.), TextAlign::Start)
                    },
                    criterion::BatchSize::SmallInput,
                );
            },
        );

        group.bench_with_input(
            BenchmarkId::new("warm_cache_hit", name),
            &sample,
            |b, sample| {
                let mut engine = TextEngine::new();
                engine.layout(sample, &style, Some(400.), TextAlign::Start);
                b.iter(|| {
                    std::hint::black_box(engine.layout(
                        std::hint::black_box(sample),
                        &style,
                        Some(400.),
                        TextAlign::Start,
                    ))
                });
            },
        );
    }

    // Labels and wrapped paragraphs are retained in separate pools, and an
    // application fills both.
    group.bench_function("warm_cache_hit/paragraph_beside_label", |b| {
        let sample = paragraph();
        let mut engine = TextEngine::new();
        engine.layout("OK", &style, Some(400.), TextAlign::Start);
        engine.layout(&sample, &style, Some(400.), TextAlign::Start);
        b.iter(|| {
            engine.layout(
                std::hint::black_box(&sample),
                &style,
                Some(400.),
                TextAlign::Start,
            )
        });
    });
    group.finish();
}

fn document(paragraphs: usize) -> String {
    (0..paragraphs)
        .map(|index| {
            format!(
                "Paragraph {index}: the retained per-paragraph cache keeps warm documents cheap."
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn edited_document(paragraphs: usize) -> String {
    let mut lines: Vec<String> = (0..paragraphs)
        .map(|index| {
            format!(
                "Paragraph {index}: the retained per-paragraph cache keeps warm documents cheap."
            )
        })
        .collect();
    let middle = paragraphs / 2;
    lines[middle] = format!("EDITED paragraph {middle}: only this line is new.");
    lines.join("\n")
}

fn sized_sample(chars: usize, seed: &str) -> String {
    if chars <= seed.len() {
        return seed[..chars].to_string();
    }
    let mut out = String::with_capacity(chars);
    while out.len() < chars {
        out.push_str(seed);
        out.push(' ');
    }
    out.truncate(chars);
    out
}

fn extended_bench(c: &mut Criterion) {
    let mut group = c.benchmark_group("text_document");
    let style = TextStyle::default();

    // A new engine with the platform's fonts, as each UI thread makes.
    group.bench_function("new_engine", |b| b.iter(TextEngine::new));

    // Size ladder on ASCII prose.
    for chars in [10usize, 100, 1_000, 10_000, 100_000] {
        let sample = sized_sample(chars, "the quick brown fox jumps over the lazy dog");
        group.bench_with_input(
            criterion::BenchmarkId::new("cold_ascii", chars),
            &sample,
            |b, sample| {
                b.iter_batched(
                    TextEngine::new,
                    |engine| {
                        let mut engine = engine;
                        engine.layout(sample, &style, Some(400.), TextAlign::Start)
                    },
                    criterion::BatchSize::SmallInput,
                );
            },
        );
    }

    // Script coverage at ~4k chars.
    for (name, sample) in [
        ("latin_prose", paragraph()),
        ("cjk_mixed", "Hello 世界 mixed 中英文 text 🎉".repeat(120)),
        (
            "arabic_rtl",
            "النص العربي يكتمل من اليمين إلى اليسار ".repeat(90),
        ),
        ("indic", "हिन्दी देवनागरी लिपि पाठ ".repeat(140)),
        ("emoji_heavy", "🎉🚀🌈👍💡 ".repeat(400)),
    ] {
        group.bench_with_input(
            criterion::BenchmarkId::new("cold_scripts", name),
            &sample,
            |b, sample| {
                b.iter_batched(
                    TextEngine::new,
                    |engine| {
                        let mut engine = engine;
                        engine.layout(sample, &style, Some(400.), TextAlign::Start)
                    },
                    criterion::BatchSize::SmallInput,
                );
            },
        );
    }

    // Document scenarios: cold / warm / single-paragraph edit.
    group.bench_function("document_300_cold", |b| {
        b.iter_batched(
            TextEngine::new,
            |engine| {
                let mut engine = engine;
                engine.layout(&document(300), &style, Some(480.), TextAlign::Start)
            },
            criterion::BatchSize::SmallInput,
        );
    });
    group.bench_function("document_300_warm", |b| {
        let mut engine = TextEngine::new();
        let doc = document(300);
        engine.layout(&doc, &style, Some(480.), TextAlign::Start);
        b.iter(|| {
            std::hint::black_box(engine.layout(
                std::hint::black_box(&doc),
                &style,
                Some(480.),
                TextAlign::Start,
            ))
        });
    });
    group.bench_function("document_300_single_edit", |b| {
        let mut engine = TextEngine::new();
        let doc = document(300);
        engine.layout(&doc, &style, Some(480.), TextAlign::Start);
        let edited = edited_document(300);
        b.iter(|| {
            std::hint::black_box(engine.layout(
                std::hint::black_box(&edited),
                &style,
                Some(480.),
                TextAlign::Start,
            ))
        });
    });

    // Width change: reports current behavior (width participates in the
    // layout key, so this reshapes; keep this benchmark intentionally small
    // enough for normal local runs.
    group.bench_function("document_300_width_change", |b| {
        let mut engine = TextEngine::new();
        let doc = document(300);
        let mut width = 480f32;
        engine.layout(&doc, &style, Some(width), TextAlign::Start);
        b.iter(|| {
            width = if width > 500. { 480. } else { 520. };
            std::hint::black_box(engine.layout(
                std::hint::black_box(&doc),
                &style,
                Some(std::hint::black_box(width)),
                TextAlign::Start,
            ))
        });
    });

    // Color-only mutation must be a pure cache hit.
    group.bench_function("color_only_change", |b| {
        let plain = style.clone();
        let mut colored = style.clone();
        colored.color = incular_core::Color::rgba(255, 0, 0, 255);
        let mut engine = TextEngine::new();
        engine.layout(&paragraph(), &plain, None, TextAlign::Start);
        let mut flip = false;
        b.iter(|| {
            flip = !flip;
            std::hint::black_box(engine.layout(
                std::hint::black_box(paragraph().as_str()),
                if flip { &colored } else { &plain },
                None,
                TextAlign::Start,
            ))
        });
    });
    group.finish();
}

criterion_group!(benches, bench, extended_bench);
criterion_main!(benches);
