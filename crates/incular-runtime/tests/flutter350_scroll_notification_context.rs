use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Axis, AxisDirection, Constraints, TextDirection};
use incular_core::{
    Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Size, time::Instant,
};
use incular_runtime::Runtime;
use incular_widgets::{
    Builder, Directionality, NotificationListener, RawPointerEvent, ScrollController,
    ScrollMetricsNotification, ScrollNotification, ScrollNotificationType, Scrollable,
    SingleChildScrollView, SizedBox,
};

fn frame(runtime: &mut Runtime, time: Instant) {
    runtime
        .run_frame_at(Constraints::tight(Size::new(800., 600.)), time)
        .unwrap();
}

fn finger(runtime: &mut Runtime, phase: PointerPhase, position: Offset, time: Instant) {
    let _ = runtime.handle_raw_pointer_event(RawPointerEvent::new(
        1,
        0,
        PointerDeviceKind::Touch,
        if phase == PointerPhase::Up {
            0
        } else {
            PRIMARY_POINTER_BUTTON
        },
        position,
        phase,
        time,
    ));
}

#[test]
fn the_bubbling_touch_event_identifies_its_scrollable_and_does_not_keep_it_alive() {
    let position = ScrollController::new();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let metrics = Rc::new(RefCell::new(Vec::new()));
    let direct = Rc::new(RefCell::new(Vec::new()));
    let built = Rc::new(RefCell::new(None));
    let _registration = position.add_listener({
        let direct = direct.clone();
        move |event| {
            direct.borrow_mut().push(event);
            false
        }
    });
    let content = Builder::new({
        let built = built.clone();
        move |context| {
            *built.borrow_mut() = Some(Scrollable::of(context));
            SizedBox::new().height(1200.).into()
        }
    });
    let scene =
        NotificationListener::new(SingleChildScrollView::new(content).controller(position.clone()))
            .on::<ScrollNotification>({
                let seen = seen.clone();
                move |event| {
                    seen.borrow_mut().push(*event);
                    false
                }
            })
            .on::<ScrollMetricsNotification>({
                let metrics = metrics.clone();
                move |event| {
                    metrics.borrow_mut().push(*event);
                    false
                }
            });
    let mut runtime = Runtime::new(SizedBox::new().child(scene).into()).unwrap();
    let now = Instant::now();
    frame(&mut runtime, now);
    let at = |ms| now + Duration::from_millis(ms);
    finger(
        &mut runtime,
        PointerPhase::Down,
        Offset::new(100., 100.),
        at(10),
    );
    frame(&mut runtime, at(1010));
    let start = seen
        .borrow()
        .iter()
        .copied()
        .find(|event| event.kind == ScrollNotificationType::Start)
        .expect("touch-down starts the scroll notification sequence");
    assert_eq!(start.depth, 0);
    let state = Scrollable::maybe_of_notification(runtime.tree(), &start).unwrap();
    assert_eq!(state.controller(), &position);
    assert_eq!(state.axis_direction(), AxisDirection::Down);
    assert_eq!(built.borrow().as_ref(), Some(&state));
    let geometry = *metrics.borrow().last().unwrap();
    assert_eq!(geometry.context, start.context);
    assert_eq!(
        Scrollable::maybe_of_notification(runtime.tree(), &geometry.as_scroll_update()),
        Some(state)
    );
    assert!(
        direct
            .borrow()
            .iter()
            .any(|event| event.kind == ScrollNotificationType::Start)
    );
    assert!(direct.borrow().iter().all(|event| event.context.is_none()));

    let mut other =
        Runtime::new(SingleChildScrollView::new(SizedBox::new().height(1200.)).into()).unwrap();
    frame(&mut other, now);
    assert!(Scrollable::maybe_of_notification(other.tree(), &start).is_none());

    finger(
        &mut runtime,
        PointerPhase::Up,
        Offset::new(100., 100.),
        at(1011),
    );
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, SizedBox::shrink().into())
        .unwrap();
    frame(&mut runtime, at(1040));
    assert!(Scrollable::maybe_of_notification(runtime.tree(), &start).is_none());
    assert!(!position.has_clients());
    let replacement =
        SingleChildScrollView::new(SizedBox::new().height(1200.)).controller(position.clone());
    runtime
        .schedule_update(root, SizedBox::new().child(replacement).into())
        .unwrap();
    frame(&mut runtime, at(1056));
    assert!(position.has_clients());
    assert!(Scrollable::maybe_of_notification(runtime.tree(), &start).is_none());
}

