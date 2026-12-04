use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{Alignment, Constraints};
use incular_core::{InputEvent, Offset, PointerPhase, Rect, Size};
use incular_rendering::LayerLink;
use incular_runtime::Runtime;
use incular_widgets::{
    CompositedTransformFollower, CompositedTransformTarget, Directionality, GestureDetector,
    HitTestBehavior, Positioned, SizedBox, Stack, TextDirection, Widget, internal::Key,
};

const ALIGNMENTS: [Alignment; 5] = [
    Alignment::TOP_LEFT,
    Alignment::TOP_RIGHT,
    Alignment::CENTER,
    Alignment::BOTTOM_LEFT,
    Alignment::BOTTOM_RIGHT,
];
const TARGET: Offset = Offset::new(123., 456.);
const FOLLOWER_SIZE: Size = Size {
    width: 2.,
    height: 2.,
};
const TARGET_SIZE: Size = Size {
    width: 10.,
    height: 10.,
};

fn exercise(target_anchor: Alignment, follower_anchor: Alignment, expected: Offset) {
    let link = LayerLink::new();
    let calls = Rc::new(Cell::new(0));
    let child: Widget = SizedBox::square(2.).into();
    let detector = GestureDetector::new(child.with_key("follower child"))
        .behavior(HitTestBehavior::Opaque)
        .on_tap({
            let calls = calls.clone();
            move || calls.set(calls.get() + 1)
        });
    let detector = Widget::from(detector).with_key("opaque detector");
    let target = Positioned::new(CompositedTransformTarget::new(
        link.clone(),
        SizedBox::square(10.),
    ))
    .left(TARGET.x)
    .top(TARGET.y);
    let follower = CompositedTransformFollower::new(link, detector)
        .target_anchor(target_anchor)
        .follower_anchor(follower_anchor);
    let scene = Directionality::new(
        TextDirection::Ltr,
        Stack::new([Widget::from(target), Widget::from(follower)]),
    );
    let mut runtime = Runtime::new(scene.into()).unwrap();
    let now = Instant::now();
    runtime
        .run_frame_at(Constraints::tight(Size::new(800., 600.)), now)
        .unwrap();
    for key in ["opaque detector", "follower child"] {
        let tree = runtime.tree();
        let element = tree.element_with_key(&Key::from(key)).unwrap();
        assert_eq!(
            tree.element_bounds(element),
            Some(Rect::from_origin_size(expected, FOLLOWER_SIZE)),
            "target {target_anchor:?}, follower {follower_anchor:?}, key {key}"
        );
    }
    assert_eq!(calls.get(), 0);
    for (index, phase) in [PointerPhase::Down, PointerPhase::Up]
        .into_iter()
        .enumerate()
    {
        let _ = runtime.handle_input_at(
            InputEvent::Pointer {
                phase,
                position: expected + Offset::new(1., 1.),
            },
            now + Duration::from_millis(16 + index as u64),
        );
    }
    assert_eq!(calls.get(), 1);
}

#[test]
fn original_opaque_detector_uses_the_default_anchors() {
    exercise(Alignment::TOP_LEFT, Alignment::TOP_LEFT, TARGET);
}

#[test]
fn applying_each_anchor_pair_moves_the_actual_gesture_target() {
    for target in ALIGNMENTS {
        for follower in ALIGNMENTS {
            let expected = TARGET
                + Offset::new(
                    (target.x + 1.) * TARGET_SIZE.width / 2.,
                    (target.y + 1.) * TARGET_SIZE.height / 2.,
                )
                - Offset::new(
                    (follower.x + 1.) * FOLLOWER_SIZE.width / 2.,
                    (follower.y + 1.) * FOLLOWER_SIZE.height / 2.,
                );
            exercise(target, follower, expected);
        }
    }
}

