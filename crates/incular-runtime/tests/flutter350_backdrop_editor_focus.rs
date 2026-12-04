use incular_config::{Constraints, TextDirection};
use incular_core::{
    Code, InputEvent, KeyboardEvent, KeyboardKey, NamedKey, Offset, PointerPhase, Size, Transform,
};
use incular_platform::TextInputCommand;
use incular_rendering::{BackdropKey, GaussianBlur, ImageFilter, PaintCommand};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::{TextEditingController, TextSelection};
use incular_widgets::{BackdropFilter, BackdropGroup, ClipRect, EditableText, FocusNode};

#[test]
fn switching_grouped_and_explicit_backdrops_keeps_the_editor_and_input_client() {
    let first = BackdropKey::new();
    let second = BackdropKey::new();
    let explicit = BackdropKey::new();
    let focus = FocusNode::new();
    let text = TextEditingController::with_text("draft");
    let size = Size::new(180., 40.);
    let bounds = Constraints::tight(size);
    let scene = |key, grouped, enabled, matrix| {
        let child = EditableText::new(text.clone())
            .focus_node(focus.clone())
            .text_direction(TextDirection::Ltr);
        let effect = if matrix {
            ImageFilter::matrix(Transform::translation(Offset::new(24., 0.)))
        } else {
            ImageFilter::blur(2., 2.)
        };
        let filter = if grouped {
            BackdropFilter::grouped(GaussianBlur::uniform(0.), child)
        } else {
            BackdropFilter::blur(0., child).backdrop_key(explicit)
        };
        ClipRect::new(
            BackdropGroup::new(filter.with_image_filter(effect).unwrap().enabled(enabled))
                .backdrop_key(key),
        )
        .into()
    };
    let frames = [
        (first, true, true, false, Some(first)),
        (first, false, true, false, Some(explicit)),
        (second, true, true, true, Some(second)),
        (first, true, false, false, None),
        (first, true, true, false, Some(first)),
        (second, true, true, false, Some(second)),
    ];
    let mut runtime = Runtime::new(scene(first, true, true, false)).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Linux);
    runtime.run_frame(bounds).unwrap();
    let root = runtime.tree().root().unwrap();
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer {
            phase,
            position: Offset::new(8., 8.),
        });
    }
    runtime.run_frame(bounds).unwrap();
    let editor = runtime.focused_element().unwrap();
    let handle = runtime.tree().render_id(editor).unwrap();
    let client = runtime.flutter_text_input_configuration().unwrap().0;
    let range = TextSelection::new(1, 3);
    text.set_selection(range);
    runtime.run_frame(bounds).unwrap();
    let _ = runtime.take_text_input_commands();

    for (group, grouped, enabled, matrix, key) in frames {
        runtime
            .schedule_update(root, scene(group, grouped, enabled, matrix))
            .unwrap();
        let (display, _) = runtime.run_frame(bounds).unwrap();
        assert_eq!(runtime.focused_element(), Some(editor));
        assert_eq!(runtime.tree().render_id(editor), Some(handle));
        assert_eq!(runtime.tree().element_layout_size(editor), Some(size));
        assert!(focus.has_primary_focus());
        assert_eq!(text.selection(), range);
        assert_eq!(
            runtime.flutter_text_input_configuration().unwrap().0,
            client
        );
        let filters: Vec<_> = display
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::PushBackdropFilter {
                    enabled: true,
                    backdrop_key,
                    bounds,
                    ..
                } => Some((*backdrop_key, bounds.size)),
                _ => None,
            })
            .collect();
        assert_eq!(
            filters,
            key.map(|key| (Some(key), size))
                .into_iter()
                .collect::<Vec<_>>()
        );
        assert!(
            !runtime
                .take_text_input_commands()
                .iter()
                .any(|command| matches!(
                    command,
                    TextInputCommand::SetClient { .. }
                        | TextInputCommand::Clear { .. }
                        | TextInputCommand::Hide { .. }
                ))
        );
    }
    let _ = runtime.handle_input(InputEvent::Key(KeyboardEvent::key_down(
        KeyboardKey::Named(NamedKey::Backspace),
        Code::Backspace,
    )));
    assert_eq!(text.text(), "dft");
}
