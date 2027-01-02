//! A long text shaped on several threads is laid out, retained, counted and
//! reported as if one thread had shaped it.
#![cfg(not(target_arch = "wasm32"))]

use incular_text::{
    FontFamily, TextAlign, TextDiagnostics, TextEngine, TextGeometry, TextLayoutOptions,
    TextLineRef, TextStyle, forget_missing_characters, register_application_font_as,
    set_missing_characters_listener, take_missing_characters,
};
use std::{cell::Cell, rc::Rc, thread};

const WORDS: [&str; 12] = [
    "office",
    "waffle",
    "gradual",
    "e\u{301}tude",
    "שלום",
    "עולם",
    "السلام",
    "नमस्ते",
    "日本語の映画",
    "ภาษาไทย",
    "👩‍👩‍👧",
    "x = [1, 2];",
];

/// `count` paragraphs of 0 to 40 words, no two alike but the empty ones.
fn mixed(count: usize) -> Vec<String> {
    let mut seed = 0x2545_f491_u32;
    let mut random = |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as usize % below
    };
    (0..count)
        .map(|index| {
            let words = match random(9) {
                0 => return String::new(),
                1 => 40,
                _ => 1 + random(12),
            };
            let words = (0..words).map(|_| WORDS[random(WORDS.len())]);
            format!("{index} {}", words.collect::<Vec<_>>().join(" "))
        })
        .collect()
}

/// What a line looks like, wherever its paragraph is.
fn look(line: TextLineRef<'_>, from: usize) -> impl PartialEq + std::fmt::Debug + use<> {
    let runs = line.runs().iter().map(|run| {
        let glyphs = run.glyphs.iter();
        let glyphs = glyphs.map(|glyph| (glyph.id, glyph.offset.x, glyph.advance));
        (run.font.id(), run.font_size, glyphs.collect::<Vec<_>>())
    });
    let range = (line.start() - from, line.end() - from);
    let from = from as u32;
    let clusters = line.clusters();
    let clusters = clusters.map(|span| (span.start - from, span.end() - from, span.left));
    (
        range,
        (line.offset(), line.width(), line.height()),
        runs.collect::<Vec<_>>(),
        clusters.collect::<Vec<_>>(),
    )
}

/// Each paragraph of `document` is what an engine lays it out as alone.
fn assert_alone(document: &impl TextGeometry, paragraphs: &[String], options: TextLayoutOptions) {
    let style = TextStyle::default();
    let mut engine = TextEngine::new();
    let mut lines = document.lines();
    let mut start = 0;
    for paragraph in paragraphs {
        let alone = engine.layout_paragraphs(paragraph, &style, options);
        for expected in alone.lines() {
            let line = lines.next().expect("a line for each of the paragraph's");
            assert_eq!(look(line, start), look(expected, 0), "{paragraph}");
            let found = carets(document, line.index(), start);
            assert_eq!(found, carets(&*alone, expected.index(), 0), "{paragraph}");
        }
        start += paragraph.len() + 1;
    }
    assert!(lines.next().is_none());
}

fn carets(document: &impl TextGeometry, line: usize, from: usize) -> Vec<(usize, f32)> {
    let stops = document.line_caret_positions(line).iter();
    stops.map(|stop| (stop.offset - from, stop.x)).collect()
}

#[test]
fn a_long_text_looks_like_its_paragraphs_laid_out_alone() {
    let paragraphs = mixed(300);
    let text = paragraphs.join("\n");
    for (width, align) in [
        (Some(260.), TextAlign::Start),
        (Some(260.), TextAlign::Justify),
        (None, TextAlign::Start),
    ] {
        let options = TextLayoutOptions::new(width, align);
        let style = TextStyle::default();
        let document = TextEngine::new().layout_paragraphs(&text, &style, options);
        assert_alone(&*document, &paragraphs, options);
        let whole = TextEngine::new().layout_with_options(&text, &style, options);
        assert_alone(&*whole, &paragraphs, options);
    }
}

#[test]
fn a_paste_between_kept_paragraphs_lands_in_its_place() {
    let paragraphs = mixed(300);
    let options = TextLayoutOptions::new(Some(260.), TextAlign::Start);
    let style = TextStyle::default();
    let (top, rest) = paragraphs.split_at(50);
    let (pasted, bottom) = rest.split_at(200);
    let mut engine = TextEngine::new();
    let before = [top, bottom].concat();
    engine.layout_paragraphs(&before.join("\n"), &style, options);
    let counted = engine.diagnostics();

    let document = engine.layout_paragraphs(&paragraphs.join("\n"), &style, options);

    assert_alone(&*document, &paragraphs, options);
    let considered = engine.diagnostics().paragraphs_considered - counted.paragraphs_considered;
    assert!((199..=201).contains(&considered), "{considered}");
    assert_eq!(pasted.len(), 200);
}

