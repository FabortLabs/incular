use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{
    Code, Color, InputEvent, KeyboardEvent, KeyboardKey, NamedKey, Offset, PointerPhase, Size,
    Transform,
};
use incular_platform::TextInputCommand;
use incular_rendering::{BlendMode, ColorFilter, ImageFilter, PaintCommand};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::{TextEditingController, TextSelection};
use incular_widgets::{Align, EditableText, FocusNode, ImageFiltered};

#[test]
fn toggling_a_matrix_image_filter_keeps_the_editor_client_and_selection() {
    let shift = Transform::translation(Offset::new(24., 0.));
    check_focus(ImageFilter::matrix(shift), Some(shift), false);
}

#[test]
fn toggling_color_and_composed_image_filters_keeps_the_editor_client_and_selection() {
    let color = ImageFilter::color(
        ColorFilter::mode(Color::rgba(255, 0, 0, 255), BlendMode::SrcIn).unwrap(),
    );
    let shift = Transform::translation(Offset::new(24., 0.));
    check_focus(color.clone(), None, true);
    check_focus(
        ImageFilter::compose(ImageFilter::matrix(shift), color),
        Some(shift),
        true,
    );
}

fn check_focus(filter: ImageFilter, matrix: Option<Transform>, color: bool) {
    let controller = TextEditingController::with_text("draft");
    let focus = FocusNode::new();
    let bounds = Constraints::tight(Size::new(180., 40.));
    let scene = |enabled| {
        let child = EditableText::new(controller.clone())
            .text_direction(TextDirection::Ltr)
            .focus_node(focus.clone());
        Align::new(
            Alignment::TOP_LEFT,
            ImageFiltered::new(filter.clone(), child)
                .unwrap()
                .enabled(enabled),
        )
        .into()
    };
    let mut runtime = Runtime::new(scene(true)).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Linux);
    let (first, _) = runtime.run_frame(bounds).unwrap();
    check_stages(first.commands(), matrix, color);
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
        check_stages(
            display.commands(),
            matrix.filter(|_| enabled),
            enabled && color,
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
    }
    let _ = runtime.handle_input(InputEvent::Key(KeyboardEvent::key_down(
        KeyboardKey::Named(NamedKey::Backspace),
        Code::Backspace,
    )));
    assert_eq!(controller.text(), "dft");
}

fn check_stages(commands: &[PaintCommand], matrix: Option<Transform>, color: bool) {
    let matrices: Vec<_> = commands
        .iter()
        .filter_map(|command| match command {
            PaintCommand::PushMatrixFilter { matrix, .. } => Some(*matrix),
            _ => None,
        })
        .collect();
    assert_eq!(matrices, matrix.into_iter().collect::<Vec<_>>());
    assert_eq!(
        commands
            .iter()
            .filter(|command| matches!(command, PaintCommand::PushColorFilter { .. }))
            .count(),
        usize::from(color)
    );
}
