//! Selection-span projection: synthetic merge coverage plus shaped
//! tiling evidence.
//!
//! The synthetic cases below are algorithm coverage for the merge, not
//! shaping evidence: hand-built spans exercise gaps the shaper has not
//! been observed to produce. The mixed-direction case asserts what
//! shaping actually emits.

use incular_text::{
    TextAlign, TextClusterSpan, TextEngine, TextLayoutOptions, TextLine, TextStyle,
};
use std::sync::Arc;

fn synthetic_line(spans: &[(u32, u32, f32, f32)]) -> TextLine {
    TextLine {
        runs: Arc::new([]),
        glyphs: Arc::new([]),
        clusters: spans
            .iter()
            .map(|&(start, end, left, right)| TextClusterSpan::new(start..end, left, right, false))
            .collect(),
        width: 40.,
        visible_advance: 40.,
        hanging_advance: 0.,
        offset: 0.,
        top: 0.,
        baseline: 0.,
        ascent: 0.,
        descent: 0.,
        unscaled_ascent: 0.,
        height: 0.,
        start: 0,
        caret_end: 10,
        end: 10,
    }
}

#[test]
fn synthetic_disjoint_spans_stay_separate() {
    // Algorithm coverage only: full tilings join edge-to-edge, but
    // selected subsets of mixed-direction lines genuinely gap, as the
    // prefix regression below proves against shaped output.
    let line = synthetic_line(&[(0, 2, 0., 10.), (2, 4, 10., 20.), (8, 10, 30., 40.)]);
    assert_eq!(line.selection_spans(0, 10), vec![(0., 20.), (30., 40.)]);
    assert_eq!(line.selection_spans(0, 4), vec![(0., 20.)]);
    // A range splitting clusters snaps to whole spans on both sides.
    assert_eq!(line.selection_spans(3, 9), vec![(10., 20.), (30., 40.)]);
    // A range inside the gap selects nothing visible.
    assert!(line.selection_spans(4, 8).is_empty());
    // Collapsed ranges select nothing.
    assert!(line.selection_spans(2, 2).is_empty());
}

#[test]
fn span_edges_reject_empty_reversed_and_out_of_line_ranges() {
    let line = synthetic_line(&[(0, 2, 0., 10.), (2, 4, 10., 20.), (8, 10, 30., 40.)]);
    // Collapsed, even inside a cluster, highlights nothing; carets are
    // a separate path.
    assert!(line.selection_spans(1, 1).is_empty());
    assert!(line.selection_spans(3, 3).is_empty());
    // Reversed ranges are empty by policy; callers normalize first.
    assert!(line.selection_spans(4, 0).is_empty());
    assert!(line.selection_spans(10, 2).is_empty());
    // Ranges outside the line select nothing on it.
    assert!(line.selection_spans(20, 30).is_empty());
    assert!(line.selection_spans(4, 8).is_empty());
}

#[test]
fn partial_cluster_range_expands_to_whole_clusters() {
    // Gapped clusters keep a range splitting both sides separate while
    // each side expands to its full shaped span: there are no visual
    // edges inside a cluster to resolve to, including across a
    // multi-grapheme ligature.
    let line = synthetic_line(&[(0, 3, 0., 9.), (4, 6, 15., 20.)]);
    assert_eq!(line.selection_spans(1, 5), vec![(0., 9.), (15., 20.)]);
    // A range fully inside one cluster still yields that cluster.
    assert_eq!(line.selection_spans(1, 2), vec![(0., 9.)]);
}

#[test]
fn synthetic_empty_line_yields_caret_point() {
    let line = TextLine {
        runs: Arc::new([]),
        glyphs: Arc::new([]),
        clusters: Arc::new([]),
        width: 0.,
        visible_advance: 0.,
        hanging_advance: 0.,
        offset: 5.,
        top: 0.,
        baseline: 0.,
        ascent: 0.,
        descent: 0.,
        unscaled_ascent: 0.,
        height: 0.,
        start: 0,
        caret_end: 0,
        end: 0,
    };
    // Collapsed yields nothing even on an empty line: carets render
    // through caret stops, never through highlight spans.
    assert!(line.selection_spans(0, 0).is_empty());
    // A nonempty range covering the empty line yields its caret point.
    assert_eq!(line.selection_spans(0, 1), vec![(5., 5.)]);
    assert!(line.selection_spans(1, 1).is_empty());
}

#[test]
fn wrapped_mixed_runs_keep_clusters_local_to_each_line() {
    let mut engine = TextEngine::new();
    let source = "office שלום affine لا ".repeat(20);
    let layout = engine.layout(&source, &TextStyle::default(), Some(320.), TextAlign::Start);
    assert!(layout.lines.len() > 2);
    for line in layout.lines.iter() {
        let mut ranges: Vec<_> = line.clusters.iter().map(TextClusterSpan::range).collect();
        ranges.sort_unstable_by_key(|range| range.start);
        let mut end = line.start;
        for range in ranges {
            assert_eq!(range.start, end);
            end = range.end;
        }
        assert_eq!(end, line.caret_end);
    }
}

