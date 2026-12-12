//! ScrollPosition's immediate and driven animateTo paths.
use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Constraints, RuntimeEnvironment};
use incular_core::{
    DragStartBehavior, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size,
    time::Instant,
};
use incular_runtime::Runtime;
use incular_scroll::{ScrollNotificationType, ScrollPhysics};
use incular_widgets::{
    Curve, Directionality, ListView, NotificationListener, RawPointerEvent, ScrollController, Text,
    TextDirection, Widget,
};

fn list(controller: &ScrollController) -> ListView {
    ListView::new((0..80).map(|i| Text::new(i.to_string()).text_direction(TextDirection::Ltr)))
        .controller(controller.clone())
}

fn frame(runtime: &mut Runtime, now: Instant) {
    runtime
        .run_frame_at(Constraints::tight(Size::new(800., 600.)), now)
        .unwrap();
}

fn mount(widget: impl Into<Widget>, now: Instant, dpr: f64) -> Runtime {
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, widget).into()).unwrap();
    runtime.set_environment(RuntimeEnvironment {
        viewport: Size::new(800., 600.),
        scale_factor: dpr,
        ..RuntimeEnvironment::default()
    });
    frame(&mut runtime, now);
    assert!(!runtime.tree().has_pending_scroll_animations());
    runtime
}

fn animate(controller: &ScrollController, target: f32) {
    assert!(controller.animate_to(target, Duration::from_secs(10), Curve::Linear));
}

#[test]
fn animating_to_the_same_offset_does_not_queue_a_ticker() {
    let controller = ScrollController::new();
    let now = Instant::now();
    let runtime = mount(list(&controller), now, 3.);
    let current = controller.offset();
    animate(&controller, current);
    assert_eq!(controller.offset(), current);
    assert!(!controller.is_scrolling());
    assert!(!runtime.tree().has_pending_scroll_animations());
}

#[test]
fn a_target_within_physical_tolerance_jumps_immediately() {
    let controller = ScrollController::new();
    let now = Instant::now();
    let runtime = mount(list(&controller), now, 3.);
    assert_eq!(controller.metrics().device_pixel_ratio, 3.);
    let tolerance = ScrollPhysics::CLAMPING
        .with_device_pixel_ratio(3.)
        .tolerance()
        .distance;
    let target = controller.offset() + tolerance / 2.;
    assert!(target > 0.);
    animate(&controller, target);
    assert_eq!(controller.offset(), target);
    assert!(!controller.is_scrolling());
    assert!(!runtime.tree().has_pending_scroll_animations());
}

#[test]
fn a_target_outside_physical_tolerance_starts_a_real_driven_scroll() {
    let controller = ScrollController::new();
    let now = Instant::now();
    let mut runtime = mount(list(&controller), now, 3.);
    assert_eq!(controller.metrics().device_pixel_ratio, 3.);
    let tolerance = ScrollPhysics::CLAMPING
        .with_device_pixel_ratio(3.)
        .tolerance()
        .distance;
    let target = controller.offset() + tolerance * 2.;
    animate(&controller, target);
    assert_eq!(controller.offset(), 0.);
    assert!(runtime.tree().has_pending_scroll_animations());
    frame(&mut runtime, now + Duration::from_millis(16));
    assert!(controller.is_scrolling());
    frame(&mut runtime, now + Duration::from_millis(5016));
    assert!((controller.offset() - target / 2.).abs() < 0.0001);
}

fn contact(runtime: &mut Runtime, id: u64, phase: PointerPhase, y: f32, time: Instant) {
    let _ = runtime.handle_raw_pointer_event(RawPointerEvent::new(
        id,
        0,
        PointerDeviceKind::Touch,
        if phase == PointerPhase::Up {
            0
        } else {
            PRIMARY_POINTER_BUTTON
        },
        Offset::new(400., y),
        phase,
        time,
    ));
}

type ScrollTrace = Rc<RefCell<Vec<(ScrollNotificationType, f32)>>>;

fn reentrant_scroller() -> (Runtime, ScrollController, ScrollTrace, Instant) {
    let controller = ScrollController::new();
    let events = Rc::new(RefCell::new(Vec::new()));
    let scene =
        NotificationListener::new(list(&controller).drag_start_behavior(DragStartBehavior::Down))
            .on_notification({
                let controller = controller.clone();
                let events = events.clone();
                move |event| {
                    if event.kind != ScrollNotificationType::Metrics {
                        events.borrow_mut().push((event.kind, event.metrics.pixels));
                        controller.animate_to(100., Duration::from_secs(1), Curve::Linear);
                    }
                    true
                }
            });
    let now = Instant::now();
    let runtime = mount(scene, now, 3.);
    (runtime, controller, events, now)
}

#[test]
fn a_touch_hold_interrupts_an_animation_restarted_by_scroll_notifications() {
    let (mut runtime, controller, events, now) = reentrant_scroller();
    let at = |ms| now + Duration::from_millis(ms);
    contact(&mut runtime, 1, PointerPhase::Down, 300., now);
    contact(&mut runtime, 1, PointerPhase::Move, 301., now);
    contact(&mut runtime, 1, PointerPhase::Up, 301., now);
    frame(&mut runtime, now);
    frame(&mut runtime, at(500));
    assert_eq!(
        controller.offset(),
        50.,
        "notifications: {:?}",
        events.borrow()
    );

    contact(&mut runtime, 2, PointerPhase::Down, 300., at(500));
    contact(&mut runtime, 2, PointerPhase::Move, 330., at(500));
    contact(&mut runtime, 2, PointerPhase::Up, 330., at(500));
    frame(&mut runtime, at(1000));
    assert_eq!(
        controller.offset(),
        20.,
        "notifications: {:?}",
        events.borrow()
    );
}

