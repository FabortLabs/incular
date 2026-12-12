//! Exact 20×20 centered fixtures from Flutter widgets/gesture_detector_test.dart.

use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Offset, Size};
use incular_runtime::Runtime;
use incular_semantics::SemanticAction;
use incular_widgets::{
    ArenaGestureRecognizer, Center, GestureRecognizerFactoryWithHandlers,
    HorizontalDragGestureRecognizer, LongPressGestureRecognizer, PanGestureRecognizer,
    RawGestureDetector, SizedBox, TapGestureRecognizer, VerticalDragGestureRecognizer,
    internal::GestureCallbacks,
};

const LOCAL: Offset = Offset::new(10., 10.);
const GLOBAL: Offset = Offset::new(400., 300.);
fn bounds() -> Constraints {
    Constraints::tight(Size::new(800., 600.))
}

fn mount(raw: RawGestureDetector) -> Runtime {
    let mut runtime = Runtime::new(Center::new(raw).into()).unwrap();
    runtime.run_frame(bounds()).unwrap();
    runtime
}

fn perform(runtime: &mut Runtime, action: SemanticAction) {
    let id = runtime
        .tree()
        .semantics()
        .iter()
        .find_map(|(id, node)| node.actions.contains(&action.kind()).then_some(id))
        .expect("semantic action is published");
    assert!(runtime.dispatch_semantic_action(id, action));
    runtime.run_frame(bounds()).unwrap();
}

fn expect_origin(local: Offset, global: Offset) {
    assert_eq!((local, global), (LOCAL, GLOBAL));
}

#[test]
fn semantic_tap_runs_primary_down_up_and_tap_at_the_center() {
    let trace = Rc::new(RefCell::new(Vec::new()));
    let callbacks = GestureCallbacks {
        on_tap_down: Some(Rc::new({
            let trace = trace.clone();
            move |d| {
                expect_origin(d.local_position, d.global_position);
                trace.borrow_mut().push("down");
            }
        })),
        on_tap_up: Some(Rc::new({
            let trace = trace.clone();
            move |d| {
                expect_origin(d.local_position, d.global_position);
                trace.borrow_mut().push("up");
            }
        })),
        on_tap: Some(Rc::new({
            let trace = trace.clone();
            move || trace.borrow_mut().push("tap")
        })),
        ..Default::default()
    };
    let factory = GestureRecognizerFactoryWithHandlers::new(
        TapGestureRecognizer::default,
        move |recognizer| {
            recognizer.set_callbacks(callbacks.clone());
        },
    );
    let mut runtime = mount(RawGestureDetector::new(SizedBox::square(20.)).gesture(factory));
    perform(&mut runtime, SemanticAction::Activate);
    assert_eq!(trace.borrow().as_slice(), ["down", "up", "tap"]);
}

#[test]
fn semantic_long_press_runs_all_five_primary_phases_at_the_center() {
    let trace = Rc::new(RefCell::new(Vec::new()));
    let callbacks = GestureCallbacks {
        on_long_press_down: Some(Rc::new({
            let trace = trace.clone();
            move |d| {
                expect_origin(d.local_position, d.global_position);
                trace.borrow_mut().push("down");
            }
        })),
        on_long_press_start: Some(Rc::new({
            let trace = trace.clone();
            move |d| {
                expect_origin(d.local_position, d.global_position);
                trace.borrow_mut().push("start");
            }
        })),
        on_long_press: Some(Rc::new({
            let trace = trace.clone();
            move || trace.borrow_mut().push("long press")
        })),
        on_long_press_end: Some(Rc::new({
            let trace = trace.clone();
            move |d| {
                expect_origin(d.local_position, d.global_position);
                trace.borrow_mut().push("end");
            }
        })),
        on_long_press_up: Some(Rc::new({
            let trace = trace.clone();
            move || trace.borrow_mut().push("up")
        })),
        ..Default::default()
    };
    let factory = GestureRecognizerFactoryWithHandlers::new(
        move || ArenaGestureRecognizer::new(LongPressGestureRecognizer::new(callbacks.clone())),
        |_| {},
    );
    let mut runtime = mount(RawGestureDetector::new(SizedBox::square(20.)).gesture(factory));
    perform(&mut runtime, SemanticAction::LongPress);
    assert_eq!(
        trace.borrow().as_slice(),
        ["down", "start", "long press", "end", "up"]
    );
}

