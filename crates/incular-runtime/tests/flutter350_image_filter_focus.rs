use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{
    Code, InputEvent, KeyboardEvent, KeyboardKey, NamedKey, Offset, PointerPhase, Size, Transform,
};
use incular_platform::TextInputCommand;
use incular_rendering::{ImageFilter, PaintCommand};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::{TextEditingController, TextSelection};
use incular_widgets::{Align, EditableText, FocusNode, ImageFiltered};

#[test]
fn toggling_a_matrix_image_filter_keeps_the_editor_client_and_selection() {
    let controller = TextEditingController::with_text("draft");
    let focus = FocusNode::new();
    let shift = Transform::translation(Offset::new(24., 0.));
    let bounds = Constraints::tight(Size::new(180., 40.));
    let scene = |enabled| {
        let child = EditableText::new(controller.clone())
            .text_direction(TextDirection::Ltr)
            .focus_node(focus.clone());
        Align::new(
            Alignment::TOP_LEFT,
            ImageFiltered::new(ImageFilter::matrix(shift), child)
                .unwrap()
                .enabled(enabled),
        )
        .into()
    };
    let mut runtime = Runtime::new(scene(true)).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Linux);
    let (first, _) = runtime.run_frame(bounds).unwrap();
    assert!(first.commands().iter().any(|command| matches!(
        command,
        PaintCommand::PushMatrixFilter { matrix, .. } if *matrix == shift
    )));
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer {
            phase,
            position: Offset::new(8., 8.),
        });
    }
    runtime.run_frame(bounds).unwrap();
    let root = runtime.tree().root().unwrap();
    let field = runtime
        .focused_element()
        .expect("first tap focuses real editor");
    let render = runtime.tree().render_id(field).unwrap();
    let geometry = runtime.tree().element_layout_size(field).unwrap();
    let client = runtime.flutter_text_input_configuration().unwrap().0;
    let range = TextSelection::new(1, 3);
    controller.set_selection(range);
    runtime.run_frame(bounds).unwrap();
    let _ = runtime.take_text_input_commands();

    for enabled in [false, true, false] {
        runtime.schedule_update(root, scene(enabled)).unwrap();
        let (display, _) = runtime.run_frame(bounds).unwrap();
        assert_eq!(runtime.focused_element(), Some(field), "enabled={enabled}");
        assert_eq!(runtime.tree().render_id(field), Some(render));
        assert_eq!(runtime.tree().element_layout_size(field), Some(geometry));
        assert_eq!(
            runtime.flutter_text_input_configuration().unwrap().0,
            client
        );
        assert!(focus.has_primary_focus());
        assert_eq!(controller.selection(), range);
        let matrices: Vec<_> = display
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::PushMatrixFilter { matrix, .. } => Some(*matrix),
                _ => None,
            })
            .collect();
        assert_eq!(matrices, if enabled { vec![shift] } else { vec![] });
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
    }
    let _ = runtime.handle_input(InputEvent::Key(KeyboardEvent::key_down(
        KeyboardKey::Named(NamedKey::Backspace),
        Code::Backspace,
    )));
    assert_eq!(controller.text(), "dft");
}
