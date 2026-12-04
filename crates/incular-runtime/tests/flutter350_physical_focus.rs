use incular_config::{Clip, Constraints, TextDirection};
use incular_core::{Color, InputEvent, Offset, Rect, Size};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::{TextEditingController, TextSelection};
use incular_widgets::{
    BorderSide, BoxShape, EditableText, FocusNode, OvalBorder, PhysicalModel, PhysicalShape,
    ShapeBorder, Widget,
};

#[test]
fn changing_a_physical_clip_or_elevation_does_not_unfocus_or_remount_its_editor() {
    let size = Size::new(120., 40.);
    let bounds = Constraints::tight(size);
    for custom in [false, true] {
        let controller = TextEditingController::with_text("A");
        let node = FocusNode::new();
        let build = |mode, elevation| -> Widget {
            let child = EditableText::new(controller.clone())
                .focus_node(node.clone())
                .text_direction(TextDirection::Ltr);
            if custom {
                let rect = Rect::from_origin_size(Offset::ZERO, size);
                let outline = OvalBorder::new(BorderSide::NONE).outer_path(rect);
                PhysicalShape::new(outline, Color::WHITE, child)
                    .elevation(elevation)
                    .clip_behavior(mode)
                    .into()
            } else {
                PhysicalModel::new(Color::WHITE, child)
                    .shape(BoxShape::Circle)
                    .elevation(elevation)
                    .clip_behavior(mode)
                    .into()
            }
        };

        let mut runtime = Runtime::new(build(Clip::None, 0.)).unwrap();
        runtime.set_text_shortcut_platform(TextShortcutPlatform::Linux);
        runtime.run_frame(bounds).unwrap();
        node.request_focus();
        runtime.run_frame(bounds).unwrap();
        assert!(node.has_primary_focus());
        let field = runtime
            .focused_element()
            .expect("the nested editor is focused");
        controller.set_selection(TextSelection::collapsed(1));

        for (mode, elevation, input, expected) in [
            (Clip::AntiAlias, 8., "B", "AB"),
            (Clip::AntiAliasWithSaveLayer, 8., "C", "ABC"),
            (Clip::None, 0., "D", "ABCD"),
        ] {
            runtime
                .schedule_update(runtime.tree().root().unwrap(), build(mode, elevation))
                .unwrap();
            runtime.run_frame(bounds).unwrap();
            assert_eq!(runtime.focused_element(), Some(field), "{custom} {mode:?}");
            assert!(node.has_primary_focus(), "{custom} {mode:?}");
            let _ = runtime.handle_input(InputEvent::Text(input.into()));
            assert_eq!(controller.text(), expected, "{custom} {mode:?}");
        }
    }
}

#[test]
fn switching_between_a_rounded_model_and_an_oval_keeps_the_same_focused_editor() {
    let bounds = Constraints::tight(Size::new(120., 40.));
    let controller = TextEditingController::with_text("A");
    let node = FocusNode::new();
    let build = |shape| -> Widget {
        PhysicalModel::new(
            Color::WHITE,
            EditableText::new(controller.clone())
                .focus_node(node.clone())
                .text_direction(TextDirection::Ltr),
        )
        .shape(shape)
        .border_radius(incular_rendering::CornerRadii::uniform(7.))
        .clip_behavior(Clip::AntiAlias)
        .into()
    };
    let mut runtime = Runtime::new(build(BoxShape::Rectangle)).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Linux);
    runtime.run_frame(bounds).unwrap();
    node.request_focus();
    runtime.run_frame(bounds).unwrap();
    controller.set_selection(TextSelection::collapsed(1));
    let field = runtime.focused_element().expect("mounted editor");
    let render = runtime.tree().render_id(field).unwrap();
    assert!(node.has_primary_focus());

    for (shape, input, expected) in [
        (BoxShape::Circle, "B", "AB"),
        (BoxShape::Rectangle, "C", "ABC"),
    ] {
        runtime
            .schedule_update(runtime.tree().root().unwrap(), build(shape))
            .unwrap();
        runtime.run_frame(bounds).unwrap();
        assert_eq!(runtime.focused_element(), Some(field), "{shape:?}");
        assert_eq!(runtime.tree().render_id(field), Some(render));
        assert!(node.has_primary_focus());
        let _ = runtime.handle_input(InputEvent::Text(input.into()));
        assert_eq!(controller.text(), expected);
    }
}

