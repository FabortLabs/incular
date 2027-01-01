//! `TextDocumentLayout` matches a whole-text `TextLayout` while reusing the
//! paragraphs around each edit.

use incular_text::{
    TextAlign, TextEditingController, TextEngine, TextGeometry, TextLayoutOptions, TextLineRef,
    TextOverflow, TextSelection, TextStyle,
};

fn paragraph(index: usize) -> String {
    format!("Paragraph {index}: the retained per-paragraph cache keeps warm documents cheap.")
}

fn document(paragraphs: usize) -> String {
    (0..paragraphs)
        .map(paragraph)
        .collect::<Vec<_>>()
        .join("\n")
}

fn options(width: Option<f32>) -> TextLayoutOptions {
    TextLayoutOptions::new(width, TextAlign::Start).overflow(TextOverflow::Visible)
}

/// Every line, caret stop and painted run of `document` matches `whole`.
fn assert_same_geometry(document: &impl TextGeometry, whole: &impl TextGeometry) {
    assert_eq!(document.line_count(), whole.line_count());
    assert_eq!(document.metrics(), whole.metrics());
    for (left, right) in document.lines().zip(whole.lines()) {
        assert_eq!(left.index(), right.index());
        assert_eq!(
            (left.start(), left.caret_end(), left.end()),
            (right.start(), right.caret_end(), right.end())
        );
        assert_eq!(left.baseline(), right.baseline());
        assert_eq!(
            (left.offset(), left.width()),
            (right.offset(), right.width())
        );
        assert_eq!(
            left.glyphs().collect::<Vec<_>>(),
            right.glyphs().collect::<Vec<_>>()
        );
        let spans = |line: TextLineRef<'_>| {
            line.clusters()
                .map(|span| (span.start, span.end(), span.left, span.right))
                .collect::<Vec<_>>()
        };
        assert_eq!(spans(left), spans(right));
        let painted = |line: TextLineRef<'_>| {
            line.runs()
                .iter()
                .map(|run| line.paint_origin().y + run.origin.y)
                .collect::<Vec<_>>()
        };
        assert_eq!(painted(left), painted(right));
        assert_eq!(
            document.line_caret_positions(left.index()),
            whole.line_caret_positions(right.index())
        );
    }
}

#[test]
fn edited_documents_match_a_whole_text_layout() {
    let style = TextStyle::default();
    let base = document(120);
    let removed = base.find("\nParagraph 90:").expect("paragraph 90");
    let first_break = base.find('\n').expect("a document");
    let edits = [
        base.clone(),
        format!("X{base}"),
        format!("{base}X"),
        format!("{base}\ntrailing"),
        format!("\n{base}"),
        format!("Leading line\n{base}"),
        base[first_break + 1..].to_string(),
        base[..base.len() - 10].to_string(),
        base.replacen("Paragraph 60:", "Paragraph sixty:", 1),
        base.replacen("Paragraph 60:", "Paragraph\n60:", 1),
        format!("{}{}", &base[..removed], &base[removed + 1..]),
        // Repeated paragraphs let the shared prefix and suffix overlap.
        "same\nsame\nsame\nsame".to_owned(),
        "same\nsame\nsame\nsame\nsame".to_owned(),
        "same\nsame\nsame".to_owned(),
        "same\n\nsame\nsame".to_owned(),
        "\nsame\nsame\nsame".to_owned(),
        "same\nsame\nsame\n".to_owned(),
        String::new(),
        "one paragraph".to_owned(),
        "mixed אבג direction\nשלום world".to_owned(),
    ];
    for width in [None, Some(240.)] {
        let mut engine = TextEngine::new();
        engine.layout_paragraphs(&base, &style, options(width));
        for edited in &edits {
            let document = engine.layout_paragraphs(edited, &style, options(width));
            let whole = TextEngine::new().layout_with_options(edited, &style, options(width));
            assert_same_geometry(&document, &whole);
        }
        assert!(engine.diagnostics().paragraphs_carried > 0);
    }
}

#[test]
fn an_edit_near_the_top_lays_out_only_the_edited_paragraph() {
    let mut engine = TextEngine::new();
    let style = TextStyle::default();
    let doc = document(301);
    engine.layout_paragraphs(&doc, &style, options(Some(400.)));
    for edited in [
        format!("X{doc}"),
        format!("\nX{doc}"),
        format!("\n\nX{doc}"),
    ] {
        let before = engine.diagnostics();
        engine.layout_paragraphs(&edited, &style, options(Some(400.)));
        let after = engine.diagnostics();
        assert!(
            after.paragraphs_considered - before.paragraphs_considered <= 2,
            "an edit at the top lays out at most the edited paragraphs"
        );
        assert!(after.paragraphs_carried - before.paragraphs_carried >= 300);
    }
}

