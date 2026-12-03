use std::rc::Rc;

use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{
    Code, InputEvent, KeyboardEvent, KeyboardKey, NamedKey, Offset, PointerPhase, Rect, Size,
};
use incular_platform::TextInputCommand;
use incular_rendering::DisplayList;
use incular_runtime::Runtime;
use incular_text::{TextEditingController, TextSelection};
use incular_widgets::{
    Align, CustomPaint, CustomPainter, CustomPainterSemantics, Directionality, EditableText,
    FocusNode, Semantics, SemanticsBuilder, SizedBox, Widget,
};

struct AnnotationPainter(Option<&'static str>);

impl CustomPainter for AnnotationPainter {
    fn paint(&self, _: Size) -> DisplayList {
        DisplayList::default()
    }

    fn should_repaint(&self, _: &Self) -> bool {
        false
    }

    fn should_rebuild_semantics(&self, previous: &Self) -> bool {
        self.0.is_some() != previous.0.is_some()
    }

    fn semantics_builder(&self) -> Option<SemanticsBuilder> {
        let label = self.0?;
        Some(Rc::new(move |_| {
            vec![CustomPainterSemantics::new(
                Rect::from_origin_size(Offset::new(1., 1.), Size::new(14., 8.)),
                Semantics::builder().label(label).build(),
            )]
        }))
    }
}

#[test]
fn single_painter_semantics_changes_do_not_remount_an_unkeyed_editor() {
    exercise(false);
}

#[test]
fn paired_painter_semantics_changes_do_not_remount_an_unkeyed_editor() {
    exercise(true);
}

fn exercise(paired: bool) {
    let focus = FocusNode::new();
    let text = TextEditingController::with_text("draft");
    let scene = |annotated| {
        let field = EditableText::new(text.clone())
            .focus_node(focus.clone())
            .text_direction(TextDirection::Ltr);
        let paint = CustomPaint::from_painter_filling(AnnotationPainter(annotated)).child(field);
        let paint = if paired {
            paint.foreground_painter(AnnotationPainter(None))
        } else {
            paint
        };
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            Align::new(
                Alignment::TOP_LEFT,
                SizedBox::new().width(200.).height(36.).child(paint),
            ),
        ))
    };
    let mut runtime = Runtime::new(scene(None)).unwrap();
    let bounds = Constraints::tight(Size::new(320., 240.));
    runtime.run_frame(bounds).unwrap();
    let root = runtime.tree().root().unwrap();
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer {
            phase,
            position: Offset::new(20., 20.),
        });
    }
    runtime.run_frame(bounds).unwrap();
    assert!(focus.has_primary_focus());
    let editor = runtime.focused_element().unwrap();
    let geometry = runtime.tree().element_bounds(editor).unwrap();
    let render = runtime.tree().render_id(editor).unwrap();
    let client = runtime.flutter_text_input_configuration().unwrap().0;
    let selection = TextSelection::new(1, 3);
    text.set_selection(selection);
    let _ = runtime.take_text_input_commands();
    for annotated in [Some("Painted control A"), None, Some("Painted control B")] {
        runtime.schedule_update(root, scene(annotated)).unwrap();
        runtime.run_frame(bounds).unwrap();
        assert_eq!(
            runtime
                .tree()
                .semantics()
                .iter()
                .filter_map(|(_, node)| node.label.as_deref())
                .find(|label| label.starts_with("Painted control")),
            annotated
        );
        assert_eq!(runtime.focused_element(), Some(editor), "paired={paired}");
        assert_eq!(runtime.tree().render_id(editor), Some(render));
        assert_eq!(runtime.tree().element_bounds(editor), Some(geometry));
        assert!(focus.has_primary_focus());
        assert_eq!(text.selection(), selection);
        assert_eq!(
            runtime.flutter_text_input_configuration().unwrap().0,
            client
        );
        assert!(
            !runtime
                .take_text_input_commands()
                .iter()
                .any(|command| matches!(
                    command,
                    TextInputCommand::SetClient { .. }
                        | TextInputCommand::Hide { .. }
                        | TextInputCommand::Clear { .. }
                ))
        );
        runtime.tree().verify_invariants().unwrap();
    }
    assert!(runtime.dispatch_keyboard_event(KeyboardEvent::key_down(
        KeyboardKey::Named(NamedKey::Backspace),
        Code::Backspace
    )));
    assert_eq!(text.text(), "dft");
    assert_eq!(text.selection(), TextSelection::collapsed(1));
}
