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

#[test]
fn default_raw_detector_diagnostics_only_list_empty_gestures() {
    let mut runtime = Runtime::new(RawGestureDetector::without_child().into()).unwrap();
    frame(&mut runtime);
    let tree = runtime.tree();
    let root = tree.root().unwrap();
    assert_eq!(
        tree.raw_gesture_detector_diagnostics(root)
            .unwrap()
            .properties(),
        ["gestures: <none>"]
    );
}

#[test]
fn diagnostics_read_the_live_recognizers_and_only_explicit_behavior() {
    let view = RawGestureDetector::new(Container::new())
        .gesture(tap_factory())
        .gesture(long_factory())
        .semantics(SemanticsGestureDelegate::new())
        .behavior(HitTestBehavior::DeferToChild);
    let mut runtime = Runtime::new(view.clone().into()).unwrap();
    frame(&mut runtime);
    let root = runtime.tree().root().unwrap();
    let diagnostics = |runtime: &Runtime| {
        runtime
            .tree()
            .raw_gesture_detector_diagnostics(root)
            .unwrap()
            .properties()
    };
    assert_eq!(
        diagnostics(&runtime),
        [
            "gestures: tap, long press",
            "semantics: SemanticsGestureDelegate()",
            "behavior: deferToChild",
        ]
    );
    let next = view.gestures([incular_widgets::ErasedGestureRecognizerFactory::from(
        long_factory(),
    )]);
    runtime.schedule_update(root, next.into()).unwrap();
    frame(&mut runtime);
    assert_eq!(
        diagnostics(&runtime),
        [
            "gestures: long press",
            "semantics: SemanticsGestureDelegate()",
            "behavior: deferToChild",
        ]
    );
}

