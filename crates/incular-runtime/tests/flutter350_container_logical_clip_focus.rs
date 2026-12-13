use incular_config::{Alignment, Clip, Constraints, EdgeInsets, TextDirection};
use incular_core::{
    Code, Color, InputEvent, KeyboardEvent, KeyboardKey, NamedKey, Offset, PointerPhase, Size,
};
use incular_platform::TextInputCommand;
use incular_rendering::{FillRule, PaintCommand};
use incular_runtime::Runtime;
use incular_text::{TextEditingController, TextSelection};
use incular_widgets::{
    Align, BorderRadiusDirectional, BoxDecoration, Container, Directionality, EditableText,
    FocusNode, Radius, Widget,
};

#[test]
fn gaining_a_logical_clip_corner_keeps_the_editor_connected() {
    let focus = FocusNode::new();
    let text = TextEditingController::with_text("draft");
    let key = "clipped editor".into();
    let scene = |logical: bool, direction| {
        let mut decoration = BoxDecoration::new().color(Color::rgba(0, 0, 255, 0x11));
        if logical {
            decoration = decoration.directional_border_radius(BorderRadiusDirectional {
                top_start: Radius::elliptical(16., 8.),
                ..BorderRadiusDirectional::ZERO
            });
        }
        let editor = Widget::from(
            EditableText::new(text.clone())
                .focus_node(focus.clone())
                .text_direction(TextDirection::Ltr),
        )
        .with_key("clipped editor");
        let container = Container::new()
            .width(200.)
            .height(36.)
            .padding(EdgeInsets::all(4.))
            .clip_behavior(Clip::HardEdge)
            .decoration(decoration)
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
    for (logical, direction) in [
        (true, TextDirection::Ltr),
        (true, TextDirection::Rtl),
        (false, TextDirection::Rtl),
        (true, TextDirection::Rtl),
    ] {
        runtime
            .schedule_update(root, scene(logical, direction))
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
        if logical {
            let clip = display
                .commands()
                .iter()
                .find_map(|command| {
                    if let PaintCommand::PushClipPath { path, .. } = command {
                        Some(path)
                    } else {
                        None
                    }
                })
                .expect("ellipse clips the child through an explicit clip path");
            let rtl = direction == TextDirection::Rtl;
            assert_eq!(clip.contains(Offset::new(1., 1.), FillRule::NonZero), rtl);
            assert_eq!(
                clip.contains(Offset::new(199., 1.), FillRule::NonZero),
                !rtl
            );
        }
        runtime.tree().verify_invariants().unwrap();
    }

    let backspace = KeyboardKey::Named(NamedKey::Backspace);
    assert!(runtime.dispatch_keyboard_event(KeyboardEvent::key_down(backspace, Code::Backspace)));
    assert_eq!(text.text(), "dft");
    assert_eq!(text.selection(), TextSelection::collapsed(1));
}