#[derive(Clone, Copy)]
enum Drag {
    Horizontal,
    Vertical,
    Pan,
}

fn assert_synthetic_drag(kind: Drag, actions: &[(SemanticAction, Offset)]) {
    let trace = Rc::new(RefCell::new(Vec::new()));
    let expected = Rc::new(std::cell::Cell::new(Offset::ZERO));
    macro_rules! callbacks {
        ($down:ident, $start:ident, $update:ident, $end:ident) => {
            GestureCallbacks {
                $down: Some(Rc::new({
                    let trace = trace.clone();
                    move |d| {
                        expect_origin(d.local_position, d.global_position);
                        trace.borrow_mut().push("down");
                    }
                })),
                $start: Some(Rc::new({
                    let trace = trace.clone();
                    move |d| {
                        expect_origin(d.local_position, d.global_position);
                        trace.borrow_mut().push("start");
                    }
                })),
                $update: Some(Rc::new({
                    let trace = trace.clone();
                    let expected = expected.clone();
                    move |d| {
                        assert_eq!(d.delta, expected.get());
                        assert_eq!(d.global_position, GLOBAL);
                        trace.borrow_mut().push("update");
                    }
                })),
                $end: Some(Rc::new({
                    let trace = trace.clone();
                    let expected = expected.clone();
                    move |d| {
                        assert_eq!(d.local_position, LOCAL + expected.get());
                        assert_eq!(d.global_position, GLOBAL + expected.get());
                        trace.borrow_mut().push("end");
                    }
                })),
                ..Default::default()
            }
        };
    }
    let raw = RawGestureDetector::new(SizedBox::square(20.));
    let raw = match kind {
        Drag::Horizontal => {
            let callbacks = callbacks!(
                on_horizontal_drag_down,
                on_horizontal_drag_start,
                on_horizontal_drag_update,
                on_horizontal_drag_end
            );
            raw.gesture(GestureRecognizerFactoryWithHandlers::new(
                move || HorizontalDragGestureRecognizer::new(callbacks.clone()),
                |_| {},
            ))
        }
        Drag::Vertical => {
            let callbacks = callbacks!(
                on_vertical_drag_down,
                on_vertical_drag_start,
                on_vertical_drag_update,
                on_vertical_drag_end
            );
            raw.gesture(GestureRecognizerFactoryWithHandlers::new(
                move || VerticalDragGestureRecognizer::new(callbacks.clone()),
                |_| {},
            ))
        }
        Drag::Pan => {
            let callbacks = callbacks!(on_pan_down, on_pan_start, on_pan_update, on_pan_end);
            raw.gesture(GestureRecognizerFactoryWithHandlers::new(
                move || PanGestureRecognizer::new(callbacks.clone()),
                |_| {},
            ))
        }
    };
    let mut runtime = mount(raw);
    for (action, delta) in actions {
        expected.set(*delta);
        perform(&mut runtime, action.clone());
        assert_eq!(trace.take(), ["down", "start", "update", "end"]);
    }
}

#[test]
fn semantic_horizontal_drag_reports_the_transformed_end() {
    assert_synthetic_drag(
        Drag::Horizontal,
        &[(SemanticAction::ScrollRight, Offset::new(16., 0.))],
    );
}

#[test]
fn semantic_vertical_drag_reports_the_transformed_end() {
    assert_synthetic_drag(
        Drag::Vertical,
        &[(SemanticAction::ScrollUp, Offset::new(0., -16.))],
    );
}

#[test]
fn semantic_pan_runs_independently_in_both_axes() {
    assert_synthetic_drag(
        Drag::Pan,
        &[
            (SemanticAction::ScrollRight, Offset::new(16., 0.)),
            (SemanticAction::ScrollUp, Offset::new(0., -16.)),
        ],
    );
}
