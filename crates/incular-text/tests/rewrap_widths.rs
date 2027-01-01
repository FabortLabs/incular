//! A wrapped paragraph is laid out once for all the widths that break its
//! lines at the same places. An engine that retains nothing is the reference.

use incular_config::TextDirection;
use incular_tests::alloc::GLOBAL_ALLOCATIONS as ALLOCATIONS;
use incular_text::{TextAlign, TextEngine, TextLayout, TextLayoutOptions, TextOverflow, TextStyle};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

const PROSE: &str = "The quick brown fox jumps over the lazy dog, 12345 times \
                     before lunch; then it rests for a while.";

fn assert_same(retained: &TextLayout, fresh: &TextLayout, case: &std::fmt::Arguments<'_>) {
    assert_eq!(retained.metrics, fresh.metrics, "{case}");
    assert_eq!(retained.natural_width(), fresh.natural_width(), "{case}");
    assert_eq!(retained.overflowed, fresh.overflowed, "{case}");
    assert_eq!(
        retained.retained_source_end(),
        fresh.retained_source_end(),
        "{case}"
    );
    assert_eq!(
        format!("{:?}", retained.font_runs),
        format!("{:?}", fresh.font_runs),
        "{case}"
    );
    assert_eq!(retained.backgrounds, fresh.backgrounds, "{case}");
    assert_eq!(retained.lines.len(), fresh.lines.len(), "{case}");
    for (index, (a, b)) in retained.lines.iter().zip(fresh.lines.iter()).enumerate() {
        assert_eq!(
            (a.start, a.caret_end, a.end),
            (b.start, b.caret_end, b.end),
            "{case}"
        );
        let geometry = |line: &incular_text::TextLine| {
            [
                line.width,
                line.visible_advance,
                line.hanging_advance,
                line.offset,
                line.top,
                line.baseline,
                line.ascent,
                line.descent,
                line.unscaled_ascent,
                line.height,
            ]
            .map(f32::to_bits)
        };
        assert_eq!(geometry(a), geometry(b), "{case}");
        assert_eq!(a.clusters.len(), b.clusters.len(), "{case}");
        for (a, b) in a.clusters.iter().zip(b.clusters.iter()) {
            assert_eq!((a.range(), a.is_rtl()), (b.range(), b.is_rtl()), "{case}");
            assert_eq!((a.left, a.right), (b.left, b.right), "{case}");
        }
        assert_eq!(a.glyphs, b.glyphs, "{case}");
        assert_eq!(a.runs.len(), b.runs.len(), "{case}");
        for (a, b) in a.runs.iter().zip(b.runs.iter()) {
            assert_eq!(a.font.id(), b.font.id(), "{case}");
            assert_eq!(a.font_size.to_bits(), b.font_size.to_bits(), "{case}");
            assert_eq!((a.origin, &a.glyphs), (b.origin, &b.glyphs), "{case}");
        }
        assert_eq!(
            retained.line_caret_positions(index),
            fresh.line_caret_positions(index),
            "{case}"
        );
    }
}

/// Widths about two pixels apart, and those on each side of every line's
/// exact advance, where a line starts or stops fitting.
fn widths(engine: &mut TextEngine, text: &str, style: &TextStyle) -> Vec<f32> {
    let mut widths: Vec<f32> = (0..60).map(|step| 4. + step as f32 * 2.03).collect();
    for width in [40., 90., 200.] {
        let layout = engine.layout(text, style, Some(width), TextAlign::Start);
        // Text on one line stays there at exactly its own width, which the
        // sum of its advances can exceed by a rounding step.
        if layout.lines.len() == 1 {
            continue;
        }
        for line in layout.lines.iter() {
            for edge in [line.width, line.visible_advance] {
                widths.extend([edge.next_down(), edge, edge.next_up(), edge + 0.01]);
            }
        }
        let widest = layout.metrics.size.width;
        widths.extend([widest.next_down(), widest, widest.next_up()]);
    }
    widths
}

