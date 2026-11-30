use std::{cell::RefCell, f32::consts, rc::Rc, time::Instant};

use incular_config::Constraints;
use incular_core::{Color, DragStartBehavior, Offset, PointerPhase, Size};
use incular_gestures::{
    PointerDeviceKind, PointerEvent, PointerPanZoomEvent, PointerPanZoomPhase, ScaleEndDetails,
    ScaleStartDetails, ScaleUpdateDetails,
};
use incular_widgets::{GestureDetector, Widget, internal::WidgetTree};

#[derive(Default)]
struct Trace {
    starts: Vec<ScaleStartDetails>,
    updates: Vec<ScaleUpdateDetails>,
    ends: Vec<ScaleEndDetails>,
    drags: usize,
}

fn mount(tree: &mut WidgetTree, trace: &Rc<RefCell<Trace>>) {
    macro_rules! record {
        ($field:ident) => {{
            let trace = trace.clone();
            move |details| trace.borrow_mut().$field.push(details)
        }};
    }
    let scale = GestureDetector::new(Widget::box_(Size::new(120., 120.), Color::BLACK))
        .drag_start_behavior(DragStartBehavior::Down)
        .on_scale_start(record!(starts))
        .on_scale_update(record!(updates))
        .on_scale_end(record!(ends));
    let drag = GestureDetector::new(scale).on_horizontal_drag_start({
        let trace = trace.clone();
        move |_| trace.borrow_mut().drags += 1
    });
    tree.mount(drag.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(120., 120.)))
        .unwrap();
}

#[test]
fn mounted_touch_and_trackpad_share_scale_and_contend_with_drag() {
    let trace = Rc::new(RefCell::new(Trace::default()));
    let mut tree = WidgetTree::new();
    mount(&mut tree, &trace);
    let now = Instant::now();
    let pan_zoom = |tree: &mut WidgetTree, position, phase| {
        tree.dispatch_pointer_pan_zoom_in_window(
            0,
            PointerPanZoomEvent {
                device: 1,
                pointer: 2,
                position,
                phase,
                time: now,
                synthesized: false,
            },
        )
    };
    let touch = |tree: &mut WidgetTree, pointer, position, phase| {
        tree.dispatch_pointer_gesture_in_window(
            0,
            1,
            PointerDeviceKind::Touch,
            PointerEvent {
                pointer,
                position,
                phase,
                time: now,
            },
        )
    };
    let update = |pan, scale, rotation| PointerPanZoomPhase::Update {
        pan,
        scale,
        rotation,
    };
    let forty = Offset::new(40., 40.);
    assert!(pan_zoom(&mut tree, Offset::ZERO, PointerPanZoomPhase::Start).is_some());
    assert!(trace.borrow().starts.is_empty());
    pan_zoom(&mut tree, Offset::ZERO, update(forty, 1., 0.));
    {
        let t = trace.borrow();
        assert_eq!(t.starts.len(), 1);
        assert_eq!(
            (t.updates[0].focal_point, t.updates[0].pointer_count),
            (forty, 2)
        );
        assert_eq!(t.updates[0].focal_point_delta, forty);
    }

    // Intentionally reuse the same numeric IDs across the protocols.
    touch(&mut tree, 2, forty, PointerPhase::Down);
    assert_eq!(trace.borrow().ends.len(), 1);
    touch(&mut tree, 2, Offset::new(10., 10.), PointerPhase::Move);
    {
        let t = trace.borrow();
        assert_eq!(t.starts.len(), 2);
        let d = t.updates[1];
        assert_eq!((d.scale, d.pointer_count), (1., 3));
        assert_eq!(d.focal_point, Offset::new(25., 25.));
        assert_eq!(d.focal_point_delta, Offset::new(-15., -15.));
    }
    touch(&mut tree, 3, Offset::new(10., 40.), PointerPhase::Down);
    assert_eq!(trace.borrow().ends.len(), 2);
    touch(&mut tree, 3, forty, PointerPhase::Move);
    {
        let t = trace.borrow();
        assert_eq!(t.starts.len(), 3);
        let d = t.updates[2];
        assert_eq!(d.focal_point, Offset::new(30., 30.));
        assert_eq!(d.focal_point_delta, Offset::new(10., 0.));
        assert!((d.scale - consts::SQRT_2).abs() < 0.0001);
        assert_eq!((d.horizontal_scale, d.vertical_scale), (1., 1.));
        assert!((d.rotation + consts::FRAC_PI_4).abs() < 0.0001);
        assert_eq!(d.pointer_count, 4);
    }
    for (position, pan, focal, delta) in [
        (Offset::ZERO, forty, Offset::new(30., 30.), Offset::ZERO),
        (
            Offset::new(15., 15.),
            Offset::new(55., 55.),
            forty,
            Offset::new(10., 10.),
        ),
    ] {
        pan_zoom(
            &mut tree,
            position,
            update(pan, consts::SQRT_2, consts::FRAC_PI_3),
        );
        let t = trace.borrow();
        let d = *t.updates.last().unwrap();
        assert_eq!((d.focal_point, d.focal_point_delta), (focal, delta));
        assert!((d.scale - 2.).abs() < 0.0001);
        assert!((d.horizontal_scale - consts::SQRT_2).abs() < 0.0001);
        assert!((d.vertical_scale - consts::SQRT_2).abs() < 0.0001);
        assert!((d.rotation - consts::PI / 12.).abs() < 0.0001);
        assert_eq!(d.pointer_count, 4);
    }
    pan_zoom(&mut tree, Offset::ZERO, PointerPanZoomPhase::End);
    assert_eq!(trace.borrow().ends.len(), 3);
    touch(&mut tree, 2, Offset::new(10., 10.), PointerPhase::Up);
    touch(&mut tree, 3, forty, PointerPhase::Up);
    let t = trace.borrow();
    assert_eq!(
        (t.starts.len(), t.updates.len(), t.ends.len(), t.drags),
        (3, 5, 3, 0)
    );
}

