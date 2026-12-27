//! Retained memory across edited versions of a long multi-paragraph text.
//! Run this test binary alone with --nocapture for the measured numbers.

use incular_tests::alloc::LIVE;
use incular_text::{TextAlign, TextEngine, TextStyle};
use std::sync::atomic::Ordering::Relaxed;

const PARAGRAPHS: usize = 2000;
const EDITS: usize = 40;

#[test]
fn edited_document_versions_are_not_retained() {
    let style = TextStyle::default();
    let mut engine = TextEngine::new();
    let _ = engine.layout("font warmup", &style, None, TextAlign::Start);
    let mut lines: Vec<String> = (0..PARAGRAPHS)
        .map(|index| format!("{index:04}: a line of source text long enough to wrap nothing"))
        .collect();

    let before = LIVE.load(Relaxed);
    drop(engine.layout(&lines.join("\n"), &style, None, TextAlign::Start));
    let one_document = LIVE.load(Relaxed) - before;

    // Each keystroke edits one line and lays the whole text out again; no
    // caller keeps the returned layouts.
    let mut edit = |engine: &mut TextEngine, version: usize| {
        lines[version * 997 % PARAGRAPHS].push('x');
        drop(engine.layout(&lines.join("\n"), &style, None, TextAlign::Start));
    };
    // Fill the few compositions retained for prefix carry.
    for version in 0..4 {
        edit(&mut engine, version);
    }
    let warm = LIVE.load(Relaxed);
    for version in 4..EDITS {
        edit(&mut engine, version);
    }
    let growth = LIVE.load(Relaxed) - warm;
    println!(
        "DOCUMENT_VERSIONS paragraphs={PARAGRAPHS} one_document_bytes={one_document} \
         growth_over_{}_edits_bytes={growth}",
        EDITS - 4
    );
    // Only the edited paragraphs' own layouts may accumulate.
    assert!(
        growth < one_document / 8,
        "{} edited versions retained {growth} bytes; one document is {one_document}",
        EDITS - 4
    );
}

#[test]
fn editor_versions_share_the_unchanged_paragraph_index() {
    use incular_text::{TextEditingController, TextGeometry, TextLayoutOptions, TextRange};

    let style = TextStyle::default();
    let options = TextLayoutOptions::new(None, TextAlign::Start);
    let mut engine = TextEngine::new();
    // Keep shaping out of the comparison. Both paragraph layouts have
    // already appeared when the second version is composed.
    let text = "first\nsecond\n".repeat(10_000);
    let editor = TextEditingController::with_text(text);
    let _snapshot = editor.snapshot();
    engine.layout("font warmup", &style, None, TextAlign::Start);
    let before = LIVE.load(Relaxed);
    let original = engine.layout_editor(&editor, &style, options);
    let initial = LIVE.load(Relaxed) - before;

    // One caret should allocate only the pages on its lookup path.
    let before = LIVE.load(Relaxed);
    let _ = original.line_caret_positions(10_000);
    let caret = LIVE.load(Relaxed) - before;
    assert!(caret < 8 * 1024, "the first caret retained {caret} bytes");

    let middle = "first\nsecond\n".len() * 5_000;
    editor
        .replace_range_as_user_edit(TextRange::new(middle, middle + 5), "second")
        .unwrap();
    let before = LIVE.load(Relaxed);
    let edited = engine.layout_editor(&editor, &style, options);
    let added = LIVE.load(Relaxed) - before;
    assert_eq!(edited.paragraph_count(), original.paragraph_count());
    assert!(
        added < initial / 8,
        "retained {added} bytes for a middle edit to a {initial}-byte layout"
    );
}
