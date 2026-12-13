//! Right-to-left and mixed-direction caret/selection geometry.
//!
//! The shaped caret stops are the authoritative source for direction
//! geometry; cluster spans project selections to visual segments.
//! Glyph x positions, caret edges, and pointer mapping must agree in
//! text-area coordinates for pure RTL and mixed-direction text under
//! start/center/end alignment.
//!
//! Directions are explicit, as in Flutter's `EditableText.textDirection`:
//! pure Hebrew fields are `rtl` (so `TextAlign.start` is the visual right),
//! mixed "hi שלום bye" fields are `ltr`. The paragraph direction is never
//! guessed from the content.

/// The 8 px text inset these geometry expectations measure. It belongs to
/// field wrappers; the bare editor has none, as in Flutter.
const INSET: incular_config::EdgeInsets = incular_config::EdgeInsets::all(8.);

use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::PaintCommand;
use incular_text::{TextAffinity, TextAlign, TextEditingController, TextStyle};
use incular_widgets::internal::*;
use std::time::Instant;

fn mount_field(
    controller: TextEditingController,
    build: impl FnOnce(EditableText) -> EditableText,
) -> (WidgetTree, ElementId) {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(Widget::from(build(
            EditableText::new(controller)
                .content_padding(INSET)
                .text_direction(incular_widgets::TextDirection::Ltr),
        )))
        .expect("mount field");
    (tree, root)
}

fn layout_tight(tree: &mut WidgetTree, width: f32, height: f32) {
    tree.layout(Constraints::tight(Size::new(width, height)))
        .expect("layout");
}

fn glyph_edges(list: &incular_rendering::DisplayList) -> Vec<(f32, f32)> {
    let mut shift = Offset::ZERO;
    let mut edges = Vec::new();
    for command in list.expanded().commands() {
        match command {
            PaintCommand::PushTransform { transform } => {
                shift = shift + transform.translation_offset();
            }
            PaintCommand::GlyphRun { run, .. } => {
                for glyph in run.glyphs.iter() {
                    let left = shift.x + glyph.offset.x;
                    edges.push((left, left + glyph.advance));
                }
            }
            _ => {}
        }
    }
    edges
}

fn ink_bounds(edges: &[(f32, f32)]) -> (f32, f32) {
    let min = edges
        .iter()
        .map(|edge| edge.0)
        .fold(f32::INFINITY, f32::min);
    let max = edges
        .iter()
        .map(|edge| edge.1)
        .fold(f32::NEG_INFINITY, f32::max);
    (min, max)
}

fn colored_rects(list: &incular_rendering::DisplayList, color: Color) -> Vec<Rect> {
    list.expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { rect, color: paint } if *paint == color => Some(*rect),
            _ => None,
        })
        .collect()
}

fn select(controller: &TextEditingController, base: usize, extent: usize) {
    controller.set_selection(TextSelection { base, extent });
    controller.reset_caret(Instant::now());
}

// Controller edits invalidate through the layout preamble, so every
// select-then-paint step re-runs layout exactly like a real frame;
// painting twice without layout would read the cached list.
fn relayout(tree: &mut WidgetTree, width: f32, height: f32) {
    layout_tight(tree, width, height);
}