/// The work of a layout, whoever did it.
fn work(diagnostics: &TextDiagnostics) -> [u64; 5] {
    [
        diagnostics.paragraphs_considered,
        diagnostics.paragraphs_reshaped,
        diagnostics.parley_layouts_reused,
        diagnostics.shaping_runs,
        diagnostics.cache_misses,
    ]
}

#[test]
fn shared_work_is_counted_once_and_retained() {
    let paragraphs: Vec<_> = (0..1_500).map(|n| format!("Line {n} of a log")).collect();
    let text = paragraphs.join("\n");
    let options = TextLayoutOptions::new(Some(400.), TextAlign::Start);
    let style = TextStyle::default();

    let mut alone = TextEngine::new();
    for paragraph in &paragraphs {
        alone.layout_paragraphs(paragraph, &style, options);
    }
    let mut engine = TextEngine::new();
    engine.layout_paragraphs(&text, &style, options);
    let first = engine.diagnostics();
    assert_eq!(work(&first), work(&alone.diagnostics()));

    // The whole-text layout finds every paragraph retained.
    engine.layout_with_options(&text, &style, options);
    let second = engine.diagnostics();
    assert_eq!(second.shaping_runs, first.shaping_runs);
    assert_eq!(second.parley_layouts_reused, 1_500);
}

#[test]
fn a_log_that_repeats_itself_is_shaped_once_a_line() {
    let options = TextLayoutOptions::new(Some(400.), TextAlign::Start);
    let style = TextStyle::default();
    // More than one stretch of text, with new lines at its start and end.
    let new = |from: usize| (from..from + 400).map(|n| format!("Line {n} is a new one"));
    let same = std::iter::repeat_n("The line that a log repeats".to_owned(), 50_000);
    let paragraphs: Vec<_> = new(0).chain(same).chain(new(400)).collect();
    let mut engine = TextEngine::new();
    let document = engine.layout_paragraphs(&paragraphs.join("\n"), &style, options);

    let counted = engine.diagnostics();
    assert_eq!(counted.paragraphs_reshaped, 801);
    let line = |index| {
        let line: TextLineRef<'_> = document.get_line(index).expect("a line");
        (line.width(), line.end() - line.start())
    };
    for index in [0, 399, 400, 50_399, 50_400, 50_799] {
        let alone = TextEngine::new().layout_paragraphs(&paragraphs[index], &style, options);
        let expected = alone.get_line(0).expect("a line");
        assert_eq!(line(index), (expected.width(), expected.end()), "{index}");
    }
}

#[test]
fn an_engine_that_keeps_nothing_lays_out_the_same() {
    let paragraphs = mixed(300);
    let options = TextLayoutOptions::new(Some(260.), TextAlign::Start);
    let mut engine = TextEngine::new();
    engine.set_cache_byte_budget(0);
    let document = engine.layout_paragraphs(&paragraphs.join("\n"), &TextStyle::default(), options);
    assert_alone(&*document, &paragraphs, options);
}

/// Missing characters and registered fonts belong to the UI thread, so a
/// test thread of its own keeps them from the other tests.
#[test]
fn other_threads_use_and_report_to_the_fonts_of_this_one() {
    thread::spawn(|| {
        let font = include_bytes!("../../../harness/flutter/fonts/Inter-Regular.ttf");
        register_application_font_as("Only Here", font.to_vec());
        let calls = Rc::new(Cell::new(0));
        let counted = calls.clone();
        set_missing_characters_listener(move || counted.set(counted.get() + 1));
        forget_missing_characters();

        // Plane 5 is unassigned, so no font has a glyph for it.
        let mut paragraphs: Vec<_> = (0..1_500).map(|n| format!("Line {n} of a log")).collect();
        for paragraph in paragraphs.iter_mut().skip(700).step_by(100) {
            paragraph.push('\u{50005}');
        }
        let style = TextStyle {
            family: FontFamily::named("Only Here"),
            ..TextStyle::default()
        };
        let options = TextLayoutOptions::new(None, TextAlign::Start);
        let mut engine = TextEngine::new();
        assert!(engine.sync_application_fonts());
        let document = engine.layout_paragraphs(&paragraphs.join("\n"), &style, options);

        let fonts = |line| {
            let line: TextLineRef<'_> = document.get_line(line).expect("a line");
            line.runs()[0].font.clone()
        };
        for line in 0..1_500 {
            assert!(**fonts(line).bytes() == font[..], "line {line}");
        }
        assert_eq!(take_missing_characters(), ['\u{50005}']);
        assert_eq!(calls.get(), 1);
    })
    .join()
    .expect("the test's thread");
}