#[test]
fn teardown_clears_absolute_streams_and_does_not_capture_other_windows() {
    let trace = Rc::new(RefCell::new(Trace::default()));
    let mut tree = WidgetTree::new();
    mount(&mut tree, &trace);
    let mut event = PointerPanZoomEvent {
        device: 1,
        pointer: 2,
        position: Offset::new(10., 10.),
        phase: PointerPanZoomPhase::Start,
        time: Instant::now(),
        synthesized: false,
    };
    assert!(tree.dispatch_pointer_pan_zoom_in_window(2, event).is_some());
    event.phase = PointerPanZoomPhase::Update {
        pan: Offset::ZERO,
        scale: 2.,
        rotation: 0.,
    };
    assert!(tree.dispatch_pointer_pan_zoom_in_window(3, event).is_none());
    assert!(trace.borrow().starts.is_empty());
    tree.cancel_all_gesture_streams();
    assert!(tree.dispatch_pointer_pan_zoom_in_window(2, event).is_none());
    assert!(trace.borrow().starts.is_empty());
    event.phase = PointerPanZoomPhase::Start;
    assert!(tree.dispatch_pointer_pan_zoom_in_window(2, event).is_some());
    event.phase = PointerPanZoomPhase::Update {
        pan: Offset::ZERO,
        scale: 2.,
        rotation: 0.,
    };
    assert!(tree.dispatch_pointer_pan_zoom_in_window(2, event).is_some());
    assert_eq!(trace.borrow().starts.len(), 1);
}

fn mounted_detector(detector: GestureDetector) -> WidgetTree {
    let mut tree = WidgetTree::new();
    tree.mount(detector.into()).unwrap();
    tree.layout(Constraints::tight(Size::new(120., 120.)))
        .unwrap();
    tree
}

fn absolute(tree: &mut WidgetTree, phase: PointerPanZoomPhase) {
    tree.dispatch_pointer_pan_zoom_in_window(
        0,
        PointerPanZoomEvent {
            device: 7,
            pointer: 4,
            position: Offset::new(30., 30.),
            phase,
            time: Instant::now(),
            synthesized: false,
        },
    );
}

