use std::sync::Arc;

use incular_text::{TextAlign, TextEngine, TextLayoutOptions, TextOverflow, TextStyle};

#[test]
fn sensitive_wrapped_geometry_does_not_enter_or_reuse_any_text_pool() {
    let mut engine = TextEngine::new();
    let text = "•••W•••";
    let style = TextStyle::default();
    let options = TextLayoutOptions::new(Some(20.), TextAlign::Start);

    let first = engine.layout_ephemeral(text, &style, options);
    let second = engine.layout_ephemeral(text, &style, options);
    assert!(first.lines.len() > 1, "exercise the wrapped shaping pool");
    assert_eq!(first.metrics, second.metrics);
    assert!(!Arc::ptr_eq(&first, &second));
    assert_eq!(engine.diagnostics().shapes_reused, 0);
    assert_eq!(engine.diagnostics().cache_hits, 0);

    let ordinary = engine.layout_with_options(text, &style, options);
    assert_eq!(ordinary.metrics, first.metrics);
    assert_eq!(engine.diagnostics().shapes_reused, 0);
    assert!(Arc::ptr_eq(
        &ordinary,
        &engine.layout_with_options(text, &style, options),
    ));
    let retained_before = engine.diagnostics();
    let fresh = engine.layout_ephemeral(text, &style, options);
    assert!(!Arc::ptr_eq(&ordinary, &fresh));
    let retained_after = engine.diagnostics();
    assert_eq!(retained_before.cache_hits, retained_after.cache_hits);
    assert_eq!(retained_before.shapes_reused, retained_after.shapes_reused);
}

#[test]
fn ephemeral_overflow_candidates_preserve_geometry_without_layout_pool_reads() {
    let mut engine = TextEngine::new();
    let text = "••W••••••••••••";
    let style = TextStyle::default();
    let options = TextLayoutOptions::new(Some(32.), TextAlign::Start)
        .max_lines(Some(1))
        .overflow(TextOverflow::Ellipsis);
    let ephemeral = engine.layout_ephemeral(text, &style, options);
    assert!(ephemeral.overflowed);
    assert_eq!(ephemeral.lines.len(), 1);
    let ordinary = engine.layout_with_options(text, &style, options);
    assert_eq!(ordinary.metrics, ephemeral.metrics);
    assert_eq!(engine.diagnostics().cache_hits, 0);
    assert_eq!(engine.diagnostics().shapes_reused, 0);
}