#[test]
fn excluded_semantic_delegate_is_not_reported_in_the_diagnostic_properties() {
    let view = RawGestureDetector::new(Container::new()).semantics(SemanticsGestureDelegate::new());
    let mut runtime = Runtime::new(view.clone().into()).unwrap();
    frame(&mut runtime);
    let root = runtime.tree().root().unwrap();
    let diagnostics = |runtime: &Runtime| {
        runtime
            .tree()
            .raw_gesture_detector_diagnostics(root)
            .unwrap()
            .properties()
    };
    assert_eq!(
        diagnostics(&runtime),
        ["gestures: <none>", "semantics: SemanticsGestureDelegate()"]
    );
    runtime
        .schedule_update(root, view.exclude_from_semantics(true).into())
        .unwrap();
    frame(&mut runtime);
    assert_eq!(
        diagnostics(&runtime),
        ["gestures: <none>", "excludeFromSemantics: true"]
    );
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

#[test]
fn default_directional_actions_distinguish_missing_axis_and_pan_even_with_no_callbacks() {
    use incular_widgets::{
        HorizontalDragGestureRecognizer, PanGestureRecognizer, VerticalDragGestureRecognizer,
    };
    let scene = |recognizer| {
        let raw = RawGestureDetector::new(Container::new());
        detector(match recognizer {
            1 => raw.gesture(GestureRecognizerFactoryWithHandlers::<
                HorizontalDragGestureRecognizer,
            >::with_initializer(|_| {})),
            2 => raw.gesture(GestureRecognizerFactoryWithHandlers::<
                VerticalDragGestureRecognizer,
            >::with_initializer(|_| {})),
            3 => raw.gesture(
                GestureRecognizerFactoryWithHandlers::<PanGestureRecognizer>::with_initializer(
                    |_| {},
                ),
            ),
            _ => raw,
        })
    };
    use SemanticActionKind::{ScrollDown, ScrollLeft, ScrollRight, ScrollUp};
    let mut runtime = Runtime::new(scene(0)).unwrap();
    let root = runtime.tree().root().unwrap();
    let actions = [ScrollLeft, ScrollRight, ScrollUp, ScrollDown];
    for (recognizer, expected) in [
        (0, [false, false, false, false]),
        (1, [true, true, false, false]),
        (2, [false, false, true, true]),
        (3, [true, true, true, true]),
    ] {
        runtime.schedule_update(root, scene(recognizer)).unwrap();
        frame(&mut runtime);
        let exposed = actions.map(|action| {
            runtime
                .tree()
                .semantics()
                .iter()
                .any(|(_, node)| node.actions.contains(&action))
        });
        assert_eq!(exposed, expected, "{recognizer}");
    }
}

#[test]
fn axis_then_pan_receive_all_synthetic_phases_in_each_direction() {
    use incular_widgets::{
        HorizontalDragGestureRecognizer, PanGestureRecognizer, VerticalDragGestureRecognizer,
    };
    let trace = Rc::new(RefCell::new(Vec::new()));
    let expected_delta = Rc::new(std::cell::Cell::new(Offset::ZERO));
    macro_rules! callbacks {
        ($down:ident, $start:ident, $update:ident, $end:ident, $prefix:literal, $is_pan:expr) => {{
            GestureCallbacks {
                $down: Some(Rc::new({
                    let trace = trace.clone();
                    move |d| {
                        assert_eq!(d.local_position, Offset::new(50., 40.));
                        assert_eq!(d.global_position, Offset::new(160., 110.));
                        trace.borrow_mut().push(concat!($prefix, "Down"));
                    }
                })),
                $start: Some(Rc::new({
                    let trace = trace.clone();
                    move |d| {
                        assert_eq!(d.source_time, None);
                        trace.borrow_mut().push(concat!($prefix, "Start"));
                    }
                })),
                $update: Some(Rc::new({
                    let trace = trace.clone();
                    let expected_delta = expected_delta.clone();
                    move |d| {
                        let delta = expected_delta.get();
                        assert_eq!(d.delta, delta);
                        assert_eq!(
                            d.primary_delta,
                            Some(if delta.x == 0. { delta.y } else { delta.x })
                        );
                        assert_eq!(d.global_position, d.local_position);
                        trace.borrow_mut().push(concat!($prefix, "Update"));
                    }
                })),
                $end: Some(Rc::new({
                    let trace = trace.clone();
                    let expected_delta = expected_delta.clone();
                    move |d| {
                        assert_eq!(d.primary_velocity, if $is_pan { None } else { Some(0.) });
                        assert_eq!(d.velocity.pixels_per_second, Offset::ZERO);
                        assert_eq!(
                            d.local_position,
                            Offset::new(50., 40.) + expected_delta.get()
                        );
                        assert_eq!(
                            d.global_position,
                            Offset::new(160., 110.) + expected_delta.get()
                        );
                        trace.borrow_mut().push(concat!($prefix, "End"));
                    }
                })),
                ..Default::default()
            }
        }};
    }
    let horizontal = callbacks!(
        on_horizontal_drag_down,
        on_horizontal_drag_start,
        on_horizontal_drag_update,
        on_horizontal_drag_end,
        "H",
        false
    );
    let vertical = callbacks!(
        on_vertical_drag_down,
        on_vertical_drag_start,
        on_vertical_drag_update,
        on_vertical_drag_end,
        "V",
        false
    );
    let pan = callbacks!(
        on_pan_down,
        on_pan_start,
        on_pan_update,
        on_pan_end,
        "P",
        true
    );
    let raw = RawGestureDetector::new(SizedBox::new().width(100.).height(80.))
        // The delegate itself chooses axis before pan, even in this order.
        .gesture(GestureRecognizerFactoryWithHandlers::new(
            move || PanGestureRecognizer::new(pan.clone()),
            |_| {},
        ))
        .gesture(GestureRecognizerFactoryWithHandlers::new(
            move || HorizontalDragGestureRecognizer::new(horizontal.clone()),
            |_| {},
        ))
        .gesture(GestureRecognizerFactoryWithHandlers::new(
            move || VerticalDragGestureRecognizer::new(vertical.clone()),
            |_| {},
        ));
    let mut runtime = Runtime::new(detector(raw)).unwrap();
    frame(&mut runtime);
    let node = action_id(&runtime, SemanticActionKind::ScrollLeft);
    let horizontal = ["HDown", "HStart", "HUpdate", "HEnd"];
    let vertical = ["VDown", "VStart", "VUpdate", "VEnd"];
    for (action, delta, head) in [
        (
            SemanticAction::ScrollLeft,
            Offset::new(-80., 0.),
            horizontal,
        ),
        (
            SemanticAction::ScrollRight,
            Offset::new(80., 0.),
            horizontal,
        ),
        (SemanticAction::ScrollUp, Offset::new(0., -64.), vertical),
        (SemanticAction::ScrollDown, Offset::new(0., 64.), vertical),
    ] {
        expected_delta.set(delta);
        assert!(runtime.dispatch_semantic_action(node, action));
        assert_eq!(
            trace.take(),
            [head, ["PDown", "PStart", "PUpdate", "PEnd"]].concat()
        );
    }
}

#[test]
fn replacing_recognizers_during_layout_refreshes_the_retained_semantic_handlers() {
    use incular_widgets::{HorizontalDragGestureRecognizer, TapGestureRecognizer};
    use std::cell::Cell;
    let choose_tap = Rc::new(Cell::new(false));
    let revision = Rc::new(Cell::new(0));
    let trace = Rc::new(RefCell::new(Vec::new()));
    let builds = Rc::new(Cell::new(0));
    let view = Widget::stateful_layout_builder(revision.clone(), {
        let choose_tap = choose_tap.clone();
        let trace = trace.clone();
        let builds = builds.clone();
        move |_, _| {
            builds.set(builds.get() + 1);
            let raw = RawGestureDetector::new(SizedBox::square(100.));
            if choose_tap.get() {
                raw.gesture(GestureRecognizerFactoryWithHandlers::new(
                    {
                        let trace = trace.clone();
                        move || {
                            TapGestureRecognizer::new(GestureCallbacks {
                                on_tap: Some(Rc::new({
                                    let trace = trace.clone();
                                    move || trace.borrow_mut().push("tap")
                                })),
                                ..Default::default()
                            })
                        }
                    },
                    |_| {},
                ))
                .into()
            } else {
                raw.gesture(GestureRecognizerFactoryWithHandlers::new(
                    {
                        let trace = trace.clone();
                        move || {
                            HorizontalDragGestureRecognizer::new(GestureCallbacks {
                                on_horizontal_drag_start: Some(Rc::new({
                                    let trace = trace.clone();
                                    move |_| trace.borrow_mut().push("horizontal")
                                })),
                                ..Default::default()
                            })
                        }
                    },
                    |_| {},
                ))
                .into()
            }
        }
    });
    let mut runtime = Runtime::new(view).unwrap();
    frame(&mut runtime);
    assert_eq!(builds.get(), 1);
    let node = action_id(&runtime, SemanticActionKind::ScrollLeft);
    assert!(runtime.dispatch_semantic_action(node, SemanticAction::ScrollLeft));
    assert_eq!(trace.take(), ["horizontal"]);

    choose_tap.set(true);
    revision.set(1);
    assert_eq!(builds.get(), 1);
    frame(&mut runtime);
    assert_eq!(builds.get(), 2);
    assert_eq!(node, action_id(&runtime, SemanticActionKind::Activate));
    assert!(!runtime.dispatch_semantic_action(node, SemanticAction::ScrollLeft));
    assert!(runtime.dispatch_semantic_action(node, SemanticAction::Activate));
    assert_eq!(trace.take(), ["tap"]);
}

#[test]
fn a_raw_gesture_keeps_tap_and_optional_focus_on_the_label() {
    use incular_widgets::{
        Directionality, FocusNode, FocusableActionDetector, TapGestureRecognizer, Text,
        TextDirection,
    };
    use std::cell::Cell;

    for focusable in [false, true] {
        let focus = FocusNode::new();
        let taps = Rc::new(Cell::new(0));
        let build = |excluded| -> Widget {
            let factory =
                GestureRecognizerFactoryWithHandlers::new(TapGestureRecognizer::default, {
                    let taps = taps.clone();
                    move |recognizer| {
                        recognizer.set_callbacks(GestureCallbacks {
                            on_tap: Some(Rc::new({
                                let taps = taps.clone();
                                move || taps.set(taps.get() + 1)
                            })),
                            ..Default::default()
                        });
                    }
                });
            let raw = RawGestureDetector::new(Text::new("Raw control"))
                .gesture(factory)
                .exclude_from_semantics(excluded);
            let child = if focusable {
                Widget::from(FocusableActionDetector::new(raw).focus_node(focus.clone()))
            } else {
                raw.into()
            };
            Directionality::new(TextDirection::Rtl, Center::new(child)).into()
        };
        let mut runtime = Runtime::new(build(false)).unwrap();
        frame(&mut runtime);
        let label_id = |runtime: &Runtime| {
            let mut labels = runtime.tree().semantics().iter().filter_map(|(id, node)| {
                (node.label.as_deref() == Some("Raw control")).then_some(id)
            });
            let label = labels.next().unwrap();
            assert!(labels.next().is_none());
            label
        };
        let id = label_id(&runtime);
        let node = runtime.tree().semantics().node(id).unwrap();
        assert_eq!(node.state.text_direction, Some(TextDirection::Rtl));
        assert_eq!(node.actions.contains(&SemanticActionKind::Focus), focusable);
        assert!(
            node.actions.contains(&SemanticActionKind::Activate),
            "focusable={focusable}"
        );
        assert!(runtime.dispatch_semantic_action(id, SemanticAction::Activate));
        assert_eq!(taps.get(), 1);
        if focusable {
            assert!(runtime.dispatch_semantic_action(id, SemanticAction::Focus));
            frame(&mut runtime);
            assert!(focus.has_primary_focus());
        }
        let root = runtime.tree().root().unwrap();
        runtime.schedule_update(root, build(true)).unwrap();
        frame(&mut runtime);
        let node = runtime.tree().semantics().node(label_id(&runtime)).unwrap();
        assert!(!node.actions.contains(&SemanticActionKind::Activate));
        assert_eq!(node.actions.contains(&SemanticActionKind::Focus), focusable);
        touch_tap(&mut runtime, Offset::new(160., 110.));
        assert_eq!(taps.get(), 2);
    }
}

#[test]
fn withdrawing_one_factory_during_a_pending_tap_keeps_the_tap() {
    assert_surviving_raw_recognizer(true, false);
}

#[test]
fn withdrawing_one_factory_during_an_accepted_drag_keeps_the_drag() {
    assert_surviving_raw_recognizer(false, true);
}

#[test]
fn withdrawing_one_factory_does_not_revive_a_loser_after_its_winner_is_removed() {
    assert_surviving_raw_recognizer(true, true);
}

fn assert_surviving_raw_recognizer(remove_drag: bool, move_before_rebuild: bool) {
    use incular_widgets::{HorizontalDragGestureRecognizer, TapGestureRecognizer};

    let calls = Rc::new(RefCell::new(Vec::new()));
    let view = |tap: bool, drag: bool| -> Widget {
        let mut raw = RawGestureDetector::new(SizedBox::from_size(Size::new(120., 80.)))
            .behavior(HitTestBehavior::Opaque);
        if tap {
            raw = raw.gesture(GestureRecognizerFactoryWithHandlers::new(
                TapGestureRecognizer::default,
                {
                    let calls = calls.clone();
                    move |recognizer| {
                        let calls = calls.clone();
                        recognizer.set_callbacks(GestureCallbacks {
                            on_tap: Some(Rc::new(move || calls.borrow_mut().push("tap"))),
                            ..Default::default()
                        });
                    }
                },
            ));
        }
        if drag {
            raw = raw.gesture(GestureRecognizerFactoryWithHandlers::new(
                {
                    let calls = calls.clone();
                    move || {
                        let (start, update, end) = (calls.clone(), calls.clone(), calls.clone());
                        HorizontalDragGestureRecognizer::new(GestureCallbacks {
                            on_horizontal_drag_start: Some(Rc::new(move |_| {
                                start.borrow_mut().push("start")
                            })),
                            on_horizontal_drag_update: Some(Rc::new(move |_| {
                                update.borrow_mut().push("update")
                            })),
                            on_horizontal_drag_end: Some(Rc::new(move |_| {
                                end.borrow_mut().push("end")
                            })),
                            ..Default::default()
                        })
                    }
                },
                |_| {},
            ));
        }
        raw.into()
    };
    let mut runtime = Runtime::new(view(true, true)).unwrap();
    frame(&mut runtime);
    let root = runtime.tree().root().unwrap();
    let now = Instant::now();
    let sample = |runtime: &mut Runtime, phase, x, millis, buttons| {
        runtime.handle_raw_pointer_event(RawPointerEvent::new(
            1,
            0,
            PointerDeviceKind::Touch,
            buttons,
            Offset::new(x, 110.),
            phase,
            now + Duration::from_millis(millis),
        ));
    };
    sample(&mut runtime, PointerPhase::Down, 160., 0, 1);
    if move_before_rebuild {
        sample(&mut runtime, PointerPhase::Move, 185., 25, 1);
        assert_eq!(calls.borrow().first(), Some(&"start"));
        calls.borrow_mut().clear();
    }
    runtime
        .schedule_update(root, view(remove_drag, !remove_drag))
        .unwrap();
    frame(&mut runtime);
    assert_eq!(runtime.tree().root(), Some(root));
    assert!(
        calls.borrow().is_empty(),
        "updating factories must not finish the surviving gesture"
    );
    if move_before_rebuild {
        sample(&mut runtime, PointerPhase::Move, 197., 45, 1);
        sample(&mut runtime, PointerPhase::Up, 197., 60, 0);
        if remove_drag {
            assert!(
                calls.borrow().is_empty(),
                "the earlier arena loss is permanent"
            );
        } else {
            assert_eq!(calls.borrow().as_slice(), ["update", "end"]);
        }
    } else {
        sample(&mut runtime, PointerPhase::Up, 160., 45, 0);
        assert_eq!(calls.borrow().as_slice(), ["tap"]);
    }
}

#[test]
fn a_secondary_mouse_tap_does_not_change_the_primary_semantic_activation() {
    use incular_widgets::TapGestureRecognizer;

    let trace = Rc::new(RefCell::new(Vec::new()));
    let tap = GestureRecognizerFactoryWithHandlers::new(
        {
            let trace = trace.clone();
            move || {
                let (primary, secondary) = (trace.clone(), trace.clone());
                let mut callbacks = GestureCallbacks {
                    on_tap: Some(Rc::new(move || primary.borrow_mut().push("primary"))),
                    ..Default::default()
                };
                callbacks.secondary.on_tap =
                    Some(Rc::new(move || secondary.borrow_mut().push("secondary")));
                TapGestureRecognizer::new(callbacks)
            }
        },
        |_| {},
    );
    let mut runtime = Runtime::new(
        RawGestureDetector::new(SizedBox::expand())
            .gesture(tap)
            .behavior(HitTestBehavior::Opaque)
            .into(),
    )
    .unwrap();
    frame(&mut runtime);
    let node = action_id(&runtime, SemanticActionKind::Activate);
    let now = Instant::now();
    for (phase, delay, buttons) in [(PointerPhase::Down, 0, 2), (PointerPhase::Up, 25, 0)] {
        runtime.handle_raw_pointer_event(RawPointerEvent::new(
            1,
            0,
            PointerDeviceKind::Mouse,
            buttons,
            Offset::new(160., 110.),
            phase,
            now + Duration::from_millis(delay),
        ));
    }
    assert_eq!(trace.borrow().as_slice(), ["secondary"]);
    frame(&mut runtime);
    assert_eq!(action_id(&runtime, SemanticActionKind::Activate), node);
    assert!(runtime.dispatch_semantic_action(node, SemanticAction::Activate));
    assert_eq!(trace.borrow().as_slice(), ["secondary", "primary"]);
}

#[test]
fn filtering_a_mounted_raw_detector_updates_actions_but_preserves_pending_touch() {
    use incular_widgets::{
        Directionality, HorizontalDragGestureRecognizer, TapGestureRecognizer, Text, TextDirection,
    };
    use std::cell::Cell;

    for custom_delegate in [false, true] {
        let taps = Rc::new(Cell::new(0));
        let initializations = Rc::new(Cell::new(0));
        let deltas = Rc::new(RefCell::new(Vec::new()));
        let on_tap = {
            let taps = taps.clone();
            move || taps.set(taps.get() + 1)
        };
        let on_drag = {
            let deltas = deltas.clone();
            move |details: incular_widgets::DragUpdateDetails| {
                deltas.borrow_mut().push(details.primary_delta.unwrap());
            }
        };
        let mut raw = RawGestureDetector::new(
            SizedBox::new()
                .width(100.)
                .height(80.)
                .child(Center::new(Text::new("Retained control"))),
        )
        .behavior(HitTestBehavior::Opaque)
        .gesture(GestureRecognizerFactoryWithHandlers::new(
            {
                let on_tap = on_tap.clone();
                move || {
                    TapGestureRecognizer::new(GestureCallbacks {
                        on_tap: Some(Rc::new(on_tap.clone())),
                        ..Default::default()
                    })
                }
            },
            {
                let initializations = initializations.clone();
                move |_| initializations.set(initializations.get() + 1)
            },
        ))
        .gesture(GestureRecognizerFactoryWithHandlers::new(
            {
                let on_drag = on_drag.clone();
                move || {
                    HorizontalDragGestureRecognizer::new(GestureCallbacks {
                        on_horizontal_drag_update: Some(Rc::new(on_drag.clone())),
                        ..Default::default()
                    })
                }
            },
            |_| {},
        ));
        if custom_delegate {
            raw = raw.semantics(
                SemanticsGestureDelegate::new()
                    .on_tap(on_tap)
                    .on_horizontal_drag_update(on_drag),
            );
        }

        let build = |detector| -> Widget {
            Directionality::new(TextDirection::Ltr, Center::new(detector)).into()
        };
        let mut runtime = Runtime::new(build(raw.clone())).unwrap();
        frame(&mut runtime);
        let root = runtime.tree().root().unwrap();
        let find_label = |runtime: &Runtime| {
            runtime
                .tree()
                .semantics()
                .iter()
                .find_map(|(id, node)| {
                    (node.label.as_deref() == Some("Retained control")).then_some(id)
                })
                .expect("the label survives filtering")
        };
        let has = |runtime: &Runtime, id, action| {
            runtime
                .tree()
                .semantics()
                .node(id)
                .unwrap()
                .actions
                .contains(&action)
        };

        let initial = find_label(&runtime);
        assert!(has(&runtime, initial, SemanticActionKind::Activate));
        assert!(has(&runtime, initial, SemanticActionKind::ScrollLeft));
        assert!(has(&runtime, initial, SemanticActionKind::ScrollRight));
        let now = Instant::now();
        let event = |phase, buttons, time| {
            RawPointerEvent::new(
                1,
                0,
                PointerDeviceKind::Touch,
                buttons,
                Offset::new(160., 110.),
                phase,
                time,
            )
        };
        runtime.handle_raw_pointer_event(event(PointerPhase::Down, 1, now));
        runtime
            .schedule_update(
                root,
                build(
                    raw.clone()
                        .semantics_actions([SemanticActionKind::ScrollRight]),
                ),
            )
            .unwrap();
        frame(&mut runtime);
        assert_eq!(find_label(&runtime), initial);
        assert_eq!(initializations.get(), 1);
        assert!(!has(&runtime, initial, SemanticActionKind::Activate));
        assert!(!has(&runtime, initial, SemanticActionKind::ScrollLeft));
        assert!(has(&runtime, initial, SemanticActionKind::ScrollRight));
        assert!(!runtime.dispatch_semantic_action(initial, SemanticAction::Activate));
        assert!(!runtime.dispatch_semantic_action(initial, SemanticAction::ScrollLeft));
        assert_eq!(taps.get(), 0);
        assert!(deltas.borrow().is_empty());
        assert!(runtime.dispatch_semantic_action(initial, SemanticAction::ScrollRight));
        assert_eq!(deltas.borrow().as_slice(), [80.]);
        runtime.handle_raw_pointer_event(event(
            PointerPhase::Up,
            0,
            now + Duration::from_millis(25),
        ));
        assert_eq!(taps.get(), 1);

        // A normal descriptor rebuild can change a pointer setting along
        // with the filter and should still reserve the same semantic ID.
        runtime
            .schedule_update(
                root,
                build(
                    raw.clone()
                        .behavior(HitTestBehavior::DeferToChild)
                        .semantics_actions([]),
                ),
            )
            .unwrap();
        frame(&mut runtime);
        let passive = find_label(&runtime);
        assert_ne!(passive, initial);
        assert!(!has(&runtime, passive, SemanticActionKind::ScrollRight));
        assert!(!runtime.dispatch_semantic_action(initial, SemanticAction::ScrollRight));
        assert_eq!(deltas.borrow().as_slice(), [80.]);

        runtime
            .schedule_update(
                root,
                build(
                    raw.clone()
                        .semantics_actions([SemanticActionKind::Activate]),
                ),
            )
            .unwrap();
        frame(&mut runtime);
        let restored = find_label(&runtime);
        assert_eq!(restored, initial);
        assert!(has(&runtime, restored, SemanticActionKind::Activate));
        assert!(!runtime.dispatch_semantic_action(passive, SemanticAction::Activate));
        assert!(runtime.dispatch_semantic_action(restored, SemanticAction::Activate));
        assert_eq!(taps.get(), 2);

        // A parked ID lives with this mount, not with the descriptor.
        runtime
            .schedule_update(root, build(raw.clone().semantics_actions([])))
            .unwrap();
        frame(&mut runtime);
        runtime
            .schedule_update(
                root,
                Directionality::new(TextDirection::Ltr, Center::new(SizedBox::square(1.))).into(),
            )
            .unwrap();
        frame(&mut runtime);
        runtime.schedule_update(root, build(raw)).unwrap();
        frame(&mut runtime);
        let remounted = find_label(&runtime);
        assert_ne!(remounted, initial);
        assert!(!runtime.dispatch_semantic_action(initial, SemanticAction::Activate));
        assert!(runtime.dispatch_semantic_action(remounted, SemanticAction::Activate));
        assert_eq!(taps.get(), 3);
    }
}

#[test]
fn a_live_layout_builder_can_temporarily_replace_its_raw_detector_factories() {
    use incular_widgets::{
        ErasedGestureRecognizerFactory, LayoutBuilder, RawGestureLayoutError, TapGestureRecognizer,
    };

    fn tap(
        trace: Rc<RefCell<Vec<&'static str>>>,
        label: &'static str,
    ) -> ErasedGestureRecognizerFactory {
        GestureRecognizerFactoryWithHandlers::new(
            TapGestureRecognizer::default,
            move |recognizer| {
                let trace = trace.clone();
                recognizer.set_callbacks(GestureCallbacks {
                    on_tap: Some(Rc::new(move || trace.borrow_mut().push(label))),
                    ..Default::default()
                });
            },
        )
        .into()
    }

    let trace = Rc::new(RefCell::new(Vec::new()));
    let view = |replace| {
        let declared = tap(trace.clone(), "declared");
        let layout = tap(trace.clone(), "layout");
        Widget::from(
            RawGestureDetector::new(LayoutBuilder::new(move |context, constraints| {
                if replace {
                    let factories = (constraints.max_width() >= 100.).then(|| layout.clone());
                    context.replace_gesture_recognizers(factories).unwrap();
                }
                SizedBox::expand().into()
            }))
            .behavior(HitTestBehavior::Opaque)
            .gesture(declared),
        )
    };
    let mut runtime = Runtime::new(view(true)).unwrap();
    let root = runtime.tree().root().unwrap();
    let draw = |runtime: &mut Runtime, width| {
        runtime
            .run_frame(Constraints::tight(Size::new(width, 60.)))
            .unwrap();
    };
    draw(&mut runtime, 120.);
    let activate = action_id(&runtime, SemanticActionKind::Activate);
    touch_tap(&mut runtime, Offset::new(10., 10.));
    assert!(runtime.dispatch_semantic_action(activate, SemanticAction::Activate));
    assert_eq!(*trace.borrow(), ["layout", "layout"]);

    assert_eq!(
        runtime
            .tree()
            .with_element_context(root, |ctx| ctx.replace_gesture_recognizers([])),
        Some(Err(RawGestureLayoutError::OutsideLayout))
    );
    let now = Instant::now();
    let contact = |runtime: &mut Runtime, phase, id, millis| {
        let pressed = u32::from(phase == PointerPhase::Down);
        runtime.handle_raw_pointer_event(RawPointerEvent::new(
            id,
            0,
            PointerDeviceKind::Touch,
            pressed,
            Offset::new(10., 10.),
            phase,
            now + Duration::from_millis(millis),
        ));
    };
    contact(&mut runtime, PointerPhase::Down, 30, 0);
    draw(&mut runtime, 110.);
    contact(&mut runtime, PointerPhase::Up, 30, 25);
    assert_eq!(*trace.borrow(), ["layout", "layout", "layout"]);

    contact(&mut runtime, PointerPhase::Down, 31, 50);
    draw(&mut runtime, 80.);
    contact(&mut runtime, PointerPhase::Up, 31, 75);
    assert!(
        runtime
            .tree()
            .raw_gesture_detector_diagnostics(root)
            .unwrap()
            .recognizers
            .is_empty()
    );
    touch_tap(&mut runtime, Offset::new(10., 10.));
    assert!(!runtime.dispatch_semantic_action(activate, SemanticAction::Activate));
    assert_eq!(*trace.borrow(), ["layout", "layout", "layout"]);

    runtime.schedule_update(root, view(false)).unwrap();
    draw(&mut runtime, 80.);
    assert_eq!(runtime.tree().root(), Some(root));
    let activate = action_id(&runtime, SemanticActionKind::Activate);
    touch_tap(&mut runtime, Offset::new(10., 10.));
    assert!(runtime.dispatch_semantic_action(activate, SemanticAction::Activate));
    assert_eq!(
        *trace.borrow(),
        ["layout", "layout", "layout", "declared", "declared"]
    );
}

#[test]
fn layout_gesture_replacement_requires_an_enclosing_raw_detector() {
    use incular_widgets::{LayoutBuilder, RawGestureLayoutError};

    let seen = Rc::new(RefCell::new(None));
    let mut runtime = Runtime::new(
        LayoutBuilder::new({
            let seen = seen.clone();
            move |context, _| {
                seen.replace(Some(context.replace_gesture_recognizers([])));
                SizedBox::expand().into()
            }
        })
        .into(),
    )
    .unwrap();
    frame(&mut runtime);
    assert_eq!(*seen.borrow(), Some(Err(RawGestureLayoutError::NoDetector)));
}