#[test]
fn shaped_mixed_line_tiles_contiguously() {
    // Shaping evidence: one LTR/RTL paragraph tiles its ink without
    // gaps, so single ranges merge to one segment here. Disjoint
    // visuals are absent from shaped output, not lost in extraction.
    let mut engine = TextEngine::new();
    // Flutter 3.41.7 painting/text_painter.dart:41 kDefaultFontSize = 14.0; the
    // geometry pinned below was measured at 16.0, so the size is explicit.
    let layout = engine.layout_with_options(
        "hi שלום bye",
        &TextStyle::default().font_size(16.0),
        TextLayoutOptions::new(Some(300.), TextAlign::Start).soft_wrap(false),
    );
    let line = &layout.lines[0];
    assert!(!line.clusters.is_empty());
    let mut previous = line.offset;
    for span in line.clusters.iter() {
        assert!(
            (span.left - previous).abs() < 0.01,
            "gap or overlap at span {span:?}"
        );
        assert!(span.left <= span.right);
        previous = span.right;
    }
    assert!((previous - (line.offset + line.width)).abs() < 0.01);
    // A cross-run range projects to the exact covered union, one segment.
    let projected = line.selection_spans(2, 12);
    assert_eq!(projected.len(), 1);
    assert!((projected[0].0 - 12.9296875).abs() < 1.5);
    assert!((projected[0].1 - 58.453125).abs() < 1.5);

    // A logical prefix ending inside the Hebrew run (bytes 0..5: the
    // LTR head plus ש) covers two separated visual intervals with
    // unselected ink between them.
    let separated = line.selection_spans(0, 5);
    assert_eq!(separated.len(), 2);
    assert!(separated[0].1 < separated[1].0);
    assert!((separated[0].0 - 0.0).abs() < 1.5);
    assert!((separated[1].1 - 54.070313).abs() < 1.5);
}

#[test]
fn shaped_cluster_advances_include_spacing_and_terminal_carets() {
    let mut engine = TextEngine::new();
    let spaced = engine.layout_with_options(
        "a b",
        &TextStyle::default()
            .letter_spacing(2.0)
            .word_spacing(Some(1.0)),
        TextLayoutOptions::new(Some(300.), TextAlign::Start).soft_wrap(false),
    );
    let line = &spaced.lines[0];
    let selected = line.selection_spans(0, "a b".len());
    assert_eq!(selected.len(), 1);
    assert!((selected[0].0 - line.offset).abs() < 0.01);
    assert!((selected[0].1 - (line.offset + line.width)).abs() < 0.01);

    // Some fonts form `ff` ligatures and represent continuation bytes with
    // clusters that carry advance but no glyph. The endpoint invariant holds
    // both when this font forms those ligatures and when it does not.
    let text = "ffff";
    let ligature = engine.layout_with_options(
        text,
        &TextStyle::default(),
        TextLayoutOptions::new(Some(300.), TextAlign::Start).soft_wrap(false),
    );
    let line_index = ligature.lines.len() - 1;
    let line = &ligature.lines[line_index];
    assert_eq!(line.end, text.len());
    assert_eq!(line.caret_end, text.len());
    assert!(
        ligature
            .line_caret_positions(line_index)
            .iter()
            .any(|position| position.offset == text.len()),
        "every source byte stays reachable at the final line edge"
    );
    let last_byte_spans = line.selection_spans(text.len() - 1, text.len());
    assert!(
        !last_byte_spans.is_empty(),
        "a printable final byte remains selectable even when it shares a ligature glyph"
    );
    if !line
        .clusters
        .iter()
        .any(|span| span.range() == (text.len() - 1..text.len()))
    {
        assert!(
            line.clusters
                .iter()
                .any(|span| span.range().start < text.len() && span.range().end == text.len()),
            "a font-shaped continuation must stay covered by its visible ligature span"
        );
    }

    // A later combining continuation must not bridge an excluded format
    // control into a larger source span. Selecting the zero-width joiner by
    // itself therefore stays invisible even though shaping may treat the
    // surrounding characters as components of one glyph cluster.
    let text = "e\u{200D}\u{301}";
    let with_joiner = engine.layout_with_options(
        text,
        &TextStyle::default(),
        TextLayoutOptions::new(Some(300.), TextAlign::Start).soft_wrap(false),
    );
    assert!(
        with_joiner.lines[0].selection_spans(1, 4).is_empty(),
        "a joiner-only range has no visible selection geometry"
    );
}

#[test]
fn a_late_cluster_can_bridge_already_merged_intervals() {
    let line = synthetic_line(&[
        (0, 1, 0., 4.),
        (1, 2, 4., 8.),
        (2, 3, 12., 16.),
        (3, 4, 16., 20.),
        (4, 5, 8., 12.),
        (5, 6, 9., 11.),
    ]);
    assert_eq!(line.selection_spans(0, 4), vec![(0., 8.), (12., 20.)]);
    assert_eq!(line.selection_spans(0, 6), vec![(0., 20.)]);
    assert_eq!(line.selection_spans(2, 6), vec![(8., 20.)]);
}

#[test]
fn compaction_preserves_out_of_order_overlaps_and_disjoint_visual_ranges() {
    let line = synthetic_line(&[
        (0, 1, 32., 40.),
        (1, 2, 6., 12.),
        (2, 3, 15., 27.),
        (3, 4, 0., 6.),
        (4, 5, 2., 9.),
        (5, 6, 36., 44.),
        (6, 7, 12., 12.),
        (7, 8, f32::NAN, 98.),
        (8, 9, 28., 30.),
    ]);
    assert_eq!(
        line.selection_spans(0, 9),
        vec![(0., 12.), (15., 27.), (28., 30.), (32., 44.)],
    );
    assert_eq!(
        line.selection_spans(2, 7),
        vec![(0., 9.), (15., 27.), (36., 44.)],
    );
}

#[test]
fn a_cluster_keeps_its_direction_and_source_apart() {
    for rtl in [false, true] {
        let cluster = TextClusterSpan::new(3..7, 1., 2., rtl);
        assert_eq!((cluster.range(), cluster.end()), (3..7, 7));
        assert_eq!(cluster.is_rtl(), rtl);
        let moved = cluster.with_source(10..12);
        assert_eq!((moved.range(), moved.is_rtl()), (10..12, rtl));
        assert_eq!((moved.left, moved.right), (1., 2.));
    }
}