#[test]
fn a_live_physical_clip_keeps_the_same_editor_focused_and_connected() {
    use incular_core::{Code, KeyboardEvent, KeyboardKey, NamedKey, PointerPhase};
    use incular_platform::TextInputCommand;
    use incular_widgets::{ClipReclip, ClipShape, CustomClipper};
    use std::{cell::Cell, rc::Rc};

    struct EditorClip {
        x: Rc<Cell<f32>>,
        signal: ClipReclip,
    }

    impl CustomClipper for EditorClip {
        fn get_clip(&self, size: Size) -> ClipShape {
            ClipShape::Rect(Rect::from_origin_size(
                Offset::new(self.x.get(), 0.),
                Size::new(60., size.height),
            ))
        }
        fn reclip(&self) -> Option<ClipReclip> {
            Some(self.signal.clone())
        }
    }

    for (direction, start, tap_x, end) in [
        (TextDirection::Ltr, 0., 10., 120.),
        (TextDirection::Rtl, 120., 170., 0.),
    ] {
        let bounds = Constraints::tight(Size::new(180., 40.));
        let text = TextEditingController::with_text("draft");
        let focus = FocusNode::new();
        let x = Rc::new(Cell::new(start));
        let signal = ClipReclip::default();
        let scene = PhysicalShape::from_custom_clipper(
            EditorClip {
                x: x.clone(),
                signal: signal.clone(),
            },
            Color::WHITE,
            EditableText::new(text.clone())
                .focus_node(focus.clone())
                .text_direction(direction),
        )
        .clip_behavior(Clip::HardEdge);
        let mut runtime = Runtime::new(scene.into()).unwrap();
        runtime.set_text_shortcut_platform(TextShortcutPlatform::Linux);
        runtime.run_frame(bounds).unwrap();
        let position = Offset::new(tap_x, 8.);
        assert!(runtime.tree().hit_test(position).is_some());
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::Pointer { phase, position });
        }
        runtime.run_frame(bounds).unwrap();
        assert!(focus.has_primary_focus());
        let editor = runtime.focused_element().unwrap();
        let render = runtime.tree().render_id(editor).unwrap();
        let client = runtime.flutter_text_input_configuration().unwrap().0;
        let selection = TextSelection::new(1, 3);
        text.set_selection(selection);
        runtime.run_frame(bounds).unwrap();
        let _ = runtime.take_text_input_commands();

        x.set(end);
        signal.notify();
        runtime.run_frame(bounds).unwrap();
        assert!(runtime.tree().hit_test(position).is_none());
        assert_eq!(runtime.focused_element(), Some(editor));
        assert_eq!(runtime.tree().render_id(editor), Some(render));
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
                        | TextInputCommand::Clear { .. },
                ))
        );

        let _ = runtime.handle_input(InputEvent::Key(KeyboardEvent::key_down(
            KeyboardKey::Named(NamedKey::Backspace),
            Code::Backspace,
        )));
        assert_eq!(text.text(), "dft");

        focus.unfocus();
        runtime.run_frame(bounds).unwrap();
        assert!(!focus.has_primary_focus());
        let tap = |runtime: &mut Runtime| {
            for phase in [PointerPhase::Down, PointerPhase::Up] {
                let _ = runtime.handle_input(InputEvent::Pointer { phase, position });
            }
            runtime.run_frame(bounds).unwrap();
        };
        tap(&mut runtime);
        assert!(!focus.has_primary_focus());
        x.set(start);
        signal.notify();
        runtime.run_frame(bounds).unwrap();
        tap(&mut runtime);
        assert!(focus.has_primary_focus());
        assert_eq!(runtime.focused_element(), Some(editor));
        assert_eq!(runtime.tree().render_id(editor), Some(render));
        assert_ne!(
            runtime.flutter_text_input_configuration().unwrap().0,
            client
        );
    }
}