#[test]
fn document_carets_follow_only_unchanged_origins_across_edits() {
    use incular_text::TextRange;
    use std::sync::Arc;

    let mut engine = TextEngine::new();
    let style = TextStyle::default();
    let editor = TextEditingController::with_text("old\n".repeat(8_300));
    let first = engine.layout_editor(&editor, &style, options(None));
    let weak = Arc::downgrade(&first);
    // Query both sides of a page group boundary in a nonsequential order.
    for line in [8_192, 4_096, 4_095, 0] {
        assert_eq!(first.line_caret_positions(line)[0].offset, line * 4);
    }
    editor
        .replace_range_as_user_edit(TextRange::new(4_096 * 4, 4_096 * 4 + 3), "new")
        .unwrap();
    let changed = engine.layout_editor(&editor, &style, options(None));
    for line in [4_095, 8_192] {
        assert!(std::ptr::eq(
            first.line_caret_positions(line),
            changed.line_caret_positions(line),
        ));
    }
    assert!(!std::ptr::eq(
        first.line_caret_positions(4_096),
        changed.line_caret_positions(4_096),
    ));
    editor
        .replace_range_as_user_edit(TextRange::new(0, 3), "longer")
        .unwrap();
    let shifted = engine.layout_editor(&editor, &style, options(None));
    assert_eq!(shifted.line_caret_positions(8_192)[0].offset, 8_192 * 4 + 3);

    // Keeping a new version must not keep its source alive. A cache miss
    // must also work once the old document has gone away.
    drop(engine);
    drop(first);
    assert!(weak.upgrade().is_none());
    assert_eq!(changed.line_caret_positions(7)[0].offset, 7 * 4);
    assert!(
        shifted
            .line_caret_positions(shifted.line_count())
            .is_empty()
    );
}

#[test]
fn edits_move_paragraphs_across_blocks_without_moving_old_snapshots() {
    use incular_text::{BoxHeightStyle, BoxWidthStyle, TextRange};

    let mut engine = TextEngine::new();
    let style = TextStyle::default();
    let options = options(Some(90.));
    let original = "message\n".repeat(780) + "last";
    let editor = TextEditingController::with_text(&original);
    let first = engine.layout_editor(&editor, &style, options);
    let mut text = original.clone();
    // Vary byte, paragraph and visual line counts independently, including
    // edits at block edges, a whole block deletion and a multi-line paste.
    for (row, remove, insert) in [
        (
            26,
            1,
            "this paragraph wraps many times on a narrow screen\n",
        ),
        (27, 0, "\nשלום world\n"),
        (256, 150, "replacement\n"),
        (0, 0, "head\n"),
        (510, 2, "near the end\n"),
        (1, 0, &"pasted\n".repeat(300)),
        (0, 130, ""),
    ] {
        let start = text
            .split_inclusive('\n')
            .take(row)
            .map(str::len)
            .sum::<usize>();
        let removed = text[start..]
            .split_inclusive('\n')
            .take(remove)
            .map(str::len)
            .sum::<usize>();
        editor
            .replace_range_as_user_edit(TextRange::new(start, start + removed), insert)
            .unwrap();
        text.replace_range(start..start + removed, insert);
        let edited = engine.layout_editor(&editor, &style, options);
        let fresh = TextEngine::new().layout_paragraphs(&text, &style, options);
        assert_same_geometry(&edited, &fresh);
        assert_eq!(edited.paragraph_count(), fresh.paragraph_count());
        assert_eq!(edited.glyph_count(), fresh.glyph_count());
        assert_eq!(edited.lines().len(), edited.line_count());
        for index in (0..edited.line_count()).step_by(31) {
            let line = fresh.line(index);
            assert_eq!(edited.line(index).start(), line.start());
            assert_eq!(
                edited.line_for_offset(line.start()),
                fresh.line_for_offset(line.start())
            );
            let viewport = |doc: &dyn TextGeometry| {
                doc.lines_between(line.top(), line.top() + 80.)
                    .map(|line| (line.index(), line.start(), line.baseline()))
                    .collect::<Vec<_>>()
            };
            assert_eq!(viewport(edited.as_ref()), viewport(fresh.as_ref()));
        }
        let range = TextRange::new(
            start.saturating_sub(1),
            (start + insert.len() + 15).min(text.len()),
        );
        let boxes = |doc: &incular_text::TextDocumentLayout| {
            doc.boxes_for_selection(
                range,
                BoxHeightStyle::IncludeLineSpacingMiddle,
                BoxWidthStyle::Max,
            )
        };
        assert_eq!(boxes(&edited), boxes(&fresh));
    }
    let unedited = TextEngine::new().layout_paragraphs(&original, &style, options);
    assert_same_geometry(&first, &unedited);
}

