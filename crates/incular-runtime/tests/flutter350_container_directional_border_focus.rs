use incular_config::{Alignment, Constraints, EdgeInsets, TextDirection};
use incular_core::{
    Code, Color, InputEvent, KeyboardEvent, KeyboardKey, NamedKey, Offset, PointerPhase, Size,
};
use incular_platform::TextInputCommand;
use incular_rendering::{Brush, FillRule, PaintCommand};
use incular_runtime::Runtime;
use incular_text::{TextEditingController, TextSelection};
use incular_widgets::{
    Align, BorderDirectional, BorderSide, BoxDecoration, Container, Directionality, EditableText,
    FocusNode, Widget,
};

const RED: Color = Color::rgba(255, 0, 0, 255);

#[test]
fn moving_a_logical_start_border_adjusts_padding_without_reconnecting() {
    let focus = FocusNode::new();
    let text = TextEditingController::with_text("draft");
    let key = "border editor".into();
    let scene = |foreground: bool, direction| {
        let decoration = BoxDecoration::new()
            .color(Color::rgba(0, 0, 255, 0x11))
            .directional_border(BorderDirectional {
                start: BorderSide::solid(RED, 4.),
                ..BorderDirectional::default()
            });
        let editor = Widget::from(
            EditableText::new(text.clone())
                .focus_node(focus.clone())
                .text_direction(TextDirection::Ltr),
        )
        .with_key("border editor");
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
    let mut runtime = Runtime::new(scene(true, TextDirection::Rtl)).unwrap();
    let bounds = Constraints::tight(Size::new(320., 240.));
    runtime.run_frame(bounds).unwrap();
    let root = runtime.tree().root().unwrap();
    let editor = runtime.tree().element_with_key(&key).unwrap();
    let render = runtime.tree().render_id(editor).unwrap();
    let initial = runtime.tree().element_bounds(editor).unwrap();
    assert_eq!(initial.size.width, 192.);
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
    for (foreground, direction, x, width) in [
        (false, TextDirection::Rtl, 0., 188.),
        (false, TextDirection::Ltr, 4., 188.),
        (true, TextDirection::Ltr, 0., 192.),
        (false, TextDirection::Rtl, 0., 188.),
    ] {
        runtime
            .schedule_update(root, scene(foreground, direction))
            .unwrap();
        let (display, _) = runtime.run_frame(bounds).unwrap();
        assert_eq!(runtime.tree().element_with_key(&key), Some(editor));
        assert_eq!(runtime.tree().render_id(editor), Some(render));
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
        let actual = runtime.tree().element_bounds(editor).unwrap();
        assert_eq!(actual.origin, initial.origin + Offset::new(x, 0.));
        assert_eq!(actual.size, Size::new(width, initial.size.height));
        let display = display.expanded();
        let mut sides =
            display
                .commands()
                .iter()
                .enumerate()
                .filter_map(|(index, cmd)| match cmd {
                    PaintCommand::FillPath {
                        path,
                        brush: Brush::Solid(RED),
                        ..
                    } => {
                        let ltr = direction == TextDirection::Ltr;
                        assert_eq!(path.contains(Offset::new(1., 18.), FillRule::NonZero), ltr);
                        assert_eq!(
                            path.contains(Offset::new(199., 18.), FillRule::NonZero),
                            !ltr
                        );
                        Some(index)
                    }
                    _ => None,
                });
        let border = sides.next().expect("paint exactly one red start border");
        assert_eq!(sides.next(), None);
        let glyph = display
            .expanded()
            .commands()
            .iter()
            .position(|cmd| {
                matches!(
                    cmd, PaintCommand::GlyphRun { run, .. } if !run.glyphs.is_empty()
                )
            })
            .unwrap();
        assert_eq!(glyph < border, foreground);
        runtime.tree().verify_invariants().unwrap();
    }

    let backspace = KeyboardKey::Named(NamedKey::Backspace);
    assert!(runtime.dispatch_keyboard_event(KeyboardEvent::key_down(backspace, Code::Backspace)));
    assert_eq!(text.text(), "dft");
    assert_eq!(text.selection(), TextSelection::collapsed(1));
}
