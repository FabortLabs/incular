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
        expected.insert_str(byte, "é");
        baseline += expected.len();
        frame();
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