#[test]
fn an_unchanged_document_is_returned_whole() {
    let mut engine = TextEngine::new();
    let style = TextStyle::default();
    let doc = document(50);
    let first = engine.layout_paragraphs(&doc, &style, options(None));
    let before = engine.diagnostics();
    let second = engine.layout_paragraphs(&doc, &style, options(None));
    assert!(std::sync::Arc::ptr_eq(&first, &second));
    assert_eq!(
        engine.diagnostics().paragraphs_considered,
        before.paragraphs_considered
    );
    assert_eq!(first.paragraph_count(), 50);
}

#[test]
fn exact_match_refreshes_the_right_document_across_inputs_and_widths() {
    let mut engine = TextEngine::new();
    let style = TextStyle::default();
    let text = document(80);
    let editor = TextEditingController::with_text(&text);
    let wide = options(None);
    let narrow = options(Some(80.));
    let first = engine.layout_editor(&editor, &style, wide);
    let wrapped = engine.layout_editor(&editor, &style, narrow);
    assert!(wrapped.line_count() > first.line_count());
    for suffix in ["a", "b"] {
        engine.layout_paragraphs(&format!("{text}{suffix}"), &style, wide);
    }
    let before = engine.diagnostics();
    // The oldest entry must beat a more recent partial match and an exact
    // text match with a different policy.
    let hit = engine.layout_paragraphs(&text, &style, wide);
    assert!(std::sync::Arc::ptr_eq(&first, &hit));
    let after = engine.diagnostics();
    assert_eq!(after.documents_reused, before.documents_reused + 1);
    assert_eq!(after.cache_hits, before.cache_hits + 1);
    assert_eq!(after.paragraphs_considered, before.paragraphs_considered);
    // Evict one version. The recently used match must still be cached.
    engine.layout_paragraphs(&format!("{text}c"), &style, wide);
    let hit = engine.layout_editor(&editor, &style, wide);
    assert!(std::sync::Arc::ptr_eq(&first, &hit));
}

#[test]
fn lines_are_found_by_index_offset_and_position() {
    let mut engine = TextEngine::new();
    let style = TextStyle::default();
    let doc = "first\nsecond\n\nfourth";
    let layout = engine.layout_paragraphs(doc, &style, options(None));
    assert_eq!(layout.line_count(), 4);
    let starts: Vec<_> = layout.lines().map(|line| line.start()).collect();
    assert_eq!(starts, [0, 6, 13, 14]);
    for (index, line) in layout.lines().enumerate() {
        assert_eq!(line.index(), index);
        assert_eq!(layout.line(index).start(), line.start());
        assert_eq!(layout.line_for_offset(line.start()), index);
    }
    assert_eq!(layout.line_for_offset(3), 0);
    // A hard break belongs to no line, like Flutter's getLineBoundary.
    assert_eq!(layout.line_for_offset(5), 3);
    assert!(layout.get_line(4).is_none());
    let fourth = layout.line(3);
    assert_eq!(fourth.glyphs().next().map(|glyph| glyph.cluster), Some(14));
    assert_eq!(fourth.shaped().start, 0);
    let height = layout.metrics.line_height;
    let visible: Vec<_> = layout
        .lines_between(height * 2.5, height * 2.6)
        .map(|line| line.index())
        .collect();
    assert!(visible.contains(&2) && visible.len() <= 3, "{visible:?}");
}

