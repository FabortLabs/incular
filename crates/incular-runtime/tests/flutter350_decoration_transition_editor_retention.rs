use std::time::Duration;

use incular_animation::AnimationController;
use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{
    Code, Color, InputEvent, KeyboardEvent, KeyboardKey, NamedKey, Offset, PointerPhase, Size,
};
use incular_platform::TextInputCommand;
use incular_rendering::{Brush, PaintCommand};
use incular_runtime::Runtime;
use incular_text::{TextEditingController, TextSelection};
use incular_widgets::{
    Align, BoxDecoration, DecoratedBoxTransition, Decoration, DecorationPosition, EditableText,
    FocusNode, ShapeDecoration, SizedBox, StadiumBorder, TweenAnimation, Widget,
};

#[test]
fn a_mixed_decoration_animation_keeps_the_same_editor_and_input_client() {
    let key = "transition editor".into();
    const INK: Color = Color::rgba(0, 0, 255, 0x11);
    let bounds = Constraints::tight(Size::new(320., 240.));
    for position in [
        DecorationPosition::Background,
        DecorationPosition::Foreground,
    ] {
        let focus = FocusNode::new();
        let text = TextEditingController::with_text("draft");
        let controller = AnimationController::new(Duration::from_millis(200));
        let animation = TweenAnimation::new(
            controller.clone(),
            Decoration::from(BoxDecoration::new().color(INK)),
            Decoration::from(ShapeDecoration::new(StadiumBorder::default()).color(INK)),
        );
        let editor = Widget::from(
            EditableText::new(text.clone())
                .focus_node(focus.clone())
                .text_direction(TextDirection::Ltr),
        )
        .with_key("transition editor");
        let transition = DecoratedBoxTransition::new(animation, editor).position(position);
        let mut runtime = Runtime::new(
            Align::new(
                Alignment::TOP_LEFT,
                SizedBox::new().width(200.).height(36.).child(transition),
            )
            .into(),
        )
        .unwrap();
        runtime.run_frame(bounds).unwrap();
        let element = runtime.tree().element_with_key(&key).unwrap();
        let render = runtime.tree().render_id(element).unwrap();
        let geometry = runtime.tree().element_bounds(element).unwrap();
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
        for fraction in [0.25, 1., 0.25, 0.] {
            controller.set_value(fraction);
            let (display, _) = runtime.run_frame(bounds).unwrap();
            assert_eq!(runtime.tree().element_with_key(&key), Some(element));
            assert_eq!(runtime.tree().render_id(element), Some(render));
            assert_eq!(runtime.tree().element_bounds(element), Some(geometry));
            assert_eq!(text.selection(), range);
            assert!(focus.has_primary_focus());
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
            let display = display.expanded();
            let commands = display.commands();
            let mut ink = commands
                .iter()
                .enumerate()
                .filter_map(|(index, paint)| match paint {
                    PaintCommand::Rect { color: INK, .. }
                    | PaintCommand::RRect {
                        brush: Brush::Solid(INK),
                        ..
                    }
                    | PaintCommand::FillPath {
                        brush: Brush::Solid(INK),
                        ..
                    } => Some(index),
                    _ => None,
                });
            let paint = ink.next().expect("paint the sampled decoration");
            assert_eq!(ink.next(), None);
            let glyph = commands
                .iter()
                .position(|command| {
                    matches!(
                        command, PaintCommand::GlyphRun { run, .. } if !run.glyphs.is_empty()
                    )
                })
                .unwrap();
            assert_eq!(glyph < paint, position == DecorationPosition::Foreground);
            runtime.tree().verify_invariants().unwrap();
        }
        let backspace = KeyboardKey::Named(NamedKey::Backspace);
        assert!(
            runtime.dispatch_keyboard_event(KeyboardEvent::key_down(backspace, Code::Backspace))
        );
        assert_eq!(text.text(), "dft");
        assert_eq!(text.selection(), TextSelection::collapsed(1));
    }
}
