use std::time::Duration;

use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size, time::Instant,
};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::{TextAlign, TextEditingController, TextSelection, TextStyle};
use incular_widgets::{Align, EditableText, FocusNode, SelectionHandleType, SizedBox};

#[test]
fn right_aligned_overflowing_editor_selects_the_visible_first_word_and_places_both_handles() {
    let controller = TextEditingController::with_text("XXXXX          XXXXX");
    let focus = FocusNode::new();
    let mut style = TextStyle::new().font_size(14.);
    let pinned_font = std::env::var_os("INCULAR_FLUTTER_AHEM_PATH");
    if let Some(path) = &pinned_font {
        let family = "Right aligned selection probe Ahem";
        incular_text::register_application_font_as(family, std::fs::read(path).unwrap());
        style = style.font_family(family);
    }
    let editor = EditableText::new(controller.clone())
        .focus_node(focus.clone())
        .text_direction(TextDirection::Ltr)
        .text_align(TextAlign::Right)
        .style(style)
        .selection_handles_builder(|_, _| SizedBox::square(10.).into());
    let mut runtime = Runtime::new(
        Align::new(
            Alignment::TOP_LEFT,
            SizedBox::new().width(100.).child(editor),
        )
        .into(),
    )
    .unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
    let constraints = Constraints::tight(Size::new(800., 600.));
    let at = Instant::now();
    let scene = |runtime: &mut Runtime, ms| {
        runtime
            .run_frame_at(constraints, at + Duration::from_millis(ms))
            .unwrap();
    };
    let event = |runtime: &mut Runtime, phase, ms| {
        let _ = runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 2,
                kind: PointerDeviceKind::Touch,
                buttons: if phase == PointerPhase::Down {
                    PRIMARY_POINTER_BUTTON
                } else {
                    0
                },
                button: Some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::default(),
                phase,
                position: Offset::new(20., 10.),
            },
            at + Duration::from_millis(ms),
        );
    };
    scene(&mut runtime, 0);
    event(&mut runtime, PointerPhase::Down, 10);
    event(&mut runtime, PointerPhase::Up, 50);
    scene(&mut runtime, 50);
    assert!(focus.has_primary_focus());

    event(&mut runtime, PointerPhase::Down, 600);
    scene(&mut runtime, 1150);
    event(&mut runtime, PointerPhase::Up, 1151);
    scene(&mut runtime, 1151);
    assert_eq!(controller.selection(), TextSelection::new(0, 5));
    assert!(focus.has_primary_focus());
    let field = runtime.focused_element().unwrap();
    let handles = runtime
        .tree()
        .text_field_selection_handles(field)
        .unwrap()
        .handles()
        .unwrap();
    let end = handles
        .end
        .expect("a visible noncollapsed selection has two handles");
    assert_eq!(handles.start.handle_type, SelectionHandleType::Left);
    assert_eq!(end.handle_type, SelectionHandleType::Right);
    if pinned_font.is_some() {
        assert!((handles.start.anchor.x - 0.).abs() <= 0.01, "{handles:?}");
        assert!((end.anchor.x - 70.).abs() <= 0.01, "{handles:?}");
    } else {
        assert!(handles.start.anchor.x >= -0.5);
        assert!(end.anchor.x > handles.start.anchor.x && end.anchor.x < 100.);
    }
}