#[test]
fn rtl_logical_edges_map_to_visual_edges() {
    // Pure RTL: logical start sits at the visual right, logical end at
    // the visual left, under every alignment.
    let width = 300.;
    let avail = width - 16. - 3.;
    for align in [TextAlign::Start, TextAlign::Center, TextAlign::End] {
        let controller = TextEditingController::with_text("שלום");
        let (mut tree, root) = mount_field(controller.clone(), |field| {
            field
                .text_direction(incular_widgets::TextDirection::Rtl)
                .text_align(align)
                .size(Size::new(width, 32.))
        });
        layout_tight(&mut tree, width, 32.);
        tree.set_focused(root, true, Instant::now())
            .expect("focus field");
        let (ink_min, ink_max) = ink_bounds(&glyph_edges(&tree.paint()));
        let advance = ink_max - ink_min;
        let (expect_min, expect_max) = match align {
            TextAlign::Start => (8. + avail - advance, 8. + avail),
            TextAlign::Center => (8. + (avail - advance) / 2., 8. + (avail + advance) / 2.),
            TextAlign::End => (8., 8. + advance),
            TextAlign::Justify | TextAlign::Left => (8., 8. + advance),
            TextAlign::Right => (8. + avail - advance, 8. + avail),
        };
        assert!(
            (ink_min - expect_min).abs() < 2.5,
            "{align:?}: ink starts at {ink_min}, want {expect_min}"
        );
        assert!(
            (ink_max - expect_max).abs() < 2.5,
            "{align:?}: ink ends at {ink_max}, want {expect_max}"
        );

        // Caret at logical start meets the visual right edge; caret at
        // logical end meets the visual left edge.
        let cursor = Color::rgba(255, 0, 0, 255);
        let (mut tree, root) = mount_field(controller.clone(), |field| {
            field
                .text_direction(incular_widgets::TextDirection::Rtl)
                .text_align(align)
                .cursor_color(cursor)
                .size(Size::new(width, 32.))
        });
        layout_tight(&mut tree, width, 32.);
        tree.set_focused(root, true, Instant::now())
            .expect("focus field");
        select(&controller, 0, 0);
        relayout(&mut tree, width, 32.);
        let at_start = colored_rects(&tree.paint(), cursor)[0].origin.x;
        select(&controller, 8, 8);
        relayout(&mut tree, width, 32.);
        let at_end = colored_rects(&tree.paint(), cursor)[0].origin.x;
        assert!(
            (at_start - expect_max).abs() < 2.5,
            "{align:?}: logical-start caret at {at_start}, want {expect_max}"
        );
        assert!(
            (at_end - expect_min).abs() < 2.5,
            "{align:?}: logical-end caret at {at_end}, want {expect_min}"
        );
    }
}

#[test]
fn rtl_partial_selection_covers_its_visual_span() {
    // Selecting the middle two RTL characters must highlight their
    // visual span, not a sliver at the line edge.
    let highlight = Color::rgba(0, 255, 0, 255);
    let controller = TextEditingController::with_text("שלום");
    let (mut tree, root) = mount_field(controller.clone(), |field| {
        field
            .text_direction(incular_widgets::TextDirection::Rtl)
            .text_align(TextAlign::Start)
            .selection_color(highlight)
            .size(Size::new(300., 32.))
    });
    layout_tight(&mut tree, 300., 32.);
    tree.set_focused(root, true, Instant::now())
        .expect("focus field");
    select(&controller, 2, 6);
    let rects = colored_rects(&tree.paint(), highlight);
    assert_eq!(rects.len(), 1, "one visual span for one run slice");
    assert!(
        rects[0].size.width > 5.,
        "partial RTL selection must span ink, got width {}",
        rects[0].size.width
    );
}

#[test]
fn mixed_direction_partial_selection_matches_cluster_spans() {
    // "hi שלום bye": selecting the Hebrew run plus its surrounding
    // spaces must cover exactly their visual span.
    // Flutter 3.41.7 painting/text_painter.dart:41 kDefaultFontSize = 14.0; the
    // ink positions pinned below were measured at 16.0, so the size is explicit.
    let highlight = Color::rgba(0, 255, 0, 255);
    let controller = TextEditingController::with_text("hi שלום bye");
    let (mut tree, root) = mount_field(controller.clone(), |field| {
        field
            .style(TextStyle::default().font_size(16.0))
            .text_align(TextAlign::Start)
            .selection_color(highlight)
            .size(Size::new(300., 32.))
    });
    layout_tight(&mut tree, 300., 32.);
    tree.set_focused(root, true, Instant::now())
        .expect("focus field");
    relayout(&mut tree, 300., 32.);
    select(&controller, 2, 12);
    relayout(&mut tree, 300., 32.);
    let painted = tree.paint();
    let rects = colored_rects(&painted, highlight);
    // Bytes 2..12 tile the space (ink 12.93..17.31), the Hebrew run,
    // and the next space (ink 54.07..58.45), in field coordinates (+8 area
    // offset). Flutter's getBoxesForSelection returns one box per bidi run
    // and RenderEditable paints each, so the boxes abut with no gap.
    assert_eq!(rects.len(), 3, "one box per bidi run: {rects:?}");
    let mut sorted = rects.clone();
    sorted.sort_by(|a, b| a.origin.x.total_cmp(&b.origin.x));
    for pair in sorted.windows(2) {
        assert!(
            ((pair[0].origin.x + pair[0].size.width) - pair[1].origin.x).abs() < 0.01,
            "contiguous visual coverage: {rects:?}"
        );
    }
    let last = sorted.last().unwrap();
    assert!(
        (sorted[0].origin.x - 20.93).abs() < 2.0,
        "span starts at the first space ink, got {}",
        sorted[0].origin.x
    );
    assert!(
        ((last.origin.x + last.size.width) - 66.45).abs() < 2.0,
        "span ends at the second space ink: {rects:?}"
    );
}