/// Both layouts paint the same lines of a viewport, wherever it starts and
/// ends, also when one paragraph is taller than the viewport.
#[test]
fn a_document_layout_returns_the_same_lines_between_two_heights() {
    let long = paragraph(1).repeat(12);
    for text in [
        String::new(),
        document(40),
        format!("a\n\n{long}\nb\n{long}"),
        long,
    ] {
        for width in [None, Some(240.)] {
            let mut engine = TextEngine::new();
            let whole = engine.layout_with_options(&text, &TextStyle::default(), options(width));
            let paragraphs = engine.layout_paragraphs(&text, &TextStyle::default(), options(width));
            let height = whole.metrics.size.height;
            let step = whole.metrics.line_height * 0.4;
            let mut top = -2. * step;
            while top < height + 2. * step {
                for viewport in [0., step, 6. * step, height] {
                    let bottom = top + viewport;
                    let expected: Vec<_> = whole
                        .lines_between(top, bottom)
                        .map(|line| line.index())
                        .collect();
                    let actual: Vec<_> = paragraphs
                        .lines_between(top, bottom)
                        .map(|line| line.index())
                        .collect();
                    assert_eq!(actual, expected, "{top}..{bottom} at width {width:?}");
                }
                top += step;
            }
        }
    }
}

#[test]
fn arrow_keys_cross_paragraphs_in_a_document_layout() {
    let mut engine = TextEngine::new();
    let doc = "ab\ncd";
    let layout = engine.layout_paragraphs(doc, &TextStyle::default(), options(None));
    let controller = TextEditingController::with_text(doc);
    controller.set_selection(TextSelection::collapsed(2));
    controller.move_right_visual(&layout, false);
    assert_eq!(controller.value().selection.extent, 3);
    controller.move_left_visual(&layout, false);
    assert_eq!(controller.value().selection.extent, 2);
}

#[test]
fn visual_arrows_use_the_first_line_at_a_shared_edge() {
    let text = "abcdef\n\nghi";
    let mut engine = TextEngine::new();
    assert!(engine.register_font_bytes_as("Ahem", incular_tests::fonts::ahem()));
    let style = TextStyle::default().font_family("Ahem").font_size(14.);
    let editor = TextEditingController::with_text(text);
    let layout = engine.layout_editor(&editor, &style, options(Some(42.)));
    assert_eq!(layout.line(0).end(), 3);
    assert_eq!(layout.line(1).start(), 3);
    // At a wrap, a left arrow starts on the preceding line even with
    // downstream affinity. Starting on the next line would leave the
    // selection collapsed on the last stop of the preceding line.
    editor.set_selection(TextSelection::collapsed(3));
    editor.move_left_visual(&layout, true);
    assert_eq!(editor.selection(), TextSelection::new(3, 2));
    assert_eq!(
        editor.caret_affinity(),
        incular_text::TextAffinity::Downstream
    );
    // An empty paragraph is itself a stop, in either direction.
    editor.set_selection(TextSelection::collapsed(7));
    editor.move_right_visual(&layout, false);
    assert_eq!(editor.selection(), TextSelection::collapsed(8));
    editor.set_selection(TextSelection::collapsed(7));
    editor.move_left_visual(&layout, false);
    assert_eq!(editor.selection(), TextSelection::collapsed(6));
}

/// A whole-text layout composed after an edit matches a fresh layout of the
/// edited text, and the lines below the edit that kept their height share
/// their glyph runs with the previous layout instead of copying them.
#[test]
fn whole_text_edits_match_a_fresh_layout_and_share_runs_below_the_edit() {
    let style = TextStyle::default();
    let base = document(120);
    let middle = base.find("Paragraph 60:").expect("paragraph 60");
    let edits = [
        format!("{}X{}", &base[..middle], &base[middle..]),
        format!("{}\n{}", &base[..middle], &base[middle..]),
        base.replacen("Paragraph 60:", "P60:", 1),
        format!("X{base}"),
        format!("{base}X"),
        base[..base.len() - 10].to_string(),
        "same\nsame\nsame\nsame".to_owned(),
    ];
    for width in [None, Some(240.)] {
        for edited in &edits {
            let mut engine = TextEngine::new();
            let before = engine.layout_with_options(&base, &style, options(width));
            let after = engine.layout_with_options(edited, &style, options(width));
            let fresh = TextEngine::new().layout_with_options(edited, &style, options(width));
            assert_same_geometry(&*after, &*fresh);
            for (line, fresh_line) in after.lines.iter().zip(fresh.lines.iter()) {
                assert_eq!(line.runs.len(), fresh_line.runs.len());
                for (run, fresh_run) in line.runs.iter().zip(fresh_line.runs.iter()) {
                    assert_eq!(run.origin, fresh_run.origin);
                    assert_eq!(run.glyphs, fresh_run.glyphs);
                }
            }
            // Inserting a character mid-document keeps every line below it
            // where it was.
            if *edited == edits[0] {
                let shared = after
                    .lines
                    .iter()
                    .zip(before.lines.iter())
                    .rev()
                    .take_while(|(after, before)| std::sync::Arc::ptr_eq(&after.runs, &before.runs))
                    .count();
                assert!(
                    shared >= 59,
                    "the paragraphs below the edit share their runs: {shared}"
                );
            }
        }
    }
}