#[test]
fn removing_the_physical_child_closes_its_editor_client_and_the_first_tap_reopens_it() {
    use incular_core::{Code, KeyboardEvent, KeyboardKey, NamedKey, PointerPhase};
    use incular_platform::TextInputCommand;
    use incular_widgets::{CircleBorder, ShapeBorderClipper};
    use std::rc::Rc;

    let bounds = Constraints::tight(Size::new(180., 40.));
    for custom in [false, true] {
        let focus = FocusNode::new();
        let text = TextEditingController::with_text("draft");
        let outline = ShapeBorderClipper::new(Rc::new(CircleBorder::new(BorderSide::NONE)), None);
        let scene = |visible| -> Widget {
            let editor = || {
                EditableText::new(text.clone())
                    .focus_node(focus.clone())
                    .text_direction(TextDirection::Ltr)
            };
            if custom {
                let shape = PhysicalShape::builder()
                    .color(Color::WHITE)
                    .clipper(outline.clone())
                    .elevation(4.);
                if visible {
                    shape.child(editor()).build().into()
                } else {
                    shape.build().into()
                }
            } else {
                let model = PhysicalModel::builder().color(Color::WHITE).elevation(4.);
                if visible {
                    model.child(editor()).build().into()
                } else {
                    model.build().into()
                }
            }
        };
        let tap = |runtime: &mut Runtime| {
            for phase in [PointerPhase::Down, PointerPhase::Up] {
                let _ = runtime.handle_input(InputEvent::Pointer {
                    phase,
                    position: Offset::new(90., 20.),
                });
            }
            runtime.run_frame(bounds).unwrap();
        };
        let mut runtime = Runtime::new(scene(true)).unwrap();
        runtime.set_text_shortcut_platform(TextShortcutPlatform::Linux);
        runtime.run_frame(bounds).unwrap();
        let root = runtime.tree().root().unwrap();
        let shell = runtime.tree().render_id(root).unwrap();
        tap(&mut runtime);
        assert!(focus.has_primary_focus(), "{custom}");
        let editor = runtime.focused_element().unwrap();
        let client = runtime.flutter_text_input_configuration().unwrap().0;
        let _ = runtime.take_text_input_commands();

        runtime.schedule_update(root, scene(false)).unwrap();
        runtime.run_frame(bounds).unwrap();
        runtime.run_frame(bounds).unwrap();
        assert_eq!(runtime.tree().render_id(root), Some(shell));
        assert!(!focus.has_primary_focus(), "{custom}");
        assert!(runtime.focused_element().is_none());
        assert!(runtime.flutter_text_input_configuration().is_none());
        let commands = runtime.take_text_input_commands();
        assert_eq!(
            commands
                .iter()
                .filter(|command| matches!(
                    command,
                    TextInputCommand::Clear { client: cleared } if *cleared == client
                ))
                .count(),
            1,
            "{commands:?}",
        );
        let _ = runtime.handle_input(InputEvent::Key(KeyboardEvent::key_down(
            KeyboardKey::Named(NamedKey::Backspace),
            Code::Backspace,
        )));
        assert_eq!(text.text(), "draft");

        runtime.schedule_update(root, scene(true)).unwrap();
        runtime.run_frame(bounds).unwrap();
        assert_eq!(runtime.tree().render_id(root), Some(shell));
        assert!(!focus.has_primary_focus());
        tap(&mut runtime);
        assert!(focus.has_primary_focus());
        assert_ne!(runtime.focused_element(), Some(editor));
        assert_ne!(
            runtime.flutter_text_input_configuration().unwrap().0,
            client
        );
    }
}