#[test]
fn mixed_affinities_at_run_edges_select_visual_sides() {
    // Byte 11 (the space between the Hebrew run and "bye") owns a stop
    // on each visual side of the boundary.
    let cursor = Color::rgba(255, 0, 0, 255);
    let controller = TextEditingController::with_text("hi שלום bye");
    let (mut tree, root) = mount_field(controller.clone(), |field| {
        field
            .text_align(TextAlign::Start)
            .cursor_color(cursor)
            .size(Size::new(300., 32.))
    });
    layout_tight(&mut tree, 300., 32.);
    tree.set_focused(root, true, Instant::now())
        .expect("focus field");
    controller.set_selection_with_affinity(TextSelection::collapsed(11), TextAffinity::Upstream);
    controller.reset_caret(Instant::now());
    relayout(&mut tree, 300., 32.);
    let upstream = colored_rects(&tree.paint(), cursor)[0].origin.x;
    controller.set_selection_with_affinity(TextSelection::collapsed(11), TextAffinity::Downstream);
    // No caret reset or byte-offset change: affinity alone must invalidate
    // the retained cursor drawing and move it to the other run edge.
    relayout(&mut tree, 300., 32.);
    let downstream = colored_rects(&tree.paint(), cursor)[0].origin.x;
    assert!(
        (upstream - downstream).abs() > 5.,
        "affinities must resolve to opposite visual sides: {upstream} vs {downstream}"
    );
    // Upstream hugs the Hebrew run's left edge, downstream the run's
    // right edge where "bye" continues.
    assert!(upstream < downstream, "upstream sits left of downstream");
}

#[test]
fn pointer_maps_rtl_and_mixed_text() {
    let width = 300.;
    let controller = TextEditingController::with_text("שלום");
    let (mut tree, root) = mount_field(controller.clone(), |field| {
        field
            .text_direction(incular_widgets::TextDirection::Rtl)
            .text_align(TextAlign::Start)
            .size(Size::new(width, 32.))
    });
    layout_tight(&mut tree, width, 32.);
    let (ink_min, ink_max) = ink_bounds(&glyph_edges(&tree.paint()));
    let now = Instant::now();
    // Visual right is logical start; visual left is logical end.
    assert!(tree.text_field_set_caret(root, Offset::new(ink_max - 1., 16.), false, now));
    assert_eq!(controller.selection().extent, 0);
    assert!(tree.text_field_set_caret(root, Offset::new(ink_min + 1., 16.), false, now));
    assert_eq!(controller.selection().extent, 8);

    let controller = TextEditingController::with_text("hi שלום bye");
    let (mut tree, root) = mount_field(controller.clone(), |field| {
        field
            .text_align(TextAlign::Start)
            .size(Size::new(width, 32.))
    });
    layout_tight(&mut tree, width, 32.);
    // Inside the LTR head maps to low bytes.
    assert!(tree.text_field_set_caret(root, Offset::new(8. + 4., 16.), false, now));
    assert!(
        controller.selection().extent <= 2,
        "LTR head maps low, got {}",
        controller.selection().extent
    );
    // Inside the Hebrew run maps to Hebrew bytes.
    assert!(tree.text_field_set_caret(root, Offset::new(8. + 30., 16.), false, now));
    let hebrew = controller.selection().extent;
    assert!(
        (3..=11).contains(&hebrew),
        "Hebrew area maps to Hebrew bytes, got {hebrew}"
    );
}

