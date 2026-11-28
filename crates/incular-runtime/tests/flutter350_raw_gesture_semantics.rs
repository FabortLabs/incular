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

fn tap_factory() -> GestureRecognizerFactoryWithHandlers<incular_widgets::TapGestureRecognizer> {
    GestureRecognizerFactoryWithHandlers::with_initializer(|_| {})
}

fn long_factory() -> GestureRecognizerFactoryWithHandlers<
    incular_widgets::ArenaGestureRecognizer<incular_widgets::LongPressGestureRecognizer>,
> {
    use incular_widgets::{ArenaGestureRecognizer, LongPressGestureRecognizer};
    GestureRecognizerFactoryWithHandlers::new(
        || {
            ArenaGestureRecognizer::new(
                LongPressGestureRecognizer::new(GestureCallbacks::default()),
            )
        },
        |_| {},
    )
}

fn detector(child: RawGestureDetector) -> Widget {
    Center::new(child).into()
}

#[test]
fn default_semantic_actions_describe_installed_tap_and_long_press_even_without_callbacks() {
    let view = |which| {
        let raw = RawGestureDetector::new(Container::new());
        detector(match which {
            1 => raw.gesture(tap_factory()),
            2 => raw.gesture(long_factory()),
            _ => raw,
        })
    };
    let mut runtime = Runtime::new(view(0)).unwrap();
    frame(&mut runtime);
    assert!(runtime.tree().semantics().iter().all(|(_, n)| {
        !n.actions.contains(&SemanticActionKind::Activate)
            && !n.actions.contains(&SemanticActionKind::LongPress)
    }));
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, view(2)).unwrap();
    frame(&mut runtime);
    let node = action_id(&runtime, SemanticActionKind::LongPress);
    assert!(runtime.dispatch_semantic_action(node, SemanticAction::LongPress));
    assert!(!runtime.dispatch_semantic_action(node, SemanticAction::Activate));

    runtime.schedule_update(root, view(1)).unwrap();
    frame(&mut runtime);
    assert_eq!(node, action_id(&runtime, SemanticActionKind::Activate));
    assert!(runtime.dispatch_semantic_action(node, SemanticAction::Activate));
    assert!(!runtime.dispatch_semantic_action(node, SemanticAction::LongPress));
}

#[test]
fn default_accessibility_tap_dispatches_only_primary_callbacks_in_order() {
    use incular_widgets::TapGestureRecognizer;
    let trace = Rc::new(RefCell::new(Vec::new()));
    let geometry = |global, local, kind| {
        assert_eq!(global, Offset::new(160., 110.));
        assert_eq!(local, Offset::new(50., 40.));
        assert_eq!(kind, PointerDeviceKind::Unknown);
    };
    let factory = GestureRecognizerFactoryWithHandlers::new(TapGestureRecognizer::default, {
        let trace = trace.clone();
        move |recognizer| {
            recognizer.set_callbacks(GestureCallbacks {
                on_tap_down: Some(Rc::new({
                    let trace = trace.clone();
                    move |d| {
                        geometry(d.global_position, d.local_position, d.kind);
                        trace.borrow_mut().push("down");
                    }
                })),
                on_tap_up: Some(Rc::new({
                    let trace = trace.clone();
                    move |d| {
                        geometry(d.global_position, d.local_position, d.kind);
                        trace.borrow_mut().push("up");
                    }
                })),
                on_tap: Some(Rc::new({
                    let trace = trace.clone();
                    move || trace.borrow_mut().push("tap")
                })),
                on_tap_cancel: Some(Rc::new(|| panic!("not cancelled"))),
                secondary: {
                    let mut groups = GestureCallbacks::default().secondary;
                    groups.on_tap_down = Some(Rc::new(|_| panic!("not a secondary press")));
                    groups
                },
                tertiary: {
                    let mut groups = GestureCallbacks::default().tertiary;
                    groups.on_tap_down = Some(Rc::new(|_| panic!("not a tertiary press")));
                    groups
                },
                ..Default::default()
            });
        }
    });
    let mut runtime = Runtime::new(detector(
        RawGestureDetector::new(SizedBox::new().width(100.).height(80.)).gesture(factory),
    ))
    .unwrap();
    frame(&mut runtime);
    let node = action_id(&runtime, SemanticActionKind::Activate);
    assert!(runtime.dispatch_semantic_action(node, SemanticAction::Activate));
    assert_eq!(trace.borrow().as_slice(), ["down", "up", "tap"]);
}

#[test]
fn default_accessibility_long_press_runs_its_complete_primary_callback_sequence() {
    use incular_widgets::{ArenaGestureRecognizer, LongPressGestureRecognizer};
    let trace = Rc::new(RefCell::new(Vec::new()));
    let mark = |name| {
        let trace = trace.clone();
        move || trace.borrow_mut().push(name)
    };
    let down = mark("down");
    let start = mark("start");
    let end = mark("end");
    let callbacks = GestureCallbacks {
        on_long_press_down: Some(Rc::new(move |details| {
            assert_eq!(details.kind, None);
            assert_eq!(details.global_position, Offset::new(160., 110.));
            down();
        })),
        on_long_press_start: Some(Rc::new(move |d| {
            assert_eq!(d.local_position, Offset::new(50., 40.));
            start();
        })),
        on_long_press: Some(Rc::new(mark("hold"))),
        on_long_press_end: Some(Rc::new(move |d| {
            assert_eq!(d.velocity.pixels_per_second, Offset::ZERO);
            end();
        })),
        on_long_press_up: Some(Rc::new(mark("up"))),
        on_long_press_cancel: Some(Rc::new(|| panic!("not cancelled"))),
        on_long_press_move_update: Some(Rc::new(|_| panic!("no movement"))),
        ..Default::default()
    };
    let factory = GestureRecognizerFactoryWithHandlers::new(
        move || ArenaGestureRecognizer::new(LongPressGestureRecognizer::new(callbacks.clone())),
        |_| {},
    );
    let mut runtime = Runtime::new(detector(
        RawGestureDetector::new(SizedBox::new().width(100.).height(80.)).gesture(factory),
    ))
    .unwrap();
    frame(&mut runtime);
    let node = action_id(&runtime, SemanticActionKind::LongPress);
    assert!(runtime.dispatch_semantic_action(node, SemanticAction::LongPress));
    assert_eq!(
        trace.borrow().as_slice(),
        ["down", "start", "hold", "end", "up"]
    );
}

#[test]
fn custom_override_and_built_in_recognizers_switch_both_ways_on_the_same_node() {
    let tap = tap_factory();
    let long = long_factory();
    let view = |custom| {
        let raw = RawGestureDetector::new(Container::new())
            .gesture(tap.clone())
            .gesture(long.clone());
        detector(if custom {
            raw.semantics(SemanticsGestureDelegate::new().on_tap(|| {}))
        } else {
            raw
        })
    };
    let mut runtime = Runtime::new(view(false)).unwrap();
    frame(&mut runtime);
    let node = action_id(&runtime, SemanticActionKind::Activate);
    assert_eq!(node, action_id(&runtime, SemanticActionKind::LongPress));
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, view(true)).unwrap();
    frame(&mut runtime);
    assert_eq!(node, action_id(&runtime, SemanticActionKind::Activate));
    assert!(!runtime.dispatch_semantic_action(node, SemanticAction::LongPress));
    runtime.schedule_update(root, view(false)).unwrap();
    frame(&mut runtime);
    assert_eq!(node, action_id(&runtime, SemanticActionKind::LongPress));
    assert!(runtime.dispatch_semantic_action(node, SemanticAction::LongPress));
}