#[test]
fn a_nested_notification_resolves_its_source_not_the_nearest_listener_viewport() {
    let horizontal = ScrollController::new();
    let vertical = ScrollController::new();
    let updates = Rc::new(RefCell::new(Vec::new()));
    let inner =
        SingleChildScrollView::new(SizedBox::new().height(1200.)).controller(vertical.clone());
    let outer = SingleChildScrollView::new(SizedBox::new().width(1600.).child(inner))
        .controller(horizontal.clone())
        .scroll_direction(Axis::Horizontal);
    let scene = Directionality::new(
        TextDirection::Ltr,
        NotificationListener::new(outer).on::<ScrollNotification>({
            let updates = updates.clone();
            move |event| {
                if event.kind == ScrollNotificationType::Update {
                    updates.borrow_mut().push(*event);
                }
                false
            }
        }),
    );
    let mut runtime = Runtime::new(scene.into()).unwrap();
    frame(&mut runtime, Instant::now());
    vertical.jump_to(40.);
    horizontal.jump_to(25.);
    let events = updates.borrow();
    assert_eq!(events.len(), 2);
    assert_eq!((events[0].depth, events[0].metrics.pixels), (1, 40.));
    assert_eq!((events[1].depth, events[1].metrics.pixels), (0, 25.));
    assert_ne!(events[0].context, events[1].context);
    for (event, controller, direction) in [
        (&events[0], &vertical, AxisDirection::Down),
        (&events[1], &horizontal, AxisDirection::Right),
    ] {
        let found = Scrollable::maybe_of_notification(runtime.tree(), event).unwrap();
        assert_eq!(found.controller(), controller);
        assert_eq!(found.axis_direction(), direction);
    }
}

#[test]
fn notifications_from_a_two_axis_view_resolve_each_axis_position() {
    use incular_widgets::{TwoDimensionalChildDelegate, TwoDimensionalScrollView};

    let horizontal = ScrollController::new();
    let vertical = ScrollController::new();
    let updates = Rc::new(RefCell::new(Vec::new()));
    let delegate =
        TwoDimensionalChildDelegate::new(20, 20, |_| Some(SizedBox::square(100.).into()));
    let view = TwoDimensionalScrollView::with_controllers(
        delegate,
        horizontal.clone(),
        vertical.clone(),
        100.,
        100.,
    );
    let scene = Directionality::new(
        TextDirection::Ltr,
        NotificationListener::new(view).on::<ScrollNotification>({
            let updates = updates.clone();
            move |event| {
                if event.kind == ScrollNotificationType::Update {
                    updates.borrow_mut().push(*event);
                }
                false
            }
        }),
    );
    let mut runtime = Runtime::new(scene.into()).unwrap();
    frame(&mut runtime, Instant::now());
    assert!(horizontal.jump_to(40.));
    assert!(vertical.jump_to(60.));
    let events = updates.borrow();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].context, events[1].context);
    for (event, controller, axis, direction, pixels) in [
        (
            &events[0],
            &horizontal,
            Axis::Horizontal,
            AxisDirection::Right,
            40.,
        ),
        (
            &events[1],
            &vertical,
            Axis::Vertical,
            AxisDirection::Down,
            60.,
        ),
    ] {
        assert_eq!(
            (event.depth, event.metrics.axis, event.metrics.pixels),
            (0, axis, pixels)
        );
        let found = Scrollable::maybe_of_notification(runtime.tree(), event).unwrap();
        assert_eq!(found.controller(), controller);
        assert_eq!(found.axis_direction(), direction);
    }
}