#[test]
fn rtl_wrapping_and_width_change_stay_consistent() {
    let text = "שלום עולם hello world ".repeat(4);
    let controller = TextEditingController::with_text(text.clone());
    let (mut tree, root) = mount_field(controller.clone(), |field| {
        field
            .text_align(TextAlign::Start)
            .multiline(true)
            .size(Size::new(300., 200.))
    });
    layout_tight(&mut tree, 300., 200.);
    // Whole-text selection covers every line's ink and nothing else wild.
    controller.set_selection(TextSelection {
        base: 0,
        extent: text.len(),
    });
    tree.set_focused(root, true, Instant::now())
        .expect("focus field");
    let highlight = Color::rgba(0, 255, 0, 255);
    let (mut tree, root) = mount_field(controller.clone(), |field| {
        field
            .text_align(TextAlign::Start)
            .multiline(true)
            .selection_color(highlight)
            .size(Size::new(300., 200.))
    });
    layout_tight(&mut tree, 300., 200.);
    tree.set_focused(root, true, Instant::now())
        .expect("focus field");
    let painted = tree.paint();
    let (ink_min, ink_max) = ink_bounds(&glyph_edges(&painted));
    for rect in colored_rects(&painted, highlight) {
        assert!(
            rect.origin.x >= ink_min - 1.5 && rect.origin.x + rect.size.width <= ink_max + 1.5,
            "wrapped rect {rect:?} escapes ink [{ink_min}, {ink_max}]"
        );
    }
    // Narrowing while mounted re-resolves exactly like a fresh mount.
    tree.update(
        root,
        Widget::from(
            EditableText::new(controller.clone())
                .content_padding(INSET)
                .text_direction(incular_widgets::TextDirection::Ltr)
                .text_align(TextAlign::Start)
                .multiline(true)
                .selection_color(highlight)
                .size(Size::new(150., 200.)),
        ),
    )
    .expect("narrow while mounted");
    layout_tight(&mut tree, 150., 200.);
    let narrow: Vec<Rect> = colored_rects(&tree.paint(), highlight);
    let fresh_controller = TextEditingController::with_text(text);
    fresh_controller.set_selection(TextSelection {
        base: 0,
        extent: fresh_controller.text().len(),
    });
    let (mut fresh, fresh_root) = mount_field(fresh_controller, |field| {
        field
            .text_align(TextAlign::Start)
            .multiline(true)
            .selection_color(highlight)
            .size(Size::new(150., 200.))
    });
    layout_tight(&mut fresh, 150., 200.);
    fresh
        .set_focused(fresh_root, true, Instant::now())
        .expect("focus fresh field");
    assert_eq!(narrow, colored_rects(&fresh.paint(), highlight));
}

#[test]
fn collapsed_selection_paints_no_highlight() {
    let highlight = Color::rgba(0, 255, 0, 255);
    let controller = TextEditingController::with_text("hello");
    let (mut tree, root) = mount_field(controller.clone(), |field| {
        field.selection_color(highlight).size(Size::new(200., 32.))
    });
    layout_tight(&mut tree, 200., 32.);
    tree.set_focused(root, true, Instant::now())
        .expect("focus field");
    select(&controller, 2, 2);
    relayout(&mut tree, 200., 32.);
    assert!(
        colored_rects(&tree.paint(), highlight).is_empty(),
        "a collapsed selection highlights nothing"
    );
}

#[test]
fn newline_only_selection_paints_no_highlight() {
    // Selecting just the line break covers no visible cluster on
    // either line; the caret still lands at the next line start.
    let highlight = Color::rgba(0, 255, 0, 255);
    let cursor = Color::rgba(255, 0, 0, 255);
    let controller = TextEditingController::with_text("a\nb");
    let (mut tree, root) = mount_field(controller.clone(), |field| {
        field
            .multiline(true)
            .selection_color(highlight)
            .cursor_color(cursor)
            .size(Size::new(200., 64.))
    });
    layout_tight(&mut tree, 200., 64.);
    tree.set_focused(root, true, Instant::now())
        .expect("focus field");
    select(&controller, 1, 2);
    relayout(&mut tree, 200., 64.);
    let painted = tree.paint();
    assert!(
        colored_rects(&painted, highlight).is_empty(),
        "the invisible break highlights nothing"
    );
    // Flutter paints the blinking caret only for a collapsed selection
    // (editable_text.dart:4630-4635, text-008), so a range hides it.
    assert_eq!(
        colored_rects(&painted, cursor).len(),
        0,
        "a non-collapsed selection hides the caret"
    );
}