#[test]
fn an_unlinked_hidden_follower_keeps_the_editor_and_refocuses_on_the_first_relinked_tap() {
    use incular_core::{Code, KeyboardEvent, KeyboardKey, NamedKey};
    use incular_platform::{FlutterTextInputControls, TextInputCommand};
    use incular_runtime::TextShortcutPlatform;
    use incular_text::{TextEditingController, TextSelection};
    use incular_widgets::{EditableText, FocusNode};

    let link = LayerLink::new();
    let focus = FocusNode::new();
    let text = TextEditingController::with_text("draft");
    let bounds = Constraints::tight(Size::new(180., 100.));
    let initial = Offset::new(40., 20.);
    let scene = |target: Option<Offset>, show_when_unlinked| -> Widget {
        let mut children = Vec::new();
        if let Some(target) = target {
            children.push(
                Widget::from(
                    Positioned::new(CompositedTransformTarget::new(
                        link.clone(),
                        SizedBox::square(20.),
                    ))
                    .left(target.x)
                    .top(target.y),
                )
                .with_key("leader slot"),
            );
        }
        let editor = EditableText::new(text.clone())
            .focus_node(focus.clone())
            .text_direction(TextDirection::Ltr);
        let follower = CompositedTransformFollower::new(
            link.clone(),
            SizedBox::from_size(Size::new(140., 40.)).child(editor),
        )
        .offset(Offset::new(5., 3.))
        .show_when_unlinked(show_when_unlinked);
        children.push(
            Widget::from(Positioned::new(follower).left(0.).top(0.)).with_key("follower slot"),
        );
        Stack::new(children).into()
    };
    let mut runtime = Runtime::new(scene(Some(initial), false)).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Linux);
    runtime.run_frame(bounds).unwrap();
    let root = runtime.tree().root().unwrap();
    let tap = |runtime: &mut Runtime, position| {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::Pointer { phase, position });
        }
        runtime.run_frame(bounds).unwrap();
    };
    tap(&mut runtime, Offset::new(53., 31.));
    assert!(focus.has_primary_focus());
    let editor = runtime.focused_element().unwrap();
    let render = runtime.tree().render_id(editor).unwrap();
    let client = runtime.flutter_text_input_configuration().unwrap().0;
    let selection = TextSelection::new(1, 3);
    text.set_selection(selection);
    runtime.run_frame(bounds).unwrap();
    let _ = runtime.take_text_input_commands();

    let (_, configuration) = runtime.flutter_text_input_configuration().unwrap();
    let mut controls = FlutterTextInputControls::new(false);
    assert!(controls.attach_existing(client, configuration, |_| {}));
    assert!(
        runtime
            .show_flutter_text_input(client, &mut controls)
            .unwrap()
    );
    let _ = controls.take_platform_calls();

    runtime
        .schedule_update(root, scene(Some(Offset::new(60., 35.)), false))
        .unwrap();
    runtime.run_frame(bounds).unwrap();
    assert!(
        runtime
            .publish_flutter_text_input_snapshot(&mut controls)
            .unwrap()
    );
    let messages = controls.take_platform_calls();
    let geometry = messages
        .iter()
        .find(|message| message.method == "TextInput.setEditableSizeAndTransform")
        .expect("leader motion updates the host geometry");
    assert_eq!(geometry.arguments["transform"][12], 65.);
    assert_eq!(geometry.arguments["transform"][13], 38.);
    assert_eq!(
        runtime.flutter_text_input_configuration().unwrap().0,
        client
    );
    assert_eq!(runtime.focused_element(), Some(editor));

    runtime.schedule_update(root, scene(None, false)).unwrap();
    runtime.run_frame(bounds).unwrap();
    assert!(
        runtime
            .publish_flutter_text_input_snapshot(&mut controls)
            .unwrap()
    );
    let messages = controls.take_platform_calls();
    let geometry = messages
        .iter()
        .find(|message| message.method == "TextInput.setEditableSizeAndTransform")
        .expect("the absent leader retires its last host geometry");
    assert_eq!(geometry.arguments["transform"][12], 0.);
    assert_eq!(geometry.arguments["transform"][13], 0.);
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
                    | TextInputCommand::Clear { .. }
                    | TextInputCommand::Hide { .. }
            ))
    );
    let _ = runtime.handle_input(InputEvent::Key(KeyboardEvent::key_down(
        KeyboardKey::Named(NamedKey::Backspace),
        Code::Backspace,
    )));
    assert_eq!(text.text(), "dft");

    focus.unfocus();
    runtime.run_frame(bounds).unwrap();
    tap(&mut runtime, Offset::new(53., 31.));
    assert!(!focus.has_primary_focus());
    runtime.schedule_update(root, scene(None, true)).unwrap();
    runtime.run_frame(bounds).unwrap();
    tap(&mut runtime, Offset::new(8., 8.));
    assert!(focus.has_primary_focus());
    assert_eq!(runtime.focused_element(), Some(editor));
    focus.unfocus();
    runtime.run_frame(bounds).unwrap();

    runtime
        .schedule_update(root, scene(Some(initial), false))
        .unwrap();
    runtime.run_frame(bounds).unwrap();
    tap(&mut runtime, Offset::new(53., 31.));
    assert!(focus.has_primary_focus());
    assert_eq!(runtime.focused_element(), Some(editor));
    assert_eq!(runtime.tree().render_id(editor), Some(render));
    assert_ne!(
        runtime.flutter_text_input_configuration().unwrap().0,
        client
    );
}
