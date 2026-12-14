//! `DocumentEditor` lays out only the lines an edit changes; `TextArea`
//! keeps Flutter's whole-text layout.

use incular_config::Constraints;
use incular_controls::prelude::*;
use incular_core::Size;
use incular_widgets::{
    Directionality, TextDirection, Widget,
    internal::{TextEditingController, WidgetTree},
};

fn document() -> String {
    (0..2000)
        .map(|index| format!("let line_{index} = {index};"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Paragraphs laid out again when one character is typed at the top.
fn paragraphs_laid_out_for_a_top_edit(editor: impl FnOnce(TextEditingController) -> Widget) -> u64 {
    let controller = TextEditingController::with_text(document());
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(TextDirection::Ltr, editor(controller.clone())).into())
        .expect("mount editor");
    let constraints = Constraints::tight(Size::new(640., 480.));
    tree.layout(constraints).expect("layout");
    let before = tree.text_diagnostics();
    controller.set_text(format!("x{}", document()));
    tree.layout(constraints).expect("layout after edit");
    tree.text_diagnostics().paragraphs_considered - before.paragraphs_considered
}

#[test]
fn a_top_edit_lays_out_only_the_edited_line() {
    let laid_out = paragraphs_laid_out_for_a_top_edit(|controller| {
        DocumentEditor::new(controller)
            .size(Size::new(640., 480.))
            .into()
    });
    assert!(
        laid_out <= 2,
        "DocumentEditor laid out {laid_out} paragraphs"
    );
}

#[test]
fn text_area_keeps_the_whole_text_layout() {
    let laid_out = paragraphs_laid_out_for_a_top_edit(|controller| {
        TextArea::new(controller).size(Size::new(640., 480.)).into()
    });
    assert!(laid_out >= 2000, "TextArea laid out {laid_out} paragraphs");
}

#[test]
fn document_editor_paints_its_text() {
    let controller = TextEditingController::with_text("first\nsecond");
    let mut tree = WidgetTree::new();
    tree.mount(
        Directionality::new(
            TextDirection::Ltr,
            DocumentEditor::new(controller).size(Size::new(320., 200.)),
        )
        .into(),
    )
    .expect("mount editor");
    tree.layout(Constraints::loose(Size::new(400., 300.)))
        .expect("layout");
    let runs = tree
        .paint()
        .expanded()
        .commands()
        .iter()
        .filter(|command| matches!(command, incular_rendering::PaintCommand::GlyphRun { .. }))
        .count();
    assert!(runs >= 2, "both lines paint");
}

#[test]
fn typing_in_a_long_editor_reuses_unchanged_snapshot_leaves() {
    use incular_text::TextSelection;
    let line = "fn example() { /* தமிழ் 👩🏽‍💻 */ }\n";
    let source = line.repeat(4096);
    let controller = TextEditingController::with_text(source.clone());
    let mut tree = WidgetTree::new();
    let size = Size::new(640., 480.);
    tree.mount(
        Directionality::new(
            TextDirection::Ltr,
            DocumentEditor::new(controller.clone()).size(size),
        )
        .into(),
    )
    .unwrap();
    let mut frame = || {
        tree.layout(Constraints::tight(size)).unwrap();
        let painted = tree.paint();
        assert!(!painted.expanded().commands().is_empty());
        tree.text_diagnostics()
    };
    let before = frame();
    let mut expected = source;
    let mut baseline = 0;
    let started = std::time::Instant::now();
    for i in 0..24 {
        let byte = match i % 3 {
            0 => 0,
            1 => expected.floor_char_boundary(expected.len() / 2),
            _ => expected.len(),
        };
        controller.set_selection(TextSelection::collapsed(byte));
        controller.insert_text("é");
        assert!(!controller.has_flat_value(), "edit {i} flattened");
        expected.insert_str(byte, "é");
        baseline += expected.len();
        frame();
        assert!(!controller.has_flat_value(), "frame {i} flattened");
    }
    let after = frame();
    let copied = after.document_snapshot_bytes_copied - before.document_snapshot_bytes_copied;
    eprintln!(
        "24 edits: {:?}, retained {copied} of {baseline} snapshot bytes",
        started.elapsed()
    );
    assert!(copied > 0 && copied < baseline as u64 / 10);
    assert_eq!(controller.text(), expected);
    assert_eq!(after.documents_composed - before.documents_composed, 24);
    assert_eq!(
        after.paragraphs_considered - before.paragraphs_considered,
        24
    );
}

#[test]
fn mounted_document_typing_caret_hit_and_delete_keep_the_root_segmented() {
    use incular_core::{Offset, memory::heap_stats};
    use incular_text::TextSelection;
    let line = "abc 🪴\r\n";
    let source = line.repeat(4096);
    let editor = TextEditingController::with_text(source.clone());
    let size = Size::new(640., 480.);
    let mut tree = WidgetTree::new();
    tree.mount(
        Directionality::new(
            TextDirection::Ltr,
            DocumentEditor::new(editor.clone()).size(size),
        )
        .into(),
    )
    .unwrap();
    let frame = |tree: &mut WidgetTree| {
        tree.layout(Constraints::tight(size)).unwrap();
        assert!(!tree.paint().expanded().commands().is_empty());
    };
    frame(&mut tree);
    let point = Offset::new(24., 24.);
    let field = tree.text_field_at(point).expect("mounted editor");
    for at in [0, line.len() * 2048, source.len()] {
        let before = tree.text_diagnostics();
        editor.set_selection(TextSelection::collapsed(at));
        let allocations = heap_stats();
        editor.insert_text("é");
        if let (Some(start), Some(end)) = (allocations, heap_stats()) {
            eprintln!(
                "insertion at {at}: {} allocations, {} live byte delta",
                end.total_allocations - start.total_allocations,
                i128::from(end.live_bytes) - i128::from(start.live_bytes)
            );
        }
        frame(&mut tree);
        let byte = editor.selection().extent;
        assert_eq!(byte, at + 2);
        let caret = tree
            .editable_local_caret_rect(field, byte, editor.caret_affinity())
            .unwrap();
        assert!(caret.origin.x.is_finite() && caret.origin.y.is_finite());
        let (hit, _) = tree.text_field_position_at(field, point).unwrap();
        assert!(editor.is_char_boundary(hit));
        editor.move_left(true);
        assert_eq!(editor.selected_text(), "é");
        assert!(!editor.has_flat_value());
        editor.delete_forward();
        frame(&mut tree);
        assert!(!editor.has_flat_value());
        assert_eq!(editor.selection(), TextSelection::collapsed(at));
        assert_eq!(editor.snapshot().value().text, source);
        let after = tree.text_diagnostics();
        assert!(after.paragraphs_considered - before.paragraphs_considered <= 2);
    }
}
