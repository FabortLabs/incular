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

    // Repainting a committed editor after a few keystrokes. Keep several
    // similar versions in the layout cache, with the current one first.
    for rows in [10, 10_000] {
        use incular_text::{TextEditingController, TextRange};

        let text =
            "This line of a long document shares a text layout with its neighbors.\n".repeat(rows);
        let editor = TextEditingController::with_text(text);
        let mut engine = TextEngine::new();
        let options = TextLayoutOptions::new(None, TextAlign::Start);
        for replacement in ["a", "b", "c", "d"] {
            editor
                .replace_range_as_user_edit(TextRange::new(0, 1), replacement)
                .unwrap();
            engine.layout_editor(&editor, &style, options);
        }
        group.bench_function(BenchmarkId::new("editor_cache_hit", rows), |b| {
            b.iter(|| engine.layout_editor(std::hint::black_box(&editor), &style, options))
        });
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

    // Paragraphs of a pane whose edge is dragged: 40 px out and back, so
    // most steps move no word of a short paragraph to another line. The
    // steps are thirds of a pixel off each time around, so no width repeats
    // until long after the last layout for it is gone.
    for sentences in [1, 4, 16] {
        let sample = "The quick brown fox jumps over the lazy dog. ".repeat(sentences);
        for (case, align) in [("start", TextAlign::Start), ("center", TextAlign::Center)] {
            let id = BenchmarkId::new(format!("drag_width_{case}"), sentences);
            group.bench_function(id, |b| {
                let mut engine = TextEngine::new();
                let mut step = 0_u32;
                b.iter(|| {
                    step = step.wrapping_add(1);
                    let (round, at) = (step / 80 % 997, step % 80);
                    let width = 240. + at.min(80 - at) as f32 + round as f32 / 1000.;
                    engine.layout(std::hint::black_box(&sample), &style, Some(width), align)
                })
            });
        }
    }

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

// An edit followed by layout, including disposal of the oldest retained
// document. Cycle through more versions than the engine keeps so this
// cannot turn into a benchmark of exact document cache hits.
fn editor_layout(c: &mut Criterion) {
    use incular_text::{TextEditingController, TextRange};

    let mut group = c.benchmark_group("editor_layout");
    let style = TextStyle::default();
    let options = TextLayoutOptions::new(None, TextAlign::Start);
    for count in [1, 100, 10_000, 100_000] {
        let text = "message\n".repeat(count - 1) + "message";
        let editor = TextEditingController::with_text(text);
        let mut engine = TextEngine::new();
        engine.layout_editor(&editor, &style, options);
        let first = count / 2 * "message\n".len();
        let mut replacements = ["a", "b", "c", "d", "e", "f", "g", "h"].into_iter().cycle();
        group.bench_function(BenchmarkId::new("replace_middle", count), |b| {
            b.iter(|| {
                editor
                    .replace_range_as_user_edit(
                        TextRange::new(first, first + 1),
                        replacements.next().unwrap(),
                    )
                    .unwrap();
                std::hint::black_box(engine.layout_editor(&editor, &style, options))
            })
        });
    }
    group.finish();
}

criterion_group!(benches, bench, extended_bench, editor_layout);
criterion_main!(benches);