#[test]
fn shared_snapshot_edges_preserve_unicode_breaks_and_repeated_text() {
    let style = TextStyle::default();
    let mut engine = TextEngine::new();
    // Every nominal 4 KiB boundary falls inside or adjacent to a scalar.
    // Some replacements share the prefix bytes but not the entire scalar.
    let mut text = "é🙂\nம\n".repeat(1250);
    let fit = options(None);
    let mut reference = TextEngine::new();
    let initial = engine.layout_paragraphs(&text, &style, fit);
    let initial_starts = initial.lines().map(|line| line.start()).collect::<Vec<_>>();
    for (at, count, insert) in [
        (4096, 1, "ê"),
        (8192, 2000, "\n👩🏽‍💻\n"),
        (0, 0, "é🙂\nம\n"),
        (0, 10, ""),
        (4094, 0, "\n\n"),
        (4096, 2, "வரவேற்பு"),
        (0, usize::MAX, ""),
        (0, 0, "\n"),
        (0, 0, "\n\n"),
    ] {
        let start = text.floor_char_boundary(at);
        let end = text.ceil_char_boundary(start.saturating_add(count));
        text.replace_range(start..end, insert);
        let layout = engine.layout_paragraphs(&text, &style, fit);
        let fresh = reference.layout_with_options(&text, &style, fit);
        assert_eq!(layout.paragraph_count(), text.split('\n').count());
        assert_same_geometry(&layout, &fresh);
        assert!(std::sync::Arc::ptr_eq(
            &layout,
            &engine.layout_paragraphs(&text, &style, fit)
        ));
    }
    assert_eq!(
        initial.lines().map(|line| line.start()).collect::<Vec<_>>(),
        initial_starts
    );
}

#[test]
fn caret_stops_of_long_documents_match_in_any_access_order() {
    // Long enough that stops are kept in pages, with a partial last page.
    let text = document(1_100);
    let style = TextStyle::default();
    for width in [None, Some(240.)] {
        let document = TextEngine::new().layout_paragraphs(&text, &style, options(width));
        let whole = TextEngine::new().layout_with_options(&text, &style, options(width));
        let count = document.line_count();
        assert!(count > 1_024, "{count} lines");
        // Last line first, then around page edges, then everything backwards.
        let probe = [count - 1, 0, 63, 64, 65, 127, 128, count / 2, count - 2];
        for line in probe.into_iter().chain((0..count).rev()) {
            let stops = document.line_caret_positions(line);
            assert_eq!(stops, whole.line_caret_positions(line), "line {line}");
            let text_line = document.get_line(line).expect("line in range");
            assert!(!stops.is_empty());
            assert!(stops.iter().all(|stop| stop.line == line
                && (text_line.start()..=text_line.caret_end()).contains(&stop.offset)));
        }
        assert!(document.line_caret_positions(count).is_empty());
    }
}

/// An edited document takes the widest line of unchanged blocks from the
/// version before it, also when the edit removes the widest of all.
#[test]
fn the_widest_line_follows_edits() {
    use incular_text::{BoxHeightStyle, BoxWidthStyle, TextRange};

    let mut engine = TextEngine::new();
    let style = TextStyle::default();
    let editor = TextEditingController::with_text(document(600));
    let wide = "the widest line of them all, by a long way\n";
    let middle = editor.text().len() / 2;
    let start = editor.text()[middle..].find('\n').unwrap() + middle + 1;
    let edits = [
        (0, 0, ""),
        (start, 0, wide),
        (start, wide.len(), ""),
        (0, 0, wide),
        (0, 5, ""),
    ];
    for (start, removed, insert) in edits {
        editor
            .replace_range_as_user_edit(TextRange::new(start, start + removed), insert)
            .unwrap();
        let edited = engine.layout_editor(&editor, &style, options(None));
        let fresh = TextEngine::new().layout_paragraphs(&editor.text(), &style, options(None));
        let end = editor.text().len();
        let boxes = |doc: &incular_text::TextDocumentLayout| {
            doc.boxes_for_selection(
                TextRange::new(end - 20, end),
                BoxHeightStyle::Tight,
                BoxWidthStyle::Max,
            )
        };
        assert_eq!(boxes(&edited), boxes(&fresh));
    }
}
