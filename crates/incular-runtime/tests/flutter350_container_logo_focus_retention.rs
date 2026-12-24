use std::{cell::Cell, rc::Rc};

use incular_config::{Alignment, Clip, Constraints, EdgeInsets, TextDirection};
use incular_core::{
    Code, Color, InputEvent, KeyboardEvent, KeyboardKey, NamedKey, Offset, PointerPhase, Size,
};
use incular_platform::TextInputCommand;
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_text::{TextEditingController, TextSelection};
use incular_widgets::{
    Align, BoxDecoration, Container, Decoration, Directionality, EditableText,
    FlutterLogoDecoration, FocusNode, GestureDetector, SizedBox, Widget,
};

#[test]
fn switching_between_box_and_logo_decorations_preserves_the_mounted_editor() {
    exercise(false);
}

#[test]
fn switching_between_explicit_box_and_logo_clips_preserves_the_mounted_editor() {
    exercise(true);
}

fn exercise(clipped: bool) {
    let focus = FocusNode::new();
    let text = TextEditingController::with_text("draft");
    let key = "logo editor".into();
    let scene = |use_logo: bool, direction| {
        let blue = Color::rgba(0, 0, 255, 0x11);
        let decoration: Decoration = if use_logo {
            FlutterLogoDecoration::new().into()
        } else {
            BoxDecoration::new().color(blue).into()
        };
        let editor = Widget::from(
            EditableText::new(text.clone())
                .focus_node(focus.clone())
                .text_direction(TextDirection::Ltr),
        )
        .with_key("logo editor");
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
    for (use_logo, direction) in [
        (true, TextDirection::Ltr),
        (true, TextDirection::Rtl),
        (false, TextDirection::Rtl),
        (true, TextDirection::Rtl),
    ] {
        runtime
            .schedule_update(root, scene(use_logo, direction))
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
        assert!(
            !display.expanded().commands().iter().any(|command| matches!(
                command,
                PaintCommand::PushClipPath { .. } | PaintCommand::PushClipRRect { .. }
            ))
        );
        runtime.tree().verify_invariants().unwrap();
    }

    let backspace = KeyboardKey::Named(NamedKey::Backspace);
    assert!(runtime.dispatch_keyboard_event(KeyboardEvent::key_down(backspace, Code::Backspace)));
    assert_eq!(text.text(), "dft");
    assert_eq!(text.selection(), TextSelection::collapsed(1));
}

#[test]
fn an_unpainted_logo_margin_can_be_hit_inside_the_decoration() {
    let hits = Rc::new(Cell::new(0));
    let decoration = Container::new()
        .width(100.)
        .height(100.)
        .decoration(FlutterLogoDecoration::new().margin(EdgeInsets::all(30.)))
        .child(SizedBox::shrink());
    let gesture = GestureDetector::new(decoration).on_tap({
        let hits = hits.clone();
        move || hits.set(hits.get() + 1)
    });
    let mut runtime = Runtime::new(Align::new(Alignment::TOP_LEFT, gesture).into()).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(320., 240.)))
        .unwrap();
    for (point, expected) in [
        (Offset::new(1., 1.), 1),
        (Offset::new(99., 99.), 2),
        (Offset::new(100., 50.), 2),
    ] {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::Pointer {
                phase,
                position: point,
            });
        }
        assert_eq!(hits.get(), expected);
    }
}