#[test]
fn a_layout_kept_across_widths_matches_a_fresh_one_at_each() {
    let texts = [
        PROSE,
        "Trailing spaces   hang   past   the   end   ",
        "Incomprehensibilities Pneumonoultramicroscopicsilicovolcanoconiosis end",
        "office affluent waffle shuffle ff\u{200c}i ffi",
        "中文字符可以在任何地方换行，标点除外。Mixed with Latin words 混合文本。",
        "👩‍👩‍👧 family 🎉🎉🎉 emoji 🇮🇳🇮🇳 flags and e\u{301}te\u{301} marks",
        "no\u{a0}break\u{a0}space and\u{2003}em\u{2003}spaces\u{3000}and\ttabs\there",
        "a soft\u{ad}hyphen in hyphen\u{ad}ation and zero\u{200b}width\u{200b}space",
        "Latin then עברית מימין לשמאל and latin again",
        "עברית מימין לשמאל בלבד עם מילים",
        "हिन्दी देवनागरी लिपि पाठ mixed with words",
        "two hard\nbroken lines that also wrap\n\nand end\n",
    ];
    let styles = [
        TextStyle::default(),
        TextStyle::default()
            .letter_spacing(1.3)
            .word_spacing(Some(4.))
            .background_color(incular_core::Color::BLACK),
        TextStyle::default().letter_spacing(-1.5),
        TextStyle::default().word_spacing(Some(-9.)),
        TextStyle::default().size(9.7).line_height_multiplier(1.6),
    ];
    let base = |width| TextLayoutOptions::new(Some(width), TextAlign::Start);
    let policies: [&dyn Fn(f32) -> TextLayoutOptions; 7] = [
        &base,
        &|width| base(width).text_direction(TextDirection::Ltr),
        &|width| base(width).max_lines(Some(2)),
        &|width| {
            base(width)
                .max_lines(Some(3))
                .overflow(TextOverflow::Ellipsis)
        },
        &|width| {
            base(width)
                .max_lines(Some(9))
                .overflow(TextOverflow::Visible)
        },
        &|width| TextLayoutOptions::new(Some(width), TextAlign::Justify),
        &|width| TextLayoutOptions::new(Some(width), TextAlign::Center),
    ];
    let mut measuring = TextEngine::new();
    let mut reference = TextEngine::new();
    reference.set_cache_byte_budget(0);
    let mut reused = 0;
    for text in texts {
        for (style_index, style) in styles.iter().enumerate() {
            let widths = widths(&mut measuring, text, style);
            for (policy, options) in policies.iter().enumerate() {
                // Everything in every style, and the other policies in one.
                if style_index > 0 && policy > 0 {
                    continue;
                }
                let mut engine = TextEngine::new();
                // Every width in the plain case and a third of them in others.
                // A document needs a new reference engine for each layout.
                let every = match (text.contains('\n'), style_index + policy) {
                    (true, _) => 9,
                    (false, 0) => 1,
                    (false, _) => 3,
                };
                for &width in widths.iter().step_by(every) {
                    let options = options(width);
                    let retained = engine.layout_with_options(text, style, options);
                    // A document pins its paragraphs past any budget.
                    let fresh = if text.contains('\n') {
                        TextEngine::new().layout_with_options(text, style, options)
                    } else {
                        reference.layout_with_options(text, style, options)
                    };
                    assert_same(
                        &retained,
                        &fresh,
                        &format_args!("{text:?} style {style_index} {options:?}"),
                    );
                }
                let diagnostics = engine.diagnostics();
                if policy >= 5 && !text.contains('\n') {
                    // Only the widths that fit all of it on a line are alike.
                    assert_eq!(engine_wrapped_reuses(text, style, options), 0);
                }
                reused += diagnostics.width_reuses;
            }
        }
    }
    assert_eq!(reference.diagnostics().width_reuses, 0);
    assert!(reused > 1000, "{reused} layouts reused");
}

/// Reuses among widths at which `text` wraps.
fn engine_wrapped_reuses(
    text: &str,
    style: &TextStyle,
    options: &dyn Fn(f32) -> TextLayoutOptions,
) -> u64 {
    let mut engine = TextEngine::new();
    for step in 0..20 {
        engine.layout_with_options(text, style, options(60. + step as f32 / 8.));
    }
    engine.diagnostics().width_reuses
}

#[test]
fn small_width_changes_neither_break_nor_allocate() {
    let style = TextStyle::default();
    let mut engine = TextEngine::new();
    let first = engine.layout(PROSE, &style, Some(300.), TextAlign::Start);
    assert!(first.lines.len() > 1);
    let widest = first
        .lines
        .iter()
        .map(|line| line.visible_advance)
        .fold(0., f32::max);
    let same = |engine: &mut TextEngine, width| {
        Arc::ptr_eq(
            &engine.layout(PROSE, &style, Some(width), TextAlign::Start),
            &first,
        )
    };
    let at = widest + 0.1;
    assert!(same(&mut engine, at));
    let broken = engine.diagnostics().shapes_reused;
    let before = ALLOCATIONS.load(Relaxed);
    for step in 0..50 {
        assert!(same(&mut engine, at + step as f32 / 100.));
    }
    assert_eq!(ALLOCATIONS.load(Relaxed) - before, 0);
    assert_eq!(engine.diagnostics().shapes_reused, broken);
    // Too narrow for the longest line, so it has to break again.
    assert!(!same(&mut engine, widest - 0.1));
    assert_eq!(engine.diagnostics().shapes_reused, broken + 1);
}

#[test]
fn alternating_widths_keep_their_layouts() {
    let style = TextStyle::default();
    let mut engine = TextEngine::new();
    let widths = [90., 150., 220., 300.];
    let layouts = widths.map(|width| engine.layout(PROSE, &style, Some(width), TextAlign::Start));
    for _ in 0..3 {
        for (width, layout) in widths.into_iter().zip(&layouts) {
            let again = engine.layout(PROSE, &style, Some(width), TextAlign::Start);
            assert!(Arc::ptr_eq(&again, layout), "{width}");
        }
    }
    assert_eq!(engine.diagnostics().cache_misses, widths.len() as u64);
}

#[test]
fn a_document_past_the_budget_keeps_only_its_last_width() {
    let style = TextStyle::default();
    let text = vec![PROSE; 50]
        .iter()
        .enumerate()
        .map(|(index, prose)| format!("{index} {prose}"))
        .collect::<Vec<_>>()
        .join("\n");
    let retained = |sweeps: &[f32]| {
        let mut engine = TextEngine::new();
        engine.set_cache_byte_budget(64 << 10);
        for &width in sweeps {
            engine.layout(&text, &style, Some(width), TextAlign::Start);
        }
        engine.cache_bytes()
    };
    let once = retained(&[200.]);
    assert!(once > 64 << 10, "the document fits: {once}");
    let swept = retained(&[320., 300., 280., 260., 240., 220., 200.]);
    assert!(swept <= once * 5 / 4, "{swept} bytes after {once}");
}