#[test]
fn mounted_trackpad_scroll_uses_explicit_gain_and_locks_focal_point() {
    let updates = Rc::new(RefCell::new(Vec::new()));
    let mut tree = mounted_detector(
        GestureDetector::new(Widget::box_(Size::new(120., 120.), Color::BLACK))
            .trackpad_scroll_causes_scale(true)
            .trackpad_scroll_to_scale_factor(Offset::new(1. / 125., 0.))
            .on_scale_update({
                let updates = updates.clone();
                move |d| updates.borrow_mut().push(d)
            }),
    );
    absolute(&mut tree, PointerPanZoomPhase::Start);
    assert!(updates.borrow().is_empty());
    absolute(
        &mut tree,
        PointerPanZoomPhase::Update {
            pan: Offset::new(125., 200.),
            scale: 1.,
            rotation: 0.,
        },
    );
    absolute(&mut tree, PointerPanZoomPhase::End);
    let updates = updates.borrow();
    assert_eq!(updates.len(), 1);
    let d = updates[0];
    assert!((d.scale - consts::E).abs() < 0.0001);
    assert_eq!(d.focal_point, Offset::new(30., 30.));
    assert_eq!(d.focal_point_delta, Offset::ZERO);
}

#[test]
fn trackpad_scale_admission_and_pending_drag_lifecycle_match_flutter() {
    for touch_only in [false, true] {
        let log = Rc::new(RefCell::new(Vec::new()));
        let detector = GestureDetector::new(Widget::box_(Size::new(120., 120.), Color::BLACK))
            .on_horizontal_drag_down({
                let log = log.clone();
                move |details| {
                    assert_eq!(details.global_position, Offset::new(30., 30.));
                    log.borrow_mut().push("drag-down");
                }
            })
            .on_horizontal_drag_start(|_| panic!("drag should not start"))
            .on_horizontal_drag_cancel({
                let log = log.clone();
                move || log.borrow_mut().push("drag-cancel")
            })
            .on_scale_start({
                let log = log.clone();
                move |_| log.borrow_mut().push("scale-start")
            })
            .on_scale_update({
                let log = log.clone();
                move |_| log.borrow_mut().push("scale-update")
            })
            .on_scale_end({
                let log = log.clone();
                move |_| log.borrow_mut().push("scale-end")
            });
        let mut tree = if touch_only {
            mounted_detector(detector.supported_devices([PointerDeviceKind::Touch]))
        } else {
            mounted_detector(detector)
        };

        absolute(&mut tree, PointerPanZoomPhase::Start);
        let first = if touch_only {
            "scale-start"
        } else {
            "drag-down"
        };
        assert_eq!(*log.borrow(), [first]);
        absolute(
            &mut tree,
            PointerPanZoomPhase::Update {
                pan: Offset::ZERO,
                scale: 2.,
                rotation: 0.,
            },
        );
        absolute(&mut tree, PointerPanZoomPhase::End);
        let want: &[&str] = if touch_only {
            &["scale-start", "scale-update", "scale-end"]
        } else {
            &[
                "drag-down",
                "drag-cancel",
                "scale-start",
                "scale-update",
                "scale-end",
            ]
        };
        assert_eq!(&*log.borrow(), want);
    }
}

#[test]
fn mounted_trackpad_pan_crosses_slop_before_emitting_updates() {
    #[derive(Debug, PartialEq)]
    enum Pan {
        Start(Offset, PointerDeviceKind),
        Update(Offset),
        End,
    }
    let trace = Rc::new(RefCell::new(Vec::new()));
    let child = GestureDetector::new(Widget::box_(Size::new(120., 120.), Color::BLACK))
        .on_pan_start({
            let trace = trace.clone();
            move |d| {
                trace
                    .borrow_mut()
                    .push(Pan::Start(
                        d.global_position,
                        d.kind.expect("real trackpad contact supplies a kind"),
                    ))
            }
        })
        .on_pan_update({
            let trace = trace.clone();
            move |d| {
                assert_eq!(d.primary_delta, None);
                trace.borrow_mut().push(Pan::Update(d.delta));
            }
        })
        .on_pan_end({
            let trace = trace.clone();
            move |_| trace.borrow_mut().push(Pan::End)
        });
    let mut tree = mounted_detector(
        GestureDetector::new(child).on_pan_start(|_| panic!("the outer pan must lose")),
    );
    let pan = |x, y| PointerPanZoomPhase::Update {
        pan: Offset::new(x, y),
        scale: 1.,
        rotation: 0.,
    };
    absolute(&mut tree, PointerPanZoomPhase::Start);
    assert!(trace.borrow().is_empty());
    absolute(&mut tree, pan(20., 20.));
    assert!(trace.borrow().is_empty());
    absolute(&mut tree, pan(30., 30.));
    assert_eq!(
        &*trace.borrow(),
        &[Pan::Start(
            Offset::new(60., 60.),
            PointerDeviceKind::Trackpad
        )]
    );
    absolute(&mut tree, pan(30., 25.));
    absolute(&mut tree, PointerPanZoomPhase::End);
    assert_eq!(
        &*trace.borrow(),
        &[
            Pan::Start(Offset::new(60., 60.), PointerDeviceKind::Trackpad),
            Pan::Update(Offset::new(0., -5.)),
            Pan::End,
        ]
    );
}

