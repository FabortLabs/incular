//! Semantic gesture delegation through the actual retained RawGestureDetector.

use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::Constraints;
use incular_core::{Offset, PointerPhase, Size, time::Instant};
use incular_runtime::Runtime;
use incular_semantics::{SemanticAction, SemanticActionKind, SemanticNodeId};
use incular_widgets::{
    Center, Container, GestureRecognizerFactoryWithHandlers, HitTestBehavior, Padding,
    PointerDeviceKind, RawGestureDetector, RawPointerEvent, SemanticsGestureDelegate, SizedBox,
    Widget,
    internal::{GestureCallbacks, PointerGestureRecognizer},
};

fn frame(runtime: &mut Runtime) {
    runtime
        .run_frame(Constraints::tight(Size::new(320., 220.)))
        .unwrap();
}

fn action_id(runtime: &Runtime, action: SemanticActionKind) -> SemanticNodeId {
    runtime
        .tree()
        .semantics()
        .iter()
        .find_map(|(id, node)| node.actions.contains(&action).then_some(id))
        .unwrap_or_else(|| {
            panic!(
                "missing {action:?}: {}",
                runtime.tree().semantics_debug_dump()
            )
        })
}

fn touch_tap(runtime: &mut Runtime, point: Offset) {
    let now = Instant::now();
    for (phase, delay, buttons) in [(PointerPhase::Down, 0, 1), (PointerPhase::Up, 25, 0)] {
        runtime.handle_raw_pointer_event(RawPointerEvent::new(
            1,
            0,
            PointerDeviceKind::Touch,
            buttons,
            point,
            phase,
            now + Duration::from_millis(delay),
        ));
    }
}

#[test]
fn replacing_a_custom_delegate_retires_its_advertised_action_without_replacing_the_node() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let widget = |long_press| {
        let calls = calls.clone();
        let delegate = if long_press {
            SemanticsGestureDelegate::new().on_long_press(move || calls.borrow_mut().push("long"))
        } else {
            SemanticsGestureDelegate::new().on_tap(move || calls.borrow_mut().push("tap"))
        };
        Widget::from(Center::new(
            RawGestureDetector::new(Container::new()).semantics(delegate),
        ))
    };
    let mut runtime = Runtime::new(widget(false)).unwrap();
    frame(&mut runtime);
    let node = action_id(&runtime, SemanticActionKind::Activate);
    assert!(runtime.dispatch_semantic_action(node, SemanticAction::Activate));
    assert_eq!(calls.borrow().as_slice(), ["tap"]);

    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, widget(true)).unwrap();
    frame(&mut runtime);
    assert_eq!(node, action_id(&runtime, SemanticActionKind::LongPress));
    assert!(!runtime.dispatch_semantic_action(node, SemanticAction::Activate));
    assert!(runtime.dispatch_semantic_action(node, SemanticAction::LongPress));
    assert_eq!(calls.borrow().as_slice(), ["tap", "long"]);
}

#[test]
fn semantic_click_hold_and_drag_callbacks_use_live_raw_detector_geometry() {
    let names = Rc::new(RefCell::new(Vec::new()));
    let details = Rc::new(RefCell::new(Vec::new()));
    let delegate = SemanticsGestureDelegate::new()
        .on_tap({
            let names = names.clone();
            move || names.borrow_mut().push("tap")
        })
        .on_long_press({
            let names = names.clone();
            move || names.borrow_mut().push("long")
        })
        .on_horizontal_drag_update({
            let details = details.clone();
            move |d| details.borrow_mut().push(d)
        })
        .on_vertical_drag_update({
            let details = details.clone();
            move |d| details.borrow_mut().push(d)
        });
    let widget = Padding::all(
        10.,
        Center::new(
            SizedBox::new()
                .width(100.)
                .height(80.)
                .child(RawGestureDetector::without_child().semantics(delegate)),
        ),
    );
    let mut runtime = Runtime::new(widget.into()).unwrap();
    frame(&mut runtime);
    let node = action_id(&runtime, SemanticActionKind::Activate);
    assert!(runtime.dispatch_semantic_action(node, SemanticAction::Activate));
    assert!(runtime.dispatch_semantic_action(node, SemanticAction::LongPress));
    assert!(runtime.dispatch_semantic_action(node, SemanticAction::ScrollLeft));
    assert!(runtime.dispatch_semantic_action(node, SemanticAction::ScrollUp));
    assert_eq!(names.borrow().as_slice(), ["tap", "long"]);
    let detail = details.borrow();
    assert_eq!(detail.len(), 2);
    assert_eq!(detail[0].delta, Offset::new(-80., 0.));
    assert_eq!(detail[0].primary_delta, Some(-80.));
    assert_eq!(detail[1].delta, Offset::new(0., -64.));
    assert_eq!(detail[1].primary_delta, Some(-64.));
    for event in detail.iter() {
        assert_eq!(event.global_position, Offset::new(160., 110.));
        assert_eq!(event.local_position, event.global_position);
        assert_eq!(event.source_time, None);
    }
}

#[test]
fn suppressing_semantic_gestures_does_not_replace_the_pointer_recognizer() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let factory = GestureRecognizerFactoryWithHandlers::new(
        {
            let calls = calls.clone();
            move || {
                PointerGestureRecognizer::new(GestureCallbacks {
                    on_tap: Some(Rc::new({
                        let calls = calls.clone();
                        move || calls.borrow_mut().push("pointer")
                    })),
                    ..Default::default()
                })
            }
        },
        |_| {},
    );
    let widget = |exclude| {
        let calls = calls.clone();
        Widget::from(Center::new(
            RawGestureDetector::new(SizedBox::square(100.))
                .gesture(factory.clone())
                .behavior(HitTestBehavior::Opaque)
                .semantics(
                    SemanticsGestureDelegate::new()
                        .on_tap(move || calls.borrow_mut().push("semantic")),
                )
                .exclude_from_semantics(exclude),
        ))
    };
    let mut runtime = Runtime::new(widget(false)).unwrap();
    frame(&mut runtime);
    let sem = action_id(&runtime, SemanticActionKind::Activate);
    touch_tap(&mut runtime, Offset::new(160., 110.));
    assert_eq!(calls.borrow().as_slice(), ["pointer"]);
    assert!(runtime.dispatch_semantic_action(sem, SemanticAction::Activate));
    assert_eq!(calls.borrow().as_slice(), ["pointer", "semantic"]);
    runtime
        .schedule_update(runtime.tree().root().unwrap(), widget(true))
        .unwrap();
    frame(&mut runtime);
    assert!(!runtime.dispatch_semantic_action(sem, SemanticAction::Activate));
    touch_tap(&mut runtime, Offset::new(160., 110.));
    assert_eq!(
        calls.borrow().as_slice(),
        ["pointer", "semantic", "pointer"]
    );
}
