use incular_config::Constraints;
use incular_core::{
    InputEvent, Offset, PointerDeviceKind, PointerPhase, PointerSampleMetadata, Size,
    TrackpadGesture, TrackpadGesturePhase,
};
use incular_platform::{PlatformEvent, WindowEvent, WindowOptions};
use incular_runtime::Application;
use incular_widgets::{Color, GestureDetector, Widget};
use std::{cell::RefCell, rc::Rc, time::Instant};

fn application(events: Rc<RefCell<Vec<TrackpadGesturePhase>>>) -> Application {
    let root = GestureDetector::new(Widget::box_(Size::new(100., 100.), Color::WHITE))
        .on_trackpad_gesture(move |event| {
            if let Some(phase) = event.phase() {
                events.borrow_mut().push(phase);
            }
        });
    let retained = Widget::from(root);
    let mut application = Application::new_with_options(
        WindowOptions {
            initial_logical_size: Size::new(100., 100.),
            ..WindowOptions::new("advanced input test")
        },
        move |_| retained.clone(),
    )
    .expect("application");
    let id = application.primary_window();
    let _ = application.take_native_window_commands();
    application
        .run_window_frame_at(
            id,
            Constraints::tight(Size::new(100., 100.)),
            Instant::now(),
        )
        .expect("initial frame");
    application
}

fn send_trackpad(application: &mut Application, phase: TrackpadGesturePhase) {
    let id = application.primary_window();
    application.handle_window_event(WindowEvent::platform(
        id,
        PlatformEvent::Input(InputEvent::TrackpadGesture(TrackpadGesture::Pinch {
            device: 88,
            phase,
            magnification_delta: 0.2,
        })),
    ));
}

#[test]
fn aggregate_trackpad_gesture_requires_real_pointer_location_then_routes_normally() {
    let events = Rc::new(RefCell::new(Vec::new()));
    let mut application = application(events.clone());

    send_trackpad(&mut application, TrackpadGesturePhase::Started);
    assert!(
        events.borrow().is_empty(),
        "runtime must not manufacture a focal contact for an aggregate gesture"
    );

    let id = application.primary_window();
    application.handle_window_event(WindowEvent::platform(
        id,
        PlatformEvent::Input(InputEvent::PointerWithMetadata {
            pointer: 0,
            device: 3,
            kind: PointerDeviceKind::Mouse,
            buttons: 0,
            button: None,
            sample: PointerSampleMetadata::EMPTY,
            phase: PointerPhase::Move,
            position: Offset::new(20., 20.),
        }),
    ));

    for phase in [
        TrackpadGesturePhase::Started,
        TrackpadGesturePhase::Updated,
        TrackpadGesturePhase::Ended,
    ] {
        send_trackpad(&mut application, phase);
    }
    assert_eq!(
        &*events.borrow(),
        &[
            TrackpadGesturePhase::Started,
            TrackpadGesturePhase::Updated,
            TrackpadGesturePhase::Ended,
        ]
    );
}

#[test]
fn absolute_trackpad_input_respects_its_own_position_without_a_cursor() {
    use incular_core::{PointerPanZoomEvent, PointerPanZoomPhase};

    let calls = Rc::new(RefCell::new(Vec::new()));
    let scale_root = GestureDetector::new(Widget::box_(Size::new(100., 100.), Color::WHITE))
        .drag_start_behavior(incular_core::DragStartBehavior::Down)
        .on_scale_start({
            let calls = calls.clone();
            move |d| {
                calls
                    .borrow_mut()
                    .push((d.focal_point, 0., d.pointer_count))
            }
        })
        .on_scale_update({
            let calls = calls.clone();
            move |d| {
                calls
                    .borrow_mut()
                    .push((d.focal_point, d.scale, d.pointer_count))
            }
        })
        .on_scale_end({
            let calls = calls.clone();
            move |d| calls.borrow_mut().push((Offset::ZERO, 0., d.pointer_count))
        })
        .on_trackpad_gesture(|_| {
            panic!("correlated input must not trigger the OS aggregate callback")
        })
        .into();
    let mut application = Application::new_with_options(
        WindowOptions {
            initial_logical_size: Size::new(100., 100.),
            ..WindowOptions::new("absolute trackpad input")
        },
        move |_| Widget::clone(&scale_root),
    )
    .unwrap();
    let id = application.primary_window();
    let _ = application.take_native_window_commands();
    let now = Instant::now();
    application
        .run_window_frame_at(id, Constraints::tight(Size::new(100., 100.)), now)
        .unwrap();

    let position = Offset::new(32., 43.);
    let pan = Offset::new(7., 8.);
    let mut send = |phase| {
        application.handle_window_event(WindowEvent::platform(
            id,
            PlatformEvent::Input(InputEvent::PointerPanZoom(PointerPanZoomEvent {
                pointer: 51,
                device: 88,
                position,
                phase,
                time: now,
                synthesized: false,
            })),
        ));
    };
    send(PointerPanZoomPhase::Update {
        pan,
        scale: 1.5,
        rotation: 0.,
    });
    assert!(calls.borrow().is_empty());
    send(PointerPanZoomPhase::Start);
    assert_eq!(*calls.borrow(), [(position, 0., 2)]);
    send(PointerPanZoomPhase::Update {
        pan,
        scale: 1.5,
        rotation: 0.,
    });
    send(PointerPanZoomPhase::End);
    send(PointerPanZoomPhase::Update {
        pan,
        scale: 2.,
        rotation: 0.,
    });
    assert_eq!(
        *calls.borrow(),
        [
            (position, 0., 2),
            (position + pan, 1.5, 2),
            (Offset::ZERO, 0., 0)
        ]
    );
}