#[test]
fn seated_pan_keeps_its_tenure_when_the_other_pointer_protocol_joins() {
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Pan {
        Start,
        Move(Offset, PointerDeviceKind),
        End,
    }
    for trackpad_first in [true, false] {
        let calls = Rc::new(RefCell::new(Vec::new()));
        let child = GestureDetector::new(Widget::box_(Size::new(120., 120.), Color::BLACK))
            .on_pan_start({
                let calls = calls.clone();
                move |_| calls.borrow_mut().push(Pan::Start)
            })
            .on_pan_update({
                let calls = calls.clone();
                move |d| calls.borrow_mut().push(Pan::Move(d.delta, d.kind))
            })
            .on_pan_end({
                let calls = calls.clone();
                move |_| calls.borrow_mut().push(Pan::End)
            });
        let mut tree = mounted_detector(
            GestureDetector::new(child)
                .on_pan_start(|_| panic!("outer pan must lose both streams")),
        );
        let now = Instant::now();
        let touch = |tree: &mut WidgetTree, x, y, phase| {
            tree.dispatch_pointer_gesture_in_window(
                0,
                7,
                PointerDeviceKind::Touch,
                PointerEvent {
                    pointer: 4,
                    position: Offset::new(x, y),
                    phase,
                    time: now,
                },
            );
        };
        let pan = |tree: &mut WidgetTree, x, y| {
            absolute(
                tree,
                PointerPanZoomPhase::Update {
                    pan: Offset::new(x, y),
                    scale: 1.,
                    rotation: 0.,
                },
            )
        };
        let check = |expected: &[Pan]| {
            assert_eq!(&*calls.borrow(), expected);
            calls.borrow_mut().clear();
        };
        if trackpad_first {
            absolute(&mut tree, PointerPanZoomPhase::Start);
            pan(&mut tree, 20., 20.);
            check(&[]);
            pan(&mut tree, 30., 30.);
            check(&[Pan::Start]);
            pan(&mut tree, 30., 25.);
            check(&[Pan::Move(Offset::new(0., -5.), PointerDeviceKind::Trackpad)]);
            touch(&mut tree, 20., 20., PointerPhase::Down);
            touch(&mut tree, 25., 25., PointerPhase::Move);
            check(&[Pan::Move(Offset::new(5., 5.), PointerDeviceKind::Touch)]);
            touch(&mut tree, 25., 25., PointerPhase::Up);
            check(&[]);
            absolute(&mut tree, PointerPanZoomPhase::End);
        } else {
            touch(&mut tree, 20., 20., PointerPhase::Down);
            touch(&mut tree, 60., 60., PointerPhase::Move);
            check(&[Pan::Start]);
            touch(&mut tree, 70., 70., PointerPhase::Move);
            check(&[Pan::Move(Offset::new(10., 10.), PointerDeviceKind::Touch)]);
            absolute(&mut tree, PointerPanZoomPhase::Start);
            pan(&mut tree, 20., 20.);
            pan(&mut tree, 30., 30.);
            check(&[
                Pan::Move(Offset::new(20., 20.), PointerDeviceKind::Trackpad),
                Pan::Move(Offset::new(10., 10.), PointerDeviceKind::Trackpad),
            ]);
            absolute(&mut tree, PointerPanZoomPhase::End);
            check(&[]);
            touch(&mut tree, 70., 70., PointerPhase::Up);
        }
        check(&[Pan::End]);
    }
}
