//! Mounted comparison of Flutter 3.50's Feedback widget helpers.
use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Constraints, TargetPlatform, TextDirection};
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size, time::Instant,
};
use incular_platform::{HapticFeedbackType, SemanticsEvent, SystemSoundType};
use incular_runtime::Runtime;
use incular_semantics::{SemanticActionKind, SemanticNodeId};
use incular_widgets::{Builder, Center, Directionality, Feedback, GestureDetector, Text, Widget};

#[derive(Clone, Debug, PartialEq)]
enum Effect {
    Event(Option<SemanticNodeId>, SemanticsEvent),
    Sound(SystemSoundType),
    Haptic(HapticFeedbackType),
    Callback,
}

fn check(platform: TargetPlatform, long: bool, wrapped: bool) {
    let output = Rc::new(RefCell::new(Vec::<Effect>::new()));
    let built = output.clone();
    let widget = Builder::new(move |context| {
        let feedback = Feedback::of(context);
        let callback = {
            let output = built.clone();
            move || output.borrow_mut().push(Effect::Callback)
        };
        let detector = GestureDetector::new(Text::new("X"));
        let detector = match (long, wrapped) {
            (false, false) => detector.on_tap(move || feedback.for_tap()),
            (true, false) => detector.on_long_press(move || feedback.for_long_press()),
            (false, true) => detector.on_tap(feedback.wrap_for_tap(Some(callback)).unwrap()),
            (true, true) => {
                detector.on_long_press(feedback.wrap_for_long_press(Some(callback)).unwrap())
            }
        };
        Widget::from(detector).with_key("gesture-feedback-source")
    });
    let widget = Directionality::new(TextDirection::Ltr, Center::new(widget));
    let mut runtime = Runtime::new(Widget::environment_scope(platform, widget.into())).unwrap();

    runtime.set_semantics_event_handler(Some(Rc::new({
        let output = output.clone();
        move |node, event| output.borrow_mut().push(Effect::Event(node, event))
    })));
    runtime.set_haptic_feedback_handler(Some(Rc::new({
        let output = output.clone();
        move |effect| output.borrow_mut().push(Effect::Haptic(effect))
    })));
    runtime.system_sound().bind_host({
        let output = output.clone();
        move |effect| output.borrow_mut().push(Effect::Sound(effect))
    });

    let start = Instant::now();
    let frame = |runtime: &mut Runtime, ms| {
        runtime
            .run_frame_at(
                Constraints::tight(Size::new(800., 600.)),
                start + Duration::from_millis(ms),
            )
            .unwrap();
    };
    let pointer = |runtime: &mut Runtime, phase, ms| {
        runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 1,
                kind: PointerDeviceKind::Touch,
                buttons: if phase == PointerPhase::Down {
                    PRIMARY_POINTER_BUTTON
                } else {
                    0
                },
                button: Some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::EMPTY,
                phase,
                position: Offset::new(400., 300.),
            },
            start + Duration::from_millis(ms),
        );
    };
    frame(&mut runtime, 0);
    assert!(output.borrow().is_empty(), "no effects for merely mounting");
    let element = runtime
        .tree()
        .element_with_key(&"gesture-feedback-source".into())
        .unwrap();
    let node = runtime
        .tree()
        .semantic_node_for_element(element)
        .expect("gesture semantic node");
    let action = if long {
        SemanticActionKind::LongPress
    } else {
        SemanticActionKind::Activate
    };
    assert!(
        runtime
            .tree()
            .semantics()
            .node(node)
            .unwrap()
            .supports_action(action)
    );

    pointer(&mut runtime, PointerPhase::Down, 10);
    assert!(output.borrow().is_empty(), "gesture was not accepted yet");
    if long {
        frame(&mut runtime, 509);
        assert!(output.borrow().is_empty(), "long press must not fire early");
        frame(&mut runtime, 510);
        pointer(&mut runtime, PointerPhase::Up, 530);
    } else {
        pointer(&mut runtime, PointerPhase::Up, 30);
    }
    frame(&mut runtime, 550);
    frame(&mut runtime, 1_550);

    let event = if long {
        SemanticsEvent::LongPress
    } else {
        SemanticsEvent::Tap
    };
    let mut expected = vec![Effect::Event(Some(node), event)];
    match (platform, long) {
        (TargetPlatform::Android, false) => expected.push(Effect::Sound(SystemSoundType::Click)),
        (TargetPlatform::Android, true) => {
            expected.push(Effect::Haptic(HapticFeedbackType::Vibrate))
        }
        (TargetPlatform::Ios, true) => {
            expected.push(Effect::Sound(SystemSoundType::Click));
            expected.push(Effect::Haptic(HapticFeedbackType::HeavyImpact));
        }
        _ => {}
    }
    if wrapped {
        expected.push(Effect::Callback);
    }
    assert_eq!(*output.borrow(), expected);
}

#[test]
fn android_for_tap() {
    check(TargetPlatform::Android, false, false);
}

#[test]
fn android_wrap_for_tap() {
    check(TargetPlatform::Android, false, true);
}

#[test]
fn android_for_long_press() {
    check(TargetPlatform::Android, true, false);
}

#[test]
fn android_wrap_for_long_press() {
    check(TargetPlatform::Android, true, true);
}

#[test]
fn ios_for_tap_is_silent() {
    check(TargetPlatform::Ios, false, false);
}

#[test]
fn ios_for_long_press_uses_click_and_heavy_impact() {
    check(TargetPlatform::Ios, true, false);
}

#[test]
fn absent_callbacks_and_an_unmounted_handle_never_emit_feedback() {
    let feedback = Rc::new(RefCell::new(None::<Feedback>));
    let widget = Builder::new({
        let feedback = feedback.clone();
        move |context| {
            let mounted = Feedback::of(context);
            assert!(mounted.wrap_for_tap(None::<fn()>).is_none());
            assert!(mounted.wrap_for_long_press(None::<fn()>).is_none());
            feedback.borrow_mut().replace(mounted);
            incular_widgets::SizedBox::shrink().into()
        }
    });
    let root = Widget::environment_scope(TargetPlatform::Android, Center::new(widget).into());
    let mut runtime = Runtime::new(root).unwrap();
    let sounds = Rc::new(RefCell::new(Vec::new()));
    runtime.system_sound().bind_host({
        let sounds = sounds.clone();
        move |sound| sounds.borrow_mut().push(sound)
    });
    let now = Instant::now();
    runtime
        .run_frame_at(Constraints::tight(Size::new(800., 600.)), now)
        .unwrap();
    let mounted = feedback
        .borrow_mut()
        .take()
        .expect("captured mounted handle");
    assert!(sounds.borrow().is_empty());
    mounted.for_tap();
    assert_eq!(*sounds.borrow(), [SystemSoundType::Click]);
    let root = runtime.tree().root().unwrap();
    runtime
        .tree_mut()
        .update(
            root,
            Widget::environment_scope(
                TargetPlatform::Android,
                Center::new(incular_widgets::SizedBox::shrink()).into(),
            ),
        )
        .unwrap();
    // The builder lives below a layout entrypoint; reconcile the staged
    // replacement before invoking the handle captured by the old builder.
    runtime
        .run_frame_at(
            Constraints::tight(Size::new(800., 600.)),
            now + std::time::Duration::from_millis(16),
        )
        .unwrap();
    assert!(
        feedback.borrow().is_none(),
        "the old builder must no longer run"
    );
    mounted.for_tap();
    assert_eq!(*sounds.borrow(), [SystemSoundType::Click]);
}