#[test]
fn joiner_only_selection_paints_no_highlight() {
    // U+200D shapes no cluster of its own: selecting only the joiner
    // covers nothing visible, while surrounding selections still span it.
    let highlight = Color::rgba(0, 255, 0, 255);
    let controller = TextEditingController::with_text("a\u{200D}b");
    let (mut tree, root) = mount_field(controller.clone(), |field| {
        field.selection_color(highlight).size(Size::new(200., 32.))
    });
    layout_tight(&mut tree, 200., 32.);
    tree.set_focused(root, true, Instant::now())
        .expect("focus field");
    select(&controller, 1, 4);
    relayout(&mut tree, 200., 32.);
    assert!(
        colored_rects(&tree.paint(), highlight).is_empty(),
        "the invisible joiner highlights nothing"
    );
    select(&controller, 0, 5);
    relayout(&mut tree, 200., 32.);
    let rects = colored_rects(&tree.paint(), highlight);
    assert_eq!(rects.len(), 1);
    assert!(rects[0].size.width > 5.);
}

#[test]
fn logical_prefix_over_rtl_run_selects_separated_spans() {
    // "hi שלום bye": bytes are h0 i1 sp2 ש3 ל5 ו7 ם9 sp11 b12 y13 e14.
    // A logical prefix ending inside the Hebrew run covers two visual
    // intervals with unselected ink between them: the LTR head on the
    // left and the first Hebrew character on the right. All clusters
    // tile one continuous line, yet the SELECTED clusters do not.
    let text = "hi שלום bye";
    let hebrew_start = text
        .char_indices()
        .find(|(_, caret)| *caret == 'ש')
        .map(|(index, _)| index)
        .expect("hebrew run");
    let first_hebrew_end = hebrew_start + 'ש'.len_utf8();
    assert_eq!((hebrew_start, first_hebrew_end), (3, 5));

    let highlight = Color::rgba(0, 255, 0, 255);
    let controller = TextEditingController::with_text(text);
    controller.set_selection(TextSelection {
        base: 0,
        extent: first_hebrew_end,
    });
    let (mut tree, root) = mount_field(controller.clone(), |field| {
        field
            .text_align(TextAlign::Start)
            .selection_color(highlight)
            .size(Size::new(300., 32.))
    });
    layout_tight(&mut tree, 300., 32.);
    tree.set_focused(root, true, Instant::now())
        .expect("focus field");
    let rects = colored_rects(&tree.paint(), highlight);
    assert_eq!(rects.len(), 2, "separated visual intervals: {rects:?}");
    assert!(
        rects[0].origin.x + rects[0].size.width < rects[1].origin.x - 5.,
        "a real gap of unselected ink sits between them: {rects:?}"
    );
    // The gap middle belongs to unselected bytes: no rect covers it.
    let gap_middle = (rects[0].origin.x + rects[0].size.width + rects[1].origin.x) / 2.;
    assert!(
        rects.iter().all(|rect| {
            gap_middle < rect.origin.x || gap_middle > rect.origin.x + rect.size.width
        }),
        "gap middle {gap_middle} must stay uncovered: {rects:?}"
    );
}

