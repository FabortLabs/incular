use incular_config::{Alignment, Clip, Constraints, EdgeInsets, TextDirection};
use incular_core::{
    Code, Color, InputEvent, KeyboardEvent, KeyboardKey, NamedKey, Offset, PointerPhase, Size,
};
use incular_platform::TextInputCommand;
use incular_rendering::{FillRule, PaintCommand};
use incular_runtime::Runtime;
use incular_text::{TextEditingController, TextSelection};
use incular_widgets::{
    Align, BoxDecoration, Container, Decoration, Directionality, EditableText, FocusNode,
    ShapeDecoration, StadiumBorder, Widget,
};

#[test]
fn switching_between_box_and_shape_decorations_preserves_the_mounted_editor() {
    exercise(false);
}

#[test]
fn switching_between_explicit_box_and_shape_clips_preserves_the_mounted_editor() {
    exercise(true);
}

fn exercise(clipped: bool) {
    let focus = FocusNode::new();
    let text = TextEditingController::with_text("draft");
    let key = "shape editor".into();
    let scene = |use_shape: bool, direction| {
        let blue = Color::rgba(0, 0, 255, 0x11);
        let decoration: Decoration = if use_shape {
            ShapeDecoration::new(StadiumBorder::default())
                .color(blue)
                .into()
        } else {
            BoxDecoration::new().color(blue).into()
        };
        let editor = Widget::from(
            EditableText::new(text.clone())
                .focus_node(focus.clone())
                .text_direction(TextDirection::Ltr),
        )
        .with_key("shape editor");
        let container = Container::new()
            .width(200.)
            .height(36.)
            .padding(EdgeInsets::all(4.))
            .decoration(decoration)
            .clip_behavior(if clipped { Clip::HardEdge } else { Clip::None })
            .child(editor);
        Directionality::new(direction, Align::new(Alignment::TOP_LEFT, container)).into()
    };
    let mut runtime = Runtime::new(scene(false, TextDirection::Ltr)).unwrap();
    let bounds = Constraints::tight(Size::new(320., 240.));
    runtime.run_frame(bounds).unwrap();
    let root = runtime.tree().root().unwrap();
    let editor = runtime.tree().element_with_key(&key).unwrap();
    let render = runtime.tree().render_id(editor).unwrap();
    let geometry = runtime.tree().element_bounds(editor).unwrap();
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer {
            phase,
            position: Offset::new(20., 20.),
        });
    }
    runtime.run_frame(bounds).unwrap();
    assert!(focus.has_primary_focus());
    let client = runtime.flutter_text_input_configuration().unwrap().0;
    let _ = runtime.take_text_input_commands();
    let range = TextSelection::new(1, 3);
    text.set_selection(range);
    for (use_shape, direction) in [
        (true, TextDirection::Ltr),
        (true, TextDirection::Rtl),
        (false, TextDirection::Rtl),
        (true, TextDirection::Rtl),
    ] {
        runtime
            .schedule_update(root, scene(use_shape, direction))
            .unwrap();
        let (display, _) = runtime.run_frame(bounds).unwrap();
        assert_eq!(runtime.tree().element_with_key(&key), Some(editor));
        assert_eq!(runtime.tree().render_id(editor), Some(render));
        assert_eq!(runtime.tree().element_bounds(editor), Some(geometry));
        assert!(focus.has_primary_focus());
        assert_eq!(text.selection(), range);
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
        if clipped && use_shape {
            let path = display
                .commands()
                .iter()
                .find_map(|command| match command {
                    PaintCommand::PushClipPath { path, .. } => Some(path),
                    _ => None,
                })
                .expect("the explicit stadium clip is painted");
            assert!(!path.contains(Offset::new(1., 1.), FillRule::NonZero));
            assert!(path.contains(Offset::new(100., 18.), FillRule::NonZero));
        } else {
            assert!(
                !display.expanded().commands().iter().any(|command| matches!(
                    command,
                    PaintCommand::PushClipPath { .. } | PaintCommand::PushClipRRect { .. }
                ))
            );
        }
        runtime.tree().verify_invariants().unwrap();
    }

    let backspace = KeyboardKey::Named(NamedKey::Backspace);
    assert!(runtime.dispatch_keyboard_event(KeyboardEvent::key_down(backspace, Code::Backspace)));
    assert_eq!(text.text(), "dft");
    assert_eq!(text.selection(), TextSelection::collapsed(1));
}