#[test]
fn a_live_pixel_ratio_change_updates_the_strict_tolerance_without_moving_the_position() {
    let controller = ScrollController::new();
    let now = Instant::now();
    let mut runtime = mount(list(&controller), now, 2.);
    let initial = controller.metrics();
    assert_eq!(initial.device_pixel_ratio, 2.);

    let mut sharper = runtime.environment();
    sharper.scale_factor = 4.;
    assert!(runtime.set_environment(sharper));
    let current = controller.metrics();
    assert_eq!(current.device_pixel_ratio, 4.);
    assert_eq!(current.pixels, initial.pixels);
    assert_eq!(current.max_scroll_extent, initial.max_scroll_extent);

    animate(&controller, 0.25);
    assert!(
        controller.has_pending_animation(),
        "exact tolerance is not near"
    );
    animate(&controller, 0.125);
    assert_eq!(controller.offset(), 0.125);
    assert!(
        !controller.has_pending_animation(),
        "the tiny jump replaces the waiting drive"
    );
}

#[test]
fn animating_to_current_pixels_stops_an_existing_drive() {
    let controller = ScrollController::new();
    let now = Instant::now();
    let mut runtime = mount(list(&controller), now, 3.);
    animate(&controller, 500.);
    frame(&mut runtime, now + Duration::from_millis(16));
    frame(&mut runtime, now + Duration::from_millis(3016));
    let current = controller.offset();
    assert_eq!(current, 150.);
    assert!(controller.is_scrolling());
    animate(&controller, current);
    assert!(!controller.is_scrolling());
    frame(&mut runtime, now + Duration::from_millis(6016));
    assert_eq!(controller.offset(), current);
}

#[test]
fn replacing_a_running_drive_does_not_end_and_restart_its_scroll_bracket() {
    let controller = ScrollController::new();
    let now = Instant::now();
    let events = Rc::new(RefCell::new(Vec::new()));
    let mut runtime = mount(list(&controller), now, 3.);
    let _listener = controller.add_listener({
        let events = events.clone();
        let controller = controller.clone();
        move |event| {
            if event.kind != ScrollNotificationType::Metrics {
                events.borrow_mut().push(event.kind);
            }
            if event.kind == ScrollNotificationType::Start {
                controller.animate_to(200., Duration::from_secs(1), Curve::Linear);
            }
            false
        }
    });
    controller.animate_to(100., Duration::from_secs(1), Curve::Linear);
    frame(&mut runtime, now + Duration::from_millis(16));
    frame(&mut runtime, now + Duration::from_millis(516));
    assert_eq!(controller.offset(), 100.);
    assert_eq!(
        *events.borrow(),
        [
            ScrollNotificationType::Start,
            ScrollNotificationType::Update
        ]
    );

    controller.animate_to(300., Duration::from_secs(1), Curve::Linear);
    frame(&mut runtime, now + Duration::from_millis(532));
    frame(&mut runtime, now + Duration::from_millis(1032));
    assert_eq!(controller.offset(), 200.);
    assert_eq!(
        *events.borrow(),
        [
            ScrollNotificationType::Start,
            ScrollNotificationType::Update,
            ScrollNotificationType::Update
        ]
    );
    frame(&mut runtime, now + Duration::from_millis(1532));
    assert_eq!(controller.offset(), 300.);
    assert_eq!(events.borrow().last(), Some(&ScrollNotificationType::End));
}

#[test]
fn reentrant_scroll_has_no_spurious_notification_brackets_around_touch_hold() {
    use ScrollNotificationType::{End, Overscroll, Start, Update, UserScroll};

    let (mut runtime, _, events, now) = reentrant_scroller();
    let at = |ms| now + Duration::from_millis(ms);
    let take = || std::mem::take(&mut *events.borrow_mut());

    contact(&mut runtime, 1, PointerPhase::Down, 300., now);
    contact(&mut runtime, 1, PointerPhase::Move, 301., now);
    contact(&mut runtime, 1, PointerPhase::Up, 301., now);
    frame(&mut runtime, now);
    let initial = take();
    frame(&mut runtime, at(500));
    let midpoint = take();
    contact(&mut runtime, 2, PointerPhase::Down, 300., at(500));
    let hold = take();
    contact(&mut runtime, 2, PointerPhase::Move, 330., at(500));
    let moved = take();
    contact(&mut runtime, 2, PointerPhase::Up, 330., at(500));
    let release = take();
    frame(&mut runtime, at(1000));
    let final_frame = take();

    assert_eq!(
        [initial, midpoint, hold, moved, release, final_frame],
        [
            vec![(Start, 0.), (UserScroll, 0.), (Overscroll, 0.)],
            vec![(Update, 50.)],
            vec![(End, 50.), (UserScroll, 50.), (Start, 50.)],
            vec![(UserScroll, 50.), (Update, 20.)],
            vec![],
            vec![],
        ]
    );
}