#[test]
fn ligature_and_combining_carets_snap_to_cluster_edges() {
    // U+FB01 is one char in three bytes: intra-char bytes never reach
    // caret mapping because selection clamps down to char boundaries.
    let controller = TextEditingController::with_text("\u{FB01}sh");
    controller.set_selection(TextSelection { base: 1, extent: 1 });
    assert_eq!(controller.selection().extent, 0);
    controller.set_selection(TextSelection { base: 2, extent: 2 });
    assert_eq!(controller.selection().extent, 0);

    // e + combining acute share one cluster across a char boundary
    // (byte 1): the mapping has stops only at cluster edges, so the
    // mid-grapheme caret resolves to the cluster edge.
    let cursor = Color::rgba(255, 0, 0, 255);
    let controller = TextEditingController::with_text("e\u{301}x");
    let (mut tree, root) = mount_field(controller.clone(), |field| {
        field
            .text_align(TextAlign::Start)
            .cursor_color(cursor)
            .size(Size::new(200., 32.))
    });
    layout_tight(&mut tree, 200., 32.);
    tree.set_focused(root, true, Instant::now())
        .expect("focus field");
    let caret_at = |tree: &mut WidgetTree, byte: usize| {
        select(&controller, byte, byte);
        relayout(tree, 200., 32.);
        colored_rects(&tree.paint(), cursor)[0].origin.x
    };
    let base = caret_at(&mut tree, 0);
    let mid_grapheme = caret_at(&mut tree, 1);
    let after = caret_at(&mut tree, 3);
    let tail = caret_at(&mut tree, 4);
    assert_eq!(
        mid_grapheme, after,
        "mid-grapheme caret resolves to the cluster edge"
    );
    assert!(
        base < after && after < tail,
        "cluster edges order left to right"
    );
}

#[test]
fn restoration_keeps_the_original_visual_caret_edge_at_a_bidi_boundary() {
    use incular_core::{RestorationBackend, RestorationKey, RestorationScope};
    use serde_json::{Value, json};
    use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

    #[derive(Default)]
    struct Store(RefCell<BTreeMap<Vec<RestorationKey>, Value>>);
    impl RestorationBackend for Store {
        fn read_value(&self, path: &[RestorationKey]) -> Option<Value> {
            self.0.borrow().get(path).cloned()
        }
        fn write_value(&self, path: &[RestorationKey], value: Value) {
            self.0.borrow_mut().insert(path.to_vec(), value);
        }
        fn remove_value(&self, path: &[RestorationKey]) {
            self.0.borrow_mut().remove(path);
        }
    }

    let scope = RestorationScope::root(Rc::new(Store::default()));
    let key = RestorationKey::new("editor").unwrap();
    let text = "hi שלום bye";
    let cursor = Color::rgba(255, 0, 0, 255);
    let paint_caret = |editor: TextEditingController| {
        let (mut tree, root) = mount_field(editor, |field| field.cursor_color(cursor));
        layout_tight(&mut tree, 300., 32.);
        tree.set_focused(root, true, Instant::now()).unwrap();
        colored_rects(&tree.paint(), cursor)[0].origin.x
    };

    let editor = TextEditingController::with_text(text);
    editor.bind_restoration(scope.clone(), key.clone());
    editor.set_selection_with_affinity(TextSelection::collapsed(11), TextAffinity::Upstream);
    let live_caret = paint_caret(editor);
    let restored = TextEditingController::restored(scope.clone(), key.clone());
    assert_eq!(
        restored.selection_if_set(),
        Some(TextSelection::collapsed(11))
    );
    assert_eq!(
        paint_caret(restored.clone()),
        live_caret,
        "the same offset must restore to the same edge"
    );
    assert_eq!(restored.caret_affinity(), TextAffinity::Upstream);

    scope.set_json(
        &key,
        json!({"text": text, "selection": {"base": 11, "extent": 11}}),
    );
    let legacy = TextEditingController::restored(scope.clone(), key.clone());
    assert_eq!(legacy.caret_affinity(), TextAffinity::Downstream);
    assert!(
        paint_caret(legacy) - live_caret > 5.,
        "the legacy record defaults to the opposite edge"
    );

    let edit = TextEditingController::restored(scope.clone(), key.clone());
    edit.set_text("no selection yet");
    assert_eq!(
        TextEditingController::restored(scope.clone(), key.clone()).selection_if_set(),
        None
    );
    let span = TextSelection::new(3, 0);
    edit.apply_autofill_value(
        incular_text::TextEditingValue::new("reverse").with_selection(span),
        true,
        TextAffinity::Downstream,
        true,
    );
    let restored = TextEditingController::restored(scope, key);
    assert_eq!(restored.selection_if_set(), Some(span));
    assert!(restored.selection_is_directional());
}