#[test]
fn interrupted_native_trackpad_stream_releases_only_its_own_drag_without_fling() {
    use incular_core::{PointerPanZoomEvent, PointerPanZoomPhase};
    use incular_scroll::ScrollController;
    use incular_widgets::{ScrollBehavior, ScrollConfiguration, SingleChildScrollView};
    use std::time::Duration;

    let controller = ScrollController::new();
    let view: Widget = ScrollConfiguration::new(
        SingleChildScrollView::new(Widget::box_(Size::new(100., 2000.), Color::WHITE))
            .controller(controller.clone()),
    )
    .behavior(ScrollBehavior::new().platform(incular_config::TargetPlatform::Windows))
    .into();
    let mut app = Application::new_with_options(
        WindowOptions {
            initial_logical_size: Size::new(100., 100.),
            ..WindowOptions::new("native trackpad cancellation")
        },
        move |_| view.clone(),
    )
    .unwrap();
    let id = app.primary_window();
    let _ = app.take_native_window_commands();
    let now = Instant::now();
    let constraints = Constraints::tight(Size::new(100., 100.));
    app.run_window_frame_at(id, constraints, now).unwrap();
    let send = |app: &mut Application, phase, ms| {
        app.handle_window_event(WindowEvent::platform(
            id,
            PlatformEvent::Input(InputEvent::PointerPanZoom(PointerPanZoomEvent {
                device: 0,
                pointer: 91,
                position: Offset::new(50., 50.),
                phase,
                time: now + Duration::from_millis(ms),
                synthesized: false,
            })),
        ));
    };
    let pan = |y| PointerPanZoomPhase::Update {
        pan: Offset::new(0., y),
        scale: 1.,
        rotation: 0.,
    };
    send(&mut app, PointerPanZoomPhase::Start, 1);
    send(&mut app, pan(-40.), 10);
    let first = controller.offset();
    assert!(first > 0.);
    // Native state identifies a logical stream, never all pointer/gesture
    // input in the window. An unrelated cancellation must not retire it.
    app.cancel_window_pointer_pan_zoom(id, 0, 92);
    send(&mut app, pan(-80.), 20);
    let dragged = controller.offset();
    assert!(dragged > first);
    app.cancel_window_pointer_pan_zoom(id, 0, 91);
    send(&mut app, pan(-200.), 25);
    send(&mut app, PointerPanZoomPhase::End, 26);
    for tick in 2..=120 {
        app.run_window_frame_at(id, constraints, now + Duration::from_millis(tick * 16))
            .unwrap();
    }
    assert_eq!(
        controller.offset(),
        dragged,
        "cancel must not fling or accept stale motion"
    );
    assert!(controller.current_activity_id().is_none());
    send(&mut app, PointerPanZoomPhase::Start, 2000);
    send(&mut app, pan(-30.), 2010);
    assert!(
        controller.offset() > dragged,
        "same logical stream can be reacquired"
    );
    app.cancel_window_pointer_pan_zoom(id, 0, 91);
}

#[test]
fn native_absolute_trackpad_pans_then_pinches_interactive_viewer() {
    use incular_config::EdgeInsets;
    use incular_core::{PointerPanZoomEvent, PointerPanZoomPhase};
    use incular_widgets::{InteractiveViewer, SizedBox, TransformationController};

    let controller = TransformationController::new();
    let viewer: Widget = InteractiveViewer::new(SizedBox::square(100.))
        .boundary_margin(EdgeInsets::all(f32::INFINITY))
        .transformation_controller(controller.clone())
        .into();
    let mut app = Application::new_with_options(
        WindowOptions {
            initial_logical_size: Size::new(100., 100.),
            ..WindowOptions::new("native pan/zoom")
        },
        move |_| viewer.clone(),
    )
    .unwrap();
    let id = app.primary_window();
    let _ = app.take_native_window_commands();
    let now = Instant::now();
    app.run_window_frame_at(id, Constraints::tight(Size::new(100., 100.)), now)
        .unwrap();
    let send = |app: &mut Application, phase| {
        app.handle_window_event(WindowEvent::platform(
            id,
            PlatformEvent::Input(InputEvent::PointerPanZoom(PointerPanZoomEvent {
                device: 0,
                pointer: 4,
                position: Offset::new(50., 50.),
                phase,
                time: now,
                synthesized: false,
            })),
        ));
    };
    send(&mut app, PointerPanZoomPhase::Start);
    send(
        &mut app,
        PointerPanZoomPhase::Update {
            pan: Offset::new(14., -18.),
            scale: 1.,
            rotation: 0.,
        },
    );
    assert_eq!(controller.value().to_kurbo().as_coeffs()[0], 1.);
    assert_eq!(
        controller.value().translation_offset(),
        Offset::new(14., -18.)
    );
    send(&mut app, PointerPanZoomPhase::End);
    send(&mut app, PointerPanZoomPhase::Start);
    send(
        &mut app,
        PointerPanZoomPhase::Update {
            pan: Offset::ZERO,
            scale: 1.5,
            rotation: 0.,
        },
    );
    assert_eq!(controller.value().to_kurbo().as_coeffs()[0], 1.5);
    send(&mut app, PointerPanZoomPhase::End);
}
