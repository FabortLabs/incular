use incular_config::{Alignment, Constraints, EdgeInsets, TextDirection};
use incular_core::{
    Code, Color, InputEvent, KeyboardEvent, KeyboardKey, NamedKey, Offset, PointerPhase, Size,
};
use incular_platform::TextInputCommand;
use incular_rendering::{Brush, FillRule, PaintCommand};
use incular_runtime::Runtime;
use incular_text::{TextEditingController, TextSelection};
use incular_widgets::{
    Align, BorderRadiusDirectional, BoxDecoration, BoxShadow, Container, Directionality,
    EditableText, FocusNode, Radius, Widget,
};

const DECORATION_COLOR: Color = Color::rgba(0, 0, 255, 0x11);

#[test]
fn moving_a_shadowed_decoration_leaves_the_editor_connected() {
    exercise(false);
}

#[test]
fn moving_a_right_to_left_shadowed_decoration_leaves_the_editor_connected() {
    exercise(true);
}

fn exercise(directional: bool) {
    let direction = if directional {
        TextDirection::Rtl
    } else {
        TextDirection::Ltr
    };
    let focus = FocusNode::new();
    let text = TextEditingController::with_text("draft");
    let key = "draft editor".into();
    let scene = |foreground: bool| {
        let decoration = BoxDecoration::new()
            .color(DECORATION_COLOR)
            .box_shadow([BoxShadow {
                color: Color::rgba(0x80, 0, 0, 0x22),
                offset: Offset::new(2., 3.),
                ..BoxShadow::default()
            }]);
        let decoration = if directional {
            decoration.directional_border_radius(BorderRadiusDirectional {
                top_start: Radius::elliptical(16., 8.),
                ..BorderRadiusDirectional::ZERO
            })
        } else {
            decoration
        };
        let editor = Widget::from(
            EditableText::new(text.clone())
                .focus_node(focus.clone())
                .text_direction(TextDirection::Ltr),
        )
        .with_key("draft editor");
        let container = Container::new()
            .width(200.)
            .height(36.)
            .padding(EdgeInsets::all(4.))
            .child(editor);
        let container = if foreground {
            container.foreground_decoration(decoration)
        } else {
            container.decoration(decoration)
        };
        Directionality::new(direction, Align::new(Alignment::TOP_LEFT, container)).into()
    };
    let mut runtime = Runtime::new(scene(true)).unwrap();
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
    let commands = runtime.take_text_input_commands();
    assert!(
        commands
            .iter()
            .any(|command| matches!(command, TextInputCommand::Show { .. }))
    );
    let original_client = runtime.flutter_text_input_configuration().unwrap().0;
    let selection = TextSelection::new(1, 3);
    text.set_selection(selection);
    for foreground in [false, true, false] {
        runtime.schedule_update(root, scene(foreground)).unwrap();
        let (display, _) = runtime.run_frame(bounds).unwrap();
        assert_eq!(runtime.tree().element_with_key(&key), Some(editor));
        assert_eq!(runtime.tree().render_id(editor), Some(render));
        assert_eq!(runtime.tree().element_bounds(editor), Some(geometry));
        assert!(focus.has_primary_focus());
        assert_eq!(text.selection(), selection);
        assert_eq!(
            runtime.flutter_text_input_configuration().unwrap().0,
            original_client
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
        let mut fills = commands
            .iter()
            .enumerate()
            .filter_map(|(index, command)| match command {
                PaintCommand::FillPath {
                    path,
                    brush: Brush::Solid(color),
                    ..
                } if *color == DECORATION_COLOR => {
                    assert!(directional);
                    assert!(path.contains(Offset::new(1., 1.), FillRule::NonZero));
                    assert!(!path.contains(Offset::new(199., 1.), FillRule::NonZero));
                    Some(index)
                }
                PaintCommand::Rect { color, .. }
                | PaintCommand::RRect {
                    brush: Brush::Solid(color),
                    ..
                } if *color == DECORATION_COLOR => Some(index),
                _ => None,
            });
        let fill = fills.next().expect("the blue decoration is painted");
        assert_eq!(fills.next(), None, "never paint the decoration twice");
        let glyph = commands
            .iter()
            .position(|command| {
                matches!(command,
                    PaintCommand::GlyphRun { run, .. } if !run.glyphs.is_empty()
                )
            })
            .expect("the retained editor paints its text");
        assert_eq!(glyph < fill, foreground);
        runtime.tree().verify_invariants().unwrap();
    }

    let backspace = KeyboardKey::Named(NamedKey::Backspace);
    assert!(
        runtime
            .dispatch_keyboard_event(KeyboardEvent::key_down(backspace.clone(), Code::Backspace,))
    );
    let _ = runtime.dispatch_keyboard_event(KeyboardEvent::key_up(backspace, Code::Backspace));
    assert_eq!(text.text(), "dft");
    assert_eq!(text.selection(), TextSelection::collapsed(1));
}

#[test]
fn changing_gradient_paint_alpha_keeps_the_focused_editor_and_client() {
    use incular_rendering::{GradientStops, LinearGradient};

    let focus = FocusNode::new();
    let text = TextEditingController::with_text("draft");
    let key = "gradient editor".into();
    let ramp = LinearGradient::new(
        Offset::ZERO,
        Offset::new(200., 0.),
        GradientStops::even(&[Color::WHITE, Color::BLACK]),
    );
    let scene = |alpha, foreground| {
        let decoration = BoxDecoration::new()
            .color(Color::rgba(255, 0, 0, alpha))
            .gradient(ramp.clone());
        let editor = Widget::from(
            EditableText::new(text.clone())
                .focus_node(focus.clone())
                .text_direction(TextDirection::Ltr),
        )
        .with_key("gradient editor");
        let container = Container::new()
            .width(200.)
            .height(36.)
            .padding(EdgeInsets::all(4.))
            .child(editor);
        let container = if foreground {
            container.foreground_decoration(decoration)
        } else {
            container.decoration(decoration)
        };
        Directionality::new(
            TextDirection::Ltr,
            Align::new(Alignment::TOP_LEFT, container),
        )
        .into()
    };
    let bounds = Constraints::tight(Size::new(320., 240.));
    let mut runtime = Runtime::new(scene(255, false)).unwrap();
    runtime.run_frame(bounds).unwrap();
    let root = runtime.tree().root().unwrap();
    let editor = runtime.tree().element_with_key(&key).unwrap();
    let render = runtime.tree().render_id(editor).unwrap();
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer {
            phase,
            position: Offset::new(20., 16.),
        });
    }
    runtime.run_frame(bounds).unwrap();
    let client = runtime.flutter_text_input_configuration().unwrap().0;
    runtime.take_text_input_commands();
    let range = TextSelection::new(1, 3);
    text.set_selection(range);
    for (alpha, foreground) in [
        (128, true),
        (0, false),
        (255, true),
        (128, false),
        (255, false),
    ] {
        runtime
            .schedule_update(root, scene(alpha, foreground))
            .unwrap();
        runtime.run_frame(bounds).unwrap();
        assert_eq!(runtime.tree().element_with_key(&key), Some(editor));
        assert_eq!(runtime.tree().render_id(editor), Some(render));
        assert_eq!(runtime.focused_element(), Some(editor));
        assert!(focus.has_primary_focus());
        assert_eq!(
            runtime.flutter_text_input_configuration().unwrap().0,
            client
        );
        assert_eq!(text.selection(), range);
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
    let key = KeyboardKey::Named(NamedKey::Backspace);
    assert!(runtime.dispatch_keyboard_event(KeyboardEvent::key_down(key, Code::Backspace)));
    assert_eq!(text.text(), "dft");
}
